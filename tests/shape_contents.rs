use aetherflow_headless::{
    document::{Document, PathGeometryV1, Time},
    editor, render,
    session::{Command, Session},
    shape_contents::{self as contents, Operator},
    workflows as wf,
};

fn sample(doc: &Document, image: &render::Image, x: usize, y: usize) -> [f32; 4] {
    assert_eq!(doc.composition().width, image.width);
    image.pixels[y * image.width as usize + x]
}

fn geometry_mut<'a>(doc: &'a mut Document, source: &str) -> &'a mut PathGeometryV1 {
    doc.assets
        .iter_mut()
        .find(|a| a.id == source)
        .unwrap()
        .path_geometry
        .as_mut()
        .unwrap()
}

fn fixture() -> (Document, String, String) {
    let mut doc = editor::blank();
    doc.composition_mut().width = 300;
    doc.composition_mut().height = 240;
    doc.composition_mut().layers.clear();
    doc.composition_mut().layer_order.clear();
    let (mut doc, source, layer) =
        contents::create_item_layer_at(&doc, false, [25., 50.], [100., 100.]).unwrap();
    let path = geometry_mut(&mut doc, &source);
    path.closed = false;
    path.points = [[0., 0.], [100., 0.], [100., 100.]]
        .into_iter()
        .flat_map(|p| [p; 3])
        .collect();
    doc.assets
        .iter_mut()
        .find(|a| a.id == source)
        .unwrap()
        .color_linear = [0.9, 0.05, 0.1, 1.];
    let l = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == layer)
        .unwrap();
    let style = l.path_style.as_mut().unwrap();
    style.fill_enabled = false;
    style.stroke.enabled = true;
    style.stroke.width = 6.;
    doc.validate().unwrap();
    (doc, source, layer)
}

fn transform() -> Operator {
    Operator::Transform {
        anchor: [0., 0.],
        offset: [0., 0.],
        scale: [2., 1.],
        rotation: 0.,
    }
}

fn append_stack(doc: &mut Document, source: &str) {
    let geometry = geometry_mut(doc, source);
    contents::append_modifier(geometry, transform());
    contents::append_modifier(
        geometry,
        Operator::Trim {
            start: 0.,
            end: 50.,
            offset: 0.,
        },
    );
}

fn second_instance(doc: &Document, source: &str) -> (Document, String) {
    let (id, Command::ReplaceDocument { mut document }) =
        editor::centered_instance(doc, source).unwrap()
    else {
        panic!("Native project item must use atomic instance edit")
    };
    let layer = document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    layer.position = [75., 200.]; // source origin (25,150)
    layer.path_style.as_mut().unwrap().stroke.width = 6.;
    (document, id)
}

fn compare_orders(doc: &Document, first: &render::Image, second: &render::Image) {
    // Transform→Trim measures new arc length (300), so only the first 150
    // pixels of the horizontal segment remain. Trim→Transform clips 100
    // source pixels first and scales them to 200. Test real rendered coverage.
    for y in [50, 150] {
        assert!(sample(doc, first, 100, y)[3] > 0.9);
        assert!(sample(doc, second, 100, y)[3] > 0.9);
        assert!(sample(doc, first, 200, y)[3] < 0.03);
        assert!(sample(doc, second, 200, y)[3] > 0.9);
    }
    assert_ne!(render::rgba8(first), render::rgba8(second));
}

