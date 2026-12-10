use aetherflow_headless::{
    document::{Effect, Time},
    effects, gpu_effects,
    plugin_api::external_replacement_for_legacy_effect,
    render::{Image, ImageRole},
};
#[path = "gpu_test_support.rs"]
mod gpu_test_support;

fn fixture() -> Image {
    Image {
        role: ImageRole::Color,
        width: 4,
        height: 1,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![
            [0.2, 0.1, 0.4, 0.5],
            [0.4, 0.2, 0.2, 0.5],
            [0.0, 0.0, 0.0, 0.0],
            [1.2, 0.6, 0.2, 1.0],
        ],
    }
}

fn edited_curves(amount: f64) -> Effect {
    let mut effect = effects::default_effect("studio.aetherflow.curves");
    effect.amount = amount;
    for (channel, count) in [
        ("master", 3.0),
        ("red", 3.0),
        ("green", 2.0),
        ("alpha", 3.0),
    ] {
        effect
            .params
            .insert(format!("curve_{channel}_count"), count);
    }
    for (channel, x, y) in [
        ("master", 0.5, 0.75),
        ("red", 0.5, 0.25),
        ("alpha", 0.5, 0.25),
    ] {
        effect.params.insert(format!("curve_{channel}_x0"), x);
        effect.params.insert(format!("curve_{channel}_y0"), y);
    }
    effect
}

fn close(actual: &[[f32; 4]], expected: &[[f32; 4]]) {
    for (actual, expected) in actual.iter().zip(expected) {
        for (actual, expected) in actual.iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 3e-6,
                "{actual:?} != {expected:?}"
            );
            assert!(actual.is_finite());
        }
    }
}

fn curve_reference(image: &Image, effect: &Effect, hdr: bool) -> Vec<[f32; 4]> {
    image
        .pixels
        .iter()
        .copied()
        .map(|pixel| {
            let mut color = pixel.map(f64::from);
            effects::apply_curves_premultiplied(effect, &mut color, hdr);
            color.map(|value| value as f32)
        })
        .collect()
}

fn independent_piecewise(points: &[[f64; 2]], x: f64) -> f64 {
    assert!(points.len() >= 2);
    let pair = if x < points[0][0] {
        (&points[0], &points[1])
    } else if x > points[points.len() - 1][0] {
        (&points[points.len() - 2], &points[points.len() - 1])
    } else {
        points
            .windows(2)
            .find(|pair| x <= pair[1][0])
            .map(|pair| (&pair[0], &pair[1]))
            .unwrap_or((&points[points.len() - 2], &points[points.len() - 1]))
    };
    let fraction = (x - pair.0[0]) / (pair.1[0] - pair.0[0]);
    pair.0[1] + (pair.1[1] - pair.0[1]) * fraction
}

fn independent_curves(image: &Image, amount: f64, hdr: bool) -> Vec<[f32; 4]> {
    let master = [[0.0, 0.08], [0.35, 0.82], [1.0, 0.94]];
    let red = [[0.0, 0.12], [0.6, 0.24], [1.0, 0.88]];
    let green = [[0.0, 0.04], [1.0, 0.93]];
    let blue = [[0.0, 0.18], [0.45, 0.72], [1.0, 0.86]];
    let alpha_curve = [[0.0, 0.15], [0.4, 0.68], [1.0, 0.84]];
    image
        .pixels
        .iter()
        .map(|pixel| {
            let [r, g, b, alpha] = pixel.map(f64::from);
            let straight = if alpha > f64::EPSILON {
                [r / alpha, g / alpha, b / alpha]
            } else {
                [0.0; 3]
            };
            let master_rgb = straight.map(|value| independent_piecewise(&master, value));
            let mapped = [
                independent_piecewise(&red, master_rgb[0]),
                independent_piecewise(&green, master_rgb[1]),
                independent_piecewise(&blue, master_rgb[2]),
            ];
            let mapped_alpha = independent_piecewise(&alpha_curve, alpha);
            let out_alpha = alpha * (1.0 - amount) + mapped_alpha * amount;
            let out_rgb: [f64; 3] = std::array::from_fn(|channel| {
                let value =
                    (straight[channel] * (1.0 - amount) + mapped[channel] * amount) * out_alpha;
                if hdr {
                    value
                } else {
                    value.clamp(0.0, out_alpha)
                }
            });
            [
                out_rgb[0] as f32,
                out_rgb[1] as f32,
                out_rgb[2] as f32,
                if hdr {
                    out_alpha as f32
                } else {
                    out_alpha.clamp(0.0, 1.0) as f32
                },
            ]
        })
        .collect()
}

