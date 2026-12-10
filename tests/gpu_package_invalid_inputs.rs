use aetherflow_headless::{
    document::{Document, Time},
    editor, effects, plugin_api, render,
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

static SERIAL: Mutex<()> = Mutex::new(());

// These controls are authored from the public package contract in the pinned
// source ledger, not discovered from the runtime validator. `@amount` denotes
// Effect.amount; every other key is a declared numeric/integer manifest field.
const PACKAGE_CASES: &[(&str, &str, f64)] = &[
    ("studio.example.channel-gain", "gain", -0.01),
    ("studio.example.channel-gain-persistent", "gain", 4.01),
    ("com.aetherflow.example.box-blur", "radius", 1.5),
    ("com.aetherflow.builtin.blur", "@amount", 100.01),
    ("com.aetherflow.builtin.chroma-key", "similarity", -0.01),
    ("com.aetherflow.builtin.directional-blur", "@amount", 128.01),
    ("com.aetherflow.builtin.drop-shadow", "shadow_only", 0.5),
    ("com.aetherflow.builtin.fractal-distort", "seed", 0.5),
    ("com.aetherflow.builtin.glow", "threshold_softness", 1.01),
    ("com.aetherflow.builtin.gradient", "midpoint", 0.09),
    ("com.aetherflow.builtin.luma-key", "gamma", 10.01),
    ("com.aetherflow.builtin.particles", "emitter_shape", 4.0),
    ("com.aetherflow.builtin.turbulence-noise", "octaves", 0.5),
    ("com.aetherflow.builtin.turbulence-distort", "scale", 1.99),
    ("com.aetherflow.builtin.voronoi-noise", "jitter", 1.01),
    ("com.aetherflow.builtin.wave-distort", "seed", 0.5),
    ("studio.aetherflow.color-gain", "@amount", 4.01),
    ("studio.aetherflow.contrast", "@amount", 3.01),
    ("studio.aetherflow.curves", "curve_master_count", 10.5),
    ("studio.aetherflow.exposure", "@amount", 8.01),
    ("studio.aetherflow.grayscale", "@amount", -0.01),
    ("studio.aetherflow.hue", "@amount", 180.01),
    ("studio.aetherflow.hue-saturation", "colorize", 1.5),
    ("studio.aetherflow.invert", "@amount", -0.01),
    ("studio.aetherflow.levels", "rgbGamma", 0.0),
    ("studio.aetherflow.saturation", "@amount", 3.01),
    ("studio.aetherflow.tint", "whiteR", 1.01),
];
const ALL_IDS: &[&str] = &[
    "studio.example.channel-gain",
    "studio.example.channel-gain-persistent",
    "com.aetherflow.example.box-blur",
    "com.aetherflow.builtin.blur",
    "com.aetherflow.builtin.chroma-key",
    "com.aetherflow.builtin.directional-blur",
    "com.aetherflow.builtin.drop-shadow",
    "com.aetherflow.builtin.fractal-distort",
    "com.aetherflow.builtin.glow",
    "com.aetherflow.builtin.gradient",
    "com.aetherflow.builtin.luma-key",
    "com.aetherflow.builtin.particles",
    "com.aetherflow.builtin.turbulence-noise",
    "com.aetherflow.builtin.turbulence-distort",
    "com.aetherflow.builtin.voronoi-noise",
    "com.aetherflow.builtin.wave-distort",
    "studio.aetherflow.color-gain",
    "studio.aetherflow.contrast",
    "studio.aetherflow.curves",
    "studio.aetherflow.exposure",
    "studio.aetherflow.grayscale",
    "studio.aetherflow.hue",
    "studio.aetherflow.hue-saturation",
    "studio.aetherflow.invert",
    "studio.aetherflow.levels",
    "studio.aetherflow.saturation",
    "studio.aetherflow.tint",
];

fn effect_doc(id: &str, bad_field: Option<(&str, f64)>) -> Document {
    let mut doc = editor::blank();
    doc.required_features
        .extend(["color-effects.v1".into(), "image-effects.v1".into()]);
    let mut effect = effects::default_effect(id);
    effect.enabled = true;
    if let Some((field, value)) = bad_field {
        if field == "@amount" {
            effect.amount = value;
        } else {
            effect.params.insert(field.into(), value);
        }
    }
    doc.composition_mut().layers[0].effects = vec![effect];
    doc
}

fn public_render_rejects_without_mutation(
    doc: &Document,
    expected_code: &str,
    poisoned_amount: bool,
) {
    let before = doc.clone();
    let error = match render::at_time_gpu_cancelable(doc, Time::new(0, 1).unwrap(), &|| false) {
        Err(error) => error,
        Ok(_) => panic!("malformed or unavailable GPU package must fail closed"),
    };
    assert_eq!(error.code, expected_code, "{}", error.message);
    if poisoned_amount {
        let before_amount = before.composition().layers[0].effects[0].amount;
        let actual_amount = doc.composition().layers[0].effects[0].amount;
        assert!(before_amount.is_nan() && actual_amount.is_nan());
        assert_eq!(
            actual_amount.to_bits(),
            before_amount.to_bits(),
            "failed render changed the NaN payload"
        );
        let mut sanitized_before = before;
        let mut sanitized_after = doc.clone();
        sanitized_before.composition_mut().layers[0].effects[0].amount = 0.0;
        sanitized_after.composition_mut().layers[0].effects[0].amount = 0.0;
        assert_eq!(
            sanitized_after, sanitized_before,
            "failed render changed authored project data outside the poisoned amount"
        );
    } else {
        assert_eq!(*doc, before, "failed render mutated authored project data");
    }
    assert_eq!(plugin_api::cpu_effect_worker_stats().successful_starts, 0);
    assert_eq!(plugin_api::cpu_effect_worker_stats().successful_requests, 0);
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default()
    );
}

