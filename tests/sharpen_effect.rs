#[path = "gpu_test_support.rs"]
mod gpu_test_support;

use aetherflow_headless::{
    document::{Effect, Key, Time, Track},
    effects, gpu_effects,
    render::{Image, ImageRole},
};

const ID: &str = "com.aetherflow.builtin.sharpen";

fn gaussian_weight(offset: i32) -> f64 {
    (-(f64::from(offset).powi(2)) / 2.0).exp()
}

// Independent scalar oracle: direct 7×7 Gaussian evaluation in straight RGB,
// followed by the EffectCraft unsharp equation and premultiplication by the
// original alpha. Edges repeat the nearest source pixel.
fn reference(source: &Image, amount: f32) -> Vec<[f32; 4]> {
    let mut output = Vec::with_capacity(source.pixels.len());
    for y in 0..source.height as i32 {
        for x in 0..source.width as i32 {
            let pixel = source.pixels[(y as u32 * source.width + x as u32) as usize];
            let alpha = pixel[3];
            let mut blur = [0.0f64; 3];
            let mut weight_sum = 0.0;
            for dy in -3..=3 {
                for dx in -3..=3 {
                    let sx = (x + dx).clamp(0, source.width as i32 - 1) as u32;
                    let sy = (y + dy).clamp(0, source.height as i32 - 1) as u32;
                    let sample = source.pixels[(sy * source.width + sx) as usize];
                    let weight = gaussian_weight(dx) * gaussian_weight(dy);
                    weight_sum += weight;
                    if sample[3] > 0.0 {
                        for channel in 0..3 {
                            blur[channel] += f64::from(sample[channel] / sample[3]) * weight;
                        }
                    }
                }
            }
            let source_straight = if alpha > 0.0 {
                [pixel[0] / alpha, pixel[1] / alpha, pixel[2] / alpha]
            } else {
                [0.0; 3]
            };
            let mut result = [0.0; 4];
            for channel in 0..3 {
                let blurred = (blur[channel] / weight_sum) as f32;
                let sharpened = (source_straight[channel]
                    + (source_straight[channel] - blurred) * (amount / 50.0))
                    .max(0.0);
                result[channel] = sharpened * alpha;
            }
            result[3] = alpha;
            output.push(result);
        }
    }
    output
}

fn image(width: u32, height: u32, pixels: Vec<[f32; 4]>) -> Image {
    Image {
        role: ImageRole::Color,
        width,
        height,
        time: Time::new(0, 1).unwrap(),
        pixels,
    }
}

fn effect(amount: f64) -> Effect {
    let mut effect = aetherflow_headless::effects::default_effect(ID);
    effect.amount = amount;
    effect
}

fn assert_matches_reference(actual: &[[f32; 4]], expected: &[[f32; 4]]) {
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() <= 4.0e-5,
                "pixel {index} channel {channel}: {} != {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn sharpen_matches_independent_gaussian_oracle_for_opaque_partial_alpha_and_edges() {
    let _registry = gpu_test_support::GpuRegistry::new(&[ID]);
    _registry.enable(&[ID]);

    let width = 7;
    let height = 5;
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let alpha = match (x + 2 * y) % 4 {
                0 => 1.0,
                1 => 0.65,
                2 => 0.3,
                _ => 0.0,
            };
            // A sharp luminance edge, independent RGB channels, and legal
            // premultiplied values; transparent pixels carry no color.
            let straight = if x < 3 {
                [0.08 + y as f32 * 0.01, 0.2, 0.55]
            } else {
                [0.82, 0.35 + y as f32 * 0.02, 0.12]
            };
            pixels.push([
                straight[0] * alpha,
                straight[1] * alpha,
                straight[2] * alpha,
                alpha,
            ]);
        }
    }
    let source = image(width, height, pixels);
    let amount = 60.0;
    let mut actual = source.clone();
    gpu_effects::apply_effect(&mut actual, &effect(amount), false, 32, &|| false).unwrap();
    assert_matches_reference(&actual.pixels, &reference(&source, amount as f32));
    for (index, pixel) in actual.pixels.iter().enumerate() {
        assert_eq!(
            pixel[3], source.pixels[index][3],
            "alpha changed at {index}"
        );
        if pixel[3] == 0.0 {
            assert_eq!(&pixel[..3], &[0.0; 3], "transparent color at {index}");
        }
    }
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn sharpen_zero_amount_is_pixel_exact_and_invalid_amount_is_refused() {
    let _registry = gpu_test_support::GpuRegistry::new(&[ID]);
    _registry.enable(&[ID]);
    let source = image(
        2,
        2,
        vec![
            [0.1, 0.2, 0.3, 0.5],
            [0.0, 0.0, 0.0, 0.0],
            [0.6, 0.1, 0.2, 0.75],
            [0.1, 0.2, 0.3, 1.0],
        ],
    );
    let mut unchanged = source.clone();
    gpu_effects::apply_effect(&mut unchanged, &effect(0.0), false, 32, &|| false).unwrap();
    assert_eq!(unchanged.pixels, source.pixels);

    for amount in [-0.01, 4000.01, f64::NAN, f64::INFINITY] {
        assert!(
            !effects::valid(&effect(amount)),
            "accepted invalid authored amount {amount}"
        );
    }
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn sharpen_samples_animated_amount_at_image_time() {
    let _registry = gpu_test_support::GpuRegistry::new(&[ID]);
    _registry.enable(&[ID]);
    let mut source = image(
        5,
        3,
        (0..15)
            .map(|index| {
                let value = if index % 5 < 2 { 0.1 } else { 0.8 };
                [value, value * 0.7, value * 0.4, 1.0]
            })
            .collect(),
    );
    source.time = Time::new(1, 2).unwrap();
    let mut animated = effect(0.0);
    animated.animation.insert(
        "amount".into(),
        Track {
            property: "amount".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: 0.0.into(),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: 60.0.into(),
                    tangents: None,
                },
            ],
        },
    );
    let mut actual = source.clone();
    gpu_effects::apply_effect(&mut actual, &animated, false, 32, &|| false).unwrap();
    assert_matches_reference(&actual.pixels, &reference(&source, 30.0));
}
