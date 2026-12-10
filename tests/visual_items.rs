use aetherflow_headless::{
    document::{Document, Shape},
    editor, evaluate,
    session::{Command, Session},
};
#[test]
fn root_shape_dimensions_and_color_update_instances_preserve_overrides_and_undo() {
    let mut d = editor::blank();
    {
        let l = &mut d.composition_mut().layers[0];
        l.size = [10., 10.];
        l.shape = Some(Shape {
            kind: "rectangle".into(),
            points: vec![[0., 0.], [10., 10.]],
        });
    }
    editor::feature(&mut d, "shape-masks.v1");
    editor::materialize_sources(&mut d).unwrap();
    let id = d.composition().layers[0].source.clone().unwrap();
    let (_, Command::ReplaceDocument { document: mut d }) = editor::instance(&d, &id).unwrap()
    else {
        panic!()
    };
    d.composition_mut()
        .layers
        .last_mut()
        .unwrap()
        .shape
        .as_mut()
        .unwrap()
        .points[1] = [8., 8.];
    let old = d.clone();
    let updated = editor::visual_item(&d, &id, [20., 30.], [0., 1., 0., 1.]).unwrap();
    let item = updated.assets.iter().find(|a| a.id == id).unwrap();
    assert_eq!(item.size, [20., 30.]);
    assert_eq!(item.shape.as_ref().unwrap().points[1], [20., 30.]);
    assert_eq!(updated.composition().layers[0].shape, item.shape);
    assert_eq!(
        updated
            .composition()
            .layers
            .last()
            .unwrap()
            .shape
            .as_ref()
            .unwrap()
            .points[1],
        [8., 8.]
    );
    for l in &updated.composition().layers {
        if l.source.as_deref() == Some(&id) {
            assert_eq!(
                evaluate::material(&updated, l),
                ([20., 30.], [0., 1., 0., 1.])
            );
        }
    }
    assert_eq!(
        Document::parse(&serde_json::to_vec(&updated).unwrap()).unwrap(),
        updated
    );
    let mut s = Session::new(old.clone()).unwrap();
    s.apply(
        s.revision(),
        &[Command::ReplaceDocument { document: updated }],
    )
    .unwrap();
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, old);
    let mut root_only = old;
    root_only.composition_mut().layers.clear();
    root_only.composition_mut().layer_order.clear();
    assert!(editor::visual_item(&root_only, &id, [40., 40.], [1., 0., 0., 1.]).is_ok());
    assert!(editor::visual_item(&root_only, &id, [0., 40.], [1., 0., 0., 1.]).is_err());
}
