//! Versioned, project-owned procedural geometry; no generated OBJ files.
use crate::{
    document::{Document, ProjectItem},
    editor, error,
    media::MeshGeometry,
    session::Command,
    Result,
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, OnceLock};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Primitive {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourceSettings>,
    pub version: u32,
    pub kind: String,
    pub segments: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSettings {
    pub scale: [f64; 3],
    pub color: [f64; 3],
}
impl Default for SourceSettings {
    fn default() -> Self {
        Self {
            scale: [1.; 3],
            color: crate::lighting::Surface::default().color,
        }
    }
}
pub fn source_scale(item: &ProjectItem) -> [f64; 3] {
    item.primitive
        .as_ref()
        .and_then(|p| p.source.as_ref())
        .map_or([1.; 3], |s| s.scale)
}
/// Shared geometry edits preserve instance animation. Explicit source-color edits
/// update every referencing material, preserving all non-color material settings.
pub fn edit_source(
    doc: &Document,
    id: &str,
    name: String,
    primitive: Primitive,
) -> Result<Document> {
    primitive.validate()?;
    let mut next = doc.clone();
    let item = next
        .assets
        .iter_mut()
        .find(|a| a.id == id && a.primitive.is_some())
        .ok_or_else(|| error("INVALID_REFERENCE", id, "Choose a native 3D source"))?;
    let old = item
        .primitive
        .as_ref()
        .unwrap()
        .source
        .clone()
        .unwrap_or_default();
    let new = primitive.source.clone().unwrap_or_default();
    item.name = name;
    item.primitive = Some(primitive);
    if old.color != new.color {
        crate::lighting::update_source_color(&mut next, id, new.color)?;
    }
    editor::feature(&mut next, "primitive-source-properties.v1");
    next.validate()?;
    Ok(next)
}
impl Primitive {
    pub fn validate(&self) -> Result<()> {
        if self.source.as_ref().is_some_and(|s| {
            s.scale
                .iter()
                .any(|v| !v.is_finite() || !(0.001..=1000.).contains(v))
                || s.color
                    .iter()
                    .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
        }) || self.version != 1
            || !["cube", "sphere", "cylinder"].contains(&self.kind.as_str())
            || !(8..=64).contains(&self.segments)
        {
            return Err(error(
                "INVALID_GEOMETRY",
                "primitive",
                "Version 1 cube/sphere/cylinder and 8–64 segments required",
            ));
        }
        Ok(())
    }
}
type GeometryCache = Mutex<Vec<(Primitive, Arc<MeshGeometry>)>>;
static CACHE: OnceLock<GeometryCache> = OnceLock::new();
pub fn geometry(p: &Primitive) -> Result<Arc<MeshGeometry>> {
    p.validate()?;
    let cache = CACHE.get_or_init(|| Mutex::new(vec![]));
    if let Some((_, mesh)) = cache.lock().unwrap().iter().find(|(key, _)| key == p) {
        return Ok(mesh.clone());
    }
    let mut vertices = vec![];
    let mut faces = vec![];
    let n = p.segments as usize;
    if p.kind == "cube" {
        vertices = vec![
            [-1., -1., -1.],
            [1., -1., -1.],
            [1., 1., -1.],
            [-1., 1., -1.],
            [-1., -1., 1.],
            [1., -1., 1.],
            [1., 1., 1.],
            [-1., 1., 1.],
        ];
        faces = vec![
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [3, 7, 6],
            [3, 6, 2],
            [0, 4, 7],
            [0, 7, 3],
            [1, 2, 6],
            [1, 6, 5],
        ];
    } else if p.kind == "sphere" {
        vertices.push([0., 1., 0.]);
        let rings = n / 2;
        for y in 1..rings {
            let latitude = std::f32::consts::PI * y as f32 / rings as f32;
            for x in 0..n {
                let longitude = std::f32::consts::TAU * x as f32 / n as f32;
                vertices.push([
                    latitude.sin() * longitude.cos(),
                    latitude.cos(),
                    latitude.sin() * longitude.sin(),
                ]);
            }
        }
        let bottom = vertices.len();
        vertices.push([0., -1., 0.]);
        for x in 0..n {
            let next = (x + 1) % n;
            faces.push([0, 1 + next, 1 + x]);
            for y in 0..rings - 2 {
                let a = 1 + y * n + x;
                let b = 1 + y * n + next;
                faces.push([a, b, a + n]);
                faces.push([b, b + n, a + n]);
            }
            let last = 1 + (rings - 2) * n;
            faces.push([bottom, last + x, last + next]);
        }
    } else {
        for y in [-1., 1.] {
            for x in 0..n {
                let a = std::f32::consts::TAU * x as f32 / n as f32;
                vertices.push([a.cos(), y, a.sin()]);
            }
        }
        vertices.push([0., -1., 0.]);
        vertices.push([0., 1., 0.]);
        for x in 0..n {
            let next = (x + 1) % n;
            faces.push([x, x + n, next]);
            faces.push([next, x + n, next + n]);
            faces.push([2 * n, x, next]);
            faces.push([2 * n + 1, next + n, x + n]);
        }
    }
    let mesh = Arc::new((vertices, faces));
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 16 {
        cache.remove(0);
    }
    cache.push((p.clone(), mesh.clone()));
    Ok(mesh)
}
pub fn source_geometry(item: &ProjectItem) -> Result<Arc<MeshGeometry>> {
    if let Some(p) = &item.primitive {
        geometry(p)
    } else {
        crate::media::mesh_geometry(std::path::Path::new(
            item.path
                .as_deref()
                .ok_or_else(|| error("MISSING_MEDIA", &item.id, "Mesh source missing"))?,
        ))
    }
}
pub fn add(doc: &Document, kind: &str) -> Result<(Document, String)> {
    let p = Primitive {
        source: None,
        version: 1,
        kind: kind.into(),
        segments: 32,
    };
    p.validate()?;
    let mut d = doc.clone();
    let source = editor::unique_layer_id(&d);
    d.assets.push(ProjectItem {
        primitive: Some(p),
        path_geometry: None,
        shape: None,
        path: None,
        duration: None,
        id: source.clone(),
        name: format!("3D {kind}"),
        kind: "mesh".into(),
        size: [320., 320.],
        color_linear: [1.; 4],
    });
    for f in ["project-items.v1", "native-primitives.v1"] {
        editor::feature(&mut d, f);
    }
    let (id, Command::ReplaceDocument { document: next }) = editor::instance(&d, &source)? else {
        unreachable!()
    };
    d = crate::scene3d::toggle(&next, std::slice::from_ref(&id), true)?;
    let c = d.composition();
    let position = [c.width as f64 * 0.5, c.height as f64 * 0.5, 0.];
    let layer = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    layer.object_transform.as_mut().unwrap().position = position;
    layer.object_transform.as_mut().unwrap().rotation = [15., 25., 0.];
    let light = crate::lighting::light(&d);
    crate::lighting::set(&mut d, &id, Default::default(), light)?;
    d.validate()?;
    Ok((d, id))
}

/// Analytic corner normals transformed by the affine cofactor (inverse transpose
/// up to determinant). Preserves sharp caps; handles nonuniform/negative scale.
/// Singular transforms safely produce zero normals instead of NaN/Inf.
pub fn shading_normals(
    p: &Primitive,
    mesh: &MeshGeometry,
    basis: [[f64; 3]; 3],
) -> Vec<[[f64; 3]; 3]> {
    fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }
    let cofactors = [
        cross(basis[1], basis[2]),
        cross(basis[2], basis[0]),
        cross(basis[0], basis[1]),
    ];
    mesh.1
        .iter()
        .map(|face| {
            let points = face.map(|i| mesh.0[i].map(f64::from));
            let a = std::array::from_fn(|i| points[1][i] - points[0][i]);
            let b = std::array::from_fn(|i| points[2][i] - points[0][i]);
            let flat = cross(a, b);
            let cap = points.iter().all(|v| (v[1] - points[0][1]).abs() < 1e-6);
            points.map(|v| {
                let n = match p.kind.as_str() {
                    "sphere" => v,
                    "cylinder" if !cap => [v[0], 0., v[2]],
                    _ => flat,
                };
                let transformed: [f64; 3] =
                    std::array::from_fn(|i| (0..3).map(|j| n[j] * cofactors[j][i]).sum());
                let len = transformed
                    .iter()
                    .map(|v| v * v)
                    .sum::<f64>()
                    .sqrt()
                    .max(1e-12);
                transformed.map(|v| v / len)
            })
        })
        .collect()
}

