#[path = "gpu_test_support.rs"]
mod gpu_test_support;
use aetherflow_headless::{document::*, editor, render, session::Command};

fn straight_open_geometry() -> PathGeometryV1 {
    PathGeometryV1 {
        version: 1,
        geometry_modifiers: vec![],
        closed: false,
        points: vec![
            [2., 16.],
            [2., 16.],
            [11.333333333333334, 16.],
            [30., 16.],
            [20.666666666666668, 16.],
            [30., 16.],
        ],
    }
}

fn open_path_document() -> (Document, String) {
    let mut doc = editor::blank();
    let source_id = "open-line";
    doc.assets.push(ProjectItem {
        path_geometry: Some(straight_open_geometry()),
        primitive: None,
        shape: None,
        path: None,
        duration: None,
        id: source_id.into(),
        name: "Open line".into(),
        kind: "solid".into(),
        size: [32., 32.],
        color_linear: [0.8, 0.1, 0.2, 1.],
    });
    let (layer_id, command) = editor::instance(&doc, source_id).unwrap();
    let Command::ReplaceDocument { document } = command else {
        panic!("instance must return an atomic document replacement")
    };
    doc = document;
    (doc, layer_id)
}

#[test]
fn open_path_source_round_trips_and_instances_with_default_style() {
    let (doc, layer_id) = open_path_document();
    doc.validate().unwrap();
    let saved = doc.serialize().unwrap();
    let reopened = Document::parse(&saved).unwrap();
    assert_eq!(doc, reopened);
    let layer = reopened
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    let style = layer.path_style.as_ref().unwrap();
    assert!(!style.fill_enabled);
    assert!(style.stroke.enabled);
    assert_eq!(style.stroke.width, 2.);
    assert_eq!(style.trim_start, 0.);
    assert_eq!(style.trim_end, 100.);
    assert_eq!(style.taper_start_length, 0.);
    assert_eq!(style.taper_end_length, 0.);
}

#[test]
fn old_documents_without_path_feature_keep_legacy_rendering() {
    let doc = editor::blank();
    let before = render::rgba8(&render::at_frame(&doc, 0).unwrap());
    let saved = doc.serialize().unwrap();
    let reopened = Document::parse(&saved).unwrap();
    assert!(!reopened
        .required_features
        .iter()
        .any(|feature| feature == "path-strokes.v1"));
    assert_eq!(
        before,
        render::rgba8(&render::at_frame(&reopened, 0).unwrap())
    );
}

#[test]
fn open_path_stroke_is_trimmed_geometrically_without_fill_wedge() {
    let (mut doc, layer_id) = open_path_document();
    let layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    layer.path_style.as_mut().unwrap().trim_end = 50.;
    doc.validate().unwrap();

    let image = render::at_frame(&doc, 0).unwrap();
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    let left = layer.position[0] as u32;
    let top = layer.position[1] as u32;
    let pixel = |x: u32, y: u32| image.pixels[(y * image.width + x) as usize];
    assert!(
        pixel(left + 4, top + 16)[0] > 0.5,
        "visible line should render"
    );
    assert!(
        pixel(left + 24, top + 16)[0] < 0.1,
        "trimmed tail should match the dark background"
    );
    assert!(
        pixel(left + 10, top + 24)[0] < 0.1,
        "open path must not fill a closing wedge"
    );
}

#[test]
fn path_style_requires_a_path_source_and_declared_feature() {
    let (mut doc, _layer_id) = open_path_document();
    doc.required_features
        .retain(|feature| feature != "path-strokes.v1");
    assert_eq!(doc.validate().unwrap_err().code, "MISSING_FEATURE");

    let (mut doc, layer_id) = open_path_document();
    let layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    layer.source = None;
    assert_eq!(doc.validate().unwrap_err().code, "INVALID_VALUE");
}

#[test]
fn path_trim_and_taper_use_shared_track_commands_and_undo() {
    let (doc, layer_id) = open_path_document();
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    let time = Time::new(1, 24).unwrap();
    let commands = [
        editor::property(layer, "pathTrimEnd", serde_json::json!(40.), time, true),
        editor::property(
            layer,
            "pathTaperStartLength",
            serde_json::json!(30.),
            time,
            true,
        ),
    ];
    let mut session = aetherflow_headless::session::Session::new(doc.clone()).unwrap();
    session.apply(0, &commands).unwrap();
    let edited = session.snapshot().document;
    let layer = edited
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    assert_eq!(
        aetherflow_headless::evaluate::value(layer, "pathTrimEnd", time).unwrap(),
        serde_json::json!(40.)
    );
    assert_eq!(
        aetherflow_headless::evaluate::value(layer, "pathTaperStartLength", time).unwrap(),
        serde_json::json!(30.)
    );
    let reopened = Document::parse(&edited.serialize().unwrap()).unwrap();
    assert_eq!(reopened, edited);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, doc);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, edited);
}

#[test]
fn tapered_stroke_tapers_width_from_start_to_end() {
    let (mut doc, layer_id) = open_path_document();
    let layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    let style = layer.path_style.as_mut().unwrap();
    style.taper_start_length = 100.;
    style.start_tip_width = 0.;

    let image = render::at_frame(&doc, 0).unwrap();
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    let sample = |x: u32, y: u32| image.pixels[(y * image.width + x) as usize][0];
    let x = layer.position[0] as u32;
    let y = layer.position[1] as u32;
    assert!(sample(x + 5, y + 16) < sample(x + 25, y + 16));
    assert!(sample(x + 25, y + 16) > 0.4);
}

