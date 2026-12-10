use aetherflow_headless::particle_core::ParticleId;
use aetherflow_headless::{document::*, editor, effects};

static EXTERNAL_RUNTIME_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

fn appearance() -> ParticleAppearanceV1 {
    ParticleAppearanceV1 {
        size_multiplier: [0.0, 2.0],
        rotation_degrees: [-90.0, 90.0],
        color_multiplier_min: [0.0, 0.25, 0.5],
        color_multiplier_max: [2.0, 1.0, 1.5],
    }
}

#[test]
fn particle_appearance_uses_independent_stable_particle_id_channels() {
    let config = appearance();
    let id = ParticleId {
        seed: 73,
        emitter_id: 1,
        event_kind: 1,
        event_id: 0,
        ordinal: 19,
    };
    let first = config.sample(id);
    assert_eq!(first, config.sample(id));
    assert!((0.0..=2.0).contains(&first.size_multiplier));
    assert!((-90.0..=90.0).contains(&first.rotation_degrees));
    assert!(first.color_multiplier[0] >= 0.0 && first.color_multiplier[0] <= 2.0);

    let mut size_only_changed = config;
    size_only_changed.size_multiplier = [1.0, 3.0];
    let second = size_only_changed.sample(id);
    assert_ne!(first.size_multiplier, second.size_multiplier);
    assert_eq!(first.rotation_degrees, second.rotation_degrees);
    assert_eq!(first.color_multiplier, second.color_multiplier);

    let other_id = ParticleId { ordinal: 20, ..id };
    assert_ne!(first, config.sample(other_id));
}

#[test]
fn disabled_particle_appearance_roundtrips_and_can_be_reenabled() {
    let mut doc = editor::blank();
    let effect = effects::default_effect("particles");
    let mut effect = effect;
    effect.params.insert("particle_system_version".into(), 1.0);
    effect.enabled = false;
    effect.particle_appearance = Some(appearance());
    doc.composition_mut().layers[0].effects = vec![effect];
    doc.required_features.push("particle-appearance.v1".into());
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "color-effects.v1");
    doc.validate().unwrap();

    let serialized = doc.serialize().unwrap();
    let mut reopened: Document = serde_json::from_slice(&serialized).unwrap();
    let reopened_effect = &mut reopened.composition_mut().layers[0].effects[0];
    assert!(!reopened_effect.enabled);
    assert_eq!(reopened_effect.particle_appearance, Some(appearance()));
    reopened_effect.enabled = true;
    reopened.validate().unwrap();
}

