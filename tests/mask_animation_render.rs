use aetherflow_headless::{
    document::{Key, LayerTiming, Mask, Shape, Time, Track, TrackMatte},
    editor, evaluate,
    node_graph::{self, Graph},
    render,
};

fn animated_document() -> aetherflow_headless::document::Document {
    let mut doc = editor::blank();
    editor::feature(&mut doc, "shape-masks.v1");
    editor::feature(&mut doc, "bezier-paths.v1");
    editor::feature(&mut doc, "mask-identities.v1");
    editor::feature(&mut doc, "animated-masks.v1");
    let composition = doc.composition_mut();
    composition.width = 32;
    composition.height = 24;
    composition.duration = Time::new(2, 1).unwrap();
    let layer = &mut composition.layers[0];
    layer.position = [0.0, 0.0];
    layer.size = [32.0, 24.0];
    layer.color_linear = [0.7, 0.25, 0.1, 1.0];
    layer.masks = vec![Mask {
        id: Some("mask-a".into()),
        name: Some("Reveal".into()),
        shape: Shape {
            kind: "bezier".into(),
            points: vec![
                [2.0, 3.0],
                [2.0, 3.0],
                [2.0, 3.0],
                [18.0, 3.0],
                [18.0, 3.0],
                [18.0, 3.0],
                [18.0, 13.0],
                [18.0, 13.0],
                [18.0, 13.0],
                [2.0, 13.0],
                [2.0, 13.0],
                [2.0, 13.0],
            ],
        },
        inverted: false,
        enabled: true,
        mode: "intersect".into(),
        opacity: 1.0,
        feather: 0.0,
        feather_y: None,
        expansion: 0.0,
    }];
    let key = |time, value| Key {
        time: Time::new(time, 1).unwrap(),
        value,
        tangents: None,
    };
    layer.tracks = vec![
        Track {
            property: "mask/mask-a/opacity".into(),
            interpolation: "linear".into(),
            keys: vec![
                key(0, serde_json::json!(0.2)),
                key(1, serde_json::json!(0.8)),
            ],
        },
        Track {
            property: "mask/mask-a/feather".into(),
            interpolation: "linear".into(),
            keys: vec![
                key(0, serde_json::json!(0.0)),
                key(1, serde_json::json!(1.0)),
            ],
        },
        Track {
            property: "mask/mask-a/expansion".into(),
            interpolation: "linear".into(),
            keys: vec![
                key(0, serde_json::json!(0.0)),
                key(1, serde_json::json!(0.5)),
            ],
        },
        Track {
            property: "mask/mask-a/path".into(),
            interpolation: "linear".into(),
            keys: vec![
                key(
                    0,
                    serde_json::json!([
                        2.0, 3.0, 2.0, 3.0, 2.0, 3.0, 18.0, 3.0, 18.0, 3.0, 18.0, 3.0, 18.0, 13.0,
                        18.0, 13.0, 18.0, 13.0, 2.0, 13.0, 2.0, 13.0, 2.0, 13.0
                    ]),
                ),
                key(
                    1,
                    serde_json::json!([
                        8.0, 5.0, 8.0, 5.0, 8.0, 5.0, 24.0, 5.0, 24.0, 5.0, 24.0, 5.0, 24.0, 15.0,
                        24.0, 15.0, 24.0, 15.0, 8.0, 15.0, 8.0, 15.0, 8.0, 15.0
                    ]),
                ),
            ],
        },
    ];
    doc.validate().unwrap();
    doc
}