fn independent_curve_effect(amount: f64) -> Effect {
    let mut effect = effects::default_effect("studio.aetherflow.curves");
    effect.amount = amount;
    for (name, points) in [
        ("master", &[[0.0, 0.08], [0.35, 0.82], [1.0, 0.94]][..]),
        ("red", &[[0.0, 0.12], [0.6, 0.24], [1.0, 0.88]][..]),
        ("green", &[[0.0, 0.04], [1.0, 0.93]][..]),
        ("blue", &[[0.0, 0.18], [0.45, 0.72], [1.0, 0.86]][..]),
        ("alpha", &[[0.0, 0.15], [0.4, 0.68], [1.0, 0.84]][..]),
    ] {
        effect
            .params
            .insert(format!("curve_{name}_count"), points.len() as f64);
        effect
            .params
            .insert(format!("curve_{name}_start_y"), points[0][1]);
        effect
            .params
            .insert(format!("curve_{name}_end_y"), points[points.len() - 1][1]);
        for (index, point) in points.iter().enumerate().take(points.len() - 1).skip(1) {
            effect
                .params
                .insert(format!("curve_{name}_x{}", index - 1), point[0]);
            effect
                .params
                .insert(format!("curve_{name}_y{}", index - 1), point[1]);
        }
    }
    effect
}

fn asymmetric_curve_fixture() -> Image {
    let pixels = vec![
        [0.0, 0.0, 0.0, 0.0],
        [0.07, 0.02, 0.09, 0.2],
        [0.18, 0.12, 0.02, 0.3],
        [0.11, 0.31, 0.23, 0.5],
        [0.42, 0.08, 0.34, 0.6],
        [0.12, 0.44, 0.28, 0.7],
        [0.64, 0.22, 0.52, 0.8],
        [0.45, 0.65, 0.24, 1.0],
        [1.2, 0.7, 0.3, 1.0],
        [0.03, 0.21, 0.18, 0.3],
        [0.27, 0.09, 0.48, 0.6],
        [0.56, 0.35, 0.14, 0.7],
        [0.36, 0.72, 0.2, 0.8],
        [0.9, 0.5, 0.25, 1.0],
        [0.0, 0.0, 0.0, 0.0],
    ];
    Image {
        role: ImageRole::Color,
        width: 5,
        height: 3,
        time: Time::new(5, 24).unwrap(),
        pixels,
    }
}

#[test]
fn independent_curve_model_has_fixed_endpoints_and_linear_segments() {
    let points = [[0.0, 0.08], [0.35, 0.82], [1.0, 0.94]];
    assert_eq!(independent_piecewise(&points, 0.0), 0.08);
    assert_eq!(independent_piecewise(&points, 1.0), 0.94);
    let halfway = (0.35 + 1.0) * 0.5;
    assert!((independent_piecewise(&points, halfway) - 0.88).abs() < 1e-15);

    // Hand-derived anchors verify the first and last segments extrapolate.
    let simple = [[0.0, 0.2], [0.5, 0.6], [1.0, 0.8]];
    assert!((independent_piecewise(&simple, -0.25) - 0.0).abs() < 1e-15);
    assert!((independent_piecewise(&simple, 1.25) - 0.9).abs() < 1e-15);
    // The asymmetric HDR fixture also sends red=1.2 through the editable slots.
}

