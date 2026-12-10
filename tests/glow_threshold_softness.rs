use aetherflow_headless::{
    document::{Effect, Time},
    effects, gpu_effects,
    plugin_api::external_replacement_for_legacy_effect,
    render::{Image, ImageRole},
};
#[path = "gpu_test_support.rs"]
mod gpu_test_support;

fn image_fixture() -> Image {
    Image {
        role: ImageRole::Color,
        width: 7,
        height: 1,
        time: Time::new(3, 24).unwrap(),
        pixels: vec![
            [0.0, 0.0, 0.0, 0.0],
            [0.20, 0.20, 0.20, 0.5],
            [0.25, 0.25, 0.25, 0.5],
            [0.30, 0.30, 0.30, 0.5],
            [0.35, 0.35, 0.35, 0.5],
            [0.50, 0.45, 0.40, 1.0],
            [1.2, 0.9, 0.7, 1.0],
        ],
    }
}

fn glow(softness: f64) -> Effect {
    let mut effect = effects::default_effect("glow");
    effect.amount = 0.8;
    effect.params.insert("radius".into(), 1.0);
    effect.params.insert("threshold".into(), 0.5);
    effect.params.insert("threshold_softness".into(), softness);
    effect
}

// Deliberately direct 2-D convolution, independent of both the production
// sliding-window blur and the bundled worker's separable implementation.
fn expected_glow_f64(image: &Image, effect: &Effect) -> Vec<[f32; 4]> {
    let radius = effect.params["radius"].round() as isize;
    let span = (2 * radius + 1) as f64;
    let amount = effect.amount;
    let threshold = effect.params["threshold"];
    let softness = effect.params["threshold_softness"];
    let mask = |p: [f32; 4]| {
        let [r, g, b, a] = p.map(f64::from);
        let y = r * 0.2126_f64 + g * 0.7152_f64 + b * 0.0722_f64;
        if a <= 0.0 || y <= 0.0 {
            0.0
        } else if softness <= 0.0 {
            if y > threshold * a {
                1.0
            } else {
                0.0
            }
        } else {
            let t = ((y / a) - (threshold - softness * 0.5)) / softness;
            let t = t.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }
    };
    let mut out = Vec::with_capacity(image.pixels.len());
    for y in 0..image.height {
        for x in 0..image.width {
            let mut sum = [0.0_f64; 4];
            for ky in -radius..=radius {
                for kx in -radius..=radius {
                    let sx = x as isize + kx;
                    let sy = y as isize + ky;
                    if sx >= 0 && sy >= 0 && sx < image.width as isize && sy < image.height as isize
                    {
                        let p = image.pixels[sy as usize * image.width as usize + sx as usize];
                        let m = mask(p);
                        for c in 0..4 {
                            sum[c] += f64::from(p[c]) * m;
                        }
                    }
                }
            }
            let source =
                image.pixels[y as usize * image.width as usize + x as usize].map(f64::from);
            let light = sum.map(|v| v / (span * span));
            let alpha = (source[3] + light[3] * amount).min(1.0);
            out.push([
                (source[0] + light[0] * amount).min(alpha) as f32,
                (source[1] + light[1] * amount).min(alpha) as f32,
                (source[2] + light[2] * amount).min(alpha) as f32,
                alpha as f32,
            ]);
        }
    }
    out
}

fn asymmetric_2d_fixture() -> Image {
    let pixels = (0..20)
        .map(|i| {
            let x = (i % 5) as f32;
            let y = (i / 5) as f32;
            let a = if i == 0 {
                0.0
            } else {
                0.18 + 0.13 * ((i * 7) % 6) as f32
            };
            if a == 0.0 {
                [0.0; 4]
            } else if i == 19 {
                [1.2, 0.9, 0.7, 1.0]
            } else {
                [
                    a * (0.08 + x * 0.11),
                    a * (0.05 + y * 0.12),
                    a * (0.09 + (x + 2.0 * y) * 0.04),
                    a,
                ]
            }
        })
        .collect();
    Image {
        role: ImageRole::Color,
        width: 5,
        height: 4,
        time: Time::new(7, 24).unwrap(),
        pixels,
    }
}

fn assert_glow_matches_independent(image: &Image, softness: f64, radius: f64) {
    let id = external_replacement_for_legacy_effect("glow").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[id]);
    let mut effect = glow(softness);
    effect.params.insert("radius".into(), radius);
    let expected = expected_glow_f64(image, &effect);
    registry.enable(&[id]);
    let mut actual = image.clone();
    gpu_effects::apply_effect(&mut actual, &effect, true, 32, &|| false).unwrap();
    assert_eq!(actual.pixels.len(), expected.len());
    for (index, (got, want)) in actual.pixels.iter().zip(&expected).enumerate() {
        for channel in 0..4 {
            assert!(
                (got[channel] - want[channel]).abs() < 2e-6,
                "softness={softness} radius={radius} pixel={index} channel={channel}: {} != {}",
                got[channel],
                want[channel]
            );
        }
    }
    assert_eq!(actual.time, image.time);
    registry.disable();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn external_glow_softness_matches_host_for_default_and_soft_knee_with_alpha_and_hdr() {
    let id = external_replacement_for_legacy_effect("glow").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[id]);

    for softness in [0.0, 0.4] {
        registry.disable();
        let mut host = image_fixture();
        effects::try_apply_precision(&mut host, &[glow(softness)], true).unwrap();

        registry.enable(&[id]);
        let mut gpu = image_fixture();
        gpu_effects::apply_effect(&mut gpu, &glow(softness), true, 32, &|| false).unwrap();
        for (actual, expected) in gpu
            .pixels
            .iter()
            .flatten()
            .zip(host.pixels.iter().flatten())
        {
            assert!(
                (actual - expected).abs() < 2e-6,
                "softness={softness}: GPU {actual} != host {expected}"
            );
        }
        assert_eq!(gpu.time, host.time);
    }

    registry.disable();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn glow_independent_2d_asymmetric_hdr_and_edge_oracle() {
    let image = asymmetric_2d_fixture();
    for (softness, radius) in [(0.0, 1.0), (0.4, 1.0), (0.65, 2.0)] {
        assert_glow_matches_independent(&image, softness, radius);
    }
}
