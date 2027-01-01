use aetherflow_headless::{
    document::{PathGeometryV1, ProjectItem, Shape, Time, Transform},
    editor, effects, plugin_api, render,
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

fn assert_gpu_matches_reference(doc: &aetherflow_headless::document::Document, time: Time) {
    let expected = render::at_time(doc, time).unwrap();
    let actual = render::at_time_gpu_cancelable(doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(
        (actual.width, actual.height, actual.time),
        (expected.width, expected.height, time)
    );
    assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
    for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() < 0.015,
                "pixel {index}, channel {channel}: GPU {} != CPU {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

struct TempImage(PathBuf);

impl Drop for TempImage {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn temp_image() -> TempImage {
    let root = std::env::temp_dir();
    let path = loop {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let candidate = root.join(format!(
            "aetherflow-gpu-raster-{}-{id}.png",
            std::process::id()
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => break candidate,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create temporary raster: {error}"),
        }
    };
    let pixels = image::RgbaImage::from_raw(
        3,
        2,
        vec![
            255, 0, 0, 255, 0, 255, 0, 192, 0, 0, 255, 128, 40, 80, 120, 64, 200, 120, 20, 255,
            100, 60, 220, 160,
        ],
    )
    .unwrap();
    pixels.save(&path).unwrap();
    TempImage(path)
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gpu_raster_layer_keeps_affine_then_composition_space_wave_order() {
    let _lock = TEST_LOCK.lock().unwrap();
    let raster = temp_image();
    let replacement = plugin_api::external_replacement_for_legacy_effect("wave").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[replacement]);

    let mut doc = editor::blank();
    doc.composition_mut().width = 9;
    doc.composition_mut().height = 7;
    let layer_id = doc.composition().layers[0].id.clone();
    let asset_id = "raster-fixture".to_owned();
    doc.assets.push(ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        path: Some(raster.0.to_string_lossy().into_owned()),
        duration: None,
        id: asset_id.clone(),
        name: "Raster parity fixture".into(),
        kind: "image".into(),
        size: [3.0, 2.0],
        color_linear: [1.0; 4],
    });
    let mut wave = effects::default_effect("wave");
    wave.amount = 1.25;
    wave.params.insert("scale".into(), 2.75);
    wave.params.insert("speed".into(), 0.0);
    wave.params.insert("seed".into(), 19.0);
    let layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    layer.source = Some(asset_id);
    layer.size = [4.5, 3.0];
    layer.position = [2.25, 1.75];
    layer.opacity = 0.72;
    layer.transform = Transform {
        rotation: 23.0,
        scale: [1.25, 0.8],
        anchor: [0.75, 0.5],
    };
    layer.effects = vec![wave.clone()];
    doc.required_features.push("project-items.v1".into());
    editor::feature(&mut doc, "project-items.v1");
    editor::feature(&mut doc, "media-sources.v1");
    doc.required_features.push("image-effects.v1".into());
    doc.required_features.push("color-effects.v1".into());
    editor::feature(&mut doc, "transform-2d.v1");
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "color-effects.v1");
    doc.validate().unwrap();

    let time = Time::new(7, 24).unwrap();
    let mut cpu_doc = doc.clone();
    cpu_doc.composition_mut().layers[0].effects.clear();
    registry.disable();
    let mut expected = render::at_time(&cpu_doc, time).unwrap();
    effects::try_apply_precision(&mut expected, std::slice::from_ref(&wave), false).unwrap();

    registry.enable(&[replacement]);
    let actual = render::at_time(&doc, time).unwrap();
    assert_eq!((actual.width, actual.height, actual.time), (9, 7, time));
    assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
    for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() < 2.0e-4,
                "pixel {index}, channel {channel}: GPU {} != CPU {}",
                actual[channel],
                expected[channel]
            );
        }
    }
    registry.disable();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gpu_layer_particle_effect_rasterizes_resident_without_worker() {
    let _lock = TEST_LOCK.lock().unwrap();
    const PARTICLES: &str = "com.aetherflow.builtin.particles";
    let registry = gpu_test_support::GpuRegistry::new(&[PARTICLES]);
    let mut doc = editor::blank();
    doc.composition_mut().width = 8;
    doc.composition_mut().height = 8;
    editor::feature(&mut doc, "color-effects.v1");
    editor::feature(&mut doc, "image-effects.v1");
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = None;
    layer.size = [8.0, 8.0];
    layer.position = [0.0, 0.0];
    layer.color_linear = [0.2, 0.4, 0.8, 1.0];
    layer.tracks.clear();
    let mut particles = effects::default_effect("particles");
    particles.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emitter_shape", 0.0),
            ("emission_mode", 1.0),
            ("burst_count", 1.0),
            ("burst_time", 0.0),
            ("lifetime", 1.0),
            ("velocity_x", 0.0),
            ("velocity_y", 0.0),
            ("sprite_size", 2.0),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value)),
    );
    layer.effects.push(particles);
    let time = Time::new(1, 2).unwrap();
    registry.enable(&[PARTICLES]);
    plugin_api::reset_cpu_effect_worker_stats();
    render::reset_cpu_pixel_path_counters();
    aetherflow_headless::gpu_particles::clear_reports();
    let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!((actual.width, actual.height), (8, 8));
    let center = actual.pixels[4 * 8 + 4];
    assert!(
        center[3] > 0.99,
        "particle center was not rasterized: {center:?}"
    );
    assert_eq!(actual.pixels[0], [0.0; 4]);
    let stats = plugin_api::cpu_effect_worker_stats();
    assert_eq!(stats.successful_starts, 0);
    assert_eq!(stats.successful_requests, 0);
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default()
    );
    let reports = aetherflow_headless::gpu_particles::take_reports();
    assert!(!reports.is_empty());
    assert!(reports.iter().all(|report| report.readback_bytes == 0));
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gpu_layer_particle_image_sprite_uses_resident_texture_array() {
    let _lock = TEST_LOCK.lock().unwrap();
    const PARTICLES: &str = "com.aetherflow.builtin.particles";
    let registry = gpu_test_support::GpuRegistry::new(&[PARTICLES]);
    let root = std::env::temp_dir();
    let path = root.join(format!(
        "aetherflow-gpu-particle-sprite-{}-{}.png",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .save(&path)
        .unwrap();
    let _sprite = TempImage(path.clone());

    let mut doc = editor::blank();
    doc.composition_mut().width = 16;
    doc.composition_mut().height = 16;
    editor::feature(&mut doc, "color-effects.v1");
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "project-items.v1");
    editor::feature(&mut doc, "media-sources.v1");
    editor::feature(&mut doc, "particle-sprites.v1");
    doc.assets.push(ProjectItem {
        id: "red-sprite".into(),
        name: "Red sprite".into(),
        kind: "image".into(),
        path: Some(path.to_string_lossy().into_owned()),
        size: [2.0, 2.0],
        color_linear: [1.0, 0.0, 0.0, 1.0],
        path_geometry: None,
        primitive: None,
        shape: None,
        duration: None,
    });
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = None;
    layer.size = [16.0, 16.0];
    layer.position = [0.0, 0.0];
    layer.tracks.clear();
    let mut particles = effects::default_effect("particles");
    particles.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emitter_shape", 0.0),
            ("emission_mode", 1.0),
            ("burst_count", 1.0),
            ("burst_time", 0.0),
            ("lifetime", 3.0),
            ("velocity_x", 0.0),
            ("velocity_y", 0.0),
            ("sprite_size", 6.0),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value)),
    );
    particles.sprite_source = Some(aetherflow_headless::document::ParticleSpriteSource::Image {
        asset_id: "red-sprite".into(),
    });
    layer.effects.push(particles);
    doc.validate().unwrap();

    let time = Time::new(1, 2).unwrap();
    registry.enable(&[PARTICLES]);
    plugin_api::reset_cpu_effect_worker_stats();
    render::reset_cpu_pixel_path_counters();
    aetherflow_headless::gpu_particles::clear_reports();
    let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    let red_pixels = actual
        .pixels
        .iter()
        .filter(|pixel| pixel[0] > 0.9 && pixel[1] < 0.01 && pixel[2] < 0.01)
        .count();
    assert!(
        red_pixels > 0,
        "resident precomposition sprite was not drawn"
    );
    let stats = plugin_api::cpu_effect_worker_stats();
    assert_eq!(stats.successful_starts, 0);
    assert_eq!(stats.successful_requests, 0);
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default()
    );
    let reports = aetherflow_headless::gpu_particles::take_reports();
    assert!(!reports.is_empty());
    assert!(reports.iter().all(|report| report.readback_bytes == 0));
    registry.disable();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gpu_layer_particle_precomp_sprite_stays_resident() {
    let _lock = TEST_LOCK.lock().unwrap();
    const PARTICLES: &str = "com.aetherflow.builtin.particles";
    let registry = gpu_test_support::GpuRegistry::new(&[PARTICLES]);
    let mut doc = editor::blank();
    doc.composition_mut().width = 8;
    doc.composition_mut().height = 8;
    editor::feature(&mut doc, "particle-sprites.v1");
    editor::feature(&mut doc, "linear-tracks.v1");
    editor::feature(&mut doc, "composition-instances.v1");
    editor::feature(&mut doc, "color-effects.v1");
    editor::feature(&mut doc, "image-effects.v1");

    let mut sprite_composition = doc.composition().clone();
    sprite_composition.id = "red-sprite-composition".into();
    sprite_composition.name = "Red sprite composition".into();
    sprite_composition.width = 2;
    sprite_composition.height = 2;
    sprite_composition.fps = Time::new(24, 1).unwrap();
    sprite_composition.duration = Time::new(1, 1).unwrap();
    let sprite_layer = &mut sprite_composition.layers[0];
    sprite_layer.id = "red-sprite-layer".into();
    sprite_layer.source = None;
    sprite_layer.size = [2.0, 2.0];
    sprite_layer.position = [0.0, 0.0];
    sprite_layer.color_linear = [1.0, 0.0, 0.0, 1.0];
    sprite_layer.tracks = vec![aetherflow_headless::document::Track {
        property: "opacity".into(),
        interpolation: "linear".into(),
        keys: vec![
            aetherflow_headless::document::Key {
                tangents: None,
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!(0.0),
            },
            aetherflow_headless::document::Key {
                tangents: None,
                time: Time::new(1, 24).unwrap(),
                value: serde_json::json!(1.0),
            },
        ],
    }];
    sprite_layer.effects.clear();
    sprite_composition.layer_order = vec![sprite_layer.id.clone()];
    doc.compositions.push(sprite_composition);

    let layer = &mut doc.composition_mut().layers[0];
    layer.source = None;
    layer.size = [8.0, 8.0];
    layer.position = [0.0, 0.0];
    layer.tracks.clear();
    let mut particles = effects::default_effect("particles");
    particles.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emitter_shape", 0.0),
            ("emission_mode", 1.0),
            ("burst_count", 1.0),
            ("burst_time", 0.0),
            ("lifetime", 3.0),
            ("velocity_x", 0.0),
            ("velocity_y", 0.0),
            ("sprite_size", 6.0),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value)),
    );
    particles.sprite_source = Some(
        aetherflow_headless::document::ParticleSpriteSource::Precomp {
            composition_id: "red-sprite-composition".into(),
            frame_mode: aetherflow_headless::document::ParticlePrecompFrameMode::Fixed { frame: 1 },
            start_frame: None,
            end_frame_exclusive: None,
        },
    );
    layer.effects.push(particles);
    // The same precomposition supplies alpha-weighted birth positions. This
    // asserts the renderer samples its resident child frame rather than
    // converting the child into a CPU image for the CDF.
    let mut emitter_source = layer.clone();
    emitter_source.id = "precomp-alpha-emitter-source".into();
    emitter_source.source = Some("red-sprite-composition".into());
    emitter_source.visible = false;
    emitter_source.effects.clear();
    emitter_source.modifiers.clear();
    emitter_source.size = [2.0, 2.0];
    doc.composition_mut().layers.push(emitter_source);
    doc.composition_mut()
        .layer_order
        .push("precomp-alpha-emitter-source".into());
    let emitter_target = &mut doc.composition_mut().layers[0];
    emitter_target.effects[0].emitter_source =
        Some(aetherflow_headless::document::ParticleEmitterSource {
            source_layer_id: "precomp-alpha-emitter-source".into(),
            sampling: aetherflow_headless::document::ParticleEmitterSampling::AlphaWeighted,
            precomp_frame: Some(
                aetherflow_headless::document::ParticleEmitterFramePolicy::Fixed { frame: 1 },
            ),
        });
    emitter_target.effects[0]
        .params
        .insert("emitter_shape".into(), 3.0);
    editor::feature(&mut doc, "particle-image-emitter.v1");
    editor::feature(&mut doc, "particle-precomp-emitter.v1");
    doc.validate().unwrap();

    registry.enable(&[PARTICLES]);
    aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
    render::reset_cpu_pixel_path_counters();
    aetherflow_headless::gpu_particles::clear_reports();
    let actual = render::at_time_gpu_cancelable(&doc, Time::new(1, 2).unwrap(), &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert!(
        actual
            .pixels
            .iter()
            .any(|pixel| pixel[0] > 0.9 && pixel[1] < 0.01 && pixel[2] < 0.01),
        "precomposition sprite did not reach the resident particle atlas"
    );
    let stats = aetherflow_headless::plugin_api::cpu_effect_worker_stats();
    assert_eq!(stats.successful_starts, 0);
    assert_eq!(stats.successful_requests, 0);
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default()
    );
    let reports = aetherflow_headless::gpu_particles::take_reports();
    assert!(!reports.is_empty());
    assert!(reports.iter().all(|report| report.readback_bytes == 0));
    registry.disable();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gpu_modifier_expansion_matches_cpu_reference_without_cpu_render_work() {
    let _lock = TEST_LOCK.lock().unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[]);
    let mut doc = editor::blank();
    editor::feature(&mut doc, "layer-modifiers.v1");
    doc.composition_mut().width = 64;
    doc.composition_mut().height = 64;
    let layer = &mut doc.composition_mut().layers[0];
    layer.position = [10.0, 10.0];
    layer.size = [4.0, 4.0];
    layer.tracks.clear();
    layer.color_linear = [0.25, 0.75, 0.5, 1.0];
    layer.opacity = 1.0;
    layer.effects.clear();
    let mut array = aetherflow_headless::modifiers::Modifier::new("array", "native-array".into());
    array.values.insert("x".into(), 10.0);
    layer.modifiers.push(array);
    doc.validate().unwrap();

    let time = Time::new(0, 1).unwrap();
    let expected = render::at_time(&doc, time).unwrap();
    registry.enable(&[]);
    render::reset_cpu_pixel_path_counters();
    let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(
        (actual.width, actual.height),
        (expected.width, expected.height)
    );
    for (index, (gpu, cpu)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
        for channel in 0..4 {
            assert!(
                (gpu[channel] - cpu[channel]).abs() <= 0.015,
                "pixel {index}, channel {channel}: resident modifier GPU {} != CPU {}",
                gpu[channel],
                cpu[channel]
            );
        }
    }
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default()
    );
    registry.disable();
}

