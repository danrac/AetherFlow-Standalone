use aetherflow_headless::{
    document::{Document, Time, MAX_JSON_BYTES, MAX_KEYS},
    evaluate, render,
    session::{Command, Session},
    storage::{self, Fault, SaveTarget},
};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
fn fixture() -> Document {
    Document::parse(include_bytes!("../examples/two-solids.json")).unwrap()
}
fn t(n: i64, d: i64) -> Time {
    Time::new(n, d).unwrap()
}
fn assert_pixels(actual: &[[f32; 4]], expected: &[[f64; 4]]) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected) {
        for i in 0..4 {
            assert!(a[i].is_finite());
            assert!((a[i] as f64 - e[i]).abs() <= 1e-6, "{a:?} vs {e:?}");
        }
    }
}
#[test]
fn independent_hand_expected_frames() {
    let d = fixture();
    let blue = [0., 0., 1., 1.];
    let purple = [0.5, 0., 0.5, 1.];
    let red = [1., 0., 0., 1.];
    let mix = [0.75, 0., 0.25, 1.];
    for (n, row) in [
        (0, [purple, purple, blue, blue]),
        (6, [blue, mix, mix, blue]),
        (12, [blue, blue, red, red]),
        (23, [blue, blue, red, red]),
    ] {
        assert_pixels(&render::at_frame(&d, n).unwrap().pixels, &row.repeat(2));
    }
    assert_eq!(
        render::at_frame(&d, 24).unwrap_err().code,
        "TIME_OUT_OF_RANGE"
    );
    assert!(render::at_frame(&d, -1).is_err());
}
#[test]
fn independent_f64_oracle_varied_scenes() {
    // Independent direct straight-color weighted sum for two uniform solids.
    // No production compositing, interpolation or transfer helpers are called.
    for aa in [0., 0.125, 0.5, 1.] {
        for ba in [0., 0.25, 0.75, 1.] {
            for op in [0., 0.3, 1.] {
                let mut d = fixture();
                let c = &mut d.compositions[0];
                c.width = 1;
                c.height = 1;
                let colors = [[0.2, 0.6, 0.9, ba], [0.8, 0.3, 0.1, aa]];
                for (l, color) in c.layers.iter_mut().zip(colors) {
                    l.tracks.clear();
                    l.color_linear = color;
                    l.position = [0., 0.];
                    l.opacity = 1.;
                }
                c.layers[1].opacity = op;
                let top = aa * op;
                let expected = [
                    0.8 * top + 0.2 * ba * (1. - top),
                    0.3 * top + 0.6 * ba * (1. - top),
                    0.1 * top + 0.9 * ba * (1. - top),
                    top + ba * (1. - top),
                ];
                assert_pixels(&render::at_frame(&d, 0).unwrap().pixels, &[expected]);
            }
        }
    }
}
#[test]
fn transparent_alpha_and_order() {
    let mut d = fixture();
    let c = &mut d.compositions[0];
    c.width = 1;
    c.height = 1;
    for l in &mut c.layers {
        l.tracks.clear();
        l.opacity = 1.;
        l.color_linear[3] = 0.5;
    }
    assert_pixels(
        &render::at_frame(&d, 0).unwrap().pixels,
        &[[0.5, 0., 0.25, 0.75]],
    );
    d.compositions[0].layer_order.reverse();
    assert_pixels(
        &render::at_frame(&d, 0).unwrap().pixels,
        &[[0.25, 0., 0.5, 0.75]],
    );
    for l in &mut d.compositions[0].layers {
        l.color_linear[3] = 0.;
    }
    assert_eq!(
        render::rgba8(&render::at_frame(&d, 0).unwrap()),
        vec![0, 0, 0, 0]
    );
}
#[test]
fn opacity_scales_all_channels() {
    let mut d = fixture();
    d.compositions[0].layers[0].visible = false;
    d.compositions[0].layers[1].tracks.clear();
    d.compositions[0].layers[1].opacity = 0.;
    assert!(render::at_frame(&d, 0)
        .unwrap()
        .pixels
        .iter()
        .all(|p| *p == [0.; 4]));
}
#[test]
fn color_transfer_expected_bytes() {
    let i = render::Image {
        role: Default::default(),
        width: 3,
        height: 1,
        time: t(0, 1),
        pixels: vec![
            [0.5, 0.5, 0.5, 1.],
            [0.25, 0.25, 0.25, 0.5],
            [0., 0., 0., 0.],
        ],
    };
    assert_eq!(
        render::rgba8(&i),
        vec![188, 188, 188, 255, 188, 188, 188, 128, 0, 0, 0, 0]
    );
}
#[test]
fn key_boundaries_and_subframes() {
    let d = fixture();
    let l = &d.compositions[0].layers[1];
    for (time, p, o) in [
        (t(-1, 1), [0., 0.], 0.5),
        (t(0, 1), [0., 0.], 0.5),
        (t(1, 4), [1., 0.], 0.75),
        (t(1, 8), [0.5, 0.], 0.625),
        (t(1, 2), [2., 0.], 1.),
        (t(9, 1), [2., 0.], 1.),
    ] {
        assert_eq!(evaluate::layer_values(l, time).unwrap(), (p, o));
    }
    assert!(render::at_time(&d, t(-1, 1)).is_err());
    assert!(render::at_time(&d, t(1, 1)).is_err());
}
#[test]
fn rational_sampling_without_float_accumulation() {
    let mut c = fixture().compositions.remove(0);
    c.fps = t(30000, 1001);
    assert_eq!(evaluate::frame_time(&c, 30000).unwrap(), t(1001, 1));
    assert_eq!(evaluate::frame_time(&c, 1).unwrap(), t(1001, 30000));
    assert!(Time::new(1, 0).is_err());
    assert!(Time::new(1, -1).is_err());
    assert!(Time::new(i64::MAX, 1).is_err());
    assert_eq!(Time::new(4, 8).unwrap(), t(1, 2));
    assert!(evaluate::frame_time(&c, i64::MAX).is_err());
}
#[test]
fn fractional_position_half_open_pixel_centers() {
    let mut d = fixture();
    let c = &mut d.compositions[0];
    c.layers[0].visible = false;
    let l = &mut c.layers[1];
    l.tracks.clear();
    l.opacity = 1.;
    l.size = [1., 1.];
    l.position = [0.5, 0.5];
    let i = render::at_frame(&d, 0).unwrap();
    assert_eq!(i.pixels[0], [1., 0., 0., 1.]);
    assert_eq!(i.pixels[1], [0.; 4]);
    assert_eq!(i.pixels[4], [0.; 4]);
    d.compositions[0].layers[1].position = [0.5001, 0.5];
    let i = render::at_frame(&d, 0).unwrap();
    assert_eq!(i.pixels[0], [0.; 4]);
    assert_eq!(i.pixels[1], [1., 0., 0., 1.]);
}
#[test]
fn roundtrip_extensions_and_stable_ids() {
    let mut d = fixture();
    d.extensions.insert(
        "test.vendor".into(),
        json!({"unknown":{"values":[1,"keep",null]}}),
    );
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(), d);
    let mut v = serde_json::to_value(&d).unwrap();
    v["compositions"][0]["fps"] = json!({"num":48,"den":2});
    assert_eq!(
        Document::parse(&serde_json::to_vec(&v).unwrap())
            .unwrap()
            .compositions[0]
            .fps,
        t(24, 1)
    );
}
#[test]
fn malformed_and_unsupported_inputs() {
    for bytes in [b"{".as_slice(), b"null", b"[]", b"{\"width\": NaN}"] {
        assert!(Document::parse(bytes).is_err());
    }
    assert_eq!(
        Document::parse(&vec![b' '; MAX_JSON_BYTES + 1])
            .unwrap_err()
            .code,
        "LIMIT_EXCEEDED"
    );
    for (pointer, value) in [
        ("/schemaVersion", json!(2)),
        ("/requiredFeatures/0", json!("arbitrary-code.v1")),
        ("/compositions/0/width", json!(0)),
        ("/compositions/0/height", json!(4294967295_u32)),
        ("/compositions/0/fps/den", json!(0)),
        ("/compositions/0/layers/1/id", json!("solid-blue")),
        ("/compositions/0/layerOrder/1", json!("missing")),
        ("/compositions/0/layers/0/opacity", json!(-0.1)),
        ("/compositions/0/layers/0/type", json!("video")),
        ("/compositions/0/layers/0/size", json!([0, 2])),
        (
            "/compositions/0/layers/1/tracks/0/keys/1/time",
            json!({"num":0,"den":1}),
        ),
        (
            "/compositions/0/layers/1/tracks/0/keys/1/value",
            json!("bad"),
        ),
        (
            "/compositions/0/layers/1/tracks/0/interpolation",
            json!("bezier"),
        ),
        ("/compositions/0/duration", json!({"num":-1,"den":1})),
    ] {
        let mut v = serde_json::to_value(fixture()).unwrap();
        *v.pointer_mut(pointer).unwrap() = value;
        assert!(
            Document::parse(&serde_json::to_vec(&v).unwrap()).is_err(),
            "{pointer}"
        );
    }
    let mut v = serde_json::to_value(fixture()).unwrap();
    v["surprise"] = json!(1);
    assert!(Document::parse(&serde_json::to_vec(&v).unwrap()).is_err());
    let mut d = fixture();
    d.compositions[0].layers[0].opacity = f64::NAN;
    assert!(d.validate().is_err());
}
#[test]
fn batch_atomicity_history_revision_and_noop() {
    let d = fixture();
    let mut s = Session::new(d.clone()).unwrap();
    let good = Command::Opacity {
        layer: "solid-blue".into(),
        value: 0.25,
    };
    let bad = Command::Opacity {
        layer: "not-found".into(),
        value: 0.5,
    };
    assert!(s.apply(0, &[good.clone(), bad]).is_err());
    assert_eq!(s.revision(), 0);
    assert_eq!(s.snapshot().document, d);
    assert_eq!(s.apply(0, &[]).unwrap(), 0);
    assert!(s.undo(0).is_err());
    assert_eq!(s.apply(0, std::slice::from_ref(&good)).unwrap(), 1);
    assert!(s.apply(0, &[]).is_err());
    assert_eq!(s.undo(1).unwrap(), 2);
    assert_eq!(s.snapshot().document, d);
    assert_eq!(s.redo(2).unwrap(), 3);
    assert_eq!(
        s.snapshot().document.compositions[0].layers[0].opacity,
        0.25
    );
    assert_eq!(s.apply(3, &[good]).unwrap(), 3);
    s.undo(3).unwrap();
    s.apply(
        4,
        &[Command::Position {
            layer: "solid-blue".into(),
            value: [2., 0.],
        }],
    )
    .unwrap();
    assert!(s.redo(5).is_err());
}
#[test]
fn invalid_batch_keeps_history_and_state() {
    let mut s = Session::new(fixture()).unwrap();
    let original = s.snapshot();
    assert!(s
        .apply(
            0,
            &[Command::Opacity {
                layer: "solid-blue".into(),
                value: f64::INFINITY
            }]
        )
        .is_err());
    assert!(s.current(&original));
    assert!(s.undo(0).is_err());
}
#[test]
fn stale_snapshots_cannot_mark_clean_or_present() {
    let mut s = Session::new(fixture()).unwrap();
    let a = s.snapshot();
    assert!(s.saved(&a));
    assert!(!s.dirty());
    s.apply(
        0,
        &[Command::Opacity {
            layer: "solid-blue".into(),
            value: 0.2,
        }],
    )
    .unwrap();
    assert!(!s.saved(&a));
    assert!(!s.current(&a));
    assert!(s.dirty());
    assert_eq!(a.document.compositions[0].layers[0].opacity, 1.);
    let b = s.snapshot();
    assert!(s.saved(&b));
    assert!(!s.dirty());
    let other = Session::new(fixture()).unwrap();
    assert!(!other.current(&a));
}
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("out")
            .join(format!(
                "test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[test]
fn save_failure_retains_last_good_file_and_cleans_temp() {
    let dir = Temp::new();
    let path = dir.0.join("project.json");
    let original = fixture();
    let mut target = SaveTarget::new(path.clone()).unwrap();
    target.save(&original, Fault::None).unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut changed = original.clone();
    changed.compositions[0].name = "changed".into();
    for fault in [Fault::DuringWrite, Fault::BeforeReplace] {
        assert!(target.save(&changed, fault).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
        assert_eq!(storage::open(&path).unwrap(), original);
    }
    target.save(&changed, Fault::None).unwrap();
    assert_eq!(storage::open(&path).unwrap(), changed);
}
#[test]
fn observed_external_change_refuses_overwrite() {
    let dir = Temp::new();
    let path = dir.0.join("project.json");
    let mut target = SaveTarget::new(path.clone()).unwrap();
    std::fs::write(&path, b"someone else's data").unwrap();
    assert_eq!(
        target.save(&fixture(), Fault::None).unwrap_err().code,
        "EXTERNAL_CHANGE"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"someone else's data");
}

#[test]
fn replace_track_batch_is_one_undo_and_rejects_duplicate_keys() {
    let original = fixture();
    let mut s = Session::new(original.clone()).unwrap();
    let mut track = original.compositions[0].layers[1].tracks[1].clone();
    track.keys[0].value = json!(0.);
    s.apply(
        0,
        &[
            Command::Track {
                layer: "solid-red".into(),
                value: track.clone(),
            },
            Command::Position {
                layer: "solid-blue".into(),
                value: [1., 0.],
            },
        ],
    )
    .unwrap();
    assert_eq!(
        render::at_frame(&s.snapshot().document, 0).unwrap().pixels[0],
        [0.; 4]
    );
    s.undo(1).unwrap();
    assert_eq!(s.snapshot().document, original);
    track.keys[1].time = track.keys[0].time;
    assert!(s
        .apply(
            2,
            &[Command::Track {
                layer: "solid-red".into(),
                value: track
            }]
        )
        .is_err());
    assert_eq!(s.snapshot().document, original);
}

#[test]
fn oversized_pixel_and_key_counts_are_refused_before_render() {
    let mut d = fixture();
    d.compositions[0].width = 1_048_577;
    assert_eq!(render::at_frame(&d, 0).unwrap_err().code, "LIMIT_EXCEEDED");
    let mut d = fixture();
    let track = &mut d.compositions[0].layers[1].tracks[0];
    let key = track.keys[0].clone();
    track.keys = vec![key; MAX_KEYS + 1];
    assert_eq!(d.validate().unwrap_err().code, "LIMIT_EXCEEDED");
}

#[test]
fn full_hd_budget_is_explicit_and_bounded() {
    let mut d = fixture();
    d.compositions[0].width = 1920;
    d.compositions[0].height = 1080;
    assert!(d.validate().is_ok());
    d.compositions[0].height = 1081;
    assert_eq!(d.validate().unwrap_err().code, "LIMIT_EXCEEDED");
}

#[test]
fn authoring_commands_are_atomic_and_one_undo_item() {
    use aetherflow_headless::session::{Command, Session};
    let d = fixture();
    let mut s = Session::new(d.clone()).unwrap();
    let mut layer = d.compositions[0].layers[0].clone();
    layer.id = "new-layer".into();
    s.apply(
        0,
        &[
            Command::AddSolid {
                value: Box::new(layer),
            },
            Command::Name {
                layer: "new-layer".into(),
                value: "Renamed".into(),
            },
            Command::Color {
                layer: "new-layer".into(),
                value: [0.2, 0.3, 0.4, 1.],
            },
        ],
    )
    .unwrap();
    assert_eq!(s.snapshot().document.compositions[0].layers.len(), 3);
    s.undo(1).unwrap();
    assert_eq!(s.snapshot().document, d);
    s.redo(2).unwrap();
    let before = s.snapshot().document;
    assert!(s
        .apply(
            3,
            &[
                Command::RemoveLayer {
                    layer: "solid-red".into()
                },
                Command::Opacity {
                    layer: "new-layer".into(),
                    value: 2.
                }
            ]
        )
        .is_err());
    assert_eq!(s.snapshot().document, before);
}

#[test]
fn undo_back_to_saved_content_is_clean_without_reusing_revision() {
    use aetherflow_headless::session::{Command, Session};
    let mut s = Session::new(fixture()).unwrap();
    let snap = s.snapshot();
    assert!(s.saved(&snap));
    s.apply(
        0,
        &[Command::Name {
            layer: "solid-red".into(),
            value: "Changed".into(),
        }],
    )
    .unwrap();
    assert!(s.dirty());
    s.undo(1).unwrap();
    assert!(!s.dirty());
    assert_eq!(s.revision(), 2);
    assert!(!s.current(&snap));
    s.redo(2).unwrap();
    assert!(s.dirty());
}

#[test]
fn malformed_replacement_cannot_panic_a_following_command() {
    use aetherflow_headless::session::{Command, Session};
    let original = fixture();
    let mut bad = original.clone();
    bad.compositions.clear();
    let mut s = Session::new(original.clone()).unwrap();
    assert!(s
        .apply(
            0,
            &[
                Command::ReplaceDocument { document: bad },
                Command::AddSolid {
                    value: Box::new(original.compositions[0].layers[0].clone())
                }
            ]
        )
        .is_err());
    assert_eq!(s.snapshot().document, original);
}
