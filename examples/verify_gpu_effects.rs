//! Compile and dispatch every shipped GPU effect package on a real wgpu device.
//! This is a smoke test for manifest enrollment, shader validation, pass
//! bindings, and worker-free routing; mathematical parity lives in the
//! effect-specific integration tests.
use aetherflow_headless::{
    document::Time,
    editor, effects, gpu_context, gpu_effects,
    gpu_frame::GpuFrame,
    gpu_particles::{self, ParticleDrawInstance},
    plugin_api::{self, GPU_EFFECT_KIND, GPU_PARTICLE_RENDER_KIND},
    render::{Image, ImageRole},
};
use serde_json::json;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

struct TemporaryPackages(PathBuf);

impl Drop for TemporaryPackages {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let run_benchmarks = std::env::args().any(|argument| argument == "--bench");
    let shipped_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
    let package_root = std::env::temp_dir().join(format!(
        "aetherflow-gpu-effect-smoke-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    std::fs::create_dir(&package_root)?;
    let _temporary_packages = TemporaryPackages(package_root.clone());
    let mut enabled = BTreeSet::new();
    for entry in std::fs::read_dir(&shipped_root)? {
        let entry = entry?;
        let source_package = entry.path();
        let manifest = source_package.join(plugin_api::MANIFEST_FILE);
        if !manifest.is_file() {
            continue;
        }
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(manifest)?)?;
        if value["implementation"]["kind"]
            .as_str()
            .is_some_and(|kind| kind == GPU_EFFECT_KIND || kind == GPU_PARTICLE_RENDER_KIND)
        {
            let id = value["id"]
                .as_str()
                .ok_or("GPU manifest has no id")?
                .to_owned();
            let shader_path = value["gpu"]["shaderPath"]
                .as_str()
                .ok_or("GPU manifest has no shader path")?;
            let shader = source_package.join(shader_path);
            if !std::fs::symlink_metadata(&shader)?.file_type().is_file() {
                return Err(format!("GPU shader is not a regular file: {id}").into());
            }
            let destination = package_root.join(entry.file_name());
            std::fs::create_dir(&destination)?;
            std::fs::copy(
                source_package.join(plugin_api::MANIFEST_FILE),
                destination.join(plugin_api::MANIFEST_FILE),
            )?;
            std::fs::copy(shader, destination.join(shader_path))?;
            enabled.insert(id);
        }
    }
    let registered = plugin_api::configure_external_effects(&package_root, enabled)?;
    let mut compute = Vec::new();
    let mut particle = None;
    for (plugin, enabled) in plugin_api::external_effect_plugins() {
        if !enabled {
            continue;
        }
        match plugin.manifest.implementation.kind.as_str() {
            GPU_EFFECT_KIND => compute.push(plugin),
            GPU_PARTICLE_RENDER_KIND => particle = Some(plugin),
            _ => {}
        }
    }
    compute.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    if compute.len() != 24 || particle.is_none() || registered.len() != 25 {
        return Err(format!(
            "expected 24 compute effects and one particle renderer, found {} and {}",
            compute.len(),
            usize::from(particle.is_some())
        )
        .into());
    }

    let time = Time::new(1, 24)?;
    let image = Image {
        role: ImageRole::Color,
        width: 16,
        height: 16,
        time,
        pixels: (0..16 * 16)
            .map(|i| {
                let alpha = if i % 19 == 0 {
                    0.0
                } else {
                    0.25 + (i % 4) as f32 * 0.2
                };
                let value = (i % 16) as f32 / 15.0;
                [value * alpha, 0.35 * alpha, 0.8 * alpha, alpha]
            })
            .collect(),
    };
    plugin_api::reset_cpu_effect_worker_stats();
    let mut compute_reports = Vec::with_capacity(compute.len());
    let mut routed_effect_count = 0usize;
    for plugin in &compute {
        let effect = effects::default_effect(&plugin.manifest.id);
        let descriptor = plugin
            .manifest
            .gpu
            .as_ref()
            .ok_or("compute GPU descriptor missing")?;
        let declared_passes = descriptor.pass_entry_points();
        let declared_pass_count = u32::try_from(declared_passes.len())?;
        if declared_pass_count == 0 {
            return Err(format!(
                "GPU manifest declares no compute passes for {}",
                plugin.manifest.id
            )
            .into());
        }
        let is_shipped_keyer = matches!(
            plugin.manifest.id.as_str(),
            "com.aetherflow.builtin.chroma-key" | "com.aetherflow.builtin.luma-key"
        );
        let no_op_pruned_passes = if is_shipped_keyer {
            if declared_pass_count != 7 || declared_passes.iter().any(|entry| *entry != "main") {
                return Err(format!(
                    "unexpected shipped keyer pass contract for {}",
                    plugin.manifest.id
                )
                .into());
            }
            let sampled = effects::animated(&effect, time);
            let grow = effects::parameter(&sampled, "grow") as f32;
            let feather = effects::parameter(&sampled, "feather") as f32;
            if !grow.is_finite() || !feather.is_finite() || grow != 0.0 || feather != 0.0 {
                return Err(format!(
                    "default keyer controls are not zero after f32 uniform packing for {}: grow={grow:?}, feather={feather:?}",
                    plugin.manifest.id
                )
                .into());
            }
            4
        } else {
            0
        };
        let expected_passes = declared_pass_count - no_op_pruned_passes;
        let mut output = image.clone();
        let report = gpu_effects::apply_effect(&mut output, &effect, true, 32, &|| false)?;
        if report.effects.len() != 1
            || report.effects[0] != plugin.manifest.id
            || report.effect_passes != expected_passes
            || output.pixels.len() != image.pixels.len()
            || output
                .pixels
                .iter()
                .flatten()
                .any(|value| !value.is_finite())
        {
            return Err(format!("GPU smoke failed for {}", plugin.manifest.id).into());
        }

        // Prove the renderer's real layer/composition path dispatches this
        // package through the GPU chain, rather than only testing the direct
        // GPU API above.
        let mut document = editor::demo();
        document.composition_mut().width = 16;
        document.composition_mut().height = 16;
        document.composition_mut().layers.truncate(1);
        let layer_id = document.composition().layers[0].id.clone();
        document.composition_mut().layer_order = vec![layer_id];
        let layer = &mut document.composition_mut().layers[0];
        layer.source = None;
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 16.0];
        layer.tracks.clear();
        layer.color_linear = [0.1, 0.2, 0.3, 0.5];
        layer.effects = vec![effect];
        editor::feature(&mut document, "image-effects.v1");
        editor::feature(&mut document, "color-effects.v1");
        document.validate()?;
        let _ = gpu_effects::take_reports();
        let routed = aetherflow_headless::render::at_frame(&document, 0)?;
        let routed_reports = gpu_effects::take_reports();
        if routed.pixels.len() != 16 * 16
            || routed
                .pixels
                .iter()
                .flatten()
                .any(|value| !value.is_finite())
            || !routed_reports
                .iter()
                .any(|report| report.effects.iter().any(|id| id == &plugin.manifest.id))
        {
            return Err(format!(
                "composition renderer did not produce a finite GPU dispatch for {}",
                plugin.manifest.id
            )
            .into());
        }
        routed_effect_count += 1;
        compute_reports.push(json!({
            "id": plugin.manifest.id,
            "declaredPasses": declared_pass_count,
            "noOpPrunedPasses": no_op_pruned_passes,
            "dispatchedPasses": report.effect_passes,
            "passes": report.effect_passes,
            "uploadBytes": report.upload_bytes,
            "readbackBytes": report.readback_bytes,
            "elapsedMs": report.elapsed_ms,
            "adapter": report.adapter,
        }));
    }

