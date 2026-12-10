use aetherflow_headless::{
    document::{Document, Effect, Time},
    editor, effects, gpu_effects,
    gpu_frame::GpuFrame,
    node_graph,
    plugin_api::{self, BUILTIN_DIRECTIONAL_BLUR_ID, BUILTIN_DROP_SHADOW_ID},
    render::{self, Image, ImageRole},
};

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

fn close(actual: [f32; 4], expected: [f32; 4]) {
    for (a, e) in actual.into_iter().zip(expected) {
        assert!((a - e).abs() < 0.0002, "{actual:?} != {expected:?}");
    }
}

fn pixel(image: &Image, x: u32, y: u32) -> [f32; 4] {
    image.pixels[(y * image.width + x) as usize]
}

fn solid_effect_doc(effect: Effect) -> Document {
    let mut doc = editor::blank();
    doc.composition_mut().width = 32;
    doc.composition_mut().height = 24;
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "color-effects.v1");
    let layer = &mut doc.composition_mut().layers[0];
    layer.tracks.clear();
    layer.size = [4.0, 4.0];
    layer.position = [8.0, 8.0];
    layer.opacity = 1.0;
    layer.color_linear = [0.8, 0.3, 0.1, 1.0];
    layer.effects = vec![effect];
    doc.validate().unwrap();
    doc
}

