//! Affine XYZ parenting for scene layers.
use crate::{
    document::{Document, Layer, ObjectTransform, Time},
    error, evaluate, Result,
};
use serde::{Deserialize, Serialize};

pub const EXT: &str = "org.aetherflow.parenting-3d-translation";
pub const FEATURE: &str = "scene-3d-affine-parenting.v1";
pub const NULL_PARENTING_FEATURE:&str="scene-3d-null-parenting.v1";
const LEGACY_FEATURE: &str = "scene-3d-translation-parenting.v1";
pub type Matrix = [f64; 16];
pub const IDENTITY: Matrix = [
    1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
];

fn read_matrix<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Matrix, D::Error> {
    let values = Vec::<f64>::deserialize(d)?;
    match values.len() {
        16 => values
            .try_into()
            .map_err(|_| serde::de::Error::custom("invalid matrix")),
        // Accept translation-only links written by the earlier feature slice.
        3 => Ok(translation([values[0], values[1], values[2]])),
        _ => Err(serde::de::Error::custom("expected 3 or 16 matrix values")),
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub parent: Option<String>,
    #[serde(deserialize_with = "read_matrix")]
    pub offset: Matrix,
}

pub fn eligible_child(layer: &Layer) -> bool {
    layer.scene_3d && layer.camera.is_none() && layer.kind != "light" && (layer.kind!="null"||layer.modifiers.is_empty())
}
pub fn eligible_parent(layer: &Layer) -> bool {
    (layer.scene_3d || (layer.kind=="null"&&layer.modifiers.is_empty())) && layer.camera.is_none() && layer.kind != "light"
}
/// Embed the actual 2D Null affine XY world transform; Z is untouched.
fn planar_null_world(doc:&Document,parent:&Layer,time:Time)->Result<Matrix>{
    if parent.scene_3d||parent.kind!="null"||!parent.modifiers.is_empty(){return Err(error("INVALID_REFERENCE",EXT,"Only a native 2D Null can parent a 3D layer"));}
    let [a,b,c,d,x,y]=crate::parenting::world(doc,parent,time)?;
    Ok([a,c,0.,x,b,d,0.,y,0.,0.,1.,0.,0.,0.,0.,1.])
}
pub fn multiply(a: Matrix, b: Matrix) -> Matrix {
    std::array::from_fn(|i| {
        let row = i / 4;
        let col = i % 4;
        (0..4).map(|k| a[row * 4 + k] * b[k * 4 + col]).sum()
    })
}
pub fn point(m: Matrix, p: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|r| m[r * 4] * p[0] + m[r * 4 + 1] * p[1] + m[r * 4 + 2] * p[2] + m[r * 4 + 3])
}
pub fn translation(p: [f64; 3]) -> Matrix {
    let mut m = IDENTITY;
    m[3] = p[0];
    m[7] = p[1];
    m[11] = p[2];
    m
}
pub fn inverse(m: Matrix) -> Result<Matrix> {
    // Gauss-Jordan inversion with pivoting is stable for the bounded scene transforms.
    let mut a = [[0.; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            a[r][c] = m[r * 4 + c];
        }
        a[r][r + 4] = 1.;
    }
    for col in 0..4 {
        let pivot = (col..4)
            .max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))
            .unwrap();
        if !a[pivot][col].is_finite() || a[pivot][col].abs() < 1e-15 {
            return Err(error(
                "INVALID_TRANSFORM",
                EXT,
                "Parent transform is not invertible",
            ));
        }
        a.swap(col, pivot);
        let divisor = a[col][col];
        for v in &mut a[col] {
            *v /= divisor;
        }
        for r in 0..4 {
            if r != col {
                let f = a[r][col];
                let pivot_row = a[col];
                for (value, pivot_value) in a[r].iter_mut().zip(pivot_row) {
                    *value -= f * pivot_value;
                }
            }
        }
    }
    Ok(std::array::from_fn(|i| a[i / 4][i % 4 + 4]))
}
pub(crate) fn local(object: &ObjectTransform) -> Matrix {
    let mut linear = IDENTITY;
    // Match the scene renderer's X/Y/Z rotation order.
    for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
        let (s, c) = object.rotation[axis].to_radians().sin_cos();
        let mut r = IDENTITY;
        r[a * 4 + a] = c;
        r[a * 4 + b] = -s;
        r[b * 4 + a] = s;
        r[b * 4 + b] = c;
        linear = multiply(r, linear);
    }
    let mut scale = IDENTITY;
    for i in 0..3 {
        scale[i * 4 + i] = object.scale[i];
    }
    let pivot = translation(object.anchor);
    multiply(
        translation(object.position),
        multiply(
            pivot,
            multiply(
                linear,
                multiply(scale, translation(object.anchor.map(|v| -v))),
            ),
        ),
    )
}
pub fn link(doc: &Document, id: &str) -> Option<Link> {
    doc.extensions
        .get(EXT)?
        .get(id)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}
