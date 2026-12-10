use aetherflow_headless::{
    document::{Effect, Time},
    effects, gpu_effects,
    gpu_frame::GpuFrame,
    render::{Image, ImageRole},
};
#[path = "gpu_test_support.rs"]
mod gpu_test_support;

const ID: &str = "com.aetherflow.builtin.fill";

fn fixture() -> Image {
    let (width, height) = (11, 7);
    let pixels = (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                let alpha = if (x + y * 3) % 5 == 0 {
                    0.0
                } else {
                    ((x * 2 + y) % 5) as f32 / 4.0
                };
                [0.17 * alpha, 0.42 * alpha, 0.83 * alpha, alpha]
            })
        })
        .collect();
    Image {
        role: ImageRole::Color,
        width,
        height,
        time: Time::new(3, 24).unwrap(),
        pixels,
    }
}

fn effect(color: [f64; 3], invert: f64, hx: f64, vy: f64, opacity: f64) -> Effect {
    let mut effect = effects::default_effect(ID);
    for (key, value) in [
        ("color_r", color[0]),
        ("color_g", color[1]),
        ("color_b", color[2]),
        ("invert", invert),
        ("horizontal_feather", hx),
        ("vertical_feather", vy),
        ("opacity", opacity),
    ] {
        effect.params.insert(key.into(), value);
    }
    effect
}

// Independent CPU oracle: centered one-dimensional box averages over the
// declared radius, with out-of-image taps transparent and the full kernel divisor.
fn expected(input: &Image, e: &Effect) -> Vec<[f32; 4]> {
    let hx = e.params["horizontal_feather"].round() as i32;
    let vy = e.params["vertical_feather"].round() as i32;
    let mut matte = vec![0.0f32; input.pixels.len()];
    for y in 0..input.height as i32 {
        for x in 0..input.width as i32 {
            let mut sum = 0.0;
            for dx in -hx..=hx {
                let sx = x + dx;
                if (0..input.width as i32).contains(&sx) {
                    sum += input.pixels[(y * input.width as i32 + sx) as usize][3];
                }
            }
            matte[(y * input.width as i32 + x) as usize] = sum / (2 * hx + 1) as f32;
        }
    }
    matte
        .iter()
        .enumerate()
        .map(|(i, _value)| {
            let x = (i % input.width as usize) as i32;
            let y = (i / input.width as usize) as i32;
            let mut sum = 0.0;
            for dy in -vy..=vy {
                let sy = y + dy;
                if (0..input.height as i32).contains(&sy) {
                    sum += matte[(sy * input.width as i32 + x) as usize];
                }
            }
            let mut alpha = sum / (2 * vy + 1) as f32;
            if e.params["invert"] > 0.5 {
                alpha = 1.0 - alpha;
            }
            alpha *= e.params["opacity"] as f32;
            [
                e.params["color_r"] as f32 * alpha,
                e.params["color_g"] as f32 * alpha,
                e.params["color_b"] as f32 * alpha,
                alpha,
            ]
        })
        .collect()
}

fn assert_close(actual: &[[f32; 4]], expected: &[[f32; 4]], label: &str) {
    assert_eq!(actual.len(), expected.len());
    for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
        for c in 0..4 {
            assert!(
                a[c].is_finite(),
                "{label}: non-finite pixel {i}, channel {c}"
            );
            assert!(
                (a[c] - e[c]).abs() < 2e-6,
                "{label}: pixel {i}, channel {c}: {} != {}",
                a[c],
                e[c]
            );
        }
    }
}

#[test]
#[ignore = "requires native GPU; invoked by serialized GPU validation"]
fn fill_gpu_matches_independent_alpha_matte_oracle_and_refuses_invalid_controls() {
    let registry = gpu_test_support::GpuRegistry::new(&[ID]);
    let input = fixture();
    let source = GpuFrame::upload_image(&input, 32, true).unwrap();
    source.wait_for_gpu_completion().unwrap();
    for (case, configured) in [
        ("defaults", effect([1.0, 1.0, 1.0], 0.0, 0.0, 0.0, 1.0)),
        ("invert", effect([0.12, 0.63, 0.91], 1.0, 0.0, 0.0, 0.75)),
        (
            "vertical only",
            effect([0.91, 0.28, 0.07], 0.0, 0.0, 1.0, 0.6),
        ),
        (
            "feathered partial alpha",
            effect([0.91, 0.28, 0.07], 0.0, 2.0, 1.0, 0.6),
        ),
    ] {
        registry.enable(&[ID]);
        let (frame, report) = gpu_effects::apply_chain_frame(
            &source,
            std::slice::from_ref(&configured),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!(
            report.effect_passes,
            if configured.params["horizontal_feather"] < 0.5 {
                1
            } else {
                2
            },
            "{case}: only dispatch the horizontal pass for a nonzero radius"
        );
        assert_eq!(report.upload_bytes, 0);
        assert_eq!(report.readback_bytes, 0);
        frame.wait_for_gpu_completion().unwrap();
        assert_close(
            &frame.readback_image().unwrap().pixels,
            &expected(&input, &configured),
            case,
        );
    }

    for bad in [f64::NAN, -0.01, 128.01] {
        let invalid = effect([1.0, 0.5, 0.2], 0.0, bad, 0.0, 1.0);
        let result = gpu_effects::apply_chain_frame(&source, &[invalid], true, 32, &|| false);
        assert!(result.is_err(), "invalid feather {bad} must be refused");
    }
    source.wait_for_gpu_completion().unwrap();
    assert_eq!(source.readback_image().unwrap().pixels, input.pixels);
}