#[test]
fn cpu_reference_samples_animated_mask_at_exact_rational_time() {
    let doc = animated_document();
    let layer = &doc.composition().layers[0];
    let time = Time::new(1, 2).unwrap();
    let sampled = aetherflow_headless::mask_animation::evaluated_masks(layer, time).unwrap();
    assert_eq!(sampled[0].opacity, 0.5);
    assert_eq!(sampled[0].feather, 0.5);
    assert_eq!(sampled[0].expansion, 0.25);
    assert_eq!(sampled[0].shape.points[0], [5.0, 4.0]);

    let at_start = render::at_time(&doc, Time::new(0, 1).unwrap()).unwrap();
    let at_half = render::at_time(&doc, time).unwrap();
    assert!(at_start
        .pixels
        .iter()
        .zip(&at_half.pixels)
        .any(|(a, b)| (a[3] - b[3]).abs() > 0.01));
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn native_gpu_animated_masks_match_cpu_at_rational_time() {
    let doc = animated_document();
    let time = Time::new(1, 2).unwrap();
    let cpu = render::at_time(&doc, time).unwrap();
    let gpu = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(
        (gpu.width, gpu.height, gpu.time),
        (cpu.width, cpu.height, time)
    );
    for (index, (actual, expected)) in gpu.pixels.iter().zip(&cpu.pixels).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() <= 3.0e-3,
                "pixel {index} channel {channel}: GPU {} != CPU {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

#[test]
#[ignore = "requires a native GPU; verifies full-domain bounds elision and rotated fallback"]
fn native_gpu_full_domain_mask_bounds_skip_matches_cpu_and_keeps_rotated_fallback() {
    fn assert_matches_cpu(doc: &aetherflow_headless::document::Document, time: Time) {
        let cpu = render::at_time(doc, time).unwrap();
        render::purge_gpu_vector_frame_cache();
        aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        let gpu = render::at_time_gpu_cancelable(doc, time, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        for (index, (actual, expected)) in gpu.pixels.iter().zip(&cpu.pixels).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() <= 3.0e-3,
                    "pixel {index} channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
    }

    let time = Time::new(3, 4).unwrap();
    let full_domain = animated_document();
    assert_matches_cpu(&full_domain, time);
    let full_domain_stats =
        aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();
    assert_eq!(
        full_domain_stats.shape_count, 1,
        "identity full-domain layer bounds need only rasterize the mask shape"
    );

    let mut rotated = full_domain;
    rotated.composition_mut().layers[0].size = [40.0, 40.0];
    rotated.composition_mut().layers[0].transform.rotation = std::f64::consts::FRAC_PI_4;
    editor::feature(&mut rotated, "transform-2d.v1");
    rotated.validate().unwrap();
    assert_matches_cpu(&rotated, time);
    let rotated_stats = aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();
    assert_eq!(
        rotated_stats.shape_count, 2,
        "rotated bounds stay on the conservative rasterized path"
    );
}

#[test]
fn render_time_override_freezes_mask_evaluation() {
    let doc = animated_document();
    let mut layer = doc.composition().layers[0].clone();
    layer.render_time = Some(Time::new(1, 4).unwrap());
    let early =
        aetherflow_headless::mask_animation::evaluated_masks(&layer, Time::new(3, 4).unwrap())
            .unwrap();
    let direct =
        aetherflow_headless::mask_animation::evaluated_masks(&layer, Time::new(1, 4).unwrap())
            .unwrap();
    assert_eq!(early, direct);
    assert!((early[0].opacity - 0.35).abs() < 1e-9);
}

fn nested_document() -> aetherflow_headless::document::Document {
    let mut doc = animated_document();
    editor::feature(&mut doc, "composition-instances.v1");
    editor::feature(&mut doc, "layer-timing.v1");
    let mut child = doc.composition().clone();
    child.id = "animated-child".into();
    child.name = "Animated child".into();
    child.layers[0].id = "animated-child-layer".into();
    child.layer_order = vec!["animated-child-layer".into()];
    doc.compositions.push(child);
    let parent = doc.composition_mut().layers.first_mut().unwrap();
    parent.source = Some("animated-child".into());
    parent.timing = Some(LayerTiming {
        start: Time::new(1, 4).unwrap(),
        in_point: Time::new(0, 1).unwrap(),
        out_point: Time::new(2, 1).unwrap(),
    });
    doc.validate().unwrap();
    doc
}

#[test]
fn nested_child_masks_use_the_child_source_clock() {
    let doc = nested_document();
    let parent_time = Time::new(3, 4).unwrap();
    let child = &doc.compositions[1];
    let child_time = evaluate::source_time(&doc.composition().layers[0], parent_time).unwrap();
    assert_eq!(child_time, Time::new(1, 2).unwrap());
    let sampled =
        aetherflow_headless::mask_animation::evaluated_masks(&child.layers[0], child_time).unwrap();
    assert_eq!(sampled[0].opacity, 0.5);
    assert_eq!(sampled[0].shape.points[0], [5.0, 4.0]);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn native_gpu_nested_animated_mask_uses_source_clock() {
    let doc = nested_document();
    let time = Time::new(3, 4).unwrap();
    let cpu = render::at_time(&doc, time).unwrap();
    let gpu = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    for (index, (actual, expected)) in gpu.pixels.iter().zip(&cpu.pixels).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() <= 3.0e-3,
                "pixel {index} channel {channel}: GPU {} != CPU {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

fn matte_source_document() -> aetherflow_headless::document::Document {
    let mut doc = animated_document();
    editor::feature(&mut doc, "blend-mattes.v1");
    let composition = doc.composition_mut();
    let mut source = composition.layers[0].clone();
    source.id = "animated-matte-source".into();
    source.name = "Animated matte source".into();
    source.visible = false;
    let mut foreground = source.clone();
    foreground.id = "matted-foreground".into();
    foreground.name = "Matted foreground".into();
    foreground.visible = true;
    foreground.color_linear = [0.9, 0.3, 0.1, 1.0];
    foreground.masks.clear();
    foreground.tracks.clear();
    foreground.matte = Some(TrackMatte {
        layer: source.id.clone(),
        mode: "alpha".into(),
    });
    composition.layers = vec![source, foreground];
    composition.layer_order = vec!["animated-matte-source".into(), "matted-foreground".into()];
    doc.validate().unwrap();
    doc
}

fn assert_gpu_matches_reference(
    gpu: &aetherflow_headless::gpu_frame::GpuFrame,
    cpu: &render::Image,
) {
    let actual = gpu.readback_image().unwrap();
    assert_eq!(
        (actual.width, actual.height, actual.time),
        (cpu.width, cpu.height, cpu.time)
    );
    for (index, (actual, expected)) in actual.pixels.iter().zip(&cpu.pixels).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() <= 3.0e-3,
                "pixel {index} channel {channel}: GPU {} != CPU {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn native_gpu_animated_mask_flows_through_hidden_matte_source() {
    let doc = matte_source_document();
    let source_id = doc.composition().layers[0].id.clone();
    for (time, x, expected_alpha) in [
        (Time::new(0, 1).unwrap(), 10_u32, 0.2_f32),
        (Time::new(1, 1).unwrap(), 10_u32, 0.8_f32),
    ] {
        let cpu = render::at_time(&doc, time).unwrap();
        let index = (9 * cpu.width + x) as usize;
        for (channel, expected) in [
            0.9 * expected_alpha,
            0.3 * expected_alpha,
            0.1 * expected_alpha,
            expected_alpha,
        ]
        .into_iter()
        .enumerate()
        {
            assert!(
                (cpu.pixels[index][channel] - expected).abs() < 2.0e-3,
                "independent interior pixel channel {channel}: CPU {} != {expected}",
                cpu.pixels[index][channel]
            );
        }
        let source = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == source_id)
            .unwrap();
        let sample = aetherflow_headless::mask_animation::evaluated_masks(source, time).unwrap();
        assert!((sample[0].opacity - f64::from(expected_alpha)).abs() < 1e-7);

        render::reset_cpu_pixel_path_counters();
        let gpu = render::at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
        assert_eq!((gpu.width(), gpu.height()), (32, 24));
        assert_gpu_matches_reference(&gpu, &cpu);
        assert_eq!(
            render::cpu_pixel_path_counters(),
            render::CpuPixelPathCounters::default(),
            "matte-source GPU dispatch must not enter a CPU pixel path"
        );
    }
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn native_gpu_animated_mask_flows_through_node_graph_layer_contribution() {
    let canonical = animated_document();
    let time = Time::new(1, 2).unwrap();
    let cpu = render::at_time(&canonical, time).unwrap();
    let mut doc = canonical.clone();
    let layer_id = doc.composition().layers[0].id.clone();
    let mut graph = Graph::default();
    let mut input = node_graph::new_node(&graph, "layer_input");
    input.layer = Some(layer_id.clone());
    let input_id = input.id.clone();
    graph.nodes.push(input);
    let mut stack = node_graph::new_node(&graph, "composition_stack");
    let stack_id = stack.id.clone();
    stack.layer_inputs.push(node_graph::LayerInputBinding {
        layer_id,
        node_id: input_id,
    });
    graph.nodes.push(stack);
    let mut output = node_graph::new_node(&graph, "output");
    output.source = Some(stack_id);
    graph.nodes.push(output);
    graph.enabled = true;
    node_graph::store(&mut doc, &graph);
    doc.validate().unwrap();

    let index = (9 * cpu.width + 10) as usize;
    for (channel, expected) in [0.35_f32, 0.125, 0.05, 0.5].into_iter().enumerate() {
        assert!(
            (cpu.pixels[index][channel] - expected).abs() < 2.0e-3,
            "analytic layer-contribution pixel channel {channel}: CPU {} != {expected}",
            cpu.pixels[index][channel]
        );
    }
    render::reset_cpu_pixel_path_counters();
    let gpu = render::at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
    assert_eq!((gpu.width(), gpu.height()), (32, 24));
    assert_gpu_matches_reference(&gpu, &cpu);
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default(),
        "graph Layer Input GPU dispatch must not enter a CPU pixel path"
    );
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn native_gpu_motion_blur_samples_animated_mask_instead_of_freezing_it() {
    let mut doc = animated_document();
    {
        let composition = doc.composition_mut();
        composition.fps = Time::new(1, 1).unwrap();
        composition.motion_blur.enabled = true;
        composition.motion_blur.samples = 4;
        composition.motion_blur.shutter_angle = 360.0;
        composition.layers[0].motion_blur = true;
    }
    editor::feature(&mut doc, "motion-blur.v1");
    doc.validate().unwrap();
    let time = Time::new(1, 2).unwrap();
    let exposure = 1.0 / doc.composition().fps.seconds();
    let count = doc.composition().motion_blur.samples as usize;
    let mut sample_doc = doc.clone();
    sample_doc.composition_mut().motion_blur.enabled = false;
    let mut expected = vec![[0.0_f32; 4]; 32 * 24];
    let mut sample_times = Vec::new();
    for i in 0..count {
        let seconds = (time.seconds() + ((i as f64 + 0.5) / count as f64 - 0.5) * exposure)
            .clamp(0.0, doc.composition().duration.seconds() - 1e-6);
        let sample_time = Time::new((seconds * 1_000_000.0).round() as i64, 1_000_000).unwrap();
        sample_times.push(sample_time);
        let frame = render::at_time(&sample_doc, sample_time).unwrap();
        for (accumulated, pixel) in expected.iter_mut().zip(frame.pixels) {
            for channel in 0..4 {
                accumulated[channel] += pixel[channel] / count as f32;
            }
        }
    }
    assert!(sample_times.first().unwrap().compare(time).is_lt());
    assert!(sample_times.last().unwrap().compare(time).is_gt());
    let animated_cpu = render::at_time(&doc, time).unwrap();
    for (index, (actual, expected)) in animated_cpu.pixels.iter().zip(&expected).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() <= 1e-6,
                "CPU temporal sample pixel {index} channel {channel}: {} != {}",
                actual[channel],
                expected[channel]
            );
        }
    }
    let mut frozen_doc = sample_doc.clone();
    frozen_doc.composition_mut().layers[0].render_time = Some(time);
    let frozen = render::at_time(&frozen_doc, time).unwrap();
    let maximum_difference = expected
        .iter()
        .zip(&frozen.pixels)
        .flat_map(|(blurred, frozen)| {
            (0..4).map(move |channel| (blurred[channel] - frozen[channel]).abs())
        })
        .fold(0.0_f32, f32::max);
    assert!(
        maximum_difference > 1e-3,
        "temporal samples must differ from a frozen center-time mask"
    );

    render::reset_cpu_pixel_path_counters();
    let gpu = render::at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
    assert_eq!((gpu.width(), gpu.height()), (32, 24));
    let actual = gpu.readback_image().unwrap();
    for (index, (actual, expected)) in actual.pixels.iter().zip(&expected).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() <= 3.0e-3,
                "GPU temporal sample pixel {index} channel {channel}: {} != {}",
                actual[channel],
                expected[channel]
            );
        }
    }
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default(),
        "motion-blur GPU dispatch must not enter a CPU pixel path"
    );
}

