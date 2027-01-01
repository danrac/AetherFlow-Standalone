use aetherflow_headless::{
    curve3d::{self as cv, cross, dot, Curve, Knot},
    document::{Document, Time},
    editor,
    modifiers::{self, Modifier},
    mograph::{self, Field, Node, Source, Wire},
    mograph3d as spatial, parenting3d as mat, primitives,
    session::{Command, Session},
    shape_contents,
};
fn t(n: i64) -> Time {
    Time::new(n, 2).unwrap()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "{a} vs {b}")
}
#[test]
fn nonplanar_arc_length_and_transport() {
    let mut a = Knot::new(1, [0.; 3]);
    let mut b = Knot::new(2, [0., 3., 4.]);
    a.outgoing = [0., 1., 4. / 3.];
    b.incoming = [0., -1., -4. / 3.];
    let c = Curve {
        knots: vec![a, b],
        closed: false,
        up: [0., 3., 4.],
    };
    let table = c.table(mat::IDENTITY, t(0)).unwrap();
    close(*table.distance.last().unwrap(), 5.);
    let mid = table.sample(0.5, false).unwrap();
    close(mid.position[1], 1.5);
    close(mid.position[2], 2.);
    close(table.sample(1.5, true).unwrap().position[2], 2.);
    close(table.sample(1.5, false).unwrap().position[2], 4.);
    let mut c = Curve::default();
    c.closed = true;
    let mut matrix = mat::IDENTITY;
    matrix[0] = -1.2;
    matrix[5] = 0.67;
    let closed = c.table(matrix, t(0)).unwrap();
    assert!(closed.frames.len() > 10);
    assert!(closed.distance.windows(2).all(|w| w[0] < w[1]));
    for f in &closed.frames {
        close(dot(f.normal, f.tangent), 0.);
        close(dot(cross(f.tangent, f.normal), f.binormal), 1.);
    }
    assert_eq!(
        closed.frames.first().unwrap().normal,
        closed.frames.last().unwrap().normal
    );
    assert_eq!(
        closed.sample(0., false).unwrap().position,
        closed.sample(1., false).unwrap().position
    );
    for k in &mut c.knots {
        *k = Knot::new(k.id, [0.; 3]);
    }
    assert!(c.table(mat::IDENTITY, t(0)).is_err());
}
#[test]
fn spatial_knots_are_local_keyable_and_undoable() {
    let (d, id) = cv::create(&editor::blank()).unwrap();
    let l = d.composition().layers.iter().find(|l| l.id == id).unwrap();
    let item = l.source.clone().unwrap();
    let mut curve = cv::get(&d, l).unwrap();
    curve.knots[0].edit(2, -50., t(0), true).unwrap();
    curve.knots[0].edit(2, 100., t(2), true).unwrap();
    curve.knots[0].edit(8, 15., t(0), true).unwrap();
    curve.knots[0].edit(8, -5., t(2), true).unwrap();
    let mut next = d.clone();
    cv::store(&mut next, &item, curve.clone()).unwrap();
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(
        s.revision(),
        &[Command::ReplaceDocument {
            document: next.clone(),
        }],
    )
    .unwrap();
    let reopened = Document::parse(&s.snapshot().document.serialize().unwrap()).unwrap();
    let c = cv::items(&reopened).unwrap().remove(&item).unwrap();
    let p = c.knots[0].points(t(1)).unwrap();
    close(p[0][2], 25.);
    close(p[2][2], 5.);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, d);
    s.redo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, next);
    curve.knots[1].id = curve.knots[0].id;
    cv::store(&mut next, &item, curve).unwrap();
    assert!(next.validate().is_err());
}
fn placements() -> (Document, String, String) {
    let (d, mesh) = primitives::add(&editor::blank(), "cube").unwrap();
    let (d, guide) = cv::create(&d).unwrap();
    let (mut d, id) = spatial::create(&d, &mesh).unwrap();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    let mut path = Modifier::new("path", "path".into());
    path.node = Some(Node::Path {
        layer: guide,
        orient: true,
        wrap: false,
    });
    path.copies = 9;
    l.modifiers[1] = path;
    d.validate().unwrap();
    (d, id, mesh)
}
#[test]
fn spatial_mesh_is_borrowed_and_bypasses_legacy_expansion() {
    let (mut d, id, mesh) = placements();
    let before = d.serialize().unwrap();
    let mut mirror = mat::IDENTITY;
    mirror[0] = -1.;
    mirror[5] = 2.;
    let batch = spatial::plan(&d, &id, t(0), mirror).unwrap();
    assert_eq!(batch.placements.len(), 9);
    assert!(std::ptr::eq(
        batch.source_layer,
        d.composition()
            .layers
            .iter()
            .find(|l| l.id == mesh)
            .unwrap()
    ));
    assert_eq!(d.assets.iter().filter(|a| a.kind == "mesh").count(), 1);
    assert_ne!(
        batch.placements[0].rows[2][3],
        batch.placements[8].rows[2][3]
    );
    let mut ids = std::collections::BTreeSet::new();
    for p in &batch.placements {
        assert!(ids.insert(p.identity.clone()));
        assert!(p.mirrored);
        for i in 0..3 {
            for j in 0..3 {
                let v: f64 = (0..3)
                    .map(|k| p.rows[i][k] as f64 * p.cofactors[j][k] as f64)
                    .sum();
                close(v, if i == j { -2. } else { 0. });
            }
        }
    }
    let expanded = modifiers::expand(&d, t(0)).unwrap();
    assert_eq!(
        expanded.composition().layers.len(),
        d.composition().layers.len()
    );
    assert_eq!(d.serialize().unwrap(), before);
    mirror[0] = 0.;
    assert!(spatial::plan(&d, &id, t(0), mirror).is_err());
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    assert!(l.visible);
    d.validate().unwrap();
    assert!(!modifiers::active(&expanded));
    assert_eq!(spatial::plan(&expanded,&id,t(0),mat::IDENTITY).unwrap().placements.len(),9);
}
#[test]
fn spatial_fields_and_curve_port_refuse_wrong_domain() {
    let (mut d, id, _) = placements();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    let mut f = Modifier::new("field", "radial".into());
    f.node = Some(Node::Field(Field::Spherical));
    f.values.insert("extent".into(), 10.);
    let mut op = Modifier::new("transform", "move".into());
    op.field_id = Some(f.id.clone());
    l.modifiers.extend([f, op]);
    assert!(mograph::wires(l).contains(&Wire::Weight("radial", "move")));
    close(
        mograph::weight_at(l, &l.modifiers[3], t(0), [0., 0., 5.]).unwrap(),
        0.5,
    );
    let (mut d, _, shape) =
        shape_contents::create_item_layer_at(&d, true, [5.; 2], [20.; 2]).unwrap();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    l.modifiers[1].node = Some(Node::Path {
        layer: shape,
        orient: true,
        wrap: false,
    });
    assert!(d.validate().is_err());
}
#[test]
fn shared_shape_style_references_alpha_and_order() {
    let (mut d, item, id) =
        shape_contents::create_item_layer_at(&editor::blank(), false, [10.; 2], [20.; 2]).unwrap();
    let source = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    source.visible = false;
    source.opacity = 0.5;
    let style = source.path_style.clone();
    let owner = mograph::create(&mut d, Source::Layer(id)).unwrap();
    let layer = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == owner)
        .unwrap();
    layer.opacity = 0.5;
    layer.modifiers[1].values.insert("opacity".into(), 0.5);
    let before = d.serialize().unwrap();
    let out = modifiers::expand(&d, t(0)).unwrap();
    let c = out.composition();
    let start = c.layer_order.iter().position(|x| x == &owner).unwrap();
    for (i, id) in c.layer_order[start..].iter().enumerate() {
        let l = c.layers.iter().find(|l| &l.id == id).unwrap();
        assert_eq!(l.source.as_ref(), Some(&item));
        assert_eq!(l.path_style, style);
        assert!(l.shape.is_none() && l.visible);
        close(l.opacity, 0.25 * 0.5f64.powi(i as i32));
    }
    assert_eq!(before, d.serialize().unwrap());
}

