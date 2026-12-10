//! Ordered, bounded 2D/3D instance evaluation. Authored layers remain authoritative.
use crate::{
    document::{Document, Layer, Time, Track},
    error, evaluate,
    parenting::{self, Matrix},
    Result,
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Modifier {
    pub version: u32,
    pub id: String,
    pub kind: String,
    pub enabled: bool,
    pub per_instance: bool,
    pub copies: u32,
    pub seed: u32,
    pub shuffle: bool,
    pub values: std::collections::BTreeMap<String, f64>,
    pub tracks: Vec<Track>,
}
pub const PARAMETERS: &[(&str, &str, f64, f64, f64)] = &[
    ("x", "X · px", 0., -100000., 100000.),
    ("y", "Y · px", 0., -100000., 100000.),
    ("rotation", "Rotation · °", 0., -36000., 36000.),
    ("scale", "Scale", 1., 0.001, 100.),
    ("opacity", "Opacity", 1., 0., 1.),
    ("frequency", "Frequency · Hz", 1., 0., 100.),
    ("delay", "Instance delay · s", 0., 0., 100.),
    ("z", "Z · px", 0., -100000., 100000.),
    ("rotationX", "Rotation X · °", 0., -36000., 36000.),
    ("rotationY", "Rotation Y · °", 0., -36000., 36000.),
];
/// Defensive bound for the private selected-layer renderer. Public document
/// validation admits at most 256 evaluated instances per composition.
pub(crate) const MAX_GPU_LAYER_SUBSET_INSTANCES: usize = 4096;
impl Modifier {
    pub fn new(kind: &str, id: String) -> Self {
        let mut values: std::collections::BTreeMap<_, _> = PARAMETERS
            .iter()
            .filter(|(k, ..)| !spatial_parameter(k))
            .map(|(k, _, v, _, _)| (k.to_string(), *v))
            .collect();
        if kind == "array" {
            values.insert("x".into(), 100.);
        }
        if kind == "wiggle" || kind == "drift" {
            values.insert("x".into(), 25.);
            values.insert("y".into(), 25.);
        }
        Self {
            version: 1,
            id,
            kind: kind.into(),
            enabled: true,
            per_instance: true,
            copies: 3,
            seed: 1,
            shuffle: false,
            values,
            tracks: vec![],
        }
    }
    pub fn value(&self, name: &str, time: Time) -> Result<f64> {
        if let Some(t) = self.tracks.iter().find(|t| t.property == name) {
            return evaluate::sample(t, time)?
                .as_f64()
                .ok_or_else(|| error("INVALID_VALUE", "modifiers", "Expected scalar"));
        }
        Ok(self
            .values
            .get(name)
            .copied()
            .unwrap_or_else(|| PARAMETERS.iter().find(|p| p.0 == name).map_or(0., |p| p.2)))
    }
}
pub fn validate(doc: &Document) -> Result<()> {
    for c in &doc.compositions {
        let mut total = 0usize;
        for l in &c.layers {
            let fail = || {
                error(
                    "INVALID_MODIFIER",
                    &l.id,
                    "Invalid modifier stack, parameters or unsupported source; visual modifiers exclude cameras, lights, track mattes and Roto",
                )
            };
            if l.modifiers.len() > 16 {
                return Err(fail());
            }
            if !l.modifiers.is_empty()
                && (l.camera.is_some()
                    || l.light.is_some()
                    || l.matte.is_some()
                    || c.layers
                        .iter()
                        .any(|other| other.matte.as_ref().is_some_and(|m| m.layer == l.id))
                    || l.effects.iter().any(|e| e.kind == "roto_brush"))
            {
                return Err(fail());
            }
            if !l.modifiers.is_empty()
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "layer-modifiers.v1")
            {
                return Err(fail());
            }
            if !l.modifiers.is_empty()
                && (l.scene_3d
                    || l.modifiers.iter().any(|m| {
                        m.values.keys().any(|p| spatial_parameter(p))
                            || m.tracks.iter().any(|t| spatial_parameter(&t.property))
                    }))
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "layer-modifiers-3d.v1")
            {
                return Err(fail());
            }
            let mut count = 1usize;
            let mut ids = std::collections::BTreeSet::new();
            for m in &l.modifiers {
                if m.version != 1
                    || m.id.is_empty()
                    || !ids.insert(&m.id)
                    || !["array", "transform", "drift", "wiggle"].contains(&m.kind.as_str())
                    || m.copies == 0
                    || m.copies > 64
                    || m.values
                        .keys()
                        .any(|k| !PARAMETERS.iter().any(|p| p.0 == k))
                {
                    return Err(fail());
                }
                for (name, _, _, min, max) in PARAMETERS {
                    if spatial_parameter(name) && !m.values.contains_key(*name) {
                        continue;
                    }
                    if !m
                        .values
                        .get(*name)
                        .is_some_and(|v| v.is_finite() && v >= min && v <= max)
                    {
                        return Err(fail());
                    }
                }
                let mut channels = std::collections::BTreeSet::new();
                for t in &m.tracks {
                    let Some((_, _, _, min, max)) =
                        PARAMETERS.iter().find(|(k, ..)| *k == t.property)
                    else {
                        return Err(fail());
                    };
                    if !channels.insert(&t.property)
                        || t.keys.is_empty()
                        || t.keys.len() > 4096
                        || !["linear", "hold", "smooth", "weighted"]
                            .contains(&t.interpolation.as_str())
                    {
                        return Err(fail());
                    }
                    if (t.interpolation == "weighted"
                        || t.keys.iter().any(|k| k.tangents.is_some()))
                        && !doc
                            .required_features
                            .iter()
                            .any(|f| f == "weighted-tangents.v1")
                    {
                        return Err(fail());
                    }
                    for (i, k) in t.keys.iter().enumerate() {
                        k.time.validated()?;
                        if k.time.num < 0
                            || k.time.compare(c.duration).is_gt()
                            || !k
                                .value
                                .as_f64()
                                .is_some_and(|v| v.is_finite() && v >= *min && v <= *max)
                            || (i > 0 && !t.keys[i - 1].time.compare(k.time).is_lt())
                            || k.tangents.is_some_and(|h| {
                                h.incoming
                                    .into_iter()
                                    .chain(h.outgoing)
                                    .any(|v| !v.is_finite() || !(0.0..=1.0).contains(&v))
                            })
                        {
                            return Err(fail());
                        }
                    }
                }
                if m.enabled && m.kind == "array" {
                    count = count.saturating_mul(m.copies as usize);
                }
            }
            total = total.saturating_add(count);
        }
        if total > 256 {
            return Err(error(
                "LIMIT_EXCEEDED",
                "modifiers",
                "At most 4096 evaluated layer instances per composition",
            ));
        }
    }
    Ok(())
}
pub fn active(doc: &Document) -> bool {
    doc.composition()
        .layers
        .iter()
        .any(|l| !l.modifiers.is_empty())
}
fn random(seed: u32, index: u32) -> f64 {
    let mut x = seed.wrapping_add(index.wrapping_mul(0x9e3779b9));
    x = (x ^ (x >> 16)).wrapping_mul(0x85ebca6b);
    x = (x ^ (x >> 13)).wrapping_mul(0xc2b2ae35);
    (x ^ (x >> 16)) as f64 / u32::MAX as f64
}
fn noise(seed: u32, t: f64) -> f64 {
    let n = t.floor();
    let u = t - n;
    let u = u * u * (3. - 2. * u);
    let a = random(seed, n as i64 as u32);
    let b = random(seed, (n as i64).wrapping_add(1) as u32);
    (a + (b - a) * u) * 2. - 1.
}
fn around(p: [f64; 2], x: f64, y: f64, angle: f64, scale: f64) -> Matrix {
    let (s, c) = angle.to_radians().sin_cos();
    [
        c * scale,
        s * scale,
        -s * scale,
        c * scale,
        p[0] + x - c * scale * p[0] + s * scale * p[1],
        p[1] + y - s * scale * p[0] - c * scale * p[1],
    ]
}
/// Matrices map the original layer's world geometry into each modified instance.
pub fn instances(l: &Layer, time: Time, anchor: [f64; 2]) -> Result<Vec<(Matrix, f64)>> {
    let mut out = vec![(parenting::IDENTITY, 1.)];
    for m in l.modifiers.iter().filter(|m| m.enabled) {
        let mut next = Vec::new();
        let mut ranks: Vec<usize> = (0..out.len()).collect();
        if m.shuffle {
            ranks.sort_by(|a, b| random(m.seed, *a as u32).total_cmp(&random(m.seed, *b as u32)));
        }
        for (i, (matrix, alpha)) in out.iter().enumerate() {
            let rank = if m.per_instance {
                ranks.iter().position(|v| *v == i).unwrap_or(i)
            } else {
                0
            };
            let delay = m.value("delay", time)? * rank as f64;
            let t = (time.num as f64 / time.den as f64 - delay).max(0.);
            // Rational quantization only for modifier controls; procedural motion uses exact input seconds.
            let sample = if delay == 0. {
                time
            } else {
                Time::new((t * 1_000_000.).round() as i64, 1_000_000)?
            };
            let x = m.value("x", sample)?;
            let y = m.value("y", sample)?;
            let r = m.value("rotation", sample)?;
            let scale = m.value("scale", sample)?;
            let pivot = if m.per_instance {
                parenting::point(*matrix, anchor)
            } else {
                anchor
            };
            let copies = if m.kind == "array" { m.copies } else { 1 };
            for copy in 0..copies {
                let (dx, dy, dr, ds) = match m.kind.as_str() {
                    "array" => (
                        x * copy as f64,
                        y * copy as f64,
                        r * copy as f64,
                        scale.powi(copy as i32),
                    ),
                    "drift" => (x * t, y * t, r * t, 1.),
                    "wiggle" => {
                        let phase = t * m.value("frequency", sample)?;
                        let seed = m.seed.wrapping_add(if m.per_instance {
                            (i as u32).wrapping_mul(7919)
                        } else {
                            0
                        });
                        (
                            x * noise(seed, phase),
                            y * noise(seed.wrapping_add(17), phase),
                            r * noise(seed.wrapping_add(37), phase),
                            1.,
                        )
                    }
                    _ => (x, y, r, scale),
                };
                let result = parenting::multiply(around(pivot, dx, dy, dr, ds), *matrix);
                if result.iter().any(|v| !v.is_finite() || v.abs() > 1e12)
                    || parenting::inverse(result).is_err()
                {
                    return Err(error(
                        "INVALID_TRANSFORM",
                        "modifiers",
                        "Modifier transform overflow or singular scale",
                    ));
                }
                next.push((
                    result,
                    alpha
                        * m.value("opacity", sample)?.powi(if m.kind == "array" {
                            copy as i32
                        } else {
                            1
                        }),
                ));
            }
        }
        out = next;
    }
    Ok(out)
}
/// Disposable render expansion, never committed to the authored document.
pub fn expand(doc: &Document, time: Time) -> Result<Document> {
    expand_with_provenance(doc, time).map(|(expanded, _)| expanded)
}