/// Version-one per-corner UVs: cube face projection, sphere longitude/latitude,
/// cylinder longitude/height with planar caps. U seams never span a whole face.
pub fn texture_coordinates(p: &Primitive) -> Result<Arc<crate::media::CornerUvs>> {
    let mesh = geometry(p)?;
    let n = p.segments as usize;
    let rings = n / 2;
    let mut result = Vec::with_capacity(mesh.1.len());
    for (face_index, face) in mesh.1.iter().enumerate() {
        let mut uv = [[0.; 2]; 3];
        if p.kind == "cube" {
            for (corner, &index) in face.iter().enumerate() {
                let [x, y, z] = mesh.0[index].map(f64::from);
                let xy = match face_index / 2 {
                    0 => [-x, y],
                    1 => [x, y],
                    2 => [x, z],
                    3 => [x, -z],
                    4 => [z, y],
                    _ => [-z, y],
                };
                uv[corner] = xy.map(|v| (v + 1.) * 0.5);
            }
        } else if p.kind == "cylinder" && face_index % 4 >= 2 {
            for (corner, &index) in face.iter().enumerate() {
                let [x, _, z] = mesh.0[index].map(f64::from);
                uv[corner] = [(x + 1.) * 0.5, (z + 1.) * 0.5];
            }
        } else {
            let mut pole = None;
            for (corner, &index) in face.iter().enumerate() {
                if p.kind == "sphere" {
                    if index == 0 || index == mesh.0.len() - 1 {
                        pole = Some(corner);
                        uv[corner][1] = if index == 0 { 1. } else { 0. };
                    } else {
                        uv[corner] = [
                            ((index - 1) % n) as f64 / n as f64,
                            1. - ((index - 1) / n + 1) as f64 / rings as f64,
                        ];
                    }
                } else {
                    uv[corner] = [
                        (index % n) as f64 / n as f64,
                        if index < n { 0. } else { 1. },
                    ];
                }
            }
            let values: Vec<f64> = (0..3)
                .filter(|i| Some(*i) != pole)
                .map(|i| uv[i][0])
                .collect();
            let min = values.iter().copied().fold(f64::INFINITY, f64::min);
            let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            if max - min > 0.5 {
                for (i, v) in uv.iter_mut().enumerate() {
                    if Some(i) != pole && v[0] < 0.5 {
                        v[0] += 1.;
                    }
                }
            }
            if let Some(i) = pole {
                uv[i][0] = (uv[(i + 1) % 3][0] + uv[(i + 2) % 3][0]) * 0.5;
            }
        }
        result.push(Some(uv));
    }
    Ok(Arc::new(result))
}
