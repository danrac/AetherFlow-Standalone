use aetherflow_headless::{
    document::{Document, Time},
    editor,
    modifiers::{self, Modifier},
    parenting, render,
    session::{Command, Session},
};
fn fixture() -> Document {
    let mut d = editor::blank();
    d.required_features.push("layer-modifiers.v1".into());
    let c = d.composition_mut();
    c.width = 64;
    c.height = 64;
    let mut l = c.layers[0].clone();
    l.position = [10., 10.];
    l.size = [4., 4.];
    l.tracks.clear();
    l.color_linear = [1., 0., 0., 1.];
    l.opacity = 1.;
    l.transform = Default::default();
    l.effects.clear();
    c.layer_order = vec![l.id.clone()];
    c.layers = vec![l];
    d
}
#[test]
fn array_renders_persists_and_undo_restores_authored_layer() {
    let original = fixture();
    let mut d = original.clone();
    let mut array = Modifier::new("array", "array1".into());
    array.values.insert("x".into(), 10.);
    d.composition_mut().layers[0].modifiers.push(array);
    d.validate().unwrap();
    let time = Time::new(0, 1).unwrap();
    let image = render::at_time(&d, time).unwrap();
    for x in [11, 21, 31] {
        assert_eq!(image.pixels[11 * 64 + x], [1., 0., 0., 1.]);
    }
    assert_eq!(image.pixels[11 * 64 + 16], [0., 0., 0., 0.]);
    assert_eq!(d.composition().layers.len(), 1);
    let reopened = Document::parse(&serde_json::to_vec(&d).unwrap()).unwrap();
    assert_eq!(
        render::at_time(&reopened, time).unwrap().pixels,
        image.pixels
    );
    let mut s = Session::new(original.clone()).unwrap();
    s.apply(
        s.revision(),
        &[Command::ReplaceDocument {
            document: d.clone(),
        }],
    )
    .unwrap();
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, original);
    s.redo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, d);
}
#[test]
fn scope_and_order_change_results_without_mutating_source() {
    let mut d = fixture();
    let l = &mut d.composition_mut().layers[0];
    let mut a = Modifier::new("array", "a".into());
    a.values.insert("x".into(), 10.);
    let mut t = Modifier::new("transform", "t".into());
    t.values.insert("rotation".into(), 90.);
    l.modifiers = vec![a.clone(), t.clone()];
    let time = Time::new(0, 1).unwrap();
    let local = modifiers::instances(l, time, [10., 10.]).unwrap();
    let p = parenting::point(local[1].0, [10., 10.]);
    assert!((p[0] - 20.).abs() < 1e-9);
    assert!((p[1] - 10.).abs() < 1e-9);
    t.per_instance = false;
    l.modifiers = vec![a.clone(), t.clone()];
    let group = modifiers::instances(l, time, [10., 10.]).unwrap();
    let p = parenting::point(group[1].0, [10., 10.]);
    assert!((p[0] - 10.).abs() < 1e-9);
    assert!((p[1] - 20.).abs() < 1e-9);
    l.modifiers = vec![t, a];
    let reverse = modifiers::instances(l, time, [10., 10.]).unwrap();
    assert_ne!(group, reverse);
}
#[test]
fn wiggle_is_deterministic_bounded_and_group_coherent() {
    let mut d = fixture();
    let l = &mut d.composition_mut().layers[0];
    let mut a = Modifier::new("array", "a".into());
    a.values.insert("x".into(), 10.);
    let mut w = Modifier::new("wiggle", "w".into());
    w.per_instance = false;
    l.modifiers = vec![a, w];
    let t = Time::new(7, 10).unwrap();
    let first = modifiers::instances(l, t, [10., 10.]).unwrap();
    let _ = modifiers::instances(l, Time::new(1, 10).unwrap(), [10., 10.]).unwrap();
    assert_eq!(first, modifiers::instances(l, t, [10., 10.]).unwrap());
    assert!((first[1].0[4] - first[0].0[4] - 10.).abs() < 1e-9);
    l.modifiers[1].per_instance = true;
    let per = modifiers::instances(l, t, [10., 10.]).unwrap();
    assert_ne!(first, per);
    l.modifiers[0].copies = 64;
    let second = l.modifiers[0].clone();
    l.modifiers.push(Modifier {
        id: "b".into(),
        ..second
    });
    assert!(d.validate().is_err());
}
#[test]
fn animated_controls_and_zoom_use_the_same_instances() {
    use aetherflow_headless::document::{Key, Track};
    let mut d = fixture();
    let mut m = Modifier::new("transform", "animated".into());
    m.tracks.push(Track {
        property: "x".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!(0.),
                tangents: None,
            },
            Key {
                time: Time::new(1, 1).unwrap(),
                value: serde_json::json!(10.),
                tangents: None,
            },
        ],
    });
    d.composition_mut().layers[0].modifiers.push(m);
    let t = Time::new(1, 2).unwrap();
    let image = render::at_time(&d, t).unwrap();
    assert_eq!(image.pixels[11 * 64 + 16], [1., 0., 0., 1.]);
    assert_eq!(image.pixels[11 * 64 + 11], [0.; 4]);
    let zoom = render::viewport(&d, t, [0., 0.], 2., [128, 128]).unwrap();
    assert_eq!(zoom.pixels[22 * 128 + 32], [1., 0., 0., 1.]);
    let reopened = Document::parse(&serde_json::to_vec(&d).unwrap()).unwrap();
    assert_eq!(render::at_time(&reopened, t).unwrap().pixels, image.pixels);
    d.composition_mut().layers[0].modifiers[0].enabled = false;
    assert_eq!(
        render::at_time(&d, t).unwrap().pixels[11 * 64 + 11],
        [1., 0., 0., 1.]
    );
}
#[test]
fn rotated_solid_instances_have_fractional_edge_coverage() {
    let mut d = fixture();
    let mut m = Modifier::new("transform", "rotate".into());
    m.values.insert("rotation".into(), 27.);
    d.composition_mut().layers[0].modifiers.push(m);
    let image = render::at_time(&d, Time::new(0, 1).unwrap()).unwrap();
    assert!(image.pixels.iter().any(|p| p[3] > 0. && p[3] < 1.));
    let area: f32 = image.pixels.iter().map(|p| p[3]).sum();
    assert!(
        (area - 16.).abs() < 0.25,
        "independent rotated rectangle area: {area}"
    );
    assert!(image
        .pixels
        .iter()
        .all(|p| p.iter().all(|v| v.is_finite()) && (p[0] - p[3]).abs() < 1e-6));
}

