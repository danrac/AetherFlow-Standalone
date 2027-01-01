use crate::{
    document::{opacity, position, Composition, Layer, Time, Track},
    error, Result,
};
use serde_json::Value;

/// Count samples in [0,duration) using exact rational arithmetic.
pub fn frame_count(c: &Composition) -> Result<i64> {
    let fps = c.fps.validated()?;
    let duration = c.duration.validated()?;
    if fps.num <= 0 || duration.num <= 0 {
        return Err(error(
            "INVALID_TIME",
            "composition",
            "positive rate and duration required",
        ));
    }
    let n = fps.num as i128 * duration.num as i128;
    let d = fps.den as i128 * duration.den as i128;
    i64::try_from((n + d - 1) / d).map_err(|_| {
        error(
            "LIMIT_EXCEEDED",
            "frames",
            "frame count exceeds supported range",
        )
    })
}
pub fn frame_time(c: &Composition, frame: i64) -> Result<Time> {
    let fps = c.fps.validated()?;
    if frame < 0 || fps.num <= 0 {
        return Err(error(
            "INVALID_TIME",
            "frame",
            "nonnegative frame and positive rate required",
        ));
    }
    Time::wide(frame as i128 * fps.den as i128, fps.num as i128)
}
/// Invert the monotonic cubic time coordinate, then evaluate value progress.
pub fn weighted_progress(time: f64, outgoing: [f64; 2], incoming: [f64; 2]) -> f64 {
    let cubic = |u: f64, a: f64, b: f64| {
        3. * (1. - u).powi(2) * u * a + 3. * (1. - u) * u * u * b + u * u * u
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..48 {
        let mid = (low + high) / 2.;
        if cubic(mid, outgoing[0], 1. - incoming[0]) < time {
            low = mid;
        } else {
            high = mid;
        }
    }
    cubic((low + high) / 2., outgoing[1], 1. - incoming[1])
}
/// A single source of truth for the evaluator and graph editor. Hold belongs
/// to the left/outgoing key and overrides its segment until the right key.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SegmentInterpolation {
    Linear, Smooth, Hold, Weighted { outgoing: [f64; 2], incoming: [f64; 2] },
}
use crate::document::{Key, TemporalMode};

