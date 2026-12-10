use aetherflow_headless::{
    document::{Document, Key, Time, Track},
    editor, parenting3d, render,
};

fn scene() -> Document {
    let mut d = Document::parse(include_bytes!("../examples/two-solids.json")).unwrap();
    editor::feature(&mut d, "scene-3d.v1");
    editor::feature(&mut d, "object-transform-3d.v1");
    for l in &mut d.composition_mut().layers {
        l.scene_3d = true;
        l.object_transform = Some(Default::default());
        l.tracks.clear();
    }
    d
}

#[test]
fn bind_preserves_render_and_animated_parent_translation_moves_child() {
    let mut d = scene();
    let ids = d.composition().layer_order.clone();
    let t0 = Time::new(0, 1).unwrap();
    let before = render::at_frame(&d, 0).unwrap();
    d = parenting3d::assign(&d, &ids[1], Some(&ids[0]), t0).unwrap();
    assert_eq!(before.pixels, render::at_frame(&d, 0).unwrap().pixels);
    editor::feature(&mut d, "animated-3d.v1");
    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == ids[0])
        .unwrap()
        .tracks
        .push(Track {
            property: "objectPositionX".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    tangents: None,
                    time: t0,
                    value: serde_json::json!(0.),
                },
                Key {
                    tangents: None,
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(20.),
                },
            ],
        });
    d.validate().unwrap();
    let child = d
        .composition()
        .layers
        .iter()
        .find(|l| l.id == ids[1])
        .unwrap();
    let correction = parenting3d::correction(&d, child, Time::new(1, 1).unwrap()).unwrap();
    assert_eq!(correction[3], 20.);
    assert_ne!(before.pixels, render::at_frame(&d, 12).unwrap().pixels);
}

#[test]
fn parent_rotation_and_scale_inherit_as_affine_transform() {
    let mut d = scene();
    editor::feature(&mut d, "null-items.v1");
    let ids = d.composition().layer_order.clone();
    let t0 = Time::new(0, 1).unwrap();
    let parent = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == ids[0])
        .unwrap();
    let transform = parent.object_transform.as_mut().unwrap();
    transform.rotation = [0., 0., 90.];
    transform.scale = [2., 2., 2.];
    parent.kind = "null".into();
    parent.source = None;
    let before = render::at_frame(&d, 0).unwrap();
    d = parenting3d::assign(&d, &ids[1], Some(&ids[0]), t0).unwrap();
    assert_eq!(before.pixels, render::at_frame(&d, 0).unwrap().pixels);

    let parent = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == ids[0])
        .unwrap();
    let transform = parent.object_transform.as_mut().unwrap();
    transform.rotation = [0., 0., 180.];
    transform.scale = [3., 3., 3.];
    let correction = parenting3d::correction(&d, &d.composition().layers[1], t0).unwrap();
    let inherited = parenting3d::point(correction, [1., 0., 0.]);
    assert!(inherited[0].abs() < 1e-9);
    assert!((inherited[1] - 1.5).abs() < 1e-9);
    assert!(inherited[2].abs() < 1e-9);
    assert_ne!(before.pixels, render::at_frame(&d, 0).unwrap().pixels);
}

#[test]
fn cross_composition_parent_and_cycle_are_refused() {
    let d = scene();
    let ids = d.composition().layer_order.clone();
    let linked = parenting3d::assign(&d, &ids[1], Some(&ids[0]), Time::new(0, 1).unwrap()).unwrap();
    assert!(
        parenting3d::assign(&linked, &ids[0], Some(&ids[1]), Time::new(0, 1).unwrap()).is_err()
    );
    let mut invalid = linked;
    let link = serde_json::json!({"parent": "missing", "offset": [0.0, 0.0, 0.0]});
    invalid.extensions.get_mut(parenting3d::EXT).unwrap()[&ids[1]] = link;
    assert!(invalid.validate().is_err());
}

#[test]
fn legacy_translation_links_remain_readable() {
    let mut d = scene();
    let ids = d.composition().layer_order.clone();
    let mut links = serde_json::Map::new();
    links.insert(
        ids[1].clone(),
        serde_json::json!({"parent": ids[0].clone(), "offset": [1.0, 2.0, 3.0]}),
    );
    d.extensions
        .insert(parenting3d::EXT.into(), serde_json::Value::Object(links));
    editor::feature(&mut d, "scene-3d-translation-parenting.v1");
    let parent = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == ids[0])
        .unwrap();
    let transform = parent.object_transform.as_mut().unwrap();
    transform.position = [10., 20., 30.];
    transform.rotation = [0., 0., 90.];
    transform.scale = [4., 3., 2.];
    d.validate().unwrap();
    assert_eq!(
        parenting3d::link(&d, &ids[1]).unwrap().offset,
        parenting3d::translation([1., 2., 3.])
    );
    let child = d
        .composition()
        .layers
        .iter()
        .find(|l| l.id == ids[1])
        .unwrap();
    let correction = parenting3d::correction(&d, child, Time::new(0, 1).unwrap()).unwrap();
    assert_eq!(
        parenting3d::point(correction, [0., 0., 0.]),
        [11., 22., 33.]
    );
    assert_eq!(
        parenting3d::point(correction, [1., 0., 0.]),
        [12., 22., 33.]
    );
}

#[test]
fn animated_3d_null_moves_child_without_rendering_itself() {
    let mut d = scene();
    editor::feature(&mut d, "null-items.v1");
    let ids = d.composition().layer_order.clone();
    let parent = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == ids[0])
        .unwrap();
    parent.kind = "null".into();
    parent.source = None;
    let t0 = Time::new(0, 1).unwrap();
    let baseline = render::at_frame(&d, 0).unwrap();
    d = parenting3d::assign(&d, &ids[1], Some(&ids[0]), t0).unwrap();
    assert_eq!(baseline.pixels, render::at_frame(&d, 0).unwrap().pixels);
    assert!(!aetherflow_headless::evaluate::layer_active(
        d.composition()
            .layers
            .iter()
            .find(|l| l.id == ids[0])
            .unwrap(),
        t0
    ));
    editor::feature(&mut d, "animated-3d.v1");
    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == ids[0])
        .unwrap()
        .tracks
        .push(Track {
            property: "objectPositionY".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    tangents: None,
                    time: t0,
                    value: serde_json::json!(0.),
                },
                Key {
                    tangents: None,
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(15.),
                },
            ],
        });
    d.validate().unwrap();
    let child = d
        .composition()
        .layers
        .iter()
        .find(|l| l.id == ids[1])
        .unwrap();
    assert_eq!(
        parenting3d::correction(&d, child, Time::new(1, 1).unwrap()).unwrap()[7],
        15.
    );
    assert_ne!(baseline.pixels, render::at_frame(&d, 12).unwrap().pixels);
}