pub fn correction(doc: &Document, layer: &Layer, time: Time) -> Result<Matrix> {
    let prior=correction_without_spatial(doc,layer,time)?;
    if !crate::mograph_spatial_publication::member(doc,&layer.id){return Ok(prior)}
    Ok(multiply(crate::mograph_spatial_publication::correction(doc,&layer.id,time)?,prior))
}
/// Instance source evaluation owns its own explicitly connected group;
/// do not apply a separate direct-member publication twice.
pub(crate) fn correction_without_spatial(doc:&Document,layer:&Layer,time:Time)->Result<Matrix>{
    correction_inner(doc,layer,time,0)
}
fn correction_inner(doc: &Document, layer: &Layer, time: Time, depth: usize) -> Result<Matrix> {
    if depth >= 32 {
        return Err(error(
            "INVALID_REFERENCE",
            EXT,
            "Parent chain exceeds 32 layers",
        ));
    }
    if let Some(matrix)=crate::ik::correction(doc,layer,time)?{return Ok(matrix);}
    let Some(l) = link(doc, &layer.id) else {
        return Ok(IDENTITY);
    };
    let Some(parent_id) = l.parent else {
        return Ok(l.offset);
    };
    let parent = doc
        .composition()
        .layers
        .iter()
        .find(|p| p.id == parent_id)
        .ok_or_else(|| error("INVALID_REFERENCE", EXT, "Parent missing"))?;
    if !parent.scene_3d{return Ok(multiply(planar_null_world(doc,parent,time)?,l.offset));}
    let parent_local = crate::rigging::evaluated_transform(doc,parent,time)?
        .ok_or_else(|| error("INVALID_REFERENCE", EXT, "3D parent transform missing"))?;
    let parent_correction = correction_inner(doc, parent, time, depth + 1)?;
    let parent_world = if doc.required_features.iter().any(|f| f == FEATURE) {
        multiply(parent_correction, local(&parent_local))
    } else {
        // Preserve the original translation-only behavior for old documents.
        multiply(parent_correction, translation(parent_local.position))
    };
    Ok(multiply(parent_world, l.offset))
}
pub fn assign(
    doc: &Document,
    child_id: &str,
    parent_id: Option<&str>,
    time: Time,
) -> Result<Document> {
    let child = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == child_id && eligible_child(l))
        .ok_or_else(|| error("INVALID_REFERENCE", child_id, "3D child missing"))?;
    let previous = correction(doc, child, time)?;
    let offset = if let Some(id) = parent_id {
        let parent = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id && eligible_parent(l))
            .ok_or_else(|| error("INVALID_REFERENCE", id, "3D parent missing"))?;
        let world=if parent.scene_3d{
            let parent_transform=crate::rigging::evaluated_transform(doc,parent,time)?.ok_or_else(||error("INVALID_REFERENCE",id,"3D transform missing"))?;
            multiply(correction(doc,parent,time)?,local(&parent_transform))
        }else{planar_null_world(doc,parent,time)?};
        multiply(inverse(world)?,previous)
    } else {
        previous
    };
    let mut next = doc.clone();
    next.extensions
        .entry(EXT.into())
        .or_insert_with(|| serde_json::json!({}))[child_id] = serde_json::to_value(Link {
        parent: parent_id.map(str::to_owned),
        offset,
    })
    .unwrap();
    if !next.required_features.iter().any(|f| f == FEATURE) {
        next.required_features.push(FEATURE.into());
    }
    if child.kind=="null"||parent_id.is_some_and(|id|doc.composition().layers.iter().any(|l|l.id==id&&!l.scene_3d)){
        crate::editor::feature(&mut next,NULL_PARENTING_FEATURE);
    }
    next.validate()?;
    Ok(next)
}
pub fn validate(doc: &Document) -> Result<()> {
    let Some(value) = doc.extensions.get(EXT) else {
        return Ok(());
    };
    let links = value
        .as_object()
        .ok_or_else(|| error("INVALID_REFERENCE", EXT, "Expected link object"))?;
    if !links.is_empty()
        && !doc
            .required_features
            .iter()
            .any(|f| f == FEATURE || f == LEGACY_FEATURE)
    {
        return Err(error(
            "UNSUPPORTED_FEATURE",
            EXT,
            "Declare scene-3d-affine-parenting.v1",
        ));
    }
    for (id, value) in links {
        let affine_offset = value
            .get("offset")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|values| values.len() == 16);
        if affine_offset && !doc.required_features.iter().any(|f| f == FEATURE) {
            return Err(error(
                "UNSUPPORTED_FEATURE",
                EXT,
                "Affine links require scene-3d-affine-parenting.v1",
            ));
        }
        let item: Link = serde_json::from_value(value.clone())
            .map_err(|_| error("INVALID_REFERENCE", EXT, "Malformed link"))?;
        if item.offset.iter().any(|v| !v.is_finite() || v.abs() > 1e12)
            || inverse(item.offset).is_err()
        {
            return Err(error("INVALID_VALUE", EXT, "Invalid bind offset"));
        }
        let comp = doc
            .compositions
            .iter()
            .find(|c| c.layers.iter().any(|l| &l.id == id && eligible_child(l)))
            .ok_or_else(|| {
                error(
                    "INVALID_REFERENCE",
                    EXT,
                    "Child must be a same-composition 3D layer",
                )
            })?;
        if comp.layers.iter().any(|l|l.id==*id&&l.kind=="null")&&!doc.required_features.iter().any(|f|f==NULL_PARENTING_FEATURE){return Err(error("UNSUPPORTED_FEATURE",EXT,"3D Null child requires scene-3d-null-parenting.v1"));}
        let mut seen = std::collections::BTreeSet::from([id.clone()]);
        let mut parent = item.parent;
        while let Some(p) = parent {
            if !seen.insert(p.clone()) || seen.len() > 32 {
                return Err(error(
                    "INVALID_REFERENCE",
                    EXT,
                    "Parent cycle or excessive depth",
                ));
            }
            if !comp.layers.iter().any(|l| l.id == p && eligible_parent(l)) {
                return Err(error(
                    "INVALID_REFERENCE",
                    EXT,
                    "Parent must be a same-composition 3D layer",
                ));
            }
            if comp.layers.iter().any(|l|l.id==p&&!l.scene_3d){
                if !doc.required_features.iter().any(|f|f==NULL_PARENTING_FEATURE){return Err(error("UNSUPPORTED_FEATURE",EXT,"Planar Null parent requires scene-3d-null-parenting.v1"));}
                break;
            }
            parent = links
                .get(&p)
                .map(|v| {
                    serde_json::from_value::<Link>(v.clone())
                        .map_err(|_| error("INVALID_REFERENCE", EXT, "Malformed link"))
                })
                .transpose()?
                .and_then(|l| l.parent);
        }
    }
    Ok(())
}