/// Expand the whole document while retaining the authored ID for every
/// generated instance. Internal selected-layer renderers use this to preserve
/// full camera, light, parenting, and material context without rendering
/// unrelated expanded layers.
pub(crate) fn expand_with_provenance(
    doc: &Document,
    time: Time,
) -> Result<(Document, std::collections::BTreeMap<String, Vec<String>>)> {
    let mut d = doc.clone();
    let mut provenance = std::collections::BTreeMap::<String, Vec<String>>::new();
    let mut layers = Vec::new();
    let mut order = Vec::new();
    let mut spatial = serde_json::Map::new();
    let mut surfaces = Vec::new();
    let mut links = d
        .extensions
        .get(parenting::EXT)
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let mut used: std::collections::BTreeSet<String> = doc
        .compositions
        .iter()
        .flat_map(|c| c.layers.iter().map(|l| l.id.clone()))
        .chain(doc.compositions.iter().map(|c| c.id.clone()))
        .chain(doc.assets.iter().map(|a| a.id.clone()))
        .collect();
    for id in &doc.composition().layer_order {
        let l = doc
            .composition()
            .layers
            .iter()
            .find(|l| &l.id == id)
            .unwrap();
        if l.modifiers.is_empty() {
            layers.push(l.clone());
            order.push(id.clone());
            provenance.entry(id.clone()).or_default().push(id.clone());
            continue;
        }
        if l.scene_3d {
            let anchor = crate::scene3d::base_selection_geometry(doc, l, time)?.2;
            for (i, (matrix, alpha)) in instances3(l, time, anchor)?.into_iter().enumerate() {
                let mut instance = l.clone();
                instance.modifiers.clear();
                if i > 0 {
                    let mut n = i;
                    loop {
                        let name = format!("modifier-instance-{n}");
                        if used.insert(name.clone()) {
                            instance.id = name;
                            break;
                        }
                        n += 1;
                    }
                }
                spatial.insert(instance.id.clone(), serde_json::to_value(matrix).unwrap());
                surfaces.push((l.id.clone(), instance.id.clone()));
                instance.opacity = evaluate::layer_values(l, time)?.1 * alpha;
                instance.tracks.retain(|t| t.property != "opacity");
                instance.expressions.remove("opacity");
                order.push(instance.id.clone());
                provenance
                    .entry(l.id.clone())
                    .or_default()
                    .push(instance.id.clone());
                layers.push(instance);
            }
            continue;
        }
        let world = parenting::world(doc, l, time)?;
        let anchor = parenting::point(world, evaluate::transform(l, time)?.anchor);
        for (i, (matrix, alpha)) in instances(l, time, anchor)?.into_iter().enumerate() {
            let mut instance = l.clone();
            instance.modifiers.clear();
            // Generated instances use vector bounds so rotated copies have coverage.
            // Keep the legacy plain-solid CPU/compute contract unchanged.
            if instance.shape.is_none() {
                instance.shape = Some(crate::document::Shape {
                    kind: "rectangle".into(),
                    points: vec![[0., 0.], evaluate::material(doc, l).0],
                });
            }
            if i > 0 {
                let mut n = i;
                loop {
                    let name = format!("modifier-instance-{n}");
                    if used.insert(name.clone()) {
                        instance.id = name;
                        break;
                    }
                    n += 1;
                }
            }
            let correction = parenting::multiply(matrix, parenting::correction(doc, l, time)?);
            links.insert(
                instance.id.clone(),
                serde_json::to_value(parenting::Link {
                    parent: None,
                    offset: correction,
                })
                .unwrap(),
            );
            instance.opacity = evaluate::layer_values(l, time)?.1 * alpha;
            instance.tracks.retain(|t| t.property != "opacity");
            instance.expressions.remove("opacity");
            order.push(instance.id.clone());
            provenance
                .entry(l.id.clone())
                .or_default()
                .push(instance.id.clone());
            layers.push(instance);
        }
    }
    d.composition_mut().layers = layers;
    d.composition_mut().layer_order = order;
    d.extensions
        .insert(SPATIAL_EXT.into(), serde_json::Value::Object(spatial));
    for (from, to) in surfaces {
        crate::lighting::copy_surface(&mut d, &from, &to)?;
    }
    d.extensions
        .insert(parenting::EXT.into(), serde_json::Value::Object(links));
    if !d
        .required_features
        .iter()
        .any(|f| f == "layer-parenting.v1")
    {
        d.required_features.push("layer-parenting.v1".into());
    }
    if !d.required_features.iter().any(|f| f == "shape-masks.v1") {
        d.required_features.push("shape-masks.v1".into());
    }
    Ok((d, provenance))
}

