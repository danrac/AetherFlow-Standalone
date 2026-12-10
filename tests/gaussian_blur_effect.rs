use aetherflow_headless::{
    document::Time,
    effects, gpu_effects,
    gpu_frame::GpuFrame,
    render::{Image, ImageRole},
};

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

const ID: &str = "com.aetherflow.builtin.gaussian-blur";

fn reference(input: &Image, sigma: f64, axes: u32, repeat_edge: bool) -> Vec<[f32; 4]> {
    let radius = (3. * sigma).ceil() as i32;
    let weights: Vec<_> = (-radius..=radius)
        .map(|i| (-f64::from(i).powi(2) / (2. * sigma * sigma)).exp())
        .collect();
    let normalization = weights.iter().sum::<f64>();
    let width = input.width as i32;
    let height = input.height as i32;
    let mut source = input.pixels.clone();
    for (index, (dx, dy)) in [(1, 0), (0, 1)].into_iter().enumerate() {
        if axes != 0 && axes != index as u32 + 1 {
            continue;
        }
        let mut dest = vec![[0.; 4]; source.len()];
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0.; 4];
                for (offset, weight) in (-radius..=radius).zip(&weights) {
                    let sx = x + dx * offset;
                    let sy = y + dy * offset;
                    if !repeat_edge && (!(0..width).contains(&sx) || !(0..height).contains(&sy)) {
                        continue;
                    }
                    let clamped = sy.clamp(0, height - 1) * width + sx.clamp(0, width - 1);
                    for (out, value) in sum.iter_mut().zip(source[clamped as usize]) {
                        *out += weight * f64::from(value);
                    }
                }
                dest[(y * width + x) as usize] = sum.map(|value| (value / normalization) as f32);
            }
        }
        source = dest;
    }
    source
}

#[test]
#[ignore = "requires native GPU and the enrolled Gaussian Blur package"]
fn gaussian_blur_matches_independent_oracle_for_axes_edges_and_alpha() {
    let registry = gpu_test_support::GpuRegistry::new(&[ID]);
    registry.enable(&[ID]);
    let input = Image {
        width: 5,
        height: 3,
        role: ImageRole::Color,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..15)
            .map(|i| {
                let alpha = [0., 0.3, 0.75, 1.][i % 4];
                [
                    alpha * (i % 3) as f32 * 0.3,
                    alpha * 0.2,
                    alpha * 0.4,
                    alpha,
                ]
            })
            .collect(),
    };
    let resident = GpuFrame::upload_image(&input, 32, true).unwrap();
    let render = |effect: &_| {
        let (result, report) = gpu_effects::apply_chain_frame(
            &resident,
            std::slice::from_ref(effect),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        result.readback_image().unwrap().pixels
    };
    let mut effect = effects::default_effect(ID);
    assert_eq!(render(&effect), input.pixels);
    effect.amount = 2.5;
    for axes in 0..=2 {
        for repeat in [false, true] {
            effect.params.insert("dimensions".into(), f64::from(axes));
            effect
                .params
                .insert("repeat_edge".into(), f64::from(u8::from(repeat)));
            let actual = render(&effect);
            for (a, b) in actual.iter().zip(reference(&input, 1.25, axes, repeat)) {
                assert!(
                    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-6),
                    "{a:?} != {b:?}"
                );
            }
        }
    }
    effect.amount = 50.01;
    assert!(!effects::valid(&effect));
}
