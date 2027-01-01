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
        area: None,
        barn_doors:None,
        emission: [0., 0., -1.],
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
        area: None,
        barn_doors:None,
        emission: [0., 0., -1.],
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
        area: None,
        barn_doors:None,
        emission: [0., 0., -1.],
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

#[test]
fn spotlight_falloff_feather_and_finite_shadow_segment() {
    let mut l = Resolved {
        area: None,
        barn_doors:None,
        vector: [0., 0., 10.],
        emission: [0., 0., -1.],
        source: Source {
            kind: Kind::Spot,
            distance: 10.,
            cone_angle: 120.,
            cone_feather: 50.,
            shadows: true,
            ..Default::default()
        },
    };
    let surface = Surface {
        specular: 0.,
        ..Default::default()
    };
    let shade = |l: &Resolved, cosine: f64, blockers: &[scene_lights::Occluder]| {
        let n = [(1. - cosine * cosine).sqrt(), 0., cosine];
        let p = [-10. * n[0], 0., 10. - 10. * cosine];
        scene_lights::contribution(
            &surface,
            p,
            n,
            n,
            [1.; 3],
            std::slice::from_ref(l),
            blockers,
        )[0]
    };
    assert_eq!(shade(&l, 1., &[]), 1.);
    let mid = (0.5 + 3_f64.sqrt() / 2.) / 2.;
    assert!((shade(&l, mid, &[]) - 0.5).abs() < 1e-12);
    assert_eq!(shade(&l, 0.4, &[]), 0.);
    assert_eq!(shade(&l, -1., &[]), 0.);
    let blocker = |z| [[-2., -2., z], [2., -2., z], [0., 2., z]];
    assert_eq!(shade(&l, 1., &[blocker(5.)]), 0.);
    assert_eq!(shade(&l, 1., &[blocker(11.)]), 1.);
    l.source.cone_feather = 0.;
    l.source.distance = 5.;
    assert!((shade(&l, mid, &[]) - 0.25).abs() < 1e-12);
}

#[test]
fn spotlight_track_transform_validation_and_round_trip() {
    let before = editor::blank();
    let mut session = Session::new(before.clone()).unwrap();
    session
        .apply(0, &[Command::AddSceneLight { kind: Kind::Spot }])
        .unwrap();
    let doc = session.snapshot().document;
    let id = doc.composition().layer_order.last().unwrap().clone();
    let mut ungated = doc.clone();
    ungated.required_features.retain(|s| s != "spotlight.v1");
    assert!(ungated.validate().is_err());
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
    session.redo(session.revision()).unwrap();
    for (name, a, b) in [
        ("lightConeAngle", 40., 80.),
        ("lightConeFeather", 0., 80.),
        ("objectRotationY", 0., 180.),
        ("objectPositionX", 100., 200.),
        ("lightDistance", 50., 150.),
    ] {
        for (t, value) in [(0, a), (1, b)] {
            let doc = session.snapshot().document;
            let layer = doc
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .unwrap();
            session
                .apply(
                    session.revision(),
                    &[editor::property(
                        layer,
                        name,
                        serde_json::json!(value),
                        Time::new(t, 1).unwrap(),
                        true,
                    )],
                )
                .unwrap();
        }
    }
    let doc = session.snapshot().document;
    let reopened = storage::parse_project(&doc.serialize().unwrap()).unwrap();
    assert_eq!(reopened, doc);
    let light = &scene_lights::resolved(&reopened, Time::new(1, 2).unwrap()).unwrap()[0];
    assert_eq!(
        [
            light.source.cone_angle,
            light.source.cone_feather,
            light.vector[0],
            light.source.distance
        ],
        [60., 40., 150., 100.]
    );
    assert!(light.emission[0] < -0.999999 && light.emission[2].abs() < 1e-10);
    for (angle, feather) in [(0., 0.), (180., 0.), (90., 101.), (90., -1.)] {
        let bad = Source {
            kind: Kind::Spot,
            cone_angle: angle,
            cone_feather: feather,
            ..Default::default()
        };
        assert!(session
            .apply(
                session.revision(),
                &[Command::LightSettings {
                    layer: id.clone(),
                    value: bad
                }]
            )
            .is_err());
        assert_eq!(session.snapshot().document, doc);
    }
}

#[test]
fn old_lights_keep_wire_shape_and_do_not_enable_spot_features() {
    for (kind, name) in [(Kind::Point, "point"), (Kind::Directional, "directional")] {
        let (doc, id) = scene_lights::create(&editor::blank(), kind).unwrap();
        let layer = doc.composition().layers.iter().find(|l| l.id == id).unwrap();
        assert_eq!(
            serde_json::to_value(layer.light.as_ref().unwrap()).unwrap(),
            serde_json::json!({
                "kind":name, "intensity":1.0, "color":[1.0,1.0,1.0],
                "distance":500.0, "shadows":false, "bias":0.05
            })
        );
        assert!(!doc.required_features.iter().any(|s| s == "spotlight.v1"));
        let mut session = Session::new(doc.clone()).unwrap();
        let command = editor::property(layer, "lightConeAngle", serde_json::json!(50.0),
            Time::new(0,1).unwrap(), true);
        assert!(session.apply(0, &[command]).is_err());
        assert_eq!(session.snapshot().document, doc);
    }
}

