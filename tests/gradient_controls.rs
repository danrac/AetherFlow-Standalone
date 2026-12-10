use aetherflow_headless::{
    document::{Effect, Time},
    effects, gpu_effects,
    plugin_api::external_replacement_for_legacy_effect,
    render::{Image, ImageRole},
};
#[path = "gpu_test_support.rs"]
mod gpu_test_support;

fn fixture() -> Image {
    let (width, height) = (17, 9);
    Image {
        role: ImageRole::Color,
        width,
        height,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..width * height)
            .map(|i| {
                let alpha = [0.0, 0.2, 0.6, 1.0][i as usize % 4];
                [0.1 * alpha, 0.05 * alpha, 0.3 * alpha, alpha]
            })
            .collect(),
    }
}

fn effect(values: Option<[f64; 4]>, angle: f64) -> Effect {
    let mut effect = effects::default_effect("gradient");
    effect.amount = 0.8;
    effect.params.insert("angle".into(), angle);
    if let Some([x, y, spread, midpoint]) = values {
        for (key, value) in [
            ("center_x", x),
            ("center_y", y),
            ("spread", spread),
            ("midpoint", midpoint),
        ] {
            effect.params.insert(key.into(), value);
        }
    }
    effect
}

fn expected(input: &Image, effect: &Effect, controls: [f64; 4]) -> Vec<[f32; 4]> {
    let angle = effects::parameter(effect, "angle").to_radians();
    let (sine, cosine) = angle.sin_cos();
    let (w, h) = (input.width as f64, input.height as f64);
    let extent = (w * cosine.abs() + h * sine.abs()).max(1.0);
    let [cx, cy, spread, midpoint] = controls;
    input
        .pixels
        .iter()
        .enumerate()
        .map(|(index, pixel)| {
            let (x, y) = (
                (index % input.width as usize) as f64,
                (index / input.width as usize) as f64,
            );
            let raw = ((((x - cx * w) * cosine + (y - cy * h) * sine) / (extent * spread)) + 0.5)
                .clamp(0.0, 1.0);
            let ramp = if cx == 0.5 && cy == 0.5 && spread == 1.0 && midpoint == 0.5 {
                raw
            } else if raw <= midpoint {
                0.5 * raw / midpoint
            } else {
                0.5 + 0.5 * (raw - midpoint) / (1.0 - midpoint)
            };
            let colors = [
                0.1 * (1.0 - ramp) + 0.9 * ramp,
                0.05 * (1.0 - ramp) + 0.5 * ramp,
                0.3 * (1.0 - ramp) + ramp,
            ];
            let mut output = *pixel;
            for channel in 0..3 {
                output[channel] = pixel[channel] * (1.0 - effect.amount as f32)
                    + colors[channel] as f32 * pixel[3] * effect.amount as f32;
            }
            output
        })
        .collect()
}

