use aetherflow_headless::{
    document::Time,
    effects, gpu_effects,
    gpu_frame::GpuFrame,
    render::{Image, ImageRole},
};

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

const ID: &str = "com.aetherflow.builtin.fast-box-blur";

fn average(line: &[[f32; 4]], at: usize, radius: usize, repeat: bool) -> [f32; 4] {
    let mut sum = [0.0f64; 4];
    for index in at as isize - radius as isize..=at as isize + radius as isize {
        if !repeat && !(0..line.len() as isize).contains(&index) {
            continue;
        }
        let pixel = line[index.clamp(0, line.len() as isize - 1) as usize];
        for (sum, value) in sum.iter_mut().zip(pixel) {
            *sum += f64::from(value);
        }
    }
    sum.map(|value| (value / (2 * radius + 1) as f64) as f32)
}

fn reference(
    input: &Image,
    radius: f32,
    passes: usize,
    axes: usize,
    repeat: bool,
) -> Vec<[f32; 4]> {
    let mut pixels = input.pixels.clone();
    let (width, height) = (input.width as usize, input.height as usize);
    let lo = radius.floor() as usize;
    for _ in 0..passes {
        for axis in [1, 2] {
            if axes != 0 && axes != axis {
                continue;
            }
            let (lines, length, stride) = if axis == 1 {
                (height, width, 1)
            } else {
                (width, height, width)
            };
            for line_index in 0..lines {
                let start = if axis == 1 {
                    line_index * width
                } else {
                    line_index
                };
                let line: Vec<_> = (0..length).map(|i| pixels[start + i * stride]).collect();
                for i in 0..length {
                    let a = average(&line, i, lo, repeat);
                    let b = average(&line, i, lo + 1, repeat);
                    pixels[start + i * stride] =
                        std::array::from_fn(|c| a[c] + (b[c] - a[c]) * radius.fract());
                }
            }
        }
    }
    pixels
}

#[test]
#[ignore = "requires native GPU and the enrolled Fast Box Blur package"]
fn fast_box_blur_matches_an_independent_oracle_for_fractional_radii_and_edges() {
    let registry = gpu_test_support::GpuRegistry::new(&[ID]);
    registry.enable(&[ID]);
    let image = Image {
        width: 5,
        height: 3,
        role: ImageRole::Color,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..15)
            .map(|i| {
                let a = [0., 0.23, 0.49, 1.][i % 4];
                [a * (i % 3) as f32 / 2., a * 0.6, a * 0.2, a]
            })
            .collect(),
    };
    let frame = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = effects::default_effect(ID);
    for (radius, iterations, axes, repeat) in [
        (0., 3, 0, false),
        (0.5, 1, 1, false),
        (2., 3, 2, false),
        (2.75, 4, 0, true),
        (50., 1, 0, true),
    ] {
        effect.amount = f64::from(radius);
        effect.params.insert("iterations".into(), iterations as f64);
        effect.params.insert("dimensions".into(), axes as f64);
        effect
            .params
            .insert("repeat_edge".into(), f64::from(u8::from(repeat)));
        let (actual, report) = gpu_effects::apply_chain_frame(
            &frame,
            std::slice::from_ref(&effect),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        let expected_passes = if radius == 0. {
            1
        } else {
            iterations * if axes == 0 { 2 } else { 1 }
        };
        assert_eq!(report.effect_passes as usize, expected_passes);
        for (actual, expected) in actual
            .readback_image()
            .unwrap()
            .pixels
            .into_iter()
            .zip(reference(&image, radius, iterations, axes, repeat))
        {
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| (a - b).abs() < 3e-6),
                "{actual:?} differs from {expected:?}"
            );
        }
    }
    effect.params.insert("iterations".into(), 5.);
    assert!(!effects::valid(&effect));
}
