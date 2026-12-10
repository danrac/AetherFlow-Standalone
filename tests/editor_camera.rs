use aetherflow_headless::{
    document::Time,
    editor,
    editor_camera::{self, Navigation},
    primitives, render, scene3d,
};
#[test]
fn orbit_keeps_target_centered_and_does_not_edit_render_camera() {
    let (d, _) = primitives::add(&editor::blank(), "cube").unwrap();
    let (doc, _) = scene3d::add_camera(&d).unwrap();
    let before = doc.clone();
    let t = Time::new(0, 1).unwrap();
    let original = render::at_time(&doc, t).unwrap();
    let mut nav = Navigation::frame(&doc, t, None);
    nav.orbit(100., 70.);
    let view = editor_camera::preview_document(&doc, &nav).unwrap();
    let projected = scene3d::project_point(&view, nav.target, t)
        .unwrap()
        .unwrap();
    assert!((projected[0] - doc.composition().width as f64 / 2.).abs() < 1e-8);
    assert!((projected[1] - doc.composition().height as f64 / 2.).abs() < 1e-8);
    assert_eq!(doc, before);
    assert_ne!(render::at_time(&view, t).unwrap().pixels, original.pixels);
    assert_eq!(render::at_time(&doc, t).unwrap().pixels, original.pixels);
    assert_eq!(
        doc.composition()
            .layers
            .iter()
            .filter(|l| l.camera.is_some())
            .count(),
        1
    );
}
#[test]
fn frame_all_contains_geometry_and_navigation_is_bounded() {
    let (doc, id) = primitives::add(&editor::blank(), "cube").unwrap();
    let t = Time::new(0, 1).unwrap();
    let mut nav = Navigation::frame(&doc, t, None);
    let view = editor_camera::preview_document(&doc, &nav).unwrap();
    let l = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    for vertex in scene3d::selection_geometry(&doc, l, t).unwrap().0 {
        let p = scene3d::project_point(&view, vertex, t).unwrap().unwrap();
        assert!(
            p[0] >= 0.
                && p[0] <= doc.composition().width as f64
                && p[1] >= 0.
                && p[1] <= doc.composition().height as f64
        );
    }
    let distance = nav.distance;
    nav.pan(10., 20., 100.);
    assert_eq!(nav.distance, distance);
    nav.dolly(1e6);
    assert_eq!(nav.distance, 2.);
    nav.dolly(-1e6);
    assert_eq!(nav.distance, 100000.);
    nav.orbit(100000., 100000.);
    assert!(nav.valid());
    let restored: Navigation = serde_json::from_slice(&serde_json::to_vec(&nav).unwrap()).unwrap();
    assert_eq!(nav, restored);
    nav.distance = f64::NAN;
    assert!(editor_camera::preview_document(&doc, &nav).is_err());
}

