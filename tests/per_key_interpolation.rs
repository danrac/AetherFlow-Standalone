use aetherflow_headless::{
    document::{Document, Key, TemporalMode, TemporalTangents, Time, Track},
    editor, evaluate, render,
};
use serde_json::json;

fn t(n: i64, d: i64) -> Time { Time::new(n, d).unwrap() }
fn track() -> Track {
    Track {
        property: "opacity".into(),
        interpolation: "linear".into(),
        keys: [0.0, 0.25, 0.75, 1.0].into_iter().enumerate().map(|(i, v)| Key {
            time: t(i as i64, 1),
            value: json!(v),
            tangents: None,
        }).collect(),
    }
}
fn mixed() -> Track {
    let mut track = track();
    track.keys[0].tangents = Some(TemporalTangents {
        outgoing_mode: Some(TemporalMode::Hold),
        ..Default::default()
    });
    track.keys[1].tangents = Some(TemporalTangents {
        outgoing_mode: Some(TemporalMode::Bezier),
        ..Default::default()
    });
    track.keys[2].tangents = Some(TemporalTangents {
        outgoing_mode: Some(TemporalMode::Linear),
        ..Default::default()
    });
    track
}
fn value(track: &Track, time: Time) -> f64 {
    evaluate::sample(track, time).unwrap().as_f64().unwrap()
}
fn fixture() -> Document {
    let mut doc = editor::demo();
    doc.composition_mut().duration = t(4, 1);
    let duration = doc.composition().duration;
    // Keep existing editor demo clip durations; just enlarge comp duration.
    assert!(duration.seconds() >= 3.);
    doc.composition_mut().fps = t(2, 1);
    doc.composition_mut().layers[0].tracks = vec![mixed()];
    editor::feature(&mut doc, "weighted-tangents.v1");
    editor::feature(&mut doc, "per-key-interpolation.v1");
    doc.validate().unwrap();
    doc
}
#[test]
fn key_sides_mix_hold_ease_out_and_linear_segments() {
    let track = mixed();
    for (time, expected) in [(t(1,2),0.), (t(1,1),0.25), (t(3,2),0.4375), (t(2,1),0.75), (t(5,2),0.875), (t(3,1),1.)] {
        assert!((value(&track, time)-expected).abs()<1e-12, "{time:?}");
    }
    // Only the incoming side changes: at 1.5 s the curve advances 5/8,
    // while the preceding and following segments retain exact interpolation.
    let mut incoming = mixed();
    incoming.keys[1].tangents = None;
    incoming.keys[2].tangents.as_mut().unwrap().incoming_mode = Some(TemporalMode::Bezier);
    assert!((value(&incoming,t(3,2))-0.5625).abs()<1e-12);
    assert_eq!(value(&incoming,t(1,2)),0.);
    assert_eq!(value(&incoming,t(5,2)),0.875);
}
#[test]
fn old_tangents_keep_serialized_shape_and_track_modes() {
    let h: TemporalTangents = serde_json::from_str(r#"{"incoming":[0.2,0.3],"outgoing":[0.4,0.5]}"#).unwrap();
    assert_eq!(serde_json::to_value(h).unwrap(),json!({"incoming":[0.2,0.3],"outgoing":[0.4,0.5]}));
    let mut old = track();
    for (mode,expected) in [("linear",0.0625),("smooth",0.0390625),("hold",0.)] {
        old.interpolation = mode.into();
        old.keys[0].tangents = Some(h); // stored, inactive on these legacy modes
        assert_eq!(value(&old,t(1,4)),expected);
    }
}
#[test]
fn persisted_modes_require_feature_and_invalid_incoming_hold_is_refused() {
    let doc=fixture();
    let reopened=Document::parse(&serde_json::to_vec(&doc).unwrap()).unwrap();
    assert_eq!(doc,reopened);
    let mut missing=doc.clone();
    missing.required_features.retain(|f| f!="per-key-interpolation.v1");
    assert!(missing.validate().is_err());
    let mut bad=doc.clone();
    bad.composition_mut().layers[0].tracks[0].keys[0].tangents.as_mut().unwrap().incoming_mode=Some(TemporalMode::Hold);
    assert!(bad.validate().is_err());
}
#[test]
fn mixed_render_at_sampled_ease_matches_an_independent_static_opacity() {
    let doc=fixture();
    let mut expected=doc.clone();
    expected.composition_mut().layers[0].tracks.clear();
    expected.composition_mut().layers[0].opacity=0.4375;
    assert_eq!(render::at_frame(&doc,3).unwrap().pixels,render::at_frame(&expected,3).unwrap().pixels);
}
