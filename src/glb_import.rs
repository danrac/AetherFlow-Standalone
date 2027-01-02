//! Bounded static GLB 2.0 -> native editable mesh import.
//!
//! This is an import adapter, not a glTF renderer. The accepted geometry is
//! converted to the existing managed OBJ backing format, with image/material
//! resources registered as editable project assets. Unsupported scene features
//! are refused rather than silently flattened or stripped.
use crate::{
    document::{Document, ProjectItem},
    lighting::{Model, Surface},
    mesh_texture::{Address, Filter, Mapping},
    text3d::materials::{self, Material},
    Error, Result,
};
use image::{DynamicImage, GenericImageView, ImageFormat, ImageReader, Limits};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};

mod obj_mtl;
pub use obj_mtl::prepare_obj_mtl;

pub const EXT: &str = "org.aetherflow.imported-mesh-defaults";
pub const FEATURE: &str = "imported-mesh-defaults.v1";
pub const ASSEMBLY_EXT: &str = "org.aetherflow.imported-mesh-assemblies";
pub const ASSEMBLY_FEATURE: &str = "imported-mesh-assemblies.v1";
const PART_LIMIT: usize = 128;
const MATERIAL_LIMIT: usize = 64;
const MANAGED_LIMIT: usize = 256 * 1024 * 1024;
pub(crate) const ASSEMBLY_MESH_SIZE: f64 = 512.;
pub(crate) const ASSEMBLY_UNIT: f64 = ASSEMBLY_MESH_SIZE * 0.32;
const FILE_LIMIT: usize = 128 * 1024 * 1024;
const JSON_LIMIT: usize = 4 * 1024 * 1024;
const VERTEX_LIMIT: usize = 100_000;
// The current GPU raster group limit is lower than OBJ's parser limit.
const TRIANGLE_LIMIT: usize = 65_536;
const NODE_LIMIT: usize = 256;
const IMAGE_DIM_LIMIT: u32 = 4096;

fn invalid(message: impl AsRef<str>) -> Error {
    crate::error("INVALID_GLB", "GLB import", message.as_ref())
}
fn unsupported(message: impl AsRef<str>) -> Error {
    crate::error("UNSUPPORTED_GLB", "GLB import", message.as_ref())
}
fn io_error(error: impl std::fmt::Display) -> Error {
    crate::error("GLB_IMPORT_IO", "GLB import", &error.to_string())
}
fn usize_value(value: &Value, field: &str) -> Result<usize> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| invalid(format!("{field} must be an unsigned integer")))
}
fn field_usize(value: &Value, field: &str) -> Result<usize> {
    usize_value(&value[field], field)
}
fn opt_usize(value: &Value, field: &str, default: usize) -> Result<usize> {
    value
        .get(field)
        .map_or(Ok(default), |v| usize_value(v, field))
}
fn object<'a>(v: &'a Value, label: &str) -> Result<&'a Map<String, Value>> {
    v.as_object()
        .ok_or_else(|| invalid(format!("{label} must be an object")))
}
fn array<'a>(v: &'a Value, label: &str) -> Result<&'a [Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| invalid(format!("{label} must be an array")))
}
fn list<'a>(v: &'a Value, field: &str) -> Result<&'a [Value]> {
    v.get(field).map_or(Ok(&[]), |v| array(v, field))
}
fn lookup<'a>(root: &'a Value, field: &str, index: usize) -> Result<&'a Value> {
    list(root, field)?
        .get(index)
        .ok_or_else(|| invalid(format!("{field}[{index}] is out of range")))
}
fn checked_range(offset: usize, length: usize, limit: usize) -> Result<std::ops::Range<usize>> {
    let end = offset
        .checked_add(length)
        .ok_or_else(|| invalid("Buffer offset overflow"))?;
    if end > limit {
        return Err(invalid("Buffer range exceeds its declared bounds"));
    }
    Ok(offset..end)
}
fn u32_at(bytes: &[u8], at: usize) -> Result<u32> {
    let range = checked_range(at, 4, bytes.len())?;
    Ok(u32::from_le_bytes(bytes[range].try_into().unwrap()))
}
fn chunk<'a>(bytes: &'a [u8], at: &mut usize, kind: u32) -> Result<&'a [u8]> {
    let size = u32_at(bytes, *at)? as usize;
    if size % 4 != 0
        || u32_at(
            bytes,
            at.checked_add(4).ok_or_else(|| invalid("Chunk overflow"))?,
        )? != kind
    {
        return Err(invalid("Invalid GLB chunk type, order or alignment"));
    }
    let start = at.checked_add(8).ok_or_else(|| invalid("Chunk overflow"))?;
    let range = checked_range(start, size, bytes.len())?;
    *at = range.end;
    Ok(&bytes[range])
}
fn parse_container(bytes: &[u8]) -> Result<(Value, &[u8])> {
    if bytes.len() > FILE_LIMIT
        || bytes.len() < 20
        || bytes.get(..4) != Some(b"glTF")
        || u32_at(bytes, 4)? != 2
        || u32_at(bytes, 8)? as usize != bytes.len()
    {
        return Err(invalid(
            "Expected a complete binary glTF 2.0 file, at most 128 MiB",
        ));
    }
    let mut at = 12;
    let json = chunk(bytes, &mut at, 0x4e4f534a)?;
    if json.len() > JSON_LIMIT {
        return Err(invalid("GLB JSON exceeds 4 MiB"));
    }
    let root: Value = serde_json::from_slice(json).map_err(|e| invalid(e.to_string()))?;
    object(&root, "GLB JSON")?;
    if root["asset"]["version"].as_str() != Some("2.0")
        || root["asset"]
            .get("minVersion")
            .is_some_and(|v| v.as_str() != Some("2.0"))
    {
        return Err(unsupported("Only glTF asset version 2.0 is supported"));
    }
    // Reject all declared extensions, even optional, for this strict subset:
    // texture transforms and compression cannot silently disappear.
    for field in [
        "extensionsUsed",
        "extensionsRequired",
        "animations",
        "skins",
        "cameras",
    ] {
        if !list(&root, field)?.is_empty() {
            return Err(unsupported(format!(
                "{field} is not supported; export a static, uncompressed GLB with no extensions"
            )));
        }
    }
    // Defensive check against an extension-bearing object even when an
    // invalid file neglects its top-level extensionsUsed declaration. Extras
    // are opaque metadata, not interpreted extension definitions.
    let mut values = vec![&root];
    while let Some(value) = values.pop() {
        match value {
            Value::Object(entries) => {
                if entries
                    .get("extensions")
                    .is_some_and(|v| !v.as_object().is_some_and(|m| m.is_empty()))
                {
                    return Err(unsupported(
                        "GLB extensions are not supported in this importer",
                    ));
                }
                values.extend(
                    entries
                        .iter()
                        .filter(|(key, _)| key.as_str() != "extras")
                        .map(|(_, v)| v),
                );
            }
            Value::Array(entries) => values.extend(entries),
            _ => {}
        }
    }
    let bin = chunk(bytes, &mut at, 0x004e4942)?;
    // Unknown extension chunks are explicitly refused by this import subset;
    // do not imply general glTF conformance.
    if at != bytes.len() {
        return Err(unsupported("Additional GLB chunks are not supported"));
    }
    let buffers = list(&root, "buffers")?;
    if buffers.len() != 1 || buffers[0].get("uri").is_some() {
        return Err(unsupported("GLB must contain a single embedded BIN buffer; external/data-URI resources are not supported"));
    }
    let size = field_usize(&buffers[0], "byteLength")?;
    if size > bin.len() || bin.len() - size > 3 {
        return Err(invalid("GLB buffer byteLength does not match BIN chunk"));
    }
    Ok((root, &bin[..size]))
}