#[test]
fn editable_curves_are_master_then_rgb_then_alpha_and_preserve_identity_amount() {
    let mut effect = edited_curves(0.6);
    assert!(effects::valid(&effect));
    let mut host = fixture();
    effects::try_apply_precision(&mut host, std::slice::from_ref(&effect), true).unwrap();
    let pixel = host.pixels[0];
    let expected = [0.14, 0.091, 0.301, 0.35];
    for (actual, expected) in pixel.iter().zip(expected) {
        assert!((f64::from(*actual) - expected).abs() < 3e-6, "{pixel:?}");
    }
    assert_eq!(host.pixels[2], [0.0; 4]);

    effect.amount = 0.0;
    let mut unchanged = fixture();
    effects::try_apply_precision(&mut unchanged, &[effect], true).unwrap();
    close(&unchanged.pixels, &fixture().pixels);
}

#[test]
fn fixed_endpoint_inputs_allow_editable_endpoint_outputs() {
    let mut effect = effects::default_effect("studio.aetherflow.curves");
    effect.amount = 1.0;
    effect.params.insert("curve_red_count".into(), 2.0);
    effect.params.insert("curve_red_start_y".into(), 0.25);
    effect.params.insert("curve_red_end_y".into(), 0.75);
    assert!(effects::valid(&effect));
    let mut output = fixture();
    effects::try_apply_precision(&mut output, &[effect], true).unwrap();
    assert!((output.pixels[0][0] - 0.225).abs() < 3e-6);
    assert!((output.pixels[0][3] - 0.5).abs() < 1e-6);
}

#[test]
fn legacy_curve_without_slot_counts_keeps_alpha_and_matches_existing_mapping() {
    let mut effect = effects::default_effect("studio.aetherflow.curves");
    for channel in ["master", "red", "green", "blue", "alpha"] {
        effect.params.remove(&format!("curve_{channel}_count"));
    }
    effect.params.insert("black".into(), 0.0);
    effect.params.insert("shadow".into(), 0.5);
    effect.params.insert("mid".into(), 0.5);
    effect.params.insert("light".into(), 0.75);
    effect.params.insert("white".into(), 1.0);
    effect.amount = 0.5;
    assert!(effects::valid(&effect));
    let mut output = fixture();
    effects::try_apply_precision(&mut output, &[effect], false).unwrap();
    assert_eq!(output.pixels[0][3], fixture().pixels[0][3]);
    assert_eq!(output.pixels[2], [0.0; 4]);
}

