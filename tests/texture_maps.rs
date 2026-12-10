use aetherflow_headless::{
    document::{Document, Time},
    editor,
    export::{self, ImageFormat},
    render::{self, Image, ImageRole},
    texture_maps::{self, Settings},
    workflows as wf,
};
#[test]
fn flat_maps_have_known_values_and_png_keeps_data() {
    let input = Image {
        role: ImageRole::Color,
        width: 2,
        height: 2,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.5, 0.5, 0.5, 1.]; 4],
    };
    for (port, expected) in [
        ("Normal", [0.5, 0.5, 1., 1.]),
        ("Height", [0.5, 0.5, 0.5, 1.]),
        ("Roughness", [0.5, 0.5, 0.5, 1.]),
        ("Metallic", [0., 0., 0., 1.]),
        ("Occlusion", [1.; 4]),
    ] {
        let map = texture_maps::derive(&input, &Settings::default(), port).unwrap();
        assert_eq!(map.pixels[0], expected);
        let bytes = export::image_bytes(&map, ImageFormat::Png8, None).unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(
            decoded.get_pixel(0, 0).0,
            expected.map(|v| (v * 255.).round() as u8)
        );
        let bytes = export::image_bytes(&map, ImageFormat::Exr32, None).unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap().to_rgba32f();
        for (a, b) in decoded.get_pixel(0, 0).0.iter().zip(expected) {
            assert!((*a - b).abs() < 1e-6);
        }
        let bytes = export::image_bytes(&map, ImageFormat::Png16, None).unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap().to_rgba16();
        assert_eq!(
            decoded.get_pixel(0, 0).0,
            expected.map(|v| (v * 65535.).round() as u16)
        );
    }
}
#[test]
fn workflow_ports_persist_and_render_independently() {
    let mut d = editor::blank();
    editor::materialize_sources(&mut d).unwrap();
    let mut w = wf::new_workflow("maps", "Texture Maps");
    w.width = 8;
    w.height = 8;
    let mut source = wf::new_node(&w, "object");
    wf::bind(&d, &mut source, &d.assets[0].id).unwrap();
    let sid = source.id.clone();
    w.nodes.push(source);
    let maps = wf::new_node(&w, "texture_maps");
    let mid = maps.id.clone();
    w.nodes.push(maps);
    wf::connect(
        &mut w,
        &mid,
        0,
        Some(wf::Link {
            node: sid,
            port: "Image".into(),
        }),
    )
    .unwrap();
    let output = wf::new_node(&w, "image_output");
    let oid = output.id.clone();
    w.nodes.push(output);
    for port in texture_maps::PORTS {
        wf::connect(
            &mut w,
            &oid,
            0,
            Some(wf::Link {
                node: mid.clone(),
                port: port.into(),
            }),
        )
        .unwrap();
        wf::store(
            &mut d,
            &wf::Book {
                version: 1,
                workflows: vec![w.clone()],
            },
        )
        .unwrap();
        let reopened = Document::parse(&d.serialize().unwrap()).unwrap();
        let (built, _) = wf::build(&reopened, &w, &oid).unwrap();
        let image = render::at_frame(&built, 0).unwrap();
        assert!(!image.role.is_color());
        assert_eq!(format!("{:?}", image.role), port);
    }
}

#[test]
fn independent_gradient_normal_and_bad_settings() {
    let input = Image {
        role: ImageRole::Color,
        width: 3,
        height: 2,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![
            [0.2, 0.2, 0.2, 1.],
            [0.4, 0.4, 0.4, 1.],
            [0.6, 0.6, 0.6, 1.],
            [0.2, 0.2, 0.2, 1.],
            [0.4, 0.4, 0.4, 1.],
            [0.6, 0.6, 0.6, 1.],
        ],
    };
    let settings = Settings {
        height: 3. / 7.,
        ..Default::default()
    };
    let map = texture_maps::derive(&input, &settings, "Normal").unwrap();
    let length = 1.16f32.sqrt();
    let expected = [0.5 - 0.2 / length, 0.5, 0.5 + 0.5 / length, 1.];
    for p in map.pixels {
        for (a, b) in p.into_iter().zip(expected) {
            assert!((a - b).abs() < 1e-6);
        }
    }
    let bad = Settings {
        normal_strength: f64::NAN,
        ..settings
    };
    assert!(texture_maps::derive(&input, &bad, "Normal").is_err());
}

#[test]
fn map_graph_undo_and_secondary_color_boundary() {
    use aetherflow_headless::{
        node_graph as graph,
        session::{Command, Session},
    };
    let original = editor::blank();
    let mut d = original.clone();
    let mut g = graph::Graph {
        enabled: true,
        nodes: vec![],
    };
    let mut source = graph::new_node(&g, "source");
    source.layer = Some(d.composition().layers[0].id.clone());
    let sid = source.id.clone();
    g.nodes.push(source);
    let mut map = graph::new_node(&g, "texture_map");
    map.source = Some(sid.clone());
    map.maps = Some(Settings::default());
    map.mode = "Normal".into();
    let mid = map.id.clone();
    g.nodes.push(map);
    let mut output = graph::new_node(&g, "output");
    output.source = Some(mid.clone());
    g.nodes.push(output);
    graph::store(&mut d, &g);
    d.validate().unwrap();
    let expected = render::at_frame(&d, 0).unwrap();
    let mut session = Session::new(original.clone()).unwrap();
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: d.clone(),
            }],
        )
        .unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, original);
    session.redo(session.revision()).unwrap();
    let restored = render::at_frame(&session.snapshot().document, 0).unwrap();
    assert_eq!(restored.role, expected.role);
    assert_eq!(restored.pixels, expected.pixels);
    for kind in ["composite", "matte"] {
        let mut bad = g.clone();
        let mut mix = graph::new_node(&bad, kind);
        mix.source = Some(sid.clone());
        mix.secondary = Some(mid.clone());
        mix.mode = if kind == "matte" { "alpha" } else { "normal" }.into();
        bad.nodes[2].source = Some(mix.id.clone());
        bad.nodes.push(mix);
        graph::store(&mut d, &bad);
        d.validate().unwrap();
        assert_eq!(render::at_frame(&d, 0).unwrap_err().code, "INVALID_GRAPH");
    }
}