fn hd_mask_document(animated: bool) -> aetherflow_headless::document::Document {
    let mut doc = animated_document();
    let composition = doc.composition_mut();
    composition.width = 1920;
    composition.height = 1080;
    let layer = &mut composition.layers[0];
    layer.size = [1920.0, 1080.0];
    let base = vec![
        [24.0, 24.0],
        [24.0, 24.0],
        [24.0, 24.0],
        [1896.0, 24.0],
        [1896.0, 24.0],
        [1896.0, 24.0],
        [1896.0, 1056.0],
        [1896.0, 1056.0],
        [1896.0, 1056.0],
        [24.0, 1056.0],
        [24.0, 1056.0],
        [24.0, 1056.0],
    ];
    layer.masks[0].shape.points = base.clone();
    if animated {
        let moved = base
            .iter()
            .map(|point| [point[0] + 8.0, point[1] + 4.0])
            .collect::<Vec<_>>();
        for track in &mut layer.tracks {
            if track.property == "mask/mask-a/path" {
                track.keys[0].value = serde_json::Value::Array(
                    base.iter()
                        .flat_map(|point| point.iter())
                        .map(|value| serde_json::json!(value))
                        .collect(),
                );
                track.keys[1].value = serde_json::Value::Array(
                    moved
                        .iter()
                        .flat_map(|point| point.iter())
                        .map(|value| serde_json::json!(value))
                        .collect(),
                );
            }
        }
    } else {
        layer.tracks.clear();
    }
    doc.validate().unwrap();
    doc
}

