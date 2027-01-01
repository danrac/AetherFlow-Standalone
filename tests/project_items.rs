#[path = "gpu_test_support.rs"]
mod gpu_test_support;
use aetherflow_headless::{
    document::{Document, Effect, ProjectItem, Time},
    editor, evaluate, media, render,
    session::{Command, Session},
};
fn scene() -> Document {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.width = 4;
    c.height = 3;
    let l = &mut c.layers[0];
    l.visible = true;
    l.position = [0., 0.];
    l.size = [2., 1.];
    l.opacity = 1.;
    l.color_linear = [1., 0., 0., 1.];
    l.tracks.clear();
    d
}
fn feature(d: &mut Document, f: &str) {
    editor::feature(d, f);
}

fn write_test_png(path: &std::path::Path) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[255, 0, 0, 128, 0, 255, 0, 128])
        .unwrap();
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn particle_image_sprite_resolves_typed_asset_and_requires_feature() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["com.aetherflow.builtin.particles"]);
    _gpu_registry.enable(&["com.aetherflow.builtin.particles"]);
    use aetherflow_headless::document::{ParticleSpriteSource, ProjectItem};
    let root = temp("particle-sprite");
    let sprite_path = root.join("sprite.png");
    write_test_png(&sprite_path);
    let mut d = scene();
    d.composition_mut().layers[0].effects.clear();
    d.composition_mut().layers[0].size = [4.0, 3.0];
    let asset_id = "particle-sprite-image".to_string();
    d.assets.push(ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        path: Some(sprite_path.to_string_lossy().into_owned()),
        duration: None,
        id: asset_id.clone(),
        name: "Asymmetric sprite".into(),
        kind: "image".into(),
        size: [2.0, 1.0],
        color_linear: [1.0; 4],
    });
    for required in [
        "media-sources.v1",
        "project-items.v1",
        "image-effects.v1",
        "color-effects.v1",
        "particle-sprites.v1",
    ] {
        feature(&mut d, required);
    }
    let mut effect = aetherflow_headless::effects::default_effect("particles");
    effect.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emitter_shape", 0.0),
            ("emission_mode", 1.0),
            ("burst_count", 1.0),
            ("burst_time", 0.0),
            ("lifetime", 2.0),
            ("velocity_x", 0.0),
            ("velocity_y", 0.0),
            ("sprite_size", 1.0),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value)),
    );
    effect.sprite_source = Some(ParticleSpriteSource::Image {
        asset_id: asset_id.clone(),
    });
    d.composition_mut().layers[0].effects.push(effect);
    d.validate().unwrap();
    let rendered = render::at_frame(&d, 0).unwrap();
    let left = rendered.pixels[4 + 1];
    let right = rendered.pixels[4 + 2];
    assert!(left[0] > 0.49 && left[1] < 0.001 && (left[3] - 128.0 / 255.0).abs() < 0.001);
    assert!(right[1] > 0.49 && right[0] < 0.001 && (right[3] - 128.0 / 255.0).abs() < 0.001);

    let mut missing_feature = d.clone();
    missing_feature
        .required_features
        .retain(|feature| feature != "particle-sprites.v1");
    assert_eq!(
        missing_feature.validate().unwrap_err().code,
        "MISSING_FEATURE"
    );
    let mut missing_asset = d;
    if let Some(ParticleSpriteSource::Image { asset_id }) =
        &mut missing_asset.composition_mut().layers[0].effects[0].sprite_source
    {
        *asset_id = "missing-image".into();
    }
    assert_eq!(
        missing_asset.validate().unwrap_err().code,
        "INVALID_REFERENCE"
    );
    media::purge_caches();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn particle_precomp_sprite_fixed_frame_renders_and_cycles_are_rejected() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["com.aetherflow.builtin.particles"]);
    _gpu_registry.enable(&["com.aetherflow.builtin.particles"]);
    use aetherflow_headless::document::{ParticlePrecompFrameMode, ParticleSpriteSource};
    let mut d = scene();
    d.composition_mut().duration = Time::new(2, 1).unwrap();
    d.composition_mut().layers[0].effects.clear();
    d.composition_mut().layers[0].size = [4.0, 3.0];
    let mut child = d.composition().clone();
    child.id = "particle-sprite-precomp".into();
    child.name = "Particle sprite source".into();
    child.duration = Time::new(2, 1).unwrap();
    child.layers[0].id = "particle-sprite-source-layer".into();
    child.layer_order = vec!["particle-sprite-source-layer".into()];
    child.layers[0].color_linear = [0.0, 1.0, 0.0, 1.0];
    child.layers[0].effects.clear();
    d.compositions.push(child);
    feature(&mut d, "composition-instances.v1");
    feature(&mut d, "particle-sprites.v1");
    feature(&mut d, "color-effects.v1");
    feature(&mut d, "image-effects.v1");
    let mut effect = aetherflow_headless::effects::default_effect("particles");
    effect.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emission_mode", 1.0),
            ("burst_count", 1.0),
            ("burst_time", 0.0),
            ("velocity_y", 0.0),
            ("sprite_size", 0.5),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value)),
    );
    effect.sprite_source = Some(ParticleSpriteSource::Precomp {
        composition_id: "particle-sprite-precomp".into(),
        frame_mode: ParticlePrecompFrameMode::Fixed { frame: 0 },
        start_frame: None,
        end_frame_exclusive: None,
    });
    d.composition_mut().layers[0].effects.push(effect.clone());
    d.validate().unwrap();
    let rendered = render::at_frame(&d, 0).unwrap();
    let center = rendered.pixels[rendered.width as usize + 2];
    assert!(center[1] > 0.99 && center[0] < 0.001 && center[3] > 0.99);

    let root_id = d.compositions[0].id.clone();
    let child = d
        .compositions
        .iter_mut()
        .find(|composition| composition.id == "particle-sprite-precomp")
        .unwrap();
    effect.sprite_source = Some(ParticleSpriteSource::Precomp {
        composition_id: root_id,
        frame_mode: ParticlePrecompFrameMode::Fixed { frame: 0 },
        start_frame: None,
        end_frame_exclusive: None,
    });
    child.layers[0].effects.push(effect);
    assert_eq!(d.validate().unwrap_err().code, "COMPOSITION_CYCLE");
}
fn temp(label: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "afs-project-{}-{}-{}",
        label,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}
