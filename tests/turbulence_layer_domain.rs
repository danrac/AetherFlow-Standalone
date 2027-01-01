use aetherflow_headless::{
    document::{Effect, Mask, Shape, Time},
    effects, gpu_effects,
    gpu_frame::GpuFrame,
    render::{Image, ImageRole},
};
use std::sync::Mutex;

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

const TURBULENCE_PACKAGE: &str = "com.aetherflow.builtin.turbulence-noise";
const LEVELS_PACKAGE: &str = "studio.aetherflow.levels";
static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());

fn hash(ix: i64, iy: i64, seed: u64) -> f64 {
    let mut value = (ix as u64).wrapping_mul(0x9e3779b97f4a7c15)
        ^ (iy as u64).wrapping_mul(0xbf58476d1ce4e5b9)
        ^ seed;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((value ^ (value >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
}

fn noise(x: f64, y: f64, seed: u64) -> f64 {
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let fx = x - ix as f64;
    let fy = y - iy as f64;
    let smooth = |v: f64| v * v * (3.0 - 2.0 * v);
    let sx = smooth(fx);
    let sy = smooth(fy);
    let top = hash(ix, iy, seed) * (1.0 - sx) + hash(ix + 1, iy, seed) * sx;
    let bottom = hash(ix, iy + 1, seed) * (1.0 - sx) + hash(ix + 1, iy + 1, seed) * sx;
    top * (1.0 - sy) + bottom * sy
}

fn fbm(x: f64, y: f64, seed: u64, octaves: usize, lacunarity: f64, persistence: f64) -> f64 {
    let (mut frequency, mut amplitude) = (1.0, 1.0);
    let (mut sum, mut total) = (0.0, 0.0);
    for octave in 0..octaves {
        sum += noise(
            x * frequency,
            y * frequency,
            seed.wrapping_add(octave as u64),
        ) * amplitude;
        total += amplitude;
        frequency *= lacunarity;
        amplitude *= persistence;
    }
    sum / total
}

// Independent transform math: local composition = parent * child, then invert.
// Coefficients are [a,b,c,d,tx,ty], mapping [x,y] to [a*x+c*y+tx,b*x+d*y+ty].
fn local_matrix(position: [f64; 2], rotation: f64, scale: [f64; 2], anchor: [f64; 2]) -> [f64; 6] {
    let (s, c) = rotation.to_radians().sin_cos();
    let a = c * scale[0];
    let b = s * scale[0];
    let cc = -s * scale[1];
    let d = c * scale[1];
    [
        a,
        b,
        cc,
        d,
        position[0] - a * anchor[0] - cc * anchor[1],
        position[1] - b * anchor[0] - d * anchor[1],
    ]
}

fn multiply(lhs: [f64; 6], rhs: [f64; 6]) -> [f64; 6] {
    [
        lhs[0] * rhs[0] + lhs[2] * rhs[1],
        lhs[1] * rhs[0] + lhs[3] * rhs[1],
        lhs[0] * rhs[2] + lhs[2] * rhs[3],
        lhs[1] * rhs[2] + lhs[3] * rhs[3],
        lhs[0] * rhs[4] + lhs[2] * rhs[5] + lhs[4],
        lhs[1] * rhs[4] + lhs[3] * rhs[5] + lhs[5],
    ]
}

fn inverse(m: [f64; 6]) -> [f64; 6] {
    let determinant = m[0] * m[3] - m[1] * m[2];
    assert!(determinant.is_finite() && determinant.abs() > 1e-12);
    let a = m[3] / determinant;
    let b = -m[1] / determinant;
    let c = -m[2] / determinant;
    let d = m[0] / determinant;
    [a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])]
}

fn domain_for_target(
    world_inverse: [f64; 6],
    spacing: [f64; 2],
    extent: [f64; 2],
) -> gpu_effects::TurbulenceDomain {
    // Odd preview extents partition the full authored canvas; use exact
    // authored-per-target-pixel spacing and bake the sample center into tx/ty.
    let [sx, sy] = spacing;
    gpu_effects::TurbulenceDomain {
        local_from_target: [
            world_inverse[0] * sx,
            world_inverse[1] * sx,
            world_inverse[2] * sy,
            world_inverse[3] * sy,
            world_inverse[4] + 0.5 * (world_inverse[0] * sx + world_inverse[2] * sy) - 0.5,
            world_inverse[5] + 0.5 * (world_inverse[1] * sx + world_inverse[3] * sy) - 0.5,
        ],
        local_extent: extent,
    }
}

fn fixture(width: u32, height: u32, time: Time) -> Image {
    let pixels = (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                let alpha = [0.0_f32, 0.2, 0.55, 1.0][((x + 3 * y) % 4) as usize];
                let rgb = [0.17 + x as f32 * 0.0007, 0.23 + y as f32 * 0.0011, 0.31];
                [rgb[0] * alpha, rgb[1] * alpha, rgb[2] * alpha, alpha]
            })
        })
        .collect();
    Image {
        role: ImageRole::Color,
        width,
        height,
        pixels,
        time,
    }
}

