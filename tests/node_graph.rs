use aetherflow_headless::{
    document::Document,
    editor,
    node_graph::{self as graph, Graph},
    render,
    session::{Command, Session},
};
mod gpu_test_support;

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn active_graph_keeps_source_effect_and_output_frames_resident() {
    use std::sync::Mutex;

    static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());
    let _lock = GPU_TEST_LOCK.lock().unwrap();
    const COLOR_GAIN: &str = "studio.aetherflow.color-gain";
    let packages = gpu_test_support::GpuRegistry::new(&[COLOR_GAIN]);
    packages.enable(&[COLOR_GAIN]);

    let mut doc = editor::blank();
    doc.composition_mut().width = 8;
    doc.composition_mut().height = 8;
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = None;
    layer.size = [8.0, 8.0];
    layer.position = [0.0, 0.0];
    layer.color_linear = [0.2, 0.4, 0.5, 0.5];
    layer.tracks.clear();
    let layer_id = layer.id.clone();

    let mut graph = Graph::default();
    let mut source = graph::new_node(&graph, "source");
    source.layer = Some(layer_id);
    let source_id = source.id.clone();
    graph.nodes.push(source);
    let mut effect = graph::new_node(&graph, "effect");
    effect.source = Some(source_id);
    let mut color_gain = aetherflow_headless::effects::default_effect(COLOR_GAIN);
    color_gain.amount = 2.0;
    effect.effect = Some(color_gain);
    let effect_id = effect.id.clone();
    graph.nodes.push(effect);
    let mut output = graph::new_node(&graph, "output");
    output.source = Some(effect_id);
    graph.nodes.push(output);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    doc.validate().unwrap();

    aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
    let frame = render::at_time_gpu_cancelable(
        &doc,
        aetherflow_headless::document::Time::new(1, 2).unwrap(),
        &|| false,
    )
    .unwrap();
    assert_eq!((frame.width(), frame.height()), (8, 8));
    let pixel = frame.readback_image().unwrap().pixels[0];
    for (channel, expected) in [0.2_f32, 0.4, 0.5, 0.5].into_iter().enumerate() {
        assert!(
            (pixel[channel] - expected).abs() < 1.0 / 255.0,
            "channel {channel}: {} != {expected}",
            pixel[channel]
        );
    }
    let stats = aetherflow_headless::plugin_api::cpu_effect_worker_stats();
    assert_eq!(stats.successful_starts, 0);
    assert_eq!(stats.successful_requests, 0);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn reduced_graph_dispatches_effect_stack_composite_and_matte_at_target_extent() {
    use std::sync::Mutex;

    static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());
    let _lock = GPU_TEST_LOCK.lock().unwrap();
    const COLOR_GAIN: &str = "studio.aetherflow.color-gain";
    let packages = gpu_test_support::GpuRegistry::new(&[COLOR_GAIN]);
    packages.enable(&[COLOR_GAIN]);

    let mut doc = editor::blank();
    {
        let composition = doc.composition_mut();
        composition.width = 17;
        composition.height = 11;
        let layer = &mut composition.layers[0];
        layer.source = None;
        layer.size = [17.0, 11.0];
        layer.position = [0.0, 0.0];
        layer.color_linear = [0.2, 0.4, 0.5, 0.5];
        layer.tracks.clear();
        layer.effects.clear();
    }
    let layer_id = doc.composition().layers[0].id.clone();
    let mut graph = Graph::default();
    let mut source = graph::new_node(&graph, "source");
    source.layer = Some(layer_id.clone());
    let source_id = source.id.clone();
    graph.nodes.push(source);

    let mut input = graph::new_node(&graph, "layer_input");
    input.layer = Some(layer_id.clone());
    let input_id = input.id.clone();
    graph.nodes.push(input);

    let mut effect = graph::new_node(&graph, "effect");
    effect.source = Some(input_id.clone());
    let mut color_gain = aetherflow_headless::effects::default_effect(COLOR_GAIN);
    color_gain.amount = 1.25;
    effect.effect = Some(color_gain);
    let effect_id = effect.id.clone();
    graph.nodes.push(effect);

    let mut stack = graph::new_node(&graph, "composition_stack");
    let stack_id = stack.id.clone();
    stack.layer_inputs.push(graph::LayerInputBinding {
        layer_id,
        node_id: effect_id,
    });
    graph.nodes.push(stack);

    let mut composite = graph::new_node(&graph, "composite");
    composite.source = Some(stack_id);
    composite.secondary = Some(source_id.clone());
    composite.mode = "normal".into();
    let composite_id = composite.id.clone();
    graph.nodes.push(composite);

    let mut matte = graph::new_node(&graph, "matte");
    matte.source = Some(composite_id);
    matte.secondary = Some(source_id);
    matte.mode = "alpha".into();
    let matte_id = matte.id.clone();
    graph.nodes.push(matte);
    let mut output = graph::new_node(&graph, "output");
    output.source = Some(matte_id);
    graph.nodes.push(output);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    doc.validate().unwrap();
    let serialized = doc.serialize().unwrap();
    let time = aetherflow_headless::document::Time::new(3, 2).unwrap();

    for (divisor, expected_extent) in [(2, (9, 6)), (4, (5, 3))] {
        let target =
            aetherflow_headless::render::RenderTarget::for_composition(doc.composition(), divisor)
                .unwrap();
        aetherflow_headless::gpu_effects::clear_reports();
        aetherflow_headless::gpu_graph_ops::clear_dispatch_reports();
        aetherflow_headless::gpu_compositor::clear_canvas_extent_reports();
        let frame = render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false).unwrap();
        assert_eq!((frame.width(), frame.height()), expected_extent);
        let effect_reports = aetherflow_headless::gpu_effects::take_reports();
        assert_eq!(effect_reports.len(), 1);
        assert_eq!(
            (effect_reports[0].width, effect_reports[0].height),
            expected_extent,
            "effect stage must run at preview resolution"
        );
        let graph_ops = aetherflow_headless::gpu_graph_ops::take_dispatch_reports();
        assert_eq!(graph_ops.len(), 2);
        assert!(graph_ops
            .iter()
            .all(|report| { (report.width, report.height) == expected_extent }));
        assert!(graph_ops.iter().any(|report| report.mode == 0));
        assert!(graph_ops.iter().any(|report| report.mode == 9));
        let canvas_extents = aetherflow_headless::gpu_compositor::take_canvas_extent_reports();
        assert!(
            canvas_extents.contains(&(expected_extent.0, expected_extent.1)),
            "Timeline Stack must allocate a canvas at the preview extent: {canvas_extents:?}"
        );
        let pixel = frame.readback_image().unwrap().pixels[0];
        assert!(pixel.iter().all(|value| value.is_finite()));
        assert_eq!(doc.serialize().unwrap(), serialized);
        assert_eq!(target.extent, [expected_extent.0, expected_extent.1]);
    }
    packages.disable();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn canonical_preview_reduces_animated_effect_matte_opacity_and_blend_without_mutation() {
    use aetherflow_headless::document::{Key, LayerTiming, Mask, Shape, Time, Track, TrackMatte};
    use std::sync::Mutex;

    static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());
    let _lock = GPU_TEST_LOCK.lock().unwrap();
    const COLOR_GAIN: &str = "studio.aetherflow.color-gain";
    let packages = gpu_test_support::GpuRegistry::new(&[COLOR_GAIN]);
    packages.enable(&[COLOR_GAIN]);

    let mut doc = editor::blank();
    editor::feature(&mut doc, "layer-timing.v1");
    editor::feature(&mut doc, "color-effects.v1");
    editor::feature(&mut doc, "image-effects.v1");
    aetherflow_headless::editor::feature(&mut doc, "blend-mattes.v1");
    aetherflow_headless::editor::feature(&mut doc, "effect-identities.v1");
    aetherflow_headless::editor::feature(&mut doc, "shape-masks.v1");
    {
        let composition = doc.composition_mut();
        composition.width = 17;
        composition.height = 11;
        let mut matte = composition.layers[0].clone();
        matte.id = "preview-matte-source".into();
        matte.source = None;
        matte.position = [0.0, 0.0];
        matte.size = [17.0, 11.0];
        matte.color_linear = [0.35, 0.25, 0.15, 0.6];
        matte.opacity = 1.0;
        matte.visible = false;
        matte.effects.clear();
        matte.matte = None;
        matte.tracks.clear();
        matte.masks = vec![Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "rectangle".into(),
                points: vec![[4.5, 0.5], [16.0, 8.25]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        }];

        let mut backdrop = matte.clone();
        backdrop.id = "preview-backdrop".into();
        backdrop.color_linear = [0.15, 0.55, 0.3, 0.9];
        backdrop.opacity = 0.45;
        backdrop.masks.clear();
        backdrop.visible = true;

        let mut foreground = matte.clone();
        foreground.id = "preview-foreground".into();
        foreground.color_linear = [0.7, 0.4, 0.25, 0.8];
        foreground.opacity = 0.65;
        foreground.visible = true;
        foreground.blend = "multiply".into();
        foreground.matte = Some(TrackMatte {
            layer: matte.id.clone(),
            mode: "alpha".into(),
        });
        foreground.timing = Some(LayerTiming {
            start: Time::new(0, 1).unwrap(),
            in_point: Time::new(0, 1).unwrap(),
            out_point: Time::new(2, 1).unwrap(),
        });
        foreground.render_time = Some(Time::new(1, 2).unwrap());
        foreground.masks = vec![Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "rectangle".into(),
                // A spatially varying matte makes the authored-resolution
                // composition observably different from compositing already
                // reduced source and matte images.
                points: vec![[2.25, 1.5], [14.75, 9.5]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        }];
        let mut effect = aetherflow_headless::effects::default_effect(COLOR_GAIN);
        effect.id = Some("stable-preview-effect".into());
        effect.amount = 0.75;
        effect.animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: "linear".into(),
                keys: vec![
                    Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(0.5),
                        tangents: None,
                    },
                    Key {
                        time: Time::new(1, 1).unwrap(),
                        value: serde_json::json!(1.5),
                        tangents: None,
                    },
                ],
            },
        );
        foreground.effects = vec![effect];
        composition.layers = vec![matte, backdrop, foreground];
        composition.layer_order = vec![
            "preview-matte-source".into(),
            "preview-backdrop".into(),
            "preview-foreground".into(),
        ];
    }
    doc.validate().unwrap();
    let before = doc.serialize().unwrap();
    let time = Time::new(3, 4).unwrap();
    let cpu = render::at_time(&doc, time).unwrap();
    // The layer colors are constant, but separate fractional masks make
    // source and matte coverage spatially varying. Derive every authored pixel
    // from TinySkia coverage and scalar blend math; Color Gain itself is also
    // GPU-backed in the CPU renderer, so this is the independent oracle.
    let foreground = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == "preview-foreground")
        .unwrap();
    let effect_time = foreground.render_time.unwrap();
    let gain =
        aetherflow_headless::effects::animated(&foreground.effects[0], effect_time).amount as f32;
    assert_eq!(effect_time, Time::new(1, 2).unwrap());
    assert!((gain - 1.0).abs() < f32::EPSILON);
    let source_alpha = 0.8_f32 * 0.65_f32;
    let backdrop_alpha = 0.9_f32 * 0.45_f32;
    let backdrop_rgb = [0.15_f32, 0.55, 0.3].map(|channel| channel * backdrop_alpha);
    let analytic_for_gain_and_coverage = |gain: f32,
                                          source_coverage: f32,
                                          matte_coverage: f32|
     -> [f32; 4] {
        let matte_alpha = 0.6_f32 * matte_coverage;
        let foreground_alpha = source_alpha * source_coverage * matte_alpha;
        let foreground_rgb = [0.7_f32, 0.4, 0.25].map(|channel| {
            (channel * source_alpha * gain).clamp(0.0, source_alpha) * source_coverage * matte_alpha
        });
        std::array::from_fn(|channel| {
            if channel == 3 {
                foreground_alpha + backdrop_alpha * (1.0 - foreground_alpha)
            } else {
                let source_straight = if foreground_alpha > 0.0 {
                    foreground_rgb[channel] / foreground_alpha
                } else {
                    0.0
                };
                let backdrop_straight = backdrop_rgb[channel] / backdrop_alpha;
                foreground_rgb[channel] * (1.0 - backdrop_alpha)
                    + backdrop_rgb[channel] * (1.0 - foreground_alpha)
                    + foreground_alpha * backdrop_alpha * source_straight * backdrop_straight
            }
        })
    };
    let foreground = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == "preview-foreground")
        .unwrap();
    let source_coverage = aetherflow_headless::vector_coverage::mask(
        foreground,
        [17.0, 11.0],
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        17,
        11,
    )
    .expect("independent TinySkia mask oracle must rasterize foreground coverage");
    let matte_layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == "preview-matte-source")
        .unwrap();
    let matte_coverage = aetherflow_headless::vector_coverage::mask(
        matte_layer,
        [17.0, 11.0],
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        17,
        11,
    )
    .expect("independent TinySkia mask oracle must rasterize matte coverage");
    for mask in [&source_coverage, &matte_coverage] {
        assert!(mask.data().contains(&0));
        assert!(mask.data().contains(&255));
        assert!(mask.data().iter().any(|value| *value > 0 && *value < 255));
    }
    let mut source_sum = 0.0_f64;
    let mut matte_sum = 0.0_f64;
    let mut product_sum = 0.0_f64;
    for index in 0..cpu.pixels.len() {
        let source_cov = f32::from(source_coverage.data()[index]) / 255.0;
        let matte_cov = f32::from(matte_coverage.data()[index]) / 255.0;
        source_sum += f64::from(source_cov);
        matte_sum += f64::from(matte_cov);
        product_sum += f64::from(source_cov * matte_cov);
        let expected = analytic_for_gain_and_coverage(gain, source_cov, matte_cov);
        let source = cpu.pixels[index];
        for channel in 0..4 {
            assert!(
                (source[channel] - expected[channel]).abs() < 2.0e-6,
                "authored nonuniform source/matte oracle pixel={index} channel={channel}: CPU={} analytic={}",
                source[channel],
                expected[channel]
            );
        }
    }
    let sample_count = cpu.pixels.len() as f64;
    let reduced_product = product_sum / sample_count;
    let product_of_reductions = (source_sum / sample_count) * (matte_sum / sample_count);
    assert!(
        (reduced_product - product_of_reductions).abs() > 1.0e-3,
        "nonuniform masks must witness downsample(A*B) != downsample(A)*downsample(B): composed={reduced_product} separate={product_of_reductions}"
    );
    aetherflow_headless::render::reset_cpu_pixel_path_counters();
    aetherflow_headless::gpu_graph_ops::clear_dispatch_reports();
    aetherflow_headless::gpu_effects::clear_reports();

    // Compare the animated document with two explicit amount controls. If the
    // animated result lands on the authored .75 value, the first divergence is
    // effect evaluation/propagation rather than matte, mask, or blend math.
    for control_gain in [0.75_f32, gain] {
        let mut control = doc.clone();
        let control_layer = control
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == "preview-foreground")
            .unwrap();
        control_layer.effects[0].amount = f64::from(control_gain);
        control_layer.effects[0].animation.clear();
        let control_frame =
            render::at_time_gpu_preview_cancelable(&control, time, 2, &|| false).unwrap();
        let control_image = control_frame.readback_image().unwrap();
        let control_pixel = control_image.pixels
            [(control_image.height / 2 * control_image.width + control_image.width / 2) as usize];
        let center = (11 / 2 * 17 + 17 / 2) as usize;
        let control_source_coverage = f32::from(source_coverage.data()[center]) / 255.0;
        let control_matte_coverage = f32::from(matte_coverage.data()[center]) / 255.0;
        let control_expected = analytic_for_gain_and_coverage(
            control_gain,
            control_source_coverage,
            control_matte_coverage,
        );
        for channel in 0..4 {
            assert!(
                (control_pixel[channel] - control_expected[channel]).abs() < 2.0e-6,
                "explicit gain control {control_gain} channel {channel}: GPU={} analytic={}",
                control_pixel[channel],
                control_expected[channel]
            );
        }
    }
    aetherflow_headless::gpu_effects::clear_reports();
    aetherflow_headless::gpu_graph_ops::clear_dispatch_reports();
    aetherflow_headless::gpu_compositor::clear_canvas_extent_reports();

    for (divisor, extent) in [(2, (9, 6)), (4, (5, 3))] {
        let frame = render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false).unwrap();
        assert_eq!((frame.width(), frame.height()), extent);
        let output = frame.readback_image().unwrap();
        for ty in 0..output.height {
            for tx in 0..output.width {
                let x0 = f64::from(tx) * f64::from(cpu.width) / f64::from(frame.width());
                let x1 = f64::from(tx + 1) * f64::from(cpu.width) / f64::from(frame.width());
                let y0 = f64::from(ty) * f64::from(cpu.height) / f64::from(frame.height());
                let y1 = f64::from(ty + 1) * f64::from(cpu.height) / f64::from(frame.height());
                let mut expected = [0.0_f64; 4];
                let mut area = 0.0;
                for sy in y0.floor() as u32..y1.ceil() as u32 {
                    for sx in x0.floor() as u32..x1.ceil() as u32 {
                        let overlap_x =
                            (x1.min(f64::from(sx + 1)) - x0.max(f64::from(sx))).max(0.0);
                        let overlap_y =
                            (y1.min(f64::from(sy + 1)) - y0.max(f64::from(sy))).max(0.0);
                        let weight = overlap_x * overlap_y;
                        area += weight;
                        let source_index = (sy * cpu.width + sx) as usize;
                        let source_cov = f32::from(source_coverage.data()[source_index]) / 255.0;
                        let matte_cov = f32::from(matte_coverage.data()[source_index]) / 255.0;
                        let composed = analytic_for_gain_and_coverage(gain, source_cov, matte_cov);
                        for channel in 0..4 {
                            expected[channel] += f64::from(composed[channel]) * weight;
                        }
                    }
                }
                let actual = output.pixels[(ty * output.width + tx) as usize];
                for channel in 0..4 {
                    let expected = (expected[channel] / area) as f32;
                    assert!(
                        (actual[channel] - expected).abs() < 2.0e-6,
                        "q={divisor} pixel=({tx},{ty}) channel={channel}: GPU={} authored-composite-area={expected}",
                        actual[channel],
                    );
                }
            }
        }
    }
    assert_eq!(
        doc.serialize().unwrap(),
        before,
        "preview must not rewrite authored tracks, timing, IDs, or stack order"
    );
    let counters = aetherflow_headless::render::cpu_pixel_path_counters();
    assert_eq!(counters.reference_render_calls, 0);
    assert_eq!(counters.precision_image_calls, 0);
    assert_eq!(counters.rgba8_pack_calls, 0);
    let effect_reports = aetherflow_headless::gpu_effects::take_reports();
    assert_eq!(effect_reports.len(), 2);
    assert!(effect_reports
        .iter()
        .all(|report| (report.width, report.height) == (17, 11)));
    let graph_reports = aetherflow_headless::gpu_graph_ops::take_dispatch_reports();
    eprintln!("canonical preview graph dispatches: {graph_reports:?}");
    assert!(
        graph_reports
            .iter()
            .any(|report| { (report.width, report.height, report.mode) == (17, 11, 9) }),
        "alpha matte must dispatch at authored extent before final reduction: {graph_reports:?}"
    );
    let canvas_extents = aetherflow_headless::gpu_compositor::take_canvas_extent_reports();
    assert!(
        canvas_extents.contains(&(9, 6)),
        "q2 final reduction must be recorded: {canvas_extents:?}"
    );
    assert!(
        canvas_extents.contains(&(5, 3)),
        "q4 final reduction must be recorded: {canvas_extents:?}"
    );
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn canonical_preview_resizes_nested_source_with_authored_child_extent_at_target() {
    canonical_preview_nested_target_oracle(false, None);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn canonical_preview_nested_target_oracle_checks_animated_gains_and_screen_backdrop() {
    canonical_preview_nested_target_oracle(true, None);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn canonical_preview_nested_target_oracle_checks_explicit_8bpc_precision() {
    canonical_preview_nested_target_oracle(false, Some(8));
    canonical_preview_nested_target_oracle(true, Some(8));
}

fn canonical_preview_nested_target_oracle(
    nonidentity_gains_and_backdrop: bool,
    working_precision: Option<u32>,
) {
    use aetherflow_headless::document::{Key, LayerTiming, Mask, Shape, Time, Track, Transform};
    use std::sync::Mutex;

    static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());
    let _lock = GPU_TEST_LOCK.lock().unwrap();
    const COLOR_GAIN: &str = "studio.aetherflow.color-gain";
    let packages = gpu_test_support::GpuRegistry::new(&[COLOR_GAIN]);
    packages.enable(&[COLOR_GAIN]);

    let mut doc = editor::blank();
    for feature in [
        "composition-instances.v1",
        "layer-timing.v1",
        "color-effects.v1",
        "image-effects.v1",
        "effect-identities.v1",
        "blend-mattes.v1",
        "shape-masks.v1",
        "transform-2d.v1",
    ] {
        editor::feature(&mut doc, feature);
    }
    let mut child = doc.composition().clone();
    child.id = "preview-nested-child".into();
    child.name = "Nested child with a different authored extent".into();
    child.width = 9;
    child.height = 7;
    let child_layer_id = "preview-nested-child-solid".to_owned();
    child.layers[0].id = child_layer_id.clone();
    child.layers[0].source = None;
    child.layers[0].size = [9.0, 7.0];
    child.layers[0].position = [0.0, 0.0];
    child.layers[0].color_linear = [0.62, 0.28, 0.12, 0.8];
    child.layers[0].effects.clear();
    child.layers[0].tracks.clear();
    let mut child_gain = aetherflow_headless::effects::default_effect(COLOR_GAIN);
    child_gain.id = Some("stable-nested-child-gain".into());
    child_gain.amount = 0.75;
    child_gain.animation.insert(
        "amount".into(),
        Track {
            property: "amount".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(if nonidentity_gains_and_backdrop {
                        0.25
                    } else {
                        0.5
                    }),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(if nonidentity_gains_and_backdrop {
                        1.25
                    } else {
                        1.5
                    }),
                    tangents: None,
                },
            ],
        },
    );
    child.layers[0].effects.push(child_gain);
    child.layer_order = vec![child_layer_id];

    let child_composition_id = child.id.clone();
    let composition = doc.composition_mut();
    composition.width = 17;
    composition.height = 11;
    let mut background = composition.layers[0].clone();
    background.id = "preview-nested-background".into();
    background.name = "Positive screen-blend backdrop".into();
    background.source = None;
    background.size = [17.0, 11.0];
    background.position = [0.0, 0.0];
    background.transform = Transform::default();
    background.opacity = 1.0;
    background.blend = "normal".into();
    background.visible = true;
    background.color_linear = [0.18, 0.3, 0.52, 0.65];
    background.effects.clear();
    background.tracks.clear();
    background.masks.clear();
    background.shape = None;
    background.timing = None;
    background.render_time = None;

    let mut parent = composition.layers[0].clone();
    parent.id = "preview-nested-parent".into();
    parent.name = "Transformed nested source".into();
    parent.source = Some(child_composition_id.clone());
    parent.size = [13.0, 8.0];
    parent.position = [2.0, 1.0];
    parent.transform = Transform {
        rotation: 11.0,
        scale: [0.9, 1.1],
        anchor: [6.5, 4.0],
    };
    parent.opacity = 0.8;
    parent.blend = "screen".into();
    parent.visible = true;
    parent.timing = Some(LayerTiming {
        start: Time::new(0, 1).unwrap(),
        in_point: Time::new(0, 1).unwrap(),
        out_point: Time::new(2, 1).unwrap(),
    });
    parent.render_time = Some(Time::new(1, 2).unwrap());
    parent.masks = vec![Mask {
        id: None,
        name: None,
        shape: Shape {
            kind: "rectangle".into(),
            points: vec![[1.0, 1.0], [12.0, 7.0]],
        },
        inverted: false,
        enabled: true,
        mode: "intersect".into(),
        opacity: 1.0,
        feather: 0.0,
        feather_y: None,
        expansion: 0.0,
    }];
    let mut gain = aetherflow_headless::effects::default_effect(COLOR_GAIN);
    gain.id = Some("stable-nested-preview-gain".into());
    gain.amount = 0.75;
    gain.animation.insert(
        "amount".into(),
        Track {
            property: "amount".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(if nonidentity_gains_and_backdrop {
                        0.25
                    } else {
                        0.5
                    }),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(if nonidentity_gains_and_backdrop {
                        0.75
                    } else {
                        1.5
                    }),
                    tangents: None,
                },
            ],
        },
    );
    parent.effects = vec![gain];
    if nonidentity_gains_and_backdrop {
        composition.layers = vec![background, parent];
        composition.layer_order = vec![
            "preview-nested-background".into(),
            "preview-nested-parent".into(),
        ];
    } else {
        composition.layers = vec![parent];
        composition.layer_order = vec!["preview-nested-parent".into()];
    }
    doc.compositions.push(child);
    if let Some(bpc) = working_precision {
        aetherflow_headless::precision::set(&mut doc, bpc).unwrap();
    }
    doc.validate().unwrap();

    let before = doc.clone();
    let before_bytes = doc.serialize().unwrap();
    let document_fingerprint = before_bytes
        .iter()
        .fold(0xcbf29ce484222325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        });
    let time = Time::new(3, 4).unwrap();
    let cpu = render::at_time(&doc, time).unwrap();
    assert_eq!((cpu.width, cpu.height), (17, 11));
    let depth = aetherflow_headless::precision::depth(&doc);
    assert_eq!(depth, working_precision.unwrap_or(32));
    let child_gain_at_render_time = if nonidentity_gains_and_backdrop {
        0.75
    } else {
        1.0
    };
    let parent_gain_at_render_time = if nonidentity_gains_and_backdrop {
        0.5
    } else {
        1.0
    };
    if nonidentity_gains_and_backdrop {
        assert_eq!(0.25 + (1.25 - 0.25) * 0.5, child_gain_at_render_time);
        assert_eq!(0.25 + (0.75 - 0.25) * 0.5, parent_gain_at_render_time);
    } else {
        assert_eq!(0.5 + (1.5 - 0.5) * 0.5, child_gain_at_render_time);
        assert_eq!(0.5 + (1.5 - 0.5) * 0.5, parent_gain_at_render_time);
    }

    // Independent target-domain reference for this fixture. It evaluates the
    // child as a constant premultiplied source, uses the documented nearest
    // source-layer lookup, and rasterizes the authored parent mask with the
    // independent TinySkia CPU mask implementation at the target extent. The
    // original case retains identity gain over transparency. The second
    // case uses nonidentity child/parent gains and a positive screen backdrop;
    // both are evaluated independently at authored render_time 0.5. Match the
    // actual stage boundaries: the child canvas quantizes before its effect;
    // the gain remains float until the parent source-layer opacity pass
    // quantizes; parent mask and gain remain float until screen compositing.
    let quantize_for_depth = |value: [f32; 4]| {
        if depth == 32 {
            return value;
        }
        let old_alpha = value[3].clamp(0.0, 1.0);
        let levels = if depth == 8 { 255.0 } else { 65_535.0 };
        let alpha = (old_alpha * levels).round() / levels;
        let mut result = [0.0; 4];
        for channel in 0..3 {
            let straight = if old_alpha > 0.0 {
                value[channel] / old_alpha
            } else {
                0.0
            };
            result[channel] = (straight.clamp(0.0, 1.0) * levels).round() / levels * alpha;
        }
        result[3] = alpha;
        result
    };
    let screen_blend = |dst: [f32; 4], src: [f32; 4]| {
        let source_alpha = src[3];
        let destination_alpha = dst[3];
        let mut result = [0.0; 4];
        for channel in 0..3 {
            let source = if source_alpha > 0.0 {
                src[channel] / source_alpha
            } else {
                0.0
            };
            let destination = if destination_alpha > 0.0 {
                dst[channel] / destination_alpha
            } else {
                0.0
            };
            let mixed = source + destination - source * destination;
            result[channel] = src[channel] * (1.0 - destination_alpha)
                + dst[channel] * (1.0 - source_alpha)
                + source_alpha * destination_alpha * mixed;
        }
        result[3] = source_alpha + destination_alpha * (1.0 - source_alpha);
        quantize_for_depth(result)
    };
    let mut child_source_pixel = quantize_for_depth([0.62 * 0.8, 0.28 * 0.8, 0.12 * 0.8, 0.8]);
    for channel in 0..3 {
        child_source_pixel[channel] = (child_source_pixel[channel] * child_gain_at_render_time)
            .clamp(0.0, child_source_pixel[3]);
    }
    let background_pixel = if nonidentity_gains_and_backdrop {
        quantize_for_depth([0.18 * 0.65, 0.3 * 0.65, 0.52 * 0.65, 0.65])
    } else {
        [0.0; 4]
    };

    let parent_rotation = 11.0_f64.to_radians();
    let (parent_sin, parent_cos) = parent_rotation.sin_cos();
    let parent_affine = [
        parent_cos * 0.9,
        parent_sin * 0.9,
        -parent_sin * 1.1,
        parent_cos * 1.1,
        2.0 - parent_cos * 0.9 * 6.5 + parent_sin * 1.1 * 4.0,
        1.0 - parent_sin * 0.9 * 6.5 - parent_cos * 1.1 * 4.0,
    ];

    for (divisor, expected_extent) in [(2, (9, 6)), (4, (5, 3))] {
        render::reset_cpu_pixel_path_counters();
        aetherflow_headless::gpu_effects::clear_reports();
        aetherflow_headless::gpu_compositor::clear_canvas_extent_reports();
        let frame = render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false).unwrap();
        assert_eq!((frame.width(), frame.height()), expected_extent);
        let output = frame.readback_image().unwrap();
        let target_scale_x = f64::from(expected_extent.0) / 17.0;
        let target_scale_y = f64::from(expected_extent.1) / 11.0;
        let target_world = [
            parent_affine[0] * target_scale_x,
            parent_affine[1] * target_scale_y,
            parent_affine[2] * target_scale_x,
            parent_affine[3] * target_scale_y,
            parent_affine[4] * target_scale_x,
            parent_affine[5] * target_scale_y,
        ];
        let determinant = parent_affine[0] * parent_affine[3] - parent_affine[1] * parent_affine[2];
        let parent_inverse = [
            parent_affine[3] / determinant,
            -parent_affine[1] / determinant,
            -parent_affine[2] / determinant,
            parent_affine[0] / determinant,
            (parent_affine[2] * parent_affine[5] - parent_affine[3] * parent_affine[4])
                / determinant,
            (parent_affine[1] * parent_affine[4] - parent_affine[0] * parent_affine[5])
                / determinant,
        ];
        let mask = aetherflow_headless::vector_coverage::mask(
            &doc.composition().layers[usize::from(nonidentity_gains_and_backdrop)],
            [9.0, 7.0],
            target_world,
            expected_extent.0,
            expected_extent.1,
        )
        .expect("independent CPU mask reference must rasterize at target extent");
        assert_eq!(mask.data().len(), output.pixels.len());
        let child_extent = (9_u32.div_ceil(divisor), 7_u32.div_ceil(divisor));
        let child_target_pixels =
            vec![child_source_pixel; (child_extent.0 * child_extent.1) as usize];
        let mut target_reference_differences = 0_u32;
        let mut target_reference_max_delta = 0.0_f32;
        let mut target_reference_pixels = 0_u32;
        for ty in 0..output.height {
            for tx in 0..output.width {
                let authored_x = (f64::from(tx) + 0.5) * 17.0 / f64::from(output.width);
                let authored_y = (f64::from(ty) + 0.5) * 11.0 / f64::from(output.height);
                let local_x = parent_inverse[0] * authored_x
                    + parent_inverse[2] * authored_y
                    + parent_inverse[4];
                let local_y = parent_inverse[1] * authored_x
                    + parent_inverse[3] * authored_y
                    + parent_inverse[5];
                let mut expected = background_pixel;
                if local_x >= 0.0 && local_y >= 0.0 && local_x < 9.0 && local_y < 7.0 {
                    let child_x = ((local_x / 9.0 * f64::from(child_extent.0)).floor() as u32)
                        .min(child_extent.0 - 1);
                    let child_y = ((local_y / 7.0 * f64::from(child_extent.1)).floor() as u32)
                        .min(child_extent.1 - 1);
                    let child_texel = (child_y * child_extent.0 + child_x) as usize;
                    let source_with_opacity = quantize_for_depth(
                        child_target_pixels[child_texel].map(|value| value * 0.8),
                    );
                    let coverage =
                        f32::from(mask.data()[(ty * output.width + tx) as usize]) / 255.0;
                    let mut parent_pixel = source_with_opacity.map(|value| value * coverage);
                    for channel in 0..3 {
                        parent_pixel[channel] = (parent_pixel[channel]
                            * parent_gain_at_render_time)
                            .clamp(0.0, parent_pixel[3]);
                    }
                    expected = screen_blend(background_pixel, parent_pixel);
                }
                let index = (ty * output.width + tx) as usize;
                if expected[3] > 0.0 || output.pixels[index][3] > 0.0 {
                    target_reference_pixels += 1;
                }
                let mut pixel_differs = false;
                for (channel, expected_channel) in expected.iter().enumerate() {
                    let delta = (output.pixels[index][channel] - *expected_channel).abs();
                    target_reference_max_delta = target_reference_max_delta.max(delta);
                    pixel_differs |= delta > 2.0e-6;
                }
                if pixel_differs {
                    target_reference_differences += 1;
                }
            }
        }
        eprintln!(
            "nested independent target-raster oracle ({}, {}bpc, doc={document_fingerprint:016x}) q{divisor}: {target_reference_pixels} covered pixels, {target_reference_differences} differing pixels, max RGBA delta {target_reference_max_delta}",
            if nonidentity_gains_and_backdrop {
                "animated gains + screen backdrop"
            } else {
                "identity gains + transparent backdrop"
            },
            depth
        );
        assert!(
            target_reference_pixels > 0,
            "target reference must be nonvacuous"
        );
        assert_eq!(
            target_reference_differences, 0,
            "nested animated target-raster reference differs at q{divisor}; max delta {target_reference_max_delta}"
        );
        // The preview contract rasterizes at target pixel centers. Keep the
        // separate render::at_time area-box diagnostic measured below. That
        // renderer may use GPU adapters for bundled effects, and area reduction
        // is a different sampling rule at transformed edges; it is not the
        // independent target-raster expected value above.
        let mut area_difference_pixels = 0_u32;
        let mut area_max_delta = 0.0_f32;
        let mut center_difference_pixels = 0_u32;
        let mut center_max_delta = 0.0_f32;
        for ty in 0..output.height {
            for tx in 0..output.width {
                let x0 = f64::from(tx) * 17.0 / f64::from(output.width);
                let x1 = f64::from(tx + 1) * 17.0 / f64::from(output.width);
                let y0 = f64::from(ty) * 11.0 / f64::from(output.height);
                let y1 = f64::from(ty + 1) * 11.0 / f64::from(output.height);
                let mut expected = [0.0_f64; 4];
                let mut area = 0.0;
                for sy in y0.floor() as u32..y1.ceil() as u32 {
                    for sx in x0.floor() as u32..x1.ceil() as u32 {
                        let weight = (x1.min(f64::from(sx + 1)) - x0.max(f64::from(sx))).max(0.0)
                            * (y1.min(f64::from(sy + 1)) - y0.max(f64::from(sy))).max(0.0);
                        area += weight;
                        for (channel, expected_channel) in expected.iter_mut().enumerate() {
                            *expected_channel +=
                                f64::from(cpu.pixels[(sy * cpu.width + sx) as usize][channel])
                                    * weight;
                        }
                    }
                }
                let center_x = (f64::from(tx) + 0.5) * 17.0 / f64::from(output.width);
                let center_y = (f64::from(ty) + 0.5) * 11.0 / f64::from(output.height);
                let sample_x = center_x - 0.5;
                let sample_y = center_y - 0.5;
                let x_floor = sample_x.floor();
                let y_floor = sample_y.floor();
                let x0 = (x_floor as i64).clamp(0, i64::from(cpu.width - 1)) as u32;
                let y0 = (y_floor as i64).clamp(0, i64::from(cpu.height - 1)) as u32;
                let x1 = (x0 + 1).min(cpu.width - 1);
                let y1 = (y0 + 1).min(cpu.height - 1);
                let fx = (sample_x - x_floor).clamp(0.0, 1.0);
                let fy = (sample_y - y_floor).clamp(0.0, 1.0);
                let mut target_reference = [0.0_f32; 4];
                for channel in 0..4 {
                    let actual = output.pixels[(ty * output.width + tx) as usize][channel];
                    let a = cpu.pixels[(y0 * cpu.width + x0) as usize][channel];
                    let b = cpu.pixels[(y0 * cpu.width + x1) as usize][channel];
                    let c = cpu.pixels[(y1 * cpu.width + x0) as usize][channel];
                    let d = cpu.pixels[(y1 * cpu.width + x1) as usize][channel];
                    target_reference[channel] = ((f64::from(a) * (1.0 - fx) + f64::from(b) * fx)
                        * (1.0 - fy)
                        + (f64::from(c) * (1.0 - fx) + f64::from(d) * fx) * fy)
                        as f32;
                    let center_delta = (actual - target_reference[channel]).abs();
                    center_max_delta = center_max_delta.max(center_delta);
                    if channel == 0 && center_delta > 2.0e-6 {
                        center_difference_pixels += 1;
                    }
                    let area_expected = (expected[channel] / area) as f32;
                    area_max_delta = area_max_delta.max((actual - area_expected).abs());
                    if (actual - area_expected).abs() > 2.0e-6 {
                        area_difference_pixels += u32::from(channel == 0);
                    }
                }
            }
        }
        eprintln!(
            "nested preview diagnostics ({}, doc={document_fingerprint:016x}) q{divisor}: full-render center-sample differences {center_difference_pixels} pixels/max {center_max_delta}; render::at_time area-box differences {area_difference_pixels} pixels/max {area_max_delta}",
            if nonidentity_gains_and_backdrop {
                "animated gains + screen backdrop"
            } else {
                "identity gains + transparent backdrop"
            }
        );
        let reports = aetherflow_headless::gpu_effects::take_reports();
        let child_extent = (9_u32.div_ceil(divisor), 7_u32.div_ceil(divisor));
        assert!(
            reports.iter().any(|report| {
                report.effects.iter().any(|effect| effect == COLOR_GAIN)
                    && (report.width, report.height) == child_extent
            }),
            "nested child effect must dispatch at its reduced extent {child_extent:?}: {reports:?}"
        );
        assert!(
            reports.iter().any(|report| {
                report.effects.iter().any(|effect| effect == COLOR_GAIN)
                    && (report.width, report.height) == expected_extent
            }),
            "parent effect must dispatch at preview extent {expected_extent:?}: {reports:?}"
        );
        assert!(
            !reports.iter().any(|report| {
                report.effects.iter().any(|effect| effect == COLOR_GAIN)
                    && (report.width, report.height) == (9, 7)
            }),
            "nested child effect still ran at authored extent: {reports:?}"
        );
        assert!(
            aetherflow_headless::gpu_compositor::take_canvas_extent_reports()
                .contains(&(expected_extent.0, expected_extent.1)),
            "target canvas extent missing for q{divisor}"
        );
        let cpu_counters = render::cpu_pixel_path_counters();
        assert_eq!(cpu_counters, render::CpuPixelPathCounters::default());
        assert_eq!(doc, before, "preview must preserve nested authored state");
        assert_eq!(doc.serialize().unwrap(), before_bytes);
    }

    // Keep a separate, CPU-only geometry diagnostic for target-center sampling.
    // The dispatch fixture above intentionally retains animated GPU effects;
    // render::at_time would route those effect kernels through the GPU too,
    // so this companion removes only the effects while preserving the nested
    // source, transform, mask, opacity, blend, timing, and authored extents.
    let mut cpu_oracle_doc = doc.clone();
    for layer in &mut cpu_oracle_doc.composition_mut().layers {
        layer.effects.clear();
    }
    if let Some(child) = cpu_oracle_doc
        .compositions
        .iter_mut()
        .find(|composition| composition.id == child_composition_id)
    {
        for layer in &mut child.layers {
            layer.effects.clear();
        }
    }
    cpu_oracle_doc.validate().unwrap();
    let cpu_geometry_reference = render::at_time(&cpu_oracle_doc, time).unwrap();
    for (divisor, expected_extent) in [(2, (9, 6)), (4, (5, 3))] {
        let actual =
            render::at_time_gpu_preview_cancelable(&cpu_oracle_doc, time, divisor, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
        assert_eq!((actual.width, actual.height), expected_extent);
        let mut compared_pixels = 0_u32;
        let mut max_delta = 0.0_f32;
        for ty in 0..actual.height {
            for tx in 0..actual.width {
                let px = (f64::from(tx) + 0.5) * f64::from(cpu_geometry_reference.width)
                    / f64::from(actual.width)
                    - 0.5;
                let py = (f64::from(ty) + 0.5) * f64::from(cpu_geometry_reference.height)
                    / f64::from(actual.height)
                    - 0.5;
                let floor_x = px.floor();
                let floor_y = py.floor();
                let x0 =
                    (floor_x as i64).clamp(0, i64::from(cpu_geometry_reference.width - 1)) as u32;
                let y0 =
                    (floor_y as i64).clamp(0, i64::from(cpu_geometry_reference.height - 1)) as u32;
                let x1 = (x0 + 1).min(cpu_geometry_reference.width - 1);
                let y1 = (y0 + 1).min(cpu_geometry_reference.height - 1);
                let fx = (px - floor_x).clamp(0.0, 1.0);
                let fy = (py - floor_y).clamp(0.0, 1.0);
                let index = (ty * actual.width + tx) as usize;
                if actual.pixels[index][3] <= 0.05 {
                    continue;
                }
                compared_pixels += 1;
                for channel in 0..4 {
                    let a = cpu_geometry_reference.pixels
                        [(y0 * cpu_geometry_reference.width + x0) as usize][channel];
                    let b = cpu_geometry_reference.pixels
                        [(y0 * cpu_geometry_reference.width + x1) as usize][channel];
                    let c = cpu_geometry_reference.pixels
                        [(y1 * cpu_geometry_reference.width + x0) as usize][channel];
                    let d = cpu_geometry_reference.pixels
                        [(y1 * cpu_geometry_reference.width + x1) as usize][channel];
                    let expected = ((f64::from(a) * (1.0 - fx) + f64::from(b) * fx) * (1.0 - fy)
                        + (f64::from(c) * (1.0 - fx) + f64::from(d) * fx) * fy)
                        as f32;
                    max_delta = max_delta.max((actual.pixels[index][channel] - expected).abs());
                }
            }
        }
        eprintln!(
            "nested target-center CPU geometry diagnostic q{divisor}: {compared_pixels} nontransparent pixels, max RGBA delta {max_delta}"
        );
        assert!(
            compared_pixels > 0,
            "geometry diagnostic was vacuous at q{divisor}"
        );
    }
    packages.disable();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn active_graph_particle_effect_rasterizes_on_resident_gpu_frame() {
    use std::sync::Mutex;

    static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());
    let _lock = GPU_TEST_LOCK.lock().unwrap();
    const PARTICLES: &str = "com.aetherflow.builtin.particles";
    let packages = gpu_test_support::GpuRegistry::new(&[PARTICLES]);

    let (mut doc, mut graph) = fixture();
    let sprite_path = std::env::temp_dir().join(format!(
        "aetherflow-graph-particle-sprite-{}-{}.png",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .save(&sprite_path)
        .unwrap();
    editor::feature(&mut doc, "project-items.v1");
    editor::feature(&mut doc, "media-sources.v1");
    editor::feature(&mut doc, "particle-sprites.v1");
    doc.assets.push(aetherflow_headless::document::ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        path: Some(sprite_path.to_string_lossy().into_owned()),
        duration: None,
        id: "graph-red-sprite".into(),
        name: "Graph red sprite".into(),
        kind: "image".into(),
        size: [2.0, 2.0],
        color_linear: [1.0, 0.0, 0.0, 1.0],
    });
    let effect_node = graph
        .nodes
        .iter_mut()
        .find(|node| node.kind == "effect")
        .unwrap();
    let mut effect = aetherflow_headless::effects::default_effect("particles");
    effect.params.extend(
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
    effect_node.effect = Some(effect);
    effect_node.effect.as_mut().unwrap().sprite_source =
        Some(aetherflow_headless::document::ParticleSpriteSource::Image {
            asset_id: "graph-red-sprite".into(),
        });
    graph::store(&mut doc, &graph);
    doc.validate().unwrap();

    let time = aetherflow_headless::document::Time::new(1, 2).unwrap();
    packages.enable(&[PARTICLES]);
    aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
    render::reset_cpu_pixel_path_counters();
    aetherflow_headless::gpu_particles::clear_reports();
    let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!((actual.width, actual.height), (8, 8));
    assert!(
        actual
            .pixels
            .iter()
            .any(|pixel| pixel[0] > 0.9 && pixel[1] < 0.01 && pixel[2] < 0.01),
        "graph particle did not sample the resident red sprite atlas"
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
    let _ = std::fs::remove_file(sprite_path);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn active_graph_admits_bounded_uhd_canvas_with_single_use_source() {
    use std::sync::Mutex;

    static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());
    let _lock = GPU_TEST_LOCK.lock().unwrap();
    const COLOR_GAIN: &str = "studio.aetherflow.color-gain";
    let packages = gpu_test_support::GpuRegistry::new(&[COLOR_GAIN]);
    packages.enable(&[COLOR_GAIN]);

    let mut doc = editor::blank();
    doc.composition_mut().width = 3840;
    doc.composition_mut().height = 2160;
    editor::feature(&mut doc, "gpu-large-canvas.v1");
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = None;
    layer.size = [3840.0, 2160.0];
    layer.position = [0.0, 0.0];
    layer.color_linear = [0.2, 0.4, 0.5, 0.5];
    layer.tracks.clear();
    let layer_id = layer.id.clone();

    let mut graph = Graph::default();
    let mut source = graph::new_node(&graph, "source");
    source.layer = Some(layer_id);
    let source_id = source.id.clone();
    graph.nodes.push(source);
    let mut effect = graph::new_node(&graph, "effect");
    effect.source = Some(source_id);
    let mut color_gain = aetherflow_headless::effects::default_effect(COLOR_GAIN);
    color_gain.amount = 2.0;
    effect.effect = Some(color_gain);
    let effect_id = effect.id.clone();
    graph.nodes.push(effect);
    let mut output = graph::new_node(&graph, "output");
    output.source = Some(effect_id);
    graph.nodes.push(output);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    doc.validate().unwrap();

    let frame = render::at_time_gpu_cancelable(
        &doc,
        aetherflow_headless::document::Time::new(1, 2).unwrap(),
        &|| false,
    )
    .unwrap();
    assert_eq!((frame.width(), frame.height()), (3840, 2160));
    let pixel = frame.readback_image().unwrap().pixels[1080 * 3840 + 1920];
    for (channel, expected) in [0.2_f32, 0.4, 0.5, 0.5].into_iter().enumerate() {
        assert!(
            (pixel[channel] - expected).abs() < 1.0 / 255.0,
            "channel {channel}: {} != {expected}",
            pixel[channel]
        );
    }
    let stats = aetherflow_headless::plugin_api::cpu_effect_worker_stats();
    assert_eq!(stats.successful_starts, 0);
    assert_eq!(stats.successful_requests, 0);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn active_graph_texture_map_stays_resident_and_returns_data_role() {
    let mut doc = editor::blank();
    doc.composition_mut().width = 8;
    doc.composition_mut().height = 8;
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = None;
    layer.size = [8.0, 8.0];
    layer.position = [0.0, 0.0];
    layer.color_linear = [0.2, 0.4, 0.6, 1.0];
    layer.tracks.clear();
    let layer_id = layer.id.clone();

    let mut graph = Graph::default();
    let mut source = graph::new_node(&graph, "source");
    source.layer = Some(layer_id);
    let source_id = source.id.clone();
    graph.nodes.push(source);
    let mut map = graph::new_node(&graph, "texture_map");
    map.source = Some(source_id);
    map.mode = "Normal".into();
    map.maps = Some(Default::default());
    let map_id = map.id.clone();
    graph.nodes.push(map);
    let mut output = graph::new_node(&graph, "output");
    output.source = Some(map_id);
    graph.nodes.push(output);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    doc.validate().unwrap();

    let frame = render::at_time_gpu_cancelable(
        &doc,
        aetherflow_headless::document::Time::new(1, 2).unwrap(),
        &|| false,
    )
    .unwrap();
    assert_eq!(frame.role(), aetherflow_headless::render::ImageRole::Normal);
    assert_eq!((frame.width(), frame.height()), (8, 8));
    let pixel = frame.readback_image().unwrap().pixels[0];
    assert!((pixel[0] - 0.5).abs() < 1e-5);
    assert!((pixel[1] - 0.5).abs() < 1e-5);
    assert!(pixel[2] > 0.999);
    assert_eq!(pixel[3], 1.0);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn resident_timeline_stack_replaces_only_the_bound_layer_without_mutating_document() {
    let mut doc = editor::demo();
    doc.composition_mut().width = 16;
    doc.composition_mut().height = 12;
    for layer in &mut doc.composition_mut().layers {
        layer.size = [16.0, 12.0];
        layer.position = [0.0, 0.0];
        layer.tracks.clear();
        layer.effects.clear();
    }
    let time = aetherflow_headless::document::Time::new(1, 2).unwrap();
    let expected = render::at_time(&doc, time).unwrap();
    let target_layer = doc.composition().layers[0].id.clone();

    let mut graph = Graph::default();
    let mut input = graph::new_node(&graph, "layer_input");
    input.layer = Some(target_layer.clone());
    let input_id = input.id.clone();
    graph.nodes.push(input);
    let mut stack = graph::new_node(&graph, "composition_stack");
    let stack_id = stack.id.clone();
    stack.layer_inputs.push(graph::LayerInputBinding {
        layer_id: target_layer,
        node_id: input_id,
    });
    graph.nodes.push(stack);
    let mut output = graph::new_node(&graph, "output");
    output.source = Some(stack_id);
    graph.nodes.push(output);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    doc.validate().unwrap();
    let bytes_before = doc.serialize().unwrap();

    let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!((actual.width, actual.height, actual.time), (16, 12, time));
    assert_eq!(actual.pixels.len(), expected.pixels.len());
    for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() < 1.0 / 255.0,
                "pixel {index}, channel {channel}: GPU {} != CPU {}",
                actual[channel],
                expected[channel]
            );
        }
    }
    assert_eq!(doc.serialize().unwrap(), bytes_before);
}

fn fixture() -> (Document, Graph) {
    let mut d = editor::blank();
    d.composition_mut().width = 8;
    d.composition_mut().height = 8;
    let l = &mut d.composition_mut().layers[0];
    l.source = None;
    l.size = [8., 8.];
    l.position = [0., 0.];
    l.color_linear = [0.2, 0.4, 0.8, 1.];
    l.tracks.clear();
    let mut g = Graph::default();
    let mut source = graph::new_node(&g, "source");
    source.layer = Some(l.id.clone());
    let id = source.id.clone();
    g.nodes.push(source);
    let mut effect = graph::new_node(&g, "effect");
    effect.source = Some(id);
    effect.effect = Some(aetherflow_headless::effects::default_effect("invert"));
    let id = effect.id.clone();
    g.nodes.push(effect);
    let mut output = graph::new_node(&g, "output");
    output.source = Some(id);
    g.nodes.push(output);
    g.enabled = true;
    (d, g)
}

#[test]
fn inline_graph_effects_reject_layer_scoped_stable_ids() {
    let (mut doc, mut graph) = fixture();
    graph
        .nodes
        .iter_mut()
        .find(|node| node.kind == "effect")
        .unwrap()
        .effect
        .as_mut()
        .unwrap()
        .id = Some("effect-inline-ambiguous".into());
    graph::store(&mut doc, &graph);
    editor::feature(&mut doc, "effect-identities.v1");

    let error = doc.validate().unwrap_err();
    assert_eq!(error.code, "UNSUPPORTED_FEATURE");
    assert!(error.message.contains("layer-scoped"));
}

fn timeline_stack_graph() -> Graph {
    let mut graph = Graph::default();
    let stack = graph::new_node(&graph, "composition_stack");
    let stack_id = stack.id.clone();
    graph.nodes.push(stack);
    let mut output = graph::new_node(&graph, "output");
    output.source = Some(stack_id);
    graph.nodes.push(output);
    graph.enabled = true;
    graph
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn layer_input_effect_branch_replaces_only_its_canonical_timeline_layer() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["studio.aetherflow.invert"]);
    _gpu_registry.disable();
    let mut doc = editor::demo();
    let time = aetherflow_headless::document::Time::new(1, 2).unwrap();
    let gpu_baseline = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    let target_layer = doc.composition().layers[1].id.clone();

    let mut graph = Graph::default();
    let mut layer_input = graph::new_node(&graph, "layer_input");
    layer_input.layer = Some(target_layer.clone());
    let input_id = layer_input.id.clone();
    graph.nodes.push(layer_input);

    let mut effect = graph::new_node(&graph, "effect");
    effect.source = Some(input_id);
    effect.effect = Some(aetherflow_headless::effects::default_effect("invert"));
    let effect_id = effect.id.clone();
    graph.nodes.push(effect);

    let mut stack = graph::new_node(&graph, "composition_stack");
    let stack_id = stack.id.clone();
    stack.layer_inputs.push(graph::LayerInputBinding {
        layer_id: target_layer,
        node_id: effect_id,
    });
    graph.nodes.push(stack);

    let mut output = graph::new_node(&graph, "output");
    output.source = Some(stack_id);
    graph.nodes.push(output);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    doc.validate().unwrap();
    let serialized_before_render = doc.serialize().unwrap();

    _gpu_registry.enable(&["studio.aetherflow.invert"]);
    let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(actual.pixels[0], gpu_baseline.pixels[0]);
    assert_ne!(
        actual.pixels[170 * actual.width as usize + 150],
        gpu_baseline.pixels[170 * gpu_baseline.width as usize + 150]
    );
    assert_eq!(doc.serialize().unwrap(), serialized_before_render);

    // New projects may store the canonical plugin ID; it dispatches to the
    // same shader while leaving the legacy serialization case intact above.
    let mut canonical_doc = doc.clone();
    let mut canonical_graph = graph.clone();
    canonical_graph
        .nodes
        .iter_mut()
        .find(|node| node.kind == "effect")
        .and_then(|node| node.effect.as_mut())
        .unwrap()
        .kind = "studio.aetherflow.invert".into();
    graph::store(&mut canonical_doc, &canonical_graph);
    let canonical_serialized = canonical_doc.serialize().unwrap();
    let canonical = render::at_time_gpu_cancelable(&canonical_doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(canonical.pixels, actual.pixels);
    assert_eq!(canonical_doc.serialize().unwrap(), canonical_serialized);
}

#[test]
fn layer_input_stack_connections_are_feature_gated_and_cycle_checked() {
    let mut doc = editor::demo();
    let target_layer = doc.composition().layers[0].id.clone();
    let mut graph = Graph::default();
    let mut input = graph::new_node(&graph, "layer_input");
    input.layer = Some(target_layer.clone());
    let input_id = input.id.clone();
    graph.nodes.push(input);
    let mut stack = graph::new_node(&graph, "composition_stack");
    let stack_id = stack.id.clone();
    stack.layer_inputs.push(graph::LayerInputBinding {
        layer_id: target_layer.clone(),
        node_id: input_id,
    });
    graph.nodes.push(stack);
    let mut output = graph::new_node(&graph, "output");
    output.source = Some(stack_id);
    graph.nodes.push(output);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    assert!(doc
        .required_features
        .iter()
        .any(|feature| feature == "composition-stack-inputs.v1"));
    let mut missing_feature = doc.clone();
    missing_feature
        .required_features
        .retain(|feature| feature != "composition-stack-inputs.v1");
    assert_eq!(
        missing_feature.validate().unwrap_err().code,
        "MISSING_FEATURE"
    );

    let mut cyclic = doc;
    let active_id = cyclic.composition().id.clone();
    let graph_value = cyclic.extensions.get_mut(graph::EXT).unwrap();
    let graph_value = graph_value
        .as_object_mut()
        .unwrap()
        .get_mut(&active_id)
        .unwrap();
    let mut parsed: Graph = serde_json::from_value(graph_value.clone()).unwrap();
    let stack_index = parsed
        .nodes
        .iter()
        .position(|node| node.kind == "composition_stack")
        .unwrap();
    parsed.nodes[stack_index].layer_inputs[0].node_id = parsed.nodes[stack_index].id.clone();
    *graph_value = serde_json::to_value(parsed).unwrap();
    assert_eq!(cyclic.validate().unwrap_err().code, "GRAPH_CYCLE");
}

#[test]
fn document_admits_large_graph_for_renderer_specific_memory_planning() {
    let (mut doc, graph) = fixture();
    doc.composition_mut().width = 4096;
    doc.composition_mut().height = 2160;
    graph::store(&mut doc, &graph);
    editor::feature(&mut doc, "gpu-large-canvas.v1");

    // Structural validity is independent of the CPU reference renderer's
    // materialized-image budget. GPU rendering applies its own device and
    // resident-memory admission at execution time.
    doc.validate().unwrap();
    let error = render::at_time(
        &doc,
        aetherflow_headless::document::Time::new(1, 2).unwrap(),
    )
    .unwrap_err();
    assert_eq!(error.code, "LIMIT_EXCEEDED");
    assert!(
        error.message.contains("CPU reference renderer"),
        "unexpected error: {error}"
    );
}

#[test]
fn gpu_large_canvas_feature_is_opt_in_bounded_and_cpu_reference_stays_limited() {
    let mut doc = editor::blank();
    doc.composition_mut().width = 3840;
    doc.composition_mut().height = 2160;

    let error = doc.validate().unwrap_err();
    assert_eq!(error.code, "LIMIT_EXCEEDED");

    editor::feature(&mut doc, "gpu-large-canvas.v1");
    doc.validate().unwrap();
    let saved = doc.serialize().unwrap();
    let reopened = Document::parse(&saved).unwrap();
    assert_eq!(reopened, doc);

    let error = render::at_time(
        &doc,
        aetherflow_headless::document::Time::new(1, 2).unwrap(),
    )
    .unwrap_err();
    assert_eq!(error.code, "LIMIT_EXCEEDED");
    assert!(error.message.contains("CPU reference renderer"));

    let mut oversized = doc;
    oversized.composition_mut().width = 8192;
    oversized.composition_mut().height = 2049;
    assert_eq!(oversized.validate().unwrap_err().code, "LIMIT_EXCEEDED");
    let mut over_side = editor::blank();
    over_side.composition_mut().width = 8193;
    over_side.composition_mut().height = 1;
    editor::feature(&mut over_side, "gpu-large-canvas.v1");
    assert_eq!(over_side.validate().unwrap_err().code, "LIMIT_EXCEEDED");
}

fn with_timeline_stack(mut doc: Document, graph: &Graph) -> Document {
    graph::store(&mut doc, graph);
    doc.validate().unwrap();
    doc
}

#[test]
fn timeline_stack_source_matches_canonical_blend_and_matte_render() {
    let (mut doc, _) = fixture();
    aetherflow_headless::editor::feature(&mut doc, "blend-mattes.v1");
    let mut bottom = doc.composition().layers[0].clone();
    bottom.id = "stack-bottom".into();
    bottom.source = None;
    bottom.size = [8., 8.];
    bottom.position = [0., 0.];
    bottom.color_linear = [0.2, 0.4, 0.8, 0.75];
    bottom.opacity = 0.8;
    let mut top = bottom.clone();
    top.id = "stack-top".into();
    top.color_linear = [0.8, 0.2, 0.4, 0.9];
    top.blend = "multiply".into();
    top.matte = Some(aetherflow_headless::document::TrackMatte {
        layer: bottom.id.clone(),
        mode: "alpha".into(),
    });
    let composition = doc.composition_mut();
    composition.layers = vec![bottom.clone(), top];
    composition.layer_order = vec![bottom.id, "stack-top".into()];
    let canonical = render::at_frame(&doc, 0).unwrap();
    let stacked = render::at_frame(&with_timeline_stack(doc, &timeline_stack_graph()), 0).unwrap();
    assert_eq!(stacked.pixels, canonical.pixels);
}

#[test]
fn timeline_stack_preserves_grouped_3d_render_and_nested_custom_graphs() {
    let mut doc = aetherflow_headless::storage::open(std::path::Path::new(
        "examples/timeline-playground.json",
    ))
    .unwrap();
    let mut mesh = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.source.as_deref() == Some("cube"))
        .unwrap()
        .clone();
    mesh.timing = None;
    mesh.tracks.clear();
    mesh.position = [0., 0.];
    mesh.transform.scale = [0.5, 0.5];
    mesh.transform.anchor = [0., 0.];
    mesh.transform.rotation = 0.;
    mesh.scene_3d = true;
    mesh.object_transform = Some(Default::default());
    let mesh_id = mesh.id.clone();
    let mut second_mesh = mesh.clone();
    second_mesh.id = "timeline-stack-second-mesh".into();
    second_mesh.name = "Overlapping depth layer".into();
    let mut transform = second_mesh.object_transform.clone().unwrap();
    transform.position[2] = 0.35;
    transform.rotation[1] = 27.;
    second_mesh.object_transform = Some(transform);
    let composition = doc.composition_mut();
    composition.width = 32;
    composition.height = 32;
    composition.layers = vec![mesh, second_mesh];
    composition.layer_order = vec![mesh_id, "timeline-stack-second-mesh".into()];
    aetherflow_headless::editor::feature(&mut doc, "scene-3d.v1");
    aetherflow_headless::editor::feature(&mut doc, "object-transform-3d.v1");
    let canonical = render::at_frame(&doc, 0).unwrap();
    assert!(canonical.pixels.iter().any(|pixel| pixel[3] > 0.));
    let stacked = render::at_frame(&with_timeline_stack(doc, &timeline_stack_graph()), 0).unwrap();
    assert_eq!(stacked.pixels, canonical.pixels);

    let (mut parent, _) = fixture();
    let parent_id = parent.composition().id.clone();
    let mut child = editor::blank().composition().clone();
    child.id = "nested-stack-child".into();
    child.width = 8;
    child.height = 8;
    child.layers[0].id = "nested-stack-layer".into();
    child.layer_order = vec!["nested-stack-layer".into()];
    parent.compositions.push(child);
    aetherflow_headless::editor::feature(&mut parent, "composition-instances.v1");
    let (_, Command::ReplaceDocument { document }) =
        editor::instance(&parent, "nested-stack-child").unwrap()
    else {
        unreachable!()
    };
    parent = document;
    parent.active_composition = Some(parent_id);
    let child_graph = timeline_stack_graph();
    graph::store_for_composition(&mut parent, "nested-stack-child", &child_graph);
    let canonical = render::at_frame(&parent, 0).unwrap();
    let stacked_doc = with_timeline_stack(parent, &timeline_stack_graph());
    let stacked = render::at_frame(&stacked_doc, 0).unwrap();
    assert_eq!(stacked.pixels, canonical.pixels);
    assert!(
        graph::get_for_composition(&stacked_doc, "nested-stack-child")
            .unwrap()
            .enabled
    );
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn nested_composition_uses_its_resident_graph_and_preserves_parent_time() {
    let (mut parent, _) = fixture();
    let parent_id = parent.composition().id.clone();
    let parent_time = aetherflow_headless::document::Time::new(1, 2).unwrap();
    let mut child = editor::blank().composition().clone();
    child.id = "gpu-nested-graph-child".into();
    child.name = "GPU nested graph child".into();
    child.width = 8;
    child.height = 8;
    child.layers[0].id = "gpu-nested-graph-layer".into();
    child.layers[0].size = [8.0, 8.0];
    child.layers[0].position = [0.0, 0.0];
    child.layers[0].tracks.clear();
    child.layer_order = vec!["gpu-nested-graph-layer".into()];
    parent.compositions.push(child);
    editor::feature(&mut parent, "composition-instances.v1");
    let (_, Command::ReplaceDocument { document }) =
        editor::instance(&parent, "gpu-nested-graph-child").unwrap()
    else {
        unreachable!()
    };
    parent = document;
    parent.active_composition = Some(parent_id);
    graph::store_for_composition(
        &mut parent,
        "gpu-nested-graph-child",
        &timeline_stack_graph(),
    );
    parent.validate().unwrap();

    let expected = render::at_time(&parent, parent_time).unwrap();
    let actual = render::at_time_gpu_cancelable(&parent, parent_time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(
        (actual.width, actual.height, actual.time),
        (8, 8, parent_time)
    );
    assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
    for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() < 1.0 / 255.0,
                "pixel {index}, channel {channel}: GPU {} != CPU {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

#[test]
fn timeline_stack_reorder_save_undo_and_redo_use_canonical_layer_order() {
    let (mut doc, _) = fixture();
    let mut top_layer = doc.composition().layers[0].clone();
    top_layer.id = "stack-reorder-top".into();
    top_layer.color_linear = [0.9, 0.1, 0.3, 1.];
    let bottom_id = doc.composition().layers[0].id.clone();
    let composition = doc.composition_mut();
    composition.layers.push(top_layer.clone());
    composition.layer_order = vec![bottom_id, top_layer.id.clone()];
    let original = with_timeline_stack(doc, &timeline_stack_graph());
    let baseline = render::at_frame(&original, 0).unwrap();
    let mut session = Session::new(original.clone()).unwrap();
    let top = original.composition().layer_order.last().unwrap().clone();
    let reordered =
        graph::reordered_composition_document(&original, &original.composition().id, &top, 2)
            .unwrap();
    session
        .apply(
            session.revision(),
            &[Command::ReplaceDocument {
                document: reordered.clone(),
            }],
        )
        .unwrap();
    let after = render::at_frame(&session.snapshot().document, 0).unwrap();
    let mut canonical = session.snapshot().document.clone();
    let composition_id = canonical.composition().id.clone();
    canonical
        .extensions
        .get_mut(graph::EXT)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove(&composition_id);
    assert_eq!(
        after.pixels,
        render::at_frame(&canonical, 0).unwrap().pixels
    );
    assert_ne!(after.pixels, baseline.pixels);

    let reopened = Document::parse(&reordered.serialize().unwrap()).unwrap();
    assert_eq!(
        render::at_frame(&reopened, 0).unwrap().pixels,
        render::at_frame(&canonical, 0).unwrap().pixels
    );
    session.undo(session.revision()).unwrap();
    assert_eq!(
        render::at_frame(&session.snapshot().document, 0)
            .unwrap()
            .pixels,
        baseline.pixels
    );
    session.redo(session.revision()).unwrap();
    assert_eq!(
        render::at_frame(&session.snapshot().document, 0)
            .unwrap()
            .pixels,
        after.pixels
    );
}

#[test]
fn timeline_stack_downstream_effect_runs_once_and_feature_is_required() {
    let (doc, _) = fixture();
    let baseline = render::at_frame(&doc, 0).unwrap();
    let mut graph = Graph::default();
    let stack = graph::new_node(&graph, "composition_stack");
    let stack_id = stack.id.clone();
    graph.nodes.push(stack);
    let mut effect = graph::new_node(&graph, "effect");
    effect.source = Some(stack_id);
    effect.effect = Some(aetherflow_headless::effects::default_effect("invert"));
    let effect_id = effect.id.clone();
    graph.nodes.push(effect);
    let mut output = graph::new_node(&graph, "output");
    output.source = Some(effect_id);
    graph.nodes.push(output);
    graph.enabled = true;
    let mut document = with_timeline_stack(doc, &graph);
    let image = render::at_frame(&document, 0).unwrap();
    let mut expected = baseline.clone();
    aetherflow_headless::effects::try_apply_precision(
        &mut expected,
        &[aetherflow_headless::effects::default_effect("invert")],
        false,
    )
    .unwrap();
    assert_eq!(image.pixels, expected.pixels);

    document
        .required_features
        .retain(|feature| feature != "composition-stack.v1");
    assert_eq!(document.validate().unwrap_err().code, "MISSING_FEATURE");
}

#[test]
fn graph_effect_animation_matches_sampled_effect_at_composition_frames() {
    use aetherflow_headless::document::{Key, Time, Track};

    let (mut doc, mut graph) = fixture();
    let effect = graph.nodes[1].effect.as_mut().unwrap();
    effect.animation.insert(
        "amount".into(),
        Track {
            property: "amount".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.0),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(1.0),
                    tangents: None,
                },
            ],
        },
    );
    let authored_effect = effect.clone();

    // Existing static graph effects retain their direct-render result.
    let (static_doc, static_graph) = fixture();
    let static_baseline = render::at_frame(&static_doc, 0).unwrap();
    let mut static_expected = static_baseline;
    aetherflow_headless::effects::try_apply_precision(
        &mut static_expected,
        &[static_graph.nodes[1].effect.clone().unwrap()],
        false,
    )
    .unwrap();
    let mut static_graph_doc = static_doc.clone();
    graph::store(&mut static_graph_doc, &static_graph);
    static_graph_doc.validate().unwrap();
    let static_render = render::at_frame(&static_graph_doc, 0).unwrap();
    assert_eq!(static_render.pixels, static_expected.pixels);

    graph::store(&mut doc, &graph);
    doc.validate().unwrap();

    let reopened = Document::parse(&doc.serialize().unwrap()).unwrap();
    let reopened_graph = graph::get(&reopened).unwrap();
    assert_eq!(
        reopened_graph.nodes[1].effect.as_ref().unwrap().animation,
        authored_effect.animation
    );

    for frame in [0, 24] {
        let time =
            aetherflow_headless::evaluate::frame_time(reopened.composition(), frame).unwrap();
        let mut expected = render::at_time(&static_doc, time).unwrap();
        let sampled = aetherflow_headless::effects::animated(&authored_effect, time);
        aetherflow_headless::effects::try_apply_precision(&mut expected, &[sampled], false)
            .unwrap();
        let actual = render::at_frame(&reopened, frame).unwrap();
        assert_eq!(actual.pixels, expected.pixels, "frame {frame}");
    }
}

#[test]
fn connected_output_drives_pixels_and_undo() {
    let (mut d, g) = fixture();
    let mut s = Session::new(d.clone()).unwrap();
    graph::store(&mut d, &g);
    d.validate().unwrap();
    let image = render::at_frame(&d, 0).unwrap();
    for p in &image.pixels {
        for (v, e) in p.iter().zip([0.8, 0.6, 0.2, 1.]) {
            assert!((v - e).abs() < 1e-6);
        }
    }
    s.apply(
        0,
        &[Command::ReplaceDocument {
            document: d.clone(),
        }],
    )
    .unwrap();
    assert_eq!(
        Document::parse(&serde_json::to_vec(&d).unwrap()).unwrap(),
        d
    );
    s.undo(s.revision()).unwrap();
    assert_ne!(
        image.pixels,
        render::at_frame(&s.snapshot().document, 0).unwrap().pixels
    );
}

#[test]
fn particle_system_uses_the_same_effect_evaluator_in_node_graph() {
    let (mut doc, mut graph) = fixture();
    let mut effect = aetherflow_headless::effects::default_effect("particles");
    effect.params.extend(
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
    graph.nodes[1].effect = Some(effect);
    graph::store(&mut doc, &graph);
    doc.validate().unwrap();

    let rendered = render::at_frame(&doc, 0).unwrap();
    assert_eq!(rendered.pixels[4 * 8 + 4], [1.0; 4]);
    assert_eq!(rendered.pixels[0], [0.0; 4]);
}
#[test]
fn cyclic_and_incomplete_output_rejected_atomically() {
    let (mut d, mut g) = fixture();
    g.nodes[1].source = Some(g.nodes[2].id.clone());
    graph::store(&mut d, &g);
    assert_eq!(d.validate().unwrap_err().code, "GRAPH_CYCLE");
    g.nodes[1].source = None;
    graph::store(&mut d, &g);
    assert_eq!(d.validate().unwrap_err().code, "INCOMPLETE_GRAPH");
    g.enabled = false;
    graph::store(&mut d, &g);
    d.validate().unwrap();
    render::at_frame(&d, 0).unwrap();
}
#[test]
fn matte_connection_and_composite_share_source() {
    let (mut d, mut g) = fixture();
    g.nodes.pop();
    let mut matte = graph::new_node(&g, "matte");
    matte.source = Some(g.nodes[0].id.clone());
    matte.secondary = Some(g.nodes[0].id.clone());
    matte.mode = "alpha-inverted".into();
    let id = matte.id.clone();
    g.nodes.push(matte);
    let mut output = graph::new_node(&g, "output");
    output.source = Some(id);
    g.nodes.push(output);
    graph::store(&mut d, &g);
    assert!(render::at_frame(&d, 0)
        .unwrap()
        .pixels
        .iter()
        .all(|p| *p == [0.; 4]));
}

#[test]
fn object_input_capability_tracks_bound_layer_type() {
    let (mut d, g) = fixture();
    let layer_id = g.nodes[0].layer.as_deref().unwrap();
    assert_eq!(graph::source_output(&d, layer_id), Some("Image"));
    assert_eq!(
        graph::source_node_for_layer(&d, &g, layer_id).unwrap().id,
        g.nodes[0].id
    );

    let audio = aetherflow_headless::document::ProjectItem {
        primitive: None,
        path_geometry: None,
        shape: None,
        path: None,
        duration: None,
        id: "audio-only-test".into(),
        name: "Audio only".into(),
        kind: "audio".into(),
        size: [8., 8.],
        color_linear: [0.; 4],
    };
    d.assets.push(audio.clone());
    let layer = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == layer_id)
        .unwrap();
    layer.source = Some(audio.id);
    assert_eq!(graph::source_output(&d, layer_id), None);

    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == layer_id)
        .unwrap()
        .camera = Some(aetherflow_headless::document::Camera {
        zoom: 1.,
        depth_of_field:None,
        projection_offset: [0., 0.],
    });
    assert_eq!(graph::source_output(&d, layer_id), None);
}

