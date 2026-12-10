use aetherflow_headless::{
    editor,
    lighting::{self, Light, Surface},
    render,
    session::{Command, Session},
    storage,
};
#[test]
fn surface_shading_is_finite_and_has_known_diffuse_response() {
    let surface = Surface {
        color: [0.5, 0.25, 0.],
        specular: 0.,
        emission: 0.,
        ..Default::default()
    };
    let light = Light {
        ambient: 0.,
        direction: [0., 0., 1.],
        ..Default::default()
    };
    assert_eq!(
        lighting::shade(&surface, &light, [0., 0., 1.], [0., 0., 1.]),
        [0.5, 0.25, 0.]
    );
    assert_eq!(
        lighting::shade(&surface, &light, [1., 0., 0.], [0., 0., 1.]),
        [0.; 3]
    );
    for roughness in [0., 0.04, 0.5, 1.] {
        let s = Surface {
            roughness,
            ..Default::default()
        };
        assert!(lighting::shade(&s, &light, [0.; 3], [0.; 3])
            .iter()
            .all(|v| v.is_finite()));
    }
}

#[test]
fn emission_color_tints_material_output_and_persists_feature() {
    let surface = Surface {
        color: [0., 0., 0.],
        emission: 2.,
        emission_color: [0.1, 0.4, 0.9],
        ..Default::default()
    };
    let light = Light {
        ambient: 0.,
        intensity: 0.,
        ..Default::default()
    };
    assert_eq!(
        lighting::shade(&surface, &light, [0., 0., 1.], [0., 0., 1.]),
        [0.2, 0.8, 1.8]
    );
    let (mut doc, id) = aetherflow_headless::primitives::add(&editor::blank(), "sphere").unwrap();
    lighting::set(&mut doc, &id, surface, light).unwrap();
    assert!(doc
        .required_features
        .iter()
        .any(|f| f == "emission-color.v1"));
    let reopened = storage::parse_project(&doc.serialize().unwrap()).unwrap();
    assert_eq!(
        lighting::surface(&reopened, &id).unwrap().emission_color,
        [0.1, 0.4, 0.9]
    );
}

#[test]
fn transmission_is_bounded_versioned_and_persists() {
    let (mut doc, id) = aetherflow_headless::primitives::add(&editor::blank(), "sphere").unwrap();
    let surface = Surface {
        transmission: 0.65,
        ..Default::default()
    };
    lighting::set(&mut doc, &id, surface, Light::default()).unwrap();
    assert!(doc
        .required_features
        .iter()
        .any(|f| f == "transmission-material.v1"));
    assert!(doc
        .required_features
        .iter()
        .any(|f| f == "screen-refraction.v1"));
    let reopened = storage::parse_project(&doc.serialize().unwrap()).unwrap();
    assert_eq!(
        lighting::surface(&reopened, &id).unwrap().transmission,
        0.65
    );

    let mut missing = reopened.clone();
    missing
        .required_features
        .retain(|f| f != "transmission-material.v1");
    assert!(missing.validate().is_err());

    let mut invalid = reopened;
    invalid.extensions.get_mut(lighting::EXT).unwrap()["materials"][&id]["transmission"] =
        2.0.into();
    assert!(invalid.validate().is_err());
}

#[test]
fn mesh_material_changes_render_and_survives_save_undo_duplicate() {
    let mut d = storage::open(std::path::Path::new("examples/timeline-playground.json")).unwrap();
    let mut layer = d
        .composition()
        .layers
        .iter()
        .find(|l| l.source.as_deref() == Some("cube"))
        .unwrap()
        .clone();
    layer.timing = None;
    layer.tracks.clear();
    layer.position = [0., 0.];
    layer.transform = Default::default();
    layer.scene_3d = true;
    layer.object_transform = Some(Default::default());
    let id = layer.id.clone();
    d.composition_mut().layers = vec![layer];
    d.composition_mut().layer_order = vec![id.clone()];
    editor::feature(&mut d, "scene-3d.v1");
    let baseline = render::at_frame(&d, 0).unwrap();
    let mut session = Session::new(d.clone()).unwrap();
    lighting::set(
        &mut d,
        &id,
        Surface {
            color: [1., 0., 0.],
            specular: 0.,
            ..Default::default()
        },
        Light::default(),
    )
    .unwrap();
    let output = render::at_frame(&d, 0).unwrap();
    assert_ne!(baseline.pixels, output.pixels);
    assert!(output.pixels.iter().any(|p| p[0] > 0.));
    assert!(output.pixels.iter().all(|p| p[1] == 0. && p[2] == 0.));
    let restored = storage::parse_project(&d.serialize().unwrap()).unwrap();
    assert_eq!(
        output.pixels,
        render::at_frame(&restored, 0).unwrap().pixels
    );
    session
        .apply(
            session.revision(),
            &[Command::ReplaceDocument { document: d }],
        )
        .unwrap();
    let (copy, commands) = editor::duplicate(&session.snapshot().document, &id).unwrap();
    session.apply(session.revision(), &commands).unwrap();
    assert_eq!(
        lighting::surface(&session.snapshot().document, &id),
        lighting::surface(&session.snapshot().document, &copy)
    );
    session.undo(session.revision()).unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(
        baseline.pixels,
        render::at_frame(&session.snapshot().document, 0)
            .unwrap()
            .pixels
    );
}