/// Stable editor-only channel address. IDs cannot contain '/'.
pub fn channel(id: &str, parameter: &str) -> String {
    format!("modifier/{id}/{parameter}")
}
pub fn address(property: &str) -> Option<(&str, &str)> {
    let (id, parameter) = property.strip_prefix("modifier/")?.split_once('/')?;
    PARAMETERS
        .iter()
        .any(|p| p.0 == parameter)
        .then_some((id, parameter))
}
/// Disposable editing projection; never serialize this view. The document keeps tracks nested.
pub fn edit_layer(layer: &Layer) -> Layer {
    let mut view = layer.clone();
    view.tracks.retain(|t| address(&t.property).is_none());
    for m in &layer.modifiers {
        for t in &m.tracks {
            let mut t = t.clone();
            t.property = channel(&m.id, &t.property);
            view.tracks.push(t);
        }
    }
    view
}
pub fn edit_document(doc: &Document) -> Document {
    let mut view = doc.clone();
    for c in &mut view.compositions {
        for l in &mut c.layers {
            *l = edit_layer(l);
        }
    }
    view
}
pub fn finish_edit(doc: &mut Document) -> Result<()> {
    for c in &mut doc.compositions {
        for l in &mut c.layers {
            for m in &mut l.modifiers {
                m.tracks.clear();
            }
            let tracks = std::mem::take(&mut l.tracks);
            for t in tracks {
                if address(&t.property).is_some() {
                    set_track(l, &t)?;
                } else {
                    l.tracks.push(t);
                }
            }
        }
    }
    Ok(())
}
pub fn set_track(layer: &mut Layer, track: &Track) -> Result<()> {
    let (id, p) = address(&track.property).ok_or_else(|| {
        error(
            "INVALID_PROPERTY",
            &track.property,
            "Invalid modifier channel",
        )
    })?;
    let m = layer
        .modifiers
        .iter_mut()
        .find(|m| m.id == id)
        .ok_or_else(|| error("MISSING_OBJECT", id, "Destination modifier is missing"))?;
    let mut t = track.clone();
    t.property = p.into();
    m.tracks.retain(|t| t.property != p);
    m.tracks.push(t);
    Ok(())
}