#[test]
#[ignore = "requires a native GPU; validates uniform-generated solid source pixels in the production renderer"]
fn gpu_solid_source_is_generated_and_premultiplied_on_gpu() {
    let _lock = TEST_LOCK.lock().unwrap();
    let mut doc = editor::blank();
    doc.composition_mut().width = 8;
    doc.composition_mut().height = 6;
    aetherflow_headless::precision::set(&mut doc, 32).unwrap();
    let layer = &mut doc.composition_mut().layers[0];
    layer.position = [0.0, 0.0];
    layer.size = [8.0, 6.0];
    layer.tracks.clear();
    layer.effects.clear();
    layer.color_linear = [0.6, 0.3, 0.8, 0.5];
    layer.opacity = 0.25;
    doc.validate().unwrap();

    let time = Time::new(3, 24).unwrap();
    let expected = [0.075f32, 0.0375, 0.1, 0.125];
    let cpu = render::at_time(&doc, time).unwrap();
    for (index, pixel) in cpu.pixels.iter().enumerate() {
        for channel in 0..4 {
            assert!(
                (pixel[channel] - expected[channel]).abs() < 1.0e-6,
                "independent solid expectation differs at pixel {index}, channel {channel}: {pixel:?}"
            );
        }
    }

    render::reset_cpu_pixel_path_counters();
    aetherflow_headless::gpu_frame::reset_cpu_image_upload_calls();
    let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!((actual.width, actual.height, actual.time), (8, 6, time));
    for (index, pixel) in actual.pixels.iter().enumerate() {
        for channel in 0..4 {
            assert!(
                (pixel[channel] - expected[channel]).abs() < 1.0e-6,
                "GPU solid source differs at pixel {index}, channel {channel}: {pixel:?}"
            );
        }
    }
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default(),
        "solid source generation must not materialize/upload CPU pixels"
    );
    assert_eq!(
        aetherflow_headless::gpu_frame::cpu_image_upload_calls(),
        0,
        "solid source generation must not call GpuFrame::upload_image"
    );
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gpu_viewport_rerasterizes_scaled_raster_and_shape_without_cpu_pixel_paths() {
    let _lock = TEST_LOCK.lock().unwrap();
    let raster = temp_image();
    let time = Time::new(1, 2).unwrap();
    let origin = [0.5, 0.25];
    let scale = 1.5;
    let size = [12, 9];

    let mut raster_doc = editor::blank();
    raster_doc.composition_mut().width = 8;
    raster_doc.composition_mut().height = 6;
    editor::feature(&mut raster_doc, "project-items.v1");
    editor::feature(&mut raster_doc, "media-sources.v1");
    raster_doc.assets.push(ProjectItem {
        id: "viewport-raster".into(),
        name: "Viewport raster".into(),
        kind: "image".into(),
        path: Some(raster.0.to_string_lossy().into_owned()),
        size: [3.0, 2.0],
        color_linear: [1.0; 4],
        path_geometry: None,
        primitive: None,
        shape: None,
        duration: None,
    });
    let raster_layer = &mut raster_doc.composition_mut().layers[0];
    raster_layer.source = Some("viewport-raster".into());
    raster_layer.size = [6.0, 4.0];
    raster_layer.position = [1.0, 1.0];
    raster_layer.tracks.clear();
    assert_viewport_matches_reference(&raster_doc, time, origin, scale, size);

    let mut shape_doc = editor::blank();
    shape_doc.composition_mut().width = 8;
    shape_doc.composition_mut().height = 6;
    editor::feature(&mut shape_doc, "shape-masks.v1");
    let shape_layer = &mut shape_doc.composition_mut().layers[0];
    shape_layer.size = [8.0, 6.0];
    shape_layer.position = [0.0, 0.0];
    shape_layer.color_linear = [0.2, 0.8, 0.35, 1.0];
    shape_layer.shape = Some(Shape {
        kind: "ellipse".into(),
        points: vec![[0.75, 0.5], [7.25, 5.5]],
    });
    assert_viewport_matches_reference(&shape_doc, time, origin, scale, size);
}

