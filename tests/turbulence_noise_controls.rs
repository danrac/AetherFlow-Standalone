use aetherflow_headless::{
    document::{Effect, Time},
    effects, gpu_effects,
    plugin_api::external_replacement_for_legacy_effect,
    render::{Image, ImageRole},
};
#[path = "gpu_test_support.rs"]
mod gpu_test_support;

fn reference_hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut value = (x as u64).wrapping_mul(0x9e3779b97f4a7c15)
        ^ (y as u64).wrapping_mul(0xbf58476d1ce4e5b9)
        ^ seed;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    let mantissa = (value ^ (value >> 31)) >> 11;
    mantissa as f64 / (1_u64 << 53) as f64
}

fn reference_noise(x: f64, y: f64, seed: u64) -> f64 {
    let (ix, iy) = (x.floor() as i64, y.floor() as i64);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let smooth = |value: f64| value * value * (3.0 - 2.0 * value);
    let (sx, sy) = (smooth(fx), smooth(fy));
    let top = reference_hash(ix, iy, seed) * (1.0 - sx) + reference_hash(ix + 1, iy, seed) * sx;
    let bottom =
        reference_hash(ix, iy + 1, seed) * (1.0 - sx) + reference_hash(ix + 1, iy + 1, seed) * sx;
    top * (1.0 - sy) + bottom * sy
}

fn reference_fbm(
    x: f64,
    y: f64,
    seed: u64,
    octaves: usize,
    lacunarity: f64,
    persistence: f64,
) -> f64 {
    let (mut frequency, mut amplitude) = (1.0, 1.0);
    let (mut sum, mut normalization) = (0.0, 0.0);
    for octave in 0..octaves {
        sum += reference_noise(
            x * frequency,
            y * frequency,
            seed.wrapping_add(octave as u64),
        ) * amplitude;
        normalization += amplitude;
        frequency *= lacunarity;
        amplitude *= persistence;
    }
    sum / normalization
}

fn fixture() -> Image {
    let width = 19;
    let height = 11;
    let pixels = (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                let alpha = [0.0, 0.2, 0.55, 1.0][(x + 2 * y) % 4];
                let straight = [
                    0.1 + x as f32 * 0.075,
                    0.05 + y as f32 * 0.12,
                    0.3 + (x + y) as f32 * 0.09,
                ];
                [
                    straight[0] * alpha,
                    straight[1] * alpha,
                    straight[2] * alpha,
                    alpha,
                ]
            })
        })
        .collect();
    Image {
        role: ImageRole::Color,
        width: width as u32,
        height: height as u32,
        time: Time::new(7, 24).unwrap(),
        pixels,
    }
}

fn effect(controls: Option<(f64, f64, f64)>) -> Effect {
    let mut effect = effects::default_effect("turbulence_noise");
    effect.amount = 0.73;
    effect.params.insert("scale".into(), 8.5);
    effect.params.insert("speed".into(), 0.37);
    effect.params.insert("seed".into(), 37.0);
    for key in ["offset_x", "offset_y", "rotation", "phase"] {
        effect.params.remove(key);
    }
    if let Some((octaves, lacunarity, persistence)) = controls {
        effect.params.insert("octaves".into(), octaves);
        effect.params.insert("lacunarity".into(), lacunarity);
        effect.params.insert("persistence".into(), persistence);
    } else {
        for key in ["octaves", "lacunarity", "persistence"] {
            effect.params.remove(key);
        }
    }
    effect
}

fn expected(image: &Image, effect: &Effect, controls: (usize, f64, f64)) -> Vec<[f32; 4]> {
    let scale = effects::parameter(effect, "scale");
    let phase = image.time.seconds() * effects::parameter(effect, "speed");
    let seed = effects::parameter(effect, "seed") as u64;
    image
        .pixels
        .iter()
        .enumerate()
        .map(|(index, pixel)| {
            let x = index % image.width as usize;
            let y = index / image.width as usize;
            let generated = reference_fbm(
                x as f64 / scale + phase,
                y as f64 / scale,
                seed,
                controls.0,
                controls.1,
                controls.2,
            ) as f32;
            let mut output = *pixel;
            for channel in 0..3 {
                output[channel] = pixel[channel] * (1.0 - effect.amount as f32)
                    + generated * pixel[3] * effect.amount as f32;
            }
            output
        })
        .collect()
}

