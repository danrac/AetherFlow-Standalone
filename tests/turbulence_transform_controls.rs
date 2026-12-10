use aetherflow_headless::{
    document::{Effect, Key, Time, Track},
    effects, gpu_effects,
    plugin_api::external_replacement_for_legacy_effect,
    render::{Image, ImageRole},
};
#[path = "gpu_test_support.rs"]
mod gpu_test_support;

fn hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut v = (x as u64).wrapping_mul(0x9e3779b97f4a7c15)
        ^ (y as u64).wrapping_mul(0xbf58476d1ce4e5b9)
        ^ seed;
    v = (v ^ (v >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    v = (v ^ (v >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((v ^ (v >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
}

fn noise(x: f64, y: f64, seed: u64) -> f64 {
    let (ix, iy) = (x.floor() as i64, y.floor() as i64);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let smooth = |t: f64| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (smooth(fx), smooth(fy));
    let top = hash(ix, iy, seed) * (1.0 - sx) + hash(ix + 1, iy, seed) * sx;
    let bottom = hash(ix, iy + 1, seed) * (1.0 - sx) + hash(ix + 1, iy + 1, seed) * sx;
    top * (1.0 - sy) + bottom * sy
}

fn fbm(x: f64, y: f64, seed: u64, octaves: usize, lacunarity: f64, persistence: f64) -> f64 {
    if octaves == 4 && lacunarity == 2.0 && persistence == 0.5 {
        return (noise(x, y, seed)
            + noise(x * 2.0, y * 2.0, seed + 1) * 0.5
            + noise(x * 4.0, y * 4.0, seed + 2) * 0.25
            + noise(x * 8.0, y * 8.0, seed + 3) * 0.125)
            / 1.875;
    }
    let (mut frequency, mut amplitude) = (1.0, 1.0);
    let (mut sum, mut normalization) = (0.0, 0.0);
    for octave in 0..octaves {
        sum += noise(x * frequency, y * frequency, seed + octave as u64) * amplitude;
        normalization += amplitude;
        frequency *= lacunarity;
        amplitude *= persistence;
    }
    sum / normalization
}

fn input() -> Image {
    let (width, height) = (23, 13);
    Image {
        role: ImageRole::Color,
        width,
        height,
        time: Time::new(7, 24).unwrap(),
        pixels: (0..(width * height) as usize)
            .map(|index| {
                let alpha = [0.0, 0.2, 0.55, 1.0][index % 4];
                [1.3 * alpha, 0.7 * alpha, 0.2 * alpha, alpha]
            })
            .collect(),
    }
}

fn effect() -> Effect {
    let mut effect = effects::default_effect("turbulence_noise");
    effect.amount = 0.73;
    effect.params.insert("scale".into(), 8.5);
    effect.params.insert("speed".into(), 0.37);
    effect.params.insert("seed".into(), 37.0);
    effect
}

fn expected(image: &Image, effect: &Effect) -> Vec<[f32; 4]> {
    let effect = effects::animated(effect, image.time);
    let scale = effects::parameter(&effect, "scale").max(1.0);
    let speed = effects::parameter(&effect, "speed");
    let pattern_phase = effects::parameter(&effect, "phase");
    let ox = effects::parameter(&effect, "offset_x");
    let oy = effects::parameter(&effect, "offset_y");
    let angle = effects::parameter(&effect, "rotation").to_radians();
    let (sine, cosine) = angle.sin_cos();
    let center = (image.width as f64 / 2.0, image.height as f64 / 2.0);
    let seed = effects::parameter(&effect, "seed") as u64;
    let octaves = effects::parameter(&effect, "octaves").round() as usize;
    let lacunarity = effects::parameter(&effect, "lacunarity");
    let persistence = effects::parameter(&effect, "persistence");
    let time = image.time.seconds();
    image
        .pixels
        .iter()
        .enumerate()
        .map(|(index, pixel)| {
            let (x, y) = (
                (index % image.width as usize) as f64,
                (index / image.width as usize) as f64,
            );
            let dx = x - center.0;
            let dy = y - center.1;
            let sample_x =
                (dx * cosine - dy * sine + center.0 + ox) / scale + time * speed + pattern_phase;
            let sample_y = (dx * sine + dy * cosine + center.1 + oy) / scale;
            let generated = fbm(sample_x, sample_y, seed, octaves, lacunarity, persistence) as f32;
            let mut out = *pixel;
            for channel in 0..3 {
                out[channel] = pixel[channel] * (1.0 - effect.amount as f32)
                    + generated * pixel[3] * effect.amount as f32;
            }
            out
        })
        .collect()
}

fn assert_close(actual: &[[f32; 4]], expected: &[[f32; 4]], where_: &str) {
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() < 2e-6,
                "{where_}: pixel {index}, channel {channel}: {} != {}",
                actual[channel],
                expected[channel]
            );
            assert!(actual[channel].is_finite());
        }
    }
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn turbulence_transform_preserves_identity_and_matches_reference_worker_and_speed_animation() {
    let manifest: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../examples/plugins/external-builtin-turbulence/aetherflow-effect.json"
    ))
    .unwrap();
    assert_eq!(manifest["version"], "1.2.0");
    for (id, default, minimum, maximum) in [
        ("offset_x", 0.0, -100_000.0, 100_000.0),
        ("offset_y", 0.0, -100_000.0, 100_000.0),
        ("rotation", 0.0, -360.0, 360.0),
        ("phase", 0.0, -1000.0, 1000.0),
    ] {
        let host = effects::parameters("turbulence_noise")
            .into_iter()
            .find(|parameter| parameter.0 == id)
            .unwrap();
        assert_eq!((host.2, host.3, host.4), (default, minimum, maximum));
        let plugin = manifest["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|parameter| parameter["id"] == id)
            .unwrap();
        assert_eq!(plugin["default"].as_f64(), Some(default));
        assert_eq!(plugin["minimum"].as_f64(), Some(minimum));
        assert_eq!(plugin["maximum"].as_f64(), Some(maximum));
    }

    let image = input();
    let replacement = external_replacement_for_legacy_effect("turbulence_noise").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[replacement]);

    // Old projects omit the new controls; explicit identity values must render bit-for-bit alike.
    registry.disable();
    let mut old = effect();
    for key in ["offset_x", "offset_y", "rotation", "phase"] {
        old.params.remove(key);
    }
    let mut explicit_identity = old.clone();
    for (key, value) in [
        ("offset_x", 0.0),
        ("offset_y", 0.0),
        ("rotation", 0.0),
        ("phase", 0.0),
    ] {
        explicit_identity.params.insert(key.into(), value);
    }
    let mut legacy_pixels = image.clone();
    effects::try_apply_precision(&mut legacy_pixels, std::slice::from_ref(&old), true).unwrap();
    let mut identity_pixels = image.clone();
    effects::try_apply_precision(
        &mut identity_pixels,
        std::slice::from_ref(&explicit_identity),
        true,
    )
    .unwrap();
    assert_eq!(legacy_pixels.pixels, identity_pixels.pixels);

    // The existing `speed` key and animation remain intact and are evaluated on the same time track.
    let mut animated = old.clone();
    animated.animation.insert(
        "speed".into(),
        Track {
            property: "speed".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: 0.1.into(),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: 0.9.into(),
                    tangents: None,
                },
            ],
        },
    );
    let evaluated = effects::animated(&animated, image.time);
    assert!(
        (effects::parameter(&evaluated, "speed") - 0.1 - 0.8 * image.time.seconds()).abs() < 1e-12
    );
    assert!(animated.animation.contains_key("speed"));

    for controls in [[12.0, -7.0, 31.0, 0.4], [-18.0, 20.0, -47.0, -0.65]] {
        let mut configured = animated.clone();
        for (key, value) in [
            ("offset_x", controls[0]),
            ("offset_y", controls[1]),
            ("rotation", controls[2]),
            ("phase", controls[3]),
        ] {
            configured.params.insert(key.into(), value);
        }
        registry.disable();
        let mut host = image.clone();
        effects::try_apply_precision(&mut host, std::slice::from_ref(&configured), true).unwrap();
        assert_close(
            &host.pixels,
            &expected(&image, &configured),
            "independent rotated non-square reference",
        );
        registry.enable(&[replacement]);
        let mut gpu = image.clone();
        gpu_effects::apply_effect(&mut gpu, &configured, true, 32, &|| false).unwrap();
        assert_close(&gpu.pixels, &host.pixels, "host/GPU parity");
    }

    // Host-side malformed programmatic values use the same declared bounds.
    registry.disable();
    let mut unbounded = old.clone();
    for (key, value) in [
        ("offset_x", 120_000.0),
        ("offset_y", -120_000.0),
        ("rotation", 720.0),
        ("phase", 1200.0),
    ] {
        unbounded.params.insert(key.into(), value);
    }
    let mut bounded = unbounded.clone();
    for (key, value) in [
        ("offset_x", 100_000.0),
        ("offset_y", -100_000.0),
        ("rotation", 360.0),
        ("phase", 1000.0),
    ] {
        bounded.params.insert(key.into(), value);
    }
    let mut bounded_output = image.clone();
    effects::try_apply_precision(&mut bounded_output, std::slice::from_ref(&unbounded), true)
        .unwrap();
    assert_close(
        &bounded_output.pixels,
        &expected(&image, &bounded),
        "bounded malformed controls",
    );
    registry.disable();
}