#[test]
fn object_input_ids_survive_order_edits_and_project_round_trip() {
    let (mut d, g) = fixture();
    let layer_id = g.nodes[0].layer.clone().unwrap();
    let mut second = d.composition().layers[0].clone();
    second.id = "second-layer".into();
    second.name = "Second layer".into();
    d.composition_mut().layers.push(second.clone());
    d.composition_mut().layer_order.push(second.id);
    graph::store(&mut d, &g);
    let command = editor::reorder(&d, &layer_id, true).unwrap();
    let mut session = Session::new(d.clone()).unwrap();
    session.apply(0, &[command]).unwrap();
    let reordered = session.snapshot().document;
    let saved = Document::parse(&serde_json::to_vec(&reordered).unwrap()).unwrap();
    let saved_graph = graph::get(&saved).unwrap();
    assert_eq!(
        saved_graph.nodes[0].layer.as_deref(),
        Some(layer_id.as_str())
    );
    assert_eq!(
        graph::source_node_for_layer(&saved, &saved_graph, &layer_id)
            .unwrap()
            .id,
        g.nodes[0].id
    );
    assert!(saved.composition().layer_order.contains(&layer_id));
    session.undo(session.revision()).unwrap();
    assert_eq!(
        session.snapshot().document.composition().layer_order,
        d.composition().layer_order
    );
    session.redo(session.revision()).unwrap();
    assert_eq!(
        session.snapshot().document.composition().layer_order,
        reordered.composition().layer_order
    );
}