#[test]
fn curve_slot_validation_rejects_invalid_count_and_nonmonotonic_points() {
    let mut effect = edited_curves(1.0);
    effect.params.insert("curve_master_count".into(), 1.0);
    assert!(!effects::valid(&effect));
    effect.params.insert("curve_master_count".into(), 4.0);
    effect.params.insert("curve_master_x0".into(), 0.7);
    effect.params.insert("curve_master_x1".into(), 0.4);
    effect.params.insert("curve_master_y1".into(), 0.5);
    assert!(!effects::valid(&effect));
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn editable_curves_gpu_matches_host_reference() {
    let replacement = external_replacement_for_legacy_effect("curves").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[replacement]);
    registry.enable(&[replacement]);
    let effect = edited_curves(0.6);
    let source = fixture();
    let expected = curve_reference(&source, &effect, true);
    let mut gpu = fixture();
    gpu_effects::apply_effect(&mut gpu, &effect, true, 32, &|| false).unwrap();
    close(&gpu.pixels, &expected);

    let mut endpoints = effects::default_effect("studio.aetherflow.curves");
    endpoints.amount = 1.0;
    endpoints.params.insert("curve_red_count".into(), 2.0);
    endpoints.params.insert("curve_red_start_y".into(), 0.25);
    endpoints.params.insert("curve_red_end_y".into(), 0.75);
    let mut endpoint_gpu = fixture();
    gpu_effects::apply_effect(&mut endpoint_gpu, &endpoints, true, 32, &|| false).unwrap();
    assert!((endpoint_gpu.pixels[0][0] - 0.225).abs() < 3e-6);
    assert!((endpoint_gpu.pixels[0][3] - 0.5).abs() < 1e-6);

    let mut legacy = effects::default_effect("studio.aetherflow.curves");
    for channel in ["master", "red", "green", "blue", "alpha"] {
        legacy.params.remove(&format!("curve_{channel}_count"));
    }
    legacy.params.extend([
        ("black".into(), 0.0),
        ("shadow".into(), 0.5),
        ("mid".into(), 0.5),
        ("light".into(), 0.75),
        ("white".into(), 1.0),
    ]);
    legacy.amount = 0.5;
    let mut legacy_gpu = fixture();
    gpu_effects::apply_effect(&mut legacy_gpu, &legacy, false, 32, &|| false).unwrap();
    assert_eq!(legacy_gpu.pixels[0][3], fixture().pixels[0][3]);
    assert_eq!(legacy_gpu.pixels[2], [0.0; 4]);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn editable_curves_gpu_matches_independent_piecewise_hdr_and_sdr_oracle() {
    let replacement = external_replacement_for_legacy_effect("curves").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[replacement]);
    let source = asymmetric_curve_fixture();
    let cases = [
        (0.0, true),
        (0.35, true),
        (0.72, true),
        (1.0, true),
        (0.72, false),
    ];
    for (amount, hdr) in cases {
        let effect = independent_curve_effect(amount);
        assert!(effects::valid(&effect));
        let expected = independent_curves(&source, amount, hdr);
        registry.enable(&[replacement]);
        let mut actual = source.clone();
        gpu_effects::apply_effect(&mut actual, &effect, hdr, 32, &|| false).unwrap();
        close(&actual.pixels, &expected);
        assert_eq!(actual.time, source.time);
        registry.disable();
    }
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn invalid_editable_curves_are_refused_before_chain_dispatch() {
    let replacement = external_replacement_for_legacy_effect("curves").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[replacement]);
    registry.enable(&[replacement]);

    let valid = edited_curves(0.6);
    for channel in ["master", "red", "green", "blue", "alpha"] {
        let mut invalid_count = effects::default_effect("studio.aetherflow.curves");
        invalid_count
            .params
            .insert(format!("curve_{channel}_count"), 1.0);
        let mut descending_points = effects::default_effect("studio.aetherflow.curves");
        descending_points
            .params
            .insert(format!("curve_{channel}_count"), 4.0);
        descending_points
            .params
            .insert(format!("curve_{channel}_x0"), 0.7);
        descending_points
            .params
            .insert(format!("curve_{channel}_y0"), 0.3);
        descending_points
            .params
            .insert(format!("curve_{channel}_x1"), 0.4);
        descending_points
            .params
            .insert(format!("curve_{channel}_y1"), 0.6);

        for malformed in [invalid_count, descending_points] {
            let original = fixture();
            let mut image = original.clone();
            gpu_effects::clear_reports();
            aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
            let error = gpu_effects::apply_chain(
                &mut image,
                &[valid.clone(), malformed],
                true,
                32,
                &|| false,
            )
            .expect_err("malformed editable curves must refuse the entire chain");
            assert_eq!(error.code, "INVALID_VALUE", "channel {channel}");
            assert_eq!(image.pixels, original.pixels, "refusal must preserve input");
            assert!(
                gpu_effects::take_reports().is_empty(),
                "refusal must precede effect dispatch"
            );
            let worker = aetherflow_headless::plugin_api::cpu_effect_worker_stats();
            assert_eq!(worker.successful_starts, 0);
            assert_eq!(worker.successful_requests, 0);
        }
    }
}
