//! Shared authoring helpers used by the desktop and script protocol.
use crate::{
    document::{Document, Key, Layer, Time, Track},
    session::Command,
};
pub fn demo() -> Document {
    Document::parse(include_bytes!("../examples/editor-demo.json")).unwrap()
}
pub fn property(
    layer: &Layer,
    property: &str,
    value: serde_json::Value,
    time: Time,
    force_key: bool,
) -> Command {
    if force_key || layer.tracks.iter().any(|t| t.property == property) {
        let mut track = layer
            .tracks
            .iter()
            .find(|t| t.property == property)
            .cloned()
            .unwrap_or(Track {
                property: property.into(),
                interpolation: "linear".into(),
                keys: vec![],
            });
        let tangents = track
            .keys
            .iter()
            .find(|k| k.time.compare(time).is_eq())
            .and_then(|k| k.tangents);
        track
            .keys
            .retain(|k| k.time.compare(time) != std::cmp::Ordering::Equal);
        track.keys.push(Key {
            time,
            value,
            tangents,
        });
        track.keys.sort_by(|a, b| a.time.compare(b.time));
        Command::Track {
            layer: layer.id.clone(),
            value: track,
        }
    } else if property == "position" {
        Command::Position {
            layer: layer.id.clone(),
            value: serde_json::from_value(value).unwrap(),
        }
    } else {
        Command::Property {
            layer: layer.id.clone(),
            property: property.into(),
            value,
        }
    }
}

/// The desktop accepts a deliberately bounded timeline; the core retains broader rationals.
pub fn timeline_frames(doc: &Document) -> crate::Result<i64> {
    let frames = crate::evaluate::frame_count(doc.composition())?;
    if frames > 216_000
        || doc.composition().fps.seconds() > 240.
        || doc.composition().fps.seconds() < 1.
        || doc.composition().duration.seconds() > 3600.
    {
        return Err(crate::error(
            "LIMIT_EXCEEDED",
            "timeline",
            "desktop supports 1..240 fps, at most one hour and 216,000 frames",
        ));
    }
    crate::evaluate::frame_time(doc.composition(), frames - 1)?;
    Ok(frames)
}
pub fn blank() -> Document {
    let mut d = demo();
    let c = d.composition_mut();
    c.name = "Untitled composition".into();
    c.layers.retain(|l| l.id != "solid-red");
    c.layer_order.retain(|id| id != "solid-red");
    d
}
pub fn unique_layer_id(doc: &Document) -> String {
    for n in 1_u64.. {
        let id = format!("solid-{n}");
        if doc.assets.iter().all(|a| a.id != id)
            && id != doc.document_id
            && doc
                .compositions
                .iter()
                .all(|c| c.id != id && c.layers.iter().all(|l| l.id != id))
        {
            return id;
        }
    }
    unreachable!()
}
pub fn duplicate(doc: &Document, layer: &str) -> crate::Result<(String, Vec<Command>)> {
    let c = doc.composition();
    let mut l = c
        .layers
        .iter()
        .find(|l| l.id == layer)
        .cloned()
        .ok_or_else(|| crate::error("MISSING_OBJECT", layer, "layer not found"))?;
    l.id = unique_layer_id(doc);
    l.name = format!("{} copy", l.name);
    let id = l.id.clone();
    let mut order = c.layer_order.clone();
    let index = order.iter().position(|s| s == layer).unwrap();
    order.insert(index + 1, id.clone());
    if let Some(link) = crate::parenting::link(doc, layer) {
        let mut document = doc.clone();
        document.composition_mut().layers.push(l);
        document.composition_mut().layer_order = order;
        document.extensions.get_mut(crate::parenting::EXT).unwrap()[&id] =
            serde_json::to_value(link).unwrap();
        document.validate()?;
        return Ok((id, vec![Command::ReplaceDocument { document }]));
    }
    Ok((
        id,
        vec![
            Command::AddSolid { value: Box::new(l) },
            Command::LayerOrder { value: order },
        ],
    ))
}
pub fn reorder(doc: &Document, layer: &str, forward: bool) -> crate::Result<Command> {
    let mut order = doc.composition().layer_order.clone();
    let index = order
        .iter()
        .position(|s| s == layer)
        .ok_or_else(|| crate::error("MISSING_OBJECT", layer, "layer not found"))?;
    let next = if forward {
        (index + 1).min(order.len() - 1)
    } else {
        index.saturating_sub(1)
    };
    order.swap(index, next);
    Ok(Command::LayerOrder { value: order })
}
pub fn interpolation(
    doc: &Document,
    layer: &str,
    property: &str,
    mode: &str,
) -> crate::Result<Command> {
    let mut next = doc.clone();
    let l = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == layer)
        .ok_or_else(|| crate::error("MISSING_OBJECT", layer, "layer not found"))?;
    let track = l
        .tracks
        .iter_mut()
        .find(|t| t.property == property)
        .ok_or_else(|| crate::error("MISSING_TRACK", property, "create a key first"))?;
    track.interpolation = mode.into();
    if mode == "weighted" {
        feature(&mut next, "weighted-tangents.v1");
    }
    if mode != "linear"
        && !next
            .required_features
            .iter()
            .any(|f| f == "eased-tracks.v1")
    {
        next.required_features.push("eased-tracks.v1".into());
    }
    next.validate()?;
    Ok(Command::ReplaceDocument { document: next })
}