    let particle = particle.ok_or("particle GPU descriptor missing")?;
    let shader = plugin_api::load_gpu_effect_shader(&particle)?;
    let context = gpu_context::shared()?;
    let mut mask = image.clone();
    for (index, pixel) in mask.pixels.iter_mut().enumerate() {
        pixel[3] = if index == 6 * 16 + 8 { 0.0 } else { 0.5 };
    }
    let instance = ParticleDrawInstance {
        center: [8.5, 8.5],
        half_size: [3.0, 3.0],
        rotation_radians: 0.0,
        opacity: 1.0,
        color_multiplier: [1.0; 3],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
        sprite_layer: 0,
        uses_sprite: false,
        pixel_center_clip: None,
        pixel_center_clip_legacy_uv: false,
    };
    let (particle_output, particle_report) = gpu_particles::draw(
        &context,
        &shader,
        &mask,
        &[instance],
        None,
        true,
        32,
        &|| false,
    )?;
    let masked = particle_output.pixels[6 * 16 + 8];
    let covered = particle_output.pixels[6 * 16 + 7];
    if masked != [0.0; 4] || covered[3] <= 0.0 || !covered.iter().all(|v| v.is_finite()) {
        return Err("legacy source-alpha particle-mask smoke failed".into());
    }

    let benchmarks = if run_benchmarks {
        benchmark_hd_4k()?
    } else {
        Vec::<serde_json::Value>::new()
    };
    let workers = plugin_api::cpu_effect_worker_stats();
    if workers.successful_starts != 0 || workers.successful_requests != 0 {
        return Err(format!("GPU smoke started a CPU worker: {workers:?}").into());
    }
    let summary = json!({
        "status": "pass",
        "classification": "shader compile and dispatch smoke; not pixel parity",
        "computePackageCount": compute_reports.len(),
        "compositionRoutedEffectCount": routed_effect_count,
        "particleRenderer": particle.manifest.id,
        "particleUploadBytes": particle_report.upload_bytes,
        "particleReadbackBytes": particle_report.readback_bytes,
        "particleAdapter": particle_report.adapter,
        "cpuWorkerStarts": workers.successful_starts,
        "cpuWorkerRequests": workers.successful_requests,
        "compute": compute_reports,
        "benchmarks": benchmarks,
    });
    println!("{}", serde_json::to_string_pretty(&summary)?);
    Ok(())
}

