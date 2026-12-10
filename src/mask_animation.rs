//! Persistent mask identities and bounded animated mask properties.
use crate::{
    document::{Layer, Mask, Shape, Time, Track},
    error, Result,
};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const FEATURE_IDENTITIES: &str = "mask-identities.v1";
pub const FEATURE_ANIMATED: &str = "animated-masks.v1";

pub fn property(id: &str, leaf: &str) -> String {
    format!("mask/{id}/{leaf}")
}

/// Parse only canonical mask track properties with a valid document ID and leaf.
pub fn address(property: &str) -> Option<(&str, &str)> {
    let rest = property.strip_prefix("mask/")?;
    let (id, leaf) = rest.split_once('/')?;
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        || leaf.contains('/')
        || !["opacity", "feather", "expansion", "path"].contains(&leaf)
    {
        return None;
    }
    Some((id, leaf))
}

pub fn property_label(layer: &Layer, property: &str) -> String {
    let Some((id, leaf)) = address(property) else {
        return property.to_owned();
    };
    let Some((index, mask)) = layer
        .masks
        .iter()
        .enumerate()
        .find(|(_, mask)| mask.id.as_deref() == Some(id))
    else {
        return property.to_owned();
    };
    let leaf = match leaf {
        "opacity" => "Opacity",
        "feather" => "Feather",
        "expansion" => "Expansion",
        "path" => "Path",
        _ => unreachable!(),
    };
    format!("{} · {leaf}", display_name(mask, index))
}

pub fn display_name(mask: &Mask, index: usize) -> String {
    mask.name
        .as_ref()
        .filter(|name| !name.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| format!("Mask {}", index + 1))
}

fn validate_name(name: &str) -> Result<()> {
    if name.len() > 128 || name.chars().any(char::is_control) {
        return Err(error(
            "INVALID_VALUE",
            "mask.name",
            "mask names must be at most 128 UTF-8 bytes and contain no control characters",
        ));
    }
    Ok(())
}

static MASK_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

fn fresh_id(layer: &Layer) -> String {
    loop {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let counter = MASK_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("mask-{nanos:x}-{:x}-{counter:x}", std::process::id());
        if layer
            .masks
            .iter()
            .all(|mask| mask.id.as_deref() != Some(&id))
        {
            return id;
        }
    }
}

/// Assign stable IDs and persistent defaults without changing already authored values.
pub fn ensure_all_ids(layer: &mut Layer) -> Result<bool> {
    let mut changed = false;
    for index in 0..layer.masks.len() {
        if layer.masks[index].id.is_none() {
            let id = fresh_id(layer);
            layer.masks[index].id = Some(id);
            changed = true;
        }
        if layer.masks[index].name.is_none() {
            layer.masks[index].name = Some(format!("Mask {}", index + 1));
            changed = true;
        }
    }
    Ok(changed)
}

/// An empty trimmed name explicitly restores the positional fallback label.
pub fn rename(layer: &mut Layer, index: usize, name: &str) -> Result<()> {
    if index >= layer.masks.len() {
        return Err(error("MISSING_OBJECT", "mask", "mask not found"));
    }
    let name = name.trim();
    validate_name(name)?;
    ensure_all_ids(layer)?;
    layer.masks[index].name = Some(if name.is_empty() {
        format!("Mask {}", index + 1)
    } else {
        name.to_owned()
    });
    Ok(())
}

/// Duplicate a mask, preserving its animation while assigning a fresh local ID.
pub fn duplicate(layer: &mut Layer, index: usize) -> Result<usize> {
    if index >= layer.masks.len() {
        return Err(error("MISSING_OBJECT", "mask", "mask not found"));
    }
    if layer.masks.len() >= 32 {
        return Err(error("LIMIT_EXCEEDED", "masks", "mask limit is 32"));
    }
    ensure_all_ids(layer)?;
    let source = layer.masks[index].clone();
    let old_id = source.id.clone().unwrap();
    let new_id = fresh_id(layer);
    let base_name = display_name(&source, index);
    let mut copy = source;
    copy.id = Some(new_id.clone());
    let suffix = " copy";
    let max_base = 128usize.saturating_sub(suffix.len());
    let mut end = base_name.len().min(max_base);
    while !base_name.is_char_boundary(end) {
        end -= 1;
    }
    copy.name = Some(format!("{}{}", &base_name[..end], suffix));
    let insert_at = index + 1;
    layer.masks.insert(insert_at, copy);
    let mut tracks = Vec::new();
    for track in &layer.tracks {
        if let Some((id, _)) = address(&track.property) {
            if id == old_id {
                let mut cloned = track.clone();
                let (_, leaf) = address(&cloned.property).unwrap();
                cloned.property = property(&new_id, leaf);
                tracks.push(cloned);
            }
        }
    }
    layer.tracks.extend(tracks);
    Ok(insert_at)
}

