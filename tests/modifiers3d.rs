use aetherflow_headless::{
    document::{Document, Time},
    editor, lighting,
    modifiers::{self, Modifier},
    primitives, render, scene3d,
    session::{Command, Session},
};
fn fixture() -> (Document, String) {
    let mut d = editor::blank();
    d.composition_mut().width = 128;
    d.composition_mut().height = 96;
    let (mut d, id) = primitives::add(&d, "cube").unwrap();
    d.composition_mut().layers.retain(|l| l.id == id);
    d.composition_mut().layer_order = vec![id.clone()];
    let l = &mut d.composition_mut().layers[0];
    l.size = [36., 36.];
    let tr = l.object_transform.as_mut().unwrap();
    tr.position = [30., 48., 0.];
    tr.rotation = [0.; 3];
    let mut m = Modifier::new("array", "array".into());
    m.values.insert("x".into(), 30.);
    m.values.insert("z".into(), 15.);
    l.modifiers = vec![m];
    editor::feature(&mut d, "layer-modifiers.v1");
    editor::feature(&mut d, "layer-modifiers-3d.v1");
    d.validate().unwrap();
    (d, id)
}
#[test]
fn spatial_instances_match_independent_objects_and_keep_materials_and_undo() {
    let (d, id) = fixture();
    let t = Time::new(0, 1).unwrap();
    let expanded = modifiers::expand(&d, t).unwrap();
    assert_eq!(expanded.composition().layers.len(), 3);
    let mut expected = d.clone();
    let mut l = expected.composition().layers[0].clone();
    l.modifiers.clear();
    expected.composition_mut().layers.clear();
    expected.composition_mut().layer_order.clear();
    for i in 0..3 {
        let mut l = l.clone();
        l.id = if i == 0 {
            id.clone()
        } else {
            format!("expected-{i}")
        };
        let tr = l.object_transform.as_mut().unwrap();
        tr.position[0] += 30. * i as f64;
        tr.position[2] += 15. * i as f64;
        expected.composition_mut().layer_order.push(l.id.clone());
        expected.composition_mut().layers.push(l);
    }
    for i in 1..3 {
        lighting::copy_surface(&mut expected, &id, &format!("expected-{i}")).unwrap();
    }
    let a = render::at_time(&d, t).unwrap();
    let b = render::at_time(&expected, t).unwrap();
    assert_eq!(a.pixels, b.pixels);
    assert!(a.pixels.iter().any(|p| p[3] > 0.));
    let (points, edges, _) =
        scene3d::selection_geometry(&d, &d.composition().layers[0], t).unwrap();
    assert_eq!(points.len(), 24);
    assert_eq!(edges.len(), 36);
    let re = Document::parse(&d.serialize().unwrap()).unwrap();
    assert_eq!(render::at_time(&re, t).unwrap().pixels, a.pixels);
    let mut session = Session::new(d.clone()).unwrap();
    let property = modifiers::channel("array", "z");
    let l = &d.composition().layers[0];
    session
        .apply(
            session.revision(),
            &[editor::property(
                l,
                &property,
                serde_json::json!(70.),
                t,
                true,
            )],
        )
        .unwrap();
    assert_ne!(
        render::at_time(&session.snapshot().document, t)
            .unwrap()
            .pixels,
        a.pixels
    );
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, d);
    let before = session.snapshot();
    let mut bad = d.clone();
    bad.composition_mut().layers[0].modifiers[0].copies = 0;
    assert!(session
        .apply(
            before.revision,
            &[Command::ReplaceDocument { document: bad }]
        )
        .is_err());
    assert_eq!(session.snapshot().document, d);
}
#[test]
fn group_rotation_and_individual_pivots_are_distinct_in_xyz() {
    let (mut d, _) = fixture();
    let l = &mut d.composition_mut().layers[0];
    let mut turn = Modifier::new("transform", "turn".into());
    turn.values.insert("rotationY".into(), 90.);
    turn.per_instance = false;
    l.modifiers.push(turn);
    let t = Time::new(0, 1).unwrap();
    let anchor = [0., 0., 0.];
    let group = modifiers::instances3(l, t, anchor).unwrap();
    let p = modifiers::point3(group[1].0, anchor);
    assert!((p[0] - 15.).abs() < 1e-8);
    assert!((p[2] + 30.).abs() < 1e-8);
    l.modifiers[1].per_instance = true;
    let local = modifiers::instances3(l, t, anchor).unwrap();
    let p = modifiers::point3(local[1].0, anchor);
    assert!((p[0] - 30.).abs() < 1e-8);
    assert!((p[2] - 15.).abs() < 1e-8);
    l.modifiers[1].per_instance = false;
    l.modifiers.swap(0, 1);
    assert_ne!(modifiers::instances3(l, t, anchor).unwrap(), group);
}
#[test]
fn spatial_wiggle_is_deterministic_and_old_stacks_keep_defaults() {
    let (mut d, _) = fixture();
    let l = &mut d.composition_mut().layers[0];
    let mut m = Modifier::new("wiggle", "noise".into());
    m.values.insert("z".into(), 20.);
    m.values.insert("rotationX".into(), 30.);
    l.modifiers.push(m);
    let t = Time::new(7, 13).unwrap();
    let first = modifiers::instances3(l, t, [0.; 3]).unwrap();
    modifiers::instances3(l, Time::new(4, 1).unwrap(), [0.; 3]).unwrap();
    assert_eq!(first, modifiers::instances3(l, t, [0.; 3]).unwrap());
    assert_ne!(first[0].0, first[1].0);
    let old = Modifier::new("transform", "old".into());
    assert_eq!(old.values.len(), 7);
    assert_eq!(old.value("z", t).unwrap(), 0.);
    assert_eq!(old.value("rotationX", t).unwrap(), 0.);
}

