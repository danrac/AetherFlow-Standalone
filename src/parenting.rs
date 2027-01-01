//! Validated 2D parenting with bind offsets preserving current world placement.
use crate::{
    document::{Document, Layer, Time},
    error, evaluate, Result,
};
use serde::{Deserialize, Serialize};
pub const EXT: &str = "org.aetherflow.parenting";
pub type Matrix = [f64; 6];
pub const IDENTITY: Matrix = [1., 0., 0., 1., 0., 0.];
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub parent: Option<String>,
    pub offset: Matrix,
}
pub fn point(m: Matrix, p: [f64; 2]) -> [f64; 2] {
    [
        m[0] * p[0] + m[2] * p[1] + m[4],
        m[1] * p[0] + m[3] * p[1] + m[5],
    ]
}
pub fn multiply(a: Matrix, b: Matrix) -> Matrix {
    let p = point(a, [b[4], b[5]]);
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        p[0],
        p[1],
    ]
}
pub fn inverse(m: Matrix) -> Result<Matrix> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det == 0. || !det.is_finite() {
        return Err(error(
            "INVALID_TRANSFORM",
            EXT,
            "Parent transform is not invertible",
        ));
    }
    Ok([
        m[3] / det,
        -m[1] / det,
        -m[2] / det,
        m[0] / det,
        (m[2] * m[5] - m[3] * m[4]) / det,
        (m[1] * m[4] - m[0] * m[5]) / det,
    ])
}
pub fn link(doc: &Document, id: &str) -> Option<Link> {
    doc.extensions
        .get(EXT)?
        .get(id)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}
pub fn active(doc: &Document) -> bool {
    crate::mograph_spatial_publication::has_2d(doc)||doc.extensions
        .get(EXT)
        .and_then(|v| v.as_object())
        .is_some_and(|m| !m.is_empty())
}
pub fn correction(doc: &Document, l: &Layer, t: Time) -> Result<Matrix> {
    let prior=correction_inner(doc,l,t,0)?;
    if !crate::mograph_spatial_publication::member(doc,&l.id){return Ok(prior)}
    let m=crate::mograph_spatial_publication::correction(doc,&l.id,t)?;
    Ok(multiply([m[0],m[4],m[1],m[5],m[3],m[7]],prior))
}
fn correction_inner(doc: &Document, l: &Layer, t: Time, depth: usize) -> Result<Matrix> {
    if depth >= 32 {
        return Err(error(
            "INVALID_REFERENCE",
            EXT,
            "Parent chain exceeds 32 layers",
        ));
    }
    if let Some(link) = link(doc, &l.id) {
        if let Some(parent) = link.parent {
            let p = doc
                .composition()
                .layers
                .iter()
                .find(|l| l.id == parent)
                .ok_or_else(|| error("INVALID_REFERENCE", EXT, "Parent missing"))?;
            return Ok(multiply(
                multiply(correction_inner(doc, p, t, depth + 1)?, {
                    let mut p = p.clone();
                    p.render_time = None;
                    local(&p, t)?
                }),
                link.offset,
            ));
        }
        return Ok(link.offset);
    }
    Ok(IDENTITY)
}
pub(crate) fn local(l: &Layer, t: Time) -> Result<Matrix> {
    let (p, _) = evaluate::layer_values(l, t)?;
    let tr = evaluate::transform(l, t)?;
    let (s, c) = tr.rotation.to_radians().sin_cos();
    let m = [
        c * tr.scale[0],
        s * tr.scale[0],
        -s * tr.scale[1],
        c * tr.scale[1],
        0.,
        0.,
    ];
    let a = point(m, tr.anchor);
    Ok([m[0], m[1], m[2], m[3], p[0] - a[0], p[1] - a[1]])
}
pub fn world(doc: &Document, l: &Layer, t: Time) -> Result<Matrix> {
    let local_time=l.render_time.unwrap_or(t);
    if crate::mograph_spatial_publication::member(doc,&l.id){
        return Ok(multiply(correction(doc,l,t)?,local(l,local_time)?));
    }
    Ok(multiply(correction(doc,l,local_time)?,local(l,local_time)?))
}
pub fn assign(doc: &Document, child: &str, parent: Option<&str>, t: Time) -> Result<Document> {
    let mut d = doc.clone();
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == child)
        .ok_or_else(|| error("INVALID_REFERENCE", child, "Layer missing"))?;
    let previous = correction(doc, layer, t)?;
    let offset = if let Some(id) = parent {
        let p = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .ok_or_else(|| error("INVALID_REFERENCE", id, "Parent missing"))?;
        multiply(inverse(world(doc, p, t)?)?, previous)
    } else {
        previous
    };
    d.extensions
        .entry(EXT.into())
        .or_insert_with(|| serde_json::json!({}))[child] = serde_json::to_value(Link {
        parent: parent.map(str::to_owned),
        offset,
    })
    .unwrap();
    if !d
        .required_features
        .iter()
        .any(|f| f == "layer-parenting.v1")
    {
        d.required_features.push("layer-parenting.v1".into());
    }
    d.validate()?;
    Ok(d)
}
pub fn validate(doc: &Document) -> Result<()> {
    let Some(value) = doc.extensions.get(EXT) else {
        return Ok(());
    };
    let fail = || {
        error(
            "INVALID_REFERENCE",
            EXT,
            "Parenting requires valid same-composition 2D layers, finite offsets, and no cycles (maximum 32 layers)",
        )
    };
    let links = value.as_object().ok_or_else(fail)?;
    if !links.is_empty()
        && !doc
            .required_features
            .iter()
            .any(|f| f == "layer-parenting.v1")
    {
        return Err(error(
            "UNSUPPORTED_FEATURE",
            EXT,
            "Declare layer-parenting.v1",
        ));
    }
    for (id, value) in links {
        let item: Link = serde_json::from_value(value.clone()).map_err(|_| fail())?;
        if item.offset.iter().any(|x| !x.is_finite() || x.abs() > 1e12)
            || inverse(item.offset).is_err()
        {
            return Err(fail());
        }
        let comp = doc
            .compositions
            .iter()
            .find(|c| c.layers.iter().any(|l| &l.id == id && !l.scene_3d))
            .ok_or_else(fail)?;
        let mut seen = std::collections::BTreeSet::from([id.clone()]);
        let mut next = item.parent;
        while let Some(p) = next {
            if !seen.insert(p.clone())
                || seen.len() > 32
                || !comp.layers.iter().any(|l| l.id == p && !l.scene_3d)
            {
                return Err(fail());
            }
            next = links
                .get(&p)
                .map(|v| serde_json::from_value::<Link>(v.clone()).map_err(|_| fail()))
                .transpose()?
                .and_then(|l| l.parent);
        }
    }
    Ok(())
}
