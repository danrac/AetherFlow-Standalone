#[path = "gpu_test_support.rs"]
mod gpu_test_support;
use aetherflow_headless::{document::Time, editor, effects, render};
fn image() -> render::Image {
    render::Image {
        role: Default::default(),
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
fn camera_tracker_analysis_effect_does_not_change_layer_pixels() {
    let mut image = image();
    image.pixels.fill([0.15, 0.3, 0.45, 0.75]);
    let original = image.pixels.clone();
    let tracker = effects::default_effect("camera_tracker");
    effects::apply(&mut image, &[tracker]);
    assert_eq!(image.pixels, original);
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn particle_system_is_visible_through_layer_effect_and_survives_reopen() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["com.aetherflow.builtin.particles"]);
    _gpu_registry.enable(&["com.aetherflow.builtin.particles"]);
    let mut doc = editor::blank();
    doc.composition_mut().width = 48;
    doc.composition_mut().height = 32;
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = None;
    layer.position = [0.0, 0.0];
    layer.size = [48.0, 32.0];
    layer.tracks.clear();
    layer.color_linear = [0.1, 0.2, 0.3, 1.0];
    let mut effect = effects::default_effect("particles");
    effect.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emitter_shape", 0.0),
            ("emitter_x", 0.0),
            ("emitter_y", 0.0),
            ("emission_mode", 1.0),
            ("burst_count", 1.0),
            ("burst_time", 0.0),
            ("lifetime", 1.0),
            ("velocity_x", 0.0),
            ("velocity_y", 0.0),
            ("sprite_size", 2.0),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value)),
    );
    layer.effects = vec![effect];
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "color-effects.v1");
    doc.validate().unwrap();
    let reopened: aetherflow_headless::document::Document =
        serde_json::from_slice(&serde_json::to_vec(&doc).unwrap()).unwrap();
    let rendered = render::at_frame(&reopened, 0).unwrap();
    assert_eq!(rendered.pixels[16 * 48 + 24], [1.0; 4]);
    assert_eq!(rendered.pixels[0], [0.0; 4]);
}

#[test]
fn plugin_api_color_gain_is_an_editable_layer_effect_and_preserves_alpha() {
    let plugin_id = "studio.aetherflow.color-gain";
    assert!(effects::CATALOG.iter().any(|(id, name, category)| {
        *id == plugin_id && *name == "Color Gain" && *category == "Color"
    }));
    let mut effect = effects::default_effect(plugin_id);
    assert!(effects::valid(&effect));
    assert_eq!(*effects::range(plugin_id).start(), 0.0);
    assert_eq!(*effects::range(plugin_id).end(), 4.0);
    effect.amount = 2.0;
    let mut image = image();
    image.pixels.fill([0.1, 0.2, 0.3, 0.5]);
    effects::apply(&mut image, &[effect]);
    assert_eq!(image.pixels[0], [0.2, 0.4, 0.5, 0.5]);
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn plugin_api_invert_is_manifest_backed_and_renders_premultiplied_pixels() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["studio.aetherflow.invert"]);
    _gpu_registry.enable(&["studio.aetherflow.invert"]);
    let plugin_id = "studio.aetherflow.invert";
    assert!(effects::CATALOG.iter().any(|(id, name, category)| {
        *id == plugin_id && *name == "Invert" && *category == "Color"
    }));
    let mut effect = effects::default_effect(plugin_id);
    assert!(effects::valid(&effect));
    assert_eq!(effect.amount, 1.0);
    assert_eq!(*effects::range(plugin_id).start(), 0.0);
    assert_eq!(*effects::range(plugin_id).end(), 1.0);

    let mut doc = editor::demo();
    doc.composition_mut().width = 16;
    doc.composition_mut().height = 16;
    doc.composition_mut().layers.truncate(1);
    let layer_id = doc.composition().layers[0].id.clone();
    doc.composition_mut().layer_order = vec![layer_id];
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = None;
    layer.position = [0., 0.];
    layer.size = [16., 16.];
    layer.tracks.clear();
    layer.color_linear = [0.1, 0.2, 0.3, 0.5];
    layer.effects.clear();
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "color-effects.v1");

    effect.amount = 1.0;
    doc.composition_mut().layers[0].effects.push(effect);
    doc.validate().unwrap();
    let reopened: aetherflow_headless::document::Document =
        serde_json::from_slice(&serde_json::to_vec(&doc).unwrap()).unwrap();
    let rendered = render::at_frame(&reopened, 0).unwrap();
    let pixel = rendered.pixels[8 * 16 + 8];
    assert!((pixel[0] - 0.45).abs() < 1e-5, "{pixel:?}");
    assert!((pixel[1] - 0.4).abs() < 1e-5, "{pixel:?}");
    assert!((pixel[2] - 0.35).abs() < 1e-5, "{pixel:?}");
    assert!((pixel[3] - 0.5).abs() < 1e-5, "{pixel:?}");
}

