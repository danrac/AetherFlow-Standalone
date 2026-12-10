use aetherflow_headless::plugin_api::{
    EffectPluginManifest, GPU_EFFECT_ABI, GPU_PARTICLE_ABI, GPU_PARTICLE_RENDER_KIND,
    MAX_GPU_SHADER_BYTES,
};
use std::{fs, path::Path};
use wgpu::naga::{
    self, AddressSpace, ImageClass, ImageDimension, ScalarKind, ShaderStage, StorageAccess,
    StorageFormat, TypeInner,
};

const COMPUTE_ABI_MIN_UNIFORM_BYTES: u32 = 32 + 64 * 16;

fn binding(module: &naga::Module, index: u32) -> Option<&naga::GlobalVariable> {
    module.global_variables.iter().find_map(|(_, variable)| {
        variable.binding.as_ref().and_then(|resource| {
            (resource.group == 0 && resource.binding == index).then_some(variable)
        })
    })
}

fn is_sampled_2d_float(module: &naga::Module, variable: &naga::GlobalVariable) -> bool {
    matches!(
        &module.types[variable.ty].inner,
        TypeInner::Image {
            dim: ImageDimension::D2,
            arrayed: false,
            class: ImageClass::Sampled {
                kind: ScalarKind::Float,
                multi: false
            }
        }
    )
}

fn uniform_span_at_least(
    module: &naga::Module,
    variable: &naga::GlobalVariable,
    minimum: u32,
) -> bool {
    variable.space == AddressSpace::Uniform
        && matches!(
            &module.types[variable.ty].inner,
            TypeInner::Struct { span, .. } if *span >= minimum
        )
}

fn validate_compute_profile(
    manifest: &EffectPluginManifest,
    module: &naga::Module,
) -> Result<(), String> {
    let descriptor = manifest.gpu.as_ref().ok_or("missing GPU descriptor")?;
    if descriptor.abi != GPU_EFFECT_ABI || descriptor.workgroup_size != Some([8, 8, 1]) {
        return Err("compute descriptor does not use the rgba32f 8x8x1 ABI".into());
    }
    if module
        .entry_points
        .iter()
        .any(|entry| entry.stage != ShaderStage::Compute)
    {
        return Err("compute shader declares a non-compute entry point".into());
    }
    for name in descriptor.pass_entry_points() {
        let Some(entry) = module
            .entry_points
            .iter()
            .find(|entry| entry.name == name && entry.stage == ShaderStage::Compute)
        else {
            return Err(format!("missing compute entry point `{name}`"));
        };
        if entry.workgroup_size != [8, 8, 1] {
            return Err(format!(
                "entry point `{name}` uses workgroup {:?}, expected [8, 8, 1]",
                entry.workgroup_size
            ));
        }
    }
    let histogram = matches!(
        manifest.id.as_str(),
        "com.aetherflow.builtin.auto-levels"
            | "com.aetherflow.builtin.auto-contrast"
            | "com.aetherflow.builtin.auto-color"
            | "com.aetherflow.builtin.equalize"
    );
    let last_binding = if histogram { 5 } else { 3 };
    for (_, variable) in module.global_variables.iter() {
        if let Some(resource) = &variable.binding {
            if resource.group != 0 || resource.binding > last_binding {
                return Err(format!(
                    "resource binding ({}, {}) is outside the compute ABI",
                    resource.group, resource.binding
                ));
            }
        }
    }
    if histogram {
        for (index, expected) in [
            (4, StorageAccess::LOAD),
            (5, StorageAccess::LOAD | StorageAccess::STORE),
        ] {
            let storage = binding(module, index)
                .ok_or_else(|| format!("missing histogram buffer {index}"))?;
            if storage.space != (AddressSpace::Storage { access: expected }) {
                return Err(format!(
                    "histogram buffer {index} has the wrong access mode"
                ));
            }
            if !matches!(module.types[storage.ty].inner, TypeInner::Array { base, size: naga::ArraySize::Constant(len), stride: 4 }
                if len.get() == 1024 && matches!(module.types[base].inner, TypeInner::Scalar(scalar)
                    if scalar.width == 4 && scalar.kind == if index == 4 { ScalarKind::Uint } else { ScalarKind::Float }))
            {
                return Err(format!(
                    "histogram buffer {index} has the wrong scalar array layout"
                ));
            }
        }
    }
    let input = binding(module, 0).ok_or("missing binding 0 input texture")?;
    if !is_sampled_2d_float(module, input) {
        return Err("binding 0 must be a sampled 2D float texture".into());
    }
    let output = binding(module, 1).ok_or("missing binding 1 RGBA32F output texture")?;
    if !matches!(
        &module.types[output.ty].inner,
        TypeInner::Image {
            dim: ImageDimension::D2,
            arrayed: false,
            class: ImageClass::Storage {
                format: StorageFormat::Rgba32Float,
                access,
            }
        } if *access == StorageAccess::STORE
    ) {
        return Err("binding 1 must be write-only rgba32float storage texture".into());
    }
    let params = binding(module, 2).ok_or("missing binding 2 effect uniforms")?;
    if !uniform_span_at_least(module, params, COMPUTE_ABI_MIN_UNIFORM_BYTES) {
        return Err("binding 2 uniform does not cover the fixed header and 64 vec4 slots".into());
    }
    if let Some(original) = binding(module, 3) {
        if !is_sampled_2d_float(module, original) {
            return Err("binding 3 must be a sampled 2D float original-input texture".into());
        }
    }
    Ok(())
}

