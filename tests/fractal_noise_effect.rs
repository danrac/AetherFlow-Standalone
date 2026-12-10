use aetherflow_headless::{
    document::{Effect, Time},
    effects, gpu_effects,
    render::{Image, ImageRole},
};

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

const ID: &str = "com.aetherflow.builtin.fractal-noise";

fn render(effect: &Effect, frame: i64) -> Vec<[f32; 4]> {
    let mut image = Image {
        width: 53,
        height: 29,
        time: Time::new(frame, 24).unwrap(),
        role: ImageRole::Color,
        pixels: (0..53 * 29)
            .map(|i| {
                let a = [0., 0.5, 1.][i % 3];
                [0.2 * a, 0.4 * a, 0.8 * a, a]
            })
            .collect(),
    };
    gpu_effects::apply_effect(&mut image, effect, true, 32, &|| false).unwrap();
    image.pixels
}

#[test]
#[ignore = "requires native GPU and the enrolled Fractal Noise package"]
fn fractal_noise_keeps_alpha_and_is_static_seeded_and_periodic() {
    let registry = gpu_test_support::GpuRegistry::new(&[ID]);
    registry.enable(&[ID]);

    let mut effect = effects::default_effect(ID);
    let baseline = render(&effect, 0);
    assert_eq!(baseline, render(&effect, 48));
    for (index, pixel) in baseline.iter().enumerate() {
        assert!(pixel.iter().all(|channel| channel.is_finite()));
        assert_eq!(pixel[3], [0., 0.5, 1.][index % 3]);
        assert_eq!(pixel[0], pixel[1]);
        assert_eq!(pixel[0], pixel[2]);
    }
    assert!(baseline
        .iter()
        .filter(|p| p[3] == 1.)
        .any(|p| (p[0] - baseline[2][0]).abs() > 0.01));
    effect.params.insert("seed".into(), 5.);
    assert_ne!(baseline, render(&effect, 0));

    effect.params.insert("evolution".into(), 90.);
    let evolved = render(&effect, 0);
    effect.params.insert("evolution".into(), 180.);
    assert_ne!(evolved, render(&effect, 0));
    effect.params.insert("cycle_enabled".into(), 1.);
    effect.params.insert("cycle".into(), 2.);
    effect.params.insert("evolution".into(), 90.);
    let cycle_start = render(&effect, 0);
    effect.params.insert("evolution".into(), 810.);
    assert_eq!(cycle_start, render(&effect, 0));

    effect.params.insert("contrast".into(), 0.);
    effect.params.insert("brightness".into(), 25.);
    effect.params.insert("opacity".into(), 50.);
    for (index, pixel) in render(&effect, 0).iter().enumerate() {
        let a = [0., 0.5, 1.][index % 3];
        let expected = [0.475 * a, 0.575 * a, 0.775 * a, a];
        assert!(pixel
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-6));
    }
    effect.params.insert("complexity".into(), 21.);
    assert!(!effects::valid(&effect));
}