#[test]
fn rotation_has_independently_expected_coverage() {
    let mut d = scene();
    feature(&mut d, "transform-2d.v1");
    let l = &mut d.composition_mut().layers[0];
    l.position = [3., 0.];
    l.transform.rotation = 90.;
    let im = render::at_frame(&d, 0).unwrap();
    let opaque: Vec<_> = im
        .pixels
        .iter()
        .enumerate()
        .filter(|(_, p)| p[3] > 0.)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(opaque, vec![2, 6]);
}
#[test]
fn anchor_and_scale_map_anchor_to_position() {
    let mut d = scene();
    feature(&mut d, "transform-2d.v1");
    let l = &mut d.composition_mut().layers[0];
    l.transform.anchor = [1., 0.5];
    l.transform.scale = [2., 2.];
    l.position = [2., 1.];
    let im = render::at_frame(&d, 0).unwrap();
    assert!(im.pixels[..8].iter().all(|p| p[3] == 1.));
    assert!(im.pixels[8..].iter().all(|p| p[3] == 0.));
}
#[test]
fn new_properties_key_and_validate_atomically() {
    let mut s = Session::new(scene()).unwrap();
    let l = s.snapshot().document.composition().layers[0].clone();
    s.apply(
        0,
        &[
            editor::property(
                &l,
                "rotation",
                serde_json::json!(0.),
                Time::new(0, 1).unwrap(),
                true,
            ),
            editor::property(
                &l,
                "anchor",
                serde_json::json!([1., 0.5]),
                Time::new(0, 1).unwrap(),
                false,
            ),
        ],
    )
    .unwrap();
    let l = s.snapshot().document.composition().layers[0].clone();
    s.apply(
        s.revision(),
        &[editor::property(
            &l,
            "rotation",
            serde_json::json!(180.),
            Time::new(2, 1).unwrap(),
            true,
        )],
    )
    .unwrap();
    let l = s.snapshot().document.composition().layers[0].clone();
    assert_eq!(
        evaluate::transform(&l, Time::new(1, 1).unwrap())
            .unwrap()
            .rotation,
        90.
    );
    let before = s.snapshot().document;
    assert!(s
        .apply(
            s.revision(),
            &[Command::Property {
                layer: l.id,
                property: "scale".into(),
                value: serde_json::json!([0., 1.])
            }]
        )
        .is_err());
    assert_eq!(s.snapshot().document, before);
}
#[test]
fn source_edits_affect_instances_and_undo_together() {
    let mut d = scene();
    feature(&mut d, "project-items.v1");
    d.assets.push(ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        id: "source".into(),
        name: "Shared".into(),
        kind: "solid".into(),
        size: [1., 1.],
        color_linear: [0., 1., 0., 1.],
        path: None,
        duration: None,
    });
    let (_, cmd) = editor::instance(&d, "source").unwrap();
    let mut s = Session::new(d).unwrap();
    s.apply(0, &[cmd]).unwrap();
    let snap = s.snapshot();
    let l = snap.document.composition().layers.last().unwrap();
    assert_eq!(l.source.as_deref(), Some("source"));
    let mut changed = snap.document.clone();
    changed.assets[0].color_linear = [0., 0., 1., 1.];
    s.apply(
        s.revision(),
        &[Command::ReplaceDocument { document: changed }],
    )
    .unwrap();
    assert_eq!(
        evaluate::material(&s.snapshot().document, l).1,
        [0., 0., 1., 1.]
    );
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, snap.document);
}
#[test]
fn reindex_moves_visual_stack_and_undo_restores() {
    let d = scene();
    let id = d.composition().layers[0].id.clone();
    let (_, cmds) = editor::duplicate(&d, &id).unwrap();
    let mut s = Session::new(d).unwrap();
    s.apply(0, &cmds).unwrap();
    let before = s.snapshot().document;
    s.apply(
        s.revision(),
        &[editor::move_to_index(&before, &id, 1).unwrap()],
    )
    .unwrap();
    assert_eq!(
        s.snapshot().document.composition().layer_order.last(),
        Some(&id)
    );
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, before);
}
fn nested() -> Document {
    let mut d = scene();
    feature(&mut d, "composition-instances.v1");
    let mut child = d.composition().clone();
    child.id = "child".into();
    child.layers[0].id = "child-layer".into();
    child.layer_order = vec!["child-layer".into()];
    child.layers[0].color_linear = [0., 1., 0., 1.];
    d.compositions.push(child);
    d.composition_mut().layers[0].source = Some("child".into());
    d
}
#[test]
fn composition_instances_render_and_cycles_are_refused() {
    let d = nested();
    assert_eq!(render::at_frame(&d, 0).unwrap().pixels[0], [0., 1., 0., 1.]);
    let mut cycle = d.clone();
    let root = cycle.composition().id.clone();
    cycle.compositions[1].layers[0].source = Some(root);
    assert_eq!(cycle.validate().unwrap_err().code, "COMPOSITION_CYCLE");
}
#[test]
fn switching_compositions_is_not_a_content_edit() {
    let mut s = Session::new(nested()).unwrap();
    s.saved(&s.snapshot());
    s.activate("child").unwrap();
    assert!(!s.dirty());
    assert!(!s.can_undo());
    assert_eq!(s.snapshot().document.composition().id, "child");
    let id = s.snapshot().document.composition().layers[0].id.clone();
    s.apply(
        s.revision(),
        &[Command::Name {
            layer: id,
            value: "Child edit".into(),
        }],
    )
    .unwrap();
    assert!(s.dirty());
    s.undo(s.revision()).unwrap();
    assert!(!s.dirty());
    assert_eq!(s.snapshot().document.composition().id, "child");
}
#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn effects_have_independent_expected_color_and_order() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&[
        "studio.aetherflow.grayscale",
        "studio.aetherflow.invert",
    ]);
    _gpu_registry.enable(&["studio.aetherflow.grayscale", "studio.aetherflow.invert"]);
    let mut d = scene();
    feature(&mut d, "color-effects.v1");
    d.composition_mut().layers[0].effects = vec![Effect {
        id: None,
        animation: Default::default(),
        expressions: Default::default(),
        simulation_bake: None,
        sprite_source: None,
        curve_emitter: None,
        emitter_source: None,
        particle_appearance: None,
        particle_over_life: None,
        rain_inputs: Default::default(),
        params: Default::default(),
        kind: "grayscale".into(),
        enabled: true,
        amount: 1.,
    }];
    let p = render::at_frame(&d, 0).unwrap().pixels[0];
    for channel in &p[..3] {
        assert!((*channel - 0.2126).abs() < 0.000001);
    }
    d.composition_mut().layers[0].effects[0] = Effect {
        id: None,
        animation: Default::default(),
        expressions: Default::default(),
        simulation_bake: None,
        sprite_source: None,
        curve_emitter: None,
        emitter_source: None,
        particle_appearance: None,
        particle_over_life: None,
        rain_inputs: Default::default(),
        params: Default::default(),
        kind: "invert".into(),
        enabled: true,
        amount: 1.,
    };
    assert_eq!(render::at_frame(&d, 0).unwrap().pixels[0], [0., 1., 1., 1.]);
    d.composition_mut().layers[0].effects[0].enabled = false;
    assert_eq!(render::at_frame(&d, 0).unwrap().pixels[0], [1., 0., 0., 1.]);
}
#[test]
fn feature_gates_prevent_silent_transform_loss() {
    let mut d = scene();
    d.composition_mut().layers[0].transform.rotation = 45.;
    assert_eq!(d.validate().unwrap_err().code, "MISSING_FEATURE");
    feature(&mut d, "transform-2d.v1");
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(), d);
}
#[test]
fn svg_import_renders_and_manages_its_own_copy() {
    let dir = temp("svg");
    let source = dir.join("red.svg");
    std::fs::write(&source,r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="3"><rect width="2" height="3" fill="red"/></svg>"#).unwrap();
    let item = media::import(&source, &dir.join("Media"), "svg-item".into()).unwrap();
    assert_ne!(item.path.as_deref(), source.to_str());
    let r = media::raster(&item, Time::new(0, 1).unwrap()).unwrap();
    assert_eq!((r.width, r.height), (4, 3));
    assert_eq!(&r.rgba[..4], &[255, 0, 0, 255]);
    assert_eq!(&r.rgba[12..16], &[0, 0, 0, 0]);
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn obj_import_produces_geometry_and_rejects_bad_references() {
    let dir = temp("obj");
    let source = dir.join("triangle.obj");
    std::fs::write(&source, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    let item = media::import(&source, &dir.join("Media"), "mesh".into()).unwrap();
    let r = media::raster(&item, Time::new(0, 1).unwrap()).unwrap();
    assert!(r.rgba.chunks_exact(4).filter(|p| p[3] > 0).count() > 50_000);
    std::fs::write(&source, "v 0 0 0\nf 1 2 30\n").unwrap();
    assert!(media::import(&source, &dir.join("Media"), "bad".into()).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn image_source_renders_pixel_colors_in_comp() {
    let dir = temp("image");
    let source = dir.join("pixels.png");
    let image = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 128]).unwrap();
    image.save(&source).unwrap();
    let item = media::import(&source, &dir.join("Media"), "image".into()).unwrap();
    let mut d = scene();
    feature(&mut d, "project-items.v1");
    feature(&mut d, "media-sources.v1");
    d.assets.push(item);
    d.composition_mut().layers[0].source = Some("image".into());
    let im = render::at_frame(&d, 0).unwrap();
    assert_eq!(im.pixels[0], [1., 0., 0., 1.]);
    assert!((im.pixels[1][1] - 128. / 255.).abs() < 0.000001);
    assert_eq!(im.pixels[1][0], 0.);
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn collected_project_survives_folder_move() {
    use aetherflow_headless::storage;
    let root = temp("collect");
    let source = root.join("source.svg");
    std::fs::write(&source,r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="3"><rect width="4" height="3" fill="blue"/></svg>"#).unwrap();
    let item = media::import(&source, &root.join("imports"), "asset".into()).unwrap();
    let mut d = scene();
    feature(&mut d, "project-items.v1");
    feature(&mut d, "media-sources.v1");
    d.assets.push(item);
    d.composition_mut().layers[0].source = Some("asset".into());
    let destination = root.join("collected");
    std::fs::create_dir(&destination).unwrap();
    let staged =
        storage::stage_media(&d, &destination, &std::sync::atomic::AtomicBool::new(false)).unwrap();
    let project = destination.join("project.json");
    storage::atomic_write(
        &project,
        &storage::portable(&staged, &project).serialize().unwrap(),
        storage::Fault::None,
    )
    .unwrap();
    let moved = root.join("moved");
    std::fs::rename(&destination, &moved).unwrap();
    std::fs::remove_dir_all(root.join("imports")).unwrap();
    std::fs::remove_file(source).unwrap();
    let reopened = storage::open(&moved.join("project.json")).unwrap();
    assert_eq!(
        render::at_frame(&reopened, 0).unwrap().pixels[0],
        [0., 0., 1., 1.]
    );
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn export_snapshots_media_and_refuses_missing_sources() {
    use aetherflow_headless::{export, storage};
    let root = temp("export-media");
    let source = root.join("source.svg");
    std::fs::write(&source,r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="3"><rect width="4" height="3" fill="red"/></svg>"#).unwrap();
    let item = media::import(&source, &root.join("imports"), "asset".into()).unwrap();
    let mut d = scene();
    feature(&mut d, "project-items.v1");
    feature(&mut d, "media-sources.v1");
    d.assets.push(item);
    d.composition_mut().layers[0].source = Some("asset".into());
    let out = root.join("frames");
    let report = export::sequence_reference(
        &d,
        0,
        &out,
        0,
        0,
        &std::sync::atomic::AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(report.status, "complete");
    std::fs::remove_dir_all(root.join("imports")).unwrap();
    assert!(export::sequence_reference(
        &d,
        0,
        &root.join("failed"),
        0,
        0,
        &std::sync::atomic::AtomicBool::new(false),
        |_| {}
    )
    .is_err());
    let reopened = storage::open(&out.join("Source.aetherflow.json")).unwrap();
    assert_eq!(
        render::at_frame(&reopened, 0).unwrap().pixels[0],
        [1., 0., 0., 1.]
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn circle_key_toggle_retains_last_value_and_undo() {
    let d = scene();
    let id = d.composition().layers[0].id.clone();
    let mut s = Session::new(d).unwrap();
    let time = Time::new(1, 1).unwrap();
    s.apply(
        s.revision(),
        &[Command::Property {
            layer: id.clone(),
            property: "rotation".into(),
            value: serde_json::json!(45.),
        }],
    )
    .unwrap();
    for _ in 0..2 {
        let l = s.snapshot().document.composition().layers[0].clone();
        let cmds = editor::toggle_key(&l, "rotation", time).unwrap();
        s.apply(s.revision(), &cmds).unwrap();
    }
    let d = s.snapshot().document;
    assert!(d.composition().layers[0].tracks.is_empty());
    assert_eq!(d.composition().layers[0].transform.rotation, 45.);
    s.undo(s.revision()).unwrap();
    assert_eq!(
        s.snapshot().document.composition().layers[0].tracks[0]
            .keys
            .len(),
        1
    );
}
#[test]
fn layer_labels_persist_undo_and_do_not_change_pixels() {
    let d = scene();
    let id = d.composition().layers[0].id.clone();
    let pixels = render::at_frame(&d, 0).unwrap().pixels;
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(s.revision(), &[editor::set_label(&d, &id, 5).unwrap()])
        .unwrap();
    let saved = Document::parse(&s.snapshot().document.serialize().unwrap()).unwrap();
    assert_eq!(editor::label_index(&saved, &id), 5);
    assert_eq!(render::at_frame(&saved, 0).unwrap().pixels, pixels);
    s.undo(s.revision()).unwrap();
    assert_eq!(editor::label_index(&s.snapshot().document, &id), 0);
}
#[test]
fn layer_drop_gaps_work_in_both_directions() {
    let mut d = scene();
    let a = d.composition().layers[0].id.clone();
    let mut b = d.composition().layers[0].clone();
    b.id = "b".into();
    let mut c = b.clone();
    c.id = "c".into();
    d.composition_mut().layers.extend([b, c]);
    d.composition_mut().layer_order = vec![a.clone(), "b".into(), "c".into()];
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(0, &[editor::drop_layer(&d, "c", 3).unwrap()])
        .unwrap();
    assert_eq!(
        s.snapshot().document.composition().layer_order,
        vec!["c", a.as_str(), "b"]
    );
    let d = s.snapshot().document;
    s.apply(s.revision(), &[editor::drop_layer(&d, "c", 0).unwrap()])
        .unwrap();
    assert_eq!(
        s.snapshot().document.composition().layer_order,
        vec![a.as_str(), "b", "c"]
    );
}

#[test]
fn materializing_inline_sources_preserves_pixels_and_is_idempotent() {
    let original = aetherflow_headless::editor::demo();
    let mut upgraded = original.clone();
    aetherflow_headless::editor::materialize_sources(&mut upgraded).unwrap();
    for frame in [0, 20, 60, 95] {
        assert_eq!(
            aetherflow_headless::render::at_frame(&original, frame)
                .unwrap()
                .pixels,
            aetherflow_headless::render::at_frame(&upgraded, frame)
                .unwrap()
                .pixels
        );
    }
    let once = upgraded.clone();
    aetherflow_headless::editor::materialize_sources(&mut upgraded).unwrap();
    assert_eq!(once, upgraded);
}