type Matrix = [[f64; 4]; 4]; // row-major for calculation; glTF input is column-major
const ID: Matrix = [
    [1., 0., 0., 0.],
    [0., 1., 0., 0.],
    [0., 0., 1., 0.],
    [0., 0., 0., 1.],
];
fn mul(a: Matrix, b: Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| a[i][k] * b[k][j]).sum()))
}
fn vec_f64<const N: usize>(value: &Value, default: [f64; N], field: &str) -> Result<[f64; N]> {
    if value.is_null() {
        return Ok(default);
    }
    let list = array(value, field)?;
    if list.len() != N {
        return Err(invalid(format!("{field} needs {N} components")));
    }
    let mut output = [0.; N];
    for (i, v) in list.iter().enumerate() {
        output[i] = v
            .as_f64()
            .filter(|n| n.is_finite() && n.abs() <= 1e9)
            .ok_or_else(|| invalid(format!("Invalid {field} component")))?;
    }
    Ok(output)
}
fn local_matrix(node: &Value) -> Result<Matrix> {
    if let Some(matrix) = node.get("matrix") {
        if ["translation", "rotation", "scale"]
            .iter()
            .any(|name| node.get(name).is_some())
        {
            return Err(invalid("Node cannot specify matrix and TRS together"));
        }
        let flat = vec_f64::<16>(matrix, [0.; 16], "matrix")?;
        let m = std::array::from_fn(|i| std::array::from_fn(|j| flat[4 * j + i]));
        let m: Matrix = m;
        if m[3] != [0., 0., 0., 1.] {
            return Err(unsupported("Node transform must be affine"));
        }
        return Ok(m);
    }
    let t = vec_f64(&node["translation"], [0.; 3], "translation")?;
    let s = vec_f64(&node["scale"], [1.; 3], "scale")?;
    let [x, y, z, w] = vec_f64(&node["rotation"], [0., 0., 0., 1.], "rotation quaternion")?;
    let norm = (x * x + y * y + z * z + w * w).sqrt();
    if norm < 1e-12 || (norm - 1.).abs() > 1e-3 {
        return Err(invalid("Node rotation quaternion must be normalized"));
    }
    let (x, y, z, w) = (x / norm, y / norm, z / norm, w / norm);
    let r = [
        [
            1. - 2. * (y * y + z * z),
            2. * (x * y - z * w),
            2. * (x * z + y * w),
        ],
        [
            2. * (x * y + z * w),
            1. - 2. * (x * x + z * z),
            2. * (y * z - x * w),
        ],
        [
            2. * (x * z - y * w),
            2. * (y * z + x * w),
            1. - 2. * (x * x + y * y),
        ],
    ];
    let mut m = ID;
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = r[i][j] * s[j];
        }
        m[i][3] = t[i];
    }
    Ok(m)
}
fn mesh_nodes(root: &Value) -> Result<Vec<(usize, Matrix, String)>> {
    let scenes = list(root, "scenes")?;
    if scenes.len() != 1 {
        return Err(unsupported(
            "Export exactly one static scene for this importer",
        ));
    }
    if opt_usize(root, "scene", 0)? != 0 {
        return Err(invalid("Invalid active scene index"));
    }
    let nodes = list(root, "nodes")?;
    if nodes.is_empty() || nodes.len() > NODE_LIMIT {
        return Err(invalid("Expected 1–256 scene nodes"));
    }
    let mut seen = BTreeSet::new();
    let mut meshes = Vec::new();
    let mut referenced = BTreeSet::new();
    let mut stack = Vec::new();
    for node in list(&scenes[0], "nodes")?.iter().rev() {
        stack.push((usize_value(node, "scene node")?, ID));
    }
    while let Some((index, parent)) = stack.pop() {
        if !seen.insert(index) {
            return Err(invalid("Scene has a repeated or cyclic node"));
        }
        let node = lookup(root, "nodes", index)?;
        object(node, "node")?;
        if ["skin", "camera", "weights", "extensions"]
            .iter()
            .any(|f| node.get(f).is_some())
        {
            return Err(unsupported(
                "Skinned, camera, morph-weight or extension node",
            ));
        }
        let matrix = mul(parent, local_matrix(node)?);
        if matrix
            .iter()
            .flatten()
            .any(|n| !n.is_finite() || n.abs() > 1e12)
        {
            return Err(invalid("Scene transform overflow"));
        }
        if let Some(id) = node.get("mesh") {
            let mesh=usize_value(id,"mesh")?;
            lookup(root,"meshes",mesh)?;
            referenced.insert(mesh);
            let label=node["name"].as_str().filter(|n|!n.trim().is_empty())
                .unwrap_or("Mesh");
            meshes.push((mesh,matrix,format!("{} {}",label.chars().take(42).collect::<String>(),index+1)));
        }
        for child in list(node, "children")?.iter().rev() {
            stack.push((usize_value(child, "child")?, matrix));
        }
    }
    if seen.len() != nodes.len() {
        return Err(unsupported(
            "Unreferenced nodes are not supported in this first importer",
        ));
    }
    if referenced.len()!=list(root,"meshes")?.len(){
        return Err(unsupported("Remove unreferenced meshes before importing a static scene"));
    }
    if meshes.is_empty(){return Err(invalid("Scene contains no mesh"));}
    Ok(meshes)
}

struct SceneBuffer<'a> {
    root: &'a Value,
    bin: &'a [u8],
}
struct Accessor<'a> {
    bytes: &'a [u8],
    stride: usize,
    count: usize,
    component: usize,
    normalized: bool,
}
impl<'a> SceneBuffer<'a> {
    fn view(&self, index: usize) -> Result<(&'a Value, &'a [u8], usize)> {
        let view = lookup(self.root, "bufferViews", index)?;
        if field_usize(view, "buffer")? != 0 {
            return Err(unsupported(
                "Only the embedded BIN buffer may be referenced",
            ));
        }
        let offset = opt_usize(view, "byteOffset", 0)?;
        let size = field_usize(view, "byteLength")?;
        let range = checked_range(offset, size, self.bin.len())?;
        Ok((view, &self.bin[range], offset))
    }
    fn accessor(
        &self,
        index: usize,
        kind: &str,
        components: usize,
        cap: usize,
        indexed: bool,
    ) -> Result<Accessor<'a>> {
        let a = lookup(self.root, "accessors", index)?;
        if a["type"].as_str() != Some(kind) {
            return Err(invalid(format!("Accessor expected {kind}")));
        }
        if a.get("sparse").is_some() {
            return Err(unsupported("Sparse accessors are not supported"));
        }
        let component = field_usize(a, "componentType")?;
        let width = match component {
            5121 => 1,
            5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(unsupported("Unsupported accessor component type")),
        };
        let count = field_usize(a, "count")?;
        if count == 0 || count > cap {
            return Err(invalid("Accessor count exceeds native import limit"));
        }
        let (view, bytes, base) = self.view(field_usize(a, "bufferView")?)?;
        let offset = opt_usize(a, "byteOffset", 0)?;
        let size = width * components;
        let stride = opt_usize(view, "byteStride", size)?;
        if stride < size
            || stride > 252
            || stride % width != 0
            || offset % width != 0
            || base.checked_add(offset).is_none_or(|v| v % width != 0)
            || (indexed && view.get("byteStride").is_some())
        {
            return Err(invalid("Invalid accessor alignment or stride"));
        }
        let length = (count - 1)
            .checked_mul(stride)
            .and_then(|n| n.checked_add(size))
            .ok_or_else(|| invalid("Accessor length overflow"))?;
        let range = checked_range(offset, length, bytes.len())?;
        let normalized = a.get("normalized").map_or(Ok(false), |v| {
            v.as_bool()
                .ok_or_else(|| invalid("Accessor normalized must be boolean"))
        })?;
        Ok(Accessor {
            bytes: &bytes[range],
            stride,
            count,
            component,
            normalized,
        })
    }
}
impl Accessor<'_> {
    fn vecs<const N: usize>(&self, uv: bool) -> Result<Vec<[f64; N]>> {
        if !(self.component == 5126 && !self.normalized
            || uv && self.normalized && [5121, 5123].contains(&self.component))
        {
            return Err(unsupported("Position/normal require FLOAT; UV allows FLOAT or normalized unsigned bytes/shorts"));
        }
        let width = match self.component {
            5121 => 1,
            5123 => 2,
            _ => 4,
        };
        let mut out = Vec::with_capacity(self.count);
        for row in 0..self.count {
            let values = std::array::from_fn(|i| {
                let start = row * self.stride + i * width;
                match width {
                    1 => self.bytes[start] as f64 / 255.,
                    2 => {
                        u16::from_le_bytes(self.bytes[start..start + 2].try_into().unwrap()) as f64
                            / 65535.
                    }
                    _ => {
                        f32::from_le_bytes(self.bytes[start..start + 4].try_into().unwrap()) as f64
                    }
                }
            });
            if values.iter().any(|v| !v.is_finite() || v.abs() > 1e9) {
                return Err(invalid("Non-finite or unbounded vertex attributes"));
            }
            out.push(values);
        }
        Ok(out)
    }
    fn indices(&self, vertices: usize) -> Result<Vec<usize>> {
        if self.normalized || ![5121, 5123, 5125].contains(&self.component) {
            return Err(invalid("Indices must be unsigned integer scalars"));
        }
        let mut out = Vec::with_capacity(self.count);
        for row in 0..self.count {
            let start = row * self.stride;
            let v = match self.component {
                5121 => self.bytes[start] as usize,
                5123 => {
                    u16::from_le_bytes(self.bytes[start..start + 2].try_into().unwrap()) as usize
                }
                _ => u32::from_le_bytes(self.bytes[start..start + 4].try_into().unwrap()) as usize,
            };
            if v >= vertices {
                return Err(invalid("Triangle index references a missing vertex"));
            }
            out.push(v);
        }
        Ok(out)
    }
}

