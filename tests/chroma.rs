#[path = "gpu_test_support.rs"]
mod gpu_test_support;
use aetherflow_headless::{
    chroma,
    document::{Effect, Time},
    effects,
    render::Image,
};
fn image(pixels: Vec<[f32; 4]>, width: u32) -> Image {
    Image {
        role: Default::default(),
        width,
        height: pixels.len() as u32 / width,
        time: Time::new(0, 1).unwrap(),
        pixels,
    }
}
fn effect(blue: bool) -> Effect {
    let mut e = effects::default_effect("chroma_key");
    if blue {
        e.params.insert("screenG".into(), 0.);
        e.params.insert("screenB".into(), 1.);
    }
    e
}
#[test]
fn alpha_color_edges_and_extremes() {
    for blue in [false, true] {
        let e = effect(blue);
        let screen = if blue {
            [0., 0., 1., 1.]
        } else {
            [0., 1., 0., 1.]
        };
        let mut im = image(
            vec![
                screen,
                [0.8, 0.1, 0.02, 1.],
                [0., 0., 0., 0.],
                [1.5, 0.1, 0.03, 0.5],
            ],
            4,
        );
        chroma::apply_cpu(&mut im, &e);
        assert_eq!(im.pixels[0], [0.; 4]);
        assert_eq!(im.pixels[1], [0.8, 0.1, 0.02, 1.]);
        assert_eq!(im.pixels[2], [0.; 4]);
        assert_eq!(im.pixels[3], [1.5, 0.1, 0.03, 0.5]);
        for brightness in [0.02, 0.1, 0.4, 0.8] {
            let mut p = screen;
            for c in &mut p[..3] {
                *c *= brightness;
            }
            assert_eq!(chroma::raw(p, &e), 0.);
        }
        let mut varied = e.clone();
        varied.params.insert("similarity".into(), 0.1);
        varied.params.insert("softness".into(), 0.7);
        let p = if blue {
            [0.05, 0.04, 0.2, 0.5]
        } else {
            [0.05, 0.2, 0.04, 0.5]
        };
        let raw = chroma::raw(p, &varied);
        assert!(raw > 0. && raw < 1.);
        let out = chroma::finish(p, raw, raw, &varied);
        assert!((out[3] - p[3] * raw).abs() < 1e-7);
        for bg in [[0., 0., 0.], [1., 1., 1.], [1., 0., 1.]] {
            for i in 0..3 {
                assert!((out[i] + bg[i] * (1. - out[3])).is_finite());
            }
        }
        for (a, b) in [(0.5, 0.5), (0.9, 0.1), (0., 1.)] {
            varied.params.insert("black".into(), a);
            varied.params.insert("white".into(), b);
            varied.params.insert("grow".into(), -16.);
            varied.params.insert("feather".into(), 16.);
            let mut im = image(vec![p; 12], 4);
            chroma::apply_cpu(&mut im, &varied);
            assert!(im.pixels.iter().flatten().all(|v| v.is_finite()));
            assert!(im.pixels.iter().all(|p| p[3] >= 0. && p[3] <= 0.5));
        }
        let original = vec![p; 4];
        let mut im = image(original.clone(), 2);
        varied.enabled = false;
        chroma::apply_cpu(&mut im, &varied);
        assert_eq!(im.pixels, original);
    }
}
#[test]
fn animation_roundtrip_uses_native_tracks() {
    use aetherflow_headless::{
        document::{Document, Key, Track},
        editor,
    };
    let mut e = effect(false);
    e.animation.insert(
        "similarity".into(),
        Track {
            property: "similarity".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: 0.1.into(),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: 0.5.into(),
                    tangents: None,
                },
            ],
        },
    );
    assert!(
        (effects::parameter(
            &effects::animated(&e, Time::new(1, 2).unwrap()),
            "similarity"
        ) - 0.3)
            .abs()
            < 1e-9
    );
    let mut d = editor::blank();
    d.composition_mut().layers[0].effects = vec![e];
    editor::feature(&mut d, "image-effects.v1");
    editor::feature(&mut d, "color-effects.v1");
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(), d);
}
#[test]
#[ignore = "requires native Metal or D3D12; run explicitly for evidence"]
fn real_gpu_matches_reference_and_composites_without_intermediate_readback() {
    use aetherflow_headless::gpu::Gpu;
    let mut g = Gpu::new().unwrap();
    // Animation is evaluated before bypass; a base mix of zero may animate on.
    let mut animated = effect(false);
    animated.amount = 0.;
    animated.animation.insert(
        "amount".into(),
        aetherflow_headless::document::Track {
            property: "amount".into(),
            interpolation: "linear".into(),
            keys: vec![aetherflow_headless::document::Key {
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!(1.),
                tangents: None,
            }],
        },
    );
    let green = image(vec![[0., 1., 0., 1.]; 16], 4);
    let actual = g
        .chroma_layers(
            4,
            4,
            green.time,
            [Ok((green, vec![animated, effect(false)]))],
        )
        .unwrap();
    assert!(actual.pixels.iter().all(|p| p[3] < 1e-6));
    for blue in [false, true] {
        for (grow, feather) in [(0., 0.), (-2., 3.), (3., 2.)] {
            let mut e = effect(blue);
            e.params.insert("grow".into(), grow);
            e.params.insert("feather".into(), feather);
            let pixels = (0..32 * 24)
                .map(|i| {
                    let a = if i % 17 == 0 { 0. } else { 0.7 };
                    let t = (i % 32) as f32 / 31.;
                    if blue {
                        [t * 0.4 * a, t * 0.05 * a, 0.7 * a, a]
                    } else {
                        [t * 0.4 * a, 0.7 * a, t * 0.05 * a, a]
                    }
                })
                .collect();
            let input = image(pixels, 32);
            let mut expected = input.clone();
            chroma::apply_cpu(&mut expected, &e);
            let actual = g
                .chroma_layers(32, 24, input.time, [Ok((input, vec![e]))])
                .unwrap();
            let max = expected
                .pixels
                .iter()
                .flatten()
                .zip(actual.pixels.iter().flatten())
                .map(|(a, b)| (a - b).abs())
                .fold(0f32, f32::max);
            assert!(max <= 3e-5, "max={max}");
        }
    }
}
#[test]
fn fine_foreground_and_noisy_screen_fixture() {
    for blue in [false, true] {
        let mut pixels = vec![];
        for y in 0..8 {
            for x in 0..8 {
                if x == 4 {
                    pixels.push([0.8, 0.02, 0.01, 1.]);
                } else {
                    let noise = ((x * 7 + y * 3) % 5) as f32 * 0.001;
                    pixels.push(if blue {
                        [noise, noise, 0.2 + noise, 1.]
                    } else {
                        [noise, 0.2 + noise, noise, 1.]
                    });
                }
            }
        }
        let mut input = image(pixels, 8);
        // This noisier plate needs an artist-adjusted threshold; default 0.12
        // intentionally preserves some of its less saturated screen pixels.
        let mut adjusted = effect(blue);
        adjusted.params.insert("similarity".into(), 0.25);
        chroma::apply_cpu(&mut input, &adjusted);
        for (i, p) in input.pixels.iter().enumerate() {
            assert!((p[3] - if i % 8 == 4 { 1. } else { 0. }).abs() < 1e-6);
        }
    }
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn effect_input_sampling_excludes_keyer_and_background() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["studio.aetherflow.invert"]);
    _gpu_registry.enable(&["studio.aetherflow.invert"]);
    use aetherflow_headless::{editor, render};
    let mut d = editor::demo();
    d.composition_mut().width = 4;
    d.composition_mut().height = 4;
    let id = d.composition().layer_order.last().unwrap().clone();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    l.source = None;
    l.position = [0., 0.];
    l.size = [4., 4.];
    l.opacity = 0.5;
    l.color_linear = [0., 1., 0., 1.];
    l.tracks.clear();
    l.effects = vec![effects::default_effect("invert"), effect(false)];
    let mut prefix = l.clone();
    prefix.effects.truncate(1);
    editor::feature(&mut d, "color-effects.v1");
    editor::feature(&mut d, "image-effects.v1");
    let input = render::effect_input(&d, &prefix, Time::new(0, 1).unwrap(), 0).unwrap();
    assert_eq!(input.pixels[0], [0.5, 0., 0.5, 0.5]);
    assert_eq!(
        chroma::straight(input.pixels[0]).map(chroma::encoded),
        [0.99999994, 0., 0.99999994]
    );
}
