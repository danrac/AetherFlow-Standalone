use aetherflow_headless::{
    chroma,
    document::{Key, Time, Track},
    editor, effects, luma, render,
    session::{Command, Session},
    storage,
};
#[test]
fn linear_luminance_alpha_hdr_and_refinement_contract() {
    let mut e = effects::default_effect("luma_key");
    e.params.insert("lower".into(), 0.2);
    e.params.insert("upper".into(), 4.);
    e.params.insert("softness".into(), 0.2);
    assert_eq!(luma::raw([0., 0., 0., 1.], &e), 0.);
    assert!((luma::raw([0.1, 0.1, 0.1, 1.], &e) - 0.5).abs() < 1e-6);
    assert_eq!(luma::raw([2., 2., 2., 1.], &e), 1.);
    assert_eq!(luma::raw([0.; 4], &e), 0.);
    let p = [1., 0.5, 0.25, 0.5];
    let m = luma::raw(p, &e);
    assert_eq!(chroma::finish(p, m, m, &e), p);
    e.params.insert("invert".into(), 1.);
    assert_eq!(luma::raw([2., 2., 2., 1.], &e), 0.);
    for (black, white, grow, feather) in [(0., 1., 0., 0.), (1., 0., -2., 3.), (0.5, 0.5, 3., 2.)] {
        e.params.extend([
            ("black".into(), black),
            ("white".into(), white),
            ("grow".into(), grow),
            ("feather".into(), feather),
        ]);
        let mut image = render::Image {
            role: Default::default(),
            width: 8,
            height: 1,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![[0.1, 0.1, 0.1, 0.5]; 8],
        };
        chroma::apply_cpu(&mut image, &e);
        assert!(image.pixels.iter().flatten().all(|v| v.is_finite()));
        assert!(image.pixels.iter().all(|p| p[3] <= 0.5));
    }
    e.amount = 0.;
    let original = render::Image {
        role: Default::default(),
        width: 1,
        height: 1,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![p],
    };
    let mut bypass = original.clone();
    chroma::apply_cpu(&mut bypass, &e);
    assert_eq!(bypass.pixels, original.pixels);
}
#[test]
fn luma_animation_persistence_and_undo_use_normal_effect_commands() {
    let doc = editor::blank();

    let mut e = effects::default_effect("luma_key");
    e.animation.insert(
        "lower".into(),
        Track {
            property: "lower".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: 0.2.into(),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: 0.8.into(),
                    tangents: None,
                },
            ],
        },
    );
    assert!(
        (effects::parameter(&effects::animated(&e, Time::new(1, 2).unwrap()), "lower") - 0.5).abs()
            < 1e-9
    );
    let mut next = doc.clone();
    next.composition_mut().layers[0].effects = vec![e];
    editor::feature(&mut next, "image-effects.v1");
    editor::feature(&mut next, "color-effects.v1");
    let mut session = Session::new(doc.clone()).unwrap();
    session
        .apply(
            session.revision(),
            &[Command::ReplaceDocument { document: next }],
        )
        .unwrap();
    let changed = session.snapshot().document;
    assert_eq!(
        storage::parse_project(&changed.serialize().unwrap()).unwrap(),
        changed
    );
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, doc);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, changed);
}