fn assert_pixels_close(actual: &[[f32; 4]], expected: &[[f32; 4]], context: &str) {
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() < 2e-6,
                "{context}: pixel {index}, channel {channel}: {} != {}",
                actual[channel],
                expected[channel]
            );
            assert!(actual[channel].is_finite(), "{context}: non-finite output");
        }
    }
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn turbulence_controls_preserve_defaults_and_match_worker_with_hdr_alpha_and_bounds() {
    assert!(
        (reference_fbm(0.123, 1.75, 37, 4, 2.0, 0.5) - 0.525_753_978_150_473_8).abs() < 1e-15,
        "independent seeded reference must retain its checked golden sample: {}",
        reference_fbm(0.123, 1.75, 37, 4, 2.0, 0.5)
    );
    let schema: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../examples/plugins/external-builtin-turbulence/aetherflow-effect.json"
    ))
    .unwrap();
    let parameters = effects::parameters("turbulence_noise");
    for (id, default, minimum, maximum) in [
        ("octaves", 4.0, 1.0, 8.0),
        ("lacunarity", 2.0, 1.0, 4.0),
        ("persistence", 0.5, 0.0, 1.0),
    ] {
        let host = parameters
            .iter()
            .find(|parameter| parameter.0 == id)
            .unwrap();
        assert_eq!((host.2, host.3, host.4), (default, minimum, maximum));
        let manifest = schema["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|parameter| parameter["id"] == id)
            .unwrap();
        assert_eq!(manifest["default"].as_f64(), Some(default));
        assert_eq!(manifest["minimum"].as_f64(), Some(minimum));
        assert_eq!(manifest["maximum"].as_f64(), Some(maximum));
    }
    assert!(effects::parameter_is_integer("turbulence_noise", "octaves"));

    let replacement = external_replacement_for_legacy_effect("turbulence_noise").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[replacement]);

    // Missing values must take the old exact four-octave path.
    let old_project_effect = effect(None);
    let explicit_defaults = effect(Some((4.0, 2.0, 0.5)));
    let input = fixture();
    registry.disable();
    let mut old_output = input.clone();
    effects::try_apply_precision(
        &mut old_output,
        std::slice::from_ref(&old_project_effect),
        true,
    )
    .unwrap();
    let mut explicit_output = input.clone();
    effects::try_apply_precision(
        &mut explicit_output,
        std::slice::from_ref(&explicit_defaults),
        true,
    )
    .unwrap();
    assert_eq!(old_output.pixels, explicit_output.pixels);
    let reference = expected(&input, &old_project_effect, (4, 2.0, 0.5));
    assert_pixels_close(
        &old_output.pixels,
        &reference,
        "independent legacy default reference",
    );
    assert!(input.pixels.iter().any(|pixel| pixel[0] > pixel[3]));
    assert!(old_output.pixels.iter().any(|pixel| pixel[3] == 0.0));

    // The legacy CPU evaluator normalizes malformed controls to its defaults.
    // The GPU boundary rejects explicitly supplied non-finite controls before
    // mutating the source image; finite legacy values still share normalization.
    for (controls, expected_controls) in [
        (Some((1.0, 2.0, 0.5)), (1, 2.0, 0.5)),
        (Some((7.0, 2.25, 0.7)), (7, 2.25, 0.7)),
        (Some((99.0, 9.0, -1.0)), (8, 4.0, 0.0)),
        (
            Some((f64::NAN, f64::INFINITY, f64::NEG_INFINITY)),
            (4, 2.0, 0.5),
        ),
        // Legacy fractional integer values round to the nearest octave before
        // entering either the host evaluator or the typed worker protocol.
        (Some((2.5, 1.5, 0.25)), (3, 1.5, 0.25)),
    ] {
        let configured = effect(controls);
        registry.disable();
        let mut host = input.clone();
        effects::try_apply_precision(&mut host, std::slice::from_ref(&configured), true).unwrap();
        let expected = expected(&input, &configured, expected_controls);
        assert_pixels_close(&host.pixels, &expected, "independent configured reference");

        if controls.is_some_and(|(octaves, lacunarity, persistence)| {
            !octaves.is_finite() || !lacunarity.is_finite() || !persistence.is_finite()
        }) {
            // Keep the known GPU implementation available so this exercises
            // parameter validation rather than the missing-worker path.
            registry.enable(&[replacement]);
            let mut gpu = input.clone();
            let original_pixels = gpu.pixels.clone();
            let original_time = gpu.time;
            let original_role = gpu.role;
            let error = gpu_effects::apply_effect(&mut gpu, &configured, true, 32, &|| false)
                .expect_err("GPU turbulence must reject non-finite controls");
            assert_eq!(error.code, "INVALID_VALUE");
            assert_eq!(
                gpu.pixels, original_pixels,
                "refusal must preserve source pixels"
            );
            assert_eq!(gpu.time, original_time, "refusal must preserve source time");
            assert_eq!(gpu.role, original_role, "refusal must preserve source role");
            registry.disable();
            continue;
        }

        registry.enable(&[replacement]);
        let mut gpu = input.clone();
        gpu_effects::apply_effect(&mut gpu, &configured, true, 32, &|| false).unwrap();
        assert_pixels_close(
            &gpu.pixels,
            &host.pixels,
            &format!("GPU parity for {expected_controls:?}"),
        );
        assert_eq!(gpu.time, host.time);
    }

    registry.disable();
}