pub fn side_mode(interpolation: &str, key: &Key, incoming: bool) -> Option<TemporalMode> {
    let handles = key.tangents.unwrap_or_default();
    let explicit = if incoming { handles.incoming_mode } else { handles.outgoing_mode };
    explicit.or_else(|| match interpolation {
        "linear" => Some(TemporalMode::Linear),
        "hold" if !incoming => Some(TemporalMode::Hold),
        "hold" => Some(TemporalMode::Linear),
        "smooth" | "weighted" => Some(TemporalMode::Bezier),
        _ => None,
    })
}
pub fn side_weights(interpolation: &str, key: &Key, incoming: bool) -> Option<[f64; 2]> {
    let handles = key.tangents.unwrap_or_default();
    let explicit = if incoming { handles.incoming_mode } else { handles.outgoing_mode };
    match side_mode(interpolation, key, incoming)? {
        TemporalMode::Linear => Some([1./3., 1./3.]),
        TemporalMode::Hold => None,
        TemporalMode::Bezier if interpolation == "smooth" && explicit.is_none() => Some([1./3., 0.]),
        TemporalMode::Bezier => Some(if incoming { handles.incoming } else { handles.outgoing }),
    }
}
pub fn segment_interpolation(interpolation: &str, a: &Key, b: &Key) -> Option<SegmentInterpolation> {
    let ah = a.tangents.unwrap_or_default();
    let bh = b.tangents.unwrap_or_default();
    // Preserve the exact legacy fast paths and smoothstep evaluation, including
    // unused tangent weights stored on a non-weighted track.
    if ah.outgoing_mode.is_none() && bh.incoming_mode.is_none() {
        return Some(match interpolation {
            "linear" => SegmentInterpolation::Linear,
            "smooth" => SegmentInterpolation::Smooth,
            "hold" => SegmentInterpolation::Hold,
            "weighted" => SegmentInterpolation::Weighted { outgoing: ah.outgoing, incoming: bh.incoming },
            _ => return None,
        });
    }
    let out = side_mode(interpolation, a, false)?;
    if out == TemporalMode::Hold { return Some(SegmentInterpolation::Hold); }
    let in_mode = side_mode(interpolation, b, true)?;
    if out == TemporalMode::Linear && in_mode == TemporalMode::Linear {
        return Some(SegmentInterpolation::Linear);
    }
    Some(SegmentInterpolation::Weighted {
        outgoing: side_weights(interpolation, a, false)?,
        incoming: side_weights(interpolation, b, true)?,
    })
}
pub fn sample(track: &Track, t: Time) -> Result<Value> {
    let first = track
        .keys
        .first()
        .ok_or_else(|| error("INVALID_TRACK", "keys", "empty track"))?;
    if !t.compare(first.time).is_gt() {
        return Ok(first.value.clone());
    }
    if track.property==crate::text_animation::PROPERTY {
        if track.interpolation!="hold" || track.keys.iter().any(|k|k.tangents.is_some()){
            return Err(error("INVALID_TRACK", &track.property, "Source Text requires Hold"));
        }
        return Ok(track.keys.iter().rev().find(|key|!key.time.compare(t).is_gt()).unwrap_or(first).value.clone());
    }
    for pair in track.keys.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if !t.compare(b.time).is_gt() {
            if t.compare(b.time).is_eq() {
                return Ok(b.value.clone());
            }
            // Difference products are exact before conversion; avoids catastrophic
            // cancellation from subtracting two large floating point timestamps.
            let dt = t.num as i128 * a.time.den as i128 - a.time.num as i128 * t.den as i128;
            let span =
                b.time.num as i128 * a.time.den as i128 - a.time.num as i128 * b.time.den as i128;
            let u = (dt as f64 / span as f64) * (b.time.den as f64 / t.den as f64);
            let u = match segment_interpolation(&track.interpolation, a, b)
                .ok_or_else(|| error("UNSUPPORTED_FEATURE", "interpolation", "unknown interpolation"))? {
                SegmentInterpolation::Linear => u,
                SegmentInterpolation::Smooth => u * u * (3. - 2. * u),
                SegmentInterpolation::Hold => 0.,
                SegmentInterpolation::Weighted { outgoing, incoming } => weighted_progress(u, outgoing, incoming),
            };
            if crate::mask_animation::address(&track.property)
                .is_some_and(|(_, leaf)| leaf == "path")
            {
                let av = a.value.as_array().ok_or_else(|| {
                    error("INVALID_VALUE", "mask.path", "expected flattened path")
                })?;
                let bv = b.value.as_array().ok_or_else(|| {
                    error("INVALID_VALUE", "mask.path", "expected flattened path")
                })?;
                if av.len() != bv.len()
                    || av.len() < 12
                    || av.len() > 1536
                    || !av.len().is_multiple_of(2)
                {
                    return Err(error(
                        "INVALID_TRACK",
                        "mask.path",
                        "path key topology must match",
                    ));
                }
                let values = av
                    .iter()
                    .zip(bv)
                    .map(|(a, b)| {
                        let a = a.as_f64().ok_or_else(|| {
                            error(
                                "INVALID_VALUE",
                                "mask.path",
                                "expected numeric path coordinate",
                            )
                        })?;
                        let b = b.as_f64().ok_or_else(|| {
                            error(
                                "INVALID_VALUE",
                                "mask.path",
                                "expected numeric path coordinate",
                            )
                        })?;
                        if !a.is_finite() || !b.is_finite() || a.abs() > 1e6 || b.abs() > 1e6 {
                            return Err(error(
                                "INVALID_VALUE",
                                "mask.path",
                                "path coordinate is nonfinite or out of bounds",
                            ));
                        }
                        let value = a + (b - a) * u;
                        if !value.is_finite() || value.abs() > 1e6 {
                            return Err(error(
                                "INVALID_VALUE",
                                "mask.path",
                                "interpolated path coordinate is out of bounds",
                            ));
                        }
                        Ok(Value::from(value))
                    })
                    .collect::<Result<Vec<_>>>()?;
                return Ok(Value::Array(values));
            }
            if ["position", "anchor", "scale"].contains(&track.property.as_str()) {
                if track.property=="position" {
                    if let Some(path)=crate::spatial_path::sample(a,b,u)? {return Ok(serde_json::json!(path));}
                }
                let (av, bv) = (position(&a.value)?, position(&b.value)?);
                return Ok(serde_json::json!([
                    av[0] + (bv[0] - av[0]) * u,
                    av[1] + (bv[1] - av[1]) * u
                ]));
            }
            let (av, bv) = (a.value.as_f64().unwrap(), b.value.as_f64().unwrap());
            return Ok(serde_json::json!(av + (bv - av) * u));
        }
    }
    Ok(track.keys.last().unwrap().value.clone())
}
/// Call with a layer from an already validated document. Time is revalidated.
pub fn layer_values(layer: &Layer, time: Time) -> Result<([f64; 2], f64)> {
    let time = layer.render_time.unwrap_or(time);
    let t = time.validated()?;
    let (mut p, mut o) = (layer.position, layer.opacity);
    for track in &layer.tracks {
        let value = sample(track, t)?;
        if track.property == "position" {
            p = position(&value)?;
        } else if track.property == "opacity" {
            o = opacity(&value)?;
        }
    }
    for (axis, name) in ["positionX", "positionY"].iter().enumerate() {
        if let Some(track) = layer.tracks.iter().find(|t| t.property == *name) {
            p[axis] = sample(track, t)?.as_f64().unwrap();
        }
    }
    p[0] = crate::expressions::value(layer, "positionX", t, p[0]);
    p[1] = crate::expressions::value(layer, "positionY", t, p[1]);
    o = crate::expressions::value(layer, "opacity", t, o);
    if !layer.scene_3d {
        for i in 0..2 {p[i]=crate::animation_nodes::channel(layer,crate::animation_nodes::Target::Position,i,t.seconds(),p[i],false);}
    }
    o=crate::animation_nodes::channel(layer,crate::animation_nodes::Target::Opacity,0,t.seconds(),o,layer.scene_3d);
    Ok((p, o))
}

