//! Non-destructive, two-segment rigid Null rig. Lengths are world scene units.
//! X is the forward bone axis; Y faces the pole; Z is the bend-plane normal.
use crate::{
    document::{Document, Layer, Time},
    error, parenting3d as p, Result,
};
use serde::{Deserialize, Serialize};
pub const EXT: &str = "org.aetherflow.two-bone-ik.v1";
pub const FEATURE: &str = "scene-3d-two-bone-ik.v1";
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Constraint {
    pub middle: String,
    pub target: String,
    pub pole: String,
    pub upper_length: f64,
    pub lower_length: f64,
    pub min_bend: f64,
    pub max_bend: f64,
    pub enabled: bool,
}
type V = [f64; 3];
fn add(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn mul(a: V, s: f64) -> V {
    a.map(|v| v * s)
}
fn dot(a: V, b: V) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V) -> Option<V> {
    let d = dot(a, a).sqrt();
    (d.is_finite() && d > 1e-9).then(|| mul(a, 1. / d))
}
fn project(v: V, x: V) -> V {
    sub(v, mul(x, dot(x, v)))
}
fn frame(x: V, z: V, o: V) -> p::Matrix {
    let y = cross(z, x);
    [
        x[0], y[0], z[0], o[0], x[1], y[1], z[1], o[1], x[2], y[2], z[2], o[2], 0., 0., 0., 1.,
    ]
}
pub fn solve(
    root: V,
    target: V,
    pole: V,
    forward: V,
    preferred: V,
    c: &Constraint,
) -> Result<(p::Matrix, p::Matrix)> {
    check_numbers(c)?;
    if [root, target, pole, forward, preferred]
        .iter()
        .flatten()
        .any(|x| !x.is_finite())
    {
        return Err(fail("Non-finite IK position"));
    }
    let delta = sub(target, root);
    let x = norm(delta)
        .or_else(|| norm(forward))
        .unwrap_or([1., 0., 0.]);
    let y = norm(project(sub(pole, root), x))
        .or_else(|| norm(project(preferred, x)))
        .unwrap_or_else(|| {
            let axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
            let axis = axes
                .into_iter()
                .min_by(|a, b| dot(*a, x).abs().total_cmp(&dot(*b, x).abs()))
                .unwrap();
            norm(project(axis, x)).unwrap()
        });
    let z = norm(cross(x, y)).unwrap();
    let a = c.upper_length;
    let b = c.lower_length;
    let d0 = dot(delta, delta).sqrt();
    let distance = |bend: f64| {
        (a * a + b * b + 2. * a * b * bend.to_radians().cos())
            .max(0.)
            .sqrt()
    };
    // A 179.9-degree upper limit excludes the singular exactly folded pose.
    let d = d0.clamp(distance(c.max_bend), distance(c.min_bend));
    let along = (a * a - b * b + d * d) / (2. * d);
    let height = (a * a - along * along).max(0.).sqrt();
    let middle = add(root, add(mul(x, along), mul(y, height)));
    let end = add(root, mul(x, d));
    let u = norm(sub(middle, root)).ok_or_else(|| fail("Invalid upper segment"))?;
    let v = norm(sub(end, middle)).ok_or_else(|| fail("Invalid lower segment"))?;
    Ok((frame(u, z, root), frame(v, z, middle)))
}
fn fail(s: &str) -> crate::Error {
    error("INVALID_REFERENCE", EXT, s)
}
fn check_numbers(c: &Constraint) -> Result<()> {
    if ![c.upper_length, c.lower_length, c.min_bend, c.max_bend]
        .iter()
        .all(|v| v.is_finite())
        || !(0.01..=100000.).contains(&c.upper_length)
        || !(0.01..=100000.).contains(&c.lower_length)
        || c.min_bend < 0.
        || c.max_bend < c.min_bend
        || c.max_bend > 179.9
    {
        return Err(fail("IK lengths must be positive; bend limits 0–179.9°"));
    }
    Ok(())
}
fn rows(doc: &Document) -> Result<Vec<(String, Constraint)>> {
    let Some(v) = doc.extensions.get(EXT) else {
        return Ok(vec![]);
    };
    let rows = v
        .as_object()
        .ok_or_else(|| fail("Malformed IK constraints"))?;
    if rows.len() > 64 {
        return Err(fail("At most 64 two-bone constraints"));
    }
    rows.iter()
        .map(|(id, v)| {
            Ok((
                id.clone(),
                serde_json::from_value(v.clone())
                    .map_err(|_| fail("Malformed two-bone constraint"))?,
            ))
        })
        .collect()
}
pub fn get(doc: &Document, id: &str) -> Option<Constraint> {
    doc.extensions
        .get(EXT)?
        .get(id)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}