#[test]
fn fill_light_adds_directional_color_without_duplicating_ambient() {
    let s = Surface {
        color: [0.5, 0.25, 0.],
        specular: 0.,
        emission: 0.1,
        ..Default::default()
    };
    let key = Light {
        ambient: 0.2,
        intensity: 1.,
        direction: [0., 0., 1.],
        ..Default::default()
    };
    let mut light = key.clone();
    light.fill = Some(lighting::Directional {
        color: [0., 1., 0.],
        intensity: 2.,
        direction: [0., 0., 1.],
    });
    let base = lighting::shade(&s, &key, [0., 0., 1.], [0., 0., 1.]);
    let lit = lighting::shade(&s, &light, [0., 0., 1.], [0., 0., 1.]);
    assert_eq!(lit, [base[0], base[1] + 0.5, base[2]]);
    light.fill.as_mut().unwrap().direction = [0., 0., -1.];
    assert_eq!(
        lighting::shade(&s, &light, [0., 0., 1.], [0., 0., 1.]),
        base
    );
    light.fill.as_mut().unwrap().intensity = 0.;
    assert_eq!(
        lighting::shade(&s, &light, [0., 0., 1.], [0., 0., 1.]),
        base
    );
}

#[test]
fn fill_light_commands_restore_and_reject_invalid_edits_atomically() {
    let (doc, id) = aetherflow_headless::primitives::add(&editor::blank(), "sphere").unwrap();
    let mut session = Session::new(doc).unwrap();
    let before = session.snapshot().document;
    let surface = lighting::surface(&before, &id).unwrap();
    let mut light = lighting::light(&before);
    light.fill = Some(Default::default());
    session
        .apply(
            session.revision(),
            &[Command::Material {
                layer: id.clone(),
                surface: surface.clone(),
                light: light.clone(),
            }],
        )
        .unwrap();
    let after = session.snapshot().document;
    let restored = storage::parse_project(&after.serialize().unwrap()).unwrap();
    assert_eq!(after, restored);
    let mut missing = restored.clone();
    missing.required_features.retain(|f| f != "fill-light.v1");
    assert!(missing.validate().is_err());
    light.fill.as_mut().unwrap().direction = [0.; 3];
    assert!(session
        .apply(
            session.revision(),
            &[Command::Material {
                layer: id,
                surface,
                light
            }]
        )
        .is_err());
    assert_eq!(session.snapshot().document, after);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, after);
}

#[test]
fn light_controller_animates_direction_and_is_undoable() {
    use aetherflow_headless::document::Time;
    let (doc, _) = aetherflow_headless::primitives::add(&editor::blank(), "sphere").unwrap();
    let before = doc.clone();
    let mut s = Session::new(doc).unwrap();
    s.apply(s.revision(), &[Command::AddLightController {}])
        .unwrap();
    let created = s.snapshot().document;
    let id = lighting::light(&created).controller.unwrap();
    assert_eq!(
        created
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .kind,
        "null"
    );
    assert_eq!(lighting::create_controller(&created).unwrap().0, created);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, before);
    s.redo(s.revision()).unwrap();
    for (time, value) in [(0, 0.), (1, 90.)] {
        s.apply(
            s.revision(),
            &[editor::property(
                s.snapshot()
                    .document
                    .composition()
                    .layers
                    .iter()
                    .find(|l| l.id == id)
                    .unwrap(),
                "objectRotationY",
                serde_json::json!(value),
                Time::new(time, 1).unwrap(),
                true,
            )],
        )
        .unwrap();
    }
    let doc = s.snapshot().document;
    let base = lighting::light(&doc).direction;
    let at = lighting::at_time(&doc, Time::new(1, 1).unwrap())
        .unwrap()
        .direction;
    for (a, b) in at.into_iter().zip([base[2], base[1], -base[0]]) {
        assert!((a - b).abs() < 1e-10);
    }
    let saved = storage::parse_project(&doc.serialize().unwrap()).unwrap();
    assert_eq!(saved, doc);
    let mut hidden = doc.clone();
    hidden
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .visible = false;
    assert_eq!(
        lighting::at_time(&hidden, Time::new(0, 1).unwrap())
            .unwrap()
            .intensity,
        0.
    );
    let mut missing = doc;
    missing
        .required_features
        .retain(|f| f != "light-controller.v1");
    assert!(missing.validate().is_err());
}