fn validate_particle_profile(
    manifest: &EffectPluginManifest,
    module: &naga::Module,
) -> Result<(), String> {
    let descriptor = manifest.gpu.as_ref().ok_or("missing GPU descriptor")?;
    if descriptor.abi != GPU_PARTICLE_ABI {
        return Err("particle render descriptor does not use rgba32f-particles.v1".into());
    }
    let vertex = descriptor
        .vertex_entry_point
        .as_deref()
        .ok_or("missing vertex entry point")?;
    let fragment = descriptor
        .fragment_entry_point
        .as_deref()
        .ok_or("missing fragment entry point")?;
    if module.entry_points.len() != 2
        || !module
            .entry_points
            .iter()
            .any(|entry| entry.name == vertex && entry.stage == ShaderStage::Vertex)
        || !module
            .entry_points
            .iter()
            .any(|entry| entry.name == fragment && entry.stage == ShaderStage::Fragment)
    {
        return Err(
            "particle shader must expose exactly the declared vertex and fragment stages".into(),
        );
    }
    for (_, variable) in module.global_variables.iter() {
        if let Some(resource) = &variable.binding {
            if resource.group != 0 || resource.binding > 3 {
                return Err(format!(
                    "resource binding ({}, {}) is outside the particle ABI",
                    resource.group, resource.binding
                ));
            }
        }
    }
    let instances = binding(module, 0).ok_or("missing binding 0 particle instances")?;
    if !matches!(instances.space, AddressSpace::Storage { access } if access == StorageAccess::LOAD)
    {
        return Err("binding 0 must be a read-only storage buffer".into());
    }
    let sprites = binding(module, 1).ok_or("missing binding 1 sprite texture array")?;
    if !matches!(
        &module.types[sprites.ty].inner,
        TypeInner::Image {
            dim: ImageDimension::D2,
            arrayed: true,
            class: ImageClass::Sampled {
                kind: ScalarKind::Float,
                multi: false
            }
        }
    ) {
        return Err("binding 1 must be a sampled 2D float texture array".into());
    }
    let header = binding(module, 2).ok_or("missing binding 2 particle header")?;
    if !uniform_span_at_least(module, header, 32) {
        return Err("binding 2 uniform does not cover the particle header".into());
    }
    let source_alpha = binding(module, 3).ok_or("missing binding 3 immutable source alpha")?;
    if !is_sampled_2d_float(module, source_alpha) {
        return Err("binding 3 must be a sampled 2D float source texture".into());
    }
    Ok(())
}

fn validate_shader(manifest: &EffectPluginManifest, shader_path: &Path) -> Result<(), String> {
    manifest
        .validate()
        .map_err(|error| format!("manifest: {error:?}"))?;
    let metadata =
        fs::symlink_metadata(shader_path).map_err(|error| format!("shader metadata: {error}"))?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_GPU_SHADER_BYTES {
        return Err(format!(
            "shader must be a plain file no larger than {MAX_GPU_SHADER_BYTES} bytes"
        ));
    }
    let source =
        fs::read_to_string(shader_path).map_err(|error| format!("shader read: {error}"))?;
    let module =
        naga::front::wgsl::parse_str(&source).map_err(|error| error.emit_to_string(&source))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|error| format!("Naga validation: {error:?}"))?;
    if manifest.implementation.kind == GPU_PARTICLE_RENDER_KIND {
        validate_particle_profile(manifest, &module)
    } else {
        validate_compute_profile(manifest, &module)
    }
}

#[test]
fn every_enrolled_gpu_shader_passes_naga_and_the_fixed_abi_profile() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let registry = fs::read_to_string(root.join("native/gpu/effects.tsv")).unwrap();
    let mut failures = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    let mut count = 0usize;
    for (line_index, line) in registry.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = line.split('|').collect();
        if fields.len() != 3 {
            failures.push(format!(
                "registry line {} has {} fields",
                line_index + 1,
                fields.len()
            ));
            continue;
        }
        let [id, folder, shader_name] = [fields[0], fields[1], fields[2]];
        if !ids.insert(id.to_owned()) {
            failures.push(format!("duplicate registry ID `{id}`"));
        }
        count += 1;
        let package = root.join("examples/plugins").join(folder);
        let manifest_path = package.join("aetherflow-effect.json");
        let shader_path = package.join(shader_name);
        let manifest_text = match fs::read_to_string(&manifest_path) {
            Ok(text) => text,
            Err(error) => {
                failures.push(format!("{id}: manifest read failed: {error}"));
                continue;
            }
        };
        let manifest: EffectPluginManifest = match serde_json::from_str(&manifest_text) {
            Ok(manifest) => manifest,
            Err(error) => {
                failures.push(format!("{id}: manifest parse failed: {error}"));
                continue;
            }
        };
        if manifest.id != id {
            failures.push(format!("{id}: manifest ID is `{}`", manifest.id));
        }
        if manifest
            .gpu
            .as_ref()
            .is_none_or(|descriptor| descriptor.shader_path != shader_name)
        {
            failures.push(format!("{id}: manifest shaderPath differs from registry"));
            continue;
        }
        if let Err(error) = validate_shader(&manifest, &shader_path) {
            failures.push(format!("{id}: {error}"));
        }
    }
    if count == 0 {
        failures.push("no GPU shaders were enrolled".to_owned());
    }
    assert!(
        failures.is_empty(),
        "GPU shader admission failures:\n{}",
        failures.join("\n\n")
    );
}