pub fn transform(layer: &Layer, time: Time) -> Result<crate::document::Transform> {
    let time = layer.render_time.unwrap_or(time);
    let mut result = layer.transform.clone();
    for track in &layer.tracks {
        match track.property.as_str() {
            "rotation" => result.rotation = sample(track, time)?.as_f64().unwrap(),
            "scale" => result.scale = position(&sample(track, time)?)?,
            "anchor" => result.anchor = position(&sample(track, time)?)?,
            _ => (),
        }
    }
    for (axis, name) in ["scaleX", "scaleY"].iter().enumerate() {
        if let Some(track) = layer.tracks.iter().find(|t| t.property == *name) {
            result.scale[axis] = sample(track, time)?.as_f64().unwrap();
        }
    }
    result.rotation = crate::expressions::value(layer, "rotation", time, result.rotation);
    result.scale[0] = crate::expressions::value(layer, "scaleX", time, result.scale[0]);
    result.scale[1] = crate::expressions::value(layer, "scaleY", time, result.scale[1]);
    if !layer.scene_3d {
        result.rotation=crate::animation_nodes::channel(layer,crate::animation_nodes::Target::Rotation,2,time.seconds(),result.rotation,false);
        for i in 0..2 {result.scale[i]=crate::animation_nodes::channel(layer,crate::animation_nodes::Target::Scale,i,time.seconds(),result.scale[i],false);}
    }
    Ok(result)
}
pub fn value(layer: &Layer, property: &str, time: Time) -> Result<Value> {
    let time = layer.render_time.unwrap_or(time);
    if property=="lightAreaHeight" && layer.light.as_ref().is_some_and(|l|l.kind==crate::scene_lights::Kind::Area&&!l.area_shape.is_rectangle()){
        return value(layer,"lightAreaWidth",time);
    }
    if let Some((id, leaf)) = crate::mask_animation::address(property) {
        let mask = layer
            .masks
            .iter()
            .find(|mask| mask.id.as_deref() == Some(id))
            .ok_or_else(|| error("MISSING_OBJECT", id, "Mask missing"))?;
        if let Some(track) = layer.tracks.iter().find(|track| track.property == property) {
            return sample(track, time);
        }
        return match leaf {
            "opacity" => Ok(serde_json::json!(mask.opacity)),
            "feather" => Ok(serde_json::json!(mask.feather)),
            "featherY" => Ok(serde_json::json!(mask.feather_y.unwrap_or(mask.feather))),
            "expansion" => Ok(serde_json::json!(mask.expansion)),
            "path" => crate::mask_animation::path_value(&mask.shape),
            _ => unreachable!("mask address parser only returns supported leaves"),
        };
    }
    if let Some((id, p)) = crate::modifiers::address(property) {
        if let Some(t) = layer.tracks.iter().find(|t| t.property == property) {
            return sample(t, time);
        }
        let m = layer
            .modifiers
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| crate::error("MISSING_OBJECT", id, "Modifier missing"))?;
        return Ok(serde_json::json!(m.value(p, time)?));
    }
    if property == crate::footage_time::PROPERTY {
        return Ok(serde_json::json!(source_time(layer,time)?.seconds()));
    }
    if property == "opacity" {
        return Ok(serde_json::json!(layer_values(layer, time)?.1));
    }
    if property == "rotation" {
        return Ok(serde_json::json!(transform(layer, time)?.rotation));
    }
    if property == "position" {
        return Ok(serde_json::json!(layer_values(layer, time)?.0));
    }
    if property == "scale" {
        return Ok(serde_json::json!(transform(layer, time)?.scale));
    }
    if let Some(style) = path_style(layer, time)? {
        let value = match property {
            "pathTrimStart" => Some(style.trim_start),
            "pathTrimEnd" => Some(style.trim_end),
            "pathTrimOffset" => Some(style.trim_offset),
            "pathTaperStartLength" => Some(style.taper_start_length),
            "pathTaperEndLength" => Some(style.taper_end_length),
            "pathStartTipWidth" => Some(style.start_tip_width),
            "pathEndTipWidth" => Some(style.end_tip_width),
            _ => None,
        };
        if let Some(value) = value {
            return Ok(serde_json::json!(value));
        }
    }
    if let Some((base, axis)) = crate::channels::axis(property) {
        return Ok(value(layer, base, time)?[axis].clone());
    }
    if let Some((group, axis)) = crate::document::object_property(property) {
        let tr=object_transform(layer,time)?.unwrap_or_default();
        return Ok(serde_json::json!([tr.position,tr.rotation,tr.scale][group][axis]));
    }
    if let Some(track) = layer.tracks.iter().find(|t| t.property == property) {
        return sample(track, time);
    }
    if let Some(v)=layer.camera.as_ref().and_then(|c|c.depth_of_field).and_then(|lens|lens.base(property)){return Ok(serde_json::json!(v));}
    if let Some(i) = crate::scene_lights::property(property) {
        if let Some(light) = &layer.light {
            return Ok(serde_json::json!(crate::scene_lights::base(light, i)));
        }
    }
    Ok(match property {
        "position" => serde_json::json!(layer.position),
        "opacity" => serde_json::json!(layer.opacity),
        "rotation" => serde_json::json!(layer.transform.rotation),
        "scale" => serde_json::json!(layer.transform.scale),
        "anchor" => serde_json::json!(layer.transform.anchor),
        _ => return Err(error("UNSUPPORTED_PROPERTY", property, "unknown property")),
    })
}

