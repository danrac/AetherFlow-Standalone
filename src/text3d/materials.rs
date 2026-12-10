//! Named text-region materials reuse the native Surface shader, not a second renderer.
use super::{fail, Result};
use crate::{document::Document, lighting::Surface};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const EXT: &str = "org.aetherflow.text-materials";
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub name: String,
    pub surface: Surface,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    version: u32,
    materials: BTreeMap<String, Material>,
}
pub fn list(doc: &Document) -> BTreeMap<String, Material> {
    read(doc).map(|v| v.materials).unwrap_or_default()
}
fn read(doc: &Document) -> Result<Library> {
    doc.extensions.get(EXT).map_or_else(
        || {
            Ok(Library {
                version: 1,
                ..Default::default()
            })
        },
        |v| serde_json::from_value(v.clone()).map_err(|_| fail("Malformed text material library")),
    )
}
pub fn validate(doc: &Document) -> Result<()> {
    let library = read(doc)?;
    if library.version != 1
        || library.materials.len() > 64
        || (doc.extensions.contains_key(EXT)
            && !doc
                .required_features
                .iter()
                .any(|f| f == "text-materials.v1"))
    {
        return Err(fail(
            "Text materials require version 1, text-materials.v1 and at most 64 materials",
        ));
    }
    for (id, m) in library.materials {
        let s = &m.surface;
        crate::lighting::validate_model(doc, s)?;
        if id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"-_.".contains(&v))
            || m.name.trim().is_empty()
            || m.name.len() > 256
            || !s.maps.is_empty()
            || s.texture.is_some()
            || s.smooth
            || s.imported_normals
            || !s.mapping.is_default()
            || s.filter != crate::mesh_texture::Filter::default()
            || !s.enabled
            || s.color
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            || !s.roughness.is_finite()
            || !(0. ..=1.).contains(&s.roughness)
            || !s.specular.is_finite()
            || !(0. ..=1.).contains(&s.specular)
            || !s.emission.is_finite()
            || !(0. ..=100.).contains(&s.emission)
        {
            return Err(fail(
                "Invalid named text material; texture mapping and imported/smooth normals are not supported on text regions",
            ));
        }
    }
    Ok(())
}
pub fn set(doc: &Document, id: &str, value: Option<Material>) -> Result<Document> {
    let mut next = doc.clone();
    let mut library = read(doc)?;
    if let Some(value) = value {
        if value.surface.model == crate::lighting::Model::MetallicRoughness {
            crate::editor::feature(&mut next, "pbr-materials.v1");
        }
        library.materials.insert(id.into(), value);
    } else {
        library.materials.remove(id);
    }
    next.extensions.insert(
        EXT.into(),
        serde_json::to_value(library).map_err(|_| fail("Invalid material data"))?,
    );
    crate::editor::feature(&mut next, "text-materials.v1");
    next.validate()?;
    Ok(next)
}
