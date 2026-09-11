use aetherflow_headless::{
    document::{Document, Time},
    editor, evaluate, parenting as p, render,
    session::{Command, Session},
};
fn fixture() -> Document {
    let mut d = Document::parse(include_bytes!("../examples/two-solids.json")).unwrap();
    for l in &mut d.composition_mut().layers {
        l.tracks.clear();
        l.position = [0., 0.];
    }
    d
}
#[test]
fn binding_preserves_pixels_and_animated_parent_moves_child() {
    let mut d = fixture();
    let ids = d.composition().layer_order.clone();
    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == ids[0])
        .unwrap()
        .visible = false;
    let t = Time::new(0, 1).unwrap();
    let before = render::at_frame(&d, 0).unwrap();
    let mut linked = p::assign(&d, &ids[1], Some(&ids[0]), t).unwrap();
    assert_eq!(before.pixels, render::at_frame(&linked, 0).unwrap().pixels);
    linked
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == ids[0])
        .unwrap()
        .tracks
        .push(aetherflow_headless::document::Track {
            property: "position".into(),
            interpolation: "linear".into(),
            keys: vec![
                aetherflow_headless::document::Key {
                    tangents: None,
                    time: t,
                    value: serde_json::json!([0., 0.]),
                },
                aetherflow_headless::document::Key {
                    tangents: None,
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!([2., 0.]),
                },
            ],
        });
    linked.validate().unwrap();
    let child = linked
        .composition()
        .layers
        .iter()
        .find(|l| l.id == ids[1])
        .unwrap();
    assert_eq!(
        p::point(
            p::world(&linked, child, Time::new(1, 2).unwrap()).unwrap(),
            [0., 0.]
        ),
        [1., 0.]
    );
    let frame = render::at_frame(&linked, 12).unwrap();
    assert_eq!(frame.pixels[0], [0.; 4]);
    assert!(frame.pixels[1][3] > 0.);
    assert!(!aetherflow_headless::gpu::supports(&linked));
}
#[test]
fn cycles_missing_parents_and_feature_omission_are_refused() {
    let d = fixture();
    let ids = d.composition().layer_order.clone();
    let t = Time::new(0, 1).unwrap();
    let linked = p::assign(&d, &ids[1], Some(&ids[0]), t).unwrap();
    assert!(p::assign(&linked, &ids[0], Some(&ids[1]), t).is_err());
    assert!(p::assign(&d, &ids[0], Some(&ids[0]), t).is_err());
    assert!(p::assign(&d, &ids[0], Some("missing"), t).is_err());
    let mut bad = linked;
    bad.required_features.retain(|f| f != "layer-parenting.v1");
    assert!(bad.validate().is_err());
}
#[test]
fn detach_preserves_rotated_scaled_world_and_duplicate_link() {
    let mut d = fixture();
    let ids = d.composition().layer_order.clone();
    let t = Time::new(0, 1).unwrap();
    let mut linked = p::assign(&d, &ids[1], Some(&ids[0]), t).unwrap();
    editor::feature(&mut linked, "transform-2d.v1");
    let parent = linked
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == ids[0])
        .unwrap();
    parent.transform.rotation = 30.;
    parent.transform.scale = [2., 3.];
    parent.position = [3., 4.];
    let child = linked
        .composition()
        .layers
        .iter()
        .find(|l| l.id == ids[1])
        .unwrap();
    let before = p::world(&linked, child, t).unwrap();
    d = p::assign(&linked, &ids[1], None, t).unwrap();
    assert_eq!(before, p::world(&d, child, t).unwrap());
    let mut session = Session::new(linked).unwrap();
    let (new, commands) = editor::duplicate(&session.snapshot().document, &ids[1]).unwrap();
    session.apply(session.revision(), &commands).unwrap();
    assert_eq!(
        p::link(&session.snapshot().document, &new).unwrap().parent,
        Some(ids[0].clone())
    );
    let revision = session.revision();
    session
        .apply(revision, &[Command::ReplaceDocument { document: d }])
        .unwrap();
    session.undo(session.revision()).unwrap();
    assert!(p::link(&session.snapshot().document, &ids[1])
        .unwrap()
        .parent
        .is_some());
}
#[test]
fn affine_inverse_maps_independently_expected_coordinates() {
    let m = [0., 2., -3., 0., 7., 11.];
    assert_eq!(p::point(m, [4., 5.]), [-8., 19.]);
    assert_eq!(p::point(p::inverse(m).unwrap(), [-8., 19.]), [4., 5.]);
    let _ = evaluate::frame_count(fixture().composition()).unwrap();
}