#[test]
fn removed_object_input_layer_is_actionable_and_undo_restores_binding() {
    let (mut d, g) = fixture();
    let layer_id = g.nodes[0].layer.clone().unwrap();
    graph::store(&mut d, &g);
    let expected_pixels = render::at_frame(&d, 0).unwrap().pixels;
    let mut session = Session::new(d.clone()).unwrap();
    session
        .apply(
            0,
            &[Command::RemoveLayer {
                layer: layer_id.clone(),
            }],
        )
        .unwrap();
    let removed = session.snapshot().document;
    removed.validate().unwrap();
    assert!(
        graph::source_node_for_layer(&removed, &graph::get(&removed).unwrap(), &layer_id).is_none()
    );
    let error = render::at_frame(&removed, 0).unwrap_err();
    assert_eq!(error.code, "MISSING_OBJECT");

    session.undo(session.revision()).unwrap();
    let restored = session.snapshot().document;
    assert_eq!(graph::get(&restored).unwrap().nodes, g.nodes);
    assert_eq!(
        render::at_frame(&restored, 0).unwrap().pixels,
        expected_pixels
    );
    session.redo(session.revision()).unwrap();
    let round_trip =
        Document::parse(&serde_json::to_vec(&session.snapshot().document).unwrap()).unwrap();
    round_trip.validate().unwrap();
    assert_eq!(
        render::at_frame(&round_trip, 0).unwrap_err().code,
        "MISSING_OBJECT"
    );
}