#[test]
fn appearance_requires_its_feature_and_rejects_malformed_ranges() {
    let mut doc = editor::blank();
    let mut effect = effects::default_effect("particles");
    effect.params.insert("particle_system_version".into(), 1.0);
    effect.particle_appearance = Some(appearance());
    doc.composition_mut().layers[0].effects = vec![effect];
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "color-effects.v1");
    assert_eq!(doc.validate().unwrap_err().code, "MISSING_FEATURE");

    doc.required_features.push("particle-appearance.v1".into());
    doc.composition_mut().layers[0].effects[0]
        .particle_appearance
        .as_mut()
        .unwrap()
        .rotation_degrees = [90.0, -90.0];
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_VALUE");
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn appearance_samples_match_host_and_gpu_render_path() {
    use aetherflow_headless::{
        gpu_context,
        gpu_particles::{self, ParticleDrawInstance},
        plugin_api::{self, GPU_PARTICLE_RENDER_KIND},
    };
    let _guard = EXTERNAL_RUNTIME_TEST_LOCK.lock().unwrap();
    let id = "com.aetherflow.builtin.particles";
    let mut effect = effects::default_effect("particles");
    for (key, value) in [
        ("particle_system_version", 1.0),
        ("emitter_shape", 0.0),
        ("emission_mode", 1.0),
        ("burst_count", 7.0),
        ("burst_time", 0.25),
        ("lifetime", 3.0),
        ("velocity_x", 0.0),
        ("velocity_y", 0.0),
        ("sprite_size", 2.5),
        ("seed", 53.0),
    ] {
        effect.params.insert(key.into(), value);
    }
    effect.particle_appearance = Some(ParticleAppearanceV1 {
        size_multiplier: [0.5, 1.5],
        rotation_degrees: [-30.0, 45.0],
        color_multiplier_min: [0.3, 0.5, 0.7],
        color_multiplier_max: [1.7, 1.2, 1.4],
    });
    let time = Time::new(7, 12).unwrap();
    let input = || aetherflow_headless::render::Image {
        role: aetherflow_headless::render::ImageRole::Color,
        width: 31,
        height: 23,
        time,
        pixels: vec![[0.15, 0.08, 0.03, 0.4]; 31 * 23],
    };
    let registry = gpu_test_support::GpuRegistry::new(&[id]);
    registry.disable();
    let mut host = input();
    effects::try_apply_precision(&mut host, std::slice::from_ref(&effect), false).unwrap();
    assert_eq!(
        host.pixels[0], [0.0; 4],
        "particle generator replaces its input"
    );

    registry.enable(&[id]);
    let plugin = plugin_api::external_effect_plugins()
        .into_iter()
        .map(|(plugin, _)| plugin)
        .find(|plugin| {
            plugin.manifest.id == id
                && plugin.manifest.implementation.kind == GPU_PARTICLE_RENDER_KIND
        })
        .unwrap();
    let shader = plugin_api::load_gpu_effect_shader(&plugin).unwrap();
    let context = gpu_context::shared().unwrap();
    let system = effects::particle_system_for_effect(&effect, 31, 23).unwrap();
    let frame = system.sample_at(time, None).unwrap();
    let config = effect.particle_appearance.unwrap();
    let instances = frame
        .particles
        .iter()
        .filter_map(|state| state.sample_at(time).unwrap())
        .map(|sample| {
            let appearance = config.sample(sample.id).quantized_for_worker();
            let size = effects::parameter(&effect, "sprite_size") as f32
                * appearance.size_multiplier as f32;
            ParticleDrawInstance {
                center: [sample.position[0] as f32, sample.position[1] as f32],
                half_size: [size; 2],
                rotation_radians: (appearance.rotation_degrees.to_radians()) as f32,
                opacity: 1.0,
                color_multiplier: appearance.color_multiplier.map(|value| value as f32),
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                sprite_layer: 0,
                uses_sprite: false,
                pixel_center_clip: None,
                pixel_center_clip_legacy_uv: false,
            }
        })
        .collect::<Vec<_>>();
    let (gpu, report) = gpu_particles::draw(
        &context,
        &shader,
        &input(),
        &instances,
        None,
        false,
        32,
        &|| false,
    )
    .unwrap();
    assert_eq!(report.particle_count, instances.len());
    let resident_input = input();
    let resident_template =
        aetherflow_headless::gpu_frame::GpuFrame::upload_image(&resident_input, 32, false).unwrap();
    let (resident_output, resident_report) = gpu_particles::draw_frame(
        &resident_template,
        &shader,
        &instances,
        None,
        false,
        32,
        &|| false,
    )
    .unwrap();
    assert_eq!(resident_report.particle_count, instances.len());
    assert_eq!(resident_report.readback_bytes, 0);
    assert!(resident_report.upload_bytes < (31 * 23 * 16) as u64);
    let resident_gpu = resident_output.readback_image().unwrap();
    assert_eq!(resident_gpu.pixels, gpu.pixels);
    for (pixel_index, (actual, expected)) in gpu
        .pixels
        .iter()
        .flatten()
        .zip(host.pixels.iter().flatten())
        .enumerate()
    {
        assert!(
            (actual - expected).abs() < 3e-6,
            "GPU mismatch at pixel {}, component {}: {actual} != {expected}",
            pixel_index / 4,
            pixel_index % 4,
        );
    }
    registry.disable();
}
