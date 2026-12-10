#[path = "gpu_test_support.rs"]
mod gpu_test_support;
use aetherflow_headless::{
    document::{Document, ProjectItem, Time},
    editor, media, render, roto, storage,
};
use std::path::PathBuf;
static FIXTURE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn fixture() -> (Document, roto::Object, PathBuf) {
    let root = std::env::temp_dir().join(format!(
        "roto-test-{}-{}-{}",
        FIXTURE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let source = root.join("source.png");
    image::save_buffer(
        &source,
        &[255, 0, 0, 128].repeat(16),
        4,
        4,
        image::ColorType::Rgba8,
    )
    .unwrap();
    let alpha: image::ImageBuffer<image::Luma<u16>, Vec<u16>> =
        image::ImageBuffer::from_fn(4, 4, |x, _| {
            image::Luma([([0u16, 16384, 32768, 65535])[x as usize]])
        });
    alpha.save(root.join("alpha.png")).unwrap();
    alpha.save(root.join("seg.png")).unwrap();
    let mut d = editor::blank();
    d.composition_mut().width = 4;
    d.composition_mut().height = 4;
    let l = &mut d.composition_mut().layers[0];
    l.position = [0., 0.];
    l.size = [4., 4.];
    l.tracks.clear();
    l.source = Some("source".into());
    let id = l.id.clone();
    for (name, path) in [
        ("source", source),
        ("alpha", root.join("alpha.png")),
        ("seg", root.join("seg.png")),
    ] {
        d.assets.push(ProjectItem {
            path_geometry: None,
            primitive: None,
            id: name.into(),
            name: name.into(),
            kind: "image".into(),
            size: [4., 4.],
            path: Some(path.display().to_string()),
            color_linear: [1.; 4],
            duration: None,
            shape: None,
        });
    }
    for feature in ["project-items.v1", "media-sources.v1"] {
        editor::feature(&mut d, feature);
    }
    let mut o = roto::new(&d, &id, 0).unwrap();
    o.first = 0;
    o.last = 0;
    let (_, identity) = media::analysis_frame(&d.assets[0], Time::new(0, 1).unwrap()).unwrap();
    o.frames.push(roto::Frame {
        frame: 0,
        identity,
        alpha: "alpha".into(),
        segmentation: "seg".into(),
        alpha_hash: roto::hash(&root.join("alpha.png")).unwrap(),
        segmentation_hash: roto::hash(&root.join("seg.png")).unwrap(),
        size: [4, 4],
        revision: 1,
        frozen: false,
        absent: false,
    });
    roto::store(&mut d, &[o.clone()]).unwrap();
    (d, o, root)
}
#[test]
fn alpha_contract_freeze_corruption_and_cache_purge() {
    let (mut d, mut o, root) = fixture();
    assert!(roto::preflight(&d, 0, 0).is_err());
    roto::freeze(&d, &mut o).unwrap();
    roto::store(&mut d, &[o.clone()]).unwrap();
    roto::preflight(&d, 0, 0).unwrap();
    let image = render::at_frame(&d, 0).unwrap();
    for x in 0..4 {
        let m = [0., 16384. / 65535., 32768. / 65535., 1.][x];
        let a = 128. / 255. * m;
        assert!((image.pixels[x][3] - a).abs() < 1e-6);
        assert!((image.pixels[x][0] - a).abs() < 1e-6);
        assert_eq!(image.pixels[x][1], 0.);
    }
    media::purge_caches();
    assert_eq!(render::at_frame(&d, 0).unwrap().pixels, image.pixels);
    o.finish.invert = true;
    roto::store(&mut d, &[o.clone()]).unwrap();
    assert!((render::at_frame(&d, 0).unwrap().pixels[0][3] - 128. / 255.).abs() < 1e-6);
    d.composition_mut().layers[0].effects[0].enabled = false;
    let bypass = render::at_frame(&d, 0).unwrap();
    assert!(bypass
        .pixels
        .iter()
        .all(|p| (p[3] - 128. / 255.).abs() < 1e-6));
    d.composition_mut().layers[0].effects[0].enabled = true;
    std::fs::write(root.join("alpha.png"), b"corrupt").unwrap();
    assert!(render::at_frame(&d, 0).is_err());
    assert!(roto::preflight(&d, 0, 0).is_err());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn correction_preserves_protected_frames_and_saved_intent() {
    let (mut d, mut o, root) = fixture();
    o.first = 0;
    o.last = 2;
    let mut one = o.frames[0].clone();
    one.frame = 1;
    one.identity.requested = Time::new(1, 24).unwrap();
    o.frames.push(one);
    let mut two = o.frames[0].clone();
    two.frame = 2;
    two.frozen = true;
    o.frames.push(two);
    o.strokes.push(roto::Stroke {
        id: "stroke-1".into(),
        frame: 1,
        mode: "unknown".into(),
        radius: 2.,
        points: vec![[1., 2.], [2., 2.]],
    });
    roto::invalidate_forward(&mut o, 1);
    assert_eq!(o.frames[0].revision, o.revision);
    assert_ne!(o.frames[1].revision, o.revision);
    assert!(o.frames[2].frozen);
    roto::store(&mut d, &[o.clone()]).unwrap();
    let path = root.join("test.aetherflow");
    storage::SaveTarget::new(path.clone())
        .unwrap()
        .save(&d, storage::Fault::None)
        .unwrap();
    assert_eq!(roto::read(&storage::open(&path).unwrap()), vec![o.clone()]);
    o.finish.shift = i32::MIN;
    assert!(roto::store(&mut d, &[o]).is_err());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn finishing_extremes_are_finite_and_nested_export_preflights() {
    let (mut d, mut o, root) = fixture();
    for shift in [-16, 0, 16] {
        for gamma in [0.1, 5.] {
            o.finish.shift = shift;
            o.finish.feather = 16;
            o.finish.gamma = gamma;
            o.finish.contrast = 5.;
            let m = roto::load(&d, &o.frames[0], &o.finish).unwrap();
            assert!(m
                .alpha
                .iter()
                .all(|x| x.is_finite() && (0. ..=1.).contains(x)));
        }
    }
    let child = d.composition().clone();
    let mut parent = editor::blank().composition().clone();
    parent.id = "parent".into();
    parent.layers[0].id = "nested".into();
    parent.layer_order = vec!["nested".into()];
    parent.layers[0].source = Some(child.id);
    parent.layers[0].tracks.clear();
    d.compositions.push(parent);
    d.active_composition = Some("parent".into());
    assert!(roto::preflight(&d, 0, 0).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires native GPU; run from GPU validation"]
fn matte_export_absence_and_bilinear_coverage() {
    use std::sync::atomic::AtomicBool;
    let (mut d, mut o, root) = fixture();
    let out = root.join("Matte");
    assert!(aetherflow_headless::export::matte_sequence(
        &d,
        &o,
        &out,
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
    roto::freeze(&d, &mut o).unwrap();
    roto::store(&mut d, &[o.clone()]).unwrap();
    let expected = roto::load(&d, &o.frames[0], &o.finish)
        .unwrap()
        .alpha
        .iter()
        .map(|value| (value.clamp(0.0, 1.0) * 65535.0).round() as u16)
        .collect::<Vec<_>>();
    let report =
        aetherflow_headless::export::matte_sequence(&d, &o, &out, &AtomicBool::new(false), |_| {})
            .unwrap();
    assert_eq!(report.status, "complete");
    let image = image::open(out.join("frame-000000.png")).unwrap();
    assert_eq!(image.color(), image::ColorType::L16);
    assert_eq!(image.to_luma16().as_raw(), &expected);
    assert_eq!(image.to_luma16().get_pixel(2, 0).0[0], 32768);
    assert!(!aetherflow_headless::gpu::supports(&d));
    let matte = roto::Matte {
        width: 2,
        height: 1,
        alpha: vec![0., 1.],
    };
    assert!((matte.sample([0.5, 0.5]) - 0.5).abs() < 1e-12);
    assert_eq!(matte.sample([0., 0.]), 0.);
    assert_eq!(matte.sample([1., 1.]), 1.);
    o.frames[0].frozen = false;
    let done =
        aetherflow_headless::roto_runtime::mark_absent(&d, o, 0, &root.join("owned")).unwrap();
    d.assets.extend(done.assets);
    o = done.object;
    assert!(o.frames[0].absent);
    assert!(!o.frames[0].frozen);
    roto::freeze(&d, &mut o).unwrap();
    roto::store(&mut d, &[o.clone()]).unwrap();
    assert!(render::at_frame(&d, 0)
        .unwrap()
        .pixels
        .iter()
        .all(|p| p[3] == 0.));
    d.composition_mut().layers[0].scene_3d = true;
    assert!(roto::validate(&d).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn changed_source_binding_is_rejected_and_orphan_ids_are_not_reused() {
    let (mut d, mut o, root) = fixture();
    d.composition_mut().layers[0].source = Some("seg".into());
    assert!(roto::layer_matte(
        &d,
        &d.composition().layers[0],
        Time::new(0, 1).unwrap(),
        false
    )
    .err()
    .unwrap()
    .to_string()
    .contains("binding changed"));
    assert!(
        aetherflow_headless::roto_runtime::mark_absent(&d, o.clone(), 0, &root)
            .err()
            .unwrap()
            .contains("binding")
    );
    let err = aetherflow_headless::roto_runtime::analyze(
        &d,
        o.clone(),
        aetherflow_headless::roto_runtime::Analysis {
            first: 0,
            last: 0,
            seed: 0,
            reverse: false,
            device: "mps",
            assets_dir: &root,
        },
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        |_| {},
    )
    .err()
    .unwrap();
    assert_eq!(err, "Roto layer/source binding or timing changed");
    o.layer = "solid-1".into();
    roto::store(&mut d, &[o]).unwrap();
    d.composition_mut().layers.clear();
    assert_ne!(editor::unique_layer_id(&d), "solid-1");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn effect_stack_order_delete_undo_and_legacy_migration() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["com.aetherflow.builtin.blur"]);
    _gpu_registry.enable(&["com.aetherflow.builtin.blur"]);
    let (mut d, mut o, root) = fixture();
    roto::freeze(&d, &mut o).unwrap();
    roto::store(&mut d, &[o.clone()]).unwrap();
    let original = render::at_frame(&d, 0).unwrap();
    let mut blur = aetherflow_headless::effects::default_effect("blur");
    blur.amount = 1.;
    d.composition_mut().layers[0].effects.push(blur);
    let after = render::at_frame(&d, 0).unwrap();
    d.composition_mut().layers[0].effects.swap(0, 1);
    let before = render::at_frame(&d, 0).unwrap();
    assert!(after.pixels[0][3] > 0.01);
    assert_eq!(before.pixels[0][3], 0.);
    d.composition_mut().layers[0].effects.remove(0);
    let mut session = aetherflow_headless::session::Session::new(d.clone()).unwrap();
    let mut removed = d.clone();
    removed.composition_mut().layers[0].effects.clear();
    session
        .apply(
            0,
            &[aetherflow_headless::session::Command::ReplaceDocument { document: removed }],
        )
        .unwrap();
    let removed = session.snapshot().document;
    assert_eq!(roto::read(&removed), vec![o.clone()]);
    assert!(render::at_frame(&removed, 0)
        .unwrap()
        .pixels
        .iter()
        .all(|p| (p[3] - 128. / 255.).abs() < 1e-6));
    roto::preflight(&removed, 0, 0).unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(
        render::at_frame(&session.snapshot().document, 0)
            .unwrap()
            .pixels,
        original.pixels
    );
    let mut legacy = d.clone();
    legacy.required_features.retain(|f| f != "roto-effect.v1");
    legacy.composition_mut().layers[0].effects.clear();
    o.enabled = false;
    legacy
        .extensions
        .insert(roto::EXT.into(), serde_json::to_value([o]).unwrap());
    roto::migrate_effects(&mut legacy);
    assert!(!legacy.composition().layers[0].effects[0].enabled);
    roto::migrate_effects(&mut legacy);
    assert_eq!(legacy.composition().layers[0].effects.len(), 1);
    legacy.composition_mut().layers[0].effects[0].enabled = true;
    assert_eq!(
        render::at_frame(&legacy, 0).unwrap().pixels,
        original.pixels
    );
    std::fs::remove_dir_all(root).unwrap();
}
