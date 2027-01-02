use aetherflow_headless as af;
use af::{
    document::{Document, Time},
    modifiers::Modifier,
    session::{Command, Session},
};

fn fixture() -> (Document, String, Vec<String>) {
    let mut d = af::editor::blank();
    d.composition_mut().width = 160;
    d.composition_mut().height = 96;
    let (mut d, source) = af::primitives::add(&d, "cube").unwrap();
    let mut ids = vec![];
    for _ in 0..4 {
        let (mut next, id) = af::mograph3d::create(&d, &source).unwrap();
        let l = next
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap();
        l.visible = false;
        l.modifiers
            .iter_mut()
            .find(|m| m.id == "array-1")
            .unwrap()
            .copies = 64;
        next.validate().unwrap();
        ids.push(id);
        d = next;
    }
    (d, source, ids)
}
fn found<'a>(d: &'a Document, id: &str) -> &'a af::document::Layer {
    d.composition().layers.iter().find(|l| l.id == id).unwrap()
}
#[test]
fn hidden_native_mesh_controllers_do_not_charge_placements_but_preserve_graph_and_undo() {
    let (d, source, ids) = fixture();
    let before = d.clone();
    let mut s = Session::new(d).unwrap();
    let authored = found(&before, &ids[0]).modifiers.clone();
    for id in &ids {
        let plan = af::mograph3d::plan(
            &before,
            id,
            Time::new(0, 1).unwrap(),
            af::parenting3d::IDENTITY,
        )
        .unwrap();
        assert_eq!(plan.placements.len(), 64);
        assert_eq!(plan.source_layer.id, source);
    }
    // All four native controllers can now render independently. Undo and
    // visibility still preserve the authored graph and source identity.
    let enable = |id: &str| Command::Visible {layer:id.into(),value:true};
    for id in &ids {
        s.apply(s.revision(), &[enable(id)]).unwrap();
    }
    assert_eq!(found(s.document(), &ids[0]).modifiers, authored);
    assert_eq!(Document::parse(&s.document().serialize().unwrap()).unwrap(),*s.document());
    for _ in &ids {s.undo(s.revision()).unwrap();}
    assert_eq!(s.document(), &before);
}
#[test]
fn hidden_mesh_per_owner_and_hidden_2d_expansion_keep_prior_bounds() {
    let (mut d, _, ids) = fixture();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == ids[0])
        .unwrap();
    let mut extra = Modifier::new("array", "second-large-array".into());
    extra.copies = 64;
    l.modifiers.push(extra);
    d.validate().unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==ids[0]).unwrap();
    let mut extra=Modifier::new("array","third-large-array".into());extra.copies=5; l.modifiers.push(extra);
    assert_eq!(d.validate().unwrap_err().code, "LIMIT_EXCEEDED");
    let mut d = af::editor::blank();
    let source = d.composition().layers[0].clone();
    for i in 0..5 {
        let mut l = source.clone();
        l.id = format!("hidden-2d-array-{i}");
        l.name = l.id.clone();
        l.visible = false;
        let mut m = Modifier::new("array", format!("array-{i}"));
        m.copies = 64;
        l.modifiers = vec![m];
        d.composition_mut().layer_order.push(l.id.clone());
        d.composition_mut().layers.push(l);
    }
    af::editor::feature(&mut d, "layer-modifiers.v1");
    assert_eq!(
        d.validate().unwrap_err().code,
        "LIMIT_EXCEEDED",
        "hidden legacy 2D still expands and must remain bounded"
    );
}
#[test]
#[ignore = "exclusive native Metal"]
fn actual_hidden_mesh_counts_do_not_change_render_and_visible_admission() {
    let (d, source, ids) = fixture();
    let draw = |doc: &Document| {
        af::gpu_scene::take_used();
        let x =
            af::render::at_time_gpu_preview_cancelable(doc, Time::new(0, 1).unwrap(), 1, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
        assert!(af::gpu_scene::take_used());
        x.pixels
    };
    let before = draw(&d);
    let mut compact = d.clone();
    for l in &mut compact.composition_mut().layers {
        if ids.contains(&l.id) {
            l.modifiers
                .iter_mut()
                .find(|m| m.id == "array-1")
                .unwrap()
                .copies = 1;
        }
    }
    compact.validate().unwrap();
    assert_eq!(draw(&compact), before);
    assert_eq!(found(&d, &source), found(&compact, &source));
    let mut s = Session::new(d).unwrap();
    s.apply(
        s.revision(),
        &[Command::Visible {
            layer: ids[0].clone(),
            value: true,
        }],
    )
    .unwrap();
    // Move the newly visible native controller so a pixel change is certain.
    let pose = found(s.document(), &ids[0])
        .object_transform
        .clone()
        .unwrap();
    s.apply(
        s.revision(),
        &[Command::Transform3d {
            layer: ids[0].clone(),
            position: [
                pose.position[0] + 15.,
                pose.position[1] + 8.,
                pose.position[2],
            ],
            rotation: pose.rotation,
            scale: pose.scale,
        }],
    )
    .unwrap();
    assert_ne!(draw(s.document()), before);
    s.undo(s.revision()).unwrap();
    s.undo(s.revision()).unwrap();
    assert_eq!(draw(s.document()), before);
}