fn uniform_fixture(width: u32, height: u32, time: Time) -> Image {
    Image {
        role: ImageRole::Color,
        width,
        height,
        pixels: vec![[0.12, 0.18, 0.24, 0.6]; (width * height) as usize],
        time,
    }
}

fn turbulence() -> Effect {
    let mut effect = effects::default_effect("turbulence_noise");
    effect.amount = 0.63;
    effect.params.insert("scale".into(), 13.25);
    effect.params.insert("offset_x".into(), 1.75);
    effect.params.insert("offset_y".into(), -0.625);
    effect.params.insert("rotation".into(), 23.0);
    effect.params.insert("speed".into(), 0.37);
    effect.params.insert("phase".into(), 0.19);
    effect.params.insert("seed".into(), 37.0);
    effect.params.insert("octaves".into(), 4.0);
    effect.params.insert("lacunarity".into(), 2.0);
    effect.params.insert("persistence".into(), 0.5);
    effect
}

fn expected(
    image: &Image,
    effect: &Effect,
    domain: &gpu_effects::TurbulenceDomain,
) -> Vec<[f32; 4]> {
    let scale = effects::parameter(effect, "scale");
    let (sin, cos) = effects::parameter(effect, "rotation")
        .to_radians()
        .sin_cos();
    let cx = domain.local_extent[0] * 0.5;
    let cy = domain.local_extent[1] * 0.5;
    let phase = image.time.seconds() * effects::parameter(effect, "speed")
        + effects::parameter(effect, "phase");
    let seed = effects::parameter(effect, "seed") as u64;
    image
        .pixels
        .iter()
        .enumerate()
        .map(|(index, source)| {
            let x = (index % image.width as usize) as f64;
            let y = (index / image.width as usize) as f64;
            let m = domain.local_from_target;
            let lx = m[0] * x + m[2] * y + m[4];
            let ly = m[1] * x + m[3] * y + m[5];
            let dx = lx - cx;
            let dy = ly - cy;
            let nx =
                (cos * dx - sin * dy + cx + effects::parameter(effect, "offset_x")) / scale + phase;
            let ny = (sin * dx + cos * dy + cy + effects::parameter(effect, "offset_y")) / scale;
            let generated = fbm(nx, ny, seed, 4, 2.0, 0.5) as f32;
            let mut out = *source;
            for channel in 0..3 {
                out[channel] = source[channel] * (1.0 - effect.amount as f32)
                    + generated * source[3] * effect.amount as f32;
            }
            out
        })
        .collect()
}

fn assert_close(actual: &[[f32; 4]], expected: &[[f32; 4]], label: &str) {
    assert_eq!(actual.len(), expected.len());
    for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
        for c in 0..4 {
            assert!(a[c].is_finite(), "{label}: nonfinite {i}:{c}");
            assert!(
                (a[c] - e[c]).abs() <= 2e-6,
                "{label}: {i}:{c} {} != {}",
                a[c],
                e[c]
            );
        }
    }
}

#[test]
#[ignore = "requires native GPU; executor runs this bounded domain oracle"]
fn explicit_layer_domain_matches_independent_f64_oracle_at_odd_preview_sizes() {
    let _guard = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let registry = gpu_test_support::GpuRegistry::new(&[TURBULENCE_PACKAGE]);
    registry.enable(&[TURBULENCE_PACKAGE]);
    assert!((fbm(0.123, 1.75, 37, 4, 2.0, 0.5) - 0.525_753_978_150_473_8).abs() < 1e-15);
    let time = Time::new(7, 24).unwrap();
    let effect = turbulence();
    let extent = [65.0, 37.0];
    let parent = local_matrix([21.25, 12.75], -11.0, [1.2, 0.85], [5.0, 3.0]);
    let child = local_matrix([7.5, 4.25], 31.0, [0.9, 1.15], [13.0, 9.0]);
    let world_inverse = inverse(multiply(parent, child));

    for (q, width, height) in [(1, 65, 37), (2, 33, 19), (4, 17, 10)] {
        let image = fixture(width, height, time);
        let domain = domain_for_target(
            world_inverse,
            [65.0 / width as f64, 37.0 / height as f64],
            extent,
        );
        let expected = expected(&image, &effect, &domain);
        let frame = GpuFrame::upload_image(&image, 32, false).unwrap();
        let (result, report) = gpu_effects::apply_chain_frame_with_turbulence_domain(
            &frame,
            std::slice::from_ref(&effect),
            false,
            32,
            Some(&domain),
            &|| false,
        )
        .unwrap();
        assert_eq!((result.width(), result.height()), (width, height));
        assert!(report.effect_passes > 0);
        let output = result.readback_image().unwrap();
        assert_close(&output.pixels, &expected, &format!("q={q}"));
        assert!(
            output.pixels.iter().any(|p| p[3] == 0.0),
            "alpha-zero samples remain zero-alpha"
        );
    }
    registry.disable();
}

