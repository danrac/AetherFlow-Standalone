use std::time::Instant;

use aetherflow_headless::{
    document::{Document, Key, Mask, Shape, Time, Track},
    editor, effects, plugin_api, render,
    workflows::{self, Link, Workflow},
};

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

const MASK_ID: &str = "review-contour-stable-id";
const BLUR_ID: &str = plugin_api::BUILTIN_DIRECTIONAL_BLUR_ID;
const SHADOW_ID: &str = plugin_api::BUILTIN_DROP_SHADOW_ID;

fn rect_path(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
        .into_iter()
        .flat_map(|point| [point, point, point])
        .collect()
}

fn key(seconds: i64, value: serde_json::Value) -> Key {
    Key {
        time: Time::new(seconds, 1).unwrap(),
        value,
        tangents: None,
    }
}

fn path_value(points: Vec<[f64; 2]>) -> serde_json::Value {
    aetherflow_headless::mask_animation::path_value(&Shape {
        kind: "bezier".into(),
        points,
    })
    .unwrap()
}

/// Owned synthetic production-style fixture: no source media or user project
/// state is referenced. The named mask has a fixed-topology animated contour
/// and all four animated mask properties, followed by two shipped GPU effects.
fn mask_effect_document(width: u32, height: u32) -> Document {
    let mut doc = editor::blank();
    for feature in [
        "shape-masks.v1",
        "bezier-paths.v1",
        "mask-identities.v1",
        "animated-masks.v1",
        "image-effects.v1",
        "color-effects.v1",
    ] {
        editor::feature(&mut doc, feature);
    }
    if u64::from(width) * u64::from(height) > aetherflow_headless::document::MAX_PIXELS as u64 {
        editor::feature(&mut doc, "gpu-large-canvas.v1");
    }
    let composition = doc.composition_mut();
    composition.name = format!("Synthetic mask workflow {width}x{height}");
    composition.width = width;
    composition.height = height;
    composition.fps = Time::new(24, 1).unwrap();
    composition.duration = Time::new(3, 2).unwrap();
    let layer = composition.layers.first_mut().expect("blank project layer");
    layer.name = "Masked color field".into();
    layer.size = [width as f64, height as f64];
    layer.position = [0.0, 0.0];
    layer.color_linear = [0.82, 0.18, 0.07, 1.0];

    let x0 = width as f64 * 0.2;
    let y0 = height as f64 * 0.22;
    let x1 = width as f64 * 0.64;
    let y1 = height as f64 * 0.76;
    let shift = width as f64 * 0.12;
    layer.masks = vec![Mask {
        id: Some(MASK_ID.into()),
        name: Some("Review contour".into()),
        shape: Shape {
            kind: "bezier".into(),
            points: rect_path(x0, y0, x1, y1),
        },
        inverted: false,
        enabled: true,
        mode: "intersect".into(),
        opacity: 0.85,
        feather: 2.0,
        feather_y: None,
        expansion: 1.0,
    }];
    let start_path = path_value(rect_path(x0, y0, x1, y1));
    let end_path = path_value(rect_path(x0 + shift, y0, x1 + shift, y1));
    layer.tracks = vec![
        Track {
            property: format!("mask/{MASK_ID}/path"),
            interpolation: "linear".into(),
            keys: vec![key(0, start_path), key(1, end_path)],
        },
        Track {
            property: format!("mask/{MASK_ID}/opacity"),
            interpolation: "linear".into(),
            keys: vec![
                key(0, serde_json::json!(0.35)),
                key(1, serde_json::json!(0.9)),
            ],
        },
        Track {
            property: format!("mask/{MASK_ID}/feather"),
            interpolation: "linear".into(),
            keys: vec![
                key(0, serde_json::json!(0.0)),
                key(1, serde_json::json!(6.0)),
            ],
        },
        Track {
            property: format!("mask/{MASK_ID}/expansion"),
            interpolation: "linear".into(),
            keys: vec![
                key(0, serde_json::json!(-2.0)),
                key(1, serde_json::json!(4.0)),
            ],
        },
    ];
    let mut blur = effects::default_effect(BLUR_ID);
    blur.amount = 12.0;
    blur.params.insert("direction".into(), 0.0);
    let mut shadow = effects::default_effect(SHADOW_ID);
    shadow.amount = 60.0;
    shadow.params.insert("direction".into(), 130.0);
    shadow.params.insert("distance".into(), 18.0);
    shadow.params.insert("softness".into(), 7.0);
    layer.effects = vec![blur, shadow];
    doc.validate().unwrap();
    doc
}