fn resized_hd_mask_document(
    width: u32,
    height: u32,
    animated: bool,
) -> aetherflow_headless::document::Document {
    let mut doc = hd_mask_document(animated);
    let scale_x = f64::from(width) / 1920.0;
    let scale_y = f64::from(height) / 1080.0;
    let composition = doc.composition_mut();
    composition.width = width;
    composition.height = height;
    let layer = &mut composition.layers[0];
    layer.size = [f64::from(width), f64::from(height)];
    for point in &mut layer.masks[0].shape.points {
        point[0] *= scale_x;
        point[1] *= scale_y;
    }
    for track in &mut layer.tracks {
        if track.property != "mask/mask-a/path" {
            continue;
        }
        for key in &mut track.keys {
            let values = key.value.as_array_mut().expect("path key is an array");
            for (index, value) in values.iter_mut().enumerate() {
                let scale = if index % 2 == 0 { scale_x } else { scale_y };
                *value = serde_json::json!(value.as_f64().expect("finite path number") * scale);
            }
        }
    }
    if u64::from(width) * u64::from(height) > aetherflow_headless::document::MAX_PIXELS as u64 {
        editor::feature(&mut doc, "gpu-large-canvas.v1");
    }
    doc.validate().unwrap();
    doc
}

fn opacity_animated_mask_document(
    width: u32,
    height: u32,
) -> aetherflow_headless::document::Document {
    let mut doc = hd_mask_document(true);
    let composition = doc.composition_mut();
    composition.width = width;
    composition.height = height;
    let layer = &mut composition.layers[0];
    layer.size = [f64::from(width), f64::from(height)];
    let scale_x = f64::from(width) / 1920.0;
    let scale_y = f64::from(height) / 1080.0;
    for point in &mut layer.masks[0].shape.points {
        point[0] *= scale_x;
        point[1] *= scale_y;
    }
    layer.masks[0].feather = 1.0;
    layer.masks[0].expansion = 0.5;
    layer
        .tracks
        .retain(|track| track.property == "mask/mask-a/opacity");
    if u64::from(width) * u64::from(height) > 2_073_600 {
        editor::feature(&mut doc, "gpu-large-canvas.v1");
    }
    doc.validate().unwrap();
    doc
}

fn benchmark_opacity_only_mask_cache(width: u32, height: u32, label: &str) {
    use std::time::{Duration, Instant};

    fn render_timed(
        doc: &aetherflow_headless::document::Document,
        time: Time,
        expected_size: (u32, u32),
    ) -> (Duration, Duration, Duration, f64) {
        let dispatch_started = Instant::now();
        let frame = render::at_time_gpu_cancelable(doc, time, &|| false).unwrap();
        let dispatch = dispatch_started.elapsed();
        let context = frame.context();
        let completion_started = Instant::now();
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        context.ensure_healthy().unwrap();
        let completion = completion_started.elapsed();
        let readback_started = Instant::now();
        let image = frame.readback_image().unwrap();
        let readback = readback_started.elapsed();
        assert_eq!((image.width, image.height), expected_size);
        let alpha_sum = image
            .pixels
            .iter()
            .map(|pixel| f64::from(pixel[3]))
            .sum::<f64>();
        assert!(alpha_sum > 0.0);
        drop(frame);
        (dispatch, completion, readback, alpha_sum)
    }

    fn mean(values: impl Iterator<Item = Duration>) -> f64 {
        let samples = values
            .map(|value| value.as_secs_f64() * 1000.0)
            .collect::<Vec<_>>();
        samples.iter().sum::<f64>() / samples.len() as f64
    }

    render::purge_gpu_vector_frame_cache();
    let doc = opacity_animated_mask_document(width, height);
    let context = aetherflow_headless::gpu_context::shared().unwrap();
    context.reset_gpu_resource_high_water().unwrap();
    aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
    render::reset_cpu_pixel_path_counters();

    let cold = render_timed(&doc, Time::new(1, 8).unwrap(), (width, height));
    let sample_times = [
        Time::new(1, 6).unwrap(),
        Time::new(1, 3).unwrap(),
        Time::new(1, 2).unwrap(),
        Time::new(2, 3).unwrap(),
        Time::new(5, 6).unwrap(),
        Time::new(1, 1).unwrap(),
    ];
    let samples = sample_times
        .into_iter()
        .map(|time| render_timed(&doc, time, (width, height)))
        .collect::<Vec<_>>();
    let resources = context.gpu_resource_usage().unwrap();
    let telemetry = aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default(),
        "opacity-only mask preview must stay on the native GPU path"
    );
    assert_eq!(telemetry.filtered_mask_cache_misses, 1);
    assert_eq!(
        telemetry.filtered_mask_cache_hits,
        sample_times.len() as u64
    );
    assert!(telemetry.filtered_mask_cache_bytes > 0);
    assert!(
        telemetry.filtered_mask_cache_peak_retained_bytes >= telemetry.filtered_mask_cache_bytes
    );

    let changed_dispatch = mean(samples.iter().map(|sample| sample.0));
    let changed_completion = mean(samples.iter().map(|sample| sample.1));
    let changed_readback = mean(samples.iter().map(|sample| sample.2));
    eprintln!(
        "{label} opacity-only filtered-cache timings ms (resident completion and full-image readback both reported): cold dispatch/completion/readback={:.2}/{:.2}/{:.2}, six changing-opacity frames mean dispatch/completion/readback={changed_dispatch:.2}/{changed_completion:.2}/{changed_readback:.2}, total={:.2}; filtered hits/misses={}/{}, retained buffers/keys/peak={}/{}/{}, transient peak/current/limit={}/{}/{}, logical texture peak/current={} / {} (accounting only; not total Metal VRAM)",
        cold.0.as_secs_f64() * 1000.0,
        cold.1.as_secs_f64() * 1000.0,
        cold.2.as_secs_f64() * 1000.0,
        changed_dispatch + changed_completion + changed_readback,
        telemetry.filtered_mask_cache_hits,
        telemetry.filtered_mask_cache_misses,
        telemetry.filtered_mask_cache_bytes,
        telemetry.filtered_mask_cache_key_bytes,
        telemetry.filtered_mask_cache_peak_retained_bytes,
        resources.transient_reservations.peak_bytes,
        resources.transient_reservations.current_bytes,
        resources.transient_reservations.budget_limit_bytes,
        resources.tracked_textures.peak_bytes,
        resources.tracked_textures.current_bytes,
    );
    assert!(resources.transient_reservations.peak_bytes <= 1024 * 1024 * 1024);
}

#[test]
#[ignore = "bounded HD native-GPU opacity-cache benchmark with completion/readback split"]
fn benchmark_hd_opacity_only_filtered_mask_cache() {
    benchmark_opacity_only_mask_cache(1920, 1080, "HD");
}