#[test]
fn content_resolution_preserves_asset_identity_without_opening_media() {
    for (kind, path) in [
        ("text", "title.svg"),
        ("image", "still.png"),
        ("video", "clip.mov"),
        ("vector", "shape.svg"),
    ] {
        let mut d = editor::blank();
        d.assets.push(aetherflow_headless::document::ProjectItem {
            id: "content".into(),
            name: "Content".into(),
            kind: kind.into(),
            size: [20., 10.],
            color_linear: [1.; 4],
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.into()),
            duration: (kind == "video").then_some(1.),
        });
        editor::feature(&mut d, "project-items.v1");
        editor::feature(&mut d, "media-sources.v1");
        if kind == "text" {
            use aetherflow_headless::text;
            editor::feature(&mut d, "live-text.v1");
            d.extensions.insert(
                text::EXT.into(),
                serde_json::json!({"content":text::TextSource::default()}),
            );
        }
        mograph::create(&mut d, Source::Item("content".into())).unwrap();
        d.validate().unwrap();
        let out = modifiers::expand(&d, t(0)).unwrap();
        assert_eq!(
            out.composition()
                .layers
                .iter()
                .filter(|l| l.source.as_deref() == Some("content") && l.shape.is_none())
                .count(),
            3
        );
    }
}
#[test]
fn leaf_precomp_links_preserve_opacity_and_refuse_recursive_sources() {
    let mut d = editor::blank();
    let mut inner = d.composition().clone();
    inner.id = "child".into();
    inner.layers[0].id = "inside".into();
    inner.layer_order = vec!["inside".into()];
    d.compositions.push(inner);
    let (id, Command::ReplaceDocument { mut document }) = editor::instance(&d, "child").unwrap()
    else {
        panic!()
    };
    document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .opacity = 0.4;
    mograph::create(&mut document, Source::Layer(id)).unwrap();
    document.validate().unwrap();
    let expanded = modifiers::expand(&document, t(0)).unwrap();
    assert_eq!(
        expanded
            .composition()
            .layers
            .iter()
            .filter(|l| l.source.as_deref() == Some("child") && l.opacity == 0.4)
            .count(),
        4
    );
    let root = document.composition().id.clone();
    document.compositions[1].layers[0].source = Some(root);
    assert!(document.validate().is_err());
}
#[test]
#[ignore = "Native GPU lease required"]
fn native_gpu_shape_matches_three_independent_draws() {
    use aetherflow_headless::render;
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.width = 96;
    c.height = 48;
    c.layers.clear();
    c.layer_order.clear();
    let (mut d, _, id) =
        shape_contents::create_item_layer_at(&d, true, [5., 8.], [16., 18.]).unwrap();
    d.composition_mut().layers[0].opacity = 0.6;
    let mut oracle = d.clone();
    for i in 1..3 {
        let mut item = oracle.composition().layers[0].clone();
        item.id = format!("copy-{i}");
        item.position[0] += 24. * i as f64;
        oracle.composition_mut().layer_order.push(item.id.clone());
        oracle.composition_mut().layers.push(item);
    }
    d.composition_mut().layers[0].visible = false;
    let owner = mograph::create(&mut d, Source::Layer(id)).unwrap();
    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == owner)
        .unwrap()
        .modifiers[1]
        .values
        .insert("x".into(), 24.);
    let gpu = |doc: &Document| {
        render::at_time_gpu_cancelable(doc, t(0), &|| false)
            .unwrap()
            .readback_image()
            .unwrap()
    };
    let a = gpu(&d);
    let b = gpu(&oracle);
    assert!(a.pixels.iter().any(|p| p[3] > 0.45));
    for (p, q) in a.pixels.iter().zip(&b.pixels) {
        for j in 0..4 {
            assert!((p[j] - q[j]).abs() <= 0.005)
        }
    }
}

#[test]
fn near_vertical_straight_and_depth_excursion_keep_the_frame() {
    let mut a = Knot::new(1, [0., 0., 0.]);
    let mut b = Knot::new(2, [0., 180., 0.]);
    let mut c = Knot::new(3, [60., 360., 160.]);
    a.outgoing = [0., 60., 0.];
    b.incoming = [0., -60., 0.];
    b.outgoing = [0., 60., 0.];
    c.incoming = [-20., -60., -40.];
    let curve = Curve {
        knots: vec![a, b, c],
        closed: false,
        up: [0., 1., 0.],
    };
    let table = curve.table(mat::IDENTITY, t(0)).unwrap();
    let mut prev = table.sample(0., false).unwrap();
    for i in 1..=120 {
        let next = table.sample(i as f64 / 120., false).unwrap();
        assert!(dot(prev.normal, next.normal) > 0.98);
        assert!(dot(prev.binormal, next.binormal) > 0.98);
        assert!(dot(prev.tangent, next.tangent) > 0.98);
        prev = next;
    }
    close(prev.position[2], 160.);
}