#[test]
fn spatial_modifier_activation_enables_fractional_coverage_and_undoes() {
    let (mut doc, id) = fixture();
    doc.composition_mut().layers[0].scene_3d = false;
    let before = doc.clone();
    let smooth = scene3d::toggle(&doc, std::slice::from_ref(&id), true).unwrap();
    assert_eq!(smooth.composition().scene_samples, 4);
    let mut point = smooth.clone();
    point.composition_mut().scene_samples = 1;
    let a = render::at_frame(&smooth, 0).unwrap();
    let b = render::at_frame(&point, 0).unwrap();
    let fractional = a.pixels.iter().filter(|p| p[3] > 0. && p[3] < 1.).count();
    assert!(
        fractional > 20,
        "Expected fractional edge coverage, found {fractional}"
    );
    assert_eq!(
        b.pixels.iter().filter(|p| p[3] > 0. && p[3] < 1.).count(),
        0
    );
    let mut s = Session::new(before.clone()).unwrap();
    s.apply(
        s.revision(),
        &[Command::ReplaceDocument {
            document: smooth.clone(),
        }],
    )
    .unwrap();
    assert_eq!(
        Document::parse(&smooth.serialize().unwrap())
            .unwrap()
            .composition()
            .scene_samples,
        4
    );
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, before);
}

#[test]
fn zoomed_viewport_rasterizes_geometry_and_preserves_camera_framing() {
    let (mut d, _) = fixture();
    d.composition_mut().scene_samples = 4;
    editor::feature(&mut d, "scene-antialias.v1");
    let t = Time::new(0, 1).unwrap();
    let mut large = d.clone();
    large.composition_mut().width *= 2;
    large.composition_mut().height *= 2;
    for l in &mut large.composition_mut().layers {
        l.size = l.size.map(|v| v * 2.);
        let tr = l.object_transform.as_mut().unwrap();
        tr.position = tr.position.map(|v| v * 2.);
        for m in &mut l.modifiers {
            for p in ["x", "y", "z"] {
                if let Some(v) = m.values.get_mut(p) {
                    *v *= 2.;
                }
            }
        }
    }
    let expected = render::at_frame(&large, 0).unwrap();
    let view = render::viewport(&d, t, [0., 0.], 2., [256, 192]).unwrap();
    let max = expected
        .pixels
        .iter()
        .zip(&view.pixels)
        .flat_map(|(a, b)| (0..4).map(move |i| (a[i] - b[i]).abs()))
        .fold(0f32, f32::max);
    assert!(max < 1e-5, "zoomed camera mismatch {max}");
    let crop = render::viewport(&d, t, [12., 9.], 2., [64, 48]).unwrap();
    for y in 0..48 {
        for x in 0..64 {
            let a = crop.pixels[y * 64 + x];
            let b = view.pixels[(y + 18) * 256 + x + 24];
            for i in 0..4 {
                assert!((a[i] - b[i]).abs() < 1e-5);
            }
        }
    }
    let varied = (0..96)
        .flat_map(|y| (0..128).map(move |x| (x, y)))
        .filter(|(x, y)| {
            view.pixels[(y * 2) * 256 + x * 2] != view.pixels[(y * 2 + 1) * 256 + x * 2 + 1]
        })
        .count();
    assert!(
        varied > 20,
        "Zoomed image must resolve subpixel geometry, not enlarge native pixels"
    );
}