#[test]
#[ignore = "bounded 4K native-GPU opacity-cache benchmark with completion/readback split"]
fn benchmark_4k_opacity_only_filtered_mask_cache() {
    benchmark_opacity_only_mask_cache(3840, 2160, "4K");
}

#[test]
#[ignore = "bounded HD native-GPU cold/warm benchmark; run explicitly on the target GPU"]
fn benchmark_hd_static_vs_animated_mask_path_dispatch_and_readback() {
    use std::time::Instant;

    fn render_timed(
        doc: &aetherflow_headless::document::Document,
        time: Time,
    ) -> (std::time::Duration, std::time::Duration, [f64; 4]) {
        let start = Instant::now();
        let frame = render::at_time_gpu_cancelable(doc, time, &|| false).unwrap();
        let dispatch = start.elapsed();
        let readback_start = Instant::now();
        let image = frame.readback_image().unwrap();
        let readback = readback_start.elapsed();
        assert_eq!((image.width, image.height), (1920, 1080));
        assert!(image.pixels.iter().any(|pixel| pixel[3] > 0.1));
        let signature = image.pixels.iter().fold([0.0; 4], |mut sum, pixel| {
            for channel in 0..4 {
                sum[channel] += f64::from(pixel[channel]);
            }
            sum
        });
        (dispatch, readback, signature)
    }

    fn timing_stats(samples: impl Iterator<Item = std::time::Duration>) -> (f64, f64, f64) {
        let millis = samples
            .map(|duration| duration.as_secs_f64() * 1000.0)
            .collect::<Vec<_>>();
        let mean = millis.iter().sum::<f64>() / millis.len() as f64;
        let min = millis.iter().copied().fold(f64::INFINITY, f64::min);
        let max = millis.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (mean, min, max)
    }

    let time = Time::new(1, 2).unwrap();
    let static_doc = hd_mask_document(false);
    let animated_doc = hd_mask_document(true);
    render::purge_gpu_vector_frame_cache();
    aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
    render::reset_cpu_pixel_path_counters();
    let static_cold = render_timed(&static_doc, time);
    let static_warm = render_timed(&static_doc, time);
    let static_telemetry = aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();

    render::purge_gpu_vector_frame_cache();
    aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
    let animated_cold = render_timed(&animated_doc, time);
    let mut renamed_doc = animated_doc.clone();
    let layer = &mut renamed_doc.composition_mut().layers[0];
    layer.masks[0].id = Some("mask-renamed".into());
    layer.masks[0].name = Some("Renamed reveal".into());
    for track in &mut layer.tracks {
        track.property = track.property.replace("mask-a", "mask-renamed");
    }
    renamed_doc.validate().unwrap();
    let animated_warm = render_timed(&renamed_doc, time);
    let animated_telemetry =
        aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();

    // Measure unique rational sample times so these timings include both mask
    // animation evaluation and fresh GPU work, rather than a repeated-frame hit.
    let animated_sample_times = [
        Time::new(7, 12).unwrap(),
        Time::new(2, 3).unwrap(),
        Time::new(3, 4).unwrap(),
        Time::new(5, 6).unwrap(),
        Time::new(11, 12).unwrap(),
        Time::new(1, 1).unwrap(),
    ];
    let mut animated_changing_samples = Vec::with_capacity(animated_sample_times.len());
    for sample_time in animated_sample_times {
        let sample = render_timed(&animated_doc, sample_time);
        animated_changing_samples.push((sample.0, sample.1));
    }
    let (dispatch_mean, dispatch_min, dispatch_max) = timing_stats(
        animated_changing_samples
            .iter()
            .map(|(dispatch, _)| *dispatch),
    );
    let (readback_mean, readback_min, readback_max) = timing_stats(
        animated_changing_samples
            .iter()
            .map(|(_, readback)| *readback),
    );

    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default(),
        "production GPU render and readback must not enter a CPU pixel path"
    );
    eprintln!(
        "HD mask timings ms (dispatch/readback): static cold={:.2}/{:.2} warm={:.2}/{:.2}; animated path cold={:.2}/{:.2} warm={:.2}/{:.2}; animated changing-frame n={} dispatch mean/min/max={:.2}/{:.2}/{:.2} readback mean/min/max={:.2}/{:.2}/{:.2}; coverage cache hits static={} animated={}",
        static_cold.0.as_secs_f64() * 1000.0,
        static_cold.1.as_secs_f64() * 1000.0,
        static_warm.0.as_secs_f64() * 1000.0,
        static_warm.1.as_secs_f64() * 1000.0,
        animated_cold.0.as_secs_f64() * 1000.0,
        animated_cold.1.as_secs_f64() * 1000.0,
        animated_warm.0.as_secs_f64() * 1000.0,
        animated_warm.1.as_secs_f64() * 1000.0,
        animated_changing_samples.len(),
        dispatch_mean,
        dispatch_min,
        dispatch_max,
        readback_mean,
        readback_min,
        readback_max,
        static_telemetry.coverage_cache_hits,
        animated_telemetry.coverage_cache_hits,
    );
    assert!(animated_telemetry.coverage_cache_hits > 0);
    for channel in 0..4 {
        assert!(
            (animated_cold.2[channel] - animated_warm.2[channel]).abs() < 1e-5,
            "changing mask ID/name changed rendered channel {channel}"
        );
    }
}

