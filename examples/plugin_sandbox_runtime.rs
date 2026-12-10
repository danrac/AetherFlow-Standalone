//! Strict bundled GPU package probe. Run only from the signed disposable app
//! assembled by `tools/test_plugin_sandbox_runtime_macos.py`.
use aetherflow_headless::{
    document::Time,
    effects::default_effect,
    gpu_effects,
    plugin_api::{
        configure_external_effects, cpu_effect_worker_stats, initialize_plugin_execution_policy,
        load_gpu_effect_shader, reset_cpu_effect_worker_stats, PluginExecutionPolicy,
        BUILTIN_COLOR_GAIN_ID,
    },
    render::{Image, ImageRole},
};
use std::{collections::BTreeSet, fs};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    initialize_plugin_execution_policy(PluginExecutionPolicy::MacOsSandboxRequired)?;
    let contents = std::env::current_exe()?
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or("runner is not in Contents/MacOS")?
        .to_path_buf();
    let effects_dir =
        contents.join("Helpers/AetherFlowPluginSandbox.app/Contents/Resources/Effects");
    let gpu_id = BUILTIN_COLOR_GAIN_ID.to_owned();
    reset_cpu_effect_worker_stats();

    // Use a temporary developer package copy for tamper cases. That preserves
    // the signed bundled resources while still testing strict enrollment of
    // the caller's installed package bytes.
    let temp = std::env::temp_dir().join(format!("aetherflow-strict-gpu-{}", std::process::id()));
    let package = temp.join("external-color-gain");
    let source_package = effects_dir.join("external-color-gain");
    fs::create_dir_all(&package)?;
    for name in ["aetherflow-effect.json", "external_color_gain.wgsl"] {
        fs::copy(source_package.join(name), package.join(name))?;
    }
    let missing_root = temp.join("missing");
    fs::create_dir_all(&missing_root)?;
    configure_external_effects(&missing_root, BTreeSet::new())?;
    let mut missing_image = Image {
        role: ImageRole::Color,
        width: 1,
        height: 1,
        time: Time::new(0, 24)?,
        pixels: vec![[0.05, 0.1, 0.15, 0.5]],
    };
    let missing_error = gpu_effects::apply_effect(
        &mut missing_image,
        &default_effect(BUILTIN_COLOR_GAIN_ID),
        false,
        32,
        &|| false,
    )
    .err()
    .ok_or("missing GPU package unexpectedly rendered")?;
    if !missing_error.to_string().contains("GPU_EFFECT_UNAVAILABLE") {
        return Err(format!("missing GPU package returned wrong error: {missing_error}").into());
    }

    // Installation and discovery do not imply trust. The GPU resource loader
    // must refuse a valid bundled shader while its package is disabled.
    let plugins = configure_external_effects(&temp, BTreeSet::new())?;
    let plugin = plugins
        .iter()
        .find(|plugin| plugin.manifest.id == gpu_id)
        .ok_or("bundled GPU package missing")?;
    if load_gpu_effect_shader(plugin).is_ok() {
        return Err("disabled GPU package unexpectedly loaded".into());
    }

    // An enabled package still fails closed for a missing shader and for bytes
    // that differ from the exact enrolled source in a strict build.
    let plugins = configure_external_effects(&temp, BTreeSet::from([gpu_id.clone()]))?;
    let plugin = plugins
        .iter()
        .find(|plugin| plugin.manifest.id == gpu_id)
        .ok_or("trusted GPU package missing")?;
    let shader_path = plugin
        .manifest_path
        .parent()
        .ok_or("GPU package has no parent")?
        .join(
            plugin
                .manifest
                .gpu
                .as_ref()
                .ok_or("GPU descriptor missing")?
                .shader_path
                .as_str(),
        );
    let original_shader = fs::read(&shader_path)?;
    fs::remove_file(&shader_path)?;
    if load_gpu_effect_shader(plugin).is_ok() {
        return Err("missing GPU shader unexpectedly loaded".into());
    }
    fs::write(&shader_path, &original_shader)?;
    fs::write(&shader_path, b"// tampered enrolled shader\n")?;
    if load_gpu_effect_shader(plugin).is_ok() {
        return Err("tampered GPU shader unexpectedly loaded".into());
    }
    fs::write(&shader_path, &original_shader)?;
    let shader = load_gpu_effect_shader(plugin)?;
    if shader.as_bytes() != original_shader {
        return Err("accepted GPU shader differs from the package bytes".into());
    }

    // Exercise the same public GPU effect entry point used by the renderer.
    // A correct output and report prove the enabled package reached WGSL
    // dispatch. The process-worker counters must remain at zero throughout.
    reset_cpu_effect_worker_stats();
    let mut image = Image {
        role: ImageRole::Color,
        width: 1,
        height: 1,
        time: Time::new(0, 24)?,
        pixels: vec![[0.05, 0.1, 0.15, 0.5]],
    };
    let mut effect = default_effect(BUILTIN_COLOR_GAIN_ID);
    effect.params.insert("amount".into(), 2.0);
    let report = gpu_effects::apply_effect(&mut image, &effect, false, 32, &|| false)?;
    let expected = [0.1, 0.2, 0.3, 0.5];
    if image.pixels.len() != 1
        || image.pixels[0]
            .iter()
            .zip(expected)
            .any(|(actual, expected)| (actual - expected).abs() > 1.0e-5)
        || report.effect_passes != 1
        || !report.effects.iter().any(|id| id == BUILTIN_COLOR_GAIN_ID)
    {
        return Err(format!(
            "public GPU renderer output/report mismatch: {:?}, {:?}",
            image.pixels, report
        )
        .into());
    }
    let worker_stats = cpu_effect_worker_stats();
    if worker_stats.successful_starts != 0 || worker_stats.successful_requests != 0 {
        return Err(format!("GPU effect launched a process worker: {worker_stats:?}").into());
    }
    fs::remove_dir_all(&temp)?;
    println!(
        "STRICT_GPU_RUNTIME_PASS: enabled GPU dispatch + disabled/missing/tampered refusal; worker starts=0 requests=0; adapter={} passes={}",
        report.adapter, report.effect_passes
    );
    Ok(())
}