fn render_full_and_preview(doc: &Document) -> (Image, Image) {
    let time = Time::new(0, 1).unwrap();
    let full = render::at_time_gpu_cancelable(doc, time, &|| false).unwrap();
    let preview = render::at_time_gpu_preview_cancelable(doc, time, 2, &|| false).unwrap();
    assert_eq!([full.width(), full.height()], [32, 24]);
    assert_eq!([preview.width(), preview.height()], [16, 12]);
    (
        full.readback_image().unwrap(),
        preview.readback_image().unwrap(),
    )
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn directional_blur_extends_solid_horizontally_in_full_and_proxy_render() {
    let id = BUILTIN_DIRECTIONAL_BLUR_ID;
    let registry = gpu_test_support::GpuRegistry::new(&[id]);
    registry.enable(&[id]);
    let mut blur = effects::default_effect(id);
    blur.amount = 4.0;
    blur.params.insert("direction".into(), 90.0);
    let (full, preview) = render_full_and_preview(&solid_effect_doc(blur));

    // A solid starts at x=8. Length-4 midpoint taps are ±1.5 and ±0.5.
    // At x=7 only the 1.5 and 0.5 taps contribute 1 and 0.5 respectively.
    close(pixel(&full, 7, 9), [0.3, 0.1125, 0.0375, 0.375]);
    close(pixel(&full, 7, 7), [0.0; 4]);

    // At half resolution the source starts at x=4, with just two taps ±0.5.
    close(pixel(&preview, 3, 4), [0.2, 0.075, 0.025, 0.25]);
    close(pixel(&preview, 3, 3), [0.0; 4]);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn drop_shadow_only_offsets_solid_in_full_and_proxy_render() {
    let id = BUILTIN_DROP_SHADOW_ID;
    let registry = gpu_test_support::GpuRegistry::new(&[id]);
    registry.enable(&[id]);
    let mut shadow = effects::default_effect(id);
    shadow.amount = 100.0;
    shadow.params.insert("direction".into(), 90.0);
    shadow.params.insert("distance".into(), 5.0);
    shadow.params.insert("softness".into(), 0.0);
    shadow.params.insert("shadow_only".into(), 1.0);
    let (full, preview) = render_full_and_preview(&solid_effect_doc(shadow));

    close(pixel(&full, 12, 9), [0.0; 4]);
    close(pixel(&full, 13, 9), [0.0, 0.0, 0.0, 1.0]);
    close(pixel(&full, 16, 9), [0.0, 0.0, 0.0, 1.0]);
    close(pixel(&full, 17, 9), [0.0; 4]);
    close(pixel(&full, 13, 7), [0.0; 4]);

    // Half-size control scaling preserves the 5 full-size pixels as 2.5.
    close(pixel(&preview, 5, 4), [0.0; 4]);
    close(pixel(&preview, 6, 4), [0.0, 0.0, 0.0, 0.5]);
    close(pixel(&preview, 7, 4), [0.0, 0.0, 0.0, 1.0]);
    close(pixel(&preview, 8, 4), [0.0, 0.0, 0.0, 0.5]);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn resident_spatial_effects_match_analytic_impulse_and_source_over() {
    let blur_id = BUILTIN_DIRECTIONAL_BLUR_ID;
    let shadow_id = BUILTIN_DROP_SHADOW_ID;
    let registry = gpu_test_support::GpuRegistry::new(&[blur_id, shadow_id]);
    registry.enable(&[blur_id, shadow_id]);
    plugin_api::reset_cpu_effect_worker_stats();
    render::reset_cpu_pixel_path_counters();
    let mut source = Image {
        role: ImageRole::Color,
        width: 9,
        height: 9,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.0; 4]; 81],
    };
    let impulse = [1.2, 0.25, 0.1, 0.5];
    source.pixels[4 * 9 + 4] = impulse;
    let input = GpuFrame::upload_image(&source, 32, true).unwrap();
    let mut blur = effects::default_effect(blur_id);
    blur.amount = 2.0;
    blur.params.insert("direction".into(), 90.0);
    let (output, report) =
        gpu_effects::apply_chain_frame(&input, &[blur.clone()], true, 32, &|| false).unwrap();
    assert_eq!(report.effect_passes, 1);
    assert_eq!(report.upload_bytes, 0);
    assert_eq!(report.readback_bytes, 0);
    let image = output.readback_image().unwrap();
    for x in 0..9 {
        let weight = match x {
            3 | 5 => 0.25,
            4 => 0.5,
            _ => 0.0,
        };
        close(pixel(&image, x, 4), impulse.map(|channel| channel * weight));
    }
    close(pixel(&image, 4, 5), [0.0; 4]);
    blur.amount = 0.0;
    let (output, _) = gpu_effects::apply_chain_frame(&input, &[blur], true, 32, &|| false).unwrap();
    assert_eq!(output.readback_image().unwrap().pixels, source.pixels);

    let mut shadow = effects::default_effect(shadow_id);
    shadow.amount = 80.0;
    shadow.params.insert("distance".into(), 0.0);
    shadow.params.insert("softness".into(), 1.0);
    shadow.params.insert("red".into(), 0.5);
    shadow.params.insert("blue".into(), 1.0);
    let weight_sum = 1.0 + 2.0 * (0.60653067 + 0.13533528 + 0.011109);
    let central_alpha = 0.4 / (weight_sum * weight_sum);
    let (output, report) =
        gpu_effects::apply_chain_frame(&input, &[shadow.clone()], true, 32, &|| false).unwrap();
    assert_eq!(report.effect_passes, 2);
    assert_eq!(report.upload_bytes, 0);
    assert_eq!(report.readback_bytes, 0);
    let image = output.readback_image().unwrap();
    close(
        pixel(&image, 4, 4),
        [
            1.2 + central_alpha * 0.25,
            0.25,
            0.1 + central_alpha * 0.5,
            0.5 + central_alpha * 0.5,
        ],
    );
    let neighbor = central_alpha * 0.60653067;
    close(
        pixel(&image, 4, 5),
        [neighbor * 0.5, 0.0, neighbor, neighbor],
    );
    close(pixel(&image, 0, 4), [0.0; 4]);
    shadow.amount = 0.0;
    let (output, _) =
        gpu_effects::apply_chain_frame(&input, &[shadow], true, 32, &|| false).unwrap();
    assert_eq!(output.readback_image().unwrap().pixels, source.pixels);

    // Sample just above the top boundary. The valid neighboring row must
    // retain its fractional weight rather than being discarded.
    source.pixels[4 * 9 + 4] = [0.0; 4];
    source.pixels[4] = impulse;
    let edge_input = GpuFrame::upload_image(&source, 32, true).unwrap();
    let mut shadow = effects::default_effect(shadow_id);
    shadow.amount = 100.0;
    shadow.params.extend([
        ("direction".into(), 180.0),
        ("distance".into(), 0.25),
        ("softness".into(), 0.0),
        ("shadow_only".into(), 1.0),
    ]);
    let (output, _) =
        gpu_effects::apply_chain_frame(&edge_input, &[shadow], true, 32, &|| false).unwrap();
    let image = output.readback_image().unwrap();
    close(pixel(&image, 4, 0), [0.0, 0.0, 0.0, 0.375]);
    close(pixel(&image, 4, 1), [0.0, 0.0, 0.0, 0.125]);

    assert_eq!(plugin_api::cpu_effect_worker_stats().successful_requests, 0);
    assert_eq!(plugin_api::cpu_effect_worker_stats().successful_starts, 0);
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default()
    );
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn connected_node_chain_keeps_blur_and_shadow_over_the_composition_domain() {
    let blur_id = BUILTIN_DIRECTIONAL_BLUR_ID;
    let shadow_id = BUILTIN_DROP_SHADOW_ID;
    let registry = gpu_test_support::GpuRegistry::new(&[blur_id, shadow_id]);
    registry.enable(&[blur_id, shadow_id]);
    let mut blur = effects::default_effect(blur_id);
    blur.amount = 4.0;
    blur.params.insert("direction".into(), 90.0);
    let mut shadow = effects::default_effect(shadow_id);
    shadow.amount = 100.0;
    shadow.params.insert("direction".into(), 90.0);
    shadow.params.insert("distance".into(), 8.0);
    shadow.params.insert("softness".into(), 0.0);

    let mut doc = solid_effect_doc(blur.clone());
    doc.composition_mut().layers[0].effects.clear();
    let layer_id = doc.composition().layers[0].id.clone();
    let mut graph = node_graph::Graph::default();
    let mut source = node_graph::new_node(&graph, "source");
    source.layer = Some(layer_id);
    let mut upstream = source.id.clone();
    graph.nodes.push(source);
    for effect in [blur, shadow] {
        let mut node = node_graph::new_node(&graph, "effect");
        node.source = Some(upstream);
        node.effect = Some(effect);
        upstream = node.id.clone();
        graph.nodes.push(node);
    }
    let mut output = node_graph::new_node(&graph, "output");
    output.source = Some(upstream);
    graph.nodes.push(output);
    graph.enabled = true;
    node_graph::store(&mut doc, &graph);
    doc.validate().unwrap();

    let (full, preview) = render_full_and_preview(&doc);
    close(pixel(&full, 7, 9), [0.3, 0.1125, 0.0375, 0.375]);
    close(pixel(&full, 15, 9), [0.0, 0.0, 0.0, 0.375]);
    close(pixel(&preview, 3, 4), [0.2, 0.075, 0.025, 0.25]);
    close(pixel(&preview, 7, 4), [0.0, 0.0, 0.0, 0.25]);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn posterize_is_applied_by_timeline_and_connected_node_renderers() {
    let id = effects::POSTERIZE_ID;
    let registry = gpu_test_support::GpuRegistry::new(&[id]);
    registry.enable(&[id]);
    let mut effect = effects::default_effect(id);
    effect.params.insert("level".into(), 3.0);
    let mut doc = solid_effect_doc(effect.clone());
    let time = Time::new(0, 1).unwrap();
    let read = |doc: &Document| {
        render::at_time_gpu_cancelable(doc, time, &|| false)
            .unwrap()
            .readback_image()
            .unwrap()
    };
    let layer_result = read(&doc);
    close(pixel(&layer_result, 9, 9), [1.0, 0.5, 0.0, 1.0]);
    close(pixel(&layer_result, 7, 9), [0.0; 4]);

    let layer = &mut doc.composition_mut().layers[0];
    layer.effects.clear();
    let layer_id = layer.id.clone();
    let mut graph = node_graph::Graph::default();
    let mut source = node_graph::new_node(&graph, "source");
    source.layer = Some(layer_id);
    let source_id = source.id.clone();
    graph.nodes.push(source);
    let mut node = node_graph::new_node(&graph, "effect");
    node.source = Some(source_id);
    node.effect = Some(effect);
    let effect_id = node.id.clone();
    graph.nodes.push(node);
    let mut output = node_graph::new_node(&graph, "output");
    output.source = Some(effect_id);
    graph.nodes.push(output);
    graph.enabled = true;
    node_graph::store(&mut doc, &graph);
    doc.validate().unwrap();

    assert_eq!(read(&doc).pixels, layer_result.pixels);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn leave_color_is_applied_in_full_and_proxy_composition_rendering() {
    let id = effects::LEAVE_COLOR_ID;
    let registry = gpu_test_support::GpuRegistry::new(&[id]);
    registry.enable(&[id]);

    let mut effect = effects::default_effect(id);
    effect.params.insert("decolor".into(), 100.);
    let doc = solid_effect_doc(effect);
    let (full, proxy) = render_full_and_preview(&doc);
    let luma = 0.8 * 0.2126 + 0.3 * 0.7152 + 0.1 * 0.0722;
    close(pixel(&full, 9, 9), [luma, luma, luma, 1.]);
    close(pixel(&proxy, 4, 4), [luma, luma, luma, 1.]);
    close(pixel(&full, 7, 9), [0.; 4]);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn line_sweep_uses_layer_coordinates_in_full_and_proxy_rendering() {
    let id = effects::LINE_SWEEP_ID;
    let registry = gpu_test_support::GpuRegistry::new(&[id]);
    registry.enable(&[id]);
    let mut effect = effects::default_effect(id);
    effect
        .params
        .extend([("completion".into(), 50.0), ("slant".into(), 0.0)]);
    let (full, proxy) = render_full_and_preview(&solid_effect_doc(effect));
    close(pixel(&full, 9, 9), [0.0; 4]);
    close(pixel(&full, 10, 9), [0.8, 0.3, 0.1, 1.0]);
    close(pixel(&proxy, 4, 4), [0.0; 4]);
    close(pixel(&proxy, 5, 4), [0.8, 0.3, 0.1, 1.0]);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn checkerboard_keeps_its_tiles_inside_a_translated_layer() {
    let id = effects::CHECKERBOARD_ID;
    let registry = gpu_test_support::GpuRegistry::new(&[id]);
    registry.enable(&[id]);
    let mut effect = effects::default_effect(id);
    effect.params.insert("width".into(), 2.0);
    let time = Time::new(0, 1).unwrap();
    let image = render::at_time_gpu_cancelable(&solid_effect_doc(effect), time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    close(pixel(&image, 8, 8), [1.0; 4]);
    close(pixel(&image, 10, 8), [0.0; 4]);
    close(pixel(&image, 8, 10), [0.0; 4]);
    close(pixel(&image, 10, 10), [1.0; 4]);
    close(pixel(&image, 7, 8), [0.0; 4]);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn transform_effect_offsets_pixels_in_timeline_and_connected_node_renderers() {
    let id = effects::TRANSFORM_EFFECT_ID;
    let registry = gpu_test_support::GpuRegistry::new(&[id]);
    registry.enable(&[id]);
    let mut effect = effects::default_effect(id);
    effect.params.insert("position_x".into(), 0.75);
    let mut doc = solid_effect_doc(effect.clone());
    let (full, proxy) = render_full_and_preview(&doc);
    close(pixel(&full, 8, 9), [0.; 4]);
    close(pixel(&full, 9, 9), [0.8, 0.3, 0.1, 1.0]);
    close(pixel(&proxy, 5, 4), [0.8, 0.3, 0.1, 1.0]);

    let layer = &mut doc.composition_mut().layers[0];
    layer.effects.clear();
    let layer_id = layer.id.clone();
    // A free-standing effect node uses composition coordinates. The same
    // one-pixel offset is therefore one divided by the composition's width.
    effect.params.insert("position_x".into(), 0.5 + 1.0 / 32.0);
    let mut graph = node_graph::Graph::default();
    let mut source = node_graph::new_node(&graph, "source");
    source.layer = Some(layer_id);
    let source_id = source.id.clone();
    graph.nodes.push(source);
    let mut node = node_graph::new_node(&graph, "effect");
    node.source = Some(source_id);
    node.effect = Some(effect);
    let effect_id = node.id.clone();
    graph.nodes.push(node);
    let mut output = node_graph::new_node(&graph, "output");
    output.source = Some(effect_id);
    graph.nodes.push(output);
    graph.enabled = true;
    node_graph::store(&mut doc, &graph);
    doc.validate().unwrap();
    let (node_full, _) = render_full_and_preview(&doc);
    close(pixel(&node_full, 8, 9), [0.; 4]);
    close(pixel(&node_full, 9, 9), [0.8, 0.3, 0.1, 1.0]);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn eyedropper_fill_samples_the_translated_layer_in_full_and_proxy_rendering() {
    let id = effects::EYEDROPPER_FILL_ID;
    let registry = gpu_test_support::GpuRegistry::new(&[id]);
    registry.enable(&[id]);
    let mut effect = effects::default_effect(id);
    effect.params.insert("keep_alpha".into(), 1.0);
    let doc = solid_effect_doc(effect);
    let (full, proxy) = render_full_and_preview(&doc);
    close(pixel(&full, 9, 9), [0.8, 0.3, 0.1, 1.0]);
    close(pixel(&proxy, 4, 4), [0.8, 0.3, 0.1, 1.0]);
    close(pixel(&full, 7, 9), [0.; 4]);
    close(pixel(&proxy, 3, 4), [0.; 4]);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn source_composite_recovers_original_pixels_in_timeline_and_node_chains() {
    let ids = [effects::SHIFT_CHANNELS_ID, effects::SOURCE_COMPOSITE_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let mut shift = effects::default_effect(ids[0]);
    shift.params.insert("red_from".into(), 3.0);
    shift.params.insert("blue_from".into(), 1.0);
    let mut composite = effects::default_effect(ids[1]);
    composite.params.insert("opacity".into(), 25.0);
    let mut doc = solid_effect_doc(shift.clone());
    let (_, shifted) = render_full_and_preview(&doc);
    close(pixel(&shifted, 4, 4), [0.1, 0.3, 0.8, 1.0]);

    doc.composition_mut().layers[0]
        .effects
        .push(composite.clone());
    let (timeline, timeline_proxy) = render_full_and_preview(&doc);
    close(pixel(&timeline, 9, 9), [0.275, 0.3, 0.625, 1.0]);
    close(pixel(&timeline_proxy, 4, 4), [0.275, 0.3, 0.625, 1.0]);
    close(pixel(&timeline, 7, 9), [0.0; 4]);

    let layer = &mut doc.composition_mut().layers[0];
    layer.effects.clear();
    let mut graph = node_graph::Graph::default();
    let mut source = node_graph::new_node(&graph, "source");
    source.layer = Some(layer.id.clone());
    let mut previous = source.id.clone();
    graph.nodes.push(source);
    for effect in [shift, composite] {
        let mut node = node_graph::new_node(&graph, "effect");
        node.source = Some(previous);
        node.effect = Some(effect);
        previous = node.id.clone();
        graph.nodes.push(node);
    }
    let mut output = node_graph::new_node(&graph, "output");
    output.source = Some(previous);
    graph.nodes.push(output);
    graph.enabled = true;
    node_graph::store(&mut doc, &graph);
    doc.validate().unwrap();
    let (node, node_proxy) = render_full_and_preview(&doc);
    assert_eq!(node.pixels, timeline.pixels);
    assert_eq!(node_proxy.pixels, timeline_proxy.pixels);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn automatic_color_uses_immediately_preceding_gpu_effect_input_and_refreshes_bins() {
    let ids = [
        effects::SHIFT_CHANNELS_ID,
        effects::AUTO_LEVELS_ID,
        effects::EQUALIZE_ID,
    ];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let t = Time::new(0, 1).unwrap();
    let image = Image {
        width: 3,
        height: 1,
        time: t,
        role: ImageRole::Color,
        pixels: vec![
            [0.2, 0.4, 0.8, 1.0],
            [0.4, 0.2, 0.6, 1.0],
            [0.6, 0.8, 0.2, 1.0],
        ],
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut shift = effects::default_effect(ids[0]);
    shift.params.insert("red_from".into(), 9.0);
    let levels = effects::default_effect(ids[1]);
    let equalize = effects::default_effect(ids[2]);
    let (direct, report) = gpu_effects::apply_chain_frame(
        &input,
        &[shift.clone(), levels.clone(), equalize.clone()],
        true,
        32,
        &|| false,
    )
    .unwrap();
    assert_eq!(
        (
            report.effect_passes,
            report.upload_bytes,
            report.readback_bytes
        ),
        (7, 0, 0)
    );
    let staged = [shift, levels, equalize]
        .into_iter()
        .fold(input, |source, effect| {
            gpu_effects::apply_chain_frame(&source, &[effect], true, 32, &|| false)
                .unwrap()
                .0
        });
    let direct = direct.readback_image().unwrap();
    let staged = staged.readback_image().unwrap();
    assert_eq!(direct.pixels, staged.pixels);
    for pixel in direct.pixels {
        assert_eq!(pixel[0], 1.0);
    }
}
