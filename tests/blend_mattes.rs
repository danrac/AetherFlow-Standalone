use aetherflow_headless::{
    document::{Document, Time, TrackMatte},
    editor, render,
    session::{Command, Session},
};
fn scene() -> Document {
    let mut d = editor::blank();
    editor::feature(&mut d, "blend-mattes.v1");
    let c = d.composition_mut();
    c.width = 1;
    c.height = 1;
    let mut bottom = c.layers[0].clone();
    bottom.id = "bottom".into();
    bottom.source = None;
    bottom.position = [0., 0.];
    bottom.size = [1., 1.];
    bottom.tracks.clear();
    bottom.color_linear = [0.2, 0.4, 0.8, 1.];
    bottom.opacity = 1.;
    bottom.transform = Default::default();
    let mut top = bottom.clone();
    top.id = "top".into();
    top.color_linear = [0.8, 0.2, 0.4, 1.];
    c.layers = vec![bottom, top];
    c.layer_order = vec!["bottom".into(), "top".into()];
    d
}
fn expect(d: &Document, expected: [f32; 4]) {
    let p = render::at_frame(d, 0).unwrap().pixels[0];
    for i in 0..4 {
        assert!(
            (p[i] - expected[i]).abs() < 0.00001,
            "channel {i}: {p:?} != {expected:?}"
        );
    }
}
#[test]
fn blend_modes_match_independent_linear_light_values() {
    for (mode, rgb) in [
        ("normal", [0.8, 0.2, 0.4]),
        ("multiply", [0.16, 0.08, 0.32]),
        ("screen", [0.84, 0.52, 0.88]),
        ("overlay", [0.32, 0.16, 0.76]),
        ("add", [1., 0.6, 1.]),
        ("subtract", [0., 0.2, 0.4]),
        ("difference", [0.6, 0.2, 0.4]),
        ("darken", [0.2, 0.2, 0.4]),
        ("lighten", [0.8, 0.4, 0.8]),
    ] {
        let mut d = scene();
        d.composition_mut().layers[1].blend = mode.into();
        expect(&d, [rgb[0], rgb[1], rgb[2], 1.]);
    }
    let mut d = scene();
    d.composition_mut().layers[0].opacity = 0.25;
    d.composition_mut().layers[1].opacity = 0.5;
    d.composition_mut().layers[1].blend = "multiply".into();
    expect(&d, [0.345, 0.135, 0.29, 0.625]);
}
#[test]
fn matte_channels_inversion_hidden_sources_and_transparent_edges() {
    for (mode, alpha) in [
        ("alpha", 0.5),
        ("alpha-inverted", 0.5),
        ("luma", 0.25),
        ("luma-inverted", 0.75),
    ] {
        let mut d = scene();
        let c = d.composition_mut();
        c.layers[0].color_linear = [0.5, 0.5, 0.5, 0.5];
        c.layers[0].visible = false;
        c.layers[1].matte = Some(TrackMatte {
            layer: "bottom".into(),
            mode: mode.into(),
        });
        expect(&d, [0.8 * alpha, 0.2 * alpha, 0.4 * alpha, alpha]);
        let reloaded = Document::parse(&d.serialize().unwrap()).unwrap();
        assert_eq!(reloaded, d);
        d.composition_mut().layers[0].position = [2., 0.];
        let a = if mode.ends_with("inverted") { 1. } else { 0. };
        expect(&d, [0.8 * a, 0.2 * a, 0.4 * a, a]);
    }
}
#[test]
fn matte_uses_animated_transform_and_rejects_cycles_atomically() {
    let mut d = scene();
    d.composition_mut().width = 2;
    let c = d.composition_mut();
    c.fps = Time::new(1, 1).unwrap();
    c.duration = Time::new(2, 1).unwrap();
    c.layers[1].size = [2., 1.];
    c.layers[0].color_linear = [1.; 4];
    c.layers[0].visible = false;
    c.layers[1].matte = Some(TrackMatte {
        layer: "bottom".into(),
        mode: "alpha".into(),
    });
    c.layers[0].tracks = vec![aetherflow_headless::document::Track {
        property: "position".into(),
        interpolation: "linear".into(),
        keys: vec![
            aetherflow_headless::document::Key {
                tangents: None,
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!([0, 0]),
            },
            aetherflow_headless::document::Key {
                tangents: None,
                time: Time::new(1, 1).unwrap(),
                value: serde_json::json!([1, 0]),
            },
        ],
    }];
    let image = render::at_frame(&d, 1).unwrap();
    assert_eq!(image.pixels[0], [0.; 4]);
    assert_eq!(image.pixels[1], [0.8, 0.2, 0.4, 1.]);
    let mut session = Session::new(d.clone()).unwrap();
    let mut invalid = d.clone();
    invalid.composition_mut().layers[0].matte = Some(TrackMatte {
        layer: "top".into(),
        mode: "alpha".into(),
    });
    assert!(session
        .apply(
            session.revision(),
            &[Command::ReplaceDocument { document: invalid }]
        )
        .is_err());
    assert_eq!(session.snapshot().document, d);
}
#[test]
fn matte_source_visibility_is_independent_of_its_mask_contribution() {
    let mut d = scene();
    let c = d.composition_mut();
    c.layers[0].color_linear = [1.; 4];
    c.layers[0].visible = false;
    c.layers[1].opacity = 0.5;
    c.layers[1].matte = Some(TrackMatte {
        layer: "bottom".into(),
        mode: "alpha".into(),
    });
    expect(&d, [0.4, 0.1, 0.2, 0.5]);
    d.composition_mut().layers[0].visible = true;
    expect(&d, [0.9, 0.6, 0.7, 1.]);
}
