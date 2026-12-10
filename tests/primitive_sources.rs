use aetherflow_headless::{
    document::{Document, Time},
    editor, lighting,
    primitives::{self, SourceSettings},
    render, scene3d,
    session::{Command, Session},
};
#[test]
fn source_scale_matches_instance_scale_and_color_updates_existing_materials() {
    let (mut old, id) = primitives::add(&editor::blank(), "cube").unwrap();
    let source = old
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap()
        .source
        .clone()
        .unwrap();
    old.composition_mut().layers.retain(|l| l.id == id);
    old.composition_mut().layer_order = vec![id.clone()];
    let mut p = old
        .assets
        .iter()
        .find(|a| a.id == source)
        .unwrap()
        .primitive
        .clone()
        .unwrap();
    p.source = Some(SourceSettings {
        scale: [1.5, 0.6, 1.2],
        color: [0.8, 0.1, 0.05],
    });
    let updated =
        primitives::edit_source(&old, &source, "Editable cube".into(), p.clone()).unwrap();
    assert_eq!(old.composition().layers, updated.composition().layers);
    let mut expected = old.clone();
    expected.composition_mut().layers[0]
        .object_transform
        .as_mut()
        .unwrap()
        .scale = [1.5, 0.6, 1.2];
    let mut material = lighting::surface(&old, &id).unwrap();
    material.color = [0.8, 0.1, 0.05];
    let light = lighting::light(&expected);
    lighting::set(&mut expected, &id, material, light).unwrap();
    let t = Time::new(0, 1).unwrap();
    assert_eq!(
        render::at_time(&updated, t).unwrap().pixels,
        render::at_time(&expected, t).unwrap().pixels
    );
    assert_eq!(
        scene3d::selection_geometry(&updated, &updated.composition().layers[0], t).unwrap(),
        scene3d::selection_geometry(&expected, &expected.composition().layers[0], t).unwrap()
    );
    assert_eq!(
        Document::parse(&serde_json::to_vec(&updated).unwrap()).unwrap(),
        updated
    );
    let mut session = Session::new(old.clone()).unwrap();
    session
        .apply(
            session.revision(),
            &[Command::ReplaceDocument {
                document: updated.clone(),
            }],
        )
        .unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, old);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, updated);
    let mut custom = lighting::surface(&old, &id).unwrap();
    custom.color = [0., 1., 0.];
    let light = lighting::light(&old);
    lighting::set(&mut old, &id, custom.clone(), light).unwrap();
    let updated = primitives::edit_source(&old, &source, "Custom".into(), p).unwrap();
    custom.color = [0.8, 0.1, 0.05];
    assert_eq!(lighting::surface(&updated, &id).unwrap(), custom);
}
#[test]
fn root_without_layers_and_future_instances_inherit_validated_source_settings() {
    let (mut d, id) = primitives::add(&editor::blank(), "sphere").unwrap();
    let source = d
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap()
        .source
        .clone()
        .unwrap();
    d.composition_mut().layers.clear();
    d.composition_mut().layer_order.clear();
    lighting::prune(&mut d);
    let mut p = d
        .assets
        .iter()
        .find(|a| a.id == source)
        .unwrap()
        .primitive
        .clone()
        .unwrap();
    p.kind = "cylinder".into();
    p.segments = 48;
    p.source = Some(SourceSettings {
        scale: [0.5, 2., 0.5],
        color: [0.1, 0.8, 0.2],
    });
    let updated = primitives::edit_source(&d, &source, "Cylinder".into(), p.clone()).unwrap();
    let (layer, Command::ReplaceDocument { document }) =
        editor::instance_at(&updated, &source, 0).unwrap()
    else {
        panic!()
    };
    assert_eq!(
        lighting::surface(&document, &layer).unwrap().color,
        [0.1, 0.8, 0.2]
    );
    let mut invalid = updated.clone();
    invalid
        .required_features
        .retain(|f| f != "primitive-source-properties.v1");
    assert!(invalid.validate().is_err());
    p.source.as_mut().unwrap().scale[2] = 0.;
    assert!(primitives::edit_source(&d, &source, "Invalid".into(), p).is_err());
}

#[test]
fn source_color_reaches_distinct_and_rounded_materials_across_compositions() {
    let (mut doc, first) = primitives::add(&editor::blank(), "cube").unwrap();
    let source = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == first)
        .unwrap()
        .source
        .clone()
        .unwrap();
    let (second, Command::ReplaceDocument { document }) = editor::instance(&doc, &source).unwrap()
    else {
        panic!()
    };
    doc = document;
    let mut material = lighting::surface(&doc, &first).unwrap();
    material.color = material.color.map(|v| f64::from(v as f32));
    material.roughness = 0.73;
    let light = lighting::light(&doc);
    lighting::set(&mut doc, &first, material.clone(), light.clone()).unwrap();
    let mut other = material.clone();
    other.color = [0.9, 0.3, 0.1];
    other.specular = 0.61;
    lighting::set(&mut doc, &second, other.clone(), light).unwrap();
    let mut c = doc.composition().clone();
    c.id = "second-composition".into();
    c.name = "Second".into();
    c.layers.retain(|l| l.id == second);
    doc.composition_mut().layers.retain(|l| l.id != second);
    doc.composition_mut().layer_order.retain(|id| id != &second);
    c.layer_order = vec![second.clone()];
    doc.compositions.push(c);
    editor::feature(&mut doc, "composition-instances.v1");
    doc.validate().unwrap();
    let before = doc.clone();
    let color = [0.05, 0.8, 0.15];
    let mut primitive = doc
        .assets
        .iter()
        .find(|a| a.id == source)
        .unwrap()
        .primitive
        .clone()
        .unwrap();
    primitive.source = Some(SourceSettings {
        color,
        ..Default::default()
    });
    let updated = primitives::edit_source(&doc, &source, "Cube".into(), primitive).unwrap();
    material.color = color;
    other.color = color;
    assert_eq!(lighting::surface(&updated, &first).unwrap(), material);
    assert_eq!(lighting::surface(&updated, &second).unwrap(), other);
    assert_ne!(
        render::at_time(&before, Time::new(0, 1).unwrap())
            .unwrap()
            .pixels,
        render::at_time(&updated, Time::new(0, 1).unwrap())
            .unwrap()
            .pixels
    );
    let reopened = Document::parse(&serde_json::to_vec(&updated).unwrap()).unwrap();
    assert_eq!(lighting::surface(&reopened, &second).unwrap().color, color);
    let mut session = Session::new(before.clone()).unwrap();
    session
        .apply(
            session.revision(),
            &[Command::ReplaceDocument { document: updated }],
        )
        .unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
}
