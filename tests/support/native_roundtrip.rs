//! Independent rational-equivalence normalization for native project roundtrip assertions.
//! Keep every field strict; only equivalent numerator/denominator encodings differ.
pub fn canonical_track_times(
    document: &aetherflow_headless::document::Document,
) -> aetherflow_headless::document::Document {
    fn normalize(time: &mut aetherflow_headless::document::Time) {
        assert!(time.den > 0);
        let (mut a, mut b) = (time.num.unsigned_abs(), time.den as u64);
        while b != 0 {
            let remainder = a % b;
            a = b;
            b = remainder;
        }
        let factor = a as i64;
        time.num /= factor;
        time.den /= factor;
    }
    let mut result = document.clone();
    for composition in &mut result.compositions {
        normalize(&mut composition.fps);
        normalize(&mut composition.duration);
        for layer in &mut composition.layers {
            for track in &mut layer.tracks {
                for key in &mut track.keys {
                    normalize(&mut key.time);
                }
            }
        }
    }
    result
}

#[test]
fn equivalent_key_times_normalize_without_changing_authored_values() {
    use aetherflow_headless::document::{Key, Time, Track};
    let mut original = aetherflow_headless::editor::blank();
    original.compositions[0].fps = Time { num: 48, den: 2 };
    original.compositions[0].duration = Time { num: 96, den: 24 };
    original.compositions[0].layers[0].tracks.push(Track {
        property: "opacity".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                tangents: None,
                time: Time { num: 0, den: 24 },
                value: serde_json::json!(0.0),
            },
            Key {
                tangents: None,
                time: Time { num: 16, den: 24 },
                value: serde_json::json!(0.5),
            },
            Key {
                tangents: None,
                time: Time { num: 48, den: 24 },
                value: serde_json::json!(1.0),
            },
        ],
    });
    let normalized = canonical_track_times(&original);
    assert_eq!(normalized.compositions[0].fps, Time { num: 24, den: 1 });
    assert_eq!(normalized.compositions[0].duration, Time { num: 4, den: 1 });
    let keys = &normalized.compositions[0].layers[0]
        .tracks
        .last()
        .unwrap()
        .keys;
    assert_eq!(
        keys.iter().map(|key| key.time).collect::<Vec<_>>(),
        vec![
            Time { num: 0, den: 1 },
            Time { num: 2, den: 3 },
            Time { num: 2, den: 1 }
        ]
    );
    for (a, b) in original.compositions[0].layers[0]
        .tracks
        .last()
        .unwrap()
        .keys
        .iter()
        .zip(keys)
    {
        assert_eq!(a.time.num * b.time.den, b.time.num * a.time.den);
        assert_eq!(a.value, b.value);
        assert_eq!(a.tangents, b.tangents);
    }
    let mut reconstructed = normalized.clone();
    reconstructed.compositions[0].fps = original.compositions[0].fps;
    reconstructed.compositions[0].duration = original.compositions[0].duration;
    for (new, old) in reconstructed.compositions[0].layers[0]
        .tracks
        .last_mut()
        .unwrap()
        .keys
        .iter_mut()
        .zip(
            &original.compositions[0].layers[0]
                .tracks
                .last()
                .unwrap()
                .keys,
        )
    {
        new.time = old.time;
    }
    assert_eq!(
        reconstructed, original,
        "Only rational encodings may differ"
    );
}