#[test]
fn every_enrolled_gpu_package_rejects_nonfinite_and_contract_invalid_controls_at_public_entry() {
    let _serial = SERIAL.lock().unwrap();
    let packages = gpu_test_support::GpuRegistry::new(ALL_IDS);
    packages.enable(ALL_IDS);
    for (id, field, invalid) in PACKAGE_CASES {
        for (case, bad_field) in [
            ("nan_amount", ("@amount", f64::NAN)),
            ("positive_infinity_amount", ("@amount", f64::INFINITY)),
            ("declared_control", (*field, *invalid)),
        ] {
            plugin_api::reset_cpu_effect_worker_stats();
            render::reset_cpu_pixel_path_counters();
            let doc = effect_doc(id, Some(bad_field));
            let validation = doc
                .validate()
                .expect_err("independent package contract rejects input");
            assert_eq!(validation.code, "INVALID_VALUE", "{id} {case}");
            public_render_rejects_without_mutation(&doc, "INVALID_VALUE", case == "nan_amount");
        }
        plugin_api::reset_cpu_effect_worker_stats();
        render::reset_cpu_pixel_path_counters();
        let doc = effect_doc(id, Some(("undeclared_control", 1.0)));
        assert_eq!(
            doc.validate().unwrap_err().code,
            "INVALID_VALUE",
            "{id} unknown"
        );
        public_render_rejects_without_mutation(&doc, "INVALID_VALUE", false);
    }
}

#[test]
fn particle_enumerations_reject_fractional_and_unknown_modes_at_public_entry() {
    let _serial = SERIAL.lock().unwrap();
    let packages = gpu_test_support::GpuRegistry::new(&["com.aetherflow.builtin.particles"]);
    packages.enable(&["com.aetherflow.builtin.particles"]);
    for (field, value) in [("emitter_shape", 2.5), ("emission_mode", 2.0)] {
        plugin_api::reset_cpu_effect_worker_stats();
        render::reset_cpu_pixel_path_counters();
        let doc = effect_doc("com.aetherflow.builtin.particles", Some((field, value)));
        assert_eq!(doc.validate().unwrap_err().code, "INVALID_VALUE", "{field}");
        public_render_rejects_without_mutation(&doc, "INVALID_VALUE", false);
    }
}