#[test]
#[ignore = "requires native GPU; executor runs this bounded domain oracle"]
fn translation_and_rotation_phase_are_independently_observable() {
    let _guard = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let registry = gpu_test_support::GpuRegistry::new(&[TURBULENCE_PACKAGE]);
    registry.enable(&[TURBULENCE_PACKAGE]);
    let time = Time::new(1, 2).unwrap();
    let image = uniform_fixture(64, 36, time);
    let mut no_speed = turbulence();
    no_speed.params.insert("speed".into(), 0.0);
    let first = gpu_effects::TurbulenceDomain {
        local_from_target: [1., 0., 0., 1., 0., 0.],
        local_extent: [64., 36.],
    };
    let translated = gpu_effects::TurbulenceDomain {
        local_from_target: [1., 0., 0., 1., -5., 0.],
        local_extent: [64., 36.],
    };
    let render = |domain: &gpu_effects::TurbulenceDomain, effect: &Effect| {
        let input = GpuFrame::upload_image(&image, 32, false).unwrap();
        let (output, report) = gpu_effects::apply_chain_frame_with_turbulence_domain(
            &input,
            std::slice::from_ref(effect),
            false,
            32,
            Some(domain),
            &|| false,
        )
        .unwrap();
        assert!(report.effect_passes > 0);
        output.readback_image().unwrap()
    };
    let a = render(&first, &no_speed);
    let b = render(&translated, &no_speed);
    for y in 0..36 {
        for x in 0..59 {
            let p = (y * 64 + x) as usize;
            let shifted = (y * 64 + x + 5) as usize;
            for c in 0..4 {
                assert!(
                    (a.pixels[p][c] - b.pixels[shifted][c]).abs() <= 2e-6,
                    "integer translation mismatch at ({x},{y}) channel {c}"
                );
            }
        }
    }
    let phase_zero = render(&first, &no_speed);
    let mut animated = no_speed.clone();
    animated.animation.insert(
        "speed".into(),
        aetherflow_headless::document::Track {
            property: "speed".into(),
            interpolation: "linear".into(),
            keys: vec![
                aetherflow_headless::document::Key {
                    time: Time::new(0, 1).unwrap(),
                    value: 0.1.into(),
                    tangents: None,
                },
                aetherflow_headless::document::Key {
                    time: Time::new(1, 1).unwrap(),
                    value: 0.9.into(),
                    tangents: None,
                },
            ],
        },
    );
    let evaluated = effects::animated(&animated, time);
    let phase_later = render(&first, &animated);
    assert!(
        phase_zero
            .pixels
            .iter()
            .zip(&phase_later.pixels)
            .any(|(a, b)| (a[0] - b[0]).abs() > 1e-4),
        "nonzero render_time/speed changes field"
    );
    assert_close(
        &phase_later.pixels,
        &expected(&image, &evaluated, &first),
        "animated phase",
    );
    registry.disable();
}

#[test]
#[ignore = "requires native GPU; executor runs this bounded domain oracle"]
fn invalid_domains_refuse_before_dispatch_and_none_path_stays_byte_identical() {
    let _guard = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let registry = gpu_test_support::GpuRegistry::new(&[TURBULENCE_PACKAGE, LEVELS_PACKAGE]);
    registry.enable(&[TURBULENCE_PACKAGE, LEVELS_PACKAGE]);
    let image = fixture(31, 17, Time::new(1, 3).unwrap());
    let frame = GpuFrame::upload_image(&image, 32, false).unwrap();
    let effect = turbulence();
    for invalid in [
        gpu_effects::TurbulenceDomain {
            local_from_target: [1., 0., 0., 1., f64::NAN, 0.],
            local_extent: [31., 17.],
        },
        gpu_effects::TurbulenceDomain {
            local_from_target: [1., 2., 2., 4., 0., 0.],
            local_extent: [31., 17.],
        },
        gpu_effects::TurbulenceDomain {
            local_from_target: [1., 0., 0., 1., 0., 0.],
            local_extent: [0., 17.],
        },
    ] {
        gpu_effects::clear_reports();
        let error = match gpu_effects::apply_chain_frame_with_turbulence_domain(
            &frame,
            std::slice::from_ref(&effect),
            false,
            32,
            Some(&invalid),
            &|| false,
        ) {
            Ok(_) => panic!("invalid domain unexpectedly dispatched"),
            Err(error) => error,
        };
        assert_eq!(error.code, "INVALID_VALUE");
        assert!(
            gpu_effects::take_reports().is_empty(),
            "invalid domain must refuse before dispatch"
        );
    }
    let (legacy, report) = gpu_effects::apply_chain_frame_with_turbulence_domain(
        &frame,
        std::slice::from_ref(&effect),
        false,
        32,
        None,
        &|| false,
    )
    .unwrap();
    assert!(report.effect_passes > 0);
    let output = legacy.readback_image().unwrap();
    let (legacy_again, _) =
        gpu_effects::apply_chain_frame(&frame, std::slice::from_ref(&effect), false, 32, &|| false)
            .unwrap();
    assert_eq!(
        output.pixels,
        legacy_again.readback_image().unwrap().pixels,
        "None-domain wrapper retains pre-change coordinates"
    );
    let mut levels = effects::default_effect("studio.aetherflow.levels");
    levels.params.insert("rgbOutputWhite".into(), 0.88);
    let identity_domain = gpu_effects::TurbulenceDomain {
        local_from_target: [1.0, 0.0, 0.0, 1.0, 2.5, -1.25],
        local_extent: [31.0, 17.0],
    };
    let plain_effect = gpu_effects::apply_chain_frame_with_turbulence_domain(
        &frame,
        std::slice::from_ref(&levels),
        false,
        32,
        None,
        &|| false,
    )
    .unwrap()
    .0;
    let explicit_domain = gpu_effects::apply_chain_frame_with_turbulence_domain(
        &frame,
        std::slice::from_ref(&levels),
        false,
        32,
        Some(&identity_domain),
        &|| false,
    )
    .unwrap()
    .0;
    assert_eq!(
        plain_effect.readback_image().unwrap().pixels,
        explicit_domain.readback_image().unwrap().pixels,
        "non-Turbulence effects do not consume the optional domain"
    );
    registry.disable();
}