/// Return per-instance path appearance with animated trim and taper values evaluated.
pub fn path_style(layer: &Layer, time: Time) -> Result<Option<crate::document::PathStyleV1>> {
    let Some(mut style) = layer.path_style.clone() else {
        return Ok(None);
    };
    let time = layer.render_time.unwrap_or(time);
    for (property, value) in [
        ("pathTrimStart", &mut style.trim_start),
        ("pathTrimEnd", &mut style.trim_end),
        ("pathTrimOffset", &mut style.trim_offset),
        ("pathTaperStartLength", &mut style.taper_start_length),
        ("pathTaperEndLength", &mut style.taper_end_length),
        ("pathStartTipWidth", &mut style.start_tip_width),
        ("pathEndTipWidth", &mut style.end_tip_width),
    ] {
        if let Some(track) = layer.tracks.iter().find(|track| track.property == property) {
            *value = sample(track, time)?.as_f64().ok_or_else(|| {
                error(
                    "INVALID_TRACK",
                    property,
                    "path appearance key must be numeric",
                )
            })?;
        }
    }
    Ok(Some(style))
}
/// Anchor maps to position. Positive rotation is clockwise in the downward-Y canvas.
pub fn local(point: [f64; 2], position: [f64; 2], tr: &crate::document::Transform) -> [f64; 2] {
    let dx = point[0] - position[0];
    let dy = point[1] - position[1];
    if tr.is_default() {
        return [dx, dy];
    }
    let (sin, cos) = tr.rotation.to_radians().sin_cos();
    [
        (cos * dx + sin * dy) / tr.scale[0] + tr.anchor[0],
        (-sin * dx + cos * dy) / tr.scale[1] + tr.anchor[1],
    ]
}
pub fn world(point: [f64; 2], position: [f64; 2], tr: &crate::document::Transform) -> [f64; 2] {
    let dx = (point[0] - tr.anchor[0]) * tr.scale[0];
    let dy = (point[1] - tr.anchor[1]) * tr.scale[1];
    let (sin, cos) = tr.rotation.to_radians().sin_cos();
    [
        position[0] + cos * dx - sin * dy,
        position[1] + sin * dx + cos * dy,
    ]
}
pub fn material(doc: &crate::document::Document, layer: &Layer) -> ([f64; 2], [f64; 4]) {
    let (size, mut color) = source_material(doc, layer);
    if layer
        .source
        .as_ref()
        .and_then(|id| doc.compositions.iter().find(|c| &c.id == id))
        .is_some()
    {
        return (size, color);
    }
    effects(&mut color, &layer.effects);
    (size, color)
}