#[test]
fn layer_list_drop_gap_maps_to_canonical_timeline_order() {
    let order = vec!["back".to_owned(), "middle".to_owned(), "front".to_owned()];
    assert_eq!(
        graph::reordered_layer_order(&order, "front", 2),
        vec!["front", "back", "middle"]
    );
    assert_eq!(
        graph::reordered_layer_order(&order, "middle", 0),
        vec!["back", "front", "middle"]
    );
    assert_eq!(graph::reordered_layer_order(&order, "missing", 1), order);
}

#[test]
fn inline_nested_input_edits_only_the_referenced_composition_and_is_atomic() {
    let (mut doc, _) = fixture();
    let parent_id = doc.composition().id.clone();
    let mut child = doc.composition().clone();
    child.id = "inline-child-composition".into();
    child.name = "Inline child".into();
    child.layers[0].id = "inline-child-layer".into();
    child.layer_order = vec!["inline-child-layer".into()];
    doc.compositions.push(child);
    let mut source_composition = editor::blank().composition().clone();
    source_composition.id = "inline-independent-source".into();
    source_composition.layers[0].id = "independent-source-layer".into();
    source_composition.layer_order = vec!["independent-source-layer".into()];
    doc.compositions.push(source_composition);

    // Two instances share the same source composition, proving this is an
    // edit of the canonical source rather than an instance-local copy.
    aetherflow_headless::editor::feature(&mut doc, "composition-instances.v1");
    let child_id = "inline-child-composition".to_owned();
    let (_, Command::ReplaceDocument { document }) = editor::instance(&doc, &child_id).unwrap()
    else {
        unreachable!()
    };
    doc = document;
    let second_parent_id = editor::unique_layer_id(&doc);
    let mut second_parent = editor::blank().composition().clone();
    second_parent.id = second_parent_id.clone();
    second_parent.layers[0].id = "second-parent-layer".into();
    second_parent.layer_order = vec!["second-parent-layer".into()];
    doc.compositions.push(second_parent);
    let mut scoped = doc.clone();
    scoped.active_composition = Some(second_parent_id.clone());
    let (_, Command::ReplaceDocument { document }) = editor::instance(&scoped, &child_id).unwrap()
    else {
        unreachable!()
    };
    doc = document;
    doc.active_composition = Some(parent_id.clone());

    // An enabled processing graph's nodes/edges/output survive; the new
    // canonical layer receives a new, deliberately unconnected Object Input.
    let mut child_graph = Graph {
        enabled: true,
        ..Graph::default()
    };
    let mut input = graph::new_node(&child_graph, "source");
    input.layer = Some("inline-child-layer".into());
    let input_id = input.id.clone();
    child_graph.nodes.push(input);
    let mut output = graph::new_node(&child_graph, "output");
    output.source = Some(input_id);
    child_graph.nodes.push(output);
    graph::store_for_composition(&mut doc, &child_id, &child_graph);
    doc.validate().unwrap();
    let original = doc.clone();
    let original_parent_order = doc
        .compositions
        .iter()
        .find(|composition| composition.id == parent_id)
        .unwrap()
        .layer_order
        .clone();
    let original_other_order = doc
        .compositions
        .iter()
        .find(|composition| composition.id == second_parent_id)
        .unwrap()
        .layer_order
        .clone();

    let source_id = "inline-independent-source";
    let (new_layer, added) =
        graph::add_layer_input_to_composition(&doc, &child_id, source_id).unwrap();
    assert_eq!(
        added.active_composition.as_deref(),
        Some(parent_id.as_str())
    );
    assert_eq!(
        added
            .compositions
            .iter()
            .find(|c| c.id == parent_id)
            .unwrap()
            .layer_order,
        original_parent_order
    );
    assert_eq!(
        added
            .compositions
            .iter()
            .find(|c| c.id == second_parent_id)
            .unwrap()
            .layer_order,
        original_other_order
    );
    let child_after = added
        .compositions
        .iter()
        .find(|c| c.id == child_id)
        .unwrap();
    assert!(child_after
        .layers
        .iter()
        .any(|layer| layer.id == new_layer && layer.source.as_deref() == Some(source_id)));
    assert_eq!(child_after.layer_order.len(), 2);
    let graph_after = graph::get_for_composition(&added, &child_id).unwrap();
    assert!(graph_after
        .nodes
        .iter()
        .any(|node| node.kind == "source" && node.layer.as_deref() == Some(new_layer.as_str())));
    assert_eq!(graph_after.enabled, child_graph.enabled);
    for old_node in &child_graph.nodes {
        assert!(
            graph_after.nodes.contains(old_node),
            "existing graph node/edge changed: {}",
            old_node.id
        );
    }
    added.validate().unwrap();

    let mut session = Session::new(original.clone()).unwrap();
    let revision = session.revision();
    let history = session.history().current;
    session
        .apply(
            revision,
            &[Command::ReplaceDocument {
                document: added.clone(),
            }],
        )
        .unwrap();
    assert_eq!(session.revision(), revision + 1);
    assert_eq!(session.history().current, history + 1);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, original);
    session.redo(session.revision()).unwrap();
    let reopened =
        Document::parse(&serde_json::to_vec(&session.snapshot().document).unwrap()).unwrap();
    reopened.validate().unwrap();
    assert_eq!(reopened, added);

    let reordered =
        graph::reordered_composition_document(&added, &child_id, &new_layer, 2).unwrap();
    assert_eq!(reordered.composition().id, parent_id);
    assert_ne!(
        reordered
            .compositions
            .iter()
            .find(|c| c.id == child_id)
            .unwrap()
            .layer_order,
        child_after.layer_order
    );
    assert_eq!(
        graph::get_for_composition(&reordered, &child_id).unwrap(),
        graph_after
    );
}