pub fn rhythms() -> Document {
    Document::parse(include_bytes!("../examples/color-rhythms.json")).unwrap()
}

pub fn feature(doc: &mut Document, feature: &str) {
    if !doc.required_features.iter().any(|f| f == feature) {
        doc.required_features.push(feature.into());
    }
}
pub fn move_to_index(doc: &Document, id: &str, index: usize) -> crate::Result<Command> {
    let mut order = doc.composition().layer_order.clone();
    let old = order
        .iter()
        .position(|x| x == id)
        .ok_or_else(|| crate::error("MISSING_OBJECT", id, "layer missing"))?;
    let count = order.len();
    order.remove(old);
    order.insert(count - index.clamp(1, count), id.into());
    Ok(Command::LayerOrder { value: order })
}
pub fn instance(doc: &Document, source: &str) -> crate::Result<(String, Command)> {
    let mut next = doc.clone();
    let (name, size, color) = if let Some(item) = doc.assets.iter().find(|a| a.id == source) {
        (item.name.clone(), item.size, item.color_linear)
    } else if let Some(c) = doc.compositions.iter().find(|c| c.id == source) {
        (c.name.clone(), [c.width as f64, c.height as f64], [1.; 4])
    } else {
        return Err(crate::error("MISSING_OBJECT", source, "source not found"));
    };
    let id = unique_layer_id(&next);
    let c = next.composition_mut();
    c.layers.push(Layer {
        camera: None,
        matte: None,
        timing: None,
        object_transform: None,
        shape: doc
            .assets
            .iter()
            .find(|a| a.id == source)
            .and_then(|a| a.shape.clone()),
        masks: vec![],
        scene_3d: false,
        id: id.clone(),
        kind: "solid".into(),
        name,
        size,
        color_linear: color,
        source: Some(source.into()),
        transform: Default::default(),
        effects: vec![],
        position: [
            (c.width as f64 - size[0]) / 2.,
            (c.height as f64 - size[1]) / 2.,
        ],
        opacity: 1.,
        visible: true,
        blend: "normal".into(),
        tracks: vec![],
    });
    c.layer_order.push(id.clone());
    feature(&mut next, "project-items.v1");
    if doc
        .assets
        .iter()
        .any(|a| a.id == source && a.shape.is_some())
    {
        feature(&mut next, "shape-masks.v1");
    }
    if doc.compositions.iter().any(|c| c.id == source) {
        feature(&mut next, "composition-instances.v1");
    }
    next.validate()?;
    Ok((id, Command::ReplaceDocument { document: next }))
}

/// Add/remove a property's key at exactly this time. Removing its last key retains
/// the sampled value as the base, so the layer does not jump to an old default.
pub fn toggle_key(layer: &Layer, property_name: &str, time: Time) -> crate::Result<Vec<Command>> {
    let value = crate::evaluate::value(layer, property_name, time)?;
    if let Some(track) = layer.tracks.iter().find(|t| t.property == property_name) {
        if track.keys.iter().any(|k| k.time.compare(time).is_eq()) {
            let mut next = track.clone();
            next.keys.retain(|k| !k.time.compare(time).is_eq());
            return Ok(if next.keys.is_empty() {
                vec![
                    Command::RemoveTrack {
                        layer: layer.id.clone(),
                        property: property_name.into(),
                    },
                    Command::Property {
                        layer: layer.id.clone(),
                        property: property_name.into(),
                        value,
                    },
                ]
            } else {
                vec![Command::Track {
                    layer: layer.id.clone(),
                    value: next,
                }]
            });
        }
    }
    Ok(vec![property(layer, property_name, value, time, true)])
}

