// Independent authored two-option fixture; never an artist-input preset.
use super::lower_third_fixture::{bezier_rect, fixture, Directory};
use aetherflow_headless::{
    document::{Document, Key, Time},
    editor,
    production::{self, Binding},
};
use serde_json::json;
pub(crate) const NAME: &str = "Alexandria Catherine Montgomery-Wellington-Silva";
pub(crate) const FRAMES: [i64; 8] = [0, 6, 12, 48, 71, 78, 84, 95];
pub(crate) fn make(dir: &Directory) -> (Document, Binding) {
    let (mut d, mut b) = fixture(dir, "mask", true);
    d.composition_mut().name = "Option A — original".into();
    d.composition_mut().duration = Time::new(4, 1).unwrap();
    d.composition_mut().fps = Time::new(24, 1).unwrap();
    for layer in &mut d.composition_mut().layers {
        for track in &mut layer.tracks {
            if track.property == "mask/reveal/path" {
                track.keys = [(0, 0.), (12, 240.), (72, 240.), (84, 0.)]
                    .into_iter()
                    .map(|(frame, width)| Key {
                        time: Time::new(frame, 24).unwrap(),
                        value: aetherflow_headless::mask_animation::path_value(&bezier_rect(
                            width, 90.,
                        ))
                        .unwrap(),
                        tangents: None,
                    })
                    .collect();
            } else if track.property == "opacity" {
                track.keys = [(0, 0.), (12, 1.), (72, 0.)]
                    .into_iter()
                    .map(|(frame, value)| Key {
                        time: Time::new(frame, 24).unwrap(),
                        value: json!(value),
                        tangents: None,
                    })
                    .collect();
            }
        }
    }
    let source = b.composition_id.clone();
    production::duplicate(&mut d, &source, "option-b", "Option B — alternate").unwrap();
    for id in [
        &mut b.name_layer_id,
        &mut b.title_layer_id,
        &mut b.background_layer_id,
    ] {
        *id = production::mapped_layer(&d, &source, "option-b", id).unwrap();
    }
    for m in &mut b.masks {
        m.layer_id = production::mapped_layer(&d, &source, "option-b", &m.layer_id).unwrap();
    }
    b.composition_id = "option-b".into();
    b.frame = 48;
    d.active_composition = Some("option-b".into());
    editor::feature(&mut d, "animated-masks.v1");
    d.validate().unwrap();
    (d, b)
}
pub(crate) fn verify(
    before: &Document,
    after: &Document,
    b: &Binding,
    target: &str,
) -> serde_json::Value {
    let old = before
        .compositions
        .iter()
        .find(|c| c.id == b.composition_id)
        .unwrap();
    let new = after.compositions.iter().find(|c| c.id == target).unwrap();
    assert_eq!(before.compositions.len() + 1, after.compositions.len());
    for c in &before.compositions {
        assert_eq!(
            after.compositions.iter().find(|a| a.id == c.id),
            Some(c),
            "Neither A nor source B may change"
        );
    }
    assert_eq!(old.fps, new.fps);
    assert_eq!(old.duration, new.duration);
    let map = |id: &str| production::mapped_layer(after, &b.composition_id, target, id).unwrap();
    let old_bg = old
        .layers
        .iter()
        .find(|l| l.id == b.background_layer_id)
        .unwrap();
    let new_bg = new
        .layers
        .iter()
        .find(|l| l.id == map(&b.background_layer_id))
        .unwrap();
    assert!(new_bg.size[0] > old_bg.size[0]);
    assert_eq!(new_bg.size[1], old_bg.size[1]);
    for id in [&b.name_layer_id, &b.title_layer_id] {
        let a = old.layers.iter().find(|l| &l.id == id).unwrap();
        let n = new.layers.iter().find(|l| l.id == map(id)).unwrap();
        let original =
            aetherflow_headless::text::source(before, a.source.as_ref().unwrap()).unwrap();
        let mut revised =
            aetherflow_headless::text::source(after, n.source.as_ref().unwrap()).unwrap();
        assert_eq!(
            revised.content,
            if id == &b.name_layer_id {
                NAME.to_owned()
            } else {
                original.content.clone()
            }
        );
        revised.content = original.content.clone();
        revised.source = original.source.clone();
        assert_eq!(
            revised, original,
            "Font size and all typography remain exact"
        );
        assert_eq!(a.position, n.position);
        assert_eq!(
            a.tracks, n.tracks,
            "Text animation timing and values remain exact"
        );
    }
    // Independent outline oracle: preserve the original right padding after
    // expansion, rather than accepting the fitter's own success claim.
    let right = |d: &Document, comp: &str, ids: [&str; 2]| {
        ids.into_iter()
            .map(|id| {
                let v = production::text_bounds(d, comp, id, b.frame).unwrap();
                let r = v["compositionInkBounds"].as_array().unwrap();
                r[0].as_f64().unwrap() + r[2].as_f64().unwrap()
            })
            .fold(f64::NEG_INFINITY, f64::max)
    };
    assert_eq!(old_bg.position, new_bg.position);
    let old_padding = old_bg.position[0] + old_bg.size[0]
        - right(
            before,
            &b.composition_id,
            [&b.name_layer_id, &b.title_layer_id],
        );
    let new_padding = new_bg.position[0] + new_bg.size[0]
        - right(
            after,
            target,
            [&map(&b.name_layer_id), &map(&b.title_layer_id)],
        );
    assert!(
        (old_padding - new_padding).abs() < 0.01,
        "Established right padding must remain exact"
    );
    let old_track = old_bg
        .tracks
        .iter()
        .find(|t| t.property == "mask/reveal/path")
        .unwrap();
    let new_track = new_bg
        .tracks
        .iter()
        .find(|t| t.property == "mask/reveal/path")
        .unwrap();
    assert_eq!(old_track.interpolation, new_track.interpolation);
    assert_eq!(old_track.keys.len(), new_track.keys.len());
    for (a, n) in old_track.keys.iter().zip(&new_track.keys) {
        assert_eq!(a.time, n.time);
        assert_eq!(a.tangents, n.tangents);
        let width = |value: &serde_json::Value| {
            let xs = value
                .as_array()
                .unwrap()
                .iter()
                .step_by(2)
                .map(|n| n.as_f64().unwrap())
                .collect::<Vec<_>>();
            xs.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                - xs.iter().copied().fold(f64::INFINITY, f64::min)
        };
        let ratio = width(&a.value) / old_bg.size[0];
        assert!(
            (width(&n.value) - new_bg.size[0] * ratio).abs() < 0.01,
            "Reveal and exit control geometry must adapt proportionally"
        );
    }
    json!({"guest":NAME,"characters":NAME.chars().count(),"oldWidth":old_bg.size[0],"newWidth":new_bg.size[0],"height":new_bg.size[1],"typeSizePreserved":true,"paddingPreserved":true,"padding":new_padding,"maskTimingPreserved":true,"maskGeometryAdapted":true,"aAndSourceBUnchanged":true})
}
pub(crate) fn pixel_bounds(
    image: &aetherflow_headless::gpu_frame::GpuFrame,
) -> (Option<[u32; 4]>, Option<[u32; 4]>) {
    let image = image.readback_image().unwrap();
    let mut white: Option<[u32; 4]> = None;
    let mut blue: Option<[u32; 4]> = None;
    for y in 0..image.height {
        for x in 0..image.width {
            let p = image.pixels[(y * image.width + x) as usize];
            for (matches, result) in [
                (
                    p[3] > 0.9 && p[0] > 0.9 && p[1] > 0.9 && p[2] > 0.9,
                    &mut white,
                ),
                (
                    p[3] > 0.9 && p[0] < 0.1 && p[1] < 0.1 && p[2] > 0.9,
                    &mut blue,
                ),
            ] {
                if matches {
                    *result = Some(match *result {
                        None => [x, y, x, y],
                        Some([l, t, r, b]) => [l.min(x), t.min(y), r.max(x), b.max(y)],
                    });
                }
            }
        }
    }
    (white, blue)
}