#[test]
#[ignore = "bounded HD native-GPU stage profile; run explicitly on the target GPU"]
fn profile_hd_animated_mask_stage_costs_by_property() {
    use std::{collections::BTreeMap, time::Instant};

    fn variant_document(variant: &str) -> aetherflow_headless::document::Document {
        let mut doc = hd_mask_document(true);
        let layer = &mut doc.composition_mut().layers[0];
        layer.tracks.retain(|track| {
            let Some((_, leaf)) = aetherflow_headless::mask_animation::address(&track.property)
            else {
                return false;
            };
            match variant {
                "static" => false,
                "path-only" => leaf == "path",
                "opacity-only" => leaf == "opacity",
                "feather-only" => leaf == "feather",
                "expansion-only" => leaf == "expansion",
                "combined" => true,
                _ => unreachable!("unknown mask profile variant"),
            }
        });
        doc.validate().unwrap();
        doc
    }

    fn profile_render(
        doc: &aetherflow_headless::document::Document,
        time: Time,
    ) -> (
        f64,
        f64,
        aetherflow_headless::gpu_context::GpuPassTimestampReport,
        aetherflow_headless::gpu_mask_pages::MaskRasterizationTelemetry,
    ) {
        let context = aetherflow_headless::gpu_context::shared().unwrap();
        assert_eq!(context.pass_timestamp_status(), "enabled");
        let timestamps = context
            .begin_gpu_pass_timestamp_scope()
            .unwrap()
            .expect("target GPU exposes timestamp queries");
        aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        let dispatch_started = Instant::now();
        let frame = render::at_time_gpu_cancelable(doc, time, &|| false).unwrap();
        let dispatch_ms = dispatch_started.elapsed().as_secs_f64() * 1000.0;
        let readback_started = Instant::now();
        let image = frame.readback_image().unwrap();
        let readback_ms = readback_started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!((image.width, image.height), (1920, 1080));
        assert!(image.pixels.iter().any(|pixel| pixel[3] > 0.1));
        let report = timestamps.finish().unwrap();
        assert_eq!(report.dropped, 0, "profile lost timestamp samples");
        let telemetry = aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();
        (dispatch_ms, readback_ms, report, telemetry)
    }

    // Compile/reuse every pipeline exercised below before collecting timings.
    render::reset_cpu_pixel_path_counters();
    let warmup = variant_document("combined");
    let warmup_frame =
        render::at_time_gpu_cancelable(&warmup, Time::new(1, 2).unwrap(), &|| false).unwrap();
    let _ = warmup_frame.readback_image().unwrap();

    let time = Time::new(3, 4).unwrap();
    for variant in [
        "static",
        "path-only",
        "opacity-only",
        "feather-only",
        "expansion-only",
        "combined",
    ] {
        render::purge_gpu_vector_frame_cache();
        let doc = variant_document(variant);
        let (dispatch_ms, readback_ms, report, telemetry) = profile_render(&doc, time);
        let mut by_label: BTreeMap<String, (usize, f64)> = BTreeMap::new();
        for sample in report.samples {
            let entry = by_label.entry(sample.label).or_default();
            entry.0 += 1;
            entry.1 += sample.elapsed_ms;
        }
        let stages = by_label
            .into_iter()
            .map(|(label, (count, total_ms))| format!("{label}={count}x{total_ms:.2}ms"))
            .collect::<Vec<_>>()
            .join(", ");
        eprintln!(
            "HD mask stage profile variant={variant} time={}/{} dispatch={dispatch_ms:.2}ms readback+completion={readback_ms:.2}ms total={:.2}ms gpu_stages=[{stages}] cpu_shape_us={{prepare:{},upload:{},tile_encode:{},submit:{}}} shapes={} geometry_cache={{hit:{},miss:{}}} coverage_cache={{hit:{},miss:{}}}",
            time.num,
            time.den,
            dispatch_ms + readback_ms,
            telemetry.cpu_geometry_prepare_us,
            telemetry.cpu_geometry_upload_us,
            telemetry.cpu_tile_encode_us,
            telemetry.cpu_shape_submit_us,
            telemetry.shape_count,
            telemetry.prepared_geometry_cache_hits,
            telemetry.prepared_geometry_cache_misses,
            telemetry.coverage_cache_hits,
            telemetry.coverage_cache_misses,
        );
    }
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default(),
        "stage profiling must stay on the production GPU path"
    );
}

#[test]
#[ignore = "bounded HD/4K native-GPU fresh animated-mask completion benchmark; run explicitly on target GPU"]
fn benchmark_hd_4k_fresh_mask_only_completion() {
    use std::time::{Duration, Instant};

    fn render_timed(
        doc: &aetherflow_headless::document::Document,
        time: Time,
        expected_size: (u32, u32),
    ) -> (Duration, Duration, Duration) {
        let dispatch_started = Instant::now();
        let frame = render::at_time_gpu_cancelable(doc, time, &|| false).unwrap();
        let dispatch = dispatch_started.elapsed();
        let completion_started = Instant::now();
        frame.wait_for_gpu_completion().unwrap();
        let completion = completion_started.elapsed();
        let readback_started = Instant::now();
        let image = frame.readback_image().unwrap();
        let readback = readback_started.elapsed();
        assert_eq!((image.width, image.height), expected_size);
        assert!(image.pixels.iter().any(|pixel| pixel[3] > 0.1));
        (dispatch, completion, readback)
    }

    for (label, width, height) in [("HD", 1_920, 1_080), ("4K", 3_840, 2_160)] {
        render::purge_gpu_vector_frame_cache();
        aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        render::reset_cpu_pixel_path_counters();
        let doc = resized_hd_mask_document(width, height, true);
        let context = aetherflow_headless::gpu_context::shared().unwrap();
        context.reset_gpu_resource_high_water().unwrap();

        let midpoint = render_timed(&doc, Time::new(1, 2).unwrap(), (width, height));
        let sample_times = [
            Time::new(7, 12).unwrap(),
            Time::new(2, 3).unwrap(),
            Time::new(3, 4).unwrap(),
            Time::new(5, 6).unwrap(),
            Time::new(11, 12).unwrap(),
            Time::new(1, 1).unwrap(),
        ];
        let samples = sample_times
            .into_iter()
            .map(|time| render_timed(&doc, time, (width, height)))
            .collect::<Vec<_>>();
        let telemetry = aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();
        let usage = context.gpu_resource_usage().unwrap();
        assert_eq!(
            render::cpu_pixel_path_counters(),
            render::CpuPixelPathCounters::default(),
            "fresh animated masks must use the native GPU pixel path"
        );
        assert_eq!(telemetry.filtered_mask_cache_hits, 0);
        assert_eq!(
            telemetry.filtered_mask_cache_misses,
            (samples.len() + 1) as u64
        );
        assert!(telemetry.shape_count > 0);
        let mean = |slot: usize| {
            samples
                .iter()
                .map(|sample| {
                    let value = match slot {
                        0 => sample.0,
                        1 => sample.1,
                        _ => sample.2,
                    };
                    value.as_secs_f64() * 1000.0
                })
                .sum::<f64>()
                / samples.len() as f64
        };
        eprintln!(
            "MASK_ONLY_COMPLETION label={label} output={}x{} phase=midpoint dispatch/completion/readback={:.2}/{:.2}/{:.2}ms six_changing_frames={} mean_dispatch/completion/readback={:.2}/{:.2}/{:.2}ms mean_total={:.2}ms transient_peak/current/limit={}/{}/{} bytes raster_tiles={} geometry_cache_hits/misses={}/{} coverage_cache_hits/misses={}/{}",
            width,
            height,
            midpoint.0.as_secs_f64() * 1000.0,
            midpoint.1.as_secs_f64() * 1000.0,
            midpoint.2.as_secs_f64() * 1000.0,
            samples.len(),
            mean(0),
            mean(1),
            mean(2),
            mean(0) + mean(1) + mean(2),
            usage.transient_reservations.peak_bytes,
            usage.transient_reservations.current_bytes,
            usage.transient_reservations.budget_limit_bytes,
            telemetry.tile_count,
            telemetry.prepared_geometry_cache_hits,
            telemetry.prepared_geometry_cache_misses,
            telemetry.coverage_cache_hits,
            telemetry.coverage_cache_misses,
        );
    }
}

