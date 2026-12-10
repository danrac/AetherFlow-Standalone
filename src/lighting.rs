//! Authored world-space directional lighting and a bounded Blinn-Phong material.
//! This is a conventional surface shader, not a PBR texture-estimation model.
use crate::{document::Document, error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const EXT: &str = "org.aetherflow.surface-lighting";
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Model {
    #[default]
    Conventional,
    MetallicRoughness,
}
impl Model {
    pub fn is_default(&self) -> bool {
        *self == Self::Conventional
    }
}
fn zero(v: &f64) -> bool {
    *v == 0.
}
fn default_ior() -> f64 {
    1.5
}
fn is_default_ior(v: &f64) -> bool {
    *v == 1.5
}
fn default_emission_color() -> [f64; 3] {
    [1.; 3]
}
fn is_default_emission_color(v: &[f64; 3]) -> bool {
    *v == [1.; 3]
}
fn is_zero_transmission(v: &f64) -> bool {
    *v == 0.
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Maps {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub recipes: BTreeMap<String, crate::texture_maps::Settings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<String>,
    pub roughness: Option<String>,
    pub metallic: Option<String>,
    pub occlusion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<String>,
    #[serde(default, skip_serializing_if = "zero")]
    pub displacement: f64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub workflow: BTreeMap<String, String>,
}
impl Maps {
    pub fn is_empty(&self) -> bool {
        self.recipes.is_empty()
            && self.workflow.is_empty()
            && self.normal.is_none()
            && self.roughness.is_none()
            && self.metallic.is_none()
            && self.occlusion.is_none()
            && self.height.is_none()
            && self.displacement == 0.
    }
    pub fn ids(&self) -> impl Iterator<Item = &String> {
        [
            &self.roughness,
            &self.metallic,
            &self.occlusion,
            &self.normal,
            &self.height,
        ]
        .into_iter()
        .flatten()
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    #[serde(default, skip_serializing_if = "Maps::is_empty")]
    pub maps: Maps,
    #[serde(default, skip_serializing_if = "Model::is_default")]
    pub model: Model,
    #[serde(default, skip_serializing_if = "zero")]
    pub metallic: f64,
    #[serde(default = "default_ior", skip_serializing_if = "is_default_ior")]
    pub ior: f64,
    /// Smooth analytic sphere/cylinder normals; old materials remain faceted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smooth: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub imported_normals: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "crate::mesh_texture::Mapping::is_default"
    )]
    pub mapping: crate::mesh_texture::Mapping,
    #[serde(
        default,
        skip_serializing_if = "crate::mesh_texture::Filter::is_default"
    )]
    pub filter: crate::mesh_texture::Filter,
    pub enabled: bool,
    pub color: [f64; 3],
    pub roughness: f64,
    pub specular: f64,
    pub emission: f64,
    /// Transmission weight. New edits use the bounded screen-space
    /// background refraction path; legacy projects without that feature keep
    /// the environment-only behavior for stable reopen/render results.
    #[serde(default, skip_serializing_if = "is_zero_transmission")]
    pub transmission: f64,
    #[serde(
        default = "default_emission_color",
        skip_serializing_if = "is_default_emission_color"
    )]
    pub emission_color: [f64; 3],
}
impl Default for Surface {
    fn default() -> Self {
        Self {
            maps: Maps::default(),
            model: Model::Conventional,
            metallic: 0.,
            ior: 1.5,
            enabled: true,
            smooth: false,
            imported_normals: false,
            texture: None,
            mapping: Default::default(),
            filter: Default::default(),
            color: [0.4, 0.28, 0.8],
            roughness: 0.5,
            specular: 0.25,
            emission: 0.,
            transmission: 0.,
            emission_color: [1.; 3],
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Directional {
    pub intensity: f64,
    pub color: [f64; 3],
    pub direction: [f64; 3],
}
impl Default for Directional {
    fn default() -> Self {
        Self {
            intensity: 0.5,
            color: [1.; 3],
            direction: [-0.7, 0.2, 0.5],
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<crate::environment::Environment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controller: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Directional>,
    pub ambient: f64,
    pub intensity: f64,
    pub color: [f64; 3],
    /// Surface-to-light direction in composition world space.
    pub direction: [f64; 3],
}
impl Default for Light {
    fn default() -> Self {
        Self {
            environment: None,
            controller: None,
            fill: None,
            ambient: 0.2,
            intensity: 1.,
            color: [1.; 3],
            direction: [0.3, -0.5, 0.8],
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    version: u32,
    materials: BTreeMap<String, Surface>,
    lights: BTreeMap<String, Light>,
}
fn read(doc: &Document) -> Result<State> {
    doc.extensions
        .get(EXT)
        .map(|v| {
            serde_json::from_value(v.clone())
                .map_err(|e| error("INVALID_VALUE", EXT, &e.to_string()))
        })
        .unwrap_or_else(|| {
            Ok(State {
                version: 1,
                ..Default::default()
            })
        })
}
pub fn surface(doc: &Document, layer: &str) -> Option<Surface> {
    read(doc).ok()?.materials.remove(layer).or_else(|| {
        let source = doc
            .compositions
            .iter()
            .flat_map(|c| &c.layers)
            .find(|l| l.id == layer)?
            .source
            .as_ref()?;
        let settings = doc
            .assets
            .iter()
            .find(|a| &a.id == source)?
            .primitive
            .as_ref()?
            .source
            .as_ref()?;
        Some(Surface {
            color: settings.color,
            ..Default::default()
        })
    })
}
pub fn update_source_color(doc: &mut Document, source: &str, new: [f64; 3]) -> Result<()> {
    let mut state = read(doc)?;
    for layer in doc
        .compositions
        .iter()
        .flat_map(|c| &c.layers)
        .filter(|l| l.source.as_deref() == Some(source))
    {
        if let Some(surface) = state.materials.get_mut(&layer.id) {
            // A root-item color edit is an explicit shared edit. Comparing colors
            // cannot identify inheritance (legacy materials and f32 UI round trips
            // need not equal the previous source swatch).
            surface.color = new;
        }
    }
    if doc.extensions.contains_key(EXT) {
        doc.extensions
            .insert(EXT.into(), serde_json::to_value(state).unwrap());
    }
    Ok(())
}
pub fn light(doc: &Document) -> Light {
    read(doc)
        .ok()
        .and_then(|mut s| s.lights.remove(&doc.composition().id))
        .unwrap_or_default()
}
pub fn set(doc: &mut Document, layer: &str, surface: Surface, light: Light) -> Result<()> {
    let mut state = read(doc)?;
    let pbr = surface.model == Model::MetallicRoughness;
    let smooth = surface.smooth;
    let imported = surface.imported_normals;
    let mapped_data = !surface.maps.is_empty();
    let normal_mapped = surface.maps.normal.is_some();
    let recipes = !surface.maps.recipes.is_empty();
    let textured = surface.texture.is_some() || mapped_data;
    let filtered = surface.filter == crate::mesh_texture::Filter::Trilinear;
    let emission_color = surface.emission_color != [1.; 3];
    let transmission = surface.transmission > 0.;
    let mapped = !surface.mapping.is_default();
    let controlled = light.controller.is_some();
    let fill = light.fill.is_some();
    let environment = light.environment.is_some();
    let reflections = light
        .environment
        .as_ref()
        .is_some_and(|e| e.reflections > 0.);
    state.materials.insert(layer.into(), surface);
    state.lights.insert(doc.composition().id.clone(), light);
    let mut next = doc.clone();
    next.extensions
        .insert(EXT.into(), serde_json::to_value(state).unwrap());
    crate::editor::feature(&mut next, "surface-lighting.v1");
    if recipes {
        crate::editor::feature(&mut next, "material-node.v1");
    }
    if normal_mapped {
        crate::editor::feature(&mut next, "normal-maps.v1");
    }
    if mapped_data {
        crate::editor::feature(&mut next, "material-data-maps.v1");
    }
    if pbr {
        crate::editor::feature(&mut next, "pbr-materials.v1");
    }
    if emission_color {
        crate::editor::feature(&mut next, "emission-color.v1");
    }
    if transmission {
        crate::editor::feature(&mut next, "transmission-material.v1");
        crate::editor::feature(&mut next, "screen-refraction.v1");
        crate::editor::feature(&mut next, "transparent-shadows.v1");
        crate::editor::feature(&mut next, "colored-transparent-shadows.v1");
    }
    if environment {
        crate::editor::feature(&mut next, "environment-lighting.v1");
    }
    if reflections {
        crate::editor::feature(&mut next, "environment-reflections.v1");
    }
    if smooth {
        crate::editor::feature(&mut next, "smooth-primitives.v1");
    }
    if imported {
        crate::editor::feature(&mut next, "mesh-normals.v1");
    }
    if textured {
        crate::editor::feature(&mut next, "mesh-textures.v1");
        if next
            .compositions
            .iter()
            .flat_map(|c| &c.layers)
            .find(|l| l.id == layer)
            .and_then(|l| l.source.as_ref())
            .and_then(|id| next.assets.iter().find(|a| &a.id == id))
            .is_some_and(|a| a.primitive.is_some())
        {
            crate::editor::feature(&mut next, "primitive-textures.v1");
        }
    }
    if controlled {
        crate::editor::feature(&mut next, "light-controller.v1");
    }
    if fill {
        crate::editor::feature(&mut next, "fill-light.v1");
    }
    if filtered {
        crate::editor::feature(&mut next, "texture-mips.v1");
    }
    if mapped {
        crate::editor::feature(&mut next, "texture-mapping.v1");
    }
    validate(&next)?;
    if textured {
        let layer = next
            .compositions
            .iter()
            .flat_map(|c| &c.layers)
            .find(|l| l.id == layer)
            .ok_or_else(|| error("MISSING_OBJECT", layer, "Layer missing"))?;
        crate::mesh_texture::validate_gpu_surface_sources(
            &next,
            layer,
            crate::document::Time::new(0, 1)?,
        )?;
    }
    *doc = next;
    Ok(())
}
pub fn validate(doc: &Document) -> Result<()> {
    for surface in read(doc)?.materials.values() {
        if !surface.maps.displacement.is_finite() || surface.maps.displacement.abs() > 100. {
            return Err(error(
                "INVALID_VALUE",
                EXT,
                "Displacement amount must be finite and between -100 and 100",
            ));
        }
    }
    if !doc.extensions.contains_key(EXT) {
        return Ok(());
    }
    let state = read(doc)?;
    for (id, surface) in &state.materials {
        validate_model(doc, surface)?;
        surface.mapping.validate()?;
        if !surface.mapping.is_default()
            && !doc
                .required_features
                .iter()
                .any(|v| v == "texture-mapping.v1")
        {
            return Err(error(
                "INVALID_VALUE",
                id,
                "Texture mapping requires texture-mapping.v1",
            ));
        }
        if surface.filter == crate::mesh_texture::Filter::Trilinear
            && !doc.required_features.iter().any(|f| f == "texture-mips.v1")
        {
            return Err(error(
                "INVALID_VALUE",
                id,
                "Trilinear filtering requires texture-mips.v1",
            ));
        }
        if !surface.maps.is_empty()
            && (surface.model != Model::MetallicRoughness
                || !doc
                    .required_features
                    .iter()
                    .any(|f| f == "material-data-maps.v1"))
        {
            return Err(error(
                "MISSING_FEATURE",
                id,
                "Data maps require metallic/roughness shading and material-data-maps.v1",
            ));
        }
        for (port, recipe) in &surface.maps.recipes {
            let assigned = match port.as_str() {
                "Normal" => surface.maps.normal.is_some(),
                "Roughness" => surface.maps.roughness.is_some(),
                "Metallic" => surface.maps.metallic.is_some(),
                "Occlusion" => surface.maps.occlusion.is_some(),
                "Height" => surface.maps.height.is_some(),
                _ => false,
            };
            if !assigned
                || !recipe.valid()
                || !doc
                    .required_features
                    .iter()
                    .any(|f| f == "material-node.v1")
            {
                return Err(error(
                    "INVALID_VALUE",
                    id,
                    "Invalid material map recipe or missing material-node.v1",
                ));
            }
        }
        if surface.maps.normal.is_some()
            && (!doc.required_features.iter().any(|f| f == "normal-maps.v1")
                || surface.mapping.address == crate::mesh_texture::Address::Mirror)
        {
            return Err(error(
                "INVALID_VALUE",
                id,
                "Normal maps require normal-maps.v1 and Clamp or Repeat UV addressing",
            ));
        }
        for texture in surface.texture.iter().chain(surface.maps.ids()) {
            let mesh = doc
                .compositions
                .iter()
                .flat_map(|c| &c.layers)
                .find(|l| &l.id == id)
                .and_then(|l| l.source.as_ref())
                .and_then(|id| doc.assets.iter().find(|a| &a.id == id))
                .is_some_and(|a| {
                    a.kind == "mesh"
                        && (a.primitive.is_none()
                            || doc
                                .required_features
                                .iter()
                                .any(|f| f == "primitive-textures.v1"))
                });
            if !mesh
                || !doc
                    .required_features
                    .iter()
                    .any(|v| v == "mesh-textures.v1")
            {
                return Err(error(
                    "INVALID_VALUE",
                    id,
                    "Image textures require mesh-textures.v1; native primitives also require primitive-textures.v1",
                ));
            }
            if !doc
                .assets
                .iter()
                .any(|a| &a.id == texture && a.kind == "image")
            {
                return Err(error(
                    "MISSING_TEXTURE",
                    texture,
                    "Assign an existing image item or clear the material texture before deleting it",
                ));
            }
        }
        if surface.imported_normals {
            let mesh = doc
                .compositions
                .iter()
                .flat_map(|c| &c.layers)
                .find(|l| &l.id == id)
                .and_then(|l| l.source.as_ref())
                .and_then(|id| doc.assets.iter().find(|a| &a.id == id))
                .is_some_and(|a| {
                    a.kind == "mesh"
                        && (a.primitive.is_none()
                            || doc
                                .required_features
                                .iter()
                                .any(|f| f == "primitive-textures.v1"))
                });
            if !mesh || !doc.required_features.iter().any(|v| v == "mesh-normals.v1") {
                return Err(error(
                    "INVALID_VALUE",
                    id,
                    "Imported normals require an imported mesh and mesh-normals.v1",
                ));
            }
        }
        if surface.smooth {
            let native = doc
                .compositions
                .iter()
                .flat_map(|c| &c.layers)
                .find(|l| &l.id == id)
                .and_then(|l| l.source.as_ref())
                .and_then(|id| doc.assets.iter().find(|a| &a.id == id))
                .is_some_and(|a| a.primitive.is_some());
            if !native
                || !doc
                    .required_features
                    .iter()
                    .any(|v| v == "smooth-primitives.v1")
            {
                return Err(error(
                    "INVALID_VALUE",
                    id,
                    "Smooth shading requires a native primitive and smooth-primitives.v1",
                ));
            }
        }
    }
    for (comp, light) in &state.lights {
        if let Some(env) = &light.environment {
            crate::environment::validate(doc, env)?;
        }
        if let Some(id) = &light.controller {
            let layer = doc
                .compositions
                .iter()
                .find(|c| &c.id == comp)
                .and_then(|c| c.layers.iter().find(|l| &l.id == id));
            if !doc
                .required_features
                .iter()
                .any(|f| f == "light-controller.v1")
                || layer.is_none_or(|l| {
                    !l.scene_3d
                        || l.object_transform.is_none()
                        || l.kind != "null"
                        || crate::parenting::link(doc, id).is_some()
                })
            {
                return Err(error(
                    "INVALID_VALUE",
                    id,
                    "Light controller requires an unparented 3D null in the same composition and light-controller.v1",
                ));
            }
        }
    }
    let bounded = |v: f64, high: f64| v.is_finite() && (0.0..=high).contains(&v);
    if state.lights.values().any(|l| {
        l.fill.as_ref().is_some_and(|f| {
            !bounded(f.intensity, 100.)
                || !f.color.iter().all(|v| bounded(*v, 1.))
                || !f.direction.iter().all(|v| v.is_finite() && v.abs() <= 1e6)
                || f.direction.iter().map(|v| v * v).sum::<f64>() < 1e-12
                || !doc.required_features.iter().any(|v| v == "fill-light.v1")
        })
    }) {
        return Err(error(
            "INVALID_VALUE",
            EXT,
            "Invalid fill light or missing fill-light.v1",
        ));
    }
    if state.version != 1
        || state.materials.len() > 256
        || state.lights.len() > 32
        || !doc
            .required_features
            .iter()
            .any(|v| v == "surface-lighting.v1")
        || state.materials.values().any(|s| {
            !s.color.iter().all(|v| bounded(*v, 1.))
                || !bounded(s.roughness, 1.)
                || !bounded(s.specular, 1.)
                || !bounded(s.emission, 100.)
                || !bounded(s.transmission, 1.)
                || !s.emission_color.iter().all(|v| bounded(*v, 100.))
                || (s.emission_color != [1.; 3]
                    && !doc
                        .required_features
                        .iter()
                        .any(|f| f == "emission-color.v1"))
        })
        || state.lights.values().any(|l| {
            !bounded(l.ambient, 10.)
                || !bounded(l.intensity, 100.)
                || !l.color.iter().all(|v| bounded(*v, 1.))
                || !l.direction.iter().all(|v| v.is_finite() && v.abs() <= 1e6)
                || l.direction.iter().map(|v| v * v).sum::<f64>() < 1e-12
        })
    {
        return Err(error(
            "INVALID_VALUE",
            EXT,
            "Invalid surface or scene light",
        ));
    }
    Ok(())
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn norm(v: [f64; 3]) -> [f64; 3] {
    let len = dot(v, v).sqrt().max(1e-12);
    v.map(|x| x / len)
}
/// Front/back orientation follows the visible side. No cast shadows or indirect bounce.
pub fn shade(s: &Surface, l: &Light, normal: [f64; 3], view: [f64; 3]) -> [f64; 3] {
    shade_color(s, l, normal, view, s.color)
}
pub fn shade_color(
    s: &Surface,
    l: &Light,
    normal: [f64; 3],
    view: [f64; 3],
    color: [f64; 3],
) -> [f64; 3] {
    let view = norm(view);
    let mut n = norm(normal);
    if dot(n, view) < 0. {
        n = n.map(|v| -v)
    }
    if s.model == Model::MetallicRoughness {
        let direct = crate::pbr::direct(s, color, n, view, l.direction);
        let fill = l.fill.as_ref().map_or([0.; 3], |f| {
            let b = crate::pbr::direct(s, color, n, view, f.direction);
            std::array::from_fn(|i| b[i] * f.color[i] * f.intensity)
        });
        let indirect = crate::pbr::indirect(s, color, n, view, [l.ambient; 3], [0.; 3]);
        return std::array::from_fn(|i| {
            indirect[i]
                + if s.emission_color == [1.; 3] {
                    color[i] * s.emission
                } else {
                    s.emission_color[i] * s.emission
                }
                + direct[i] * l.color[i] * l.intensity
                + fill[i]
        });
    }
    let direction = norm(l.direction);
    let diffuse = dot(n, direction).max(0.);
    let half = norm(std::array::from_fn(|i| view[i] + direction[i]));
    let exponent = 2.0 / (s.roughness.max(0.04).powi(2)) - 2.;
    let spec = if diffuse > 0. {
        s.specular * dot(n, half).max(0.).powf(exponent)
    } else {
        0.
    };
    let extra = l.fill.as_ref().map_or([0.; 3], |fill| {
        let direction = norm(fill.direction);
        let diffuse = dot(n, direction).max(0.);
        let half = norm(std::array::from_fn(|i| view[i] + direction[i]));
        let spec = if diffuse > 0. {
            s.specular * dot(n, half).max(0.).powf(exponent)
        } else {
            0.
        };
        std::array::from_fn(|i| fill.color[i] * fill.intensity * (color[i] * diffuse + spec))
    });
    std::array::from_fn(|i| {
        color[i] * l.ambient
            + if s.emission_color == [1.; 3] {
                color[i] * s.emission
            } else {
                s.emission_color[i] * s.emission
            }
            + l.color[i] * l.intensity * (color[i] * diffuse + spec)
            + extra[i]
    })
}

pub fn prune(doc: &mut Document) {
    if !doc.extensions.contains_key(EXT) {
        return;
    }
    if let Ok(mut state) = read(doc) {
        state.materials.retain(|id, _| {
            doc.compositions
                .iter()
                .any(|c| c.layers.iter().any(|l| &l.id == id))
        });
        state
            .lights
            .retain(|id, _| doc.compositions.iter().any(|c| &c.id == id));
        for (comp, light) in &mut state.lights {
            if light.controller.as_ref().is_some_and(|id| {
                !doc.compositions
                    .iter()
                    .any(|c| &c.id == comp && c.layers.iter().any(|l| &l.id == id))
            }) {
                light.controller = None;
            }
        }
        doc.extensions
            .insert(EXT.into(), serde_json::to_value(state).unwrap());
    }
}
pub fn copy_surface(doc: &mut Document, from: &str, to: &str) -> Result<()> {
    if let Some(surface) = surface(doc, from) {
        let light = light(doc);
        set(doc, to, surface, light)?;
    }
    Ok(())
}

/// Affine cofactor maps normals without dividing by a possibly zero determinant.
/// The renderer uses two-sided lighting, so reflected orientation is intentional.
pub fn transform_normal(normal: [f64; 3], basis: [[f64; 3]; 3]) -> [f64; 3] {
    fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }
    let c = [
        cross(basis[1], basis[2]),
        cross(basis[2], basis[0]),
        cross(basis[0], basis[1]),
    ];
    norm(std::array::from_fn(|i| {
        (0..3).map(|j| normal[j] * c[j][i]).sum()
    }))
}

/// Evaluated key light; authored direction is rotated by normal 3D rotation keys.
pub fn at_time(doc: &Document, time: crate::document::Time) -> Result<Light> {
    let mut light = light(doc);
    if let Some(id) = &light.controller {
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|l| &l.id == id)
            .ok_or_else(|| error("MISSING_OBJECT", id, "Light controller missing"))?;
        if !crate::evaluate::layer_enabled(layer, time) {
            light.intensity = 0.;
            return Ok(light);
        }
        let transform = crate::evaluate::object_transform(layer, time)?
            .ok_or_else(|| error("INVALID_VALUE", id, "3D controller transform missing"))?;
        for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
            let (sin, cos) = transform.rotation[axis].to_radians().sin_cos();
            let x = light.direction[a] * cos - light.direction[b] * sin;
            light.direction[b] = light.direction[a] * sin + light.direction[b] * cos;
            light.direction[a] = x;
        }
    }
    Ok(light)
}
pub fn create_controller(doc: &Document) -> Result<(Document, String)> {
    if let Some(id) = light(doc).controller {
        return Ok((doc.clone(), id));
    }
    let (id, crate::session::Command::ReplaceDocument { document: next }) =
        crate::editor::new_null(doc)?
    else {
        unreachable!()
    };
    let mut next = crate::scene3d::toggle(&next, std::slice::from_ref(&id), true)?;
    let layer = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    layer.name = "Key Light Controller".into();
    let source = layer.source.clone();
    if let Some(asset) = next
        .assets
        .iter_mut()
        .find(|a| Some(&a.id) == source.as_ref())
    {
        asset.name = "Key Light Controller".into();
    }
    let mut state = read(&next)?;
    let mut key = light(&next);
    key.controller = Some(id.clone());
    state.lights.insert(next.composition().id.clone(), key);
    next.extensions
        .insert(EXT.into(), serde_json::to_value(state).unwrap());
    crate::editor::feature(&mut next, "surface-lighting.v1");
    crate::editor::feature(&mut next, "light-controller.v1");
    next.validate()?;
    Ok((next, id))
}

pub fn validate_model(doc: &Document, s: &Surface) -> Result<()> {
    if !s.metallic.is_finite()
        || !(0. ..=1.).contains(&s.metallic)
        || !s.ior.is_finite()
        || !(1. ..=3.).contains(&s.ior)
        || !s.transmission.is_finite()
        || !(0. ..=1.).contains(&s.transmission)
        || (s.transmission > 0.
            && !doc
                .required_features
                .iter()
                .any(|f| f == "transmission-material.v1"))
        || (s.model == Model::MetallicRoughness
            && !doc
                .required_features
                .iter()
                .any(|f| f == "pbr-materials.v1"))
    {
        return Err(error(
            "INVALID_VALUE",
            "material",
            "PBR requires pbr-materials.v1, metallic 0–1, IOR 1–3, and transmission 0–1 with transmission-material.v1",
        ));
    }
    Ok(())
}