#[test]
#[ignore = "requires native GPU; validates disabled/untrusted package refusal through renderer"]
fn disabled_gpu_packages_fail_closed_without_worker_fallback() {
    let _serial = SERIAL.lock().unwrap();
    let packages = gpu_test_support::GpuRegistry::new(ALL_IDS);
    packages.enable(&[]);
    for id in ALL_IDS {
        plugin_api::reset_cpu_effect_worker_stats();
        render::reset_cpu_pixel_path_counters();
        let doc = effect_doc(id, None);
        doc.validate()
            .expect("installed schema remains valid while package is disabled");
        let expected = if id == &"com.aetherflow.builtin.particles" {
            "GPU_PARTICLE_UNAVAILABLE"
        } else {
            "GPU_EFFECT_UNAVAILABLE"
        };
        public_render_rejects_without_mutation(&doc, expected, false);
    }
}

fn package_source(id: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
    let expected_kind = if id == "com.aetherflow.builtin.particles" {
        "gpu.render.particles.v1"
    } else {
        "gpu.compute.wgsl.v1"
    };
    let mut matches = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            fs::read(path.join(plugin_api::MANIFEST_FILE))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .is_some_and(|manifest| {
                    manifest["id"].as_str() == Some(id)
                        && manifest["implementation"]["kind"].as_str() == Some(expected_kind)
                })
        })
        .collect::<Vec<_>>();
    assert_eq!(
        matches.len(),
        1,
        "expected one enrolled GPU fixture for {id}"
    );
    let source = matches.pop().unwrap();
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(source.join(plugin_api::MANIFEST_FILE)).unwrap()).unwrap();
    let shader = manifest["gpu"]["shaderPath"]
        .as_str()
        .expect("GPU package manifest declares shaderPath");
    assert!(
        source.join(shader).is_file(),
        "GPU shader fixture exists for {id}"
    );
    source
}

