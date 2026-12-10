use aetherflow_headless::{
    document::{Document, Time},
    editor, evaluate, export, render,
    session::{Command, Session},
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};
fn time(n: i64, d: i64) -> Time {
    Time::new(n, d).unwrap()
}
fn tiny() -> Document {
    Document::parse(include_bytes!("../examples/two-solids.json")).unwrap()
}
static ID: AtomicU64 = AtomicU64::new(0);
fn path() -> PathBuf {
    std::env::temp_dir().join(format!(
        "afs-authoring-{}-{}",
        std::process::id(),
        ID.fetch_add(1, Ordering::Relaxed)
    ))
}
#[test]
fn exact_frame_counts_include_only_times_before_end() {
    let mut d = tiny();
    let c = &mut d.compositions[0];
    c.fps = time(30000, 1001);
    c.duration = time(1, 1);
    assert_eq!(evaluate::frame_count(c).unwrap(), 30);
    c.duration = time(1001, 30000);
    assert_eq!(evaluate::frame_count(c).unwrap(), 1);
    c.duration = time(1002, 30000);
    assert_eq!(evaluate::frame_count(c).unwrap(), 2);
    c.duration = time(9_007_199_254_740_991, 1);
    c.fps = c.duration;
    assert!(evaluate::frame_count(c).is_err());
}
#[test]
fn duplicate_preserves_animation_order_and_is_one_undo() {
    let d = editor::demo();
    let l = &d.compositions[0].layers[1];
    let (id, commands) = editor::duplicate(&d, &l.id).unwrap();
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(0, &commands).unwrap();
    let after = s.snapshot().document;
    let copy = after.compositions[0]
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    assert_eq!(copy.tracks, l.tracks);
    assert_eq!(copy.color_linear, l.color_linear);
    let order = &after.compositions[0].layer_order;
    let ix = order.iter().position(|x| x == &l.id).unwrap();
    assert_eq!(order[ix + 1], id);
    s.undo(1).unwrap();
    assert_eq!(s.snapshot().document, d);
}
#[test]
fn ordering_changes_visible_composite_and_rejects_missing_ids_atomically() {
    let mut d = tiny();
    for l in &mut d.compositions[0].layers {
        l.tracks.clear();
        l.position = [0., 0.];
        l.size = [4., 2.];
        l.opacity = 1.;
        l.color_linear[3] = 1.;
    }
    let top = d.compositions[0].layer_order.last().unwrap().clone();
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(0, &[editor::reorder(&d, &top, false).unwrap()])
        .unwrap();
    assert_eq!(
        render::at_frame(&s.snapshot().document, 0).unwrap().pixels[0],
        [0., 0., 1., 1.]
    );
    let before = s.snapshot().document;
    assert!(s
        .apply(1, &[Command::LayerOrder { value: vec![top] }])
        .is_err());
    assert_eq!(s.snapshot().document, before);
}
#[test]
fn settings_reject_out_of_range_keys_without_changing_document() {
    let d = editor::demo();
    let mut s = Session::new(d.clone()).unwrap();
    let cmd = |duration| Command::CompositionSettings {
        name: "Portrait".into(),
        width: 1080,
        height: 1920,
        fps: time(30000, 1001),
        duration,
    };
    assert!(s.apply(0, &[cmd(time(1, 1))]).is_err());
    assert_eq!(s.snapshot().document, d);
    s.apply(0, &[cmd(time(6, 1))]).unwrap();
    let c = s.snapshot().document.compositions.remove(0);
    assert_eq!((c.width, c.height), (1080, 1920));
    assert_eq!(evaluate::frame_count(&c).unwrap(), 180);
    s.undo(1).unwrap();
    assert_eq!(s.snapshot().document, d);
}
#[test]
fn smooth_and_hold_have_independent_expected_samples_and_exact_endpoints() {
    let mut d = editor::demo();
    let l = d.compositions[0]
        .layers
        .iter_mut()
        .find(|l| l.id == "solid-red")
        .unwrap();
    for t in &mut l.tracks {
        t.keys[0].time = time(0, 1);
        t.keys[1].time = time(1, 1);
    }
    l.tracks
        .iter_mut()
        .find(|t| t.property == "position")
        .unwrap()
        .keys[0]
        .value = serde_json::json!([0., 0.]);
    l.tracks
        .iter_mut()
        .find(|t| t.property == "position")
        .unwrap()
        .keys[1]
        .value = serde_json::json!([64., 32.]);
    l.tracks
        .iter_mut()
        .find(|t| t.property == "opacity")
        .unwrap()
        .keys[0]
        .value = serde_json::json!(0.);
    l.tracks
        .iter_mut()
        .find(|t| t.property == "opacity")
        .unwrap()
        .keys[1]
        .value = serde_json::json!(1.);
    for (mode, expected_p, expected_o) in [
        ("linear", [16., 8.], 0.25),
        ("smooth", [10., 5.], 0.15625),
        ("hold", [0., 0.], 0.),
    ] {
        for t in &mut l.tracks {
            t.interpolation = mode.into();
        }
        assert_eq!(
            evaluate::layer_values(l, time(1, 4)).unwrap(),
            (expected_p, expected_o)
        );
        assert_eq!(
            evaluate::layer_values(l, time(1, 1)).unwrap(),
            ([64., 32.], 1.)
        );
        assert_eq!(
            evaluate::layer_values(l, time(2, 1)).unwrap(),
            ([64., 32.], 1.)
        );
    }
}
#[test]
fn eased_documents_require_explicit_feature_and_roundtrip() {
    let d = editor::demo();
    let cmd = editor::interpolation(&d, "solid-red", "position", "smooth").unwrap();
    let mut s = Session::new(d).unwrap();
    s.apply(0, &[cmd]).unwrap();
    let mut d = s.snapshot().document;
    assert!(d.required_features.contains(&"eased-tracks.v1".into()));
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(), d);
    d.required_features.retain(|f| f != "eased-tracks.v1");
    assert_eq!(d.validate().unwrap_err().code, "MISSING_FEATURE");
}
#[test]
fn sequence_exports_all_frames_with_source_and_timing() {
    let p = path();
    let d = tiny();
    let r = export::sequence_reference(&d, 7, &p, 0, 2, &AtomicBool::new(false), |_| {}).unwrap();
    assert_eq!(r.completed_frames, 3);
    assert_eq!(r.status, "complete");
    assert_eq!(r.source_revision, 7);
    assert_eq!(
        Document::parse(&std::fs::read(p.join("Source.aetherflow.json")).unwrap()).unwrap(),
        d
    );
    assert_eq!(
        std::fs::read(p.join("frame-000000.png")).unwrap(),
        render::png_bytes(&render::at_frame(&d, 0).unwrap()).unwrap()
    );
    assert!(p.join("frame-000002.png").exists());
    assert!(!p.join("frame-000003.png").exists());
    std::fs::remove_dir_all(p).unwrap();
}
#[test]
fn cancelled_sequence_retains_only_completed_frames_and_marks_manifest() {
    let p = path();
    let cancel = AtomicBool::new(false);
    let r = export::sequence_reference(&tiny(), 0, &p, 0, 5, &cancel, |done| {
        if done == 2 {
            cancel.store(true, Ordering::Release);
        }
    })
    .unwrap();
    assert_eq!(r.status, "cancelled");
    assert_eq!(r.completed_frames, 2);
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(p.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["status"], "cancelled");
    assert!(!p.join("frame-000002.png").exists());
    std::fs::remove_dir_all(p).unwrap();
}
#[test]
fn invalid_range_and_existing_destination_never_overwrite() {
    let p = path();
    let cancel = AtomicBool::new(false);
    assert!(export::sequence_reference(&tiny(), 0, &p, 0, 24, &cancel, |_| {}).is_err());
    assert!(!p.exists());
    std::fs::create_dir(&p).unwrap();
    std::fs::write(p.join("keep.txt"), "keep").unwrap();
    assert!(export::sequence_reference(&tiny(), 0, &p, 0, 1, &cancel, |_| {}).is_err());
    assert_eq!(std::fs::read_to_string(p.join("keep.txt")).unwrap(), "keep");
    assert!(!p.join("manifest.json").exists());
    std::fs::remove_dir_all(p).unwrap();
}
#[test]
fn write_failure_marks_sequence_failed() {
    let p = path();
    let result =
        export::sequence_reference(&tiny(), 0, &p, 0, 3, &AtomicBool::new(false), |done| {
            if done == 1 {
                std::fs::create_dir(p.join("frame-000001.png")).unwrap();
            }
        });
    assert!(result.is_err());
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(p.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["status"], "failed");
    assert_eq!(manifest["completedFrames"], 1);
    std::fs::remove_dir_all(p).unwrap();
}