#[test]
fn addressed_modifier_keys_render_and_stay_with_modifier_after_reordering() {
    let mut d = fixture();
    let l = &mut d.composition_mut().layers[0];
    l.modifiers = vec![
        Modifier::new("transform", "a".into()),
        Modifier::new("transform", "b".into()),
    ];
    let id = l.id.clone();
    let property = modifiers::channel("a", "x");
    let mut session = Session::new(d.clone()).unwrap();
    for (n, v) in [(0, 0.), (1, 10.)] {
        let l = session.snapshot().document.composition().layers[0].clone();
        let command = editor::property(
            &l,
            &property,
            serde_json::json!(v),
            Time::new(n, 1).unwrap(),
            true,
        );
        session.apply(session.revision(), &[command]).unwrap();
    }
    let before = session.snapshot().document;
    assert_eq!(
        before.composition().layers[0].modifiers[0].tracks[0]
            .keys
            .len(),
        2
    );
    assert!(before.composition().layers[0].modifiers[1]
        .tracks
        .is_empty());
    let at = Time::new(1, 2).unwrap();
    let pixels = render::at_time(&before, at).unwrap().pixels;
    assert_eq!(pixels[11 * 64 + 16], [1., 0., 0., 1.]);
    assert_eq!(pixels[11 * 64 + 11], [0., 0., 0., 0.]);
    let mut reordered = before.clone();
    reordered.composition_mut().layers[0].modifiers.reverse();
    session
        .apply(
            session.revision(),
            &[Command::ReplaceDocument {
                document: reordered,
            }],
        )
        .unwrap();
    let command =
        editor::interpolation(&session.snapshot().document, &id, &property, "weighted").unwrap();
    session.apply(session.revision(), &[command]).unwrap();
    let saved = session.snapshot().document;
    assert_eq!(
        saved.composition().layers[0].modifiers[1].tracks[0].interpolation,
        "weighted"
    );
    assert_eq!(render::at_time(&saved, at).unwrap().pixels, pixels);
    assert_eq!(
        Document::parse(&serde_json::to_vec(&saved).unwrap()).unwrap(),
        saved
    );
    let revision = session.revision();
    assert!(session
        .apply(
            revision,
            &[Command::Property {
                layer: id.clone(),
                property: modifiers::channel("missing", "x"),
                value: serde_json::json!(3.)
            }]
        )
        .is_err());
    assert!(session
        .apply(
            revision,
            &[Command::Property {
                layer: id,
                property: modifiers::channel("a", "scale"),
                value: serde_json::json!(-1.)
            }]
        )
        .is_err());
    assert_eq!(session.snapshot().document, saved);
}