fn graph_fixture(merge_then_effect: bool) -> aetherflow_headless::document::Document {
    use aetherflow_headless::{editor, node_graph as graph};

    let mut doc = editor::blank();
    {
        let composition = doc.composition_mut();
        composition.width = 65;
        composition.height = 37;
        let layer = &mut composition.layers[0];
        layer.source = None;
        layer.kind = "solid".into();
        layer.size = [65.0, 37.0];
        layer.position = [0.0, 0.0];
        layer.transform.rotation = 19.0;
        layer.transform.scale = [1.1, 0.9];
        layer.transform.anchor = [17.0, 8.0];
        layer.opacity = 0.77;
        layer.color_linear = [0.26, 0.41, 0.62, 0.83];
        layer.tracks.clear();
        layer.effects.clear();
    }
    let layer_id = doc.composition().layers[0].id.clone();
    let mut levels = effects::default_effect("studio.aetherflow.levels");
    levels.params.insert("rgbOutputWhite".into(), 0.88);
    let noise = turbulence();

    let mut graph_value = graph::Graph::default();
    let mut object_input = graph::new_node(&graph_value, "layer_input");
    object_input.layer = Some(layer_id.clone());
    let input_id = object_input.id.clone();
    graph_value.nodes.push(object_input);

    let mut levels_node = graph::new_node(&graph_value, "effect");
    levels_node.source = Some(input_id);
    levels_node.effect = Some(levels);
    let levels_id = levels_node.id.clone();
    graph_value.nodes.push(levels_node);

    let mut turbulence_node = graph::new_node(&graph_value, "effect");
    turbulence_node.source = Some(levels_id);
    turbulence_node.effect = Some(noise.clone());
    let turbulence_id = turbulence_node.id.clone();
    graph_value.nodes.push(turbulence_node);

    let mut stack = graph::new_node(&graph_value, "composition_stack");
    let stack_id = stack.id.clone();
    stack.layer_inputs.push(graph::LayerInputBinding {
        layer_id: layer_id.clone(),
        node_id: turbulence_id,
    });
    graph_value.nodes.push(stack);

    let mut final_source = stack_id;
    if merge_then_effect {
        let backdrop_id = {
            let composition = doc.composition_mut();
            let mut backdrop = composition.layers[0].clone();
            backdrop.id = "layer-domain-backdrop".into();
            backdrop.name = "Backdrop".into();
            backdrop.source = None;
            backdrop.position = [0.0, 0.0];
            backdrop.transform = Default::default();
            backdrop.color_linear = [0.08, 0.15, 0.21, 1.0];
            backdrop.opacity = 1.0;
            backdrop.effects.clear();
            composition.layer_order.push(backdrop.id.clone());
            composition.layers.push(backdrop);
            composition.layers.last().unwrap().id.clone()
        };
        let mut source = graph::new_node(&graph_value, "source");
        source.layer = Some(backdrop_id);
        let source_id = source.id.clone();
        graph_value.nodes.push(source);

        let mut composite = graph::new_node(&graph_value, "composite");
        composite.source = Some(final_source);
        composite.secondary = Some(source_id);
        composite.mode = "normal".into();
        let composite_id = composite.id.clone();
        graph_value.nodes.push(composite);

        let mut after_merge = graph::new_node(&graph_value, "effect");
        after_merge.source = Some(composite_id);
        after_merge.effect = Some(noise);
        final_source = after_merge.id.clone();
        graph_value.nodes.push(after_merge);
    }
    let mut output = graph::new_node(&graph_value, "output");
    output.source = Some(final_source);
    graph_value.nodes.push(output);
    graph_value.enabled = true;
    editor::feature(&mut doc, "transform-2d.v1");
    editor::feature(&mut doc, "color-effects.v1");
    editor::feature(&mut doc, "image-effects.v1");
    graph::store(&mut doc, &graph_value);
    doc.validate().unwrap();
    doc
}