#[cfg(unix)]
#[test]
fn movie_cancellation_preserves_png_output_and_marks_separate_record() {
    let p = path();
    std::fs::create_dir(&p).unwrap();
    std::fs::write(p.join("frame-000000.png"), b"keep PNG").unwrap();
    let status = aetherflow_headless::movie::encode(
        std::path::Path::new("/usr/bin/true"),
        &p,
        &AtomicBool::new(true),
    )
    .unwrap();
    assert_eq!(status, "cancelled");
    assert_eq!(
        std::fs::read(p.join("frame-000000.png")).unwrap(),
        b"keep PNG"
    );
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(p.join("movie.json")).unwrap()).unwrap();
    assert_eq!(record["status"], "cancelled");
    assert!(!p.join("Preview.mp4").exists());
    std::fs::remove_dir_all(p).unwrap();
}
#[cfg(unix)]
#[test]
fn movie_failure_preserves_png_output_and_marks_separate_record() {
    let p = path();
    std::fs::create_dir(&p).unwrap();
    std::fs::write(p.join("frame-000000.png"), b"keep PNG").unwrap();
    assert!(aetherflow_headless::movie::encode(
        std::path::Path::new("/usr/bin/false"),
        &p,
        &AtomicBool::new(false)
    )
    .is_err());
    assert_eq!(
        std::fs::read(p.join("frame-000000.png")).unwrap(),
        b"keep PNG"
    );
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(p.join("movie.json")).unwrap()).unwrap();
    assert_eq!(record["status"], "failed");
    assert!(!p.join("Preview.mp4").exists());
    std::fs::remove_dir_all(p).unwrap();
}