/// Return the source's unprocessed intrinsic size and color. GPU source
/// preparation uses this before dispatching the authored effect chain; CPU
/// material evaluation continues through [`material`] and applies its
/// pixel-level color effects once.
pub fn source_material(doc: &crate::document::Document, layer: &Layer) -> ([f64; 2], [f64; 4]) {
    let (size, color) = layer
        .source
        .as_ref()
        .and_then(|id| doc.assets.iter().find(|a| &a.id == id))
        .map_or((layer.size, layer.color_linear), |a| {
            (a.size, a.color_linear)
        });
    if let Some(c) = layer
        .source
        .as_ref()
        .and_then(|id| doc.compositions.iter().find(|c| &c.id == id))
    {
        return ([c.width as f64, c.height as f64], [1.; 4]);
    }
    (size, color)
}
pub fn effects(color: &mut [f64; 4], effects: &[crate::document::Effect]) {
    effects_precision(color, effects, false);
}
pub fn effects_precision(color: &mut [f64; 4], effects: &[crate::document::Effect], hdr: bool) {
    let bound = |v: f64| if hdr { v } else { v.clamp(0., 1.) };
    for effect in effects.iter().filter(|e| e.enabled) {
        let amount = effect.amount;
        if crate::plugin_api::bundled_manifest(&effect.kind).is_some() {
            let _ = crate::plugin_api::apply_bundled_pixel_effect_with_params(
                &effect.kind,
                color,
                amount,
                &effect.params,
                hdr,
            );
            continue;
        }
        match effect.kind.as_str() {
            "tint" => {
                let y = color[0] * 0.2126 + color[1] * 0.7152 + color[2] * 0.0722;
                for (i, (black, white)) in [
                    ("blackR", "whiteR"),
                    ("blackG", "whiteG"),
                    ("blackB", "whiteB"),
                ]
                .into_iter()
                .enumerate()
                {
                    let a = crate::effects::parameter(effect, black);
                    let b = crate::effects::parameter(effect, white);
                    color[i] = color[i] * (1. - amount) + (a + (b - a) * y) * amount;
                }
            }
            "curves" => {
                for v in &mut color[..3] {
                    *v = *v * (1. - amount) + crate::effects::curve(effect, *v) * amount;
                }
            }
            "invert" => {
                for v in &mut color[..3] {
                    *v = *v * (1. - amount) + (1. - *v) * amount;
                }
            }
            "grayscale" => {
                let y = color[0] * 0.2126 + color[1] * 0.7152 + color[2] * 0.0722;
                for v in &mut color[..3] {
                    *v = *v * (1. - amount) + y * amount;
                }
            }
            "contrast" => {
                for v in &mut color[..3] {
                    *v = bound((*v - 0.5) * amount + 0.5);
                }
            }
            "saturation" => {
                let y = color[0] * 0.2126 + color[1] * 0.7152 + color[2] * 0.0722;
                for v in &mut color[..3] {
                    *v = bound(y + (*v - y) * amount);
                }
            }
            "hue" => {
                let angle = amount.to_radians();
                let (s, c) = angle.sin_cos();
                let u = [1. / 3f64.sqrt(); 3];
                let old = *color;
                let dot = (old[0] + old[1] + old[2]) / 3f64.sqrt();
                for i in 0..3 {
                    color[i] = bound(
                        old[i] * c
                            + (u[(i + 1) % 3] * old[(i + 2) % 3]
                                - u[(i + 2) % 3] * old[(i + 1) % 3])
                                * s
                            + u[i] * dot * (1. - c),
                    );
                }
            }
            "exposure" => {
                for v in &mut color[..3] {
                    *v = bound(*v * 2f64.powf(amount));
                }
            }
            _ => (),
        }
    }
}