/// Delete the mask and only the tracks addressed to its stable identity.
pub fn remove(layer: &mut Layer, index: usize) -> Result<Mask> {
    let mask = layer
        .masks
        .get(index)
        .cloned()
        .ok_or_else(|| error("MISSING_OBJECT", "mask", "mask not found"))?;
    if let Some(id) = mask.id.as_deref() {
        layer
            .tracks
            .retain(|track| address(&track.property).is_none_or(|(other, _)| other != id));
    }
    Ok(layer.masks.remove(index))
}

pub fn path_value(shape: &Shape) -> Result<Value> {
    if shape.kind != "bezier"
        || shape.points.len() < 6
        || shape.points.len() > 768
        || !shape.points.len().is_multiple_of(3)
    {
        return Err(error(
            "INVALID_VALUE",
            "mask.path",
            "path animation requires a valid Bezier shape",
        ));
    }
    if shape
        .points
        .iter()
        .flatten()
        .any(|v| !v.is_finite() || v.abs() > 1e6)
    {
        return Err(error(
            "INVALID_VALUE",
            "mask.path",
            "path coordinates must be finite and bounded",
        ));
    }
    Ok(Value::Array(
        shape
            .points
            .iter()
            .flat_map(|point| point.iter().copied())
            .map(Value::from)
            .collect(),
    ))
}

pub fn path_shape(base: &Shape, value: &Value) -> Result<Shape> {
    let values = value.as_array().ok_or_else(|| {
        error(
            "INVALID_VALUE",
            "mask.path",
            "expected flattened numeric path",
        )
    })?;
    if base.kind != "bezier"
        || values.len() != base.points.len() * 2
        || !values.len().is_multiple_of(2)
    {
        return Err(error(
            "INVALID_VALUE",
            "mask.path",
            "animated path must preserve Bezier topology",
        ));
    }
    let mut points = Vec::with_capacity(base.points.len());
    for pair in values.chunks_exact(2) {
        let x = pair[0].as_f64().unwrap_or(f64::NAN);
        let y = pair[1].as_f64().unwrap_or(f64::NAN);
        if !x.is_finite() || !y.is_finite() || x.abs() > 1e6 || y.abs() > 1e6 {
            return Err(error(
                "INVALID_VALUE",
                "mask.path",
                "path coordinates must be finite and bounded",
            ));
        }
        points.push([x, y]);
    }
    Ok(Shape {
        kind: "bezier".into(),
        points,
    })
}

fn set_scalar(mask: &mut Mask, leaf: &str, value: f64) {
    match leaf {
        "opacity" => mask.opacity = value,
        "feather" => mask.feather = value,
        "expansion" => mask.expansion = value,
        _ => unreachable!(),
    }
}

/// Evaluate all masks at time, applying the layer's render-time override consistently.
pub fn evaluated_masks(layer: &Layer, time: Time) -> Result<Vec<Mask>> {
    let time = layer.render_time.unwrap_or(time).validated()?;
    let mut masks = layer.masks.clone();
    for track in &layer.tracks {
        let Some((id, leaf)) = address(&track.property) else {
            continue;
        };
        let Some(mask) = masks.iter_mut().find(|mask| mask.id.as_deref() == Some(id)) else {
            return Err(error(
                "INVALID_REFERENCE",
                &track.property,
                "mask track target missing",
            ));
        };
        let value = crate::evaluate::sample(track, time)?;
        if leaf == "path" {
            mask.shape = path_shape(&mask.shape, &value)?;
        } else {
            set_scalar(
                mask,
                leaf,
                value.as_f64().ok_or_else(|| {
                    error("INVALID_VALUE", &track.property, "expected scalar key")
                })?,
            );
        }
    }
    Ok(masks)
}

