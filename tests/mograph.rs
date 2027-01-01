use aetherflow_headless::{
    document::{Document, Key, Time, Track},
    editor,
    modifiers::{self, Modifier},
    mograph::{self, Field, Node, Source, Wire},
    parenting, render,
    session::{Command, Session},
    shape_contents,
};
fn t(n: i64) -> Time {
    Time::new(n, 2).unwrap()
}
fn fixture() -> Document {
    let mut doc = editor::blank();
    let c = doc.composition_mut();
    c.width = 64;
    c.height = 64;
    let l = &mut c.layers[0];
    l.size = [4.; 2];
    l.position = [8.; 2];
    l.color_linear = [1., 0., 0., 1.];
    l.visible = false;
    let input = Source::Layer(l.id.clone());
    mograph::create(&mut doc, input).unwrap();
    let mut grid = Modifier::new("grid", "grid".into());
    grid.node = Some(Node::Grid { rows: 2 });
    grid.values.insert("x".into(), 10.);
    grid.values.insert("y".into(), 20.);
    doc.composition_mut().layers[1].modifiers[1] = grid;
    doc.validate().unwrap();
    doc
}
fn points(doc: &Document, time: Time) -> Vec<[f64; 2]> {
    modifiers::instances_in(Some(doc), &doc.composition().layers[1], time, [10.; 2])
        .unwrap()
        .into_iter()
        .map(|(m, _)| parenting::point(m, [10.; 2]))
        .collect()
}
#[test]
fn timeline_undo_reopen_and_live_source() {
    let original = fixture();
    let id = original.composition().layers[1].id.clone();
    let mut s = Session::new(original.clone()).unwrap();
    let track = Track {
        property: modifiers::channel("grid", "x"),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: t(0),
                value: 10.into(),
                tangents: None,
            },
            Key {
                time: t(2),
                value: 20.into(),
                tangents: None,
            },
        ],
    };
    s.apply(
        s.revision(),
        &[Command::Track {
            layer: id,
            value: track,
        }],
    )
    .unwrap();
    let mut doc = s.snapshot().document;
    assert_eq!(points(&doc, t(1))[5], [40., 30.]);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, original);
    s.redo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, doc);
    editor::materialize_sources(&mut doc).unwrap();
    let saved = doc.serialize().unwrap();
    let mut reopened = Document::parse(&saved).unwrap();
    assert_eq!(reopened, doc);
    assert_eq!(reopened.assets.len(), 1);
    reopened.assets[0].color_linear = [0., 1., 0., 1.];
    let expanded = modifiers::expand(&reopened, t(1)).unwrap();
    assert_eq!(expanded.composition().layers.len(), 7);
    assert!(expanded
        .composition()
        .layers
        .iter()
        .all(|l| l.id == "solid-blue" || l.color_linear == [0., 1., 0., 1.]));
    assert_eq!(reopened.composition().layers.len(), 2);
}
#[test]
fn field_wires_and_order() {
    let mut d = fixture();
    let mut f = Modifier::new("field", "falloff".into());
    f.node = Some(Node::Field(Field::Spherical));
    for (name, v) in [("x", 10.), ("y", 10.), ("extent", 20.)] {
        f.values.insert(name.into(), v);
    }
    let mut op = Modifier::new("transform", "move".into());
    op.values.insert("y".into(), 8.);
    op.field_id = Some(f.id.clone());
    d.composition_mut().layers[1].modifiers.extend([op, f]);
    d.validate().unwrap();
    assert!(mograph::wires(&d.composition().layers[1]).contains(&Wire::Weight("falloff", "move")));
    assert_eq!(
        &points(&d, t(0))[..3],
        &[[10., 18.], [20., 14.], [30., 10.]]
    );
    d.composition_mut().layers[1].modifiers[3].node = Some(Node::Field(Field::Linear));
    assert_eq!(
        &points(&d, t(0))[..3],
        &[[10., 10.], [20., 14.], [30., 18.]]
    );
    d.composition_mut().layers[1].modifiers[3].node = Some(Node::Field(Field::Noise));
    let a = points(&d, t(0));
    assert_eq!(a, points(&d, t(2)));
    assert!(a[0][1] >= 10. && a[0][1] <= 18.);
    d.composition_mut().layers[1].modifiers.swap(1, 2);
    assert_ne!(a, points(&d, t(0)));
    d.composition_mut().layers[1].modifiers[1].field_id = Some("grid".into());
    assert!(d.validate().is_err());
}
#[test]
fn randomization_is_stable_by_cell_and_refuses_invalid_inputs() {
    let mut d = fixture();
    let mut r = Modifier::new("randomize", "jitter".into());
    r.node = Some(Node::Randomize);
    r.values.insert("x".into(), 2.);
    d.composition_mut().layers[1].modifiers.push(r);
    let a = points(&d, t(0));
    let old = modifiers::expand(&d, t(0)).unwrap();
    d.composition_mut().layers[1].modifiers[1].copies = 4;
    let new = modifiers::expand(&d, t(0)).unwrap();
    assert_eq!(
        old.composition().layer_order[4],
        new.composition().layer_order[5]
    );
    assert_eq!(a[3], points(&d, t(0))[4]);
    assert_ne!(a[3], [10., 30.]);
    d.composition_mut().layers[1].modifiers[1].copies = 33;
    assert!(d.validate().is_err());
    let mut d = fixture();
    d.composition_mut().layers[1].scene_3d = true;
    assert!(d.validate().is_err());
    let mut d = fixture();
    d.required_features.retain(|f| f != mograph::FEATURE);
    assert!(d.validate().is_err());
    let mut d = fixture();
    let id = d.composition().layers[1].id.clone();
    d.composition_mut().layers[1].modifiers[0].node = Some(Node::Input(Source::Layer(id)));
    assert!(d.validate().is_err());
}
#[test]
fn shape_path_count_orientation_wrap_edit_and_zero_length() {
    let (mut d, item, id) =
        shape_contents::create_item_layer_at(&fixture(), false, [0.; 2], [40.; 2]).unwrap();
    let a = d.assets.iter().position(|a| a.id == item).unwrap();
    let g = d.assets[a].path_geometry.as_mut().unwrap();
    g.closed = false;
    g.points = vec![
        [10., 10.],
        [10., 10.],
        [10., 20.],
        [10., 40.],
        [10., 30.],
        [10., 40.],
    ];
    let mut path = Modifier::new("path", "along".into());
    path.node = Some(Node::Path {
        layer: id.clone(),
        orient: true,
        wrap: false,
    });
    d.composition_mut().layers[1].modifiers[1] = path.clone();
    d.composition_mut().layers[2].path_style =
        Some(aetherflow_headless::document::PathStyleV1::new_path_default(false));
    d.validate().unwrap();
    let samples = mograph::path_samples(Some(&d), &path, t(0)).unwrap();
    for (i, (p, angle)) in samples.iter().enumerate() {
        assert!((p[1] - 10. - 15. * i as f64).abs() < 0.06);
        assert!((angle - 90.).abs() < 0.01);
    }
    let p = points(&d, t(0));
    assert!((p[1][1] - 25.).abs() < 0.06);
    d.composition_mut().layers[2].position[0] += 4.;
    assert!((points(&d, t(0))[1][0] - 14.).abs() < 0.06);
    path.node = Some(Node::Path {
        layer: id,
        orient: false,
        wrap: true,
    });
    path.values.insert("offset".into(), 1.);
    let wrapped = mograph::path_samples(Some(&d), &path, t(0)).unwrap();
    assert!((wrapped[2].0[1] - 30.).abs() < 0.06);
    assert_eq!(wrapped[0].1, 0.);
    let g = d.assets[a].path_geometry.as_mut().unwrap();
    g.closed = true;
    g.points = [[0., 0.], [20., 0.], [20., 20.], [0., 20.]]
        .into_iter()
        .flat_map(|p| [p; 3])
        .collect();
    path.copies = 4;
    let closed = mograph::path_samples(Some(&d), &path, t(0)).unwrap();
    assert_ne!(closed[0].0, closed[3].0);
    d.assets[a]
        .path_geometry
        .as_mut()
        .unwrap()
        .points
        .fill([0., 0.]);
    assert!(mograph::path_samples(Some(&d), &path, t(0)).is_err());
}
#[test]
#[ignore = "requires native GPU validation lease"]
fn native_gpu_grid_pixel_oracle() {
    let doc = fixture();
    let image = render::at_time_gpu_cancelable(&doc, t(0), &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    for y in [10, 30] {
        for x in [10, 20, 30] {
            assert_eq!(image.pixels[y * 64 + x], [1., 0., 0., 1.]);
        }
    }
    assert_eq!(image.pixels[10 * 64 + 16], [0.; 4]);

    use aetherflow_headless::node_graph as graph;
    let mut doc = doc;
    let mut g = graph::Graph::default();
    let mut source = graph::new_node(&g, "source");
    source.layer = Some(doc.composition().layers[1].id.clone());
    let source_id = source.id.clone();
    g.nodes.push(source);
    let mut output = graph::new_node(&g, "output");
    output.source = Some(source_id);
    g.nodes.push(output);
    g.enabled = true;
    graph::store(&mut doc, &g);
    doc.validate().unwrap();
    let graph_image = render::at_time_gpu_cancelable(&doc, t(0), &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(graph_image.pixels, image.pixels);
}

#[test]
#[ignore = "requires native GPU validation lease"]
fn native_gpu_shape_field_and_editable_source() {
    use aetherflow_headless::{creative, export};
    let mut doc = fixture();
    let c = doc.composition_mut();
    c.width = 600;
    c.height = 400;
    c.layers[0].size = [8., 36.];
    c.layers[0].color_linear = [0.06, 0.85, 0.69, 1.];
    c.layers[1].transform.anchor = [4., 18.];
    c.layers[1].size = [8., 36.];
    let bg = creative::solid(
        "bg".into(),
        "Background".into(),
        [600., 400.],
        [0.; 2],
        [0.008, 0.017, 0.04, 1.],
        None,
    );
    c.layer_order.insert(0, bg.id.clone());
    c.layers.push(bg);
    let (mut d, _, curve) =
        shape_contents::create_item_layer_at(&doc, true, [80., 80.], [440., 240.]).unwrap();
    let c = d.composition_mut();
    c.layers.iter_mut().find(|l| l.id == curve).unwrap().visible = false;
    let mut p = Modifier::new("path", "ellipse".into());
    p.node = Some(Node::Path {
        layer: curve,
        orient: true,
        wrap: false,
    });
    p.copies = 48;
    let mut f = Modifier::new("field", "gradient".into());
    f.node = Some(Node::Field(Field::Linear));
    f.values.insert("x".into(), 80.);
    f.values.insert("extent".into(), 440.);
    let mut op = Modifier::new("transform", "growth".into());
    op.values.insert("scale".into(), 1.85);
    op.field_id = Some(f.id.clone());
    let generator = c
        .layers
        .iter_mut()
        .find(|l| mograph::source(l).is_some())
        .unwrap();
    generator.modifiers.truncate(1);
    generator.modifiers.extend([p, op, f]);
    let before = d.serialize().unwrap();
    let frame = render::at_time_gpu_cancelable(&d, t(0), &|| false).unwrap();
    let image = frame.readback_image().unwrap();
    let colored = |x: usize, y: usize| image.pixels[y * 600usize + x][1] > 0.5;
    assert!(colored(80usize, 200usize) && colored(520usize, 200usize));
    assert!(
        !colored(300usize, 200usize) && !colored(105usize, 200usize) && colored(545usize, 200usize)
    );
    assert_eq!(d.serialize().unwrap(), before);
    let reopened = Document::parse(&before).unwrap();
    assert_eq!(
        render::at_time_gpu_cancelable(&reopened, t(0), &|| false)
            .unwrap()
            .readback_image()
            .unwrap()
            .pixels,
        image.pixels
    );
    if let Some(dir) = std::env::var_os("AF_MOGRAPH_EVIDENCE") {
        let dir = std::path::PathBuf::from(dir);
        let png = export::gpu_image_bytes(
            &frame,
            export::ImageFormat::Png8,
            None,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        std::fs::write(dir.join("ellipse.png"), png).unwrap();
        std::fs::write(dir.join("ellipse.json"), before).unwrap();
    }
    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == "solid-blue")
        .unwrap()
        .color_linear = [1., 0., 0., 1.];
    let changed = render::at_time_gpu_cancelable(&d, t(0), &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(changed.pixels[200 * 600 + 520], [1., 0., 0., 1.]);
}