fn composition_workflow(doc: &Document, workflow_id: &str) -> (Workflow, String) {
    let mut workflow = workflows::new_workflow(workflow_id, "Synthetic mask preview");
    workflow.width = doc.composition().width;
    workflow.height = doc.composition().height;
    workflow.fps = doc.composition().fps.num as u32;
    workflow.frames = (doc.composition().duration.seconds() * f64::from(workflow.fps)) as u32;
    let mut input = workflows::new_node(&workflow, "composition");
    workflows::bind(doc, &mut input, &doc.composition().id).unwrap();
    let input_id = input.id.clone();
    workflow.nodes.push(input);
    let mut output = workflows::new_node(&workflow, "image_output");
    output.inputs[0] = Some(Link {
        node: input_id,
        port: "Layer".into(),
    });
    let output_id = output.id.clone();
    workflow.nodes.push(output);
    (workflow, output_id)
}

fn assert_images_close(actual: &render::Image, expected: &render::Image, tolerance: f32) {
    assert_eq!(
        (actual.width, actual.height),
        (expected.width, expected.height)
    );
    assert_eq!(actual.pixels.len(), expected.pixels.len());
    for (pixel_index, (got, want)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
        for channel in 0..4 {
            assert!(
                (got[channel] - want[channel]).abs() <= tolerance,
                "pixel {pixel_index} channel {channel}: GPU {} != CPU {}",
                got[channel],
                want[channel]
            );
        }
    }
}

#[test]
fn synthetic_fixture_cpu_oracle_samples_all_four_mask_tracks() {
    let doc = mask_effect_document(32, 24);
    let sampled = aetherflow_headless::mask_animation::evaluated_masks(
        &doc.composition().layers[0],
        Time::new(1, 2).unwrap(),
    )
    .unwrap();
    assert_eq!(sampled[0].opacity, 0.625);
    assert_eq!(sampled[0].feather, 3.0);
    assert_eq!(sampled[0].expansion, 1.0);
    assert_eq!(
        sampled[0].shape.points[0][0],
        32.0 * 0.2 + 32.0 * 0.12 * 0.5
    );
    assert!(render::at_time(&mask_only_document(&doc), Time::new(1, 2).unwrap()).is_ok());
}

fn mask_only_document(document: &Document) -> Document {
    let mut mask_only = document.clone();
    for composition in &mut mask_only.compositions {
        for layer in &mut composition.layers {
            layer.effects.clear();
        }
    }
    mask_only
}