pub fn set_base_property(layer: &mut Layer, id: &str, leaf: &str, value: &Value) -> Result<()> {
    let mask = layer
        .masks
        .iter_mut()
        .find(|mask| mask.id.as_deref() == Some(id))
        .ok_or_else(|| error("INVALID_REFERENCE", id, "mask target missing"))?;
    if leaf == "path" {
        mask.shape = path_shape(&mask.shape, value)?;
    } else {
        let value = value
            .as_f64()
            .ok_or_else(|| error("INVALID_VALUE", leaf, "expected scalar"))?;
        let bounds = match leaf {
            "opacity" => (0.0, 1.0),
            "feather" => (0.0, 500.0),
            "expansion" => (-500.0, 500.0),
            _ => return Err(error("UNSUPPORTED_PROPERTY", leaf, "unknown mask property")),
        };
        if !value.is_finite() || !(bounds.0..=bounds.1).contains(&value) {
            return Err(error(
                "INVALID_VALUE",
                leaf,
                "mask value is outside its property bounds",
            ));
        }
        set_scalar(mask, leaf, value);
    }
    Ok(())
}

pub fn validate_track(layer: &Layer, track: &Track) -> Result<()> {
    if layer.scene_3d {
        return Err(error(
            "UNSUPPORTED_FEATURE",
            &track.property,
            "animated masks are currently supported on 2D layers only",
        ));
    }
    let Some((id, leaf)) = address(&track.property) else {
        return Err(error(
            "UNSUPPORTED_PROPERTY",
            &track.property,
            "invalid mask property address",
        ));
    };
    let mask = layer
        .masks
        .iter()
        .find(|mask| mask.id.as_deref() == Some(id))
        .ok_or_else(|| {
            error(
                "INVALID_REFERENCE",
                &track.property,
                "mask track target missing",
            )
        })?;
    for key in &track.keys {
        if leaf == "path" {
            path_shape(&mask.shape, &key.value)?;
        } else {
            let value = key.value.as_f64().unwrap_or(f64::NAN);
            let range = match leaf {
                "opacity" => (0.0, 1.0),
                "feather" => (0.0, 500.0),
                "expansion" => (-500.0, 500.0),
                _ => unreachable!(),
            };
            if !value.is_finite() || !(range.0..=range.1).contains(&value) {
                return Err(error(
                    "INVALID_VALUE",
                    &track.property,
                    "mask key is outside property bounds",
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Key, Shape};

    fn mask() -> Mask {
        Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "bezier".into(),
                points: vec![[0., 0.], [0., 0.], [1., 0.], [1., 1.], [1., 1.], [0., 1.]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.,
            feather: 0.,
            expansion: 0.,
        }
    }

    fn layer() -> Layer {
        let mut layer = crate::editor::demo().composition().layers[0].clone();
        layer.masks = vec![mask()];
        layer
    }

    #[test]
    fn ensure_assigns_persistent_default_identity_and_label() {
        let mut layer = layer();
        assert!(ensure_all_ids(&mut layer).unwrap());
        let id = layer.masks[0].id.as_deref().unwrap();
        assert_eq!(display_name(&layer.masks[0], 0), "Mask 1");
        assert_eq!(address(&property(id, "feather")), Some((id, "feather")));
        assert!(!ensure_all_ids(&mut layer).unwrap());
    }

    #[test]
    fn absent_identity_fields_are_omitted_from_legacy_serialization() {
        let value = serde_json::to_value(mask()).unwrap();
        assert!(value.get("id").is_none());
        assert!(value.get("name").is_none());
    }

    #[test]
    fn new_mask_id_does_not_reuse_a_deleted_identity() {
        let mut layer = layer();
        ensure_all_ids(&mut layer).unwrap();
        let deleted_id = layer.masks[0].id.clone().unwrap();
        remove(&mut layer, 0).unwrap();
        layer.masks.push(mask());
        ensure_all_ids(&mut layer).unwrap();
        assert_ne!(layer.masks[0].id.as_deref(), Some(deleted_id.as_str()));
    }

    #[test]
    fn identity_name_and_tracks_round_trip() {
        let mut document = crate::editor::demo();
        let layer = &mut document.composition_mut().layers[0];
        layer.masks = vec![mask()];
        ensure_all_ids(layer).unwrap();
        let id = layer.masks[0].id.clone().unwrap();
        layer.masks[0].name = Some("Hero matte".into());
        layer.tracks.push(Track {
            property: property(&id, "opacity"),
            interpolation: "linear".into(),
            keys: vec![Key {
                time: Time { num: 0, den: 1 },
                value: serde_json::json!(0.6),
                tangents: None,
            }],
        });
        crate::editor::feature(&mut document, "shape-masks.v1");
        crate::editor::feature(&mut document, "bezier-paths.v1");
        crate::editor::feature(&mut document, FEATURE_IDENTITIES);
        crate::editor::feature(&mut document, FEATURE_ANIMATED);
        let serialized = document.serialize().unwrap();
        let reopened = crate::document::Document::parse(&serialized).unwrap();
        let original_layer = &document.composition().layers[0];
        let reopened_layer = &reopened.composition().layers[0];
        assert_eq!(reopened_layer.masks[0].id, original_layer.masks[0].id);
        assert_eq!(reopened_layer.masks[0].name, Some("Hero matte".into()));
        assert_eq!(reopened_layer.tracks, original_layer.tracks);
    }

    #[test]
    fn animated_masks_are_rejected_on_3d_layers() {
        let mut document = crate::editor::demo();
        let layer = &mut document.composition_mut().layers[0];
        layer.masks = vec![Mask {
            id: Some("mask-test".into()),
            name: Some("Mask 1".into()),
            shape: Shape {
                kind: "rectangle".into(),
                points: vec![[0., 0.], [10., 10.]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.,
            feather: 0.,
            expansion: 0.,
        }];
        layer.tracks.push(Track {
            property: property("mask-test", "opacity"),
            interpolation: "linear".into(),
            keys: vec![Key {
                time: Time { num: 0, den: 1 },
                value: serde_json::json!(0.5),
                tangents: None,
            }],
        });
        crate::editor::feature(&mut document, "shape-masks.v1");
        crate::editor::feature(&mut document, FEATURE_IDENTITIES);
        crate::editor::feature(&mut document, FEATURE_ANIMATED);
        let layer = &mut document.composition_mut().layers[0];
        layer.scene_3d = true;
        layer.object_transform = Some(Default::default());
        crate::editor::feature(&mut document, "scene-3d.v1");
        crate::editor::feature(&mut document, "object-transform-3d.v1");
        let error = document.validate().unwrap_err();
        assert_eq!(error.code, "UNSUPPORTED_FEATURE", "{error:?}");
    }

    #[test]
    fn duplicate_ids_and_invalid_scalar_ranges_are_rejected() {
        let mut document = crate::editor::demo();
        let mask_layer = &mut document.composition_mut().layers[0];
        mask_layer.masks = vec![mask(), mask()];
        ensure_all_ids(mask_layer).unwrap();
        mask_layer.masks[1].id = mask_layer.masks[0].id.clone();
        crate::editor::feature(&mut document, "shape-masks.v1");
        crate::editor::feature(&mut document, "bezier-paths.v1");
        crate::editor::feature(&mut document, FEATURE_IDENTITIES);
        assert_eq!(document.validate().unwrap_err().code, "INVALID_ID");

        let mut layer = layer();
        ensure_all_ids(&mut layer).unwrap();
        let id = layer.masks[0].id.clone().unwrap();
        let invalid = Track {
            property: property(&id, "opacity"),
            interpolation: "linear".into(),
            keys: vec![Key {
                time: Time { num: 0, den: 1 },
                value: serde_json::json!(1.5),
                tangents: None,
            }],
        };
        assert!(validate_track(&layer, &invalid).is_err());
    }

    #[test]
    fn mask_track_times_and_global_key_budget_are_validated() {
        let mut document = crate::editor::demo();
        let layer = &mut document.composition_mut().layers[0];
        layer.masks = vec![mask()];
        ensure_all_ids(layer).unwrap();
        let id = layer.masks[0].id.clone().unwrap();
        layer.tracks.push(Track {
            property: property(&id, "opacity"),
            interpolation: "linear".into(),
            keys: vec![Key {
                time: Time {
                    num: 1_000_000,
                    den: 1,
                },
                value: serde_json::json!(0.5),
                tangents: None,
            }],
        });
        crate::editor::feature(&mut document, "shape-masks.v1");
        crate::editor::feature(&mut document, "bezier-paths.v1");
        crate::editor::feature(&mut document, FEATURE_IDENTITIES);
        crate::editor::feature(&mut document, FEATURE_ANIMATED);
        assert_eq!(document.validate().unwrap_err().code, "INVALID_TIME");

        let layer = &mut document.composition_mut().layers[0];
        layer.tracks[0].keys = (0..=crate::document::MAX_KEYS)
            .map(|i| Key {
                time: Time {
                    num: i as i64,
                    den: 20_000,
                },
                value: serde_json::json!(0.5),
                tangents: None,
            })
            .collect();
        assert_eq!(document.validate().unwrap_err().code, "LIMIT_EXCEEDED");
    }

    #[test]
    fn topology_and_missing_targets_are_rejected() {
        let mut layer = layer();
        ensure_all_ids(&mut layer).unwrap();
        let id = layer.masks[0].id.clone().unwrap();
        let mut track = Track {
            property: property(&id, "path"),
            interpolation: "linear".into(),
            keys: vec![Key {
                time: Time { num: 0, den: 1 },
                value: serde_json::json!([0., 0., 0., 0., 1., 0., 1., 1., 1., 1., 0., 1., 0., 1.]),
                tangents: None,
            }],
        };
        assert!(validate_track(&layer, &track).is_err());
        track.property = property("missing-mask", "opacity");
        track.keys[0].value = serde_json::json!(0.5);
        assert!(validate_track(&layer, &track).is_err());
    }

    #[test]
    fn mask_tracks_require_identity_and_animation_features() {
        let mut document = crate::editor::demo();
        let layer = &mut document.composition_mut().layers[0];
        layer.masks = vec![mask()];
        ensure_all_ids(layer).unwrap();
        let id = layer.masks[0].id.clone().unwrap();
        layer.tracks.push(Track {
            property: property(&id, "opacity"),
            interpolation: "linear".into(),
            keys: vec![Key {
                time: Time { num: 0, den: 1 },
                value: serde_json::json!(0.5),
                tangents: None,
            }],
        });
        crate::editor::feature(&mut document, "shape-masks.v1");
        crate::editor::feature(&mut document, "bezier-paths.v1");
        crate::editor::feature(&mut document, FEATURE_IDENTITIES);
        crate::editor::feature(&mut document, FEATURE_ANIMATED);
        document.validate().unwrap();
        document
            .required_features
            .retain(|feature| feature != FEATURE_ANIMATED);
        assert_eq!(document.validate().unwrap_err().code, "MISSING_FEATURE");
    }

    #[test]
    fn duplicate_copies_animation_to_fresh_local_identity() {
        let mut layer = layer();
        ensure_all_ids(&mut layer).unwrap();
        let source_id = layer.masks[0].id.clone().unwrap();
        layer.tracks.push(Track {
            property: property(&source_id, "opacity"),
            interpolation: "linear".into(),
            keys: vec![Key {
                time: Time { num: 0, den: 1 },
                value: serde_json::json!(0.5),
                tangents: None,
            }],
        });
        let inserted = duplicate(&mut layer, 0).unwrap();
        let copy_id = layer.masks[inserted].id.clone().unwrap();
        assert_ne!(source_id, copy_id);
        assert_eq!(
            display_name(&layer.masks[inserted], inserted),
            "Mask 1 copy"
        );
        assert!(layer
            .tracks
            .iter()
            .any(|track| track.property == property(&copy_id, "opacity")));
    }
}