/// Additional axes are optional in old 2D stacks.
pub fn spatial_parameter(p: &str) -> bool {
    matches!(p, "z" | "rotationX" | "rotationY")
}
pub type Matrix3 = [[f64; 4]; 4];
pub const IDENTITY3: Matrix3 = [
    [1., 0., 0., 0.],
    [0., 1., 0., 0.],
    [0., 0., 1., 0.],
    [0., 0., 0., 1.],
];
const SPATIAL_EXT: &str = "org.aetherflow.render-modifier-matrices";
pub fn render_matrix(doc: &Document, l: &Layer) -> Matrix3 {
    doc.extensions
        .get(SPATIAL_EXT)
        .and_then(|v| v.get(&l.id))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or(IDENTITY3)
}
pub fn point3(m: Matrix3, p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| m[i][3] + (0..3).map(|j| m[i][j] * p[j]).sum::<f64>())
}
fn multiply3(a: Matrix3, b: Matrix3) -> Matrix3 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| a[i][k] * b[k][j]).sum()))
}
fn around3(p: [f64; 3], translation: [f64; 3], rotation: [f64; 3], scale: f64) -> Matrix3 {
    let mut m = IDENTITY3;
    for (i, row) in m.iter_mut().enumerate().take(3) {
        row[i] = scale;
    }
    for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
        let (s, c) = rotation[axis].to_radians().sin_cos();
        let mut r = IDENTITY3;
        r[a][a] = c;
        r[a][b] = -s;
        r[b][a] = s;
        r[b][b] = c;
        m = multiply3(r, m);
    }
    let q = point3(m, p);
    for i in 0..3 {
        m[i][3] = p[i] + translation[i] - q[i];
    }
    m
}
/// World-space post-transform; uniform scales preserve an exact similarity transform.
pub fn instances3(l: &Layer, time: Time, anchor: [f64; 3]) -> Result<Vec<(Matrix3, f64)>> {
    let mut out = vec![(IDENTITY3, 1.)];
    for m in l.modifiers.iter().filter(|m| m.enabled) {
        let mut next = Vec::new();
        let mut ranks: Vec<usize> = (0..out.len()).collect();
        if m.shuffle {
            ranks.sort_by(|a, b| random(m.seed, *a as u32).total_cmp(&random(m.seed, *b as u32)));
        }
        for (i, (matrix, alpha)) in out.iter().enumerate() {
            let rank = if m.per_instance {
                ranks.iter().position(|v| *v == i).unwrap_or(i)
            } else {
                0
            };
            let delay = m.value("delay", time)? * rank as f64;
            let t = (time.seconds() - delay).max(0.);
            let sample = if delay == 0. {
                time
            } else {
                Time::new((t * 1e6).round() as i64, 1000000)?
            };
            let mut values = [0.; 6];
            for (j, p) in ["x", "y", "z", "rotationX", "rotationY", "rotation"]
                .iter()
                .enumerate()
            {
                values[j] = m.value(p, sample)?;
            }
            let pivot = if m.per_instance {
                point3(*matrix, anchor)
            } else {
                anchor
            };
            let copies = if m.kind == "array" { m.copies } else { 1 };
            for copy in 0..copies {
                let mut v = values;
                let mut scale = m.value("scale", sample)?;
                match m.kind.as_str() {
                    "array" => {
                        for a in &mut v {
                            *a *= copy as f64;
                        }
                        scale = scale.powi(copy as i32);
                    }
                    "drift" => {
                        for a in &mut v {
                            *a *= t;
                        }
                        scale = 1.;
                    }
                    "wiggle" => {
                        let phase = t * m.value("frequency", sample)?;
                        let seed = m.seed.wrapping_add(if m.per_instance {
                            (i as u32).wrapping_mul(7919)
                        } else {
                            0
                        });
                        for (j, a) in v.iter_mut().enumerate() {
                            *a *= noise(seed.wrapping_add([0, 17, 53, 71, 97, 37][j]), phase);
                        }
                        scale = 1.;
                    }
                    _ => (),
                }
                let result = multiply3(
                    around3(pivot, [v[0], v[1], v[2]], [v[3], v[4], v[5]], scale),
                    *matrix,
                );
                let norm = (0..3)
                    .map(|i| result[i][0] * result[i][0])
                    .sum::<f64>()
                    .sqrt();
                if result
                    .iter()
                    .flatten()
                    .any(|v| !v.is_finite() || v.abs() > 1e12)
                    || norm < 1e-9
                {
                    return Err(error(
                        "INVALID_TRANSFORM",
                        "modifiers",
                        "3D modifier transform overflow or singular scale",
                    ));
                }
                next.push((
                    result,
                    alpha
                        * m.value("opacity", sample)?.powi(if m.kind == "array" {
                            copy as i32
                        } else {
                            1
                        }),
                ));
            }
        }
        out = next;
    }
    Ok(out)
}
