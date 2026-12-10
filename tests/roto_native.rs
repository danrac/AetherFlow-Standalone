use aetherflow_headless::{
    document::ProjectItem,
    editor, render, roto, roto_runtime,
    session::{Command, Session},
    storage,
};
use std::{
    path::Path,
    sync::{atomic::AtomicBool, Arc},
};
#[test]
#[ignore = "requires packaged SAM runtime, approved model, generated plate and native movie helper"]
fn textured_plate_requires_accurate_mattes_or_explicit_incomplete_result() {
    run_fixture(false);
}
#[test]
#[ignore = "requires packaged runtime and generated public-domain portrait MOV"]
fn natural_subject_frozen_project_render() {
    run_fixture(true);
}
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn run_fixture(portrait: bool) {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = root.join(if portrait {
        "out/roto-native-portrait"
    } else {
        "out/roto-native-demo"
    });
    let size = if portrait { 512 } else { 192 };
    let height = if portrait { 512 } else { 128 };
    std::fs::create_dir_all(&out).unwrap();
    let mut d = editor::blank();
    d.composition_mut().width = size;
    d.composition_mut().height = height;
    d.composition_mut().duration = aetherflow_headless::document::Time::new(8, 24).unwrap();
    let l = &mut d.composition_mut().layers[0];
    l.name = "Roto subject".into();
    l.position = [0., 0.];
    l.size = [size as f64, height as f64];
    l.tracks.clear();
    l.source = Some("plate-roto".into());
    let id = l.id.clone();
    d.assets.push(ProjectItem {
        primitive: None,
        path_geometry: None,
        id: "plate-roto".into(),
        name: "Plate".into(),
        kind: "video".into(),
        size: [size as f64, height as f64],
        path: Some(
            root.join(if portrait {
                "out/roto-portrait-plate/portrait.mov"
            } else {
                "out/tracking-keyer-demo/plate.mov"
            })
            .display()
            .to_string(),
        ),
        duration: Some(1.),
        shape: None,
        color_linear: [1.; 4],
    });
    for f in ["project-items.v1", "media-sources.v1"] {
        editor::feature(&mut d, f);
    }
    d.validate().unwrap();
    let (r, identity) = aetherflow_headless::media::analysis_frame(
        &d.assets[0],
        aetherflow_headless::document::Time::new(0, 24).unwrap(),
    )
    .unwrap();
    eprintln!("identity {:?}", identity);
    image::save_buffer(
        out.join("decoded-input.png"),
        &r.rgba,
        r.width,
        r.height,
        image::ColorType::Rgba8,
    )
    .unwrap();
    let mut o = roto::new(&d, &id, 0).unwrap();
    o.last = 7;
    o.band = 3.;
    for (name, mode, p) in [
        ("fg", "foreground", [64., 64.]),
        ("bg", "background", [20., 20.]),
    ] {
        o.strokes.push(roto::Stroke {
            id: name.into(),
            frame: 0,
            mode: mode.into(),
            radius: 5.,
            points: vec![p],
        });
    }
    o.strokes[0].points = vec![
        [48., 48.],
        [78., 48.],
        [78., 56.],
        [48., 56.],
        [48., 64.],
        [78., 64.],
        [78., 72.],
        [48., 72.],
        [48., 80.],
        [78., 80.],
    ];
    o.strokes[1].points = vec![[35., 35.], [92., 35.], [92., 95.], [35., 95.], [35., 35.]];
    if portrait {
        o.strokes = [
            [230., 50.],
            [230., 130.],
            [110., 280.],
            [320., 300.],
            [80., 420.],
            [200., 430.],
            [450., 40.],
        ]
        .into_iter()
        .enumerate()
        .map(|(i, point)| roto::Stroke {
            id: format!("seed-{i}"),
            frame: 0,
            mode: if i < 6 { "foreground" } else { "background" }.into(),
            radius: 5.,
            points: vec![point],
        })
        .collect();
    }
    roto::store(&mut d, &[o.clone()]).unwrap();
    assert!(roto::preflight(&d, 0, 7).is_err());
    let done = roto_runtime::analyze(
        &d,
        o,
        roto_runtime::Analysis {
            first: 0,
            last: 7,
            seed: 0,
            reverse: false,
            device: "mps",
            assets_dir: &out.join("Media"),
        },
        Arc::new(AtomicBool::new(false)),
        |s| eprintln!("{s}"),
    )
    .unwrap();
    if !portrait {
        d.assets.extend(done.assets);
        let mut result = done.object;
        if result.frames.len() < 8 {
            assert!(
                done.message.contains("Matting needs") || done.message.contains("Uncertain"),
                "{}",
                done.message
            );
            assert!(roto::freeze(&d, &mut result).is_err());
        } else {
            // Independent known square motion from generate_tracking_keyer.py.
            // Before measuring: require IoU >= .95, opaque interior >= .95,
            // and alpha <= .01 beyond a two-source-pixel boundary allowance.
            for frame in &result.frames {
                let matte = roto::load(&d, frame, &result.finish).unwrap();
                let cx = 64. + frame.frame as f64 * 0.6;
                let cy = 64. + frame.frame as f64 * 0.35;
                let (mut intersection, mut union) = (0usize, 0usize);
                for y in 0..matte.height {
                    for x in 0..matte.width {
                        let dx = ((x as f64 + 0.5) * 192. / matte.width as f64 - cx).abs();
                        let dy = ((y as f64 + 0.5) * 128. / matte.height as f64 - cy).abs();
                        let alpha = matte.alpha[(y * matte.width + x) as usize];
                        assert!(alpha.is_finite());
                        let expected = dx < 22. && dy < 22.;
                        let measured = alpha >= 0.5;
                        intersection += usize::from(expected && measured);
                        union += usize::from(expected || measured);
                        if dx < 20. && dy < 20. {
                            assert!(alpha >= 0.95, "Missing interior at frame {}", frame.frame);
                        }
                        if dx > 24. || dy > 24. {
                            assert!(alpha <= 0.01, "Background leak at frame {}", frame.frame);
                        }
                    }
                }
                let iou = intersection as f64 / union as f64;
                eprintln!("Textured frame {} IoU {iou:.6}", frame.frame);
                assert!(
                    iou >= 0.95,
                    "Wrong accepted subject at frame {}: {iou}",
                    frame.frame
                );
            }
            roto::freeze(&d, &mut result).unwrap();
            let mut missing = result.clone();
            missing.frames.pop();
            assert!(
                roto::freeze(&d, &mut missing).is_err(),
                "Incomplete coverage must still be refused"
            );
        }
        roto_runtime::shutdown();
        return;
    }
    assert_eq!(done.object.frames.len(), 8, "{}", done.message);
    d.assets.extend(done.assets);
    let mut o = done.object;
    o.last = 3;
    roto::freeze(&d, &mut o).unwrap();
    let protected = o
        .frames
        .iter()
        .filter(|f| f.frozen)
        .cloned()
        .collect::<Vec<_>>();
    o.first = 4;
    o.last = 7;
    o.seed = 4;
    roto::invalidate_forward(&mut o, 4);
    o.strokes.push(roto::Stroke {
        id: "collar-correction".into(),
        frame: 4,
        mode: "foreground".into(),
        radius: 5.,
        points: vec![[200., 235.], [245., 380.]],
    });
    o.strokes.push(roto::Stroke {
        id: "helmet-subtract".into(),
        frame: 4,
        mode: "background".into(),
        radius: 5.,
        points: vec![[390., 430.]],
    });
    roto::store(&mut d, &[o.clone()]).unwrap();
    let corrected = roto_runtime::analyze(
        &d,
        o,
        roto_runtime::Analysis {
            first: 4,
            last: 7,
            seed: 4,
            reverse: false,
            device: "mps",
            assets_dir: &out.join("Media"),
        },
        Arc::new(AtomicBool::new(false)),
        |s| eprintln!("Correction: {s}"),
    )
    .unwrap();
    assert!(
        corrected.message.starts_with("Analysis complete"),
        "{}",
        corrected.message
    );
    d.assets.extend(corrected.assets);
    o = corrected.object;
    for expected in &protected {
        assert_eq!(
            o.frames
                .iter()
                .find(|f| f.frame == expected.frame)
                .unwrap()
                .alpha_hash,
            expected.alpha_hash
        );
        assert!(
            o.frames
                .iter()
                .find(|f| f.frame == expected.frame)
                .unwrap()
                .frozen
        );
    }
    // A frame-local known-background trimap edit must refine the existing segmentation
    // without requiring a different segmentation or mutating protected frames.
    let segmentation = o
        .frames
        .iter()
        .find(|f| f.frame == 4)
        .unwrap()
        .segmentation_hash
        .clone();
    o.strokes.push(roto::Stroke {
        id: "edge-constraint".into(),
        frame: 4,
        mode: "known_background".into(),
        radius: 4.,
        points: vec![[450., 30.]],
    });
    roto::invalidate_forward(&mut o, 4);
    roto::store(&mut d, &[o.clone()]).unwrap();
    let refined = roto_runtime::analyze(
        &d,
        o,
        roto_runtime::Analysis {
            first: 4,
            last: 7,
            seed: 4,
            reverse: false,
            device: "mps",
            assets_dir: &out.join("Media"),
        },
        Arc::new(AtomicBool::new(false)),
        |s| eprintln!("Refine: {s}"),
    )
    .unwrap();
    assert!(
        refined.message.starts_with("Analysis complete"),
        "{}",
        refined.message
    );
    d.assets.extend(refined.assets);
    o = refined.object;
    assert_eq!(
        o.frames
            .iter()
            .find(|f| f.frame == 4)
            .unwrap()
            .segmentation_hash,
        segmentation
    );
    o.first = 0;
    o.last = 7;
    o.seed = 0;
    roto::freeze(&d, &mut o).unwrap();
    roto::store(&mut d, &[o.clone()]).unwrap();
    roto::preflight(&d, 0, 7).unwrap();
    let mut session = Session::new(d.clone()).unwrap();
    let mut corrected = d.clone();
    let mut edited = o.clone();
    roto::invalidate_forward(&mut edited, 4);
    edited
        .frames
        .iter_mut()
        .filter(|f| f.frame >= 4)
        .for_each(|f| f.frozen = false);
    roto::store(&mut corrected, &[edited]).unwrap();
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: corrected,
            }],
        )
        .unwrap();
    assert!(roto::preflight(&session.snapshot().document, 4, 7).is_err());
    session.undo(1).unwrap();
    assert_eq!(session.snapshot().document, d);
    let saved = out.join("Roto Brush.aetherflow");
    storage::SaveTarget::new(saved.clone())
        .unwrap()
        .save(&d, storage::Fault::None)
        .unwrap();
    roto_runtime::shutdown();
    aetherflow_headless::media::purge_caches();
    let reopened = storage::open(&saved).unwrap();
    let last = render::at_frame(&reopened, 7).unwrap();
    let first = render::at_frame(&reopened, 0).unwrap();
    let again = render::at_frame(&reopened, 7).unwrap();
    assert_eq!(last.pixels, again.pixels);
    assert!(first.pixels[20 * size as usize + 20][3] < 0.01);
    assert!(
        first.pixels[if portrait {
            130 * 512 + 235
        } else {
            64 * 192 + 64
        }][3]
            > 0.99
    );
    std::fs::write(
        out.join("roto-frame.png"),
        render::png_bytes(&last).unwrap(),
    )
    .unwrap();
    let collect = out.join(format!("Collected-{}", std::process::id()));
    std::fs::create_dir(&collect).unwrap();
    let portable = storage::stage_media(&d, &collect, &AtomicBool::new(false)).unwrap();
    let cp = collect.join("Roto.aetherflow");
    storage::SaveTarget::new(cp.clone())
        .unwrap()
        .save(&portable, storage::Fault::None)
        .unwrap();
    let moved = out.join(format!("Moved-{}", std::process::id()));
    std::fs::rename(&collect, &moved).unwrap();
    let moved_doc = storage::open(&moved.join("Roto.aetherflow")).unwrap();
    assert_eq!(render::at_frame(&moved_doc, 7).unwrap().pixels, last.pixels);
    eprintln!("Real brush, propagation, refinement, freeze, undo, purge, reopen, collect/move and out-of-order render passed");
}