#[test]
#[ignore = "requires native GPU; validates missing shader refusal after package trust, before package dispatch"]
fn missing_shader_assets_fail_closed_for_each_gpu_package() {
    let _serial = SERIAL.lock().unwrap();
    for id in ALL_IDS {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-missing-gpu-shader-{}-{nonce}",
            std::process::id()
        ));
        let package = root.join("package");
        fs::create_dir_all(&package).unwrap();
        let source = package_source(id);
        fs::copy(
            source.join(plugin_api::MANIFEST_FILE),
            package.join(plugin_api::MANIFEST_FILE),
        )
        .unwrap();
        // The fixture deliberately omits only the declared shader asset.
        plugin_api::configure_external_effects(&root, BTreeSet::from([(*id).to_owned()])).unwrap();
        plugin_api::reset_cpu_effect_worker_stats();
        render::reset_cpu_pixel_path_counters();
        let doc = effect_doc(id, None);
        doc.validate()
            .expect("manifest schema is valid even when shader asset is absent");
        let before = doc.clone();
        let error = match render::at_time_gpu_cancelable(&doc, Time::new(0, 1).unwrap(), &|| false)
        {
            Err(error) => error,
            Ok(_) => panic!("missing shader asset must fail closed"),
        };
        let expected = if id == &"com.aetherflow.builtin.particles" {
            "GPU_PARTICLE_PACKAGE"
        } else {
            "GPU_EFFECT_PACKAGE"
        };
        assert_eq!(error.code, expected, "{id}: {}", error.message);
        assert_eq!(doc, before);
        assert_eq!(plugin_api::cpu_effect_worker_stats().successful_starts, 0);
        assert_eq!(plugin_api::cpu_effect_worker_stats().successful_requests, 0);
        assert_eq!(
            render::cpu_pixel_path_counters(),
            render::CpuPixelPathCounters::default()
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(unix)]
#[test]
#[ignore = "requires native GPU; validates untrusted symlink shader refusal"]
fn symlinked_shader_assets_are_rejected_for_each_gpu_package() {
    use std::os::unix::fs::symlink;
    let _serial = SERIAL.lock().unwrap();
    for id in ALL_IDS {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-symlink-gpu-shader-{}-{nonce}",
            std::process::id()
        ));
        let package = root.join("package");
        fs::create_dir_all(&package).unwrap();
        let source = package_source(id);
        let manifest_path = source.join(plugin_api::MANIFEST_FILE);
        let manifest_bytes = fs::read(&manifest_path).unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes).unwrap();
        let shader_rel = PathBuf::from(manifest["gpu"]["shaderPath"].as_str().unwrap());
        let shader_parent = package.join(&shader_rel).parent().unwrap().to_path_buf();
        fs::create_dir_all(&shader_parent).unwrap();
        fs::copy(&manifest_path, package.join(plugin_api::MANIFEST_FILE)).unwrap();
        symlink(source.join(&shader_rel), package.join(&shader_rel)).unwrap();
        plugin_api::configure_external_effects(&root, BTreeSet::from([(*id).to_owned()])).unwrap();
        plugin_api::reset_cpu_effect_worker_stats();
        render::reset_cpu_pixel_path_counters();
        let doc = effect_doc(id, None);
        doc.validate()
            .expect("valid manifest remains valid with a symlinked shader file");
        let before = doc.clone();
        let error = match render::at_time_gpu_cancelable(&doc, Time::new(0, 1).unwrap(), &|| false)
        {
            Err(error) => error,
            Ok(_) => panic!("symlinked shader must fail closed"),
        };
        let expected = if id == &"com.aetherflow.builtin.particles" {
            "GPU_PARTICLE_PACKAGE"
        } else {
            "GPU_EFFECT_PACKAGE"
        };
        assert_eq!(error.code, expected, "{id}: {}", error.message);
        assert_eq!(doc, before);
        assert_eq!(plugin_api::cpu_effect_worker_stats().successful_starts, 0);
        assert_eq!(plugin_api::cpu_effect_worker_stats().successful_requests, 0);
        assert_eq!(
            render::cpu_pixel_path_counters(),
            render::CpuPixelPathCounters::default()
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn mismatched_gpu_abis_are_rejected_during_package_registration() {
    let _serial = SERIAL.lock().unwrap();
    for (id, wrong_abi) in [
        ("studio.example.channel-gain", "rgba16f-effect.v1"),
        ("com.aetherflow.builtin.particles", "rgba16f-particles.v1"),
    ] {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-wrong-gpu-abi-{}-{nonce}",
            std::process::id()
        ));
        let package = root.join("package");
        fs::create_dir_all(&package).unwrap();
        let source = package_source(id);
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(source.join(plugin_api::MANIFEST_FILE)).unwrap())
                .unwrap();
        let shader_rel = PathBuf::from(manifest["gpu"]["shaderPath"].as_str().unwrap());
        manifest["gpu"]["abi"] = wrong_abi.into();
        fs::write(
            package.join(plugin_api::MANIFEST_FILE),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        fs::create_dir_all(package.join(&shader_rel).parent().unwrap()).unwrap();
        fs::copy(source.join(&shader_rel), package.join(&shader_rel)).unwrap();
        let error = plugin_api::configure_external_effects(&root, BTreeSet::from([id.into()]))
            .expect_err("ABI mismatch must be refused while registering the package");
        assert!(
            matches!(error, plugin_api::RegistryError::InvalidManifest(_)),
            "{id}: ABI mismatch should be rejected as an invalid manifest, got {error}"
        );
        assert_eq!(plugin_api::cpu_effect_worker_stats().successful_starts, 0);
        assert_eq!(plugin_api::cpu_effect_worker_stats().successful_requests, 0);
        fs::remove_dir_all(root).unwrap();
    }
}