fn benchmark_hd_4k() -> Result<Vec<serde_json::Value>, Box<dyn std::error::Error>> {
    let mut measurements = Vec::new();
    for (width, height) in [(640_u32, 360_u32), (3840, 2160)] {
        for (id, amount) in [
            ("studio.aetherflow.color-gain", 1.25_f64),
            ("com.aetherflow.builtin.blur", 2.0_f64),
        ] {
            let effect = {
                let mut effect = effects::default_effect(id);
                effect.amount = amount;
                effect
            };
            let make_image = || Image {
                role: ImageRole::Color,
                width,
                height,
                time: Time::new(1, 24).expect("valid benchmark time"),
                pixels: (0..(width as usize * height as usize))
                    .map(|index| {
                        let alpha = 0.25 + (index % 4) as f32 * 0.2;
                        let r = (index % width as usize) as f32 / width as f32;
                        let g = (index / width as usize) as f32 / height as f32;
                        [r * alpha, g * alpha, 0.4 * alpha, alpha]
                    })
                    .collect(),
            };
            let source = GpuFrame::upload_image(&make_image(), 32, true)?;
            let passes = [effect.clone()];
            for _ in 0..3 {
                let (warmup, _) =
                    gpu_effects::apply_chain_frame(&source, &passes, true, 32, &|| false)?;
                warmup.wait_for_gpu_completion()?;
            }
            let mut wall_ms = Vec::with_capacity(10);
            let mut last_output = None;
            let mut adapter = String::new();
            let mut effect_passes = 0;
            for _ in 0..10 {
                let wall_start = Instant::now();
                let (output, report) =
                    gpu_effects::apply_chain_frame(&source, &passes, true, 32, &|| false)?;
                output.wait_for_gpu_completion()?;
                wall_ms.push(wall_start.elapsed().as_secs_f64() * 1000.0);
                effect_passes = report.effect_passes;
                adapter = report.adapter;
                last_output = Some(output);
            }
            wall_ms.sort_by(f64::total_cmp);
            let final_image = last_output
                .take()
                .expect("resident benchmark emitted a frame")
                .readback_image()?;
            if final_image
                .pixels
                .iter()
                .flatten()
                .any(|channel| !channel.is_finite())
            {
                return Err(format!("benchmark produced non-finite pixels for {id}").into());
            }
            measurements.push(json!({
                "id": id,
                "width": width,
                "height": height,
                "warmupRuns": 3,
                "measuredRuns": wall_ms.len(),
                "medianGpuPathWallMs": wall_ms[wall_ms.len() / 2],
                "effectPasses": effect_passes,
                "uploadBytes": width as u64 * height as u64 * 16,
                "readbackBytes": width as u64 * height as u64 * 16,
                "measurement": "resident apply_chain_frame plus queue completion wait; initial upload and final readback excluded",
                "adapter": adapter,
                "cpuOracle": "not run; 4K exceeds legacy worker's 64 MiB RGBA32F request limit",
            }));
        }
    }
    Ok(measurements)
}