#[test]
fn inline_nested_input_cycle_rejection_does_not_mutate_document_or_history() {
    let (mut doc, _) = fixture();
    let parent = doc.composition().id.clone();
    let mut child = doc.composition().clone();
    child.id = "inline-cycle-child".into();
    child.layers[0].id = "inline-cycle-layer".into();
    child.layer_order = vec!["inline-cycle-layer".into()];
    child.layers[0].source = Some(parent.clone());
    doc.compositions.push(child);
    aetherflow_headless::editor::feature(&mut doc, "composition-instances.v1");
    doc.validate().unwrap();
    let original = doc.clone();
    let session = Session::new(doc.clone()).unwrap();
    let revision = session.revision();
    let history = session.history().current;

    assert_eq!(
        graph::add_layer_input_to_composition(&doc, &parent, "inline-cycle-child")
            .unwrap_err()
            .code,
        "COMPOSITION_CYCLE"
    );
    assert_eq!(
        graph::add_layer_input_to_composition(&doc, "inline-cycle-child", "inline-cycle-child")
            .unwrap_err()
            .code,
        "COMPOSITION_CYCLE"
    );
    assert_eq!(session.snapshot().document, original);
    assert_eq!(session.revision(), revision);
    assert_eq!(session.history().current, history);
}

#[test]
fn composition_input_preflight_rejects_self_ancestor_and_overdepth_without_mutation() {
    let mut doc = editor::blank();
    let parent = doc.composition().id.clone();
    let mut child = doc.composition().clone();
    child.id = "nested-child-comp".into();
    child.name = "Nested child".into();
    child.layers[0].id = "nested-child-layer".into();
    child.layer_order = vec!["nested-child-layer".into()];
    doc.compositions.push(child);
    doc.composition_mut().layers[0].source = Some("nested-child-comp".into());
    aetherflow_headless::editor::feature(&mut doc, "composition-instances.v1");
    doc.validate().unwrap();

    let mut session = Session::new(doc.clone()).unwrap();
    let before_revision = session.revision();
    let before_history = session.history().current;
    let error = graph::preflight_composition_input(&doc, &parent).unwrap_err();
    assert_eq!(error.code, "COMPOSITION_CYCLE");
    assert_eq!(session.snapshot().document, doc);
    assert_eq!(session.revision(), before_revision);
    assert_eq!(session.history().current, before_history);

    session.activate("nested-child-comp").unwrap();
    let child_context = session.snapshot().document;
    let revision = session.revision();
    let history = session.history().current;
    let error = graph::preflight_composition_input(&child_context, &parent).unwrap_err();
    assert_eq!(error.code, "COMPOSITION_CYCLE");
    assert_eq!(session.snapshot().document, child_context);
    assert_eq!(session.revision(), revision);
    assert_eq!(session.history().current, history);

    // An eight-level source is valid by itself, but adding it below the active
    // parent would exceed the document's maximum nesting depth.
    let mut deep = editor::blank();
    let mut ids = Vec::new();
    for index in 0..8 {
        let mut composition = deep.composition().clone();
        composition.id = format!("deep-comp-{index}");
        composition.name = format!("Deep {index}");
        composition.layers[0].id = format!("deep-layer-{index}");
        composition.layer_order = vec![format!("deep-layer-{index}")];
        ids.push(composition.id.clone());
        deep.compositions.push(composition);
    }
    // Root plus seven nested descendants forms an eight-composition path.
    for (index, parent_id) in ids.iter().take(7).enumerate() {
        let child = ids[index + 1].clone();
        deep.compositions
            .iter_mut()
            .find(|composition| composition.id == *parent_id)
            .unwrap()
            .layers[0]
            .source = Some(child);
    }
    deep.compositions
        .iter_mut()
        .find(|composition| composition.id == ids[7])
        .unwrap()
        .layers[0]
        .source = None;
    aetherflow_headless::editor::feature(&mut deep, "composition-instances.v1");
    deep.validate().unwrap();
    let error = graph::preflight_composition_input(&deep, &ids[0]).unwrap_err();
    assert_eq!(error.code, "LIMIT_EXCEEDED");
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn matte_can_process_one_timeline_layer_without_replacing_other_layers() {
    let mut doc = editor::demo();
    let composition = doc.composition_mut();
    composition.width = 16;
    composition.height = 12;
    assert!(composition.layers.len() >= 2);
    let primary = composition.layer_order.last().unwrap().clone();
    let matte_id = composition.layer_order.first().unwrap().clone();
    for layer in &mut composition.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 12.0];
        layer.opacity = 1.0;
        if layer.id == primary {
            layer.color_linear = [1.0, 0.0, 0.0, 1.0];
        } else if layer.id == matte_id {
            layer.color_linear = [0.0, 0.0, 0.0, 0.25];
            layer.size = [8.0, 12.0];
        } else {
            layer.visible = false;
        }
    }
    let mut graph = Graph::default();
    let mut source = graph::new_node(&graph, "source");
    source.layer = Some(matte_id);
    let secondary = source.id.clone();
    graph.nodes.push(source);
    let mut layer = graph::new_node(&graph, "layer_input");
    layer.layer = Some(primary.clone());
    let primary_input = layer.id.clone();
    graph.nodes.push(layer);
    let mut matte = graph::new_node(&graph, "matte");
    matte.source = Some(primary_input.clone());
    matte.secondary = Some(secondary);
    matte.mode = "alpha".into();
    let processed = matte.id.clone();
    graph.nodes.push(matte);
    let mut stack = graph::new_node(&graph, "composition_stack");
    stack.layer_inputs.push(graph::LayerInputBinding {
        layer_id: primary.clone(),
        node_id: processed.clone(),
    });
    let output_id = stack.id.clone();
    graph.nodes.push(stack);
    let mut output = graph::new_node(&graph, "output");
    output.source = Some(output_id);
    graph.nodes.push(output);
    graph.enabled = true;
    assert_eq!(
        graph::contribution_layer_for_node(&graph, &processed),
        Some(primary)
    );
    graph::store(&mut doc, &graph);
    doc.validate().unwrap();
    let time = aetherflow_headless::document::Time::new(1, 2).unwrap();
    for divisor in [1, 2] {
        let frame = if divisor == 1 {
            render::at_time_gpu_cancelable(&doc, time, &|| false)
        } else {
            render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false)
        }
        .unwrap()
        .readback_image()
        .unwrap();
        let pixel = frame.pixels[0];
        for (actual, expected) in pixel.into_iter().zip([0.25, 0.0, 0.0, 0.4375]) {
            assert!((actual - expected).abs() < 1. / 255., "{pixel:?}");
        }
        assert_eq!(frame.pixels[(frame.width - 1) as usize], [0.; 4]);
    }
    let matte = graph
        .nodes
        .iter_mut()
        .find(|node| node.id == processed)
        .unwrap();
    matte.secondary = Some(primary_input);
    graph::store(&mut doc, &graph);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
}