pub fn member(doc: &Document, id: &str) -> bool {
    rows(doc)
        .ok()
        .is_some_and(|rs| rs.iter().any(|(upper, c)| upper == id || c.middle == id))
}
pub fn participants(doc: &Document, id: &str) -> bool {
    rows(doc).ok().is_some_and(|rs| {
        rs.iter()
            .any(|(upper, c)| upper == id || c.middle == id || c.target == id || c.pole == id)
    })
}
pub fn null(l: &Layer) -> bool {
    l.kind == "null"
        && l.scene_3d
        && l.spatial_coordinates
        && l.object_transform.is_some()
        && l.modifiers.is_empty()
        && l.expressions.is_empty()
}
pub fn validate(doc: &Document) -> Result<()> {
    let rs = rows(doc)?;
    if !rs.is_empty() && !doc.required_features.iter().any(|f| f == FEATURE) {
        return Err(fail("Missing two-bone IK feature"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for (upper, c) in rs {
        check_numbers(&c)?;
        for id in [&upper, &c.middle, &c.target, &c.pole] {
            if !seen.insert(id.clone()) {
                return Err(fail("IK requires four distinct, independently owned Nulls"));
            }
        }
        let comp = doc
            .compositions
            .iter()
            .find(|co| co.layers.iter().any(|l| l.id == upper))
            .ok_or_else(|| fail("IK upper Null missing"))?;
        for id in [&upper, &c.middle, &c.target, &c.pole] {
            let l = comp
                .layers
                .iter()
                .find(|l| &l.id == id && null(l))
                .ok_or_else(|| fail("IK requires four native 3D Nulls in the same composition"))?;
            let tr = l.object_transform.as_ref().unwrap();
            if tr.scale != [1.; 3]
                || tr.anchor != [0.; 3]
                || l.tracks
                    .iter()
                    .any(|t| t.property.starts_with("objectScale"))
                || !l.animation_nodes.is_empty()
                || crate::mograph_spatial_publication::member(doc, id)
            {
                return Err(fail(
                    "IK Nulls require unit scale, zero anchor and native keyframes only",
                ));
            }
            if id == &c.middle {
                if p::link(doc, id).and_then(|v| v.parent).as_deref() != Some(upper.as_str()) {
                    return Err(fail("Parent the middle Null to the upper Null first"));
                }
            } else if p::link(doc, id).is_some() {
                return Err(fail(
                    "Upper, target and pole Nulls must be independent (no parent link)",
                ));
            }
        }
    }
    Ok(())
}
pub fn set(doc: &Document, upper: &str, c: Option<Constraint>) -> Result<Document> {
    let mut next = doc.clone();
    if let Some(c) = c {
        next.extensions
            .entry(EXT.into())
            .or_insert_with(|| serde_json::json!({}))[upper] =
            serde_json::to_value(c).map_err(|_| fail("Malformed constraint"))?;
        crate::editor::feature(&mut next, FEATURE);
    } else if let Some(m) = next.extensions.get_mut(EXT).and_then(|v| v.as_object_mut()) {
        m.remove(upper);
    }
    next.validate()?;
    Ok(next)
}
/// Scoped owner command used by Studio and MCP; never edits a hidden composition.
pub fn assign(
    doc: &Document,
    composition: &str,
    upper: &str,
    c: Option<Constraint>,
) -> Result<Document> {
    let co = doc
        .compositions
        .iter()
        .find(|x| x.id == composition)
        .ok_or_else(|| fail("Composition missing"))?;
    if !co.layers.iter().any(|l| l.id == upper && null(l)) {
        return Err(fail("Upper Null must belong to the granted composition"));
    }
    if c.is_none() && get(doc, upper).is_none() {
        return Err(fail("No IK constraint exists on this upper Null"));
    }
    if let Some(row) = &c {
        for id in [&row.middle, &row.target, &row.pole] {
            if !co.layers.iter().any(|l| &l.id == id) {
                return Err(fail(
                    "IK participant must belong to the granted composition",
                ));
            }
        }
    }
    set(doc, upper, c)
}
/// Only used by layer.inspect after native scope check. Validation already
/// guarantees that all four participant IDs are in this exact composition.
pub fn inspection(doc: &Document, id: &str) -> Option<serde_json::Value> {
    for (upper, c) in rows(doc).ok()? {
        let role = if upper == id {
            "upper"
        } else if c.middle == id {
            "middle"
        } else if c.target == id {
            "target"
        } else if c.pole == id {
            "pole"
        } else {
            continue;
        };
        return Some(
            serde_json::json!({"upper":upper,"role":role,"constraint":c,"space":"Rigid +X bone axis, world scene units"}),
        );
    }
    None
}
pub fn correction(doc: &Document, layer: &Layer, time: Time) -> Result<Option<p::Matrix>> {
    if !doc.extensions.contains_key(EXT) {
        return Ok(None);
    }
    for (upper, c) in rows(doc)? {
        if !c.enabled || (layer.id != upper && layer.id != c.middle) {
            continue;
        }
        let tr = |id: &str| -> Result<crate::document::ObjectTransform> {
            let l = doc
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .ok_or_else(|| fail("IK participant missing"))?;
            crate::evaluate::object_transform(l, time)?.ok_or_else(|| fail("IK transform missing"))
        };
        let a = tr(&upper)?;
        let m = p::local(&a);
        let root = a.position;
        let (up, mid) = solve(
            root,
            tr(&c.target)?.position,
            tr(&c.pole)?.position,
            sub(p::point(m, [1., 0., 0.]), root),
            sub(p::point(m, [0., 1., 0.]), root),
            &c,
        )?;
        let desired = if layer.id == upper { up } else { mid };
        return Ok(Some(p::multiply(
            desired,
            p::inverse(p::local(&tr(&layer.id)?))?,
        )));
    }
    Ok(None)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn c() -> Constraint {
        Constraint {
            middle: "m".into(),
            target: "t".into(),
            pole: "p".into(),
            upper_length: 5.,
            lower_length: 3.,
            min_bend: 0.,
            max_bend: 170.,
            enabled: true,
        }
    }
    fn len(v: V) -> f64 {
        dot(v, v).sqrt()
    }
    #[test]
    fn reach_limits_pole_and_collinear() {
        for (target, pole) in [
            ([6., 0., 0.], [0., 5., 0.]),
            ([80., 0., 0.], [0., 5., 0.]),
            ([0.; 3], [0.; 3]),
            ([0., 0., -4.], [0., 0., -8.]),
        ] {
            let c = c();
            let (a, b) = solve([0.; 3], target, pole, [1., 0., 0.], [0., 1., 0.], &c).unwrap();
            let mid = p::point(a, [5., 0., 0.]);
            let end = p::point(b, [3., 0., 0.]);
            assert!(len(sub(mid, p::point(b, [0.; 3]))) < 1e-8);
            assert!((len(mid) - 5.).abs() < 1e-8);
            assert!((len(sub(end, mid)) - 3.).abs() < 1e-8);
            assert!(a.iter().chain(b.iter()).all(|v| v.is_finite()));
        }
        let (a, b) = solve(
            [0.; 3],
            [6., 0., 0.],
            [0., -5., 0.],
            [1., 0., 0.],
            [0., 1., 0.],
            &c(),
        )
        .unwrap();
        assert!(p::point(a, [5., 0., 0.])[1] < 0.);
        assert!(len(sub(p::point(b, [3., 0., 0.]), [6., 0., 0.])) < 1e-8);
    }
}
