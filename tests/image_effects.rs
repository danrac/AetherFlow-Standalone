use aetherflow_headless::{document::Time, editor, effects, render};
fn image() -> render::Image {
    render::Image {
        width: 5,
        height: 5,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.; 4]; 25],
    }
}
#[test]
fn blur_spreads_coverage_with_independent_box_kernel() {
    let mut image = image();
    image.pixels[12] = [1.; 4];
    let mut blur = effects::default_effect("blur");
    blur.amount = 1.;
    effects::apply(&mut image, &[blur]);
    for y in 0..5 {
        for x in 0..5 {
            let expected = if (1..=3).contains(&x) && (1..=3).contains(&y) {
                1. / 9.
            } else {
                0.
            };
            assert!((image.pixels[y * 5 + x][3] - expected).abs() < 1e-6);
        }
    }
}
#[test]
fn all_effects_are_deterministic_bounded_and_validate_parameters() {
    for &(kind, _, _) in effects::CATALOG {
        let e = effects::default_effect(kind);
        assert!(effects::valid(&e));
        let mut a = image();
        a.pixels.fill([0.1, 0.2, 0.3, 0.5]);
        let mut b = image();
        b.pixels = a.pixels.clone();
        effects::apply(&mut a, std::slice::from_ref(&e));
        effects::apply(&mut b, std::slice::from_ref(&e));
        assert_eq!(a.pixels, b.pixels);
        for p in a.pixels {
            assert!(
                p.iter()
                    .all(|c| c.is_finite() && *c >= -1e-6 && *c <= 1.00001),
                "{kind}: {p:?}"
            );
            assert!(p[..3].iter().all(|c| *c <= p[3] + 1e-5));
        }
        let mut invalid = e;
        invalid.params.insert("notAParameter".into(), 1.);
        assert!(!effects::valid(&invalid));
    }
}
#[test]
fn effect_order_and_disable_affect_actual_composition_output() {
    let mut doc = editor::demo();
    doc.composition_mut().width = 64;
    doc.composition_mut().height = 64;
    doc.composition_mut().layers.truncate(1);
    let id = doc.composition().layers[0].id.clone();
    doc.composition_mut().layer_order = vec![id];
    let l = &mut doc.composition_mut().layers[0];
    l.source = None;
    l.position = [10., 10.];
    l.size = [30., 30.];
    l.tracks.clear();
    l.effects = vec![
        effects::default_effect("gradient"),
        effects::default_effect("invert"),
    ];
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "color-effects.v1");
    doc.validate().unwrap();
    let before = render::at_frame(&doc, 0).unwrap();
    doc.composition_mut().layers[0].effects.swap(0, 1);
    let after = render::at_frame(&doc, 0).unwrap();
    assert_ne!(before.pixels, after.pixels);
    doc.composition_mut().layers[0]
        .effects
        .iter_mut()
        .for_each(|e| e.enabled = false);
    let disabled = render::at_frame(&doc, 0).unwrap();
    doc.composition_mut().layers[0].effects.clear();
    assert_eq!(disabled.pixels, render::at_frame(&doc, 0).unwrap().pixels);
}
