use aetherflow_headless as af;
use af::{
    document::Document,
    editor,
    starter::{blank_project, default_cube, stock_example},
};
fn assert_assets(doc: &Document) {
    let folders = af::project_folders::project_folders(doc).unwrap();
    let assets = folders.folders.iter().find(|f| f.name == "Assets").unwrap();
    assert_eq!(
        folders
            .folders
            .iter()
            .filter(|f| f.name == "Assets")
            .count(),
        1
    );
    for a in &doc.assets {
        assert_eq!(folders.memberships.get(&a.id), Some(&assets.id));
    }
    for l in doc
        .composition()
        .layers
        .iter()
        .filter(|l| l.camera.is_some() || l.light.is_some())
    {
        assert!(folders.layer_items.contains(&l.id));
        assert_eq!(folders.memberships.get(&l.id), Some(&assets.id));
    }
}
#[test]
fn native_startup_cube_only_has_centered_editable_mesh_camera_light_and_assets() {
    let (doc, id) = default_cube().unwrap();
    doc.validate().unwrap();
    assert_eq!(doc.compositions.len(), 1);
    let c = doc.composition();
    assert_eq!(c.name, "Default Cube");
    assert_eq!(c.layers.len(), 3);
    assert_eq!([c.width, c.height], editor::DEFAULT_CANVAS_EXTENT);
    assert_eq!(doc.active_composition.as_deref(), Some(c.id.as_str()));
    let cube = c.layers.iter().find(|l| l.id == id).unwrap();
    let o = cube.object_transform.as_ref().unwrap();
    assert_eq!(o.position, [960., 540., 0.]);
    assert_eq!(o.anchor, [0.; 3]);
    assert_eq!(o.rotation, [0.; 3]);
    assert_eq!(o.scale, [1.; 3]);
    let source = doc
        .assets
        .iter()
        .find(|a| Some(&a.id) == cube.source.as_ref())
        .unwrap();
    assert_eq!(source.primitive.as_ref().unwrap().kind, "cube");
    assert_eq!(doc.assets.len(), 1);
    assert_eq!(
        c.layers
            .iter()
            .filter(|l| l.camera.is_some() && l.visible)
            .count(),
        1
    );
    assert_eq!(
        c.layers
            .iter()
            .filter(|l| l.light.is_some() && l.visible)
            .count(),
        1
    );
    assert_assets(&doc);
    let time = af::document::Time::new(0, 1).unwrap();
    let p = af::scene3d::project_point(&doc, o.position, time)
        .unwrap()
        .unwrap();
    assert!(
        (p[0] - 960.).abs() < 1e-6 && (p[1] - 540.).abs() < 1e-6,
        "actual camera projection {p:?}"
    );
    let (points, edges, pivot) = af::scene3d::selection_geometry(&doc, cube, time).unwrap();
    assert!(points.len() >= 8 && !edges.is_empty());
    assert_eq!(pivot, o.position);
    // Explicit independent CPU path; never create a native GPU adapter.
    let mut pixels = vec![[0f32; 4]; (c.width * c.height) as usize];
    af::scene3d::composite_cpu(&doc, &[cube], time, &mut pixels, 0).unwrap();
    assert!(
        pixels.iter().filter(|p| p[3] > 0.5).count() > 30_000,
        "visible startup cube"
    );
    let center = pixels[(540 * c.width + 960) as usize];
    assert!(
        center[3] > 0.9 && center[0] > 0.03,
        "center pixel {center:?}"
    );
    if let Some(out) = std::env::var_os("AFS_STARTER_CPU_PROOF_DIR") {
        let root = std::path::PathBuf::from(out);
        let image = af::render::Image {
            role: Default::default(),
            width: c.width,
            height: c.height,
            time,
            pixels,
        };
        std::fs::write(
            root.join("default-cube-cpu-reference.png"),
            af::render::png_bytes(&image).unwrap(),
        )
        .unwrap();
        af::storage::SaveTarget::new(root.join("Default Cube.afp"))
            .unwrap()
            .save(&doc, af::storage::Fault::None)
            .unwrap();
    }
    let path = std::env::temp_dir().join(format!("starter-cube-{}.afp", uuid::Uuid::new_v4()));
    af::storage::SaveTarget::new(path.clone())
        .unwrap()
        .save(&doc, af::storage::Fault::None)
        .unwrap();
    let reopened = af::storage::open(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(doc, reopened);
    assert_assets(&reopened);
}

#[test]
fn stock_motion_study_centered_anchor_materialization_preserves_every_sample() {
    let fixture = editor::demo();
    let centered = stock_example(fixture.clone()).unwrap();
    assert_assets(&centered);
    assert_eq!(fixture.assets.len(), 0);
    for l in &centered.composition().layers {
        assert_eq!(l.transform.anchor, l.size.map(|v| v * 0.5));
    }
    let layer = centered
        .composition()
        .layers
        .iter()
        .find(|l| l.id == "solid-red")
        .unwrap();
    assert_eq!(layer.position, [150., 180.]);
    let position = layer
        .tracks
        .iter()
        .find(|t| t.property == "position")
        .unwrap();
    assert_eq!(position.keys[0].value, serde_json::json!([150., 180.]));
    assert_eq!(position.keys[1].value, serde_json::json!([490., 180.]));
    // Full 96-frame CPU visual equivalence (premultiplied linear pixels).
    for frame in 0..af::editor::timeline_frames(&fixture).unwrap() {
        let before = af::render::at_frame(&fixture, frame).unwrap();
        let after = af::render::at_frame(&centered, frame).unwrap();
        assert_eq!(before.pixels, after.pixels, "frame {frame}");
    }
    assert_eq!(editor::demo(), fixture, "canonical fixture did not change");
}
#[test]
fn blank_new_and_color_rhythms_preserve_legacy_content_and_pivots() {
    let blank = blank_project().unwrap();
    assert_eq!(blank.composition().name, "Untitled composition");
    assert_eq!(blank.composition().layers.len(), 1);
    assert_eq!(
        [blank.composition().width, blank.composition().height],
        editor::DEFAULT_CANVAS_EXTENT
    );
    let l = &blank.composition().layers[0];
    assert_eq!(l.position, [320., 180.]);
    assert_eq!(l.transform.anchor, [320., 180.]);
    assert_assets(&blank);
    let fixture = editor::rhythms();
    let centered = stock_example(fixture.clone()).unwrap();
    assert_assets(&centered);
    for l in &centered.composition().layers {
        assert_eq!(l.transform.anchor, l.size.map(|v| v * 0.5));
    }
    for frame in [0, 7, 30, 60, 95] {
        let a = af::render::at_frame(&fixture, frame).unwrap();
        let b = af::render::at_frame(&centered, frame).unwrap();
        assert_eq!(a.pixels, b.pixels, "Color Rhythms frame {frame}");
    }
}

#[test]
fn stock_constant_rotation_scale_anchor_compensation_preserves_pose_and_paths() {
    let mut fixture = editor::demo();
    editor::feature(&mut fixture, "transform-2d.v1");
    let layer = fixture
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == "solid-red")
        .unwrap();
    layer.transform.rotation = 23.;
    layer.transform.scale = [1.2, 0.8];
    layer.transform.anchor = [11., 19.];
    fixture.validate().unwrap();
    let centered = stock_example(fixture.clone()).unwrap();
    for frame in [0, 12, 35, 72, 95] {
        let a = af::render::at_frame(&fixture, frame).unwrap();
        let b = af::render::at_frame(&centered, frame).unwrap();
        assert_eq!(
            a.pixels, b.pixels,
            "constant rotated/scaled stock layer, frame {frame}"
        );
    }
    // New animated rotation would need a different analytic/key-baking policy;
    // refuse instead of claiming exact preservation for an unsupported template.
    let layer = fixture
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == "solid-red")
        .unwrap();
    layer.tracks.push(af::document::Track {
        property: "rotation".into(),
        interpolation: "linear".into(),
        keys: vec![af::document::Key {
            time: af::document::Time::new(0, 1).unwrap(),
            value: serde_json::json!(0),
            tangents: None,
        }],
    });
    assert!(stock_example(fixture).is_err());
}