#[test]
fn plugin_api_color_suite_matches_independent_linear_rgb_values() {
    let cases = [
        ("studio.aetherflow.exposure", 1.0, [0.2, 0.4, 0.5]),
        (
            "studio.aetherflow.grayscale",
            1.0,
            [0.18596, 0.18596, 0.18596],
        ),
        ("studio.aetherflow.contrast", 2.0, [0.0, 0.15, 0.35]),
        (
            "studio.aetherflow.saturation",
            0.0,
            [0.18596, 0.18596, 0.18596],
        ),
        ("studio.aetherflow.hue", 120.0, [0.3, 0.1, 0.2]),
    ];
    for (plugin_id, amount, expected_rgb) in cases {
        assert!(aetherflow_headless::plugin_api::bundled_manifest(plugin_id).is_some());
        let mut effect = effects::default_effect(plugin_id);
        assert!(effects::valid(&effect));
        effect.amount = amount;
        let mut image = image();
        image.pixels.fill([0.1, 0.2, 0.3, 0.5]);
        effects::apply(&mut image, &[effect]);
        for (actual, expected) in image.pixels[0][..3].iter().zip(expected_rgb) {
            assert!(
                (f64::from(*actual) - expected).abs() < 1e-5,
                "{plugin_id}: {actual} != {expected}"
            );
        }
        assert_eq!(image.pixels[0][3], 0.5);
    }
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn plugin_api_tint_and_curves_use_manifest_parameters_in_real_renders() {
    let _gpu_registry =
        gpu_test_support::GpuRegistry::new(&["studio.aetherflow.tint", "studio.aetherflow.curves"]);
    _gpu_registry.enable(&["studio.aetherflow.tint", "studio.aetherflow.curves"]);
    let cases = [
        (
            "studio.aetherflow.tint",
            vec![],
            [0.09298, 0.09298, 0.09298],
        ),
        (
            "studio.aetherflow.curves",
            vec![("shadow", 0.25), ("mid", 1.0), ("light", 0.75)],
            [0.05, 0.1, 0.2],
        ),
    ];
    for (plugin_id, parameters, expected_rgb) in cases {
        let mut effect = effects::default_effect(plugin_id);
        for (id, value) in parameters {
            effect.params.insert(id.into(), value);
        }
        assert!(effects::valid(&effect));
        let mut document = editor::demo();
        document.composition_mut().width = 16;
        document.composition_mut().height = 16;
        document.composition_mut().layers.truncate(1);
        let layer_id = document.composition().layers[0].id.clone();
        document.composition_mut().layer_order = vec![layer_id];
        let layer = &mut document.composition_mut().layers[0];
        layer.source = None;
        layer.position = [0., 0.];
        layer.size = [16., 16.];
        layer.tracks.clear();
        layer.color_linear = [0.1, 0.2, 0.3, 0.5];
        layer.effects = vec![effect];
        editor::feature(&mut document, "image-effects.v1");
        editor::feature(&mut document, "color-effects.v1");
        document.validate().unwrap();

        let reopened: aetherflow_headless::document::Document =
            serde_json::from_slice(&serde_json::to_vec(&document).unwrap()).unwrap();
        let image = render::at_frame(&reopened, 0).unwrap();
        let pixel = image.pixels[8 * 16 + 8];
        for (actual, expected) in pixel[..3].iter().zip(expected_rgb) {
            assert!(
                (f64::from(*actual) - expected).abs() < 1e-5,
                "{plugin_id}: {pixel:?}"
            );
        }
        assert!((pixel[3] - 0.5).abs() < 1e-6);
    }

    let mut invalid = effects::default_effect("studio.aetherflow.curves");
    invalid.params.insert("notDeclared".into(), 0.5);
    assert!(!effects::valid(&invalid));
    invalid.params.clear();
    invalid.params.insert("mid".into(), 1.1);
    assert!(!effects::valid(&invalid));
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn plugin_api_color_gain_runs_through_saved_composition_layers() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["studio.aetherflow.color-gain"]);
    _gpu_registry.enable(&["studio.aetherflow.color-gain"]);
    let mut doc = editor::demo();
    doc.composition_mut().width = 16;
    doc.composition_mut().height = 16;
    doc.composition_mut().layers.truncate(1);
    let layer_id = doc.composition().layers[0].id.clone();
    doc.composition_mut().layer_order = vec![layer_id];
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = None;
    layer.position = [0., 0.];
    layer.size = [16., 16.];
    layer.tracks.clear();
    layer.color_linear = [0.1, 0.2, 0.3, 0.5];
    layer.effects.clear();
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "color-effects.v1");

    let untreated = render::at_frame(&doc, 0).unwrap();
    let mut gain = effects::default_effect("studio.aetherflow.color-gain");
    gain.amount = 2.;
    doc.composition_mut().layers[0].effects.push(gain);
    doc.validate().unwrap();
    let encoded = serde_json::to_vec(&doc).unwrap();
    let reopened: aetherflow_headless::document::Document =
        serde_json::from_slice(&encoded).unwrap();
    let rendered = render::at_frame(&reopened, 0).unwrap();

    assert_ne!(untreated.pixels, rendered.pixels);
    let pixel = rendered.pixels[8 * 16 + 8];
    assert!((pixel[0] - 0.1).abs() < 1e-5, "{pixel:?}");
    assert!((pixel[1] - 0.2).abs() < 1e-5, "{pixel:?}");
    assert!((pixel[2] - 0.3).abs() < 1e-5, "{pixel:?}");
    assert!((pixel[3] - 0.5).abs() < 1e-5, "{pixel:?}");
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn animated_gradient_color_keys_survive_reopen_and_change_rendered_pixels() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["com.aetherflow.builtin.gradient"]);
    _gpu_registry.enable(&["com.aetherflow.builtin.gradient"]);
    let mut doc = editor::demo();
    doc.composition_mut().width = 16;
    doc.composition_mut().height = 16;
    doc.composition_mut().layers.truncate(1);
    let layer_id = doc.composition().layers[0].id.clone();
    doc.composition_mut().layer_order = vec![layer_id];
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = None;
    layer.position = [0., 0.];
    layer.size = [16., 16.];
    layer.tracks.clear();
    layer.effects.clear();

    let mut gradient = effects::default_effect("gradient");
    gradient.params.insert("redB".into(), 0.0);
    gradient.params.insert("greenB".into(), 0.0);
    gradient.params.insert("blueB".into(), 0.0);
    for (id, start, end) in [
        ("redA", 1.0, 0.0),
        ("greenA", 0.0, 1.0),
        ("blueA", 0.0, 0.0),
    ] {
        gradient.animation.insert(
            id.into(),
            aetherflow_headless::document::Track {
                property: id.into(),
                interpolation: "linear".into(),
                keys: vec![
                    aetherflow_headless::document::Key {
                        time: Time { num: 0, den: 1 },
                        value: serde_json::json!(start),
                        tangents: None,
                    },
                    aetherflow_headless::document::Key {
                        time: Time { num: 2, den: 24 },
                        value: serde_json::json!(end),
                        tangents: None,
                    },
                ],
            },
        );
    }
    doc.composition_mut().layers[0].effects.push(gradient);
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "color-effects.v1");
    doc.validate().unwrap();

    let encoded = serde_json::to_vec(&doc).unwrap();
    let reopened: aetherflow_headless::document::Document =
        serde_json::from_slice(&encoded).unwrap();
    let frame0 = render::at_frame(&reopened, 0).unwrap();
    let frame1 = render::at_frame(&reopened, 1).unwrap();
    let frame2 = render::at_frame(&reopened, 2).unwrap();
    let center = |image: &render::Image| image.pixels[8 * 16 + 8];
    let first = center(&frame0);
    let middle = center(&frame1);
    let last = center(&frame2);
    assert!((first[0] - 0.5).abs() < 1e-5, "{first:?}");
    assert!(first[1].abs() < 1e-5, "{first:?}");
    assert!((middle[0] - 0.25).abs() < 1e-5, "{middle:?}");
    assert!((middle[1] - 0.25).abs() < 1e-5, "{middle:?}");
    assert!(last[0].abs() < 1e-5, "{last:?}");
    assert!((last[1] - 0.5).abs() < 1e-5, "{last:?}");
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn effect_order_and_disable_affect_actual_composition_output() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&[
        "com.aetherflow.builtin.gradient",
        "studio.aetherflow.invert",
    ]);
    _gpu_registry.enable(&[
        "com.aetherflow.builtin.gradient",
        "studio.aetherflow.invert",
    ]);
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