#[test]
#[ignore = "requires native GPU"]
fn difference_matte_node_preserves_its_timeline_slot_and_comparison() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let reference = comp.layer_order.first().unwrap().clone();
    let source = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 12.0];
        layer.visible = layer.id == source || layer.id == reference;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == source {
            [0.5, 0.0, 0.0, 1.0]
        } else {
            [0.25, 0.0, 0.0, 1.0]
        };
    }
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(reference);
    let reference = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "layer_input");
    node.layer = Some(source.clone());
    let primary = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "difference_matte");
    node.source = Some(primary.clone());
    node.secondary = Some(reference.clone());
    node.difference_matte = Some(graph::DifferenceMatteSettings {
        tolerance: 10.0,
        softness: 30.0,
        view: graph::DifferenceMatteView::Matte,
    });
    let difference = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "composition_stack");
    node.layer_inputs.push(graph::LayerInputBinding {
        layer_id: source.clone(),
        node_id: difference.clone(),
    });
    let stack = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(stack);
    graph.nodes.push(node);
    graph.enabled = true;
    assert_eq!(
        graph::contribution_layer_for_node(&graph, &difference),
        Some(source)
    );
    graph::store(&mut doc, &graph);
    let serialized = serde_json::to_vec(&doc).unwrap();
    let doc_saved =
        serde_json::from_slice::<aetherflow_headless::document::Document>(&serialized).unwrap();
    doc_saved.validate().unwrap();
    assert_eq!(graph::get(&doc_saved).unwrap(), graph);
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    for divisor in [1, 2] {
        let result = render::at_time_gpu_preview_cancelable(&doc_saved, time, divisor, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        let pixel = result.pixels[0];
        assert!(
            (pixel[0] - 0.5).abs() < 1.0 / 255.0
                && (pixel[1] - 0.5).abs() < 1.0 / 255.0
                && (pixel[2] - 0.5).abs() < 1.0 / 255.0
                && pixel[3] == 1.0,
            "{pixel:?}"
        );
    }
    let index = graph
        .nodes
        .iter()
        .position(|node| node.id == difference)
        .unwrap();
    graph.nodes[index].secondary = Some(primary);
    graph::store(&mut doc, &graph);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
    graph.nodes[index].secondary = Some(difference);
    graph::store(&mut doc, &graph);
    assert_eq!(doc.validate().unwrap_err().code, "GRAPH_CYCLE");
    graph.nodes[index].secondary = Some(reference);
    graph.nodes[index]
        .difference_matte
        .as_mut()
        .unwrap()
        .tolerance = 101.0;
    graph::store(&mut doc, &graph);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
}

#[test]
#[ignore = "requires native GPU"]
fn gradient_wipe_uses_an_independent_resident_guide() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let guide = comp.layer_order.first().unwrap().clone();
    let source = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 12.0];
        layer.visible = layer.id == source || layer.id == guide;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == guide {
            layer.size[0] = 8.0;
            [0.5, 0.5, 0.5, 1.0]
        } else {
            [1.0, 0.0, 0.0, 1.0]
        };
    }
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(guide);
    let guide = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(source);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "gradient_wipe");
    node.source = Some(source);
    node.secondary = Some(guide);
    let wipe = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(wipe);
    graph.nodes.push(node);
    graph.enabled = true;
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    for (settings, expected) in [
        (graph::GradientWipeSettings::default(), [1.0, 1.0]),
        (
            graph::GradientWipeSettings {
                completion: 50.0,
                softness: 50.0,
                invert: false,
            },
            [0.5, 0.0],
        ),
        (
            graph::GradientWipeSettings {
                completion: 50.0,
                softness: 50.0,
                invert: true,
            },
            [0.5, 1.0],
        ),
        (
            graph::GradientWipeSettings {
                completion: 100.0,
                ..Default::default()
            },
            [0.0, 0.0],
        ),
    ] {
        graph.nodes[2].gradient_wipe = Some(settings);
        graph::store(&mut doc, &graph);
        for divisor in [1, 2] {
            let result = render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            for (pixel, coverage) in [result.pixels[0], result.pixels[(result.width - 1) as usize]]
                .into_iter()
                .zip(expected)
            {
                for (value, expected_value) in pixel.into_iter().zip([coverage, 0.0, 0.0, coverage])
                {
                    assert!((value - expected_value).abs() < 1.0 / 255.0, "{pixel:?}");
                }
            }
        }
    }
    graph.nodes[2].gradient_wipe.as_mut().unwrap().completion = -1.0;
    graph::store(&mut doc, &graph);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
}

#[test]
#[ignore = "requires native GPU"]
fn displacement_map_scales_offsets_for_proxy_and_wraps_only_when_enabled() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let map = comp.layer_order.first().unwrap().clone();
    let source = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 12.0];
        layer.visible = layer.id == source || layer.id == map;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == map {
            [1.0, 0.0, 0.0, 1.0]
        } else {
            layer.position[0] = 4.0;
            layer.size[0] = 8.0;
            [1.0, 0.0, 0.0, 1.0]
        };
    }
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(map);
    let map = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(source);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "displacement_map");
    node.source = Some(source);
    node.secondary = Some(map);
    let displace = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(displace);
    graph.nodes.push(node);
    graph.enabled = true;
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    for (max_x, wrap, expected) in [
        (4.0, false, [1.0, 1.0, 0.0, 0.0]),
        (8.0, false, [1.0, 0.0, 0.0, 0.0]),
        (8.0, true, [1.0, 0.0, 0.0, 1.0]),
    ] {
        graph.nodes[2].displacement_map = Some(graph::DisplacementMapSettings {
            x_channel: 0,
            y_channel: 10,
            max_x,
            max_y: 100.0,
            wrap,
        });
        graph::store(&mut doc, &graph);
        for divisor in [1_u32, 2] {
            let result = render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            for (x, alpha) in [0, 4, 8, 12].into_iter().zip(expected) {
                let pixel = result.pixels[(x / divisor) as usize];
                assert_eq!(
                    pixel,
                    [alpha, 0.0, 0.0, alpha],
                    "divisor={divisor}, x={x}, wrap={wrap}"
                );
            }
        }
    }
    graph.nodes[2].displacement_map.as_mut().unwrap().x_channel = 11;
    graph::store(&mut doc, &graph);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
}

#[test]
#[ignore = "requires native GPU"]
fn posterize_time_holds_upstream_frames_and_restores_the_playhead_time() {
    use aetherflow_headless::document::{Key, Time, Track};
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let layer_id = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.effects.clear();
        layer.tracks.clear();
        layer.position = [0.0, 0.0];
        layer.size = [4.0, 12.0];
        layer.visible = layer.id == layer_id;
        layer.opacity = 1.0;
        layer.color_linear = [1.0, 0.0, 0.0, 1.0];
    }
    let layer = comp
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    layer.tracks.push(Track {
        property: "position".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!([0.0, 0.0]),
                tangents: None,
            },
            Key {
                time: Time::new(1, 4).unwrap(),
                value: serde_json::json!([12.0, 0.0]),
                tangents: None,
            },
        ],
    });
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(layer_id);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "posterize_time");
    node.source = Some(source);
    let held = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(held);
    graph.nodes.push(node);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    for divisor in [1, 2] {
        let pixels = |frame| {
            let requested = Time::new(frame, 24).unwrap();
            let result =
                render::at_time_gpu_preview_cancelable(&doc, requested, divisor, &|| false)
                    .unwrap();
            assert_eq!(result.time(), requested);
            result.readback_image().unwrap().pixels
        };
        let first = pixels(0);
        assert_eq!(pixels(1), first);
        let second = pixels(2);
        assert_ne!(second, first);
        assert_eq!(pixels(3), second);
        assert_eq!(first[0], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(second[0], [0.; 4]);
    }
}