fn axis_feather_document() -> aetherflow_headless::document::Document {
    let mut doc=editor::blank();
    for feature in ["shape-masks.v1","mask-identities.v1","mask-feather-axes.v1"] {editor::feature(&mut doc,feature);}
    let comp=doc.composition_mut();
    comp.width=128;comp.height=128;comp.duration=Time::new(2,1).unwrap();
    let layer=&mut comp.layers[0];
    layer.position=[0.,0.];layer.size=[128.,128.];layer.color_linear=[0.2,0.7,0.9,1.];
    layer.masks=vec![Mask {
        id:Some("axes".into()),name:Some("XY Feather".into()),
        shape:Shape{kind:"rectangle".into(),points:vec![[32.,32.],[96.,96.]]},
        inverted:false,enabled:true,mode:"add".into(),opacity:1.,feather:8.,feather_y:Some(0.),expansion:0.,
    }];
    doc.validate().unwrap();
    doc
}

#[test]
fn independent_feather_cpu_oracle_spread_legacy_and_animation() {
    let mut doc=axis_feather_document();
    let t=Time::new(0,1).unwrap();
    let alpha=|img:&render::Image,x:u32,y:u32|img.pixels[(y*img.width+x) as usize][3];
    let horizontal=render::at_time(&doc,t).unwrap();
    assert!(alpha(&horizontal,30,64)>0.1);
    assert_eq!(alpha(&horizontal,64,30),0.);
    doc.composition_mut().layers[0].masks[0].feather=0.;
    doc.composition_mut().layers[0].masks[0].feather_y=Some(8.);
    let vertical=render::at_time(&doc,t).unwrap();
    assert!(alpha(&vertical,64,30)>0.1);
    assert_eq!(alpha(&vertical,30,64),0.);
    assert!((alpha(&horizontal,30,64)-alpha(&vertical,64,30)).abs()<0.005);
    let layer=&mut doc.composition_mut().layers[0];
    layer.masks[0].feather=8.;
    let equal=render::at_time(&doc,t).unwrap();
    let mut legacy=doc.clone();
    legacy.composition_mut().layers[0].masks[0].feather_y=None;
    legacy.required_features.retain(|f|f!="mask-feather-axes.v1");
    assert_eq!(equal.pixels,render::at_time(&legacy,t).unwrap().pixels);
    assert!(!String::from_utf8(legacy.serialize().unwrap()).unwrap().contains("featherY"));
    editor::feature(&mut doc,"animated-masks.v1");
    let layer=&mut doc.composition_mut().layers[0];
    layer.tracks=serde_json::from_value(serde_json::json!([
        {"property":"mask/axes/feather","interpolation":"linear","keys":[{"time":Time::new(0,1).unwrap(),"value":8.},{"time":Time::new(1,1).unwrap(),"value":0.}]},
        {"property":"mask/axes/featherY","interpolation":"linear","keys":[{"time":Time::new(0,1).unwrap(),"value":0.},{"time":Time::new(1,1).unwrap(),"value":8.}]}
    ])).unwrap();
    doc.validate().unwrap();
    let layer=&doc.composition().layers[0];
    let sampled=aetherflow_headless::mask_animation::evaluated_masks(layer,Time::new(1,4).unwrap()).unwrap();
    assert_eq!(sampled[0].feather_axes(),[6.,2.]);
    let sampled=aetherflow_headless::mask_animation::evaluated_masks(layer,Time::new(3,4).unwrap()).unwrap();
    assert_eq!(sampled[0].feather_axes(),[2.,6.]);
    let reopened=aetherflow_headless::document::Document::parse(&doc.serialize().unwrap()).unwrap();
    assert_eq!(reopened,doc);
    assert_eq!(render::at_time(&reopened,t).unwrap().pixels,horizontal.pixels);
    assert_eq!(render::at_time(&reopened,Time::new(1,1).unwrap()).unwrap().pixels,vertical.pixels);
    let mut refused=doc.clone();
    refused.required_features.retain(|f|f!="mask-feather-axes.v1");
    assert!(refused.validate().is_err());
}