pub struct Mapping {
    position: [f64; 2],
    tr: crate::document::Transform,
    sin: f64,
    cos: f64,
}
impl Mapping {
    pub fn new(position: [f64; 2], tr: crate::document::Transform) -> Self {
        let (sin, cos) = tr.rotation.to_radians().sin_cos();
        Self {
            position,
            tr,
            sin,
            cos,
        }
    }
    pub fn local(&self, point: [f64; 2]) -> [f64; 2] {
        let dx = point[0] - self.position[0];
        let dy = point[1] - self.position[1];
        if self.tr.is_default() {
            return [dx, dy];
        }
        [
            (self.cos * dx + self.sin * dy) / self.tr.scale[0] + self.tr.anchor[0],
            (-self.sin * dx + self.cos * dy) / self.tr.scale[1] + self.tr.anchor[1],
        ]
    }
}

/// Exact rational offsets retain fractional frame rates without rounding to seconds.
pub fn add_time(a: Time, b: Time) -> Result<Time> {
    Time::wide(
        a.num as i128 * b.den as i128 + b.num as i128 * a.den as i128,
        a.den as i128 * b.den as i128,
    )
}
pub fn subtract_time(a: Time, b: Time) -> Result<Time> {
    Time::wide(
        a.num as i128 * b.den as i128 - b.num as i128 * a.den as i128,
        a.den as i128 * b.den as i128,
    )
}
/// Resolve solo for the active composition only. Other compositions retain
/// independent switches until they are entered as a nested render.
pub(crate) fn solo_render_scope(
    doc: &crate::document::Document,
) -> Option<crate::document::Document> {
    if !doc.composition().layers.iter().any(|layer| layer.solo) {
        return None;
    }
    let mut scoped = doc.clone();
    for layer in &mut scoped.composition_mut().layers {
        layer.visible = layer.visible && in_solo_scope(layer, true);
        layer.solo = false;
    }
    Some(scoped)
}

/// Match the render scope without cloning the composition. Controllers
/// remain available to provide camera, lighting and parenting context.
fn in_solo_scope(layer: &Layer, has_solo: bool) -> bool {
    !has_solo || layer.solo || layer.camera.is_some() || layer.light.is_some()
        || (layer.kind == "null" && !crate::mograph3d::generator(layer))
}