/// Layer colors are persistent editor metadata, not rendered source colors.
pub fn label_index(doc: &Document, layer: &str) -> usize {
    doc.extensions
        .get("org.aetherflow.layer-labels")
        .and_then(|v| v.get(layer))
        .and_then(|v| v.as_u64())
        .filter(|n| *n < 8)
        .unwrap_or(0) as usize
}
pub fn set_label(doc: &Document, layer: &str, color: usize) -> crate::Result<Command> {
    if color >= 8
        || !doc
            .compositions
            .iter()
            .flat_map(|c| &c.layers)
            .any(|l| l.id == layer)
    {
        return Err(crate::error(
            "INVALID_VALUE",
            "label",
            "expected an existing layer and a palette color",
        ));
    }
    let mut next = doc.clone();
    let labels = next
        .extensions
        .entry("org.aetherflow.layer-labels".into())
        .or_insert_with(|| serde_json::json!({}));
    let labels = labels.as_object_mut().ok_or_else(|| {
        crate::error(
            "INVALID_VALUE",
            "extensions",
            "layer labels must be an object",
        )
    })?;
    labels.insert(layer.into(), serde_json::json!(color));
    next.validate()?;
    Ok(Command::ReplaceDocument { document: next })
}

/// Insert into a front-to-back gap: 0 is above the first layer, len below last.
pub fn drop_layer(doc: &Document, layer: &str, gap: usize) -> crate::Result<Command> {
    let c = doc.composition();
    let source = c
        .layer_order
        .iter()
        .rev()
        .position(|id| id == layer)
        .ok_or_else(|| crate::error("MISSING_OBJECT", layer, "layer not found"))?;
    let gap = gap.min(c.layers.len());
    move_to_index(
        doc,
        layer,
        gap.saturating_sub(usize::from(source < gap)) + 1,
    )
}

pub fn clip_frames(doc: &Document, layer: &Layer) -> (f64, f64) {
    let fps = doc.composition().fps.seconds();
    layer.timing.as_ref().map_or(
        (
            0.,
            crate::evaluate::frame_count(doc.composition()).unwrap_or(1) as f64,
        ),
        |t| (t.in_point.seconds() * fps, t.out_point.seconds() * fps),
    )
}
pub fn set_clip(
    doc: &Document,
    id: &str,
    first: i64,
    last: i64,
    move_frames: i64,
) -> crate::Result<Command> {
    let c = doc.composition();
    let fps = c.fps;
    let begin = crate::evaluate::frame_time(c, first)?;
    let end = crate::evaluate::frame_time(c, last)?;
    let end = if end.compare(c.duration).is_gt() {
        c.duration
    } else {
        end
    };
    let delta = Time::wide(move_frames as i128 * fps.den as i128, fps.num as i128)?;
    let mut next = doc.clone();
    let layer = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .ok_or_else(|| crate::error("MISSING_OBJECT", id, "layer not found"))?;
    let start = layer
        .timing
        .as_ref()
        .map_or(Time::new(0, 1).unwrap(), |t| t.start);
    layer.timing = Some(crate::document::LayerTiming {
        start: crate::evaluate::add_time(start, delta)?,
        in_point: begin,
        out_point: end,
    });
    if move_frames != 0 {
        for track in &mut layer.tracks {
            for key in &mut track.keys {
                key.time = crate::evaluate::add_time(key.time, delta)?;
            }
        }
    }
    feature(&mut next, "layer-timing.v1");
    next.validate()?;
    Ok(Command::ReplaceDocument { document: next })
}
pub fn instance_at(doc: &Document, source: &str, frame: i64) -> crate::Result<(String, Command)> {
    let (id, Command::ReplaceDocument { mut document }) = instance(doc, source)? else {
        unreachable!()
    };
    let c = document.composition();
    let begin = crate::evaluate::frame_time(c, frame)?;
    let length = doc
        .compositions
        .iter()
        .find(|c| c.id == source)
        .map(|c| c.duration)
        .or_else(|| {
            doc.assets
                .iter()
                .find(|a| a.id == source)
                .and_then(|a| a.duration)
                .and_then(|d| Time::new((d * 1_000_000.).round() as i64, 1_000_000).ok())
        });
    let end = length
        .map(|d| crate::evaluate::add_time(begin, d))
        .transpose()?
        .filter(|t| t.compare(c.duration).is_lt())
        .unwrap_or(c.duration);
    document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .timing = Some(crate::document::LayerTiming {
        start: begin,
        in_point: begin,
        out_point: end,
    });
    if doc
        .assets
        .iter()
        .any(|a| a.id == source && a.kind == "mesh")
    {
        document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .object_transform = Some(crate::document::ObjectTransform {
            rotation: [20., 35., 0.],
            ..Default::default()
        });
        document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .scene_3d = true;
        feature(&mut document, "scene-3d.v1");
        feature(&mut document, "object-transform-3d.v1");
    }
    feature(&mut document, "layer-timing.v1");
    document.validate()?;
    Ok((id, Command::ReplaceDocument { document }))
}