struct Geometry {
    positions: Vec<[f64; 3]>,
    normals: Option<Vec<[f64; 3]>>,
    uv: Option<Vec<[f64; 2]>>,
    indices: Vec<usize>,
    material: Option<usize>,
}
fn transformed_primitive(scene:&SceneBuffer<'_>,p:&Value,matrix:Matrix)->Result<Geometry>{
    if opt_usize(p, "mode", 4)? != 4 || p.get("targets").is_some() || p.get("extensions").is_some()
    {
        return Err(unsupported(
            "Only static TRIANGLES without morph targets or extensions are supported",
        ));
    }
    let attributes = object(&p["attributes"], "mesh attributes")?;
    if attributes
        .keys()
        .any(|k| !["POSITION", "NORMAL", "TEXCOORD_0"].contains(&k.as_str()))
    {
        return Err(unsupported("Supported vertex attributes are POSITION, NORMAL and TEXCOORD_0; remove extra attributes/colors/tangents or export a simpler model"));
    }
    let mut positions = scene
        .accessor(
            field_usize(&p["attributes"], "POSITION")?,
            "VEC3",
            3,
            VERTEX_LIMIT,
            false,
        )?
        .vecs::<3>(false)?;
    let mut normals = attributes
        .get("NORMAL")
        .map(|v| {
            scene
                .accessor(usize_value(v, "NORMAL")?, "VEC3", 3, VERTEX_LIMIT, false)?
                .vecs::<3>(false)
        })
        .transpose()?;
    let mut uv = attributes
        .get("TEXCOORD_0")
        .map(|v| {
            scene
                .accessor(
                    usize_value(v, "TEXCOORD_0")?,
                    "VEC2",
                    2,
                    VERTEX_LIMIT,
                    false,
                )?
                .vecs::<2>(true)
        })
        .transpose()?;
    let count = positions.len();
    if normals.as_ref().is_some_and(|x| x.len() != count)
        || uv.as_ref().is_some_and(|x| x.len() != count)
    {
        return Err(invalid("Vertex attributes must have the same count"));
    }
    let mut indices = p.get("indices").map_or_else(
        || Ok((0..count).collect()),
        |v| {
            scene
                .accessor(
                    usize_value(v, "indices")?,
                    "SCALAR",
                    1,
                    TRIANGLE_LIMIT * 3,
                    true,
                )?
                .indices(count)
        },
    )?;
    if indices.is_empty() || indices.len() % 3 != 0 || indices.len() / 3 > TRIANGLE_LIMIT {
        return Err(invalid(
            "Expected 1–65,536 triangles; reduce geometry before import",
        ));
    }
    let a = matrix[0];
    let b = matrix[1];
    let c = matrix[2];
    // Cofactor matrix = determinant × inverse transpose of linear basis.
    let co = [
        [
            b[1] * c[2] - b[2] * c[1],
            b[2] * c[0] - b[0] * c[2],
            b[0] * c[1] - b[1] * c[0],
        ],
        [
            a[2] * c[1] - a[1] * c[2],
            a[0] * c[2] - a[2] * c[0],
            a[1] * c[0] - a[0] * c[1],
        ],
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ],
    ];
    let det = (0..3).map(|i| a[i] * co[0][i]).sum::<f64>();
    if !det.is_finite() || det.abs() < 1e-18 {
        return Err(invalid("Singular node basis is not representable"));
    }
    for p in &mut positions {
        let orig = *p;
        *p = std::array::from_fn(|i| {
            matrix[i][3] + (0..3).map(|j| matrix[i][j] * orig[j]).sum::<f64>()
        });
        if p.iter().any(|n| !n.is_finite() || n.abs() > 1e9) {
            return Err(invalid("Transformed mesh exceeds native coordinate bounds"));
        }
    }
    if let Some(normals) = &mut normals {
        for n in normals {
            let orig = *n;
            let transformed: [f64; 3] =
                std::array::from_fn(|i| (0..3).map(|j| co[i][j] * orig[j]).sum::<f64>() / det);
            let len = transformed.iter().map(|v| v * v).sum::<f64>().sqrt();
            if !len.is_finite() || len < 1e-12 {
                return Err(invalid("Invalid transformed normal"));
            }
            *n = transformed.map(|v| v / len);
        }
    }
    if det < 0. {
        for tri in indices.chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
    }
    if let Some(uv) = &mut uv {
        for t in uv {
            t[1] = 1. - t[1];
            if t.iter().any(|v| v.abs() > 1e6) {
                return Err(invalid("UV exceeds native OBJ bounds"));
            }
        }
    }
    let material = p
        .get("material")
        .map(|v| usize_value(v, "material"))
        .transpose()?;
    Ok(Geometry {
        positions,
        normals,
        uv,
        indices,
        material,
    })
}