#[test]
fn shared_shape_item_order_history_roundtrip_and_legacy_reference_render() {
    let (legacy, source, layer) = fixture();
    let mut old = legacy.clone();
    old.assets.iter_mut().find(|a| a.id == source).unwrap().kind = "solid".into();
    old.required_features.retain(|f| f != contents::FEATURE);
    old.validate().unwrap();
    assert_eq!(
        render::rgba8(&render::at_frame(&legacy, 0).unwrap()),
        render::rgba8(&render::at_frame(&old, 0).unwrap())
    );
    assert!(!String::from_utf8(old.serialize().unwrap())
        .unwrap()
        .contains("geometryModifiers"));
    // Old project remains unchanged, and an explicit conversion preserves its
    // ordinary raster output while retaining the old source identity.
    let promoted = contents::promote_layer(&old, &layer).unwrap();
    assert_eq!(
        render::rgba8(&render::at_frame(&old, 0).unwrap()),
        render::rgba8(&render::at_frame(&promoted, 0).unwrap())
    );
    assert!(promoted
        .assets
        .iter()
        .any(|a| a.id == source && a.kind == "solid"));

    let (mut doc, second) = second_instance(&legacy, &source);
    let base = geometry_mut(&mut doc, &source).points.clone();
    append_stack(&mut doc, &source);
    doc.validate().unwrap();
    let first = render::at_frame(&doc, 0).unwrap();
    let mut reordered = doc.clone();
    geometry_mut(&mut reordered, &source)
        .geometry_modifiers
        .swap(0, 1);
    let order_two = render::at_frame(&reordered, 0).unwrap();
    compare_orders(&reordered, &first, &order_two);
    for id in [layer, second] {
        assert_eq!(
            reordered
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .source
                .as_deref(),
            Some(source.as_str())
        );
    }
    assert_eq!(geometry_mut(&mut reordered, &source).points, base);
    let mut session = Session::new(doc.clone()).unwrap();
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: reordered.clone(),
            }],
        )
        .unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, doc);
    session.redo(session.revision()).unwrap();
    let reopened = Document::parse(&session.snapshot().document.serialize().unwrap()).unwrap();
    assert_eq!(reopened, reordered);
    assert_eq!(
        render::rgba8(&render::at_frame(&reopened, 0).unwrap()),
        render::rgba8(&order_two)
    );

    let mut bypassed = reopened.clone();
    geometry_mut(&mut bypassed, &source)
        .geometry_modifiers
        .iter_mut()
        .for_each(|m| m.enabled = false);
    let bypass_frame = render::at_frame(&bypassed, 0).unwrap();
    let mut no_modifiers = bypassed.clone();
    geometry_mut(&mut no_modifiers, &source)
        .geometry_modifiers
        .clear();
    assert_eq!(
        render::rgba8(&bypass_frame),
        render::rgba8(&render::at_frame(&no_modifiers, 0).unwrap())
    );
    let mut empty = reopened.clone();
    geometry_mut(&mut empty, &source).geometry_modifiers[0].operator = Operator::Trim {
        start: 50.,
        end: 50.,
        offset: 0.,
    };
    assert!(render::at_frame(&empty, 0)
        .unwrap()
        .pixels
        .iter()
        .all(|pixel| pixel[3] == 0.));

    let mut bad_feature = reopened.clone();
    bad_feature
        .required_features
        .retain(|f| f != contents::FEATURE);
    assert!(bad_feature.validate().is_err());
    let mut bad_kind = reopened.clone();
    bad_kind
        .assets
        .iter_mut()
        .find(|a| a.id == source)
        .unwrap()
        .kind = "solid".into();
    assert!(bad_kind.validate().is_err());
    let mut invalid = reopened.clone();
    geometry_mut(&mut invalid, &source).geometry_modifiers[0].operator = Operator::Transform {
        scale: [0., 1.],
        anchor: [0., 0.],
        offset: [0., 0.],
        rotation: 0.,
    };
    assert!(invalid.validate().is_err());
}

#[test]
fn object_input_binds_same_editable_shape_item() {
    let (mut doc, source, _) = fixture();
    append_stack(&mut doc, &source);
    let mut w = wf::new_workflow("shape-object-source", "Shape source workflow");
    w.width = 300;
    w.height = 240;
    let mut node = wf::new_node(&w, "project_source");
    wf::bind(&doc, &mut node, &source).unwrap();
    assert_eq!(node.item_kind, "shape");
    assert_eq!(wf::outputs(&node), vec!["Layer", "Profile"]);
    let node_id = node.id.clone();
    w.nodes.push(node);
    let output = wf::new_node(&w, "image_output");
    let output_id = output.id.clone();
    w.nodes.push(output);
    wf::connect(
        &mut w,
        &output_id,
        0,
        Some(wf::Link {
            node: node_id,
            port: "Layer".into(),
        }),
    )
    .unwrap();
    let (built, comp_id) = wf::build(&doc, &w, &output_id).unwrap();
    let composition = built.compositions.iter().find(|c| c.id == comp_id).unwrap();
    assert!(composition
        .layers
        .iter()
        .any(|l| l.source.as_deref() == Some(source.as_str())));
    let original = doc.assets.iter().find(|a| a.id == source).unwrap();
    let materialized = built.assets.iter().find(|a| a.id == source).unwrap();
    assert_eq!(original, materialized);
    assert!(
        materialized
            .path_geometry
            .as_ref()
            .unwrap()
            .geometry_modifiers
            .len()
            == 2
    );
    built.validate().unwrap();
}

