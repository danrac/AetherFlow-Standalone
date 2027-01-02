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
    /// Camera-visible depth matte: clears only farther geometry in its own 3D group.
    Holdout,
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
fn default_radius()->[f64;3]{[25.,12.,6.]}
fn standard_radius(v:&[f64;3])->bool{*v==default_radius()}
pub const HOLDOUT_FEATURE:&str="geometry-holdout.v1";
pub(crate) fn enroll_transport(doc:&mut Document,s:&Surface){
    if s.maps.bump.is_some(){crate::editor::feature(doc,crate::surface_bump::FEATURE);if s.mapping.triplanar(){crate::editor::feature(doc,crate::surface_bump::TRIPLANAR_FEATURE);}}
    if s.maps.bump.is_some()&&s.maps.displacement!=0.{crate::editor::feature(doc,crate::surface_bump::RESIDUAL_FEATURE);}
    if s.model==Model::Holdout{crate::editor::feature(doc,HOLDOUT_FEATURE);}
    if s.maps.workflow.values().any(|r|crate::workflows::image_reference_scoped(r)){
        crate::editor::feature(doc,crate::workflows::IMAGE_REFERENCE_FEATURE);
    }

    if s.maps.chip_cap_subdivisions.is_some(){crate::editor::feature(doc,crate::closed_displacement::STONE_CAP_FEATURE);}
    if s.maps.cavity_strength.is_some(){crate::editor::feature(doc,CAVITY_FEATURE);if s.mapping.triplanar(){crate::editor::feature(doc,TRIPLANAR_CAVITY_FEATURE);}}
    if s.mapping.triplanar(){
        crate::editor::feature(doc,"triplanar-material.v1");
        if scalar_triplanar_height(s){crate::editor::feature(doc,SCALAR_TRIPLANAR_HEIGHT_FEATURE);}
        if s.maps.has_height_source(){crate::editor::feature(doc,"triplanar-height.v1");}
        if s.maps.normal.is_some()||s.maps.workflow.contains_key("Normal"){crate::editor::feature(doc,"triplanar-normal.v1");}
        if !s.maps.workflow.is_empty()||!s.maps.recipes.is_empty(){crate::editor::feature(doc,"triplanar-graph.v1");}
    }
    if s.transmission_roughness!=0. {crate::editor::feature(doc,"rough-entry.v1");}
    if s.subsurface!=0. || !standard_radius(&s.scatter_radius){crate::editor::feature(doc,"subsurface.v1");}
    if emission_mask(s){crate::editor::feature(doc,EMISSION_MASK_FEATURE);}
    if subsurface_image_maps(s){crate::editor::feature(doc,SUBSURFACE_IMAGE_MAPS_FEATURE);}
    if mapped_subsurface(s){crate::editor::feature(doc,MAPPED_SUBSURFACE_FEATURE);crate::editor::feature(doc,CLOSED_SUBSURFACE_FEATURE);}
    if let Some(field)=s.object_field {
        crate::editor::feature(doc,"object-field-material.v1");
        if field.displacement!=0.{crate::editor::feature(doc,crate::closed_displacement::FEATURE);}
    }
    match s.maps.displacement_direction {
        DisplacementDirection::WorldZ=>{},
        DisplacementDirection::SurfaceNormal=>crate::editor::feature(doc,"planar-normal-displacement.v1"),
        DisplacementDirection::ClosedSurfaceNormal=>crate::editor::feature(doc,crate::closed_displacement::FEATURE),
    }
}
pub const SUBSURFACE_IMAGE_MAPS_FEATURE:&str="subsurface-image-maps.v1";
/// Scalar independent emission multiplier; same authored UV/triplanar
/// sampling as the other material maps, never changes base color/opacity.
pub const EMISSION_MASK_ROLE:&str="Emission Mask";
pub const EMISSION_MASK_FEATURE:&str="material-emission-mask.v1";
pub(crate) fn emission_mask(s:&Surface)->bool{s.maps.workflow.contains_key(EMISSION_MASK_ROLE)}
pub(crate) fn emission_mask_compatible(s:&Surface)->bool{
    s.enabled&&s.model==Model::MetallicRoughness&&s.transmission==0.&&s.subsurface==0.
        &&s.object_field.is_none()&&!s.mapping.has_transparent_border()&&s.filter.is_default()&&s.maps.bump.is_none()
        &&!s.maps.has_height_source()&&s.maps.displacement==0.
        &&s.maps.displacement_direction.is_default()&&s.maps.chip_cap_subdivisions.is_none()
        &&!subsurface_image_maps(s)
        &&(s.texture.is_some()||s.maps.workflow.contains_key("Image"))
}
pub const SSS_STRENGTH_ROLE:&str="Subsurface Strength";
pub const SSS_TINT_ROLE:&str="Subsurface Tint";
pub(crate) fn subsurface_image_maps(s:&Surface)->bool{s.maps.workflow.contains_key(SSS_STRENGTH_ROLE)||s.maps.workflow.contains_key(SSS_TINT_ROLE)}
pub const MAPPED_SUBSURFACE_FEATURE:&str="mapped-subsurface.v1";
pub const CLOSED_SUBSURFACE_FEATURE:&str="closed-native-subsurface.v1";
pub(crate) fn mapped_subsurface(s:&Surface)->bool{
    s.subsurface>0.&&(s.texture.is_some()||!s.maps.is_empty())
}
/// Single-scatter transport needs an opaque dielectric. Color and numeric maps affect the same surface evaluation; active relief,
/// alpha borders and incompatible optical modes remain explicit refusals. Metallic maps reduce scattering by the local dielectric fraction.
pub(crate) fn subsurface_maps_compatible(s:&Surface)->bool{
    let m=&s.maps;
    s.enabled&&s.model==Model::MetallicRoughness&&s.metallic==0.&&s.transmission==0.&&s.emission==0.
        &&s.object_field.is_none()&&!s.mapping.has_transparent_border()
        &&m.displacement==0.&&m.valid_cavity()
        &&m.workflow.keys().chain(m.recipes.keys()).all(|k|matches!(k.as_str(),"Image"|"Normal"|"Roughness"|"Metallic"|"Occlusion"|"Height"|SSS_STRENGTH_ROLE|SSS_TINT_ROLE))
}
pub(crate) fn closed_subsurface_item(doc:&Document,item:&crate::document::ProjectItem,time:crate::document::Time)->bool{
    let Some(p)=item.primitive.as_ref()else{return false};
    if p.geometry.is_none(){return matches!(p.kind.as_str(),"cube"|"sphere"|"cylinder");}
    if !doc.required_features.iter().any(|f|f==CLOSED_SUBSURFACE_FEATURE){return false;}
    let Some(recipe)=crate::geometry::recipe(item)else{return false;};
    let Ok(g)=crate::geometry::evaluate(doc,recipe,time)else{return false;};
    crate::mesh_modifiers::certify_closed_shell(&g).is_ok()
}
pub(crate) fn valid_medium(s:&Surface)->bool {
    (0. ..=1.).contains(&s.transmission_roughness)
        && (s.transmission_roughness==0. || (s.enabled && s.model==Model::MetallicRoughness && s.metallic==0. && s.transmission>0.))
        && (0. ..=1.).contains(&s.subsurface) && s.scatter_radius.iter().all(|v|(0.1..=10000.).contains(v))
        && (s.subsurface==0. || (s.enabled && s.metallic==0. && s.transmission==0. && s.emission==0.
            && ((s.texture.is_none() && s.maps.is_empty())||subsurface_maps_compatible(s))))
}
fn is_zero_transmission(v: &f64) -> bool {
    *v == 0.
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum DisplacementDirection {
    #[default] WorldZ,
    /// Certified planar mesh, displacement perpendicular to its actual transformed surface.
    SurfaceNormal,
    /// Watertight native closed primitives; pinned hard rims and shared
    /// chart seam/pole samples. Refuses arbitrary imported/live geometry.
    ClosedSurfaceNormal,
}
impl DisplacementDirection {
    pub fn is_default(&self)->bool{*self==Self::WorldZ}
}
/// One oriented plane, nondegenerate and coplanar over all vertices.
/// Use a relative tolerance to accommodate ordinary imported f32 geometry.
pub(crate) fn planar_normal(vertices:&[[f64;3]],faces:&[[usize;3]])->Result<[f64;3]>{
    let fail=||error("UNSUPPORTED_DISPLACEMENT","surfaceNormal","Surface-normal displacement requires one consistently oriented nondegenerate planar imported mesh");
    let Some(first)=faces.first() else{return Err(fail())};
    let o=vertices[first[0]];
    let sub=|a:[f64;3],b:[f64;3]|std::array::from_fn::<_,3,_>(|i|a[i]-b[i]);
    let cross=|a:[f64;3],b:[f64;3]|[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];
    let dot=|a:[f64;3],b:[f64;3]|a.iter().zip(b).map(|(a,b)|a*b).sum::<f64>();
    let get=|f:&[usize;3]|{
        let a=sub(vertices[f[1]],vertices[f[0]]);let b=sub(vertices[f[2]],vertices[f[0]]);
        let n=cross(a,b);let len=dot(n,n).sqrt();
        (len.is_finite()&&len>1e-12).then(||n.map(|x|x/len))
    };
    let n=get(first).ok_or_else(fail)?;
    let diameter=vertices.iter().map(|v|{let q=sub(*v,o);dot(q,q).sqrt()}).fold(0.,f64::max);
    if vertices.iter().flatten().any(|v|!v.is_finite())||!diameter.is_finite()||diameter<=1e-9||vertices.iter().any(|v|dot(sub(*v,o),n).abs()>diameter*1e-6)
        ||faces.iter().any(|f|get(f).is_none_or(|q|dot(q,n)<1.-1e-6)){return Err(fail())}
    Ok(n)
}
pub(crate) fn planar_displacement_source(mesh:&crate::media::MeshGeometry,uvs:&crate::media::CornerUvs)->Result<()> {
    if mesh.1.len()>4096||uvs.len()!=mesh.1.len(){return Err(error("UNSUPPORTED_DISPLACEMENT","surfaceNormal","Certified planar displacement requires complete face UVs and at most 4096 original faces"))}
    planar_normal(&mesh.0.iter().map(|p|p.map(f64::from)).collect::<Vec<_>>(),&mesh.1)?;
    let mut unique=BTreeMap::<[u32;3],[f64;2]>::new();
    for (f,uv) in mesh.1.iter().zip(uvs) {
        let uv=uv.ok_or_else(||error("UNSUPPORTED_DISPLACEMENT","surfaceNormal","Every source face needs complete UVs"))?;
        for (i,point) in f.iter().enumerate(){
            let key=mesh.0[*point].map(|x|if x==0.{0}else{x.to_bits()});
            if let Some(prior)=unique.insert(key,uv[i]){if prior.iter().zip(uv[i]).any(|(a,b)|(a-b).abs()>1e-8){
                return Err(error("UNSUPPORTED_DISPLACEMENT","surfaceNormal","UV discontinuity on a shared source vertex would crack the displaced plane"));
            }}
        }
    }
    Ok(())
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
    /// Local recess visibility, using the mutually exclusive Occlusion slot.
    /// Absent retains the legacy baked-AO multiply. Some(0) is an explicit
    /// cavity-mode identity; it does not multiply the broad geometric AO.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cavity_strength: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub bump:Option<crate::surface_bump::Settings>,
    #[serde(default, skip_serializing_if = "zero")]
    pub displacement: f64,
    #[serde(default,skip_serializing_if="DisplacementDirection::is_default")]
    pub displacement_direction: DisplacementDirection,
    /// Optional authored tessellation for certified chip-stone front-cap Height only.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub chip_cap_subdivisions:Option<u8>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub workflow: BTreeMap<String, String>,
}
pub const SCALAR_TRIPLANAR_HEIGHT_FEATURE:&str="scalar-base-triplanar-height.v1";
/// Only a numeric geometric Height source, with no color or other maps.
/// Actual geometry consumes the projected scalar before scalar PBR shading.
pub(crate) fn scalar_triplanar_height(s:&Surface)->bool{
 s.enabled&&s.model==Model::MetallicRoughness&&s.mapping.triplanar()&&s.texture.is_none()
 &&s.maps.has_height_source()&&s.maps.active_bump().is_none()&&s.maps.normal.is_none()&&s.maps.roughness.is_none()&&s.maps.metallic.is_none()&&s.maps.occlusion.is_none()&&s.maps.cavity_strength.is_none()
 &&s.maps.workflow.keys().all(|k|k=="Height")&&s.maps.recipes.keys().all(|k|k=="Height")
 &&s.object_field.is_none()&&s.transmission==0.&&s.subsurface==0.&&s.emission==0.&&s.filter.is_default()
 &&(s.maps.displacement_direction==DisplacementDirection::ClosedSurfaceNormal||s.maps.displacement==0.)
}
pub const CAVITY_FEATURE:&str="local-cavity-visibility.v1";
pub const TRIPLANAR_CAVITY_FEATURE:&str="triplanar-local-cavity.v1";
/// Overlapping broad and local visibility estimates are not independent.
/// Local cavity is deliberately a conservative strongest-occlusion fit,
/// not additional physical ray tracing or a base-color dirt multiplier.
pub fn ambient_map_visibility(map:f64,geometry:f64,cavity_strength:Option<f64>)->f64{
    match cavity_strength {
        Some(strength)=>geometry.min(1.-strength*(1.-map)),
        None=>map*geometry,
    }
}
impl Maps {
    pub fn active_bump(&self)->Option<crate::surface_bump::Settings>{self.bump.filter(|b|b.active()&&self.has_height_source())}
    pub fn has_occlusion_source(&self)->bool{self.occlusion.is_some()||self.workflow.contains_key("Occlusion")}
    pub fn valid_cavity(&self)->bool{self.cavity_strength.is_none_or(|v|(0. ..=1.).contains(&v))}
    pub fn has_height_source(&self)->bool {self.height.is_some() || self.workflow.contains_key("Height")}
    pub fn has_height_displacement(&self)->bool {self.has_height_source() && self.displacement!=0.}
    /// Exactly neutral closed relief must not enroll a fallback scalar-map
    /// shader path merely because the author has kept a height image selected.
    /// Evaluated copies only; never mutate serialized material bindings.
    pub(crate) fn suppress_inactive_closed_height(&mut self){
        if self.displacement_direction==DisplacementDirection::ClosedSurfaceNormal&&self.displacement==0.&&self.active_bump().is_none(){
            self.height=None;
            self.recipes.remove("Height");
            self.workflow.remove("Height");
            self.displacement_direction=DisplacementDirection::WorldZ;
        }
    }
    pub fn is_empty(&self) -> bool {
        self.recipes.is_empty()
            && self.workflow.is_empty()
            && self.normal.is_none()
            && self.roughness.is_none()
            && self.metallic.is_none()
            && self.occlusion.is_none()
            && self.cavity_strength.is_none()
            && self.height.is_none()
            && self.bump.is_none()
            && self.displacement == 0.
            && self.displacement_direction.is_default()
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_field: Option<crate::object_field::Field>,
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
    #[serde(default,skip_serializing_if="is_zero_transmission")]
    pub transmission_roughness:f64,
    #[serde(default,skip_serializing_if="is_zero_transmission")]
    pub subsurface:f64,
    #[serde(default="default_radius",skip_serializing_if="standard_radius")]
    pub scatter_radius:[f64;3],
    #[serde(
        default = "default_emission_color",
        skip_serializing_if = "is_default_emission_color"
    )]
    pub emission_color: [f64; 3],
}
impl Default for Surface {
    fn default() -> Self {
        Self {
            object_field: None,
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
            transmission_roughness:0.,
            subsurface:0., scatter_radius:default_radius(),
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
/// Actual material lookup by stable layer ID. Validated document state is a
/// JSON map; deserializing every other layer's surface on each draw made
/// large ordinary-mesh scenes quadratic in material count.
fn local_surface(doc:&Document,layer:&str)->Option<Surface>{
    let row=doc.extensions.get(EXT)?.get("materials")?.get(layer)?;
    serde_json::from_value(row.clone()).ok()
}
pub(crate) fn layout_surface(local:Option<&Surface>)->Surface{
    Surface{enabled:true,smooth:local.is_some_and(|s|s.smooth),
        imported_normals:local.is_some_and(|s|s.imported_normals),
        model:Model::Conventional,color:[0.34;3],roughness:1.,specular:0.,..Default::default()}
}
pub fn surface(doc: &Document, layer: &str) -> Option<Surface> {
    // Bypass shared/workflow material resolution, texture/normal/height
    // atlas and optical BSDF before the geometry pass asks for them.
    // Source mesh and its UVs remain untouched; Layout shows base geometry.
    if crate::scene_render_settings::layout_active(doc)
        && doc.composition().layers.iter().find(|l|l.id==layer).is_some_and(|l|crate::scene_render_settings::layout_geometry(doc,l)){
        let local=local_surface(doc,layer);
        return Some(layout_surface(local.as_ref()));
    }
    authored_surface(doc,layer)
}
/// Unmodified material lookup for eligibility checks even while Layout's
/// preview neutral material substitution is active.
pub(crate) fn authored_surface(doc:&Document,layer:&str)->Option<Surface>{
    // Legacy projects keep the old lookup path; a project-level binding
    // resolves only when the versioned shared material feature is present.
    if doc.required_features.iter().any(|f| f==crate::text3d::materials::FEATURE) {
        let instance = doc.compositions.iter().flat_map(|c| &c.layers).find(|l| l.id == layer);
        if let Some(id) = instance.and_then(|l| l.material.as_ref()) {
            let mut shared = crate::text3d::materials::get(doc,id)?.resolved(doc).ok()?;
            if let Some(local) = local_surface(doc,layer) {
                shared.smooth = local.smooth;
                shared.imported_normals = local.imported_normals;
            }
            return crate::material_instance_variation::resolved_surface(doc,layer,id,shared);
        }
    }
    local_surface(doc,layer).or_else(|| {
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
/// Exact authored composition environment; no surface, camera, or layer ownership changes.
pub fn environment_for(doc:&Document,composition:&str)->Result<Option<crate::environment::Environment>>{
    if !doc.compositions.iter().any(|c|c.id==composition){return Err(error("MISSING_OBJECT","composition","Composition missing"));}
    Ok(read(doc)?.lights.get(composition).and_then(|l|l.environment.clone()))
}
pub(crate) fn set_environment(doc:&mut Document,composition:&str,environment:Option<crate::environment::Environment>)->Result<()> {
    if !doc.compositions.iter().any(|c|c.id==composition){return Err(error("MISSING_OBJECT","composition","Composition missing"));}
    if environment.is_none()&&environment_for(doc,composition)?.is_none(){return Ok(());}
    let mut next=doc.clone();let mut state=read(doc)?;
    state.lights.entry(composition.into()).or_default().environment=environment.clone();
    crate::editor::feature(&mut next,"surface-lighting.v1");
    if let Some(e)=environment.as_ref(){
        crate::editor::feature(&mut next,"environment-lighting.v1");
        if e.reflections>0.{crate::editor::feature(&mut next,"environment-reflections.v1");}
        crate::environment::validate(&next,e)?;
    }
    next.extensions.insert(EXT.into(),serde_json::to_value(state).map_err(|e|error("INVALID_VALUE",EXT,&e.to_string()))?);
    next.validate()?;*doc=next;Ok(())
}
pub fn light(doc: &Document) -> Light {
    read(doc)
        .ok()
        .and_then(|mut s| s.lights.remove(&doc.composition().id))
        .unwrap_or_default()
}
const INSPECTION_LIGHT:&str="org.aetherflow.inspection-light";
/// Item Viewer only: this clone has hidden every authored light layer.
pub(crate) fn inspection_light_requested(doc:&Document)->bool{
    doc.extensions.get(INSPECTION_LIGHT).and_then(|v|v.as_str())==Some(doc.composition().id.as_str())
}
/// Temporary inspector lighting: change only the cloned composition light,
/// never re-author the selected object's material or graph binding.
pub fn set_inspection_light(doc:&mut Document,light:Light)->Result<()> {
    let mut state=read(doc)?;
    state.lights.insert(doc.composition().id.clone(),light);
    crate::editor::feature(doc,"surface-lighting.v1");
    doc.extensions.insert(EXT.into(),serde_json::to_value(state).map_err(|e|error("INVALID_VALUE",EXT,&e.to_string()))?);
    doc.validate()?;
    let composition=doc.composition().id.clone();
    doc.extensions.insert(INSPECTION_LIGHT.into(),serde_json::Value::String(composition));
    Ok(())
}
/// Direct photos use their own frame for albedo and coverage. Processed
/// source planes continue to composite their isolated layer as authored.
pub fn direct_photo(doc: &Document, layer: &crate::document::Layer) -> bool {
    layer.scene_3d
        && layer.matte.is_none()
        && layer.shape.is_none()
        && layer.masks.is_empty()
        && layer.effects.iter().all(|e| !e.enabled)
        && layer.source.as_ref().is_some_and(|id| {
            doc.assets.iter().any(|a| &a.id == id && a.kind == "image")
        })
        && !crate::roto::attached(doc, layer)
}

/// An explicit optical-material edit enables the same real transmission
/// and colored shadow paths for direct, shared and workflow surfaces.
pub(crate) fn enroll_transmission_features(doc:&mut Document) {
    for feature in ["transmission-material.v1","screen-refraction.v1","transparent-shadows.v1","colored-transparent-shadows.v1"] {
        crate::editor::feature(doc,feature);
    }
}
pub fn set(doc: &mut Document, layer: &str, surface: Surface, light: Light) -> Result<()> {
    let mut state = read(doc)?;
    let pbr = surface.model == Model::MetallicRoughness;
    let smooth = surface.smooth;
    let imported = surface.imported_normals;
    let mapped_data = !surface.maps.is_empty();
    let normal_mapped = surface.maps.normal.is_some()||surface.maps.workflow.contains_key("Normal");
    let recipes = !surface.maps.recipes.is_empty();
    let textured = surface.texture.is_some() || mapped_data;
    let filtered = surface.filter == crate::mesh_texture::Filter::Trilinear;
    let emission_color = surface.emission_color != [1.; 3];
    let transmission = surface.transmission > 0.;
    let mapped = !surface.mapping.is_default();
    let rotated = surface.mapping.rotation_degrees != 0.;
    let axis_address = surface.mapping.uses_axis_addressing();
    let controlled = light.controller.is_some();
    let fill = light.fill.is_some();
    let environment = light.environment.is_some();
    let reflections = light
        .environment
        .as_ref()
        .is_some_and(|e| e.reflections > 0.);
    let mut next = doc.clone();
    enroll_transport(&mut next,&surface);
    if (surface.maps.displacement_direction==DisplacementDirection::ClosedSurfaceNormal||surface.object_field.is_some_and(|f|f.displacement!=0.))
        && next.compositions.iter().flat_map(|c|&c.layers).find(|l|l.id==layer)
            .and_then(|l|l.source.as_ref()).and_then(|id|next.assets.iter().find(|a|&a.id==id))
            .and_then(|a|a.primitive.as_ref()).is_some_and(crate::closed_displacement::is_bevel){
        crate::editor::feature(&mut next,crate::closed_displacement::BEVEL_FEATURE);
    }
    if surface.maps.displacement_direction==DisplacementDirection::ClosedSurfaceNormal
        &&next.compositions.iter().flat_map(|c|&c.layers).find(|l|l.id==layer).and_then(|l|l.source.as_ref()).and_then(|id|next.assets.iter().find(|a|&a.id==id)).and_then(|a|a.primitive.as_ref()).is_some_and(crate::closed_displacement::is_stone_cap){crate::editor::feature(&mut next,crate::closed_displacement::STONE_CAP_FEATURE);}
    state.materials.insert(layer.into(), surface);
    state.lights.insert(doc.composition().id.clone(), light);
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
        enroll_transmission_features(&mut next);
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
    if rotated { crate::editor::feature(&mut next, "texture-uv-rotation.v1"); }
    if axis_address {crate::editor::feature(&mut next,"texture-axis-address.v1");}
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
/// Scoped surface-only edit reuses exactly the native validation and feature
/// enrollment while preserving the complete authored composition light table,
/// including the absence of an explicit legacy light entry.
pub(crate) fn set_surface_preserving_light(doc:&mut Document,layer:&str,surface:Surface)->Result<()> {
    let lights=read(doc)?.lights;
    let current=light(doc);
    let mut next=doc.clone();
    set(&mut next,layer,surface,current)?;
    let mut state=read(&next)?;
    state.lights=lights;
    next.extensions.insert(EXT.into(),serde_json::to_value(state).unwrap());
    validate(&next)?;
    *doc=next;
    Ok(())
}
/// Graph IDs are project-owned, unique and type checked. The native graph
/// editor supplies the binding; arbitrary references remain prohibited in
/// scoped Creative/MCP material calls.
pub(crate) fn validate_graph_height_reference(doc:&Document,reference:&str)->Result<()> {
    let fail=||error("INVALID_REFERENCE","Height","Choose a unique native graph Height or Image output");
    let book=crate::workflows::read_material_book(doc).map_err(|_|fail())?;
    let (_,_,port)=crate::workflows::resolve_image_reference(&book,reference).map_err(|_|fail())?;
    if !matches!(port.as_str(),"Height"|"Image"){return Err(fail())}
    Ok(())
}
/// Authored displacement amount limit in native layer-normalized units.
/// The same limit is used by the validator, Shader panel and actual world
/// geometry build; bevel dimensions are stored as pixel-local source units.
pub(crate) fn enroll_stone_cap_height(doc:&mut Document){
    if doc.required_features.iter().any(|f|f==crate::closed_displacement::STONE_CAP_FEATURE){return}
    let required=doc.compositions.iter().flat_map(|c|&c.layers).any(|l|{
        l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).and_then(|a|a.primitive.as_ref()).is_some_and(crate::closed_displacement::is_stone_cap)
        &&surface(doc,&l.id).is_some_and(|s|s.maps.displacement_direction==DisplacementDirection::ClosedSurfaceNormal&&s.maps.has_height_source())
    });
    if required{crate::editor::feature(doc,crate::closed_displacement::STONE_CAP_FEATURE);}
}
pub fn is_chip_height_source(item:&crate::document::ProjectItem)->bool{item.primitive.as_ref().is_some_and(crate::closed_displacement::is_stone_cap)}
pub fn closed_relief_limit(doc:&Document,layer:&crate::document::Layer)->Option<f64>{
    let item=layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id))?;
    if !crate::closed_displacement::supported_item(doc,item){return None}
    let p=item.primitive.as_ref()?;
    let t=layer.object_transform.as_ref()?;
    let scale=crate::primitives::source_scale(item);
    let lens=std::array::from_fn(|i|(scale[i]*t.scale[i]).abs());
    let unit=if crate::closed_displacement::uses_local_units(p){layer.size[0].min(layer.size[1])*0.32}else{1.};
    Some(crate::closed_displacement::amount_limit(p,lens,unit).min(100.))
}
pub fn validate(doc: &Document) -> Result<()> {
    for surface in read(doc)?.materials.values() {
        if surface.maps.workflow.values().any(|r|crate::material_instance_variation::is_reference(r)){return Err(error("INVALID_REFERENCE",EXT,"Ephemeral Material Instance references cannot be authored directly"));}
        if !surface.maps.displacement.is_finite() || surface.maps.displacement.abs() > 100. {
            return Err(error(
                "INVALID_VALUE",
                EXT,
                "Displacement amount must be finite and between -100 and 100",
            ));
        }
    }
    let shared = doc.compositions.iter().flat_map(|c| &c.layers).any(|l| l.material.is_some());
    if !doc.extensions.contains_key(EXT) && !shared { return Ok(()); }
    let state = read(doc)?;
    let shared_materials: BTreeMap<_,_> = doc.compositions.iter().flat_map(|c| &c.layers)
        .filter(|l|l.material.is_some()).filter_map(|l|authored_surface(doc,&l.id).map(|s|(l.id.clone(),s))).collect();
    // Validate both retained local geometry/material state and the effective
    // shared surface, so binding a resource cannot conceal invalid local data.
    for (id, surface) in state.materials.iter().chain(shared_materials.iter()) {
        validate_model(doc, surface)?;
        let planar=doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id).and_then(|l|l.source.as_ref()).and_then(|source|doc.assets.iter().find(|a|&a.id==source)).is_some_and(crate::primitives::is_plane);
        if planar&&(surface.mapping.triplanar()||surface.maps.displacement!=0.||surface.object_field.is_some()||surface.transmission!=0.||surface.subsurface!=0.||surface.model==Model::Holdout){
            return Err(error("UNSUPPORTED_MATERIAL",id,"Open native Plane supports UV material alpha, normal and roughness only; no closed-volume displacement, transmission, subsurface, Holdout or triplanar"));
        }
        if surface.model==Model::Holdout && !doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id).is_some_and(|l|holdout_layer_compatible(doc,l)){
            return Err(error("UNSUPPORTED_MATERIAL",id,"Geometry Holdout requires an opaque, normal-blend native 3D mesh or plain solid without masks, matte, effects, instancing or opacity animation"));
        }
        if surface.mapping.triplanar(){
            let valid=doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id)
                .filter(|l|l.scene_3d&&l.extrusion.is_none()&&l.material.as_ref().is_none_or(|id|crate::text3d::materials::get(doc,id).is_some_and(|m|m.graph.is_some())&&doc.required_features.iter().any(|f|f=="triplanar-graph.v1"))&&l.opacity==1.
                    &&l.masks.is_empty()&&l.matte.is_none()&&l.effects.iter().all(|e|!e.enabled)
                    &&l.tracks.iter().all(|t|t.property!="opacity"))
                .and_then(|l|l.source.as_ref()).and_then(|id|doc.assets.iter().find(|a|&a.id==id))
                .is_some_and(|a|a.kind=="mesh");
            if !valid{return Err(error("UNSUPPORTED_MATERIAL",id,"Triplanar requires an opaque native mesh (direct or graph-linked), no matte/masks/effects"));}
            if surface.texture.iter().chain(surface.maps.ids()).any(|id|!doc.assets.iter().any(|a|&a.id==id&&a.kind=="image")){
                return Err(error("UNSUPPORTED_MATERIAL",id,"Triplanar direct map sources require still image assets"));
            }
        }
        if surface.object_field.is_some() {
            let source=doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id)
                .filter(|l| l.scene_3d&&l.extrusion.is_none()&&l.material.is_none()
                    &&l.opacity>=1.&&l.effects.iter().all(|e|!e.enabled)
                    &&l.masks.is_empty()&&l.matte.is_none()&&l.tracks.iter().all(|t|t.property!="opacity"))
                .and_then(|l|l.source.as_ref()).and_then(|id|doc.assets.iter().find(|a|&a.id==id));
            if source.is_none_or(|s|s.kind!="mesh") {
                return Err(error("UNSUPPORTED_MATERIAL",id,"Object field requires an opaque unshared native mesh, no masks/effects"));
            }
            let field=surface.object_field.unwrap();
            if field.displacement!=0. {
                let accepted=doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id)
                    .filter(|l|l.spatial_coordinates&&l.opacity==1.&&l.modifiers.is_empty())
                    .and_then(|l|source.zip(l.object_transform.as_ref()).map(|(a,t)|(l,a,t)))
                    .is_some_and(|(l,a,t)|{
                        let unit=if a.primitive.as_ref().is_some_and(crate::closed_displacement::is_bevel){1.}else{l.size[0].min(l.size[1])*0.32};
                        let source_scale=crate::primitives::source_scale(a);
                        let lens=std::array::from_fn(|i|(source_scale[i]*t.scale[i]*unit).abs());
                        crate::closed_displacement::supported_item(doc,a)
                            &&a.primitive.as_ref().is_some_and(|p|!crate::closed_displacement::is_stone_cap(p)&&crate::closed_displacement::valid_scale(p,lens,field.displacement)
                            &&(!crate::closed_displacement::is_bevel(p)||doc.required_features.iter().any(|f|f==crate::closed_displacement::BEVEL_FEATURE)))
                    });
                if !accepted||!doc.required_features.iter().any(|v|v==crate::closed_displacement::FEATURE){
                    return Err(error("UNSUPPORTED_DISPLACEMENT",id,"Object-field displacement requires an opaque unshared native cube/sphere/cylinder or certified static convex Bevel or Rounded Bevel Profile without modifiers; scene-pixel amount bounded by shortest radius or bevel width. Actual parent/pose checked during rendering"));
                }
            }
        }
        if emission_mask(surface)&&(!emission_mask_compatible(surface)||!doc.required_features.iter().any(|f|f==EMISSION_MASK_FEATURE)){
            return Err(error("UNSUPPORTED_MATERIAL",id,"Emission Mask requires opaque PBR mesh base, native UV/triplanar mapping, no Height/Bump/displacement, transmission, subsurface or object field"));
        }
        if !surface.maps.workflow.is_empty(){
            let book=crate::workflows::read_material_book(doc).map_err(|e|error("INVALID_REFERENCE",id,&e))?;
            for (role,reference) in &surface.maps.workflow{
                let (_,_,source_port)=crate::workflows::resolve_image_reference(&book,reference).map_err(|e|error("INVALID_REFERENCE",id,&e))?;
                if !crate::workflows::image_source_role_compatible(&source_port,role){
                    return Err(error("INVALID_REFERENCE",id,"Shader map output does not match material input role"));
                }
                // Graph-linked legacy materials resolve to an explicitly scoped reference at runtime.
                // New authored references enroll the feature on write; computed legacy references remain valid.
            }
        }
        if let Some(reference)=surface.maps.workflow.get("Height") {
            if surface.maps.height.is_some() || surface.maps.recipes.contains_key("Height") {
                return Err(error("INVALID_VALUE",id,"Choose exactly one Height source: still/recipe or live graph"));
            }
            validate_graph_height_reference(doc,reference)?;
            if surface.enabled && surface.maps.displacement!=0. {
                let mesh=doc.compositions.iter().flat_map(|c|&c.layers).any(|l|&l.id==id
                    && l.scene_3d && l.extrusion.is_none()
                    && l.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|&a.id==id&&a.kind=="mesh")));
                if !mesh || !surface.enabled || surface.model!=Model::MetallicRoughness{
                    return Err(error("UNSUPPORTED_DISPLACEMENT",id,"Live Height displacement needs an enabled PBR 3D mesh"));
                }
            }
        }
        // A graph-linked triplanar Height socket keeps its authored normal
        // direction even at neutral amplitude. No relief mesh is dispatched
        // until has_height_displacement() is true. The actual opaque mapped
        // native geometry has already passed the triplanar checks above.
        // Admit only this neutral named graph case; nonzero amount retains
        // every existing closed source and scale certificate.
        let neutral_graph_height=surface.maps.displacement==0.
            &&surface.mapping.triplanar()&&surface.maps.has_height_source()
            &&surface.maps.displacement_direction==DisplacementDirection::ClosedSurfaceNormal
            &&doc.required_features.iter().any(|f|f=="triplanar-graph.v1")
            &&doc.required_features.iter().any(|f|f==crate::closed_displacement::FEATURE)
            &&doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id)
                .and_then(|l|l.material.as_ref()).and_then(|id|crate::text3d::materials::get(doc,id))
                .is_some_and(|m|m.graph.is_some());
        if !surface.maps.displacement_direction.is_default()&&!neutral_graph_height{
            // Exact new residual scope only, including the geometry-only
            // comparison after artist turns Bump off: unmodified native
            // Cube, actual UV Height and independent Normal graph role.
            // All existing opaque/topology/amount/pose guards remain below.
            let residual_uv_closed=surface.maps.displacement_direction==DisplacementDirection::ClosedSurfaceNormal
                &&!surface.mapping.triplanar()&&doc.required_features.iter().any(|f|f==crate::surface_bump::RESIDUAL_FEATURE)
                &&surface.maps.workflow.contains_key("Height")&&surface.maps.workflow.keys().all(|k|matches!(k.as_str(),"Height"|"Normal"))
                &&surface.maps.has_height_source()
                &&doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id)
                    .and_then(|l|l.source.as_ref()).and_then(|sid|doc.assets.iter().find(|a|&a.id==sid))
                    .and_then(|a|a.primitive.as_ref()).is_some_and(|p|p.kind=="cube"&&p.geometry.is_none());
            let source=doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id)
                .filter(|l|l.scene_3d && l.spatial_coordinates && l.extrusion.is_none() && (l.material.is_none()||(residual_uv_closed||surface.mapping.triplanar()&&doc.required_features.iter().any(|f|f=="triplanar-graph.v1"))&&l.material.as_ref().is_some_and(|id|crate::text3d::materials::get(doc,id).is_some_and(|m|m.graph.is_some()))))
                .and_then(|l|l.source.as_ref()).and_then(|id|doc.assets.iter().find(|a|&a.id==id));
            let closed=surface.maps.displacement_direction==DisplacementDirection::ClosedSurfaceNormal;
            let feature=if closed{crate::closed_displacement::FEATURE}else{"planar-normal-displacement.v1"};
            let valid_source=source.is_some_and(|a|a.kind=="mesh" && if closed{
                crate::closed_displacement::supported_item(doc,a)
                    &&(!a.primitive.as_ref().is_some_and(crate::closed_displacement::is_bevel)
                        ||doc.required_features.iter().any(|f|f==crate::closed_displacement::BEVEL_FEATURE))
                    &&(!a.primitive.as_ref().is_some_and(crate::closed_displacement::is_stone_cap)||doc.required_features.iter().any(|f|f==crate::closed_displacement::STONE_CAP_FEATURE))
            }else{a.primitive.is_none()&&crate::geometry::recipe(a).is_none()});
            let valid_closed_layer=!closed||doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id)
                .is_some_and(|l| l.opacity==1. && l.modifiers.is_empty() && l.masks.is_empty()
                    && l.matte.is_none() && l.effects.iter().all(|e|!e.enabled)
                    && source.zip(l.object_transform.as_ref()).is_some_and(|(a,t)|{
                        let source_scale=crate::primitives::source_scale(a);
                        let lens=std::array::from_fn(|i|(source_scale[i]*t.scale[i]).abs());
                        a.primitive.as_ref().is_some_and(|p|{
                            let unit=if crate::closed_displacement::uses_local_units(p){l.size[0].min(l.size[1])*0.32}else{1.};
                            crate::closed_displacement::valid_scale(p,lens,surface.maps.displacement*unit)
                        })
                    }));
            if !doc.required_features.iter().any(|v|v==feature)||!valid_source||!valid_closed_layer
                || !surface.maps.has_height_source()||!surface.enabled||surface.model!=Model::MetallicRoughness
                ||surface.transmission!=0.||surface.subsurface!=0.||surface.maps.workflow.keys().any(|k|k!="Height")&&!(residual_uv_closed||closed&&surface.mapping.triplanar()&&doc.required_features.iter().any(|f|f=="triplanar-graph.v1")){
                return Err(error("UNSUPPORTED_DISPLACEMENT",id,if closed{
                    "Closed normal displacement requires an opaque native cube/sphere/cylinder, certified static convex Bevel/Rounded Profile or surviving planar front cap of a certified Chip/Bevel Profile stone, complete direct or graph Height, no masks/effects/modifiers. Other graph maps require certified triplanar projection or the explicit native Cube residual-Bump UV Height/Normal tier. Use native bounded amount and scale ratio."
                }else{"Surface-normal displacement requires an enabled unshared opaque PBR imported planar mesh with height source; no primitive, live geometry or other graph maps"}));
            }
        }
        if ((surface.subsurface>0. && !doc.required_features.iter().any(|f|f==CLOSED_SUBSURFACE_FEATURE)) || (surface.maps.displacement!=0. &&
            surface.maps.displacement_direction!=DisplacementDirection::ClosedSurfaceNormal) || surface.imported_normals)
            && doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id)
                .and_then(|l|l.source.as_ref()).and_then(|id|doc.assets.iter().find(|a|&a.id==id))
                .and_then(crate::geometry::recipe).is_some(){
            return Err(error("UNSUPPORTED_MATERIAL",id,"Live Geometry does not yet support subsurface, height displacement or imported normals"));
        }
        if surface.transmission_roughness>0. && !doc.compositions.iter().flat_map(|c|&c.layers).any(|l|&l.id==id && l.scene_3d && crate::scene_render_settings::closed_dielectric(doc,l,surface)){
            return Err(error("UNSUPPORTED_MATERIAL","transmission_roughness","Rough entry requires a closed native dielectric eligible for traced refraction"));
        }
        if surface.subsurface>0. && !doc.compositions.iter().flat_map(|c|&c.layers).any(|l| &l.id==id && l.scene_3d && l.opacity>=1.
            && l.modifiers.is_empty() && l.masks.is_empty() && l.effects.iter().all(|e|!e.enabled)
            && l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).is_some_and(|a|crate::lighting::closed_subsurface_item(doc,a,crate::document::Time{num:0,den:1}))){
            return Err(error("UNSUPPORTED_MATERIAL","subsurface","Single scattering requires a certified opaque closed native shell"));
        }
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
                || surface.mapping.has_mirror())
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
            let photo_maps = surface.texture.is_none()
                && !surface.maps.has_height_source()
                && surface.mapping.is_default()
                && surface.filter == crate::mesh_texture::Filter::Bilinear
                && doc.compositions.iter().flat_map(|c| &c.layers).any(|layer| {
                    &layer.id == id && layer.scene_3d && layer.source.as_ref().is_some_and(|source| {
                        doc.assets.iter().any(|a| &a.id == source && a.kind == "image")
                    })
                });
            if !(mesh || photo_maps)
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
    // Each independently authored native geometry layer legitimately owns
    // a scalar material record even when its texture resources are shared.
    // Keep legacy non-mesh records bounded and use project/layer/payload
    // limits plus real atlas working-set admission for native surfaces.
    let native_ids:std::collections::BTreeSet<_>=doc.compositions.iter().flat_map(|c|&c.layers)
        .filter(|l|crate::modifiers::native_mesh_row(doc,l)).map(|l|l.id.as_str()).collect();
    let distinct_material_rows=state.materials.keys().chain(shared_materials.keys()
        .filter(|id|!state.materials.contains_key(*id)));
    let legacy_rows=distinct_material_rows.clone().filter(|id|!native_ids.contains(id.as_str())).count();
    if state.version != 1
        || distinct_material_rows.count() > crate::mograph3d::MAX_GROUP_INSTANCES
        || legacy_rows > 256
        || state.lights.len() > 32
        || !doc
            .required_features
            .iter()
            .any(|v| v == "surface-lighting.v1")
        || state.materials.values().chain(shared_materials.values()).any(|s| {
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
        if let Some(variation)=crate::material_instance_variation::get(doc,from){
            // Persist the master surface (never an ephemeral owner
            // reference), then copy the sparse overrides to the new owner.
            let mut authored=crate::text3d::materials::get(doc,&variation.master).ok_or_else(||error("MISSING_MATERIAL",from,"Material Instance master missing"))?.resolved(doc)?;
            authored.smooth=surface.smooth;authored.imported_normals=surface.imported_normals;
            set(doc,to,authored,light)?;
            *doc=crate::material_instance_variation::set(doc,to,Some(variation))?;
        }else{set(doc, to, surface, light)?;}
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
        let transform = crate::rigging::evaluated_transform(doc,layer,time)?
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

/// Strict admission of an untextured, opaque native geometry matte. Scalar
/// shading controls are inert; optical and texture branches are refused.
pub fn holdout_surface_compatible(s:&Surface)->bool {
    s.enabled && s.texture.is_none() && s.maps.is_empty() && s.object_field.is_none()
        && s.mapping.is_default() && s.filter.is_default() && s.emission==0.
        && s.transmission==0. && s.transmission_roughness==0. && s.subsurface==0.
}
pub fn holdout_layer_compatible(doc:&Document,l:&crate::document::Layer)->bool {
    let source=l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id));
    let mesh=source.is_some_and(|a|a.kind=="mesh");
    let solid=l.kind=="solid" && l.source.as_ref().is_none_or(|_|source.is_some_and(|a|a.kind=="solid"&&a.path_geometry.is_none()));
    l.scene_3d && (mesh||solid) && l.blend=="normal" && l.camera.is_none() && l.light.is_none()
        && l.extrusion.is_none() && l.shape.is_none() && l.path_style.is_none()
        && l.masks.is_empty() && l.matte.is_none() && l.edge_feather==0.
        && l.effects.iter().all(|e|!e.enabled) && l.opacity==1.
        && (mesh||crate::evaluate::material(doc,l).1[3]==1.)
        && l.tracks.iter().all(|t|t.property!="opacity") && !l.expressions.contains_key("opacity")
        && l.animation_nodes.is_empty() && l.modifiers.is_empty()
        && !crate::roto::attached(doc,l) && !crate::camera_solve::is_shadow_catcher(doc,&l.id)
        && !doc.compositions.iter().flat_map(|c|&c.layers).any(|owner|
            (matches!(crate::mograph::source(owner),Some(crate::mograph::Source::Mesh(id)) if id==&l.id)||owner.matte.as_ref().is_some_and(|matte|matte.layer==l.id)))
}
pub fn validate_model(doc: &Document, s: &Surface) -> Result<()> {
    crate::surface_bump::validate_model(doc,s)?;
    if s.maps.chip_cap_subdivisions.is_some_and(|n|n>4)||s.maps.chip_cap_subdivisions.is_some()&&!doc.required_features.iter().any(|f|f==crate::closed_displacement::STONE_CAP_FEATURE){return Err(error("INVALID_MATERIAL","chipCapSubdivisions","Chip front cap subdivisions must be 0–4 and require chip-stone-front-cap-height.v1"));}
    if subsurface_image_maps(s)&&(!doc.required_features.iter().any(|f|f==SUBSURFACE_IMAGE_MAPS_FEATURE)||!subsurface_maps_compatible(s)){return Err(error("UNSUPPORTED_MATERIAL","subsurface","SSS image maps require an opaque PBR dielectric and no active relief, emission or transmission"));}
    if s.model==Model::Holdout && (!holdout_surface_compatible(s)||!doc.required_features.iter().any(|v|v==HOLDOUT_FEATURE)){
        return Err(error("UNSUPPORTED_MATERIAL","holdout","Geometry Holdout requires geometry-holdout.v1, an enabled plain material and no maps, transmission, emission or subsurface"));
    }
    if s.maps.cavity_strength.is_some() && (!s.maps.valid_cavity() ||
        !s.maps.has_occlusion_source() || s.model!=Model::MetallicRoughness ||
        s.transmission!=0. || (s.subsurface!=0.&&!subsurface_maps_compatible(s)) ||
        !doc.required_features.iter().any(|f|f==CAVITY_FEATURE)){
        return Err(error("INVALID_MATERIAL","cavity","Local Cavity needs an opaque PBR surface, a single Occlusion-slot source, strength 0–1 and local-cavity-visibility.v1"));
    }
    if emission_mask(s)&&(!emission_mask_compatible(s)||!doc.required_features.iter().any(|f|f==EMISSION_MASK_FEATURE)){
        return Err(error("UNSUPPORTED_MATERIAL","emissionMask","Emission Mask requires opaque PBR base, bilinear UV/triplanar, no Height/Bump/displacement, transmission, SSS or object field"));
    }
    if s.mapping.triplanar(){
        s.mapping.validate()?;
        let graph=doc.required_features.iter().any(|f|f=="triplanar-graph.v1");
        let closed_height=s.maps.has_height_source()&&s.maps.displacement_direction==DisplacementDirection::ClosedSurfaceNormal
            &&doc.required_features.iter().any(|f|f=="triplanar-height.v1");
        if !doc.required_features.iter().any(|f|f=="triplanar-material.v1")||!s.enabled
            ||s.model!=Model::MetallicRoughness||(s.texture.is_none()&&!s.maps.workflow.contains_key("Image")&&!(scalar_triplanar_height(s)&&doc.required_features.iter().any(|f|f==SCALAR_TRIPLANAR_HEIGHT_FEATURE)))||s.object_field.is_some()
            ||(s.maps.cavity_strength.is_some()&&!doc.required_features.iter().any(|f|f==TRIPLANAR_CAVITY_FEATURE))||s.transmission!=0.||(s.subsurface!=0.&&!subsurface_maps_compatible(s))||(s.emission!=0.&&!emission_mask(s))
            ||((s.maps.normal.is_some()||s.maps.workflow.contains_key("Normal"))&&!doc.required_features.iter().any(|f|f=="triplanar-normal.v1"))
            ||((s.maps.has_height_source()||s.maps.displacement!=0.||!s.maps.displacement_direction.is_default())&&!closed_height)
            ||(!s.maps.workflow.is_empty()||!s.maps.recipes.is_empty())&&!graph||!s.filter.is_default(){
            return Err(error("UNSUPPORTED_MATERIAL","triplanar","Triplanar: verified opaque base and optional numeric graph/still maps, bilinear Clamp/Repeat; Height only certified closed outward-normal relief, oriented tangent normal; no alpha overlay, unmasked emission or transmission; SSS only on opaque nonmetal without active relief"));
        }
    }
    if let Some(field)=s.object_field {
        field.validate()?;
        if !doc.required_features.iter().any(|f|f=="object-field-material.v1")
            || !s.enabled || s.model!=Model::MetallicRoughness || s.texture.is_some()
            || !s.maps.is_empty() || s.transmission!=0. || s.subsurface!=0. || s.emission!=0.
            || !s.mapping.is_default() || !s.filter.is_default(){
            return Err(error("UNSUPPORTED_MATERIAL","objectField","Object-space field candidate requires an enabled opaque PBR material; no maps, emission, transmission or SSS"));
        }
    }
    if s.mapping.uses_axis_addressing() && !doc.required_features.iter().any(|f| f == "texture-axis-address.v1") {
        return Err(error("MISSING_FEATURE", "material", "Independent UV addressing requires texture-axis-address.v1"));
    }
    if s.mapping.rotation_degrees != 0. && !doc.required_features.iter().any(|f| f == "texture-uv-rotation.v1") {
        return Err(error("MISSING_FEATURE", "material", "UV rotation requires texture-uv-rotation.v1"));
    }
    if s.transmission_roughness!=0. && (!doc.required_features.iter().any(|f|f=="rough-entry.v1") || !valid_medium(s)){
        return Err(error("INVALID_MATERIAL","transmission_roughness","Requires rough-entry.v1 and an enabled transmissive nonmetal PBR surface with entry roughness in 0–1"));
    }
    if !valid_medium(s) || ((s.subsurface!=0. || !standard_radius(&s.scatter_radius)) && !doc.required_features.iter().any(|f|f=="subsurface.v1")){
        return Err(error("INVALID_MATERIAL","subsurface","Requires subsurface.v1, weight 0–1, RGB paths 0.1–10000 and an enabled opaque nonmetal; base color, roughness, normal, metallic and occlusion maps supported; scattering only on dielectric fraction, no transmission, active displacement or emission"));
    }
    if mapped_subsurface(s)&&!doc.required_features.iter().any(|f|f==MAPPED_SUBSURFACE_FEATURE){return Err(error("MISSING_FEATURE","subsurface","Mapped subsurface requires mapped-subsurface.v1"));}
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

#[cfg(test)]
mod planar_displacement_tests {
    use super::*;
    #[test]
    fn certified_planar_displacement_refuses_curves_reverse_and_uv_cracks() {
        let vertices=vec![[0.,0.,0.],[1.,0.,0.],[1.,1.,0.],[0.,1.,0.]];
        let mesh=(vertices.clone(),vec![[0usize,1,2],[0,2,3]]);
        let uvs=vec![Some([[0.,0.],[1.,0.],[1.,1.]]),Some([[0.,0.],[1.,1.],[0.,1.]])];
        planar_displacement_source(&mesh,&uvs).unwrap();
        let world=vertices.iter().map(|p|p.map(f64::from)).collect::<Vec<_>>();
        assert_eq!(planar_normal(&world,&mesh.1).unwrap(),[0.,0.,1.]);
        let mut curved=mesh.clone();curved.0[3][2]=0.2;assert!(planar_displacement_source(&curved,&uvs).is_err());
        let mut reverse=mesh.clone();reverse.1[1].swap(1,2);assert!(planar_displacement_source(&reverse,&uvs).is_err());
        let mut broken=uvs.clone();broken[1].as_mut().unwrap()[0][0]=0.1;assert!(planar_displacement_source(&mesh,&broken).is_err());
        broken[0]=None;assert!(planar_displacement_source(&mesh,&broken).is_err());
    }
}