/// Effective visibility for editor overlays and picking, including the same
/// composition-local solo policy as the renderer and the current layer range.
pub fn layer_enabled_in_scope(doc: &crate::document::Document, layer: &Layer, time: Time) -> bool {
    layer_enabled(layer, time)
        && in_solo_scope(layer, doc.composition().layers.iter().any(|l| l.solo))
}

#[cfg(test)]
mod solo_visibility_tests {
    use super::*;
    #[test]
    fn effective_scope_matches_render_for_artwork_and_controllers() {
        let mut doc=crate::editor::blank();
        {let c=doc.composition_mut();c.layers.clear();c.layer_order.clear();}
        let (doc,a)=crate::primitives::add(&doc,"cube").unwrap();
        let (doc,b)=crate::primitives::add(&doc,"cube").unwrap();
        let (mut doc,camera)=crate::scene3d::add_camera(&doc).unwrap();
        let time=Time::new(0,1).unwrap();
        for solo in [false,true] {
            for hide in [false,true] {
                for layer in &mut doc.composition_mut().layers {
                    layer.solo=solo && layer.id==a;
                    layer.visible=!(hide && layer.id==a);
                }
                let scoped=solo_render_scope(&doc);
                let rendered=scoped.as_ref().unwrap_or(&doc);
                for layer in &doc.composition().layers {
                    let actual=rendered.composition().layers.iter().find(|l|l.id==layer.id).unwrap();
                    assert_eq!(layer_enabled_in_scope(&doc,layer,time),layer_enabled(actual,time),"{}",layer.id);
                }
                assert_eq!(layer_enabled_in_scope(&doc,doc.composition().layers.iter().find(|l|l.id==b).unwrap(),time),!solo);
                assert!(layer_enabled_in_scope(&doc,doc.composition().layers.iter().find(|l|l.id==camera).unwrap(),time));
            }
        }
    }
}

pub fn layer_active(layer: &Layer, time: Time) -> bool {
    layer.kind != "null" && layer.kind != "light" && layer_enabled(layer, time)
}
/// Visibility and composition range, also usable by non-rendering controllers.
pub fn layer_enabled(layer: &Layer, time: Time) -> bool {
    let time = layer.render_time.unwrap_or(time);
    layer.visible
        && layer.timing.as_ref().is_none_or(|t| {
            !time.compare(t.in_point).is_lt()
                && time.compare(t.out_point).is_lt()
                && !time.compare(t.start).is_lt()
        })
}
pub fn source_time(layer: &Layer, time: Time) -> Result<Time> {
    let time = layer.render_time.unwrap_or(time);
    if let Some(mapped)=crate::footage_time::mapped_time(layer,time)?{return Ok(mapped);}
    layer
        .timing
        .as_ref()
        .map_or(Ok(time), |t| subtract_time(time, t.start))
}

pub fn object_transform(
    layer: &Layer,
    time: Time,
) -> Result<Option<crate::document::ObjectTransform>> {
    let time = layer.render_time.unwrap_or(time);
    let Some(mut tr) = layer.object_transform.clone() else {
        return Ok(None);
    };
    for track in &layer.tracks {
        if let Some((group, axis)) = crate::document::object_property(&track.property) {
            let value = sample(track, time)?.as_f64().unwrap();
            match group {
                0 => tr.position[axis] = value,
                1 => tr.rotation[axis] = value,
                _ => tr.scale[axis] = value,
            }
        }
    }
    if layer.scene_3d {
        use crate::animation_nodes::{channel,Target};
        for i in 0..3{
            tr.position[i]=channel(layer,Target::Position,i,time.seconds(),tr.position[i],true);
            tr.rotation[i]=channel(layer,Target::Rotation,i,time.seconds(),tr.rotation[i],true);
            tr.scale[i]=channel(layer,Target::Scale,i,time.seconds(),tr.scale[i],true);
        }
    }
    Ok(Some(tr))
}

#[cfg(test)]
mod mask_path_tests {
    use super::*;
    use crate::document::{Key, Track};