#[test]
#[ignore = "requires native GPU; explicit end-to-end Shape Contents oracle"]
fn gpu_shape_contents_native_pixels_order_and_roundtrip() {
    let (base, source, _) = fixture();
    let (mut doc, _) = second_instance(&base, &source);
    append_stack(&mut doc, &source);
    let gpu = |d: &Document| {
        render::reset_cpu_pixel_path_counters();
        let image = render::at_time_gpu_cancelable(d, Time::new(0, 1).unwrap(), &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert_eq!(
            render::cpu_pixel_path_counters(),
            render::CpuPixelPathCounters::default(),
            "assert native pixel path before this oracle's diagnostic byte packing"
        );
        image
    };
    let first = gpu(&doc);
    let mut reordered = doc.clone();
    geometry_mut(&mut reordered, &source)
        .geometry_modifiers
        .swap(0, 1);
    let second = gpu(&reordered);
    compare_orders(&reordered, &first, &second);
    let reopen = Document::parse(&reordered.serialize().unwrap()).unwrap();
    assert_eq!(render::rgba8(&gpu(&reopen)), render::rgba8(&second));
    if let Some(directory) = std::env::var_os("AFS_SHAPE_PROOF_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join("Transform-then-Trim.png"),
            render::png_bytes(&first).unwrap(),
        )
        .unwrap();
        std::fs::write(
            directory.join("Trim-then-Transform.png"),
            render::png_bytes(&second).unwrap(),
        )
        .unwrap();
        std::fs::write(
            directory.join("Shape-Modifier-Order.afp"),
            reopen.serialize().unwrap(),
        )
        .unwrap();
    }
    let mut empty = reopen.clone();
    geometry_mut(&mut empty, &source).geometry_modifiers[0].operator = Operator::Trim {
        start: 50.,
        end: 50.,
        offset: 0.,
    };
    assert!(gpu(&empty).pixels.iter().all(|p| p[3] == 0.));

    // New typed filled Shape trim uses a straight closing fill chord, not
    // the original rectangular fill, and no spurious closing stroke.
    let (mut closed, source, layer) = contents::create_item_layer_at(
        &{
            let mut d = editor::blank();
            d.composition_mut().width = 180;
            d.composition_mut().height = 160;
            d.composition_mut().layers.clear();
            d.composition_mut().layer_order.clear();
            d
        },
        false,
        [30., 30.],
        [100., 100.],
    )
    .unwrap();
    contents::append_modifier(
        geometry_mut(&mut closed, &source),
        Operator::Trim {
            start: 0.,
            end: 50.,
            offset: 0.,
        },
    );
    let style = closed
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == layer)
        .unwrap()
        .path_style
        .as_mut()
        .unwrap();
    style.stroke.enabled = true;
    style.stroke.width = 4.;
    style.stroke.color_linear = Some([0., 1., 0., 1.]);
    let filled = gpu(&closed);
    assert!(sample(&closed, &filled, 105, 55)[3] > 0.9); // inside triangular trimmed fill
    assert!(sample(&closed, &filled, 55, 105)[3] < 0.02); // outside
    let diagonal = sample(&closed, &filled, 80, 80);
    assert!(
        diagonal[1] < 0.5,
        "fill closure must not become a green closing stroke: {diagonal:?}"
    );
}

#[test]
#[ignore = "requires native GPU; 2D Shape and native 3D primitive authoring output"]
fn gpu_new_shape_item_and_native_3d_primitives_render_together() {
    let mut base = editor::blank();
    base.composition_mut().width = 300;
    base.composition_mut().height = 200;
    base.composition_mut().layers.clear();
    base.composition_mut().layer_order.clear();
    let (base, source, _) =
        contents::create_item_layer_at(&base, false, [20., 25.], [70., 80.]).unwrap();
    for kind in ["cube", "sphere", "cylinder"] {
        let (mut doc, layer) = aetherflow_headless::primitives::add(&base, kind).unwrap();
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == layer)
            .unwrap();
        let spatial = layer.object_transform.as_mut().unwrap();
        spatial.position = [220., 100., 0.];
        spatial.scale = [0.25; 3];
        let primitive_source = layer.source.clone().unwrap();
        let item = doc
            .assets
            .iter()
            .find(|a| a.id == primitive_source)
            .unwrap();
        assert_eq!(item.primitive.as_ref().unwrap().kind, kind);
        aetherflow_headless::primitives::geometry(item.primitive.as_ref().unwrap()).unwrap();
        assert!(doc
            .assets
            .iter()
            .any(|a| a.id == source && a.kind == "shape"));
        let reopen = Document::parse(&doc.serialize().unwrap()).unwrap();
        render::reset_cpu_pixel_path_counters();
        let image = render::at_time_gpu_cancelable(&reopen, Time::new(0, 1).unwrap(), &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert!(
            sample(&reopen, &image, 55, 65)[3] > 0.9,
            "2D shape must remain rendered"
        );
        assert!(
            sample(&reopen, &image, 220, 100)[3] > 0.8,
            "{kind} must produce actual 3D pixels"
        );
        assert_eq!(
            render::cpu_pixel_path_counters(),
            render::CpuPixelPathCounters::default()
        );
        if let Some(directory) = std::env::var_os("AFS_SHAPE_PROOF_DIR") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(
                directory.join(format!("Shape-and-{kind}.png")),
                render::png_bytes(&image).unwrap(),
            )
            .unwrap();
            std::fs::write(
                directory.join(format!("Shape-and-{kind}.afp")),
                reopen.serialize().unwrap(),
            )
            .unwrap();
        }
    }
}
