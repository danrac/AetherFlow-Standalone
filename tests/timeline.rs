use aetherflow_headless::{
    document::{Document, LayerTiming, ObjectTransform, Time},
    editor, evaluate, media, render,
    session::{Command, Session},
};
fn scene() -> Document {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.width = 4;
    c.height = 4;
    let l = &mut c.layers[0];
    l.visible = true;
    l.position = [0., 0.];
    l.size = [4., 4.];
    l.color_linear = [1., 0., 0., 1.];
    l.opacity = 1.;
    l.tracks.clear();
    d
}
#[test]
fn trim_has_exclusive_out_and_atomic_undo() {
    let d = scene();
    let id = d.composition().layers[0].id.clone();
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(0, &[editor::set_clip(&d, &id, 6, 12, 0).unwrap()])
        .unwrap();
    for (f, a) in [(5, 0.), (6, 1.), (11, 1.), (12, 0.)] {
        assert_eq!(
            render::at_frame(&s.snapshot().document, f).unwrap().pixels[0][3],
            a
        );
    }
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, d);
}
#[test]
fn slide_moves_source_and_animation_together() {
    let mut d = scene();
    let l = &mut d.composition_mut().layers[0];
    l.tracks=vec![serde_json::from_value(serde_json::json!({"property":"opacity","interpolation":"linear","keys":[{"time":{"num":0,"den":1},"value":0.},{"time":{"num":4,"den":1},"value":1.}]})).unwrap()];
    let id = l.id.clone();
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(0, &[editor::set_clip(&d, &id, 0, 48, 0).unwrap()])
        .unwrap();
    let d = s.snapshot().document;
    s.apply(
        s.revision(),
        &[editor::set_clip(&d, &id, 24, 72, 24).unwrap()],
    )
    .unwrap();
    let d = s.snapshot().document;
    let l = &d.composition().layers[0];
    assert_eq!(l.tracks[0].keys[0].time, Time::new(1, 1).unwrap());
    assert_eq!(l.tracks[0].keys[1].time, Time::new(5, 1).unwrap());
    assert_eq!(
        evaluate::source_time(l, Time::new(1, 1).unwrap()).unwrap(),
        Time::new(0, 1).unwrap()
    );
    assert_eq!(render::at_frame(&d, 36).unwrap().pixels[0][3], 0.125);
}
#[test]
fn invalid_trim_leaves_document_unchanged() {
    let d = scene();
    let id = d.composition().layers[0].id.clone();
    assert!(editor::set_clip(&d, &id, 12, 6, 0).is_err());
    let mut bad = d.clone();
    bad.composition_mut().layers[0].timing = Some(LayerTiming {
        start: Time::new(0, 1).unwrap(),
        in_point: Time::new(0, 1).unwrap(),
        out_point: Time::new(1, 1).unwrap(),
    });
    assert_eq!(bad.validate().unwrap_err().code, "MISSING_FEATURE");
    let mut s = Session::new(d.clone()).unwrap();
    assert!(s
        .apply(0, &[Command::ReplaceDocument { document: bad }])
        .is_err());
    assert_eq!(s.snapshot().document, d);
}
#[test]
fn offset_nested_composition_uses_local_source_time() {
    let mut d = scene();
    let mut child = d.composition().clone();
    child.id = "child".into();
    child.layers[0].id = "child-layer".into();
    child.layer_order = vec!["child-layer".into()];
    child.layers[0].tracks=vec![serde_json::from_value(serde_json::json!({"property":"opacity","interpolation":"linear","keys":[{"time":{"num":0,"den":1},"value":0.},{"time":{"num":1,"den":1},"value":1.}]})).unwrap()];
    d.compositions.push(child);
    editor::feature(&mut d, "composition-instances.v1");
    d.composition_mut().layers[0].visible = false;
    let (id, cmd) = editor::instance_at(&d, "child", 24).unwrap();
    let mut s = Session::new(d).unwrap();
    s.apply(0, &[cmd]).unwrap();
    let d = s.snapshot().document;
    assert_eq!(render::at_frame(&d, 24).unwrap().pixels[0][3], 0.);
    assert_eq!(render::at_frame(&d, 36).unwrap().pixels[0][3], 0.5);
    assert_eq!(
        d.composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .timing
            .as_ref()
            .unwrap()
            .start,
        Time::new(1, 1).unwrap()
    );
}
#[test]
fn obj_xyz_transforms_change_geometry_and_depth_per_instance() {
    let folder = std::env::temp_dir().join(format!("aetherflow-008-mesh-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("triangle.obj");
    std::fs::write(&path, "v -1 -1 0\nv 1 -1 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    let item = media::import(&path, &folder.join("media"), "tri".into()).unwrap();
    let t = Time::new(0, 1).unwrap();
    let base = ObjectTransform::default();
    let a = media::raster_object(&item, t, Some(&base)).unwrap();
    let count = |r: &media::Raster| r.rgba.chunks_exact(4).filter(|p| p[3] > 0).count();
    assert!(count(&a) > 10000);
    assert_eq!(a.rgba[(256 * 512 + 256) * 4 + 3], 255);
    let mut tr = base.clone();
    tr.rotation[1] = 90.;
    let edge = media::raster_object(&item, t, Some(&tr)).unwrap();
    assert_eq!(count(&edge), 0);
    tr = base.clone();
    tr.position[2] = 1.;
    let near = media::raster_object(&item, t, Some(&tr)).unwrap();
    assert!(count(&near) > count(&a));
    tr = base.clone();
    tr.position[0] = 10.;
    assert_eq!(
        count(&media::raster_object(&item, t, Some(&tr)).unwrap()),
        0
    );
    assert_eq!(
        a.rgba,
        media::raster_object(&item, t, Some(&base)).unwrap().rgba
    );
    std::fs::remove_dir_all(folder).unwrap();
}
#[test]
fn rational_clip_time_is_not_rounded_to_seconds() {
    let mut d = scene();
    d.composition_mut().fps = Time::new(30000, 1001).unwrap();
    let id = d.composition().layers[0].id.clone();
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(0, &[editor::set_clip(&d, &id, 1, 30, 1).unwrap()])
        .unwrap();
    let d = s.snapshot().document;
    assert_eq!(
        d.composition().layers[0].timing.as_ref().unwrap().start,
        Time::new(1001, 30000).unwrap()
    );
    assert_eq!(
        evaluate::source_time(&d.composition().layers[0], Time::new(1001, 30000).unwrap()).unwrap(),
        Time::new(0, 1).unwrap()
    );
}
