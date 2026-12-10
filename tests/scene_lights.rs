use aetherflow_headless::{
    document::Time,
    editor, evaluate,
    lighting::Surface,
    scene_lights::{self, Kind, Resolved, Source},
    session::{Command, Session},
    storage,
};
#[test]
fn point_falloff_and_shadow_intersection_have_independent_expectations() {
    let surface = Surface {
        specular: 0.,
        ..Default::default()
    };
    let mut light = Resolved {
        vector: [0., 0., 20.],
        source: Source {
            kind: Kind::Point,
            distance: 10.,
            ..Default::default()
        },
    };
    let shade = |l: &Resolved, triangles: &[scene_lights::Occluder]| {
        scene_lights::contribution(
            &surface,
            [0.; 3],
            [0., 0., 1.],
            [0., 0., 1.],
            [1.; 3],
            std::slice::from_ref(l),
            triangles,
        )
    };
    assert_eq!(shade(&light, &[]), [0.25; 3]);
    light.vector[2] = 10.;
    assert_eq!(shade(&light, &[]), [1.; 3]);
    let triangle = [[-2., -2., 5.], [2., -2., 5.], [0., 2., 5.]];
    light.source.shadows = true;
    assert_eq!(shade(&light, &[triangle]), [0.; 3]);
    light.vector[2] = 2.;
    assert_eq!(shade(&light, &[triangle]), [25.; 3]);
    assert!(!scene_lights::blocked(
        [0.; 3],
        [0., 0., -1.],
        100.,
        0.05,
        &[triangle]
    ));
    assert!(!scene_lights::blocked(
        [0., 0., 5.],
        [0., 0., 1.],
        100.,
        0.05,
        &[triangle]
    ));
    light.vector = [0.; 3];
    assert!(shade(&light, &[]).iter().all(|v| v.is_finite()));
}

#[test]
fn transparent_shadow_transport_attenuates_direct_light_without_erasing_it() {
    let light = Resolved {
        vector: [0., 0., 10.],
        source: Source {
            kind: Kind::Point,
            shadows: true,
            distance: 10.,
            ..Default::default()
        },
    };
    let triangle = [[-2., -2., 5.], [2., -2., 5.], [0., 2., 5.]];
    let visible = scene_lights::visibility_with_transparent(
        &light,
        [0.; 3],
        &[],
        &[scene_lights::TransparentOccluder {
            triangle,
            transmission: 0.5,
            color: [1.; 3],
        }],
    );
    assert!((visible - 0.5).abs() < 1e-12);
    let clear = scene_lights::visibility_with_transparent(
        &light,
        [0.; 3],
        &[],
        &[scene_lights::TransparentOccluder {
            triangle,
            transmission: 1.,
            color: [1.; 3],
        }],
    );
    assert_eq!(clear, 1.);
}

#[test]
fn colored_transparent_shadow_transport_preserves_channel_tint() {
    let light = Resolved {
        vector: [0., 0., 10.],
        source: Source {
            kind: Kind::Point,
            shadows: true,
            distance: 10.,
            ..Default::default()
        },
    };
    let triangle = [[-2., -2., 5.], [2., -2., 5.], [0., 2., 5.]];
    let lights = [light.clone()];
    let white = scene_lights::contribution_with_transparent(
        &aetherflow_headless::lighting::Surface::default(),
        [0.; 3],
        [0., 0., 1.],
        [0., 0., 1.],
        [1.; 3],
        &lights,
        &[],
        &[scene_lights::TransparentOccluder {
            triangle,
            transmission: 0.5,
            color: [1.; 3],
        }],
    );
    let tinted = scene_lights::contribution_with_transparent(
        &aetherflow_headless::lighting::Surface::default(),
        [0.; 3],
        [0., 0., 1.],
        [0., 0., 1.],
        [1.; 3],
        &[light],
        &[],
        &[scene_lights::TransparentOccluder {
            triangle,
            transmission: 0.5,
            color: [0.2, 0.6, 1.],
        }],
    );
    assert!((tinted[0] / white[0] - 0.2).abs() < 1e-12);
    assert!((tinted[1] / white[1] - 0.6).abs() < 1e-12);
    assert!((tinted[2] / white[2] - 1.).abs() < 1e-12);
}
#[test]
fn light_creation_animation_save_undo_and_visibility() {
    let before = editor::blank();
    let mut session = Session::new(before.clone()).unwrap();
    session
        .apply(0, &[Command::AddSceneLight { kind: Kind::Point }])
        .unwrap();
    let doc = session.snapshot().document;
    let id = doc.composition().layer_order.last().unwrap().clone();
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    assert!(layer.source.is_none());
    assert!(!evaluate::layer_active(layer, Time::new(0, 1).unwrap()));
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
    session.redo(session.revision()).unwrap();
    for (t, v) in [(0, 0.), (1, 2.)] {
        let doc = session.snapshot().document;
        let l = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap();
        session
            .apply(
                session.revision(),
                &[editor::property(
                    l,
                    "lightIntensity",
                    serde_json::json!(v),
                    Time::new(t, 1).unwrap(),
                    true,
                )],
            )
            .unwrap();
    }
    let doc = session.snapshot().document;
    assert_eq!(
        scene_lights::resolved(&doc, Time::new(1, 2).unwrap()).unwrap()[0]
            .source
            .intensity,
        1.
    );
    assert_eq!(
        storage::parse_project(&doc.serialize().unwrap()).unwrap(),
        doc
    );
    aetherflow_headless::media::purge_caches();
    assert_eq!(
        scene_lights::resolved(&doc, Time::new(1, 2).unwrap()).unwrap()[0]
            .source
            .intensity,
        1.
    );
    let mut hidden = doc.clone();
    hidden
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .visible = false;
    assert!(scene_lights::resolved(&hidden, Time::new(0, 1).unwrap())
        .unwrap()
        .is_empty());
    let revision = session.revision();
    assert!(session
        .apply(
            revision - 1,
            &[Command::AddSceneLight { kind: Kind::Point }]
        )
        .is_err());
    assert_eq!(session.snapshot().document, doc);
    let mut invalid = doc.clone();
    invalid.required_features.retain(|f| f != "scene-lights.v1");
    assert!(invalid.validate().is_err());
}
#[test]
fn directional_rotation_and_light_limit_are_validated() {
    let (mut doc, id) = scene_lights::create(&editor::blank(), Kind::Directional).unwrap();
    doc.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap()
        .rotation[1] = 90.;
    let light = scene_lights::resolved(&doc, Time::new(0, 1).unwrap())
        .unwrap()
        .remove(0);
    assert!((light.vector[0] - 1.).abs() < 1e-10);
    assert!(light.vector[2].abs() < 1e-10);
    for _ in 1..8 {
        doc = scene_lights::create(&doc, Kind::Point).unwrap().0;
    }
    assert!(scene_lights::create(&doc, Kind::Point).is_err());
}

#[test]
fn opening_legacy_sources_does_not_materialize_light_layers() {
    let (mut doc, id) = scene_lights::create(&editor::blank(), Kind::Point).unwrap();
    editor::materialize_sources(&mut doc).unwrap();
    let light = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    assert!(light.source.is_none());
    assert!(light.light.is_some());
    doc.validate().unwrap();
}