#[test]
fn spotlight_typed_creation_settings_and_creative_schema() {
    use aetherflow_headless::{capabilities, creative};
    use serde_json::json;
    let registry = capabilities::registry();
    let find = |id: &str| registry["capabilities"].as_array().unwrap().iter()
        .find(|item| item["id"] == id).unwrap();
    let create = &find("layer.light.create")["parameters"]["properties"]["kind"]["enum"];
    assert!(create.as_array().unwrap().contains(&json!("spot")));
    let settings = &find("layer.light.settings")["parameters"]["properties"]["value"]["properties"];
    assert_eq!(settings["cone_angle"]["maximum"], 179);
    assert_eq!(settings["cone_feather"]["maximum"], 100);
    let op: creative::Operation = serde_json::from_value(json!({"kind":"light","lightKind":"spot"})).unwrap();
    assert!(matches!(op,creative::Operation::Light{light_kind:Kind::Spot}));
    let mut session = Session::new(editor::blank()).unwrap();
    let cmd: Command = serde_json::from_value(json!({"op":"addSceneLight","kind":"spot"})).unwrap();
    capabilities::apply(&mut session,0,&[cmd],None).unwrap();
    let doc = session.snapshot().document;
    let id = doc.composition().layer_order.last().unwrap();
    let cmd: Command = serde_json::from_value(json!({"op":"lightSettings","layer":id,"value":{
        "kind":"spot","cone_angle":72.0,"cone_feather":25.0,"intensity":1.0,"distance":300.0,
        "color":[1.0,0.5,0.2],"bias":0.05,"shadows":true,"softness":20.0,"shadow_samples":8
    }})).unwrap();
    capabilities::apply(&mut session,1,&[cmd],None).unwrap();
    let lights = scene_lights::resolved(&session.snapshot().document, Time::new(0,1).unwrap()).unwrap();
    assert_eq!(lights[0].source.cone_angle,72.);
    assert_eq!(lights[0].source.cone_feather,25.);
    assert!(lights[0].source.shadows);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document,doc);
}

#[test]
fn spotlight_barn_doors_independent_angles_rotating_local_basis_and_keys(){
    use scene_lights::{BarnDoors,BARN_DOORS_FEATURE};
    let (mut doc,id)=scene_lights::create(&editor::blank(),Kind::Spot).unwrap();
    let layer=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    layer.object_transform.as_mut().unwrap().position=[0.,0.,100.];
    let source=layer.light.as_mut().unwrap();source.cone_angle=60.;source.cone_feather=0.;
    let t=Time::new(0,1).unwrap();
    let old=scene_lights::resolved(&doc,t).unwrap()[0].clone();
    assert_eq!(old.beam([30.,0.,0.]),1.);
    let mut session=Session::new(doc.clone()).unwrap();
    let mut src=old.source.clone();
    src.barn_doors=BarnDoors{enabled:true,right:50.,top:100.,feather:5.,..Default::default()};
    session.apply(0,&[Command::LightSettings{layer:id.clone(),value:src.clone()}]).unwrap();
    let authored=session.snapshot().document;
    assert!(authored.required_features.iter().any(|s|s==BARN_DOORS_FEATURE));
    let r=scene_lights::resolved(&authored,t).unwrap();
    let l=&r[0];
    // Right edge is independently 15°, inner at 10°. Top is cut at 0°;
    // left and bottom remain open. Probe exact tangent-slope midpoint.
    assert_eq!(l.beam([30.,20.,0.]),0.);
    assert_eq!(l.beam([-30.,20.,0.]),1.);
    assert_eq!(l.beam([-30.,-20.,0.]),0.);
    let x=50.*(10f64.to_radians().tan()+15f64.to_radians().tan());
    assert!((l.beam([x,20.,0.])-0.5).abs()<1e-12);
    let mut roll=authored.clone();
    roll.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().rotation[2]=90.;
    let q=scene_lights::resolved(&roll,t).unwrap();
    assert_eq!(q[0].beam([-20.,30.,0.]),0.);
    assert_eq!(q[0].beam([-20.,-30.,0.]),1.);
    // Disable retains authored shutters and exact old cone.
    let mut disabled=authored.clone();disabled.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().light.as_mut().unwrap().barn_doors.enabled=false;
    for point in [[0.,0.,0.],[30.,20.,0.],[-30.,-20.,0.],[100.,0.,0.],[0.,0.,200.]]{
        assert_eq!(scene_lights::resolved(&disabled,t).unwrap()[0].beam(point),old.beam(point));
    }
    let mut ungated=authored.clone();ungated.required_features.retain(|f|f!=BARN_DOORS_FEATURE);assert!(ungated.validate().is_err());
    let prior=session.revision();
    for (sec,value) in [(0,20.),(1,90.)]{
        let d=session.snapshot().document;let l=d.composition().layers.iter().find(|l|l.id==id).unwrap();
        session.apply(session.revision(),&[editor::property(l,"lightBarnDoorRight",serde_json::json!(value),Time::new(sec,1).unwrap(),true)]).unwrap();
    }
    let keyed=session.snapshot().document;
    assert_eq!(scene_lights::resolved(&keyed,Time::new(1,2).unwrap()).unwrap()[0].source.barn_doors.right,55.);
    assert_eq!(storage::parse_project(&keyed.serialize().unwrap()).unwrap(),keyed);
    session.undo(session.revision()).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,authored);
    assert!(prior>0);
    let bad=scene_lights::SettingsEdit{barn_door_right:Some(10.),..Default::default()};
    assert!(bad.apply(&Source{kind:Kind::Point,..Default::default()}).is_err());
    let mut wrong=src;wrong.kind=Kind::Point;assert!(session.apply(session.revision(),&[Command::LightSettings{layer:id,value:wrong}]).is_err());
}
