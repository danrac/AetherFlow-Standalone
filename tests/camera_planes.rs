use aetherflow_headless::{
    document::Time,
    editor, render, scene3d,
    session::{Command, Session},
};
fn fixture() -> aetherflow_headless::document::Document {
    let mut d = editor::demo();
    d.composition_mut().width = 64;
    d.composition_mut().height = 64;
    d.composition_mut().layers.truncate(1);
    let id = d.composition().layers[0].id.clone();
    d.composition_mut().layer_order = vec![id];
    let l = &mut d.composition_mut().layers[0];
    l.source = None;
    l.tracks.clear();
    l.position = [16., 16.];
    l.size = [24., 24.];
    l.color_linear = [1., 0., 0., 1.];
    d.validate().unwrap();
    d
}
#[test]
fn default_camera_preserves_plane_framing_and_z_changes_perspective() {
    let d = fixture();
    let id = d.composition().layer_order[0].clone();
    let baseline = render::at_frame(&d, 0).unwrap();
    let plane = scene3d::toggle(&d, std::slice::from_ref(&id), true).unwrap();
    assert_eq!(baseline.pixels, render::at_frame(&plane, 0).unwrap().pixels);
    let (mut camera, _) = scene3d::add_camera(&plane).unwrap();
    assert_eq!(
        baseline.pixels,
        render::at_frame(&camera, 0).unwrap().pixels
    );
    camera.composition_mut().layers[0]
        .object_transform
        .as_mut()
        .unwrap()
        .position[2] = 20.;
    let shifted = render::at_frame(&camera, 0).unwrap();
    assert_ne!(baseline.pixels, shifted.pixels);
    assert!(
        shifted.pixels.iter().filter(|p| p[3] > 0.5).count()
            > baseline.pixels.iter().filter(|p| p[3] > 0.5).count()
    );
}
#[test]
fn camera_principal_point_offset_moves_projected_geometry_in_composition_pixels() {
    let d = fixture();
    let (mut d, camera_id) = scene3d::add_camera(&d).unwrap();
    let camera = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == camera_id)
        .unwrap();
    let object = camera.object_transform.as_mut().unwrap();
    object.position = [32., 32., 96.];
    camera.camera.as_mut().unwrap().projection_offset = [5., -7.];
    let projected = scene3d::project_point(&d, [32., 32., 0.], Time::new(0, 1).unwrap())
        .unwrap()
        .unwrap();
    assert!((projected[0] - 37.).abs() < 1e-9);
    assert!((projected[1] - 25.).abs() < 1e-9);
    let reopened =
        aetherflow_headless::document::Document::parse(&serde_json::to_vec(&d).unwrap()).unwrap();
    assert_eq!(reopened, d);
}
#[test]
fn animated_camera_and_plane_rotation_save_and_undo() {
    let d = fixture();
    let id = d.composition().layer_order[0].clone();
    let d = scene3d::toggle(&d, &[id], true).unwrap();
    let (mut d, camera) = scene3d::add_camera(&d).unwrap();
    let mut s = Session::new(d.clone()).unwrap();
    editor::feature(&mut d, "animated-3d.v1");
    s.apply(s.revision(), &[Command::ReplaceDocument { document: d }])
        .unwrap();
    for (time, x) in [(0, 32.), (1, 48.)] {
        let layer = s
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == camera)
            .unwrap()
            .clone();
        s.apply(
            s.revision(),
            &[editor::property(
                &layer,
                "objectPositionX",
                x.into(),
                Time::new(time, 1).unwrap(),
                true,
            )],
        )
        .unwrap();
    }
    let current = s.snapshot().document;
    assert!(
        render::at_frame(&current, 0).unwrap().pixels
            != render::at_frame(&current, 24).unwrap().pixels
    );
    let bytes = serde_json::to_vec(&current).unwrap();
    assert_eq!(
        current,
        aetherflow_headless::document::Document::parse(&bytes).unwrap()
    );
    s.undo(s.revision()).unwrap();
    assert_ne!(s.snapshot().document, current);
}
#[test]
fn canonical_3d_mutes_2d_animation_and_preserves_initial_pixels() {
    let d = fixture();
    let id = d.composition().layer_order[0].clone();
    let mut d = scene3d::toggle(&d, &[id], true).unwrap();
    let baseline = render::at_frame(&d, 0).unwrap();
    editor::feature(&mut d, "transform-2d.v1");
    d.composition_mut().layers[0].position = [500., 500.];
    d.composition_mut().layers[0].transform.scale = [5., 5.];
    d.composition_mut().layers[0].transform.rotation = 45.;
    assert_eq!(baseline.pixels, render::at_frame(&d, 0).unwrap().pixels);
}