#[test]
fn create_render_camera_from_view_is_atomic_portable_and_preserves_existing_camera() {
    use aetherflow_headless::{
        document::Document,
        session::{Command, Session},
    };
    let (doc, _) = primitives::add(&editor::blank(), "cube").unwrap();
    let (mut doc, old_id) = scene3d::add_camera(&doc).unwrap();
    editor::feature(&mut doc, "animated-3d.v1");
    doc.composition_mut().layers.iter_mut().find(|l|l.id==old_id).unwrap().tracks.push(
        serde_json::from_value(serde_json::json!({"property":"objectPositionX","interpolation":"linear","keys":[{"time":{"num":0,"den":1},"value":320},{"time":{"num":1,"den":1},"value":360}]})).unwrap());
    doc.validate().unwrap();
    let old = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == old_id)
        .unwrap()
        .clone();
    let mut session = Session::new(doc.clone()).unwrap();
    let mut nav = Navigation::frame(&doc, Time::new(0, 1).unwrap(), None);
    nav.orbit(90., 30.);
    let preview = editor_camera::preview_document(&doc, &nav).unwrap();
    let expected = render::at_frame(&preview, 0).unwrap();
    let command = Command::CameraFromView { view: nav.clone() };
    // Same serialized command is available to scripts and the bridge.
    let command: Command = serde_json::from_value(serde_json::to_value(command).unwrap()).unwrap();
    session.apply(session.revision(), &[command]).unwrap();
    let next = session.snapshot().document;
    let camera = next
        .composition()
        .layers
        .iter()
        .find(|l| l.camera.is_some() && l.id != old_id)
        .unwrap();
    assert!(camera.visible);
    assert_eq!(camera.object_transform, Some(nav.pose()));
    assert!(render::at_frame(&next, 0).unwrap().pixels == expected.pixels);
    let mut prior = next
        .composition()
        .layers
        .iter()
        .find(|l| l.id == old_id)
        .unwrap()
        .clone();
    assert!(!prior.visible);
    prior.visible = old.visible;
    assert_eq!(prior, old);
    let mut without_feature = next.clone();
    without_feature
        .required_features
        .retain(|f| f != "multiple-cameras.v1");
    assert!(without_feature.validate().is_err());
    let restored = Document::parse(&next.serialize().unwrap()).unwrap();
    assert!(render::at_frame(&restored, 0).unwrap().pixels == expected.pixels);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, doc);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, next);
    session
        .apply(
            session.revision(),
            &[Command::ActivateCamera {
                layer: Some(old_id),
            }],
        )
        .unwrap();
    assert!(
        render::at_frame(&session.snapshot().document, 0)
            .unwrap()
            .pixels
            == render::at_frame(&doc, 0).unwrap().pixels
    );
    session
        .apply(
            session.revision(),
            &[Command::ActivateCamera { layer: None }],
        )
        .unwrap();
    assert!(session
        .snapshot()
        .document
        .composition()
        .layers
        .iter()
        .filter(|l| l.camera.is_some())
        .all(|l| !l.visible));
}
#[test]
fn invalid_camera_command_leaves_live_state_unchanged() {
    use aetherflow_headless::session::{Command, Session};
    let mut session = Session::new(editor::blank()).unwrap();
    let before = session.snapshot();
    assert!(session
        .apply(
            before.revision,
            &[
                Command::CameraFromView {
                    view: Navigation::default()
                },
                Command::ActivateCamera {
                    layer: Some("missing-camera".into())
                }
            ]
        )
        .is_err());
    assert_eq!(session.snapshot().document, before.document);
    assert_eq!(session.revision(), before.revision);
    let nav = Navigation {
        distance: -1.,
        ..Default::default()
    };
    assert!(session
        .apply(before.revision, &[Command::CameraFromView { view: nav }])
        .is_err());
    assert_eq!(session.snapshot().document, before.document);
}

#[test]
fn multiple_cameras_are_bounded_without_changing_legacy_ensure_camera() {
    let (mut doc, id) = scene3d::add_camera(&editor::blank()).unwrap();
    assert_eq!(scene3d::add_camera(&doc).unwrap(), (doc.clone(), id));
    for _ in 1..32 {
        doc = scene3d::create_camera(&doc).unwrap().0;
    }
    assert!(scene3d::create_camera(&doc).is_err());
    assert_eq!(
        doc.composition()
            .layers
            .iter()
            .filter(|l| l.camera.is_some())
            .count(),
        32
    );
}

#[test]
fn piloting_preserves_existing_camera_pose_roll_and_lens() {
    let (mut d, id) = scene3d::add_camera(&editor::blank()).unwrap();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    l.object_transform.as_mut().unwrap().position = [312., 185., 780.];
    l.object_transform.as_mut().unwrap().rotation = [18., -32., 17.];
    l.camera.as_mut().unwrap().zoom = 720.;
    let l = d.composition().layers.iter().find(|l| l.id == id).unwrap();
    let nav = Navigation::from_camera(&d, l, Time::new(0, 1).unwrap()).unwrap();
    let pose = nav.pose();
    for (a, b) in pose
        .position
        .iter()
        .zip(l.object_transform.as_ref().unwrap().position)
    {
        assert!((a - b).abs() < 1e-9);
    }
    assert_eq!(pose.rotation, l.object_transform.as_ref().unwrap().rotation);
    let preview = editor_camera::preview_document(&d, &nav).unwrap();
    assert_eq!(
        preview
            .composition()
            .layers
            .iter()
            .find(|l| l.camera.is_some())
            .unwrap()
            .camera
            .as_ref()
            .unwrap()
            .zoom,
        720.
    );
}