#[test]
fn self_crossing_taper_uses_union_of_all_local_stroke_branches() {
    let line = |a: [f64; 2], b: [f64; 2]| {
        [
            a,
            [a[0] + (b[0] - a[0]) / 3., a[1] + (b[1] - a[1]) / 3.],
            [
                a[0] + 2. * (b[0] - a[0]) / 3.,
                a[1] + 2. * (b[1] - a[1]) / 3.,
            ],
            b,
        ]
    };
    let ab = line([4., 4.], [28., 28.]);
    let bc = line([28., 28.], [4., 28.]);
    let cd = line([4., 28.], [28., 4.]);
    let geometry = PathGeometryV1 {
        version: 1,
        geometry_modifiers: vec![],
        closed: false,
        points: vec![
            ab[0], ab[0], ab[1], ab[3], ab[2], bc[1], bc[3], bc[2], cd[1], cd[3], cd[2], cd[3],
        ],
    };
    let mut style = PathStyleV1::new_path_default(false);
    style.taper_start_length = 60.;
    style.start_tip_width = 0.;
    let (_, stroke) = aetherflow_headless::vector_coverage::path_masks(
        &geometry,
        &style,
        [1., 0., 0., 1., 0., 0.],
        32,
        32,
    )
    .unwrap();
    let crossing = stroke.unwrap().data()[(16 * 32 + 16) as usize];
    assert!(
        crossing > 200,
        "the full-width late branch should survive the crossing union: {crossing}"
    );
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn path_stroke_keeps_layer_effects_and_applies_opacity_once() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["studio.aetherflow.invert"]);
    _gpu_registry.enable(&["studio.aetherflow.invert"]);
    let (mut doc, layer_id) = open_path_document();
    doc.required_features.push("color-effects.v1".into());
    let layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    layer.opacity = 0.5;
    layer.effects.push(Effect {
        rain_inputs: Default::default(),
        id: None,
        animation: Default::default(),
        expressions: Default::default(),
        simulation_bake: None,
        sprite_source: None,
        curve_emitter: None,
        emitter_source: None,
        particle_appearance: None,
        particle_over_life: None,
        params: Default::default(),
        kind: "invert".into(),
        enabled: true,
        amount: 1.,
    });

    let image = render::at_frame(&doc, 0).unwrap();
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    let x = layer.position[0] as u32 + 10;
    let y = layer.position[1] as u32 + 16;
    let red = image.pixels[(y * image.width + x) as usize][0];
    assert!(
        red > 0.05 && red < 0.2,
        "inverted color with half opacity should blend once: {red}"
    );
}

#[test]
fn ordinary_1080p_path_raster_stays_under_the_complexity_budget() {
    let mut doc = editor::blank();
    let composition = doc.composition_mut();
    composition.width = 1920;
    composition.height = 1080;
    doc.assets.push(ProjectItem {
        path_geometry: Some(PathGeometryV1 {
            version: 1,
            geometry_modifiers: vec![],
            closed: false,
            points: vec![
                [0., 540.],
                [0., 540.],
                [640., 540.],
                [1920., 540.],
                [1280., 540.],
                [1920., 540.],
            ],
        }),
        primitive: None,
        shape: None,
        path: None,
        duration: None,
        id: "1080p-line".into(),
        name: "1080p line".into(),
        kind: "solid".into(),
        size: [1920., 1080.],
        color_linear: [0.8, 0.1, 0.2, 1.],
    });
    let (_, command) = editor::instance(&doc, "1080p-line").unwrap();
    let Command::ReplaceDocument { document } = command else {
        panic!("instance must return an atomic document replacement")
    };
    let image = render::at_frame(&document, 0).unwrap();
    assert_eq!((image.width, image.height), (1920, 1080));
}

#[test]
fn excessive_taper_pixel_segment_work_fails_with_a_bounded_error() {
    let mut doc = editor::blank();
    doc.composition_mut().width = 640;
    doc.composition_mut().height = 360;
    let anchors: Vec<[f64; 2]> = (0..=24)
        .map(|i| if i % 2 == 0 { [0., 0.] } else { [640., 360.] })
        .collect();
    let points = anchors
        .iter()
        .enumerate()
        .flat_map(|(i, anchor)| {
            let incoming = i.checked_sub(1).map_or(*anchor, |prev| {
                [
                    anchor[0] + (anchors[prev][0] - anchor[0]) / 3.,
                    anchor[1] + (anchors[prev][1] - anchor[1]) / 3.,
                ]
            });
            let outgoing = anchors.get(i + 1).map_or(*anchor, |next| {
                [
                    anchor[0] + (next[0] - anchor[0]) / 3.,
                    anchor[1] + (next[1] - anchor[1]) / 3.,
                ]
            });
            [*anchor, incoming, outgoing]
        })
        .collect();
    doc.assets.push(ProjectItem {
        path_geometry: Some(PathGeometryV1 {
            version: 1,
            geometry_modifiers: vec![],
            closed: false,
            points,
        }),
        primitive: None,
        shape: None,
        path: None,
        duration: None,
        id: "complex-taper".into(),
        name: "Complex taper".into(),
        kind: "solid".into(),
        size: [640., 360.],
        color_linear: [0.8, 0.1, 0.2, 1.],
    });
    let (layer_id, command) = editor::instance(&doc, "complex-taper").unwrap();
    let Command::ReplaceDocument { mut document } = command else {
        panic!("instance must return an atomic document replacement")
    };
    let layer = document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    let style = layer.path_style.as_mut().unwrap();
    style.stroke.width = 10_000.;
    style.taper_start_length = 100.;
    style.start_tip_width = 100.;
    let error = render::at_frame(&document, 0).unwrap_err();
    assert_eq!(error.code, "LIMIT_EXCEEDED");
}