#[test]
#[ignore = "requires native GPU"]
fn time_difference_compares_a_distinct_resident_frame() {
    use aetherflow_headless::document::{Key, Time, Track};
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let layer_id = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.effects.clear();
        layer.tracks.clear();
        layer.position = [0.0, 0.0];
        layer.size = [4.0, 12.0];
        layer.visible = layer.id == layer_id;
        layer.opacity = 1.0;
        layer.color_linear = [1.0, 0.0, 0.0, 1.0];
    }
    let layer = comp
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    layer.tracks.push(Track {
        property: "position".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!([0.0, 0.0]),
                tangents: None,
            },
            Key {
                time: Time::new(1, 4).unwrap(),
                value: serde_json::json!([12.0, 0.0]),
                tangents: None,
            },
        ],
    });
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(layer_id);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "time_difference");
    node.source = Some(source);
    let held = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(held);
    graph.nodes.push(node);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    // First frame clamps the negative offset to the start. On frame 2
    // the leading and trailing edges differ from frame 1.
    for divisor in [1, 2] {
        let pixels = |frame| {
            let requested = Time::new(frame, 24).unwrap();
            let result =
                render::at_time_gpu_preview_cancelable(&doc, requested, divisor, &|| false)
                    .unwrap();
            assert_eq!(result.time(), requested);
            result.readback_image().unwrap().pixels
        };
        let first = pixels(0);
        assert_eq!(first[0], [0.0, 0.0, 0.0, 1.0]);
        let diff = pixels(2);
        assert_eq!(diff[0], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(diff[(2 / divisor) as usize], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(diff[(6 / divisor) as usize], [1.0, 0.0, 0.0, 1.0]);
    }
}

#[test]
#[ignore = "requires native GPU"]
fn echo_blends_weighted_resident_frames_without_sampling_before_start() {
    use aetherflow_headless::document::{Key, Time, Track};
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let layer_id = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.effects.clear();
        layer.tracks.clear();
        layer.position = [0.0, 0.0];
        layer.size = [4.0, 12.0];
        layer.visible = layer.id == layer_id;
        layer.opacity = 1.0;
        layer.color_linear = [1.0, 0.0, 0.0, 1.0];
    }
    let layer = comp
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    layer.tracks.push(Track {
        property: "position".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!([0.0, 0.0]),
                tangents: None,
            },
            Key {
                time: Time::new(1, 4).unwrap(),
                value: serde_json::json!([12.0, 0.0]),
                tangents: None,
            },
        ],
    });
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(layer_id);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "echo");
    node.source = Some(source);
    node.echo.as_mut().unwrap().operator = 0;
    let held = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(held);
    graph.nodes.push(node);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    for divisor in [1, 2] {
        let pixels = |frame| {
            let requested = Time::new(frame, 24).unwrap();
            let result =
                render::at_time_gpu_preview_cancelable(&doc, requested, divisor, &|| false)
                    .unwrap();
            assert_eq!(result.time(), requested);
            result.readback_image().unwrap().pixels
        };
        let first = pixels(0);
        assert_eq!(first[0], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(first[(6 / divisor) as usize], [0.0; 4]);
        let echoed = pixels(2);
        assert_eq!(echoed[0], [0.0; 4]);
        let ghost = echoed[(2 / divisor) as usize];
        assert!(
            (ghost[0] - 0.5).abs() < 0.01 && (ghost[3] - 0.5).abs() < 0.01,
            "{ghost:?}"
        );
        assert_eq!(echoed[(6 / divisor) as usize], [1.0, 0.0, 0.0, 1.0]);
    }
}

#[test]
#[ignore = "requires native GPU"]
fn temporal_blend_averages_distinct_frames_and_normalizes_edges() {
    use aetherflow_headless::document::{Key, Time, Track};
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let layer_id = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.effects.clear();
        layer.tracks.clear();
        layer.position = [0.0, 0.0];
        layer.size = [4.0, 12.0];
        layer.visible = layer.id == layer_id;
        layer.opacity = 1.0;
        layer.color_linear = [1.0, 0.0, 0.0, 1.0];
    }
    let layer = comp
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    layer.tracks.push(Track {
        property: "position".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!([0.0, 0.0]),
                tangents: None,
            },
            Key {
                time: Time::new(1, 4).unwrap(),
                value: serde_json::json!([12.0, 0.0]),
                tangents: None,
            },
        ],
    });
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(layer_id);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "temporal_blend");
    node.source = Some(source);
    let settings = node.temporal_blend.as_mut().unwrap();
    settings.backward = 0;
    settings.forward = 1;
    let held = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(held);
    graph.nodes.push(node);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    for divisor in [1, 2] {
        let result = render::at_time_gpu_preview_cancelable(
            &doc,
            Time::new(0, 1).unwrap(),
            divisor,
            &|| false,
        )
        .unwrap();
        let pixels = result.readback_image().unwrap().pixels;
        for x in [0, 4 / divisor] {
            let edge = pixels[x as usize];
            assert!(
                (edge[0] - 0.5).abs() < 0.01 && (edge[3] - 0.5).abs() < 0.01,
                "{edge:?}"
            );
        }
        comp_boundary_check(&doc, divisor);
    }

    fn comp_boundary_check(doc: &aetherflow_headless::document::Document, divisor: u32) {
        let time = Time::new(1, 4).unwrap();
        let mut doc = doc.clone();
        doc.composition_mut().duration = time;
        let last = Time::new(5, 24).unwrap();
        assert_eq!(doc.composition().fps, Time::new(24, 1).unwrap());
        let result =
            render::at_time_gpu_preview_cancelable(&doc, last, divisor, &|| false).unwrap();
        assert_eq!(result.time(), last);
        let pixels = result.readback_image().unwrap().pixels;
        assert_eq!(pixels[(12 / divisor) as usize], [1.0, 0.0, 0.0, 1.0]);
    }
}

#[test]
#[ignore = "explicit native GPU timing run"]
fn temporal_graph_cold_and_warm_native_timing() {
    use aetherflow_headless::document::Time;
    use std::time::Instant;
    for (width, height) in [(1920, 1080), (3840, 2160)] {
        for kind in ["echo", "temporal_blend"] {
            let mut doc = editor::blank();
            editor::feature(&mut doc, "gpu-large-canvas.v1");
            let comp = doc.composition_mut();
            comp.width = width;
            comp.height = height;
            let layer = &mut comp.layers[0];
            layer.source = None;
            layer.position = [0.0, 0.0];
            layer.size = [width as f64, height as f64];
            layer.color_linear = [0.2, 0.35, 0.6, 1.0];
            layer.tracks.clear();
            let mut graph = Graph::default();
            let mut source = graph::new_node(&graph, "source");
            source.layer = Some(layer.id.clone());
            let source_id = source.id.clone();
            graph.nodes.push(source);
            let mut temporal = graph::new_node(&graph, kind);
            temporal.source = Some(source_id);
            let temporal_id = temporal.id.clone();
            graph.nodes.push(temporal);
            let mut output = graph::new_node(&graph, "output");
            output.source = Some(temporal_id);
            graph.nodes.push(output);
            graph.enabled = true;
            graph::store(&mut doc, &graph);
            doc.validate().unwrap();
            let mut warm_ms = Vec::new();
            let mut cold_ms = 0.0;
            for frame in 8..20 {
                let started = Instant::now();
                let result =
                    render::at_time_gpu_cancelable(&doc, Time::new(frame, 24).unwrap(), &|| false)
                        .unwrap();
                result.wait_for_gpu_completion().unwrap();
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                if frame == 8 {
                    cold_ms = ms;
                    let pixels = result.readback_image().unwrap().pixels;
                    let midpoint = pixels[(height / 2 * width + width / 2) as usize];
                    assert!(
                        midpoint
                            .into_iter()
                            .zip([0.2, 0.35, 0.6, 1.0])
                            .all(|(actual, expected)| (actual - expected).abs() < 0.01),
                        "{midpoint:?}"
                    );
                } else {
                    warm_ms.push(ms);
                }
            }
            warm_ms.sort_by(f64::total_cmp);
            println!("TEMPORAL {kind} {width}x{height}: first {cold_ms:.2} ms, warm median {:.2} ms, warm max {:.2} ms", warm_ms[5], warm_ms[10]);
        }
    }
}

#[test]
#[ignore = "requires native GPU"]
fn timewarp_mixes_adjacent_frames_and_restores_playhead_time() {
    use aetherflow_headless::document::{Key, Time, Track};
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let layer_id = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.effects.clear();
        layer.tracks.clear();
        layer.position = [0.0, 0.0];
        layer.size = [4.0, 12.0];
        layer.visible = layer.id == layer_id;
        layer.opacity = 1.0;
        layer.color_linear = [1.0, 0.0, 0.0, 1.0];
    }
    let layer = comp
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    layer.tracks.push(Track {
        property: "position".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!([0.0, 0.0]),
                tangents: None,
            },
            Key {
                time: Time::new(1, 4).unwrap(),
                value: serde_json::json!([12.0, 0.0]),
                tangents: None,
            },
        ],
    });
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(layer_id);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "timewarp");
    node.source = Some(source);
    let held = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(held);
    graph.nodes.push(node);
    graph.enabled = true;
    graph::store(&mut doc, &graph);
    for divisor in [1, 2] {
        let playhead = Time::new(1, 24).unwrap();
        let result =
            render::at_time_gpu_preview_cancelable(&doc, playhead, divisor, &|| false).unwrap();
        assert_eq!(result.time(), playhead);
        let pixels = result.readback_image().unwrap().pixels;
        for x in [0, 4 / divisor] {
            let edge = pixels[x as usize];
            assert!(
                (edge[0] - 0.5).abs() < 0.01 && (edge[3] - 0.5).abs() < 0.01,
                "{edge:?}"
            );
        }
        let mut whole = graph.clone();
        whole
            .nodes
            .iter_mut()
            .find_map(|node| node.timewarp.as_mut())
            .unwrap()
            .frame_mix = false;
        let mut whole_doc = doc.clone();
        graph::store(&mut whole_doc, &whole);
        let held = render::at_time_gpu_preview_cancelable(&whole_doc, playhead, divisor, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert_eq!(held.pixels[0], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(held.pixels[(4 / divisor) as usize], [0.0; 4]);
    }
}

#[test]
#[ignore = "requires native GPU"]
fn blend_image_applies_its_modes_and_preserves_the_original_endpoint() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let guide = comp.layer_order.first().unwrap().clone();
    let source = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 12.0];
        layer.visible = layer.id == source || layer.id == guide;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == guide {
            layer.size[0] = 8.0;
            [0.0, 0.0, 1.0, 1.0]
        } else {
            [1.0, 0.0, 0.0, 1.0]
        };
    }
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(guide);
    let guide = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(source);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "blend_image");
    node.source = Some(source);
    node.secondary = Some(guide);
    let blend = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(blend);
    graph.nodes.push(node);
    graph.enabled = true;
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    for (mode, original, inside, outside) in [
        (0, 0.0, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.0]),
        (0, 50.0, [0.5, 0.0, 0.5, 1.0], [0.5, 0.0, 0.0, 0.5]),
        (0, 100.0, [1.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0]),
        (1, 0.0, [0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0]),
        (2, 0.0, [0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0]),
        (3, 0.0, [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]),
        (4, 0.0, [1.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0]),
    ] {
        graph.nodes[2].blend_image = Some(graph::BlendImageSettings { mode, original });
        graph::store(&mut doc, &graph);
        for divisor in [1, 2] {
            let actual = render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            for (pixel, expected) in [actual.pixels[0], actual.pixels[(actual.width - 1) as usize]]
                .into_iter()
                .zip([inside, outside])
            {
                assert!(
                    pixel
                        .into_iter()
                        .zip(expected)
                        .all(|(x, y)| (x - y).abs() < 0.005),
                    "{mode}: {pixel:?} != {expected:?}"
                );
            }
        }
    }
    graph.nodes[2].blend_image.as_mut().unwrap().mode = 5;
    graph::store(&mut doc, &graph);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
}

#[test]
#[ignore = "requires native GPU"]
fn compound_arithmetic_respects_channel_overflow_and_original_settings() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let guide = comp.layer_order.first().unwrap().clone();
    let source = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 12.0];
        layer.visible = layer.id == source || layer.id == guide;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == guide {
            layer.size[0] = 8.0;
            [0.75, 0.25, 0.0, 0.5]
        } else {
            [0.75, 0.5, 0.5, 0.75]
        };
    }
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(guide);
    let guide = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(source);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "compound_arithmetic");
    node.source = Some(source);
    node.secondary = Some(guide);
    let blend = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(blend);
    graph.nodes.push(node);
    graph.enabled = true;
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    for (operator, channels, overflow, original, expected) in [
        (0, 0, 0, 0.0, [0.5625, 0.1875, 0.0, 0.75]),
        (1, 0, 0, 0.0, [0.75, 0.5625, 0.375, 0.75]),
        (1, 0, 1, 0.0, [0.375, 0.5625, 0.375, 0.75]),
        (1, 0, 2, 0.0, [0.5625, 0.28125, 0.1875, 0.75]),
        (3, 1, 0, 0.0, [0.2109375, 0.046875, 0.0, 0.375]),
        (0, 2, 0, 0.0, [0.375, 0.25, 0.25, 0.5]),
        (0, 2, 0, 100.0, [0.5625, 0.375, 0.375, 0.75]),
    ] {
        graph.nodes[2].compound_arithmetic = Some(graph::CompoundArithmeticSettings {
            operator,
            channels,
            overflow,
            original,
        });
        graph::store(&mut doc, &graph);
        for divisor in [1, 2] {
            let actual = render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels[0];
            assert!(
                actual
                    .into_iter()
                    .zip(expected)
                    .all(|(x, y)| (x - y).abs() < 0.008),
                "{operator}/{channels}/{overflow}: {actual:?} != {expected:?}"
            );
        }
    }
    graph.nodes[2]
        .compound_arithmetic
        .as_mut()
        .unwrap()
        .overflow = 3;
    graph::store(&mut doc, &graph);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
}

#[test]
#[ignore = "requires native GPU"]
fn calculations_extracts_channels_with_optional_secondary_and_preserves_alpha() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let guide = comp.layer_order.first().unwrap().clone();
    let source = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 12.0];
        layer.visible = layer.id == source || layer.id == guide;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == guide {
            layer.size[0] = 8.0;
            [0.75, 0.25, 0.0, 0.5]
        } else {
            [0.75, 0.5, 0.5, 0.75]
        };
    }
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(guide);
    let guide = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(source);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "calculations");
    node.source = Some(source);
    node.secondary = Some(guide);
    let blend = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(blend);
    graph.nodes.push(node);
    graph.enabled = true;
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    let second = graph.nodes[2].secondary.clone();
    for (connected, invert_input, invert_secondary, keep_alpha, expected) in [
        (false, false, false, false, [0.5625, 0.5625, 0.5625, 1.0]),
        (
            false,
            true,
            false,
            true,
            [0.328125, 0.328125, 0.328125, 0.75],
        ),
        (true, false, false, false, [0.34375, 0.34375, 0.34375, 1.0]),
        (true, false, true, false, [0.71875, 0.71875, 0.71875, 1.0]),
    ] {
        graph.nodes[2].secondary = if connected { second.clone() } else { None };
        graph.nodes[2].calculations = Some(graph::CalculationsSettings {
            input_channel: 2,
            invert_input,
            secondary_channel: 3,
            invert_secondary,
            secondary_opacity: 50.0,
            blend: 0,
            preserve_transparency: keep_alpha,
        });
        // The guide's green channel is 0.25 at opacity 0.5, so the
        // expected premultiplied sample is 0.125.
        graph::store(&mut doc, &graph);
        for divisor in [1, 2] {
            let actual = render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels[0];
            assert!(
                actual
                    .into_iter()
                    .zip(expected)
                    .all(|(x, y)| (x - y).abs() < 0.008),
                "{actual:?} != {expected:?}"
            );
        }
    }
    graph.nodes[2].calculations.as_mut().unwrap().input_channel = 6;
    graph::store(&mut doc, &graph);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
}