    #[test]
    fn mask_path_sampling_rejects_malformed_numeric_coordinates() {
        let track = Track {
            property: crate::mask_animation::property("mask-1", "path"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time { num: 0, den: 1 },
                    value: Value::Array((0..12).map(|_| Value::from(0.0)).collect()),
                    tangents: None,
                },
                Key {
                    time: Time { num: 2, den: 1 },
                    value: Value::Array(
                        (0..12)
                            .map(|i| {
                                if i == 0 {
                                    Value::from("bad")
                                } else {
                                    Value::from(1.0)
                                }
                            })
                            .collect(),
                    ),
                    tangents: None,
                },
            ],
        };
        assert!(sample(&track, Time { num: 1, den: 1 }).is_err());
    }
}

#[cfg(test)]
mod mask_base_value_tests {
    use super::*;
    use crate::document::{Key, Mask, Shape, Track};

    fn layer_with_mask() -> Layer {
        let mut layer = crate::editor::blank().compositions[0].layers[0].clone();
        layer.masks.push(Mask {
            id: Some("mask-test".into()),
            name: Some("Test mask".into()),
            shape: Shape {
                kind: "bezier".into(),
                points: vec![[0., 0.], [1., 1.], [2., 2.], [3., 3.], [4., 4.], [5., 5.]],
            },
            inverted: false,
            enabled: true,
            mode: "add".into(),
            opacity: 0.4,
            feather: 12.5,
            feather_y: None,
            expansion: -3.0,
        });
        layer
    }

    #[test]
    fn mask_addresses_resolve_unkeyed_scalar_and_path_base_values() {
        let layer = layer_with_mask();
        for (leaf, expected) in [
            ("opacity", serde_json::json!(0.4)),
            ("feather", serde_json::json!(12.5)),
            ("expansion", serde_json::json!(-3.0)),
        ] {
            assert_eq!(
                value(
                    &layer,
                    &crate::mask_animation::property("mask-test", leaf),
                    Time { num: 0, den: 1 },
                )
                .unwrap(),
                expected,
                "unkeyed mask {leaf} should resolve to its authored base value"
            );
        }
        assert_eq!(
            value(
                &layer,
                &crate::mask_animation::property("mask-test", "path"),
                Time { num: 0, den: 1 },
            )
            .unwrap(),
            crate::mask_animation::path_value(&layer.masks[0].shape).unwrap()
        );
    }

    #[test]
    fn first_mask_key_uses_base_value_and_existing_track_obeys_render_time() {
        let mut layer = layer_with_mask();
        let property = crate::mask_animation::property("mask-test", "opacity");
        let commands =
            crate::editor::toggle_key(&layer, &property, Time { num: 1, den: 1 }).unwrap();
        let [crate::session::Command::Track { value: track, .. }] = commands.as_slice() else {
            panic!("first mask key should create one track command");
        };
        assert_eq!(track.property, property);
        assert_eq!(track.keys.len(), 1);
        assert_eq!(track.keys[0].value, serde_json::json!(0.4));
        assert_eq!(track.keys[0].time, Time { num: 1, den: 1 });

        layer.tracks.push(Track {
            property: property.clone(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time { num: 0, den: 1 },
                    value: serde_json::json!(0.2),
                    tangents: None,
                },
                Key {
                    time: Time { num: 2, den: 1 },
                    value: serde_json::json!(0.8),
                    tangents: None,
                },
            ],
        });
        assert_eq!(
            value(&layer, &property, Time { num: 0, den: 1 }).unwrap(),
            serde_json::json!(0.2)
        );
        layer.render_time = Some(Time { num: 1, den: 1 });
        assert_eq!(
            value(&layer, &property, Time { num: 0, den: 1 }).unwrap(),
            serde_json::json!(0.5)
        );
    }

    #[test]
    fn missing_mask_address_is_not_silently_treated_as_a_base_value() {
        let layer = layer_with_mask();
        let error = value(
            &layer,
            &crate::mask_animation::property("missing-mask", "opacity"),
            Time { num: 0, den: 1 },
        )
        .unwrap_err();
        assert_eq!(error.code, "MISSING_OBJECT");
    }
}