#[test]
#[ignore = "requires native GPU; executor runs this bounded graph-domain regression"]
fn graph_effect_nodes_keep_layer_domain_and_merge_drops_it() {
    use aetherflow_headless::{document::Time, render};

    let _guard = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let registry = gpu_test_support::GpuRegistry::new(&[TURBULENCE_PACKAGE, LEVELS_PACKAGE]);
    registry.enable(&[TURBULENCE_PACKAGE, LEVELS_PACKAGE]);
    let time = Time::new(7, 24).unwrap();

    // The graph's LayerInput -> Levels -> Turbulence chain should render the
    // same pixels as the same effect stack on the canonical layer route.
    let graph_doc = graph_fixture(false);
    let canonical_doc = {
        let mut doc = graph_doc.clone();
        doc.extensions.remove(aetherflow_headless::node_graph::EXT);
        doc.composition_mut().layers[0].effects = vec![
            effects::default_effect("studio.aetherflow.levels"),
            turbulence(),
        ];
        doc.composition_mut().layers[0].effects[0]
            .params
            .insert("rgbOutputWhite".into(), 0.88);
        doc.validate().unwrap();
        doc
    };
    let graph_pixels = render::at_time_gpu_cancelable(&graph_doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels;
    let canonical_pixels = render::at_time_gpu_cancelable(&canonical_doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels;
    assert_close(
        &graph_pixels,
        &canonical_pixels,
        "LayerInput -> Levels -> Turbulence",
    );

    // A composite materializes an Image and drops layer-local provenance. A
    // post-merge Turbulence must match applying the unchanged no-domain route
    // to the exact pre-effect merged frame.
    let merged = graph_fixture(true);
    let mut merged_without_post_effect = merged.clone();
    let graph_value = aetherflow_headless::node_graph::get_for_composition(
        &merged_without_post_effect,
        &merged_without_post_effect.composition().id,
    )
    .unwrap();
    let post_node = graph_value
        .nodes
        .iter()
        .find(|node| {
            node.kind == "effect"
                && node
                    .effect
                    .as_ref()
                    .is_some_and(|e| e.kind == "turbulence_noise")
                && node
                    .source
                    .as_ref()
                    .and_then(|id| graph_value.nodes.iter().find(|n| &n.id == id))
                    .is_some_and(|source| source.kind == "composite")
        })
        .unwrap();
    let composite_id = post_node.source.clone().unwrap();
    let post_effect_id = post_node.id.clone();
    // Replace Output's source with the composite input so only the post-merge
    // effect is omitted; all preceding graph operations remain identical.
    let output_id = graph_value
        .nodes
        .iter()
        .find(|node| node.kind == "output")
        .unwrap()
        .id
        .clone();
    let mut graph_value = graph_value;
    graph_value
        .nodes
        .iter_mut()
        .find(|node| node.id == output_id)
        .unwrap()
        .source = Some(composite_id);
    graph_value.nodes.retain(|node| node.id != post_effect_id);
    aetherflow_headless::node_graph::store(&mut merged_without_post_effect, &graph_value);
    let pre_effect =
        render::at_time_gpu_cancelable(&merged_without_post_effect, time, &|| false).unwrap();
    let merged_frame = render::at_time_gpu_cancelable(&merged, time, &|| false).unwrap();
    let expected_gpu = gpu_effects::apply_chain_frame_with_turbulence_domain(
        &pre_effect,
        &[turbulence()],
        false,
        32,
        None,
        &|| false,
    )
    .unwrap()
    .0;
    let expected_pixels = expected_gpu.readback_image().unwrap().pixels;
    let actual_pixels = merged_frame.readback_image().unwrap().pixels;
    assert_close(
        &actual_pixels,
        &expected_pixels,
        "Turbulence after graph merge uses canvas domain",
    );
    registry.disable();
}

#[test]
#[ignore = "requires native GPU; executor runs this bounded render-path oracle"]
fn canonical_layer_transform_and_render_time_match_independent_domain() {
    use aetherflow_headless::{editor, render};

    let _guard = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let registry = gpu_test_support::GpuRegistry::new(&[TURBULENCE_PACKAGE]);
    registry.enable(&[TURBULENCE_PACKAGE]);
    let requested = Time::new(3, 4).unwrap();
    let layer_time = Time::new(1, 2).unwrap();
    let (position, rotation, scale, anchor) = ([23.25, 7.5], 17.0, [0.95, 1.1], [16.0, 12.0]);

    let mut doc = editor::blank();
    {
        let composition = doc.composition_mut();
        composition.width = 65;
        composition.height = 37;
        composition.layers.truncate(1);
        composition.layer_order.truncate(1);
        let layer = &mut composition.layers[0];
        layer.visible = true;
        layer.source = None;
        layer.kind = "solid".into();
        layer.size = [65.0, 37.0];
        layer.position = position;
        layer.transform.rotation = rotation;
        layer.transform.scale = scale;
        layer.transform.anchor = anchor;
        layer.color_linear = [0.27, 0.43, 0.64, 0.91];
        layer.opacity = 1.0;
        layer.render_time = Some(layer_time);
        layer.masks = vec![Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "rectangle".into(),
                points: vec![[5.0, 3.0], [61.0, 34.0]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        }];
        let mut effect = turbulence();
        effect.animation.insert(
            "speed".into(),
            aetherflow_headless::document::Track {
                property: "speed".into(),
                interpolation: "linear".into(),
                keys: vec![
                    aetherflow_headless::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: 0.1.into(),
                        tangents: None,
                    },
                    aetherflow_headless::document::Key {
                        time: Time::new(1, 1).unwrap(),
                        value: 0.9.into(),
                        tangents: None,
                    },
                ],
            },
        );
        layer.effects = vec![effect];
    }
    editor::feature(&mut doc, "shape-masks.v1");
    editor::feature(&mut doc, "transform-2d.v1");
    editor::feature(&mut doc, "color-effects.v1");
    editor::feature(&mut doc, "image-effects.v1");
    doc.validate().unwrap();

    let effect = effects::animated(&doc.composition().layers[0].effects[0], layer_time);
    let world_inverse = inverse(local_matrix(position, rotation, scale, anchor));
    let source_doc = {
        let mut source = doc.clone();
        source.composition_mut().layers[0].effects.clear();
        source
    };
    for q in [1, 2, 4] {
        let source = render::at_time_gpu_preview_cancelable(&source_doc, requested, q, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        let actual = render::at_time_gpu_preview_cancelable(&doc, requested, q, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        let target = render::RenderTarget::for_composition(doc.composition(), q).unwrap();
        let domain = domain_for_target(world_inverse, target.authored_per_pixel(), [65.0, 37.0]);
        let mut source_at_effect_time = source;
        source_at_effect_time.time = layer_time;
        assert_close(
            &actual.pixels,
            &expected(&source_at_effect_time, &effect, &domain),
            &format!("canonical transformed layer q={q}, layer render_time={layer_time:?}"),
        );
    }

    // Exercise the production parenting::world path with an actual null
    // parent. Expected coordinates use only test-owned parent*child matrix
    // multiplication and inversion; no production domain builder is called.
    let mut parented_doc = doc.clone();
    let child_id = parented_doc.composition().layers[0].id.clone();
    let parent_id = "domain-oracle-null-parent".to_owned();
    let parent_values = ([8.25, 5.5], -13.0, [1.17, 0.82], [4.0, 6.0]);
    let mut null_parent = parented_doc.composition().layers[0].clone();
    null_parent.id = parent_id.clone();
    null_parent.name = "Nonrendering domain oracle parent".into();
    null_parent.kind = "null".into();
    null_parent.source = None;
    null_parent.visible = true;
    null_parent.position = parent_values.0;
    null_parent.transform.rotation = parent_values.1;
    null_parent.transform.scale = parent_values.2;
    null_parent.transform.anchor = parent_values.3;
    null_parent.color_linear = [0.0; 4];
    null_parent.opacity = 1.0;
    null_parent.effects.clear();
    null_parent.masks.clear();
    null_parent.tracks.clear();
    null_parent.render_time = None;
    {
        let composition = parented_doc.composition_mut();
        composition.layer_order.push(parent_id.clone());
        composition.layers.push(null_parent);
    }
    let link = aetherflow_headless::parenting::Link {
        parent: Some(parent_id),
        offset: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    };
    parented_doc
        .extensions
        .entry(aetherflow_headless::parenting::EXT.into())
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .unwrap()
        .insert(child_id, serde_json::to_value(link).unwrap());
    editor::feature(&mut parented_doc, "null-items.v1");
    editor::feature(&mut parented_doc, "layer-parenting.v1");
    parented_doc.validate().unwrap();

    let child_matrix = local_matrix(position, rotation, scale, anchor);
    let parent_matrix = local_matrix(
        parent_values.0,
        parent_values.1,
        parent_values.2,
        parent_values.3,
    );
    let parented_inverse = inverse(multiply(parent_matrix, child_matrix));
    let parented_source_doc = {
        let mut source = parented_doc.clone();
        source.composition_mut().layers[0].effects.clear();
        source
    };
    let q = 2;
    let source =
        render::at_time_gpu_preview_cancelable(&parented_source_doc, requested, q, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
    let actual = render::at_time_gpu_preview_cancelable(&parented_doc, requested, q, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    let target = render::RenderTarget::for_composition(parented_doc.composition(), q).unwrap();
    let domain = domain_for_target(parented_inverse, target.authored_per_pixel(), [65.0, 37.0]);
    let mut source_at_effect_time = source;
    source_at_effect_time.time = layer_time;
    assert_close(
        &actual.pixels,
        &expected(&source_at_effect_time, &effect, &domain),
        "canonical layer with null parent: independent parent*child affine",
    );
    registry.disable();
}

#[test]
#[ignore = "requires native GPU; executor runs this bounded nested-composition check"]
fn nested_composition_layer_domain_matches_direct_child_render() {
    use aetherflow_headless::{editor, render, session::Command};

    let _guard = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let registry = gpu_test_support::GpuRegistry::new(&[TURBULENCE_PACKAGE]);
    registry.enable(&[TURBULENCE_PACKAGE]);
    let mut doc = editor::blank();
    {
        let parent = doc.composition_mut();
        parent.width = 65;
        parent.height = 37;
        parent.layers.truncate(1);
        parent.layer_order.truncate(1);
        parent.layers[0].visible = false;
    }
    let mut child = doc.composition().clone();
    child.id = "domain-nested-child".into();
    child.name = "Domain nested child".into();
    child.width = 65;
    child.height = 37;
    child.layer_order = vec!["domain-nested-layer".into()];
    child.layers.truncate(1);
    let layer = &mut child.layers[0];
    layer.id = "domain-nested-layer".into();
    layer.visible = true;
    layer.source = None;
    layer.kind = "solid".into();
    layer.size = [65.0, 37.0];
    layer.position = [0.0, 0.0];
    layer.transform.rotation = -17.0;
    layer.transform.scale = [1.25, 0.8];
    layer.transform.anchor = [21.0, 11.0];
    layer.color_linear = [0.21, 0.37, 0.52, 0.91];
    layer.opacity = 1.0;
    layer.effects = vec![turbulence()];
    doc.compositions.push(child.clone());
    editor::feature(&mut doc, "transform-2d.v1");
    editor::feature(&mut doc, "color-effects.v1");
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "composition-instances.v1");
    let (_, Command::ReplaceDocument { document }) =
        editor::instance_at(&doc, &child.id, 0).unwrap()
    else {
        unreachable!()
    };
    doc = document;
    doc.validate().unwrap();

    let child_time = Time::new(7, 24).unwrap();
    let mut child_doc = doc.clone();
    child_doc.active_composition = Some(child.id.clone());
    let child_pixels = render::at_time_gpu_cancelable(&child_doc, child_time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels;
    let parent_pixels = render::at_time_gpu_cancelable(&doc, child_time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels;
    assert_close(
        &parent_pixels,
        &child_pixels,
        "nested source layer local domain",
    );
    registry.disable();
}

#[test]
#[ignore = "requires native GPU; executor runs mapped 8/16-bpc precision gates"]
fn mapped_fullwide_domain_matches_existing_8_and_16_bpc_precision_oracle() {
    use aetherflow_headless::{editor, precision};

    let _guard = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let registry = gpu_test_support::GpuRegistry::new(&[TURBULENCE_PACKAGE]);
    registry.enable(&[TURBULENCE_PACKAGE]);
    let time = Time::new(7, 24).unwrap();
    let effect = turbulence();
    let extent = [65.0, 37.0];
    let parent = local_matrix([21.25, 12.75], -11.0, [1.2, 0.85], [5.0, 3.0]);
    let child = local_matrix([7.5, 4.25], 31.0, [0.9, 1.15], [13.0, 9.0]);
    let world_inverse = inverse(multiply(parent, child));
    const WIDTH: u32 = 17;
    const HEIGHT: u32 = 10;
    let domain = domain_for_target(
        world_inverse,
        [65.0 / WIDTH as f64, 37.0 / HEIGHT as f64],
        extent,
    );

    for depth in [8_u32, 16] {
        let uploaded =
            GpuFrame::upload_image(&fixture(WIDTH, HEIGHT, time), depth as u8, false).unwrap();
        // Use the actual uploaded/resolved source pixels, as the established
        // precision oracle does; the independent field math remains f64.
        let source = uploaded.readback_image().unwrap();
        let mut expected_pixels = expected(&source, &effect, &domain);
        let mut oracle_doc = editor::blank();
        precision::set(&mut oracle_doc, depth).unwrap();
        for pixel in &mut expected_pixels {
            precision::pixel(&oracle_doc, pixel);
        }

        let (result, report) = gpu_effects::apply_chain_frame_with_turbulence_domain(
            &uploaded,
            std::slice::from_ref(&effect),
            false,
            depth,
            Some(&domain),
            &|| false,
        )
        .unwrap();
        assert_eq!(report.effect_passes, 1, "depth={depth}");
        assert_eq!(report.precision_passes, 1, "depth={depth}");
        assert_eq!(report.routes, vec!["fullwide_turbulence"]);
        let actual = result.readback_image().unwrap().pixels;
        assert_eq!(actual.len(), expected_pixels.len());
        let mismatches = actual
            .iter()
            .flatten()
            .zip(expected_pixels.iter().flatten())
            .filter(|(got, want)| got.to_bits() != want.to_bits())
            .count();
        assert_eq!(
            mismatches, 0,
            "depth={depth}: existing quantized precision rule"
        );
        for (index, (got, want)) in actual.iter().zip(&expected_pixels).enumerate() {
            assert!(
                got.iter().all(|value| value.is_finite()),
                "depth={depth}, pixel={index}"
            );
            assert_eq!(
                got[3].to_bits(),
                want[3].to_bits(),
                "depth={depth}, alpha pixel={index}"
            );
        }
    }
    registry.disable();
}

#[test]
fn all_turbulence_layer_domain_documents_validate_without_gpu() {
    use aetherflow_headless::{document::Document, editor, session::Command};

    // These graph fixtures are the exact builders consumed by the ignored
    // graph selector; each builder also validates before returning.
    graph_fixture(false).validate().unwrap();
    graph_fixture(true).validate().unwrap();

    // Canonical transformed/masked/animated layer document matching the
    // ignored render-path oracle's feature-bearing schema.
    let mut canonical = editor::blank();
    {
        let composition = canonical.composition_mut();
        composition.width = 65;
        composition.height = 37;
        composition.layers.truncate(1);
        composition.layer_order.truncate(1);
        let layer = &mut composition.layers[0];
        layer.visible = true;
        layer.source = None;
        layer.kind = "solid".into();
        layer.size = [65.0, 37.0];
        layer.position = [23.25, 7.5];
        layer.transform.rotation = 17.0;
        layer.transform.scale = [0.95, 1.1];
        layer.transform.anchor = [16.0, 12.0];
        layer.color_linear = [0.27, 0.43, 0.64, 0.91];
        layer.opacity = 1.0;
        layer.masks = vec![Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "rectangle".into(),
                points: vec![[5.0, 3.0], [61.0, 34.0]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        }];
        let mut effect = turbulence();
        effect.animation.insert(
            "speed".into(),
            aetherflow_headless::document::Track {
                property: "speed".into(),
                interpolation: "linear".into(),
                keys: vec![
                    aetherflow_headless::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: 0.1.into(),
                        tangents: None,
                    },
                    aetherflow_headless::document::Key {
                        time: Time::new(1, 1).unwrap(),
                        value: 0.9.into(),
                        tangents: None,
                    },
                ],
            },
        );
        layer.effects = vec![effect];
    }
    for feature in [
        "shape-masks.v1",
        "transform-2d.v1",
        "color-effects.v1",
        "image-effects.v1",
    ] {
        editor::feature(&mut canonical, feature);
    }
    canonical.validate().unwrap();

    // Validate the actual null-parent extension shape and its full required
    // feature set independently of any render/GPU call.
    let mut parented = canonical.clone();
    let child_id = parented.composition().layers[0].id.clone();
    let parent_id = "preflight-null-parent".to_owned();
    let mut parent = parented.composition().layers[0].clone();
    parent.id = parent_id.clone();
    parent.name = "Preflight null parent".into();
    parent.kind = "null".into();
    parent.source = None;
    parent.transform.rotation = -13.0;
    parent.transform.scale = [1.17, 0.82];
    parent.transform.anchor = [4.0, 6.0];
    parent.effects.clear();
    parent.masks.clear();
    parent.tracks.clear();
    parent.render_time = None;
    parented
        .composition_mut()
        .layer_order
        .push(parent_id.clone());
    parented.composition_mut().layers.push(parent);
    let link = aetherflow_headless::parenting::Link {
        parent: Some(parent_id),
        offset: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    };
    parented
        .extensions
        .entry(aetherflow_headless::parenting::EXT.into())
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .unwrap()
        .insert(child_id, serde_json::to_value(link).unwrap());
    editor::feature(&mut parented, "null-items.v1");
    editor::feature(&mut parented, "layer-parenting.v1");
    parented.validate().unwrap();

    // Validate the nested-composition source and instance document used by
    // the ignored nested selector before any native selector can run.
    let mut nested = editor::blank();
    nested.composition_mut().width = 65;
    nested.composition_mut().height = 37;
    nested.composition_mut().layers.truncate(1);
    nested.composition_mut().layer_order.truncate(1);
    nested.composition_mut().layers[0].visible = false;
    let mut child = nested.composition().clone();
    child.id = "preflight-nested-child".into();
    child.name = "Preflight nested child".into();
    child.width = 65;
    child.height = 37;
    child.layer_order = vec!["preflight-nested-layer".into()];
    child.layers.truncate(1);
    let child_layer = &mut child.layers[0];
    child_layer.id = "preflight-nested-layer".into();
    child_layer.visible = true;
    child_layer.source = None;
    child_layer.kind = "solid".into();
    child_layer.size = [65.0, 37.0];
    child_layer.position = [0.0, 0.0];
    child_layer.transform.rotation = -17.0;
    child_layer.transform.scale = [1.25, 0.8];
    child_layer.transform.anchor = [21.0, 11.0];
    child_layer.effects = vec![turbulence()];
    nested.compositions.push(child.clone());
    for feature in [
        "transform-2d.v1",
        "color-effects.v1",
        "image-effects.v1",
        "composition-instances.v1",
    ] {
        editor::feature(&mut nested, feature);
    }
    let (_, Command::ReplaceDocument { document }) =
        editor::instance_at(&nested, &child.id, 0).unwrap()
    else {
        unreachable!()
    };
    let instance_document: Document = document;
    instance_document.validate().unwrap();
}
