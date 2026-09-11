use aetherflow_headless::{
    document::{Document, Key, TemporalTangents, Time, Track},
    editor, evaluate, render,
    session::{Command, Session},
};
fn track() -> Track {
    Track {
        property: "opacity".into(),
        interpolation: "weighted".into(),
        keys: vec![
            Key {
                time: Time::new(0, 1).unwrap(),
                value: 0.into(),
                tangents: Some(TemporalTangents {
                    outgoing: [0.8, 0.1],
                    ..Default::default()
                }),
            },
            Key {
                time: Time::new(1, 1).unwrap(),
                value: 1.into(),
                tangents: Some(TemporalTangents {
                    incoming: [0.2, 0.4],
                    ..Default::default()
                }),
            },
        ],
    }
}
fn fixture() -> Document {
    let mut d = editor::demo();
    editor::feature(&mut d, "weighted-tangents.v1");
    editor::feature(&mut d, "eased-tracks.v1");
    d.composition_mut().fps = Time::new(40, 1).unwrap();
    d.composition_mut().layers[0].tracks = vec![track()];
    d.validate().unwrap();
    d
}
#[test]
fn cubic_time_is_inverted_and_value_uses_independent_weights() {
    // At Bezier parameter 1/2, x=0.725 and y=0.3875 by Bernstein coefficients.
    let t = track();
    let value = evaluate::sample(&t, Time::new(29, 40).unwrap())
        .unwrap()
        .as_f64()
        .unwrap();
    assert!((value - 31. / 80.).abs() < 1e-12);
    assert_eq!(
        evaluate::sample(&t, Time::new(0, 1).unwrap()).unwrap(),
        serde_json::json!(0)
    );
    assert_eq!(
        evaluate::sample(&t, Time::new(1, 1).unwrap()).unwrap(),
        serde_json::json!(1)
    );
    for i in 0..=100 {
        assert!((0.0..=1.0).contains(&evaluate::weighted_progress(
            i as f64 / 100.,
            [1., 0.],
            [1., 1.]
        )));
    }
}
#[test]
fn weighted_render_matches_independently_calculated_static_frame() {
    let d = fixture();
    let mut expected = d.clone();
    expected.composition_mut().layers[0].tracks.clear();
    expected.composition_mut().layers[0].opacity = 31. / 80.;
    assert_eq!(
        render::at_frame(&d, 29).unwrap().pixels,
        render::at_frame(&expected, 29).unwrap().pixels
    );
}
#[test]
fn serialized_handles_validate_and_undo_preserves_them() {
    let d = fixture();
    let bytes = serde_json::to_vec(&d).unwrap();
    let reloaded = Document::parse(&bytes).unwrap();
    assert_eq!(reloaded, d);
    let mut session = Session::new(d.clone()).unwrap();
    let layer = &d.composition().layers[0];
    let cmd = editor::property(
        layer,
        "opacity",
        serde_json::json!(0.2),
        Time::new(0, 1).unwrap(),
        true,
    );
    session.apply(session.revision(), &[cmd]).unwrap();
    assert_eq!(
        session.snapshot().document.composition().layers[0].tracks[0].keys[0].tangents,
        track().keys[0].tangents
    );
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, d);
    let mut bad = d.clone();
    bad.required_features
        .retain(|f| f != "weighted-tangents.v1");
    assert!(bad.validate().is_err());
    for invalid in [-0.1, 1.1, f64::NAN] {
        let mut bad = d.clone();
        bad.composition_mut().layers[0].tracks[0].keys[0]
            .tangents
            .as_mut()
            .unwrap()
            .outgoing[0] = invalid;
        assert!(bad.validate().is_err());
        let revision = session.revision();
        assert!(session
            .apply(revision, &[Command::ReplaceDocument { document: bad }])
            .is_err());
        assert_eq!(revision, session.revision());
    }
}