fn close(actual: &[[f32; 4]], expected: &[[f32; 4]]) {
    for (a, e) in actual.iter().zip(expected) {
        for c in 0..4 {
            assert!((a[c] - e[c]).abs() < 2e-6, "{a:?} != {e:?}");
            assert!(a[c].is_finite());
        }
    }
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gradient_controls_preserve_default_and_match_gpu_for_non_square_angles() {
    let schema: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../examples/plugins/external-builtin-gradient/aetherflow-effect.json"
    ))
    .unwrap();
    assert_eq!(schema["version"], "1.2.0");
    for (id, default, min, max) in [
        ("center_x", 0.5, 0.0, 1.0),
        ("center_y", 0.5, 0.0, 1.0),
        ("spread", 1.0, 0.25, 2.0),
        ("midpoint", 0.5, 0.1, 0.9),
    ] {
        let host = effects::parameters("gradient")
            .into_iter()
            .find(|p| p.0 == id)
            .unwrap();
        assert_eq!((host.2, host.3, host.4), (default, min, max));
        let manifest = schema["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .unwrap();
        assert_eq!(manifest["default"].as_f64(), Some(default));
        assert_eq!(manifest["minimum"].as_f64(), Some(min));
        assert_eq!(manifest["maximum"].as_f64(), Some(max));
    }
    let input = fixture();
    let replacement = external_replacement_for_legacy_effect("gradient").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[replacement]);
    let base = effect(None, 31.0);
    registry.disable();
    let mut old = input.clone();
    effects::try_apply_precision(&mut old, std::slice::from_ref(&base), true).unwrap();
    close(&old.pixels, &expected(&input, &base, [0.5, 0.5, 1.0, 0.5]));
    assert!(old.pixels.iter().any(|p| p[3] == 0.0));
    let horizontal_default = effect(None, 0.0);
    let mut old_horizontal = input.clone();
    effects::try_apply_precision(
        &mut old_horizontal,
        std::slice::from_ref(&horizontal_default),
        true,
    )
    .unwrap();
    registry.enable(&[replacement]);
    let mut base_gpu = input.clone();
    gpu_effects::apply_effect(&mut base_gpu, &base, true, 32, &|| false).unwrap();
    close(&base_gpu.pixels, &old.pixels);
    for (controls, angle) in [
        ([0.2, 0.75, 0.55, 0.3], 0.0),
        ([0.8, 0.25, 1.6, 0.72], 57.0),
        ([0.5, 0.5, 1.0, 0.5], -31.0),
    ] {
        let configured = effect(Some(controls), angle);
        registry.disable();
        let mut host = input.clone();
        effects::try_apply_precision(&mut host, std::slice::from_ref(&configured), true).unwrap();
        close(&host.pixels, &expected(&input, &configured, controls));
        if angle == 0.0 && controls[0] < 0.5 {
            let center = 4 * input.width as usize + 10;
            assert!(
                host.pixels[center][0] > old_horizontal.pixels[center][0],
                "moving center left must move the same canvas point farther along the ramp"
            );
        }
        registry.enable(&[replacement]);
        let mut gpu = input.clone();
        gpu_effects::apply_effect(&mut gpu, &configured, true, 32, &|| false).unwrap();
        close(&gpu.pixels, &host.pixels);
    }
    registry.disable();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn gradient_controls_preserve_alpha_in_linear_radial_and_scattered_ramps() {
    let input = fixture();
    let replacement = external_replacement_for_legacy_effect("gradient").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[replacement]);
    for (shape, end, scatter, amount) in [
        (1., [0.5, 1.], 0., 1.),
        (2., [0.5, 1.], 0., 0.75),
        (1., [0.5, 0.], 100., 1.),
        (1., [0.5, 1.], 100., 1.),
        (2., [0.5, 1.], 100., 0.),
    ] {
        let mut ramp = effects::new_effect("gradient");
        ramp.amount = amount;
        for (id, value) in [
            ("ramp_shape", shape),
            ("ramp_end_x", end[0]),
            ("ramp_end_y", end[1]),
            ("ramp_scatter", scatter),
        ] {
            ramp.params.insert(id.into(), value);
        }
        registry.disable();
        let mut reference = input.clone();
        effects::try_apply_precision(&mut reference, std::slice::from_ref(&ramp), true).unwrap();
        registry.enable(&[replacement]);
        let mut actual = input.clone();
        gpu_effects::apply_effect(&mut actual, &ramp, true, 32, &|| false).unwrap();
        close(&actual.pixels, &reference.pixels);
        let pixel = actual.pixels[4 * input.width as usize + 7];
        let src = input.pixels[4 * input.width as usize + 7];
        assert_eq!(pixel[3], src[3]);
        if scatter == 0. || end[1] == 0. || amount == 0. {
            let projected = match (shape, end[1]) {
                (_, 0.) => 0.,
                (2., _) => 1.5_f32.hypot(4.) / 9.,
                _ => 4. / 9.,
            };
            let expected = src[0] * (1. - amount as f32) + projected * src[3] * amount as f32;
            assert!((pixel[0] - expected).abs() < 2e-6);
        } else {
            let mut next = input.clone();
            next.time = Time::new(1, 24).unwrap();
            gpu_effects::apply_effect(&mut next, &ramp, true, 32, &|| false).unwrap();
            assert_eq!(next.pixels, actual.pixels);
        }
    }
    registry.disable();
}

#[test]
fn ramp_parameters_are_bounded_for_legacy_and_namespaced_effects() {
    for kind in ["gradient", effects::GRADIENT_PACKAGE_ID] {
        let ramp = effects::new_effect(kind);
        assert!(effects::valid(&ramp));
        for (id, invalid) in [
            ("ramp_shape", 1.5),
            ("ramp_scatter", 101.),
            ("ramp_end_y", 17.),
        ] {
            let mut invalid_ramp = ramp.clone();
            invalid_ramp.params.insert(id.into(), invalid);
            assert!(
                !effects::valid(&invalid_ramp),
                "{kind} incorrectly accepted {id}={invalid}"
            );
        }
    }
}