fn assert_viewport_matches_reference(
    doc: &aetherflow_headless::document::Document,
    time: Time,
    origin: [f64; 2],
    scale: f64,
    size: [u32; 2],
) {
    let expected = render::viewport(doc, time, origin, scale, size).unwrap();
    render::reset_cpu_pixel_path_counters();
    let actual = render::viewport_gpu_cancelable(doc, time, origin, scale, size, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!((actual.width, actual.height), (size[0], size[1]));
    for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() < 0.02,
                "viewport pixel {index}, channel {channel}: GPU {} != CPU {}",
                actual[channel],
                expected[channel]
            );
        }
    }
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default()
    );
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gpu_timeline_renders_solid_shape_layer_through_resident_vector_path() {
    let mut doc = editor::blank();
    let composition = doc.composition_mut();
    composition.width = 64;
    composition.height = 48;
    composition.layers.retain(|layer| layer.id == "solid-blue");
    composition.layer_order = vec!["solid-blue".into()];
    let layer = composition.layers.first_mut().unwrap();
    layer.position = [0.0, 0.0];
    layer.size = [64.0, 48.0];
    layer.color_linear = [0.2, 0.4, 0.8, 1.0];
    layer.shape = Some(Shape {
        kind: "rectangle".into(),
        points: vec![[8.0, 6.0], [56.0, 42.0]],
    });
    editor::feature(&mut doc, "shape-masks.v1");
    doc.validate().unwrap();
    assert_gpu_matches_reference(&doc, Time::new(0, 1).unwrap());
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gpu_timeline_renders_cubic_path_fill_then_stroke_resident() {
    let mut doc = editor::blank();
    doc.composition_mut().width = 64;
    doc.composition_mut().height = 48;
    let path_id = "gpu-cubic-path";
    doc.assets.push(ProjectItem {
        path_geometry: Some(PathGeometryV1 {
            version: 1,
            geometry_modifiers: vec![],
            closed: true,
            points: vec![
                [10.0, 38.0],
                [10.0, 38.0],
                [10.0, 15.0],
                [32.0, 8.0],
                [54.0, 8.0],
                [54.0, 8.0],
                [54.0, 38.0],
                [54.0, 38.0],
                [54.0, 38.0],
            ],
        }),
        primitive: None,
        shape: None,
        path: None,
        duration: None,
        id: path_id.into(),
        name: "GPU cubic path".into(),
        kind: "solid".into(),
        size: [64.0, 48.0],
        color_linear: [0.8, 0.2, 0.1, 1.0],
    });
    let (_, command) = editor::instance(&doc, path_id).unwrap();
    let aetherflow_headless::session::Command::ReplaceDocument { document } = command else {
        panic!("path instancing must return an atomic document replacement")
    };
    doc = document;
    doc.composition_mut()
        .layers
        .retain(|layer| layer.source.as_deref() == Some(path_id));
    let layer_id = doc.composition().layers[0].id.clone();
    doc.composition_mut().layer_order = vec![layer_id.clone()];
    let layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    layer.position = [0.0, 0.0];
    layer.path_style.as_mut().unwrap().stroke.enabled = true;
    layer.path_style.as_mut().unwrap().stroke.width = 2.0;
    layer.path_style.as_mut().unwrap().stroke.color_linear = Some([0.1, 0.9, 0.3, 1.0]);
    doc.validate().unwrap();
    assert_gpu_matches_reference(&doc, Time::new(0, 1).unwrap());
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gpu_adjustment_affects_only_layers_below_and_respects_opacity() {
    let _lock = TEST_LOCK.lock().unwrap();
    let invert = plugin_api::external_replacement_for_legacy_effect("invert").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[invert]);
    registry.enable(&[invert]);

    let mut doc = editor::blank();
    editor::feature(&mut doc, "adjustment-layers.v1");
    editor::feature(&mut doc, "color-effects.v1");
    let comp = doc.composition_mut();
    comp.width = 4;
    comp.height = 2;
    let base = &mut comp.layers[0];
    base.size = [4., 2.];
    base.position = [0., 0.];
    base.color_linear = [0.2, 0.4, 0.8, 1.];
    let mut adjustment = base.clone();
    adjustment.id = "adjustment".into();
    adjustment.kind = "adjustment".into();
    adjustment.opacity = 0.5;
    adjustment.effects = vec![effects::default_effect("invert")];

    let mut foreground = base.clone();
    foreground.id = "foreground".into();
    foreground.size = [2., 2.];
    foreground.color_linear = [1., 0., 0., 1.];
    comp.layer_order
        .extend([adjustment.id.clone(), foreground.id.clone()]);
    comp.layers.extend([adjustment, foreground]);
    editor::materialize_sources(&mut doc).unwrap();
    let doc: aetherflow_headless::document::Document =
        serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
    assert_eq!(
        aetherflow_headless::node_graph::source_output(&doc, "adjustment"),
        None
    );

    let time = Time::new(0, 1).unwrap();
    let check = |doc: &aetherflow_headless::document::Document, divisor, right: [f32; 4]| {
        let image = render::at_time_gpu_preview_cancelable(doc, time, divisor, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert_eq!((image.width, image.height), (4 / divisor, 2 / divisor));
        for (index, pixel) in image.pixels.iter().enumerate() {
            let expected = if index % (image.width as usize) < (image.width / 2) as usize {
                [1., 0., 0., 1.]
            } else {
                right
            };
            for (actual, expected) in pixel.iter().zip(expected) {
                assert!(
                    (actual - expected).abs() < 0.012,
                    "{pixel:?} differs from expected channel {expected}"
                );
            }
        }
    };
    check(&doc, 1, [0.5, 0.5, 0.5, 1.]);
    check(&doc, 2, [0.5, 0.5, 0.5, 1.]);

    let mut hidden = doc;
    hidden.composition_mut().layers[1].visible = false;
    check(&hidden, 1, [0.2, 0.4, 0.8, 1.]);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gpu_masked_adjustment_respects_transformed_coverage_order_and_proxy() {
    let _lock = TEST_LOCK.lock().unwrap();
    let invert = plugin_api::external_replacement_for_legacy_effect("invert").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[invert]);
    registry.enable(&[invert]);
    let mut doc = editor::blank();
    for feature in ["adjustment-layers.v1", "masked-adjustment-layers.v1", "shape-masks.v1", "color-effects.v1"] {
        editor::feature(&mut doc, feature);
    }
    let comp = doc.composition_mut();
    comp.width = 64;
    comp.height = 32;
    let base = &mut comp.layers[0];
    base.size = [64.,32.];
    base.position = [0.,0.];
    base.color_linear = [0.2,0.4,0.8,1.];
    let mut adjustment = base.clone();
    adjustment.id = "adjustment".into();
    adjustment.kind = "adjustment".into();
    adjustment.position = [8.,4.];
    adjustment.size = [40.,24.];
    adjustment.opacity = 0.5;
    adjustment.effects = vec![effects::default_effect("invert")];
    adjustment.masks = serde_json::from_value(serde_json::json!([
        {"shape":{"kind":"rectangle","points":[[8,4],[24,20]]},"mode":"add","enabled":true,"inverted":false,"opacity":0.5},
        {"shape":{"kind":"rectangle","points":[[16,8],[20,16]]},"mode":"subtract","enabled":true,"inverted":false}
    ])).unwrap();
    let mut foreground = base.clone();
    foreground.id = "foreground".into();
    foreground.size = [4.,4.];
    foreground.position = [16.,8.];
    foreground.color_linear = [1.,0.,0.,1.];
    comp.layer_order.extend([adjustment.id.clone(), foreground.id.clone()]);
    comp.layers.extend([adjustment, foreground]);
    editor::materialize_sources(&mut doc).unwrap();
    doc.validate().unwrap();
    let doc = aetherflow_headless::document::Document::parse(&doc.serialize().unwrap()).unwrap();
    let time = Time::new(0,1).unwrap();
    let check = |doc: &aetherflow_headless::document::Document, divisor, x:u32, y:u32, expected:[f32;4]| {
        let img = render::at_time_gpu_preview_cancelable(doc,time,divisor,&||false)
            .unwrap().readback_image().unwrap();
        assert_eq!((img.width,img.height),(64/divisor,32/divisor));
        let actual = img.pixels[((y/divisor)*img.width+x/divisor) as usize];
        for (a,b) in actual.iter().zip(expected) {
            assert!((a-b).abs()<0.016,"pixel ({x},{y}) divisor {divisor}: {actual:?}, expected {expected:?}");
        }
    };
    for divisor in [1,2] {
        check(&doc,divisor,18,10,[1.,0.,0.,1.]);  // foreground untouched
        check(&doc,divisor,20,20,[0.35,0.45,0.65,1.]); // opacity product
        check(&doc,divisor,26,16,[0.2,0.4,0.8,1.]); // subtract hole
        check(&doc,divisor,40,16,[0.2,0.4,0.8,1.]); // beyond mask
        let mut reversed = doc.clone();
        reversed.composition_mut().layers[1].masks[0].inverted = true;
        reversed.composition_mut().layers[1].masks[1].enabled = false;
        check(&reversed,divisor,20,20,[0.2,0.4,0.8,1.]);
        check(&reversed,divisor,40,16,[0.35,0.45,0.65,1.]);
        check(&reversed,divisor,54,16,[0.2,0.4,0.8,1.]); // inverted constrained to footprint
        let mut unmasked = doc.clone();
        unmasked.composition_mut().layers[1].masks.clear();
        let mut disabled = doc.clone();
        disabled.composition_mut().layers[1].masks.iter_mut().for_each(|m|m.enabled=false);
        let read = |d| render::at_time_gpu_preview_cancelable(d,time,divisor,&||false)
            .unwrap().readback_image().unwrap().pixels;
        assert_eq!(read(&unmasked),read(&disabled));
    }
    // Reuse the same native fixture with a moving closed path and three
    // independent mask controls. Interior samples are far from the edges.
    let mut animated = doc.clone();
    for feature in ["bezier-paths.v1", "mask-identities.v1", "animated-masks.v1"] {
        editor::feature(&mut animated,feature);
    }
    let layer = &mut animated.composition_mut().layers[1];
    layer.masks.truncate(1);
    let path = |left:f64,right:f64| {
        [[left,4.],[right,4.],[right,20.],[left,20.]].into_iter()
            .flat_map(|p| [p,p,p]).collect::<Vec<_>>()
    };
    let first = path(4.,16.);
    let last = path(24.,36.);
    layer.masks[0].id = Some("move".into());
    layer.masks[0].shape.kind = "bezier".into();
    layer.masks[0].shape.points = first.clone();
    let a = |points:Vec<[f64;2]>| points.into_iter().flatten().collect::<Vec<_>>();
    let track = |leaf:&str, first:serde_json::Value,last:serde_json::Value| {
        serde_json::json!({"property":format!("mask/move/{leaf}"),"interpolation":"linear","keys":[
            {"time":Time::new(0,1).unwrap(),"value":first},
            {"time":Time::new(1,1).unwrap(),"value":last}]})
    };
    layer.tracks=serde_json::from_value(serde_json::json!([
        track("path",serde_json::json!(a(first)),serde_json::json!(a(last))),
        track("opacity",serde_json::json!(0.25),serde_json::json!(0.75)),
        track("feather",serde_json::json!(0.),serde_json::json!(1.)),
        track("expansion",serde_json::json!(0.),serde_json::json!(1.))
    ])).unwrap();
    animated.validate().unwrap();
    let animated = aetherflow_headless::document::Document::parse(&animated.serialize().unwrap()).unwrap();
    // A parked viewport must sample the same authored masked-adjustment
    // output, including animated feather and expansion, not a second blur.
    for t in [Time::new(0,1).unwrap(),Time::new(1,2).unwrap(),Time::new(1,1).unwrap()] {
        let full=render::at_time_gpu_preview_cancelable(&animated,t,1,&||false).unwrap().readback_image().unwrap();
        let view=render::viewport_gpu_cancelable(&animated,t,[0.,0.],3.,[192,96],&||false).unwrap().readback_image().unwrap();
        for y in 0..32 {for x in 0..64 {
            let a=full.pixels[y*64+x];let b=view.pixels[(y*3+1)*192+x*3+1];
            for c in 0..4{assert!((a[c]-b[c]).abs()<0.012,"masked adjustment viewport {a:?} {b:?}");}
        }}
    }
    if let Some(path)=std::env::var_os("AF_PARKED_FEATHER_REVIEW_FIXTURE") {
        let mut actual=aetherflow_headless::storage::open(std::path::Path::new(&path)).unwrap();
        actual.active_composition=Some(actual.compositions.iter().find(|c|c.name=="09 Masked Adjustment Layers").unwrap().id.clone());
        let t=Time::new(1,1).unwrap();
        let full=render::at_time_gpu_preview_cancelable(&actual,t,1,&||false).unwrap().readback_image().unwrap();
        let view=render::viewport_gpu_cancelable(&actual,t,[0.,0.],3.,[192,96],&||false).unwrap().readback_image().unwrap();
        for y in 0..32 {for x in 0..64 {
            let a=full.pixels[y*64+x];let b=view.pixels[(y*3+1)*192+x*3+1];
            for c in 0..4{assert!((a[c]-b[c]).abs()<0.012,"actual Review12 adjustment viewport {a:?} {b:?}");}
        }}
    }
    if let Some(path) = std::env::var_os("AF_MASKED_ADJUSTMENT_FIXTURE") {
        std::fs::write(path,animated.serialize().unwrap()).unwrap();
    }
    for divisor in [1,2] {
        let sample = |t, x:u32| {
            let img=render::at_time_gpu_preview_cancelable(&animated,Time::new(t,1).unwrap(),divisor,&||false)
                .unwrap().readback_image().unwrap();
            img.pixels[((16/divisor)*img.width+x/divisor) as usize]
        };
        assert!((sample(0,18)[0]-0.275).abs()<0.016);
        assert!((sample(0,38)[0]-0.2).abs()<0.016);
        assert!((sample(1,18)[0]-0.2).abs()<0.016);
        assert!((sample(1,38)[0]-0.425).abs()<0.016);
    }
}


#[test]
#[ignore = "requires native GPU; editable five-mode artist fixture"]
fn gpu_expanded_blends_layer_fixture_and_legacy_parity() {
    let _lock=TEST_LOCK.lock().unwrap();
    let mut doc=editor::blank();
    editor::feature(&mut doc,"blend-mattes.v1");
    let comp=doc.composition_mut();
    comp.width=640; comp.height=320;
    let base=&mut comp.layers[0];
    base.size=[640.,320.];base.position=[0.,0.];base.color_linear=[0.25,0.75,0.10,1.];
    let base=base.clone();
    let modes=["soft-light","hard-light","color-dodge","color-burn","exclusion"];
    for (i,mode) in modes.iter().enumerate() {
        let mut l=base.clone();
        l.id=format!("expanded-blend-{i}");
        l.name=mode.to_string();
        l.position=[(i*128+16) as f64,40.];l.size=[96.,240.];
        l.color_linear=[0.75,0.25,0.9,1.];l.opacity=0.7;
        l.blend=mode.to_string();l.source=None;
        comp.layer_order.push(l.id.clone());comp.layers.push(l);
    }
    // Older readers cannot silently substitute Normal for a new mode.
    assert!(doc.validate().is_err());
    editor::feature(&mut doc,aetherflow_headless::document::EXPANDED_BLEND_FEATURE);
    editor::materialize_sources(&mut doc).unwrap();
    doc.validate().unwrap();
    let doc=aetherflow_headless::document::Document::parse(&doc.serialize().unwrap()).unwrap();
    let t=Time::new(0,1).unwrap();
    for divisor in [1,2] {
        let img=render::at_time_gpu_preview_cancelable(&doc,t,divisor,&||false).unwrap().readback_image().unwrap();
        let sample=|x:u32,y:u32|img.pixels[((y/divisor)*img.width+x/divisor) as usize];
        let expected=[[0.3375,0.684375,0.20976],[0.5125,0.4875,0.604],[0.775,0.925,0.73],[0.075,0.225,0.03],[0.5125,0.6625,0.604]];
        for (i,expected) in expected.iter().enumerate() {
            let actual=sample((i*128+64) as u32,160);
            for channel in 0..3 { assert!((actual[channel]-expected[channel]).abs()<0.016,"{}: {actual:?}",modes[i]); }
            assert!((actual[3]-1.).abs()<0.001);
        }
        let exterior=sample(4,8);
        for (actual,want) in exterior.iter().zip([0.25,0.75,0.10,1.]) {
            assert!((actual-want).abs()<0.01);
        }
    }
    let mut legacy=doc.clone();
    for (i,l) in legacy.composition_mut().layers.iter_mut().skip(1).enumerate() {
        l.blend=["multiply","screen","overlay","add","subtract"][i].into();
    }
    let read=|d:&aetherflow_headless::document::Document|render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap().pixels;
    let flagged=read(&legacy);
    legacy.required_features.retain(|f|f!=aetherflow_headless::document::EXPANDED_BLEND_FEATURE);
    assert_eq!(flagged,read(&legacy));
    if let Some(path)=std::env::var_os("AF_EXPANDED_BLEND_FIXTURE") {
        std::fs::write(path,doc.serialize().unwrap()).unwrap();
    }
}