#[test]
#[ignore = "requires a native GPU; compares the actual selected Composition Input route to CPU"]
fn native_gpu_synthetic_small_workflow_matches_cpu_oracle_and_roundtrips_mask_identity() {
    let _registry = gpu_test_support::GpuRegistry::new(&[BLUR_ID, SHADOW_ID]);
    _registry.enable(&[BLUR_ID, SHADOW_ID]);
    let doc = mask_effect_document(32, 24);
    let mid = Time::new(1, 2).unwrap();
    let cpu = render::at_time(&mask_only_document(&doc), mid).unwrap();
    plugin_api::reset_cpu_effect_worker_stats();
    render::reset_cpu_pixel_path_counters();
    let mask_gpu = render::at_time_gpu_cancelable(&mask_only_document(&doc), mid, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_images_close(&mask_gpu, &cpu, 2.0e-6);
    assert_eq!(plugin_api::cpu_effect_worker_stats(), Default::default());
    assert_eq!(render::cpu_pixel_path_counters(), Default::default());
    plugin_api::reset_cpu_effect_worker_stats();
    render::reset_cpu_pixel_path_counters();
    let timeline = render::at_time_gpu_cancelable(&doc, mid, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(plugin_api::cpu_effect_worker_stats(), Default::default());
    assert_eq!(render::cpu_pixel_path_counters(), Default::default());

    let (workflow, output) = composition_workflow(&doc, "mask-preview-small");
    let mut with_workflow = doc.clone();
    workflows::store(
        &mut with_workflow,
        &workflows::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        },
    )
    .unwrap();
    let serialized = with_workflow.serialize().unwrap();
    let reopened = Document::parse(&serialized).unwrap();
    reopened.validate().unwrap();
    let reopened_book = workflows::read(&reopened).unwrap();
    assert_eq!(reopened_book.workflows, vec![workflow.clone()]);
    let reopened_mask = &reopened.composition().layers[0].masks[0];
    assert_eq!(reopened_mask.id.as_deref(), Some(MASK_ID));
    assert_eq!(reopened_mask.name.as_deref(), Some("Review contour"));
    for leaf in ["path", "opacity", "feather", "expansion"] {
        assert!(reopened.composition().layers[0].tracks.iter().any(|track| {
            track.property == format!("mask/{MASK_ID}/{leaf}") && track.keys.len() == 2
        }));
    }
    let (built, _) = workflows::build(&reopened, &reopened_book.workflows[0], &output).unwrap();
    assert_eq!(built.composition().width, 32);
    assert_eq!(built.composition().height, 24);
    assert!(built
        .compositions
        .iter()
        .flat_map(|comp| &comp.layers)
        .any(|layer| {
            layer
                .masks
                .iter()
                .any(|mask| mask.id.as_deref() == Some(MASK_ID))
                && ["path", "opacity", "feather", "expansion"]
                    .iter()
                    .all(|leaf| {
                        layer
                            .tracks
                            .iter()
                            .any(|track| track.property == format!("mask/{MASK_ID}/{leaf}"))
                    })
        }));
    plugin_api::reset_cpu_effect_worker_stats();
    let node_preview = render::at_time_gpu_preview_cancelable(&built, mid, 1, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_images_close(&node_preview, &timeline, 2.0e-6);
    assert_eq!(plugin_api::cpu_effect_worker_stats(), Default::default());
    assert_eq!(render::cpu_pixel_path_counters(), Default::default());
}

#[test]
#[ignore = "requires a native GPU; measures HD and 4K Timeline/Composition Input routes"]
fn native_gpu_hd_and_4k_mask_workflow_preview_completion_matrix() {
    let _registry = gpu_test_support::GpuRegistry::new(&[BLUR_ID, SHADOW_ID]);
    _registry.enable(&[BLUR_ID, SHADOW_ID]);
    let matrix = [
        (1920, 1080, 1, "HD-full"),
        (3840, 2160, 2, "4K-half"),
        (3840, 2160, 1, "4K-full"),
    ];
    for (width, height, divisor, label) in matrix {
        let doc = mask_effect_document(width, height);
        let (workflow, output) = composition_workflow(&doc, &format!("mask-preview-{label}"));
        let (built, _) = workflows::build(&doc, &workflow, &output).unwrap();
        assert_eq!(
            built
                .required_features
                .iter()
                .any(|feature| feature == "gpu-large-canvas.v1"),
            u64::from(width) * u64::from(height) > aetherflow_headless::document::MAX_PIXELS as u64,
            "Workflow build must preserve large-canvas admission"
        );
        let built_mask_layer = built
            .compositions
            .iter()
            .flat_map(|composition| &composition.layers)
            .find(|layer| {
                layer
                    .masks
                    .iter()
                    .any(|mask| mask.id.as_deref() == Some(MASK_ID))
            })
            .expect("Composition Input build retains the keyed mask layer");
        assert_eq!(
            built_mask_layer.masks[0].name.as_deref(),
            Some("Review contour")
        );
        for leaf in ["path", "opacity", "feather", "expansion"] {
            assert!(built_mask_layer
                .tracks
                .iter()
                .any(|track| track.property == format!("mask/{MASK_ID}/{leaf}")));
        }
        assert!(built_mask_layer
            .effects
            .iter()
            .any(|effect| effect.kind == BLUR_ID));
        assert!(built_mask_layer
            .effects
            .iter()
            .any(|effect| effect.kind == SHADOW_ID));
        let samples = [
            (0, "start-key", Time::new(0, 1).unwrap()),
            (12, "midpoint", Time::new(1, 2).unwrap()),
            (24, "end-key", Time::new(1, 1).unwrap()),
        ];
        // Compile device/shader pipelines for both real render routes before
        // measuring. The measured routes still begin with purged vector,
        // prepared-geometry, and mask-coverage caches below.
        for (route, render_doc) in [("timeline", &doc), ("composition-input", &built)] {
            render::purge_gpu_vector_frame_cache();
            plugin_api::reset_cpu_effect_worker_stats();
            render::reset_cpu_pixel_path_counters();
            aetherflow_headless::gpu_effects::clear_reports();
            aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(false);
            let startup_started = Instant::now();
            let startup =
                render::at_time_gpu_preview_cancelable(render_doc, samples[1].2, divisor, &|| {
                    false
                })
                .unwrap();
            startup.wait_for_gpu_completion().unwrap();
            println!(
                "mask-workflow-preview route={route} case={label} phase=unmeasured-device-shader-warmup completion_ms={:.2} extent={}x{}",
                startup_started.elapsed().as_secs_f64() * 1000.0,
                startup.width(),
                startup.height(),
            );
            assert_eq!(plugin_api::cpu_effect_worker_stats(), Default::default());
            assert_eq!(render::cpu_pixel_path_counters(), Default::default());
        }
        let mut timeline_images = Vec::new();
        for (route, render_doc) in [("timeline", &doc), ("composition-input", &built)] {
            render::purge_gpu_vector_frame_cache();
            let mut route_images = Vec::new();
            for (frame_index, sample_name, time) in samples {
                plugin_api::reset_cpu_effect_worker_stats();
                render::reset_cpu_pixel_path_counters();
                aetherflow_headless::gpu_effects::clear_reports();
                aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
                let started = Instant::now();
                let frame =
                    render::at_time_gpu_preview_cancelable(render_doc, time, divisor, &|| false)
                        .unwrap();
                let dispatched = started.elapsed();
                frame.wait_for_gpu_completion().unwrap();
                let completed = started.elapsed();
                let readback_started = Instant::now();
                let image = frame.readback_image().unwrap();
                let readback = readback_started.elapsed();
                let effects = aetherflow_headless::gpu_effects::take_reports();
                let masks =
                    aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();
                let dispatched_effects: Vec<_> = effects
                    .iter()
                    .flat_map(|report| report.effects.iter().map(String::as_str))
                    .collect();
                println!(
                    "mask-workflow-preview route={route} case={label} frame={frame_index} sample={sample_name} phase=cache-cold/shaders-warm extent={}x{} divisor={divisor} dispatch_ms={:.2} completed_ms={:.2} readback_ms={:.2} effect_reports={dispatched_effects:?} mask_shapes={} mask_tiles={} pixels={}",
                    image.width,
                    image.height,
                    dispatched.as_secs_f64() * 1000.0,
                    completed.as_secs_f64() * 1000.0,
                    readback.as_secs_f64() * 1000.0,
                    masks.shape_count,
                    masks.tile_count,
                    image.pixels.len(),
                );
                assert_eq!(image.width, width.div_ceil(divisor));
                assert_eq!(image.height, height.div_ceil(divisor));
                assert!(
                    dispatched_effects.contains(&BLUR_ID)
                        && dispatched_effects.contains(&SHADOW_ID),
                    "expected native Directional Blur and Drop Shadow dispatches, got {dispatched_effects:?}"
                );
                assert_eq!(plugin_api::cpu_effect_worker_stats(), Default::default());
                assert_eq!(render::cpu_pixel_path_counters(), Default::default());
                route_images.push(image);
            }

            // The direct render APIs do not own the UI frame cache, so this is
            // a warm GPU-resource revisit (with a measured dispatch and wait),
            // while Cache reuse/invalidation is covered by the Studio tests.
            plugin_api::reset_cpu_effect_worker_stats();
            render::reset_cpu_pixel_path_counters();
            let warm_started = Instant::now();
            let warm =
                render::at_time_gpu_preview_cancelable(render_doc, samples[1].2, divisor, &|| {
                    false
                })
                .unwrap();
            warm.wait_for_gpu_completion().unwrap();
            let warm_completed = warm_started.elapsed();
            let warm_image = warm.readback_image().unwrap();
            println!(
                "mask-workflow-preview route={route} case={label} frame={} sample={} phase=warm-gpu-resource-revisit completed_ms={:.2} extent={}x{}",
                samples[1].0,
                samples[1].1,
                warm_completed.as_secs_f64() * 1000.0,
                warm_image.width,
                warm_image.height,
            );
            assert_images_close(&warm_image, &route_images[1], 2.0e-6);
            assert_eq!(plugin_api::cpu_effect_worker_stats(), Default::default());
            assert_eq!(render::cpu_pixel_path_counters(), Default::default());

            if route == "timeline" {
                timeline_images = route_images;
            } else {
                assert_eq!(route_images.len(), timeline_images.len());
                for (timeline, composition_input) in timeline_images.iter().zip(&route_images) {
                    assert_images_close(composition_input, timeline, 2.0e-6);
                }
            }
        }
    }
}