fn transformed_parts(scene:&SceneBuffer<'_>)->Result<Vec<(String,Geometry)>>{
    if list(scene.root,"materials")?.len()>MATERIAL_LIMIT{
        return Err(invalid("Static GLB has more than 64 declared materials"));
    }
    let mut out=Vec::new();
    let (mut vertices,mut triangles)=(0usize,0usize);
    for (index,matrix,name) in mesh_nodes(scene.root)?{
        let mesh=lookup(scene.root,"meshes",index)?;
        if mesh.get("weights").is_some(){return Err(unsupported("Mesh morph weights are not supported"));}
        let prims=list(mesh,"primitives")?;
        if prims.is_empty(){return Err(invalid("Mesh has no primitives"));}
        for (part,primitive) in prims.iter().enumerate(){
            if out.len()>=PART_LIMIT{return Err(invalid("Static GLB is limited to 128 editable primitive instances"));}
            let g=transformed_primitive(scene,primitive,matrix)?;
            vertices+=g.positions.len();triangles+=g.indices.len()/3;
            if vertices>VERTEX_LIMIT||triangles>TRIANGLE_LIMIT{
                return Err(invalid("Total static assembly exceeds 100,000 vertices or 65,536 triangles; simplify or split the source"));
            }
            out.push((format!("{name} · Part {}",part+1),g));
        }
    }
    Ok(out)
}

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AssemblyPart{
    pub source:String,
    /// Native scene pixels relative to assembly center (Y down).
    pub offset:[f64;3],
    /// Per-primitive radius / common radius compensates independent OBJ normalization.
    pub scale:f64,
}
fn read_assemblies(doc:&Document)->Result<BTreeMap<String,Vec<AssemblyPart>>>{
    doc.extensions.get(ASSEMBLY_EXT).map_or(Ok(BTreeMap::new()),|v|
        serde_json::from_value(v.clone()).map_err(|_|invalid("Malformed imported mesh assembly")))
}
pub fn has_assembly(doc:&Document,source:&str)->bool{
    doc.extensions.get(ASSEMBLY_EXT).and_then(|v|v.get(source)).is_some()
}
pub(crate) fn assembly_parts(doc:&Document,source:&str)->Result<Option<Vec<AssemblyPart>>>{
    Ok(read_assemblies(doc)?.remove(source))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MeshDefault {
    material: String,
    imported_normals: bool,
}
#[derive(Debug)]
pub struct Prepared {
    pub items:Vec<ProjectItem>,
    pub source:String,
    bindings:BTreeMap<String,MeshDefault>,
    materials:Vec<(String,Material)>,
    assembly:Option<Vec<AssemblyPart>>,
}
impl Prepared{
    pub fn discard(self){
        for item in self.items{if let Some(path)=item.path{let _=fs::remove_file(path);}}
    }
    #[cfg(test)]
    fn material_id(&self)->&String{&self.materials[0].0}
    pub fn install(&self,doc:&Document)->Result<Document>{
        let mut next=doc.clone();
        next.assets.extend(self.items.iter().cloned());
        crate::editor::feature(&mut next,"project-items.v1");
        crate::editor::feature(&mut next,"media-sources.v1");
        if self.assembly.is_some(){crate::editor::feature(&mut next,"null-items.v1");}
        for (id,material) in &self.materials{
            next=materials::set(&next,id,Some(material.clone()))?;
        }
        crate::editor::feature(&mut next,materials::FEATURE);
        crate::editor::feature(&mut next,FEATURE);
        let mut bindings=read_defaults(&next)?;
        bindings.extend(self.bindings.clone());
        next.extensions.insert(EXT.into(),serde_json::to_value(bindings).map_err(io_error)?);
        if let Some(parts)=&self.assembly{
            let mut assemblies=read_assemblies(&next)?;
            assemblies.insert(self.source.clone(),parts.clone());
            crate::editor::feature(&mut next,ASSEMBLY_FEATURE);
            next.extensions.insert(ASSEMBLY_EXT.into(),serde_json::to_value(assemblies).map_err(io_error)?);
        }
        next.validate()?;
        Ok(next)
    }
}
fn read_defaults(doc: &Document) -> Result<BTreeMap<String, MeshDefault>> {
    doc.extensions.get(EXT).map_or(Ok(BTreeMap::new()), |v| {
        serde_json::from_value(v.clone()).map_err(|_| invalid("Malformed imported mesh defaults"))
    })
}
pub fn validate(doc: &Document) -> Result<()> {
    let bindings = read_defaults(doc)?;
    if doc.extensions.contains_key(EXT) && !doc.required_features.iter().any(|f| f == FEATURE) {
        return Err(invalid("Missing imported-mesh-defaults.v1 feature"));
    }
    if bindings.len() > 256 {
        return Err(invalid("Too many imported mesh defaults"));
    }
    for (source, binding) in bindings {
        if !doc
            .assets
            .iter()
            .any(|a| a.id == source && a.kind == "mesh" && a.primitive.is_none())
            || materials::get(doc, &binding.material).is_none()
        {
            return Err(invalid(
                "Imported mesh references a missing source or material",
            ));
        }
    }
    let assemblies=read_assemblies(doc)?;
    if doc.extensions.contains_key(ASSEMBLY_EXT)&& !doc.required_features.iter().any(|f|f==ASSEMBLY_FEATURE){
        return Err(invalid("Missing imported-mesh-assemblies.v1 feature"));
    }
    if assemblies.len()>128{return Err(invalid("Too many imported mesh assemblies"));}
    for (root,parts) in assemblies{
        if !doc.assets.iter().any(|a|a.id==root&&a.kind=="null"&&a.path.is_none())
            || !(2..=PART_LIMIT).contains(&parts.len()){
            return Err(invalid("Imported assembly needs its root and at least two mesh parts"));
        }
        let mut seen=BTreeSet::new();
        for part in parts{
            if !seen.insert(part.source.clone())||!bindings_present(doc,&part.source)
                || !part.scale.is_finite()||!(1e-6..=1.0).contains(&part.scale)
                || part.offset.iter().any(|v|!v.is_finite()||v.abs()>ASSEMBLY_UNIT+1e-6){
                return Err(invalid("Imported assembly part missing or invalid; remove the assembly before deleting a dependency"));
            }
        }
    }
    Ok(())
}
// Keep material deletion and future mesh instances consistent.
pub fn replace_deleted_material(doc: &mut Document, id: &str) -> Result<()> {
    if !doc.extensions.contains_key(EXT) {
        return Ok(());
    }
    let mut bindings = read_defaults(doc)?;
    for binding in bindings.values_mut() {
        if binding.material == id {
            binding.material = materials::DEFAULT_ID.into();
        }
    }
    doc.extensions.insert(
        EXT.into(),
        serde_json::to_value(bindings).map_err(io_error)?,
    );
    Ok(())
}
pub fn prune_sources(doc: &mut Document) {
    if let Some(bindings) = doc.extensions.get_mut(EXT).and_then(Value::as_object_mut) {
        bindings.retain(|source, _| doc.assets.iter().any(|a| &a.id == source));
    }
    if let Some(assemblies)=doc.extensions.get_mut(ASSEMBLY_EXT).and_then(Value::as_object_mut){
        // Root removed -> remove its descriptor. Missing child -> validation
        // rejects rather than silently changing an assembly's geometry.
        assemblies.retain(|root,_|doc.assets.iter().any(|a|&a.id==root));
    }
}
fn bindings_present(doc:&Document,source:&str)->bool {has_source(doc,source)}
pub fn has_source(doc: &Document, source: &str) -> bool {
    doc.extensions
        .get(EXT)
        .and_then(|v| v.get(source))
        .is_some()
}
pub fn apply_source_material(doc: &Document, source: &str, layer: &str) -> Result<Document> {
    let Some(binding) = read_defaults(doc)?.remove(source) else {
        return Ok(doc.clone());
    };
    let mut next = doc.clone();
    // Imported normals are an instance geometry setting, not shared source shader
    // state. Existing shared surface resolution preserves this local setting.
    if binding.imported_normals {
        let surface = Surface {
            imported_normals: true,
            ..Surface::default()
        };
        let light = crate::lighting::light(&next);
        crate::lighting::set(&mut next, layer, surface, light)?;
    }
    materials::assign(&next, &[layer.into()], None, &binding.material)
}

fn uid(prefix: &str) -> String {
    format!("{prefix}-{}", uuid::Uuid::new_v4().simple())
}
struct Managed<'a> {
    directory: &'a Path,
    paths: Vec<PathBuf>,
    written:usize,
    keep: bool,
}
impl Drop for Managed<'_> {
    fn drop(&mut self) {
        if !self.keep {
            for p in &self.paths {
                let _ = fs::remove_file(p);
            }
        }
    }
}
impl Managed<'_> {
    fn write(&mut self, id: &str, ext: &str, bytes: &[u8]) -> Result<String> {
        self.written=self.written.checked_add(bytes.len()).ok_or_else(||invalid("Managed GLB payload overflow"))?;
        if self.written>MANAGED_LIMIT{return Err(invalid("Converted mesh and textures exceed 256 MiB managed import limit"));}
        crate::media::ensure_managed_asset_directory(self.directory)?;
        let path = self.directory.join(format!("{id}.{ext}"));
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io_error)?;
        self.paths.push(path.clone());
        output
            .write_all(bytes)
            .and_then(|_| output.sync_all())
            .map_err(io_error)?;
        Ok(path.canonicalize().map_err(io_error)?.display().to_string())
    }
}
fn item(id: String, name: String, kind: &str, path: String, size: [f64; 2]) -> ProjectItem {
    ProjectItem {
        id,
        name,
        kind: kind.into(),
        path: Some(path),
        size,
        color_linear: [1.; 4],
        primitive: None,
        path_geometry: None,
        shape: None,
        duration: None,
    }
}
fn encode_png(image: DynamicImage) -> Result<Vec<u8>> {
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, ImageFormat::Png)
        .map_err(io_error)?;
    Ok(bytes.into_inner())
}
fn decode_embedded(
    scene: &SceneBuffer<'_>,
    texture: &Value,
) -> Result<(DynamicImage, Mapping, Filter)> {
    if opt_usize(texture, "texCoord", 0)? != 0 || texture.get("extensions").is_some() {
        return Err(unsupported(
            "Texture must use TEXCOORD_0 without extensions",
        ));
    }
    let t = lookup(scene.root, "textures", field_usize(texture, "index")?)?;
    let image = lookup(scene.root, "images", field_usize(t, "source")?)?;
    if image.get("uri").is_some() {
        return Err(unsupported(
            "Only embedded PNG/JPEG bufferView textures are supported",
        ));
    }
    let format = match image["mimeType"].as_str() {
        Some("image/png") => ImageFormat::Png,
        Some("image/jpeg") => ImageFormat::Jpeg,
        _ => return Err(unsupported("Only embedded PNG/JPEG textures are supported")),
    };
    let (view, bytes, _) = scene.view(field_usize(image, "bufferView")?)?;
    if view.get("byteStride").is_some() {
        return Err(invalid("Image bufferView cannot be strided"));
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(IMAGE_DIM_LIMIT);
    limits.max_image_height = Some(IMAGE_DIM_LIMIT);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|e| invalid(format!("Embedded image decode: {e}")))?;
    let empty = Value::Object(Map::new());
    let sampler = match t.get("sampler") {
        Some(s) => lookup(scene.root, "samplers", usize_value(s, "sampler")?)?,
        None => &empty,
    };
    let address = |field: &str| -> Result<Address> {
        match opt_usize(sampler, field, 10497)? {
            10497 => Ok(Address::Repeat),
            33071 => Ok(Address::Clamp),
            33648 => Ok(Address::Mirror),
            _ => Err(invalid("Invalid texture sampler wrap")),
        }
    };
    let a = address("wrapS")?;
    let b = address("wrapT")?;
    let mapping = Mapping {
        address: a,
        axis_address: if a == b { None } else { Some([a, b]) },
        ..Default::default()
    };
    let mag = opt_usize(sampler, "magFilter", 9729)?;
    let min = opt_usize(sampler, "minFilter", 9987)?;
    // Native material only has bilinear and trilinear. Refuse nearest and
    // non-equivalent mip filtering, rather than silently altering appearance.
    if mag != 9729 || ![9729, 9987].contains(&min) {
        return Err(unsupported(
            "Texture filtering must use LINEAR or LINEAR_MIPMAP_LINEAR",
        ));
    }
    Ok((
        decoded,
        mapping,
        if min == 9987 {
            Filter::Trilinear
        } else {
            Filter::Bilinear
        },
    ))
}
fn factor(material: &Value, name: &str, default: f64) -> Result<f64> {
    material.get(name).map_or(Ok(default), |v| {
        v.as_f64()
            .filter(|n| n.is_finite() && (0. ..=1.).contains(n))
            .ok_or_else(|| invalid(format!("{name} must be in [0,1]")))
    })
}
fn write_asset(
    managed: &mut Managed<'_>,
    assets: &mut Vec<ProjectItem>,
    name: String,
    img: DynamicImage,
) -> Result<String> {
    let (w, h) = img.dimensions();
    let id = uid("glb-map");
    let path = managed.write(&id, "png", &encode_png(img)?)?;
    assets.push(item(id.clone(), name, "image", path, [w as f64, h as f64]));
    Ok(id)
}
fn same_sampling(
    current: &mut Option<(Mapping, Filter)>,
    mapping: Mapping,
    filter: Filter,
) -> Result<()> {
    if let Some((m, f)) = current {
        if *m != mapping || *f != filter {
            return Err(unsupported(
                "Native material requires all GLB maps to share one sampler",
            ));
        }
    } else {
        *current = Some((mapping, filter));
    }
    Ok(())
}
fn material(
    scene: &SceneBuffer<'_>,
    index: Option<usize>,
    has_uv: bool,
    name: &str,
    managed: &mut Managed<'_>,
    assets: &mut Vec<ProjectItem>,
) -> Result<Material> {
    let empty = Value::Object(Map::new());
    let m = index.map_or(Ok(&empty), |i| lookup(scene.root, "materials", i))?;
    object(m, "material")?;
    if m.get("alphaMode").is_some_and(|v| v.as_str().is_none())
        || m.get("doubleSided").is_some_and(|v| v.as_bool().is_none())
    {
        return Err(invalid("Invalid alphaMode or doubleSided material setting"));
    }
    if m.get("extensions").is_some()
        || m["alphaMode"].as_str().is_some_and(|x| x != "OPAQUE")
        || ["normalTexture", "emissiveTexture"]
            .iter()
            .any(|x| m.get(x).is_some())
    {
        return Err(unsupported("First importer supports opaque PBR base color, metallic/roughness, and occlusion; alpha MASK/BLEND, normal/emissive textures and material extensions need a later pass"));
    }
    let emissive = vec_f64(&m["emissiveFactor"], [0.; 3], "emissiveFactor")?;
    if emissive.iter().any(|n| !((0. ..=1.).contains(n))) {
        return Err(invalid("emissiveFactor outside [0,1]"));
    }
    let pbr = m.get("pbrMetallicRoughness").unwrap_or(&empty);
    object(pbr, "pbrMetallicRoughness")?;
    let base = vec_f64(&pbr["baseColorFactor"], [1.; 4], "baseColorFactor")?;
    if base.iter().any(|n| !((0. ..=1.).contains(n))) {
        return Err(invalid("baseColorFactor outside [0,1]"));
    }
    let metallic = factor(pbr, "metallicFactor", 1.)?;
    let roughness = factor(pbr, "roughnessFactor", 1.)?;
    let emission = emissive.iter().copied().fold(0., f64::max);
    let mut surface = Surface {
        model: Model::MetallicRoughness,
        color: [base[0], base[1], base[2]],
        metallic,
        roughness,
        emission,
        emission_color: if emission > 0. {
            emissive.map(|v| v / emission)
        } else {
            [1.; 3]
        },
        ..Default::default()
    };
    let mut sampling = None;
    if let Some(t) = pbr.get("baseColorTexture") {
        if !has_uv {
            return Err(invalid("Textured GLB has no TEXCOORD_0"));
        }
        let (img, map, filter) = decode_embedded(scene, t)?;
        same_sampling(&mut sampling, map, filter)?;
        // OPAQUE ignores image alpha by definition. File codec conversion
        // preserves 16-bit color samples when present.
        surface.texture = Some(write_asset(
            managed,
            assets,
            format!("{name} Base Color"),
            match img {
                DynamicImage::ImageRgb16(_) | DynamicImage::ImageRgba16(_) => {
                    DynamicImage::ImageRgb16(img.to_rgb16())
                }
                _ => DynamicImage::ImageRgb8(img.to_rgb8()),
            },
        )?);
    }
    if let Some(t) = pbr.get("metallicRoughnessTexture") {
        if !has_uv {
            return Err(invalid("Textured GLB has no TEXCOORD_0"));
        }
        let (img, map, filter) = decode_embedded(scene, t)?;
        same_sampling(&mut sampling, map, filter)?;
        let rgb = img.to_rgb16();
        let (w, h) = rgb.dimensions();
        // Import-time codec conversion to native red-channel map assets.
        // glTF factors multiply G/B respectively. Native renderer samples
        // each generated map as numeric data, not sRGB.
        let channel = |index: usize, factor: f64| {
            DynamicImage::ImageLuma16(image::ImageBuffer::from_fn(w, h, |x, y| {
                image::Luma([(rgb.get_pixel(x, y)[index] as f64 * factor).round() as u16])
            }))
        };
        surface.maps.roughness = Some(write_asset(
            managed,
            assets,
            format!("{name} Roughness"),
            channel(1, roughness),
        )?);
        surface.maps.metallic = Some(write_asset(
            managed,
            assets,
            format!("{name} Metallic"),
            channel(2, metallic),
        )?);
    }
    if let Some(t) = m.get("occlusionTexture") {
        if !has_uv {
            return Err(invalid("Textured GLB has no TEXCOORD_0"));
        }
        let strength = factor(t, "strength", 1.)?;
        let (img, map, filter) = decode_embedded(scene, t)?;
        same_sampling(&mut sampling, map, filter)?;
        let rgb = img.to_rgb16();
        let (w, h) = rgb.dimensions();
        let out = DynamicImage::ImageLuma16(image::ImageBuffer::from_fn(w, h, |x, y| {
            image::Luma([
                (65535. * (1. - strength) + rgb.get_pixel(x, y)[0] as f64 * strength).round()
                    as u16,
            ])
        }));
        surface.maps.occlusion = Some(write_asset(
            managed,
            assets,
            format!("{name} Occlusion"),
            out,
        )?);
    }
    if let Some((mapping, filter)) = sampling {
        surface.mapping = mapping;
        surface.filter = filter;
    }
    let material_name = m["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(name);
    let short: String = material_name.chars().take(64).collect();
    Ok(Material {
        name: format!("{short} Material"),
        surface,
        graph: None,
    })
}
fn write_geometry(geo: &Geometry) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for p in &geo.positions {
        writeln!(out, "v {} {} {}", p[0] as f32, p[1] as f32, p[2] as f32).map_err(io_error)?;
    }
    if let Some(uv) = &geo.uv {
        for p in uv {
            writeln!(out, "vt {} {}", p[0], p[1]).map_err(io_error)?;
        }
    }
    if let Some(normals) = &geo.normals {
        for p in normals {
            writeln!(out, "vn {} {} {}", p[0] as f32, p[1] as f32, p[2] as f32)
                .map_err(io_error)?;
        }
    }
    for face in geo.indices.chunks_exact(3) {
        write!(out, "f").map_err(io_error)?;
        for i in face.iter().map(|n| n + 1) {
            match (geo.uv.is_some(), geo.normals.is_some()) {
                (true, true) => write!(out, " {i}/{i}/{i}"),
                (true, false) => write!(out, " {i}/{i}"),
                (false, true) => write!(out, " {i}//{i}"),
                _ => write!(out, " {i}"),
            }
            .map_err(io_error)?;
        }
        writeln!(out).map_err(io_error)?;
    }
    if out.len() > 16 * 1024 * 1024 {
        return Err(invalid(
            "Converted mesh exceeds native 16 MiB OBJ bound; simplify geometry",
        ));
    }
    Ok(out)
}
pub fn prepare(path: &Path, directory: &Path) -> Result<Prepared> {
    let before = fs::metadata(path).map_err(io_error)?;
    if !before.is_file() || before.len() > FILE_LIMIT as u64 {
        return Err(invalid("GLB source must be a file no larger than 128 MiB"));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(io_error)?
        .take((FILE_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    let after = fs::metadata(path).map_err(io_error)?;
    if bytes.len() as u64 != before.len()
        || after.len() != before.len()
        || after.modified().map_err(io_error)? != before.modified().map_err(io_error)?
    {
        return Err(invalid("Source changed during import"));
    }
    let (root, bin) = parse_container(&bytes)?;
    let scene = SceneBuffer { root: &root, bin };
    let parts=transformed_parts(&scene)?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let name: String = name.chars().take(64).collect();
    let name=if name.trim().is_empty(){"Imported GLB".into()}else{name};
    let assembly=parts.len()>1;
    let mut managed=Managed{directory,paths:vec![],written:0,keep:false};
    let mut assets=vec![];
    let mut meshes=vec![];
    let mut material_cache:BTreeMap<Option<usize>,(String,Material)>=BTreeMap::new();
    let mut material_order=vec![];
    let mut bindings=BTreeMap::new();
    let mut bounds=vec![];
    for (label,geometry) in parts{
        let label=if assembly{format!("{name} · {label}")}else{name.clone()};
        if !material_cache.contains_key(&geometry.material){
            let m=material(&scene,geometry.material,geometry.uv.is_some(),&label,&mut managed,&mut assets)?;
            let id=uid("glb-material");
            material_order.push((id.clone(),m.clone()));
            material_cache.insert(geometry.material,(id,m));
        }
        let (material_id,m)=&material_cache[&geometry.material];
        if geometry.uv.is_none()&&(m.surface.texture.is_some()||!m.surface.maps.is_empty()){
            return Err(invalid("A textured GLB primitive has no TEXCOORD_0"));
        }
        let source=uid("glb-mesh");
        let filename=managed.write(&source,"obj",&write_geometry(&geometry)?)?;
        // Use the same parsed f32 coordinates/radius as native scene3d,
        // not a second approximation of source precision.
        let parsed=crate::media::mesh_geometry(Path::new(&filename))?;
        let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
        for v in &parsed.0{
            for axis in 0..3{
                lo[axis]=lo[axis].min(v[axis] as f64);hi[axis]=hi[axis].max(v[axis] as f64);
            }
        }
        bounds.push((source.clone(),lo,hi));
        meshes.push(item(source.clone(),label,"mesh",filename,[ASSEMBLY_MESH_SIZE;2]));
        bindings.insert(source,MeshDefault{material:material_id.clone(),imported_normals:geometry.normals.is_some()});
    }
    finish_parts(&name,"glb-assembly",meshes,assets,bounds,bindings,material_order,managed)
}

/// Shared managed import finalizer: exactly the same normalization and
/// native assembly metadata for GLB and material-partitioned OBJ.
fn finish_parts(name:&str,prefix:&str,mut meshes:Vec<ProjectItem>,assets:Vec<ProjectItem>,
    bounds:Vec<(String,[f64;3],[f64;3])>,bindings:BTreeMap<String,MeshDefault>,
    materials:Vec<(String,Material)>,mut managed:Managed<'_>)->Result<Prepared>{
    if meshes.is_empty()||meshes.len()!=bounds.len(){return Err(invalid("No valid mesh parts"));}
    let (source,assembly_parts)=if bounds.len()>1{
        let mut global_lo=[f64::INFINITY;3];let mut global_hi=[f64::NEG_INFINITY;3];
        for (_,lo,hi) in &bounds{for i in 0..3{global_lo[i]=global_lo[i].min(lo[i]);global_hi[i]=global_hi[i].max(hi[i]);}}
        let radius=|lo:[f64;3],hi:[f64;3]|(0..3).map(|i|(hi[i]-lo[i])*0.5).fold(0.,f64::max).max(1e-9);
        let global=radius(global_lo,global_hi);
        let center:[f64;3]=std::array::from_fn(|i|(global_lo[i]+global_hi[i])*0.5);
        let mut parts=vec![];
        for (source,lo,hi) in bounds{
            let scale=radius(lo,hi)/global;
            if scale<1e-6{return Err(invalid("Primitive is too small relative to assembly bounds for native scale precision"));}
            let offset=std::array::from_fn(|axis|{
                let d=((lo[axis]+hi[axis])*0.5-center[axis])/global*ASSEMBLY_UNIT;
                if axis==1{-d}else{d}
            });
            parts.push(AssemblyPart{source,offset,scale});
        }
        let source=uid(prefix);
        meshes.insert(0,ProjectItem{id:source.clone(),name:format!("{name} · 3D Assembly"),kind:"null".into(),
            path:None,size:[ASSEMBLY_MESH_SIZE;2],color_linear:[1.;4],primitive:None,path_geometry:None,shape:None,duration:None});
        (source,Some(parts))
    }else{(meshes[0].id.clone(),None)};
    meshes.extend(assets);
    managed.keep=true;
    Ok(Prepared{items:meshes,source,bindings,materials,assembly:assembly_parts})
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        document::Time,
        editor,
        session::{Command, Session},
    };
    use serde_json::json;

    // Native, independent little-endian fixture with one static triangle,
    // parent transform, an unsigned index buffer, and a 2x2 PBR image.
    // Source bytes are assembled explicitly, without writing the production OBJ.
    pub(crate) fn fixture() -> (Value, Vec<u8>) {
        let mut binary = Vec::new();
        for value in [0f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
            binary.extend_from_slice(&value.to_le_bytes());
        }
        for value in [0f32, 0., 1., 0., 0., 1., 0., 0., 1.] {
            binary.extend_from_slice(&value.to_le_bytes());
        }
        for value in [0f32, 0., 1., 0., 0., 1.] {
            binary.extend_from_slice(&value.to_le_bytes());
        }
        for value in [0u16, 1, 2] {
            binary.extend_from_slice(&value.to_le_bytes());
        }
        binary.extend([0, 0]); // pad to 4-byte image offset
        let img = image::RgbaImage::from_raw(
            2,
            2,
            vec![
                255, 128, 64, 0, 0, 64, 128, 255, 16, 255, 0, 128, 128, 32, 255, 255,
            ],
        )
        .unwrap();
        let picture = encode_png(DynamicImage::ImageRgba8(img)).unwrap();
        let image_offset = binary.len();
        binary.extend_from_slice(&picture);
        let length = binary.len();
        let root = json!({
            "asset":{"version":"2.0"},
            "scene":0,"scenes":[{"nodes":[0]}],
            "nodes":[{"translation":[5,6,7],"scale":[-2,3,1],"children":[1]},{"translation":[1,0,0],"mesh":0}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2},"indices":3,"material":0}]}],
            "buffers":[{"byteLength":length}],
            "bufferViews":[
                {"buffer":0,"byteOffset":0,"byteLength":36},
                {"buffer":0,"byteOffset":36,"byteLength":36},
                {"buffer":0,"byteOffset":72,"byteLength":24},
                {"buffer":0,"byteOffset":96,"byteLength":6},
                {"buffer":0,"byteOffset":image_offset,"byteLength":picture.len()}
            ],
            "accessors":[
                {"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
                {"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},
                {"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"},
                {"bufferView":3,"componentType":5123,"count":3,"type":"SCALAR"}
            ],
            "images":[{"bufferView":4,"mimeType":"image/png"}],
            "textures":[{"source":0,"sampler":0}],"samplers":[{"magFilter":9729,"minFilter":9729,"wrapS":33071,"wrapT":10497}],
            "materials":[{"name":"Color Test","pbrMetallicRoughness":{"baseColorFactor":[0.5,0.75,1.0,0.2],"baseColorTexture":{"index":0},"metallicFactor":0.4,"roughnessFactor":0.5,"metallicRoughnessTexture":{"index":0}},"occlusionTexture":{"index":0,"strength":0.5}}]
        });
        (root, binary)
    }
    pub(crate) fn container(root: &Value, bin: &[u8]) -> Vec<u8> {
        let mut json = serde_json::to_vec(root).unwrap();
        while json.len() % 4 != 0 {
            json.push(b' ');
        }
        let mut bin = bin.to_vec();
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let mut glb = Vec::new();
        glb.extend_from_slice(b"glTF");
        glb.extend(2u32.to_le_bytes());
        glb.extend(((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
        glb.extend((json.len() as u32).to_le_bytes());
        glb.extend(b"JSON");
        glb.extend(json);
        glb.extend((bin.len() as u32).to_le_bytes());
        glb.extend(b"BIN\0");
        glb.extend(bin);
        glb
    }
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let p = std::env::temp_dir().join(uid("glb-fixture"));
            fs::create_dir(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn prepare_fixture(root: &Path) -> Prepared {
        let (json, bin) = fixture();
        let file = root.join("Chair.glb");
        fs::write(&file, container(&json, &bin)).unwrap();
        prepare(&file, &root.join("managed")).unwrap()
    }

    fn assembly_fixture()->(Value,Vec<u8>){
        let (mut spec,bin)=fixture();
        spec["nodes"][0]["children"]=json!([1,2]);
        let mut second=spec["meshes"][0].clone();
        second["primitives"][0]["material"]=json!(1);
        spec["meshes"].as_array_mut().unwrap().push(second);
        spec["nodes"].as_array_mut().unwrap().push(json!({"name":"Right","translation":[-2,0,0],"mesh":1}));
        let mut material=spec["materials"][0].clone();
        material["name"]=json!("Second Color");
        material["pbrMetallicRoughness"]["baseColorFactor"]=json!([1.0,0.2,0.1,1.0]);
        spec["materials"].as_array_mut().unwrap().push(material);
        (spec,bin)
    }
    fn prepared_assembly(root:&Path)->Prepared{
        let (spec,bin)=assembly_fixture();
        let file=root.join("Two Parts.glb");
        fs::write(&file,container(&spec,&bin)).unwrap();
        prepare(&file,&root.join("managed")).unwrap()
    }
    #[test]
    fn glb_static_assembly_retains_parts_materials_parent_and_roundtrip(){
        let root=Temp::new();
        let prepared=prepared_assembly(&root.0);
        let parts=prepared.assembly.as_ref().unwrap();
        assert_eq!(parts.len(),2);
        assert_eq!(prepared.materials.len(),2);
        // Known transformed world bounds: left x=1..3, right x=7..9,
        // both y=6..9. Whole center (5,7.5,7), half extent 4.
        for (p,x) in parts.iter().zip([-122.88,122.88]){
            assert!((p.offset[0]-x).abs()<1e-9);
            assert_eq!(p.offset[1..],[0.,0.]);
            assert!((p.scale-0.375).abs()<1e-9);
        }
        let before=editor::blank();
        let imported=prepared.install(&before).unwrap();
        let mut session=Session::new(before.clone()).unwrap();
        let rev=session.apply(session.revision(),&[Command::ReplaceDocument{document:imported.clone()}]).unwrap();
        let rev=session.undo(rev).unwrap();
        assert_eq!(session.snapshot().document,before);
        let rev=session.redo(rev).unwrap();
        let (controller,command)=editor::instance_at(&imported,&prepared.source,0).unwrap();
        let Command::ReplaceDocument{document:instanced}=command.clone() else{panic!()};
        let rev=session.apply(rev,&[command]).unwrap();
        let c=instanced.composition();
        assert_eq!(c.layers.len(),imported.composition().layers.len()+3);
        for previous in &imported.composition().layers {
            assert_eq!(c.layers.iter().find(|l|l.id==previous.id),Some(previous));
        }
        let center=[c.width as f64*0.5,c.height as f64*0.5,0.];
        let parent=c.layers.iter().find(|l|l.id==controller).unwrap();
        assert_eq!(parent.kind,"null");
        assert!(parent.scene_3d&&parent.spatial_coordinates);
        assert_eq!(parent.object_transform.as_ref().unwrap().position,center);
        let children:Vec<_>=parts.iter().map(|part|c.layers.iter().find(|l|l.source.as_deref()==Some(part.source.as_str())).unwrap()).collect();
        for (child,part) in children.iter().zip(parts){
            assert!(child.scene_3d&&child.spatial_coordinates);
            let tr=child.object_transform.as_ref().unwrap();
            assert_eq!(tr.position,std::array::from_fn(|i|center[i]+part.offset[i]));
            assert_eq!(tr.scale,[part.scale;3]);
            assert_eq!(crate::parenting3d::link(&instanced,&child.id).unwrap().parent.as_deref(),Some(controller.as_str()));
            assert!(crate::lighting::surface(&instanced,&child.id).unwrap().imported_normals);
        }
        assert_ne!(children[0].material,children[1].material);
        let a=children[0].id.clone();
        let b=children[1].id.clone();
        let mut edited=instanced.clone();
        let child=edited.composition_mut().layers.iter_mut().find(|l|l.id==a).unwrap();
        child.object_transform.as_mut().unwrap().position[0]+=17.;
        assert_eq!(edited.composition().layers.iter().find(|l|l.id==b).unwrap(),children[1]);
        let moved=edited.composition_mut().layers.iter_mut().find(|l|l.id==controller).unwrap();
        moved.object_transform.as_mut().unwrap().position[1]+=25.;
        let child=edited.composition().layers.iter().find(|l|l.id==a).unwrap();
        let correction=crate::parenting3d::correction(&edited,child,Time::new(0,1).unwrap()).unwrap();
        let actual=crate::parenting3d::point(correction,child.object_transform.as_ref().unwrap().position);
        assert!((actual[1]-center[1]-25.).abs()<1e-9);
        edited.validate().unwrap();
        assert_eq!(Document::parse(&edited.serialize().unwrap()).unwrap(),edited);
        session.undo(rev).unwrap();
        assert_eq!(session.snapshot().document,imported);
        let mut broken=imported.clone();
        broken.assets.retain(|a|a.id!=parts[0].source);
        prune_sources(&mut broken);
        assert!(broken.validate().is_err(),"missing assembly dependency must be rejected");
    }
    #[test]
    fn glb_multi_primitive_shared_material_and_failed_import_atomic(){
        let root=Temp::new();
        let (mut spec,bin)=fixture();
        let duplicate=spec["meshes"][0]["primitives"][0].clone();
        spec["meshes"][0]["primitives"].as_array_mut().unwrap().push(duplicate);
        let path=root.0.join("Shared.glb");
        fs::write(&path,container(&spec,&bin)).unwrap();
        let dir=root.0.join("managed");
        let p=prepare(&path,&dir).unwrap();
        assert_eq!(p.assembly.as_ref().unwrap().len(),2);
        assert_eq!(p.materials.len(),1,"shared material imported once");
        p.discard();
        assert_eq!(fs::read_dir(&dir).unwrap().count(),0);
        let (mut spec,bin)=assembly_fixture();
        // First part has been staged when the unsupported material is found.
        spec["materials"][1]["alphaMode"]=json!("BLEND");
        fs::write(&path,container(&spec,&bin)).unwrap();
        assert!(prepare(&path,&dir).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(),0);
    }
    #[test]
    #[ignore = "native GPU static multi-part GLB render"]
    fn glb_assembly_native_geometry_material_pixels_match_independent_reference(){
        use crate::{export,render};
        let root=Temp::new();
        let p=prepared_assembly(&root.0);
        let mut base=editor::blank();
        base.composition_mut().width=640;base.composition_mut().height=360;
        let imported=p.install(&base).unwrap();
        let (_,Command::ReplaceDocument{document:assembly})=editor::instance_at(&imported,&p.source,0).unwrap() else{panic!()};
        // Build manual reference using actual independent mesh instances of
        // baked source positions and analytically known world bounds; not
        // assembly metadata or parent correction.
        let mut reference=imported.clone();
        let mut ids=vec![];
        for (part,x) in p.assembly.as_ref().unwrap().iter().zip([197.12,442.88]){
            let (id,Command::ReplaceDocument{document})=editor::instance_at(&reference,&part.source,0).unwrap()else{panic!()};
            reference=document;
            let l=reference.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
            let t=l.object_transform.as_mut().unwrap();t.position=[x,180.,0.];t.scale=[0.375;3];
            ids.push(id);
        }
        reference.validate().unwrap();
        let rgba=|doc:&Document|{
            let frame=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap();
            export::gpu_image_bytes(&frame,export::ImageFormat::Png8,None,&std::sync::atomic::AtomicBool::new(false)).unwrap()
        };
        let actual=rgba(&assembly);
        assert_eq!(actual,rgba(&reference));
        let pixels=image::load_from_memory(&actual).unwrap().to_rgba8();
        let background=*pixels.get_pixel(0,0);
        let mut halves=[0;2];
        for (x,_,v) in pixels.enumerate_pixels(){if *v!=background{halves[usize::from(x>=320)]+=1;}}
        assert!(halves.iter().all(|n|*n>1000),"both primitives visible: {halves:?}");
        let matte=materials::assign(&reference,&[ids[1].clone()],None,materials::DEFAULT_ID).unwrap();
        let changed=image::load_from_memory(&rgba(&matte)).unwrap().to_rgba8();
        let mut delta=[0;2];
        for (x,y,v) in pixels.enumerate_pixels(){if v!=changed.get_pixel(x,y){delta[usize::from(x>=320)]+=1;}}
        assert!(delta[1]>1000&&delta[0]==0,"second material genuinely affects its own primitive: {delta:?}");
        let file=root.0.join("Assembly.afp");
        fs::write(&file,crate::storage::project_bytes(&assembly,&file).unwrap()).unwrap();
        let reopened=crate::storage::open(&file).unwrap();
        assert_eq!(rgba(&reopened),actual);
        if let Some(dir)=std::env::var_os("AETHERFLOW_GLB_PROOF_DIR"){
            let dir=PathBuf::from(dir);fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("GLB-assembly.png"),actual).unwrap();
            fs::write(dir.join("GLB-assembly-right-matte.png"),rgba(&matte)).unwrap();
        }
    }
    #[test]
    fn glb_native_geometry_material_and_roundtrip() {
        let root = Temp::new();
        let prepared = prepare_fixture(&root.0);
        assert_eq!(prepared.items.len(), 5);
        let path = Path::new(prepared.items[0].path.as_ref().unwrap());
        let geometry = crate::media::mesh_geometry(path).unwrap();
        assert_eq!(geometry.0, vec![[3., 6., 7.], [1., 6., 7.], [3., 9., 7.]]);
        assert_eq!(geometry.1, vec![[0, 2, 1]]);
        assert_eq!(
            crate::media::mesh_normals(path).unwrap()[0],
            Some([[0., 0., 1.]; 3])
        );
        assert_eq!(
            crate::media::mesh_uvs(path).unwrap()[0],
            Some([[0., 1.], [0., 0.], [1., 1.]])
        );
        let before = editor::blank();
        let doc = prepared.install(&before).unwrap();
        let material = materials::get(&doc, prepared.material_id()).unwrap();
        let s = material.surface;
        assert_eq!(s.color, [0.5, 0.75, 1.]);
        assert_eq!((s.metallic, s.roughness), (0.4, 0.5));
        assert_eq!(
            s.mapping.axis_address,
            Some([Address::Clamp, Address::Repeat])
        );
        let image_for = |id: &str| {
            image::open(
                doc.assets
                    .iter()
                    .find(|a| a.id == id)
                    .unwrap()
                    .path
                    .as_ref()
                    .unwrap(),
            )
            .unwrap()
        };
        assert_eq!(
            image_for(s.texture.as_deref().unwrap())
                .to_rgba8()
                .get_pixel(0, 0)
                .0,
            [255, 128, 64, 255]
        );
        assert_eq!(
            image_for(s.maps.roughness.as_deref().unwrap())
                .to_luma16()
                .get_pixel(0, 0)[0],
            16448
        );
        assert_eq!(
            image_for(s.maps.metallic.as_deref().unwrap())
                .to_luma16()
                .get_pixel(0, 0)[0],
            6579
        );
        assert_eq!(
            image_for(s.maps.occlusion.as_deref().unwrap())
                .to_luma16()
                .get_pixel(1, 0)[0],
            32768
        );
        let mut session = Session::new(before.clone()).unwrap();
        let rev = session
            .apply(
                session.revision(),
                &[Command::ReplaceDocument {
                    document: doc.clone(),
                }],
            )
            .unwrap();
        assert_eq!(session.snapshot().document, doc);
        let rev = session.undo(rev).unwrap();
        assert_eq!(session.snapshot().document, before);
        session.redo(rev).unwrap();
        assert_eq!(session.snapshot().document, doc);
        let (
            id,
            Command::ReplaceDocument {
                document: instanced,
            },
        ) = editor::instance_at(&doc, &prepared.source, 0).unwrap()
        else {
            panic!()
        };
        let layer = instanced
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap();
        assert!(layer.scene_3d && layer.spatial_coordinates);
        assert_eq!(
            layer.material.as_deref(),
            Some(prepared.material_id().as_str())
        );
        assert!(
            crate::lighting::surface(&instanced, &id)
                .unwrap()
                .imported_normals
        );
        assert_eq!(
            crate::lighting::surface(&instanced, &id).unwrap().color,
            [0.5, 0.75, 1.]
        );
        let reopened = Document::parse(&instanced.serialize().unwrap()).unwrap();
        assert_eq!(reopened, instanced);
        let deleted = materials::delete(&reopened, prepared.material_id()).unwrap();
        let (new_id, Command::ReplaceDocument { document: again }) =
            editor::instance_at(&deleted, &prepared.source, 0).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            again
                .composition()
                .layers
                .iter()
                .find(|l| l.id == new_id)
                .unwrap()
                .material
                .as_deref(),
            Some(materials::DEFAULT_ID)
        );
        assert_eq!(
            again
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .material
                .as_deref(),
            Some(materials::DEFAULT_ID)
        );
    }
    #[test]
    fn glb_refuses_unsupported_or_malformed_before_document_change() {
        let root = Temp::new();
        let (json, bin) = fixture();
        let path = root.0.join("Broken.glb");
        let directory = root.0.join("managed");
        let mut cases = vec![];
        let mut truncated = container(&json, &bin);
        truncated.pop();
        cases.push(truncated);
        let mut bad = json.clone();
        bad["bufferViews"][0]["byteLength"] = json!(usize::MAX);
        cases.push(container(&bad, &bin));
        let mut bad = json.clone();
        bad["accessors"][0]["count"] = json!(100001);
        cases.push(container(&bad, &bin));
        let mut bad = json.clone();
        bad["meshes"][0]["primitives"]
            .as_array_mut()
            .unwrap()
            .push(json!({"mode":1,"attributes":{"POSITION":0}}));
        cases.push(container(&bad, &bin));
        let mut bad = json.clone();
        bad["images"][0]["uri"] = json!("../../user.png");
        cases.push(container(&bad, &bin));
        let mut bad = json.clone();
        bad["animations"] = json!([{}]);
        cases.push(container(&bad, &bin));
        let mut bad = json.clone();
        bad["materials"][0]["alphaMode"] = json!("BLEND");
        cases.push(container(&bad, &bin));
        let mut bad = json.clone();
        bad["extensionsUsed"] = json!(["KHR_draco_mesh_compression"]);
        cases.push(container(&bad, &bin));
        let mut invalid_indices = bin.clone();
        invalid_indices[96] = 42;
        cases.push(container(&json, &invalid_indices));
        for bytes in cases {
            fs::write(&path, bytes).unwrap();
            assert!(prepare(&path, &directory).is_err());
            assert!(!directory.exists() || fs::read_dir(&directory).unwrap().next().is_none());
        }
    }
    #[test]
    fn abandoned_glb_import_cleans_all_managed_files_but_not_input() {
        let root = Temp::new();
        let (json, bin) = fixture();
        let source = root.0.join("Source.glb");
        let bytes = container(&json, &bin);
        fs::write(&source, &bytes).unwrap();
        let managed = root.0.join("managed");
        let pending = crate::media::PreparedImport::prepare(&source, &managed).unwrap();
        assert_eq!(fs::read_dir(&managed).unwrap().count(), 5);
        drop(pending);
        assert_eq!(fs::read_dir(&managed).unwrap().count(), 0);
        assert_eq!(fs::read(&source).unwrap(), bytes);
        let pending = crate::media::PreparedImport::prepare(&source, &managed).unwrap();
        let (doc, _, assets) = pending.install(&editor::blank()).unwrap();
        assert_eq!(assets.len(), 5);
        pending.commit();
        assert_eq!(fs::read_dir(&managed).unwrap().count(), 5);
        doc.validate().unwrap();
    }
    #[test]
    #[ignore = "native GPU static GLB import render"]
    fn glb_native_render_and_save_reopen() {
        use crate::{export, render};
        let root = Temp::new();
        let prepared = prepare_fixture(&root.0);
        let mut doc = editor::blank();
        doc.composition_mut().width = 320;
        doc.composition_mut().height = 240;
        let doc = prepared.install(&doc).unwrap();
        let (id, Command::ReplaceDocument { document: mut doc }) =
            editor::instance_at(&doc, &prepared.source, 0).unwrap()
        else {
            panic!()
        };
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap();
        let tr = layer.object_transform.as_mut().unwrap();
        tr.position = [160., 120., 0.];
        tr.scale = [0.5; 3];
        doc.validate().unwrap();
        let rgba = |d: &Document| {
            let frame =
                render::at_time_gpu_cancelable(d, Time::new(0, 1).unwrap(), &|| false).unwrap();
            export::gpu_image_bytes(
                &frame,
                export::ImageFormat::Png8,
                None,
                &std::sync::atomic::AtomicBool::new(false),
            )
            .unwrap()
        };
        let imported = rgba(&doc);
        let matte = materials::assign(&doc, &[id], None, materials::DEFAULT_ID).unwrap();
        let matte_png = rgba(&matte);
        let imported_pixels=image::load_from_memory(&imported).unwrap().to_rgba8();
        let matte_pixels=image::load_from_memory(&matte_png).unwrap().to_rgba8();
        let background=*imported_pixels.get_pixel(0,0);
        assert!(imported_pixels.pixels().filter(|p|**p!=background).count()>1000,
            "Imported mesh must be visibly in the viewport");
        assert!(imported_pixels.pixels().zip(matte_pixels.pixels()).filter(|(a,b)|a!=b).count()>1000,
            "Native imported material must change visible pixels");
        let path = root.0.join("Project.afp");
        fs::write(&path, crate::storage::project_bytes(&doc, &path).unwrap()).unwrap();
        let reopened = crate::storage::open(&path).unwrap();
        assert_eq!(rgba(&reopened), imported);
        if let Some(path) = std::env::var_os("AETHERFLOW_GLB_PROOF_DIR") {
            let dir = PathBuf::from(path);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("GLB-textured.png"), imported).unwrap();
            fs::write(dir.join("GLB-matte.png"), rgba(&matte)).unwrap();
        }
    }
}