#[test]
#[ignore = "requires a native GPU; asymmetric axes and transformed reduced preview"]
fn native_gpu_independent_feather_full_proxy_and_cache_parity() {
    let mut doc=axis_feather_document();
    let t=Time::new(0,1).unwrap();
    let full=|d:&aetherflow_headless::document::Document|render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
    let alpha=|img:&render::Image,x:u32,y:u32|img.pixels[(y*img.width+x) as usize][3];
    let horizontal=full(&doc);
    assert!(alpha(&horizontal,30,64)>0.1);
    assert_eq!(alpha(&horizontal,64,30),0.);
    let mut vertical_doc=doc.clone();
    vertical_doc.composition_mut().layers[0].masks[0].feather=0.;
    vertical_doc.composition_mut().layers[0].masks[0].feather_y=Some(8.);
    let vertical=full(&vertical_doc);
    assert_eq!(alpha(&vertical,30,64),0.);
    assert!(alpha(&vertical,64,30)>0.1);
    assert_eq!(full(&doc).pixels,horizontal.pixels); // cache must distinguish X/Y
    let mut equal=doc.clone();equal.composition_mut().layers[0].masks[0].feather_y=Some(8.);
    let mut legacy=equal.clone();legacy.composition_mut().layers[0].masks[0].feather_y=None;
    assert_eq!(full(&equal).pixels,full(&legacy).pixels);
    // Rotated, translated path; feather direction remains composition axes.
    editor::feature(&mut doc,"transform-2d.v1");
    let layer=&mut doc.composition_mut().layers[0];
    layer.position=[4.,3.];layer.transform.rotation=0.2;
    let full_gpu=full(&doc);
    let reference=render::at_time(&doc,t).unwrap();
    for (i,(a,b)) in full_gpu.pixels.iter().zip(&reference.pixels).enumerate() {
        assert!((a[3]-b[3]).abs()<0.016,"pixel {i}: {a:?} {b:?}");
    }
    let proxy=render::at_time_gpu_preview_cancelable(&doc,t,2,&||false).unwrap().readback_image().unwrap();
    assert_eq!((proxy.width,proxy.height),(64,64));
    // Native half-resolution coverage is sampled at distinct points; compare
    // against a Full 2x2 box oracle with a bounded aggregate edge error.
    let mut error=0.0;
    for y in 0..64 {for x in 0..64 {
        let expected=(alpha(&full_gpu,2*x,2*y)+alpha(&full_gpu,2*x+1,2*y)
            +alpha(&full_gpu,2*x,2*y+1)+alpha(&full_gpu,2*x+1,2*y+1))*0.25;
        error+=(alpha(&proxy,x,y)-expected).abs();
    }}
    assert!(error/4096.<0.012,"mean alpha proxy error {}",error/4096.);
    if let Some(path)=std::env::var_os("AF_AXIS_FEATHER_FIXTURE") {
        std::fs::write(path,doc.serialize().unwrap()).unwrap();
    }
}

#[test]
#[ignore = "native GPU; authored feather vs paused high-density crop, cold/warm and proxy"]
fn native_gpu_mask_feather_parked_viewport_matches_playback_authored_samples() {
    let mut doc=axis_feather_document();
    editor::feature(&mut doc,"transform-2d.v1");
    let layer=&mut doc.composition_mut().layers[0];
    layer.position=[4.,3.];layer.transform.rotation=0.2;
    let mut variants=Vec::new();
    variants.push(doc.clone());
    let mut vertical=doc.clone();
    vertical.composition_mut().layers[0].masks[0].feather=0.;
    vertical.composition_mut().layers[0].masks[0].feather_y=Some(8.);
    variants.push(vertical);
    let mut linked=doc.clone();linked.composition_mut().layers[0].masks[0].feather_y=None;
    variants.push(linked.clone());
    let mut equal=linked.clone();equal.composition_mut().layers[0].masks[0].feather_y=Some(8.);
    variants.push(equal.clone());
    let mut animated=doc.clone();editor::feature(&mut animated,"animated-masks.v1");
    animated.composition_mut().layers[0].tracks=serde_json::from_value(serde_json::json!([
        {"property":"mask/axes/feather","interpolation":"linear","keys":[{"time":Time::new(0,1).unwrap(),"value":8.},{"time":Time::new(1,1).unwrap(),"value":2.}]},
        {"property":"mask/axes/featherY","interpolation":"linear","keys":[{"time":Time::new(0,1).unwrap(),"value":0.},{"time":Time::new(1,1).unwrap(),"value":8.}]}
    ])).unwrap();
    variants.push(animated);
    for doc in variants {
        let doc=aetherflow_headless::document::Document::parse(&doc.serialize().unwrap()).unwrap();
        assert!(render::composition_requires_authored_mask_sampling(&doc));
        for time in [Time::new(0,1).unwrap(),Time::new(1,2).unwrap(),Time::new(1,1).unwrap()]{
            render::purge_gpu_vector_frame_cache();
            let full=render::at_time_gpu_preview_cancelable(&doc,time,1,&||false).unwrap().readback_image().unwrap();
            let partial=full.pixels.iter().filter(|p|p[3]>0.06&&p[3]<0.94).count();
            assert!(partial>150,"authored filtered transition missing: {partial}");
            // At odd zoom 3× each authored sample center maps to an exact
            // viewport pixel center, even when a cropped region is requested.
            let viewport=render::viewport_gpu_cancelable(&doc,time,[16.,12.],3.,[288,300],&||false).unwrap().readback_image().unwrap();
            let warm=render::viewport_gpu_cancelable(&doc,time,[16.,12.],3.,[288,300],&||false).unwrap().readback_image().unwrap();
            assert_eq!(viewport.pixels,warm.pixels);
            let mut transition=0;
            for y in 0..100 {for x in 0..96 {
                let a=full.pixels[((y+12)*128+x+16) as usize];
                let b=viewport.pixels[((y*3+1)*288+x*3+1) as usize];
                if a[3]>0.06&&a[3]<0.94{transition+=1;}
                for c in 0..4 {assert!((a[c]-b[c]).abs()<0.012,"paused shrank authored feather at ({x},{y}): {a:?} {b:?}");}
            }}
            assert!(transition>100);
            let half=render::at_time_gpu_preview_cancelable(&doc,time,2,&||false).unwrap().readback_image().unwrap();
            let mut error=0.;
            for y in 0..64 {for x in 0..64 {
                let base=(y*2*128+x*2) as usize;
                let expected=(full.pixels[base][3]+full.pixels[base+1][3]+full.pixels[base+128][3]+full.pixels[base+129][3])*0.25;
                error+=(half.pixels[(y*64+x) as usize][3]-expected).abs();
            }}
            assert!(error/4096.<0.012,"proxy alpha error {}",error/4096.);
        }
    }
    // Legacy linked feather and explicitly equal axes now agree at Full and
    // reduced targets, including odd partition dimensions.
    for d in [&mut linked,&mut equal] {d.composition_mut().width=129;d.composition_mut().height=127;}
    for quality in [1,2,4] {
        let render=|d:&aetherflow_headless::document::Document|render::at_time_gpu_preview_cancelable(d,Time::new(0,1).unwrap(),quality,&||false).unwrap().readback_image().unwrap().pixels;
        assert_eq!(render(&linked),render(&equal),"linked/explicit equal axes at q={quality}");
    }
}
