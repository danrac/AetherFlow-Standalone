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
pub fn sample(track: &Track, t: Time) -> Result<Value> {
    let first = track
        .keys
        .first()
        .ok_or_else(|| error("INVALID_TRACK", "keys", "empty track"))?;
    if !t.compare(first.time).is_gt() {
        return Ok(first.value.clone());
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
            let u = match track.interpolation.as_str() {
                "linear" => u,
                "smooth" => u * u * (3. - 2. * u),
                "hold" => 0.,
                "weighted" => weighted_progress(
                    u,
                    a.tangents.unwrap_or_default().outgoing,
                    b.tangents.unwrap_or_default().incoming,
                ),
                _ => {
                    return Err(error(
                        "UNSUPPORTED_FEATURE",
                        "interpolation",
                        "unknown interpolation",
                    ))
                }
            };
            if ["position", "anchor", "scale"].contains(&track.property.as_str()) {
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
    Ok((p, o))
}

pub fn transform(layer: &Layer, time: Time) -> Result<crate::document::Transform> {
    let mut result = layer.transform.clone();
    for track in &layer.tracks {
        match track.property.as_str() {
            "rotation" => result.rotation = sample(track, time)?.as_f64().unwrap(),
            "scale" => result.scale = position(&sample(track, time)?)?,
            "anchor" => result.anchor = position(&sample(track, time)?)?,
            _ => (),
        }
    }
    Ok(result)
}
pub fn value(layer: &Layer, property: &str, time: Time) -> Result<Value> {
    if let Some(track) = layer.tracks.iter().find(|t| t.property == property) {
        return sample(track, time);
    }
    if let Some((group, axis)) = crate::document::object_property(property) {
        let tr = layer.object_transform.clone().unwrap_or_default();
        return Ok(serde_json::json!(
            [tr.position, tr.rotation, tr.scale][group][axis]
        ));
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
    let (size, mut color) = layer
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
    effects(&mut color, &layer.effects);
    (size, color)
}
pub fn effects(color: &mut [f64; 4], effects: &[crate::document::Effect]) {
    for effect in effects.iter().filter(|e| e.enabled) {
        let amount = effect.amount;
        match effect.kind.as_str() {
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
                    *v = ((*v - 0.5) * amount + 0.5).clamp(0., 1.);
                }
            }
            "saturation" => {
                let y = color[0] * 0.2126 + color[1] * 0.7152 + color[2] * 0.0722;
                for v in &mut color[..3] {
                    *v = (y + (*v - y) * amount).clamp(0., 1.);
                }
            }
            "hue" => {
                let angle = amount.to_radians();
                let (s, c) = angle.sin_cos();
                let u = [1. / 3f64.sqrt(); 3];
                let old = *color;
                let dot = (old[0] + old[1] + old[2]) / 3f64.sqrt();
                for i in 0..3 {
                    color[i] = (old[i] * c
                        + (u[(i + 1) % 3] * old[(i + 2) % 3] - u[(i + 2) % 3] * old[(i + 1) % 3])
                            * s
                        + u[i] * dot * (1. - c))
                        .clamp(0., 1.);
                }
            }
            "exposure" => {
                for v in &mut color[..3] {
                    *v = (*v * 2f64.powf(amount)).clamp(0., 1.);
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
pub fn layer_active(layer: &Layer, time: Time) -> bool {
    layer.visible
        && layer.timing.as_ref().is_none_or(|t| {
            !time.compare(t.in_point).is_lt()
                && time.compare(t.out_point).is_lt()
                && !time.compare(t.start).is_lt()
        })
}
pub fn source_time(layer: &Layer, time: Time) -> Result<Time> {
    layer
        .timing
        .as_ref()
        .map_or(Ok(time), |t| subtract_time(time, t.start))
}

pub fn object_transform(
    layer: &Layer,
    time: Time,
) -> Result<Option<crate::document::ObjectTransform>> {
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
    Ok(Some(tr))
}