#[test]
#[ignore = "requires native GPU"]
fn stereo_views_packs_independent_eyes_and_swaps_them() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let guide = comp.layer_order.first().unwrap().clone();
    let source = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 12.0];
        layer.visible = layer.id == source || layer.id == guide;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == guide {
            [0.0, 0.0, 1.0, 1.0]
        } else {
            [1.0, 0.0, 0.0, 1.0]
        };
    }
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(guide);
    let guide = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(source);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "stereo_views");
    node.source = Some(source);
    node.secondary = Some(guide);
    let blend = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(blend);
    graph.nodes.push(node);
    graph.enabled = true;
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    for (view, swap, expected_first, expected_last) in [
        (0, false, [1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]),
        (0, true, [0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0]),
        (1, false, [1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]),
        (8, false, [1.0, 0.0, 1.0, 1.0], [1.0, 0.0, 1.0, 1.0]),
    ] {
        graph.nodes[2].stereo_views = Some(graph::StereoViewsSettings {
            view,
            swap,
            ..Default::default()
        });
        graph::store(&mut doc, &graph);
        for divisor in [1, 2] {
            let actual = render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            assert_eq!(actual.pixels[0], expected_first);
            assert_eq!(actual.pixels.last().unwrap(), &expected_last);
        }
    }
    graph.nodes[2].stereo_views.as_mut().unwrap().view = 2;
    graph::store(&mut doc, &graph);
    let actual = render::at_time_gpu_preview_cancelable(&doc, time, 1, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(actual.pixels[0], [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(actual.pixels[16], [0.0, 0.0, 1.0, 1.0]);
}

#[test]
#[ignore = "requires native GPU"]
fn compound_blur_blurs_only_where_the_map_allows() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let guide = comp.layer_order.first().unwrap().clone();
    let source = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 12.0];
        layer.visible = layer.id == source || layer.id == guide;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == guide {
            layer.size[0] = 8.0;
            [1.0, 1.0, 1.0, 1.0]
        } else {
            layer.position = [0.0, 4.0];
            layer.size = [16.0, 4.0];
            [1.0, 0.0, 0.0, 1.0]
        };
    }
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(guide);
    let guide = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(source);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "compound_blur");
    node.source = Some(source);
    node.secondary = Some(guide);
    let blend = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(blend);
    graph.nodes.push(node);
    graph.enabled = true;
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    for divisor in [1, 2] {
        for invert in [false, true] {
            graph.nodes[2].compound_blur = Some(graph::CompoundBlurSettings {
                radius: 4.0,
                invert,
            });
            graph::store(&mut doc, &graph);
            let frame =
                render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false).unwrap();
            let image = frame.readback_image().unwrap();
            let row = ((2 / divisor) * image.width) as usize;
            let left = image.pixels[row];
            let right = image.pixels[row + image.width as usize - 1];
            let (blurred, clear) = if invert { (right, left) } else { (left, right) };
            // Full starts two pixels above the stripe. Half starts one
            // proxy pixel above it, so the rounded half-pixel tap also hits.
            let expected = if divisor == 2 {
                0.389_189_18
            } else {
                0.191_891_9
            };
            assert!(
                (blurred[3] - expected).abs() < 0.01,
                "{divisor}/{invert}: {blurred:?}"
            );
            assert_eq!(clear, [0.0; 4]);
        }
    }
    graph.nodes[2].compound_blur.as_mut().unwrap().radius = 129.0;
    graph::store(&mut doc, &graph);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
}

#[test]
#[ignore = "requires native GPU"]
fn vector_blur_aligns_with_the_selected_map_direction() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let guide = comp.layer_order.first().unwrap().clone();
    let source = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 12.0];
        layer.visible = layer.id == source || layer.id == guide;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == guide {
            layer.size[0] = 8.0;
            [1.0, 1.0, 1.0, 1.0]
        } else {
            layer.position = [0.0, 4.0];
            layer.size = [16.0, 4.0];
            [1.0, 0.0, 0.0, 1.0]
        };
    }
    let mut graph = Graph::default();
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(guide);
    let guide = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "source");
    node.layer = Some(source);
    let source = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "vector_blur");
    node.source = Some(source);
    node.secondary = Some(guide);
    let blend = node.id.clone();
    graph.nodes.push(node);
    let mut node = graph::new_node(&graph, "output");
    node.source = Some(blend);
    graph.nodes.push(node);
    graph.enabled = true;
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    for divisor in [1, 2] {
        let vertical_alpha = if divisor == 2 { 3.5 / 9.0 } else { 3.0 / 9.0 };
        for (angle, expected) in [(0.0, 0.0), (90.0, vertical_alpha)] {
            graph.nodes[2].vector_blur = Some(graph::VectorBlurSettings {
                amount: 8.0,
                angle,
                mode: 3,
                channel: 4,
                softness: 0,
            });
            graph::store(&mut doc, &graph);
            let frame =
                render::at_time_gpu_preview_cancelable(&doc, time, divisor, &|| false).unwrap();
            let image = frame.readback_image().unwrap();
            let alpha = image.pixels[((2 / divisor) * image.width) as usize][3];
            // Full hits three stripe texels. Half adds one half-weight
            // bilinear sample at the lower edge of the proxy stripe.
            assert!(
                (alpha - expected).abs() < 0.01,
                "{divisor}/{angle}: {alpha}"
            );
        }
    }
    graph.nodes[2].vector_blur.as_mut().unwrap().mode = 5;
    graph::store(&mut doc, &graph);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
}

#[test]
#[ignore = "requires native GPU"]
fn texturize_uses_a_separate_luminance_guide_and_preserves_alpha() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 16;
    comp.height = 12;
    let guide_layer = comp.layer_order.first().unwrap().clone();
    let source_layer = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [16.0, 12.0];
        layer.visible = layer.id == source_layer || layer.id == guide_layer;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == guide_layer {
            layer.position[0] = 8.0;
            layer.size[0] = 8.0;
            [1.0, 1.0, 1.0, 1.0]
        } else {
            [0.25, 0.0, 0.0, 0.5]
        };
    }
    let mut graph_doc = Graph::default();
    let mut guide = graph::new_node(&graph_doc, "source");
    guide.layer = Some(guide_layer);
    let guide_id = guide.id.clone();
    graph_doc.nodes.push(guide);
    let mut source = graph::new_node(&graph_doc, "source");
    source.layer = Some(source_layer);
    let source_id = source.id.clone();
    graph_doc.nodes.push(source);
    let mut texture = graph::new_node(&graph_doc, "texturize");
    texture.source = Some(source_id);
    texture.secondary = Some(guide_id);
    let settings = texture.texturize.as_mut().unwrap();
    settings.direction = 0.0;
    settings.contrast = 0.25;
    let texture_id = texture.id.clone();
    graph_doc.nodes.push(texture);
    let mut output = graph::new_node(&graph_doc, "output");
    output.source = Some(texture_id);
    graph_doc.nodes.push(output);
    graph_doc.enabled = true;
    graph::store(&mut doc, &graph_doc);
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    let frame = render::at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
    let pixels = frame.readback_image().unwrap().pixels;
    assert!((pixels[6 * 16 + 6][0] - 0.125).abs() < 0.001);
    assert!((pixels[6 * 16 + 7][0] - 0.0625).abs() < 0.001);
    assert!((pixels[6 * 16 + 8][3] - 0.5).abs() < 0.001);

    graph_doc.nodes[2].secondary = None;
    graph::store(&mut doc, &graph_doc);
    let frame = render::at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
    let pixels = frame.readback_image().unwrap().pixels;
    assert!((pixels[6 * 16 + 7][0] - 0.125).abs() < 0.001);

    graph_doc.nodes[2].texturize.as_mut().unwrap().contrast = 3.0;
    graph::store(&mut doc, &graph_doc);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
}

#[test]
#[ignore = "explicit native GPU timing run"]
fn dual_input_surface_nodes_hd_and_4k_native_timing() {
    for kind in ["texturize", "environment_map", "color_link"] {
        use aetherflow_headless::document::Time;
        use std::time::Instant;
        for (width, height) in [(1920, 1080), (3840, 2160)] {
            let mut doc = editor::demo();
            editor::feature(&mut doc, "gpu-large-canvas.v1");
            let comp = doc.composition_mut();
            comp.width = width;
            comp.height = height;
            let guide_layer = comp.layer_order.first().unwrap().clone();
            let source_layer = comp.layer_order.last().unwrap().clone();
            for layer in &mut comp.layers {
                layer.source = None;
                layer.tracks.clear();
                layer.effects.clear();
                layer.position = [0.0, 0.0];
                layer.size = [f64::from(width), f64::from(height)];
                layer.visible = layer.id == source_layer || layer.id == guide_layer;
                layer.opacity = 1.0;
                layer.color_linear = if layer.id == guide_layer {
                    layer.position[0] = f64::from(width / 2);
                    layer.size[0] /= 2.0;
                    [1.0, 1.0, 1.0, 1.0]
                } else {
                    [0.35, 0.15, 0.70, 1.0]
                };
            }
            let mut graph_doc = Graph::default();
            for layer in [source_layer, guide_layer] {
                let mut source = graph::new_node(&graph_doc, "source");
                source.layer = Some(layer);
                graph_doc.nodes.push(source);
            }
            let mut texture = graph::new_node(&graph_doc, kind);
            texture.source = Some(graph_doc.nodes[0].id.clone());
            texture.secondary = Some(graph_doc.nodes[1].id.clone());
            let output_id = texture.id.clone();
            graph_doc.nodes.push(texture);
            let mut output = graph::new_node(&graph_doc, "output");
            output.source = Some(output_id);
            graph_doc.nodes.push(output);
            graph_doc.enabled = true;
            graph::store(&mut doc, &graph_doc);
            let mut samples = Vec::new();
            for frame in 0..12 {
                let started = Instant::now();
                let rendered =
                    render::at_time_gpu_cancelable(&doc, Time::new(frame, 24).unwrap(), &|| false)
                        .unwrap();
                rendered.wait_for_gpu_completion().unwrap();
                let elapsed = started.elapsed().as_secs_f64() * 1000.0;
                if frame == 0 {
                    println!("{kind} {width}×{height} cold: {elapsed:.2} ms");
                }
                if frame >= 3 {
                    samples.push(elapsed);
                }
            }
            samples.sort_by(f64::total_cmp);
            println!("{kind} {width}×{height} warm median: {:.2} ms", samples[4]);
        }
    }
}

#[test]
#[ignore = "requires native GPU"]
fn environment_map_pans_the_reflection_and_preserves_primary_alpha() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 24;
    comp.height = 16;
    let guide_layer = comp.layer_order.first().unwrap().clone();
    let source_layer = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [24.0, 16.0];
        layer.visible = layer.id == source_layer || layer.id == guide_layer;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == guide_layer {
            layer.position[0] = 10.0;
            layer.size[0] = 4.0;
            [0.0, 0.0, 1.0, 1.0]
        } else {
            layer.size[0] = 12.0;
            [1.0, 0.0, 0.0, 0.5]
        };
    }
    let mut graph_doc = Graph::default();
    for layer in [source_layer, guide_layer] {
        let mut source = graph::new_node(&graph_doc, "source");
        source.layer = Some(layer);
        graph_doc.nodes.push(source);
    }
    let mut env = graph::new_node(&graph_doc, "environment_map");
    env.source = Some(graph_doc.nodes[0].id.clone());
    env.secondary = Some(graph_doc.nodes[1].id.clone());
    let settings = env.environment_map.as_mut().unwrap();
    settings.height = 0.0;
    settings.filter = false;
    let node_id = env.id.clone();
    graph_doc.nodes.push(env);
    let mut output = graph::new_node(&graph_doc, "output");
    output.source = Some(node_id);
    graph_doc.nodes.push(output);
    graph_doc.enabled = true;
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    let render = |doc: &mut aetherflow_headless::document::Document, graph_doc: &Graph| {
        graph::store(doc, graph_doc);
        render::at_time_gpu_cancelable(doc, time, &|| false)
            .unwrap()
            .readback_image()
            .unwrap()
            .pixels
    };
    let pixels = render(&mut doc, &graph_doc);
    let center = 8 * 24 + 8;
    assert!((pixels[center][2] - 0.5).abs() < 0.001);
    assert!((pixels[center][3] - 0.5).abs() < 0.001);
    assert_eq!(pixels[8 * 24 + 18], [0.0; 4]);
    graph_doc.nodes[2].environment_map.as_mut().unwrap().pan = 90.0;
    let panned = render(&mut doc, &graph_doc);
    assert_eq!(panned[center][2], 0.0);
    assert!((panned[center][3] - 0.5).abs() < 0.001);
    graph_doc.nodes[2].environment_map.as_mut().unwrap().mapping = 3;
    graph::store(&mut doc, &graph_doc);
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_GRAPH");
}

#[test]
#[ignore = "requires native GPU"]
fn color_link_reduces_the_guide_and_preserves_primary_alpha() {
    let mut doc = editor::demo();
    let comp = doc.composition_mut();
    comp.width = 49;
    comp.height = 32;
    let guide = comp.layer_order.first().unwrap().clone();
    let source = comp.layer_order.last().unwrap().clone();
    for layer in &mut comp.layers {
        layer.source = None;
        layer.tracks.clear();
        layer.effects.clear();
        layer.position = [0.0, 0.0];
        layer.size = [49.0, 32.0];
        layer.visible = layer.id == guide || layer.id == source;
        layer.opacity = 1.0;
        layer.color_linear = if layer.id == guide {
            layer.size[0] = 18.0;
            [0.0, 0.6, 0.0, 0.75]
        } else {
            [0.4, 0.0, 0.0, 0.5]
        };
    }
    let mut graph_doc = Graph::default();
    for layer_id in [source, guide] {
        let mut node = graph::new_node(&graph_doc, "source");
        node.layer = Some(layer_id);
        graph_doc.nodes.push(node);
    }
    let mut link = graph::new_node(&graph_doc, "color_link");
    link.source = Some(graph_doc.nodes[0].id.clone());
    link.secondary = Some(graph_doc.nodes[1].id.clone());
    let output_id = link.id.clone();
    graph_doc.nodes.push(link);
    let mut output = graph::new_node(&graph_doc, "output");
    output.source = Some(output_id);
    graph_doc.nodes.push(output);
    graph_doc.enabled = true;
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    let center = 16 * 49 + 24;
    let render = |doc: &mut aetherflow_headless::document::Document, graph_doc: &Graph| {
        graph::store(doc, graph_doc);
        aetherflow_headless::gpu_graph_ops::clear_dispatch_reports();
        let frame = render::at_time_gpu_cancelable(doc, time, &|| false).unwrap();
        frame.readback_image().unwrap().pixels[center]
    };
    for (blend, weight, expected) in [
        (0, 100.0, [0.0, 0.3, 0.0, 0.5]),
        (0, 50.0, [0.1, 0.15, 0.0, 0.5]),
        (1, 100.0, [0.0, 0.0, 0.0, 0.5]),
        (2, 100.0, [0.2, 0.3, 0.0, 0.5]),
        (0, 0.0, [0.2, 0.0, 0.0, 0.5]),
    ] {
        graph_doc.nodes[2].color_link = Some(graph::ColorLinkSettings {
            blend,
            opacity: weight,
        });
        let actual = render(&mut doc, &graph_doc);
        for (a, b) in actual.into_iter().zip(expected) {
            assert!((a - b).abs() < 0.005, "{actual:?} {expected:?}");
        }
        let stages = aetherflow_headless::gpu_graph_ops::take_dispatch_reports();
        if weight == 0.0 {
            assert!(stages.is_empty());
        } else {
            assert_eq!(
                stages
                    .iter()
                    .map(|s| (s.width, s.height))
                    .collect::<Vec<_>>(),
                [(2, 1), (1, 1), (49, 32)]
            );
        }
    }
}

#[test]
fn cpu_graph_budget_charges_connected_images_not_disconnected_branches() {
    let mut doc = editor::blank();
    let composition = doc.composition_mut();
    composition.width = 1024;
    composition.height = 1024;
    let layer = &mut composition.layers[0];
    layer.source = None;
    layer.size = [1024.0, 1024.0];
    layer.position = [0.0, 0.0];
    layer.color_linear = [0.2, 0.4, 0.5, 1.0];
    layer.tracks.clear();
    let mut image_graph = Graph::default();
    let mut source = graph::new_node(&image_graph, "source");
    source.layer = Some(layer.id.clone());
    let source_id = source.id.clone();
    image_graph.nodes.push(source);
    let mut previous = source_id.clone();
    // Sixteen distinct connected full-size intermediates would exceed the
    // original 16M-pixel bound, but these remain disconnected from output.
    for _ in 0..16 {
        let mut pass = graph::new_node(&image_graph, "passthrough");
        pass.source = Some(previous);
        previous = pass.id.clone();
        image_graph.nodes.push(pass);
    }
    let mut output = graph::new_node(&image_graph, "output");
    output.source = Some(source_id);
    image_graph.nodes.push(output);
    image_graph.enabled = true;
    graph::store(&mut doc, &image_graph);
    doc.validate().unwrap();
    let frame = render::at_frame(&doc, 0).unwrap();
    assert_eq!((frame.width, frame.height), (1024, 1024));
    // Connecting exactly the same branch now consumes the actual CPU budget.
    image_graph.nodes.last_mut().unwrap().source = Some(previous);
    graph::store(&mut doc, &image_graph);
    doc.validate().unwrap();
    let error = render::at_frame(&doc, 0).unwrap_err();
    assert_eq!(error.code, "LIMIT_EXCEEDED");
    assert!(error.message.contains("CPU reference graph image budget"));
}
