//! Scope-bounded native render settings and physical surface authoring.
//! No raw project replacement, arbitrary workflow binding or external paths.
use crate::{document::Document,error,lighting,mesh_texture,scene_render_settings as rs,text3d,Result};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};

fn present<'de,D:serde::Deserializer<'de>,T:Deserialize<'de>>(d:D)->std::result::Result<Option<T>,D::Error>{
    T::deserialize(d).map(Some)
}
fn nonempty(changed:bool,field:&str)->Result<()> {
    if changed {Ok(())} else {Err(error("INVALID_ARGUMENTS",field,"Supply at least one native setting; omit unchanged fields"))}
}
#[derive(Clone,Debug,Default,Serialize,Deserialize)]
#[serde(default,rename_all="camelCase",deny_unknown_fields)]
pub struct LensPatch {
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub radius:Option<u32>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub focus_distance:Option<u32>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub samples:Option<u32>,
}
impl LensPatch {
    pub fn apply(&self,old:&rs::Lens)->Result<rs::Lens> {
        let mut next=old.clone();
        let mut changed=false;
        if let Some(v)=&self.radius {next.radius=v.clone();changed=true;}
        if let Some(v)=&self.focus_distance {next.focus_distance=v.clone();changed=true;}
        if let Some(v)=&self.samples {next.samples=v.clone();changed=true;}
        nonempty(changed,"LensPatch")?;
        Ok(next)
    }
}
#[derive(Clone,Debug,Default,Serialize,Deserialize)]
#[serde(default,rename_all="camelCase",deny_unknown_fields)]
pub struct PassPatch {
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub bounded_scene_dispatch:Option<bool>,
    pub wavefront_diffuse_gi:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub wavefront_banded_residency:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub local_opaque_shadow_acceleration:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub lens:Option<LensPatch>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub transport_samples:Option<u32>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub diffuse_path_samples:Option<u32>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub diffuse_bounce:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub diffuse_bounce_depth:Option<u32>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub mapped_secondary:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub directional_diffuse_transport:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub diffuse_gi_denoise:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub direct_lights:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub direct_shadows:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub environment_diffuse:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub environment_reflections:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub background_transmission:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub geometry_ao:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub scene_reflections:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub reflection_samples:Option<u32>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub reflection_denoise:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub scene_refraction:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub ao_radius:Option<u32>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub ao_samples:Option<u32>,
}
impl PassPatch {
    pub fn apply(&self,old:&rs::Passes)->Result<rs::Passes> {
        let mut next=old.clone();
        let mut changed=false;
        if let Some(v)=&self.lens { next.lens=v.apply(&old.lens)?; changed=true; }
        if let Some(v)=&self.transport_samples {next.transport_samples=v.clone();changed=true;}
        if let Some(v)=self.bounded_scene_dispatch{next.bounded_scene_dispatch=v;changed=true;}
        if let Some(v)=self.wavefront_diffuse_gi{next.wavefront_diffuse_gi=v;changed=true;}
        if let Some(v)=self.wavefront_banded_residency{next.wavefront_banded_residency=v;changed=true;}
        if let Some(v)=self.local_opaque_shadow_acceleration{next.local_opaque_shadow_acceleration=v;changed=true;}
        if self.bounded_scene_dispatch==Some(false){
            if self.wavefront_diffuse_gi==Some(true)||self.wavefront_banded_residency==Some(true){
                return Err(error("INVALID_VALUE","renderSettings","Wavefront GI requires bounded scene dispatch"));
            }
            next.wavefront_diffuse_gi=false;next.wavefront_banded_residency=false;
        }
        if self.wavefront_diffuse_gi==Some(false){
            if self.wavefront_banded_residency==Some(true){return Err(error("INVALID_VALUE","renderSettings","Banded residency requires wavefront GI"));}
            next.wavefront_banded_residency=false;
        }
        if let Some(v)=self.diffuse_path_samples{next.diffuse_path_samples=v;changed=true;}
        if let Some(v)=&self.diffuse_bounce {next.diffuse_bounce=v.clone();changed=true;}
        if let Some(v)=self.mapped_secondary{next.mapped_secondary=v;changed=true;}
        if let Some(v)=self.directional_diffuse_transport{next.directional_diffuse_transport=v;changed=true;}
        if let Some(v)=self.diffuse_gi_denoise{next.diffuse_gi_denoise=v;changed=true;}
        if let Some(v)=&self.diffuse_bounce_depth {next.diffuse_bounce_depth=v.clone();changed=true;}
        if let Some(v)=&self.direct_lights {next.direct_lights=v.clone();changed=true;}
        if let Some(v)=&self.direct_shadows {next.direct_shadows=v.clone();changed=true;}
        if let Some(v)=&self.environment_diffuse {next.environment_diffuse=v.clone();changed=true;}
        if let Some(v)=&self.environment_reflections {next.environment_reflections=v.clone();changed=true;}
        if let Some(v)=&self.background_transmission {next.background_transmission=v.clone();changed=true;}
        if let Some(v)=&self.geometry_ao {next.geometry_ao=v.clone();changed=true;}
        if let Some(v)=&self.scene_reflections {next.scene_reflections=v.clone();changed=true;}
        if let Some(v)=&self.reflection_samples {next.reflection_samples=v.clone();changed=true;}
        if let Some(v)=&self.reflection_denoise {next.reflection_denoise=v.clone();changed=true;}
        if let Some(v)=&self.scene_refraction {next.scene_refraction=v.clone();changed=true;}
        if let Some(v)=&self.ao_radius {next.ao_radius=v.clone();changed=true;}
        if let Some(v)=&self.ao_samples {next.ao_samples=v.clone();changed=true;}
        nonempty(changed,"PassPatch")?;
        Ok(next)
    }
}
#[derive(Clone,Debug,Default,Serialize,Deserialize)]
#[serde(default,rename_all="camelCase",deny_unknown_fields)]
pub struct TonePatch {
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub exposure_ev:Option<f64>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub filmic:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub gamut_compression:Option<bool>,
}
impl TonePatch{
    fn apply(&self,old:crate::color_finishing::ToneMapping)->Result<crate::color_finishing::ToneMapping>{
        nonempty(self.exposure_ev.is_some()||self.filmic.is_some()||self.gamut_compression.is_some(),"TonePatch")?;
        let mut next=crate::color_finishing::ToneMapping::from_ev(self.exposure_ev.unwrap_or(old.exposure_ev()),self.filmic.unwrap_or(old.filmic))?;
        next.gamut_compression=self.gamut_compression.unwrap_or(old.gamut_compression);Ok(next)
    }
}
/// Authored image-based lighting, independent of camera visibility or direct lights.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="action",rename_all="camelCase",deny_unknown_fields)]
pub enum EnvironmentEdit {
    Set{source:String,intensity:f64,rotation:f64,reflections:f64},
    Clear,
}
impl EnvironmentEdit {
    pub fn source(&self)->Option<&str>{match self{Self::Set{source,..}=>Some(source),Self::Clear=>None}}
    pub fn apply(&self,doc:&mut Document,comp:&str)->Result<()>{
        let e=match self{Self::Set{source,intensity,rotation,reflections}=>Some(crate::environment::Environment{source:source.clone(),intensity:*intensity,rotation:*rotation,reflections:*reflections}),Self::Clear=>None};
        lighting::set_environment(doc,comp,e)
    }
}
#[derive(Clone,Debug,Default,Serialize,Deserialize)]
#[serde(default,rename_all="camelCase",deny_unknown_fields)]
pub struct RenderSettingsPatch {
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub environment:Option<EnvironmentEdit>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub engine:Option<rs::Engine>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub preview:Option<PassPatch>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub final_render:Option<PassPatch>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub tone_mapping:Option<TonePatch>,
}
impl RenderSettingsPatch {
    pub fn apply(&self,old:&rs::Settings)->Result<rs::Settings> {
        let mut next=old.clone();
        let mut changed=false;
        if let Some(v)=self.engine {next.engine=v;changed=true;}
        if let Some(v)=&self.preview {next.preview=v.apply(&old.preview)?;changed=true;}
        if let Some(v)=&self.final_render {next.final_render=v.apply(&old.final_render)?;changed=true;}
        if let Some(v)=&self.tone_mapping{next.tone_mapping=v.apply(old.tone_mapping)?;changed=true;}
        nonempty(changed||self.environment.is_some(),"RenderSettingsPatch")?;
        if !next.valid(){return Err(error("INVALID_VALUE","renderSettings","Outside existing native Render Engine ranges or sample choices"))}
        Ok(next)
    }
}
/// Include all current values even when project serialization elides defaults.
pub fn passes_inspection(p:&rs::Passes)->Value {
    json!({"lens":{"radius":p.lens.radius,"focusDistance":p.lens.focus_distance,"samples":p.lens.samples},
        "boundedSceneDispatch":p.bounded_scene_dispatch,"wavefrontDiffuseGi":p.wavefront_diffuse_gi,"wavefrontBandedResidency":p.wavefront_banded_residency,"localOpaqueShadowAcceleration":p.local_opaque_shadow_acceleration,"transportSamples":p.transport_samples,"diffusePathSamples":p.diffuse_path_samples,"diffuseBounce":p.diffuse_bounce,"diffuseBounceDepth":p.diffuse_bounce_depth,"mappedSecondary":p.mapped_secondary,"directionalDiffuseTransport":p.directional_diffuse_transport,"diffuseGiDenoise":p.diffuse_gi_denoise,
        "directLights":p.direct_lights,"directShadows":p.direct_shadows,"environmentDiffuse":p.environment_diffuse,
        "environmentReflections":p.environment_reflections,"backgroundTransmission":p.background_transmission,
        "geometryAo":p.geometry_ao,"sceneReflections":p.scene_reflections,"reflectionSamples":p.reflection_samples,
        "reflectionDenoise":p.reflection_denoise,"sceneRefraction":p.scene_refraction,"aoRadius":p.ao_radius,"aoSamples":p.ao_samples})
}
pub fn render_inspection(s:&rs::Settings)->Value {
    json!({"engine":s.engine,"preview":passes_inspection(&s.preview),"finalRender":passes_inspection(&s.final_render),
        "effectivePreview":passes_inspection(&s.engine.effective(s.preview)),"effectiveFinalRender":passes_inspection(&s.engine.effective(s.final_render)),
        "scopeNote":"Fast Raster preserves advanced authored controls but disables traced shadows, GI, AO, scene reflections/refraction, transmission, subsurface and lens depth of field.","toneMapping":{"exposureEv":s.tone_mapping.exposure_ev(),"filmic":s.tone_mapping.filmic,"gamutCompression":s.tone_mapping.gamut_compression,"scope":"SDR composition presentation and compatible SDR exports only; raw linear EXR and lighting unaffected."},
        "scope":"Authored native passes; Studio adaptive preview may cap samples independently. No viewer quality or export options changed."})
}
#[derive(Clone,Copy,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum TextRegion { All,Front,Back,Side,Bevel }
impl TextRegion {
    fn index(self)->Option<usize>{match self{Self::All=>None,Self::Front=>Some(0),Self::Back=>Some(1),Self::Side=>Some(2),Self::Bevel=>Some(3)}}
}
/// Fresh named material only. No shared-library mutation of preexisting IDs,
/// workflow graphs, displacement or arbitrary local file paths.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct MappedTextMaterial {
    pub id:String,
    pub name:String,
    pub layer:String,
    pub region:TextRegion,
    pub texture:String,
    /// Raw numeric still-image IDs in the same native region UV space.
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub normal_source:Option<String>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub roughness_source:Option<String>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub metallic_source:Option<String>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub cavity:Option<TextCavityMap>,
    pub color:[f64;3],
    pub roughness:f64,
    pub metallic:f64,
    #[serde(default)] pub mapping:mesh_texture::Mapping,
    #[serde(default)] pub filter:mesh_texture::Filter,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct TextCavityMap {pub asset_id:String,pub strength:f64}
impl MappedTextMaterial {
    // One source inventory for the native validator and the scoped host.
    pub(crate) fn source_ids(&self)->impl Iterator<Item=&String>{
        std::iter::once(&self.texture).chain(self.normal_source.iter()).chain(self.roughness_source.iter()).chain(self.metallic_source.iter()).chain(self.cavity.iter().map(|v|&v.asset_id))
    }
}
fn in_comp<'a>(doc:&'a Document,comp:&str,layer:&str)->Result<&'a crate::document::Layer>{
    doc.compositions.iter().find(|c|c.id==comp).and_then(|c|c.layers.iter().find(|l|l.id==layer))
       .ok_or_else(||error("MISSING_OBJECT","layer","Layer not in granted composition"))
}
pub fn bind_text_material(doc:&Document,comp:&str,spec:&MappedTextMaterial)->Result<Document>{
    let layer=in_comp(doc,comp,&spec.layer)?;
    if !layer.scene_3d||layer.extrusion.is_none(){return Err(error("INVALID_VALUE","layer","Choose an existing native extruded 3D text layer"))}
    if text3d::materials::get(doc,&spec.id).is_some()||spec.id==text3d::materials::DEFAULT_ID {
        return Err(error("INVALID_REFERENCE","material.id","Choose a fresh named material ID; existing shared materials remain unchanged"))
    }
    for id in spec.source_ids(){
        if !doc.assets.iter().any(|a|&a.id==id&&a.kind=="image"){
            return Err(error("MISSING_TEXTURE","material","Choose existing authorized still image assets for each material map"));
        }
    }
    if spec.cavity.as_ref().is_some_and(|v|!(0. ..=1.).contains(&v.strength)){
        return Err(error("INVALID_VALUE","material.cavity.strength","Local Cavity strength must be in 0–1"));
    }
    let value=text3d::materials::Material{name:spec.name.clone(),surface:lighting::Surface{
        model:lighting::Model::MetallicRoughness,color:spec.color,roughness:spec.roughness,metallic:spec.metallic,
        texture:Some(spec.texture.clone()),mapping:spec.mapping.clone(),filter:spec.filter,
        maps:lighting::Maps{normal:spec.normal_source.clone(),roughness:spec.roughness_source.clone(),metallic:spec.metallic_source.clone(),
            occlusion:spec.cavity.as_ref().map(|v|v.asset_id.clone()),cavity_strength:spec.cavity.as_ref().map(|v|v.strength),..Default::default()},
        ..Default::default()},graph:None};
    let next=text3d::materials::set(doc,&spec.id,Some(value))?;
    // Native region assignment preserves geometry and all other face slots.
    text3d::materials::assign(&next,std::slice::from_ref(&spec.layer),spec.region.index(),&spec.id)
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum TextureEdit {Image{asset_id:String},Clear}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",deny_unknown_fields)]
pub enum ObjectFieldEdit { Set{field:crate::object_field::Field}, Clear }
#[derive(Clone,Debug,Default,Serialize,Deserialize)]
#[serde(default,rename_all="camelCase",deny_unknown_fields)]
pub struct SurfacePatch {
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub object_field:Option<ObjectFieldEdit>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub enabled:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub model:Option<lighting::Model>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub color:Option<[f64;3]>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub roughness:Option<f64>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub metallic:Option<f64>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub specular:Option<f64>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub emission:Option<f64>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub emission_color:Option<[f64;3]>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub ior:Option<f64>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub transmission:Option<f64>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub transmission_roughness:Option<f64>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub subsurface:Option<f64>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub scatter_radius:Option<[f64;3]>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub texture:Option<TextureEdit>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub height_source:Option<TextureEdit>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub cavity_source:Option<TextureEdit>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub cavity_strength:Option<f64>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub normal_source:Option<TextureEdit>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub roughness_source:Option<TextureEdit>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub metallic_source:Option<TextureEdit>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub occlusion_source:Option<TextureEdit>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub displacement:Option<f64>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub displacement_direction:Option<lighting::DisplacementDirection>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub mapping:Option<mesh_texture::Mapping>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub filter:Option<mesh_texture::Filter>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub smooth:Option<bool>,
    #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")]
    pub imported_normals:Option<bool>,
}
impl SurfacePatch {
    pub fn apply(&self,old:&lighting::Surface)->Result<lighting::Surface> {
        let mut next=old.clone();
        let mut changed=false;
        if let Some(v)=&self.object_field {
            next.object_field=match v {ObjectFieldEdit::Set{field}=>{field.validate()?;Some(*field)},ObjectFieldEdit::Clear=>None};changed=true;
        }
        if let Some(v)=&self.enabled {next.enabled=v.clone();changed=true;}
        if let Some(v)=&self.model {next.model=v.clone();changed=true;}
        if let Some(v)=&self.color {next.color=v.clone();changed=true;}
        if let Some(v)=&self.roughness {next.roughness=v.clone();changed=true;}
        if let Some(v)=&self.metallic {next.metallic=v.clone();changed=true;}
        if let Some(v)=&self.specular {next.specular=v.clone();changed=true;}
        if let Some(v)=&self.emission {next.emission=v.clone();changed=true;}
        if let Some(v)=&self.emission_color {next.emission_color=v.clone();changed=true;}
        if let Some(v)=&self.ior {next.ior=v.clone();changed=true;}
        if let Some(v)=&self.transmission {next.transmission=v.clone();changed=true;}
        if let Some(v)=&self.transmission_roughness {next.transmission_roughness=v.clone();changed=true;}
        if let Some(v)=&self.subsurface {next.subsurface=v.clone();changed=true;}
        if let Some(v)=&self.scatter_radius {next.scatter_radius=v.clone();changed=true;}
        if let Some(v)=&self.texture {next.texture=match v {TextureEdit::Image{asset_id}=>Some(asset_id.clone()),TextureEdit::Clear=>None};changed=true;}
        if let Some(v)=&self.normal_source{
            next.maps.workflow.remove("Normal");next.maps.recipes.remove("Normal");
            next.maps.normal=match v{TextureEdit::Image{asset_id}=>Some(asset_id.clone()),TextureEdit::Clear=>None};changed=true;
        }
        if self.occlusion_source.is_some()&&next.maps.cavity_strength.is_some(){return Err(error("INVALID_VALUE","occlusionSource","Clear Local Cavity explicitly before replacing the shared Occlusion slot"));}
        for (port,binding,target) in [("Roughness",&self.roughness_source,&mut next.maps.roughness),
            ("Metallic",&self.metallic_source,&mut next.maps.metallic),("Occlusion",&self.occlusion_source,&mut next.maps.occlusion)]{
            if let Some(v)=binding{
                next.maps.recipes.remove(port);
                *target=match v{TextureEdit::Image{asset_id}=>Some(asset_id.clone()),TextureEdit::Clear=>None};
                changed=true;
            }
        }
        if let Some(v)=&self.height_source {
            // A fresh raw still binding must not retain the old image's
            // inferred height recipe. Clearing also disables displacement.
            next.maps.recipes.remove("Height");
            next.maps.height=match v {TextureEdit::Image{asset_id}=>Some(asset_id.clone()),TextureEdit::Clear=>{next.maps.displacement=0.;next.maps.displacement_direction=lighting::DisplacementDirection::WorldZ;None}};
            changed=true;
        }
        if let Some(v)=&self.cavity_source {
            if next.maps.cavity_strength.is_none() && next.maps.has_occlusion_source(){
                return Err(error("INVALID_VALUE","cavitySource","Local Cavity and baked AO share one slot. Clear or explicitly convert the old map in the artist material controls first"));
            }
            next.maps.recipes.remove("Occlusion");
            next.maps.workflow.remove("Occlusion");
            match v{
                TextureEdit::Image{asset_id}=>{next.maps.occlusion=Some(asset_id.clone());next.maps.cavity_strength=Some(next.maps.cavity_strength.unwrap_or(1.));},
                TextureEdit::Clear=>{next.maps.occlusion=None;next.maps.cavity_strength=None;},
            }
            changed=true;
        }
        if let Some(v)=self.cavity_strength {
            if next.maps.cavity_strength.is_none()||!(0. ..=1.).contains(&v){
                return Err(error("INVALID_VALUE","cavityStrength","Bind a Local Cavity image before editing strength 0–1"));
            }
            next.maps.cavity_strength=Some(v);changed=true;
        }
        if let Some(v)=self.displacement {next.maps.displacement=v;changed=true;}
        if let Some(v)=self.displacement_direction {next.maps.displacement_direction=v;changed=true;}
        if self.height_source.is_some()||self.displacement.is_some()||self.displacement_direction.is_some(){
            if !(-100. ..=100.).contains(&next.maps.displacement) ||
                (next.maps.displacement!=0. && (next.maps.height.is_none()||!next.enabled||next.model!=lighting::Model::MetallicRoughness)){
                return Err(error("INVALID_VALUE","displacement","Native displacement requires an enabled PBR mesh, a still height source and amount -100..100"));
            }
        }
        if let Some(v)=&self.mapping {next.mapping=v.clone();changed=true;}
        if let Some(v)=&self.filter {next.filter=v.clone();changed=true;}
        if let Some(v)=&self.smooth {next.smooth=v.clone();changed=true;}
        if let Some(v)=&self.imported_normals {next.imported_normals=v.clone();changed=true;}
        nonempty(changed,"SurfacePatch")?;
        Ok(next)
    }
}
pub fn direct_mesh_surface(doc:&Document,comp:&str,layer:&str)->Result<lighting::Surface>{
    let l=in_comp(doc,comp,layer)?;
    if !l.scene_3d||l.extrusion.is_some()||l.material.is_some()||!l.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|a.id==*id&&a.kind=="mesh")){
        return Err(error("INVALID_VALUE","layer","Choose an unshared native 3D mesh instance; use the scoped named text material operation for extruded text"))
    }
    let surface=lighting::authored_surface(doc,layer).unwrap_or_else(||lighting::Surface{color:crate::evaluate::source_material(doc,l).1[..3].try_into().unwrap_or([1.;3]),..Default::default()});
    if !surface.maps.workflow.is_empty(){return Err(error("UNSUPPORTED_PROPERTY","surface","Live material graph bindings require a separate authorization contract"))}
    Ok(surface)
}
fn isolated_private_height(doc:&Document,layer:&str)->bool{
    let Some(info)=super::procedural_height::inspect(doc,layer)else{return false};
    let Ok(book)=crate::workflows::read(doc)else{return false};
    let Some(w)=book.workflows.iter().find(|w|info["workflowId"].as_str()==Some(w.id.as_str()))else{return false};
    let Some(effect)=w.nodes.iter().find(|n|info["nodeId"].as_str()==Some(n.id.as_str()))else{return false};
    let Some(output)=w.nodes.iter().find(|n|n.kind=="image_output")else{return false};
    w.nodes.len()==2&&effect.kind=="effect"&&effect.inputs.iter().all(Option::is_none)
        &&output.inputs.len()==1&&output.inputs[0].as_ref().is_some_and(|l|l.node==effect.id&&l.port=="Image")
        &&w.nodes.iter().all(|n|n.item.is_none()&&n.object_layer.is_none()&&n.timeline_inputs.is_empty())
}
pub(crate) fn cavity_target_surface(doc:&Document,comp:&str,layer:&str,patch:&SurfacePatch)->Result<lighting::Surface>{
    if let Ok(s)=direct_mesh_surface(doc,comp,layer){return Ok(s)}
    let fields=serde_json::to_value(patch).map_err(|_|error("INVALID_VALUE","cavity","Invalid surface patch"))?;
    let only_cavity=fields.as_object().is_some_and(|m|!m.is_empty()&&m.keys().all(|k|k=="cavitySource"||k=="cavityStrength"));
    if only_cavity&&isolated_private_height(doc,layer){
        return super::procedural_height::target_surface(doc,comp,layer);
    }
    direct_mesh_surface(doc,comp,layer)
}
pub fn set_mesh_surface(doc:&Document,comp:&str,layer:&str,patch:&SurfacePatch)->Result<Document>{
    let old=cavity_target_surface(doc,comp,layer,patch)?;
    let value=patch.apply(&old)?;
    let mut next=doc.clone();
    let selection=next.active_composition.clone();
    next.active_composition=Some(comp.into());
    lighting::set_surface_preserving_light(&mut next,layer,value)?;
    next.active_composition=selection;
    next.validate()?;
    Ok(next)
}

fn obj(properties:Value,required:&[&str])->Value{
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}
fn patch_schema(properties:Value)->Value{
    let mut s=obj(properties,&[]);s["minProperties"]=json!(1);s
}
fn bounded_number(min:f64,max:f64)->Value{json!({"type":"number","minimum":min,"maximum":max})}
fn pair(min:f64,max:f64)->Value{json!({"type":"array","minItems":2,"maxItems":2,"items":bounded_number(min,max)})}
fn triple(min:f64,max:f64)->Value{json!({"type":"array","minItems":3,"maxItems":3,"items":bounded_number(min,max)})}
fn bool_schema()->Value{json!({"type":"boolean"})}
fn id_schema()->Value{json!({"type":"string","minLength":1,"maxLength":128})}
fn mapping_schema()->Value{
    let address=json!({"enum":["clamp","repeat","mirror","transparent"]});
    obj(json!({"projection":{"enum":["uv","triplanar"],"description":"Native source-local three-plane projection for admitted direct opaque still materials; default UV."},"address":address,"axisAddress":{"type":"array","minItems":2,"maxItems":2,"items":address},
        "scale":pair(-64.,64.),"offset":pair(-1024.,1024.),"rotationDegrees":bounded_number(-3600.,3600.)}),&["address","scale","offset"])
}
fn lens_schema()->Value{patch_schema(json!({"radius":{"type":"integer","minimum":0,"maximum":512,"description":"World-unit aperture radius; 0 pinhole"},
    "focusDistance":{"type":"integer","minimum":1,"maximum":1000000,"description":"World distance along active camera axis"},
    "samples":{"enum":[2,4,8,16]}}))}
fn pass_schema()->Value{
    patch_schema(json!({"lens":lens_schema(),"transportSamples":{"enum":[1,4,9,16],"description":"Area, subsurface, rough entry and fallback diffuse GI transport samples"},"boundedSceneDispatch":{"type":"boolean","description":"Opt-in bounded resident GPU submissions; complete exact frame and GI guides, no spatial or lighting approximation."},"wavefrontDiffuseGi":{"type":"boolean","description":"Opt-in queued GI; bounded dispatch, same rays."},"wavefrontBandedResidency":{"type":"boolean","description":"Opt-in row-ring GI memory; requires wavefront GI."},"localOpaqueShadowAcceleration":{"type":"boolean","description":"Opt-in exact direct opaque shadows only."},"diffusePathSamples":{"enum":[0,1,2,4,8,16,32,64,128],"description":"Independent nested diffuse GI path count; 0 inherits the old transport sample count and spiral. Does not increase area/SSS samples."},
       "diffuseGiDenoise":{"type":"boolean","description":"Opt-in diffuse GI-only symmetric energy-preserving guide reconstruction, not full RGB. Cannot share an active pass with reflection denoise."},"directionalDiffuseTransport":{"type":"boolean","description":"Opt-in directional diffuse BSDF Fresnel per sampled path, with geometrically admissible deeper rays. Requires diffuse GI; independently for Preview/Final."},"mappedSecondary":{"type":"boolean","description":"Opt-in actual known-opaque UV mapped PBR secondary shading and mapped text casters. Supports real still base/normal/numeric roughness/metallic/local cavity and consumed Height; unsupported alpha/live graph base maps remain outside tier. Independently for Preview/Final."},"diffuseBounce":bool_schema(),"diffuseBounceDepth":{"type":"integer","minimum":1,"maximum":3},
       "directLights":bool_schema(),"directShadows":bool_schema(),"environmentDiffuse":bool_schema(),
       "environmentReflections":bool_schema(),"backgroundTransmission":bool_schema(),"geometryAo":bool_schema(),
       "sceneReflections":bool_schema(),"reflectionSamples":{"enum":[4,8,16,32,64,128,256]},
       "reflectionDenoise":bool_schema(),"sceneRefraction":bool_schema(),"aoRadius":{"type":"integer","minimum":1,"maximum":5000},
       "aoSamples":{"enum":[4,8,16,32]}}))
}
pub(crate) fn render_patch_schema()->Value{patch_schema(json!({"engine":{"enum":["advanced3d","fastRaster"],"description":"Non-destructive composition engine; Fast Raster uses native GPU compositing and direct-lit raster geometry without traced transport/optics. Inactive authored values retained."},"environment":{"oneOf":[obj(json!({"action":{"const":"set"},"source":id_schema(),"intensity":bounded_number(0.,100.),"rotation":bounded_number(-36000.,36000.),"reflections":bounded_number(0.,100.)}),&["action","source","intensity","rotation","reflections"]),obj(json!({"action":{"const":"clear"}}),&["action"])],"description":"Set exact approved still-image asset as native image-based light (latitude/longitude; scene-linear EXR supported), or clear. Preview/Final diffuse and reflection switches are independent. Does not display a sky background."},"preview":pass_schema(),"finalRender":pass_schema(),"toneMapping":patch_schema(json!({"exposureEv":bounded_number(-10.,10.),"filmic":{"type":"boolean","description":"Opt-in neutral SDR highlight shoulder, not ICC or HDR mastering. Applies to composition Viewer and SDR exports; EXR stays raw."},"gamutCompression":{"type":"boolean","description":"Opt-in target-gamut SDR fit: retain linear luminance and chromatic direction when representable. No change to in-gamut color or raw EXR/HDR."}}))}))}
pub(crate) fn mapped_text_schema()->Value {
    obj(json!({"id":id_schema(),"name":{"type":"string","minLength":1,"maxLength":256},
        "layer":id_schema(),"region":{"enum":["all","front","back","side","bevel"]},
        "texture":id_schema(),"color":triple(0.,1.),"roughness":bounded_number(0.,1.),"metallic":bounded_number(0.,1.),
        "normalSource":{"type":"string","minLength":1,"maxLength":128,"description":"Authorized raw numeric tangent normal image asset ID. Uses native text region UVs; Clamp or Repeat addressing."},
        "roughnessSource":{"type":"string","minLength":1,"maxLength":128,"description":"Authorized raw numeric roughness image asset ID, same region UV space."},
        "metallicSource":{"type":"string","minLength":1,"maxLength":128,"description":"Authorized raw numeric metallic image asset ID, same region UV space."},
        "cavity":obj(json!({"assetId":id_schema(),"strength":bounded_number(0.,1.)}),&["assetId","strength"]),
        "mapping":mapping_schema(),"filter":{"enum":["bilinear","trilinear"]}}),
        &["id","name","layer","region","texture","color","roughness","metallic"])
}
pub(crate) fn surface_patch_schema()->Value{
    patch_schema(json!({"enabled":bool_schema(),"model":{"enum":["conventional","metallicRoughness","holdout"]},"color":triple(0.,1.),
       "roughness":bounded_number(0.,1.),"metallic":bounded_number(0.,1.),"specular":bounded_number(0.,1.),
       "objectField":{"oneOf":[obj(json!({"kind":{"const":"set"},"field":obj(json!({"seed":{"type":"integer","minimum":0,"maximum":65534},"frequency":bounded_number(0.125,64.),"colorContrast":bounded_number(0.,1.),"roughnessContrast":bounded_number(0.,1.),"bump":bounded_number(-20.,20.),"displacement":bounded_number(-100.,100.)}),&["seed","frequency","colorContrast","roughnessContrast","bump"])}),&["kind","field"]),obj(json!({"kind":{"const":"clear"}}),&["kind"])],"description":"Native analytic object-space field on supported static unshared opaque PBR mesh. Color/roughness/bump plus optional true closed primitive or certified static convex Bevel or Rounded Bevel Profile displacement in world scene pixels; unsupported geometry is rejected."},
       "emission":bounded_number(0.,100.),"emissionColor":triple(0.,100.),"ior":bounded_number(1.,3.),
       "transmission":bounded_number(0.,1.),"transmissionRoughness":bounded_number(0.,1.),"subsurface":bounded_number(0.,1.),
       "scatterRadius":triple(0.1,10000.),"texture":{"oneOf":[obj(json!({"kind":{"const":"image"},"assetId":id_schema()}),&["kind","assetId"]),obj(json!({"kind":{"const":"clear"}}),&["kind"])]},
       "normalSource":{"oneOf":[obj(json!({"kind":{"const":"image"},"assetId":id_schema()}),&["kind","assetId"]),obj(json!({"kind":{"const":"clear"}}),&["kind"])],"description":"Authorized numeric tangent normal image or explicit clear; triplanar samples signed source planes."},
       "roughnessSource":{"oneOf":[obj(json!({"kind":{"const":"image"},"assetId":id_schema()}),&["kind","assetId"]),obj(json!({"kind":{"const":"clear"}}),&["kind"])],"description":"Authorized existing numeric still roughness map or explicit clear."},
       "metallicSource":{"oneOf":[obj(json!({"kind":{"const":"image"},"assetId":id_schema()}),&["kind","assetId"]),obj(json!({"kind":{"const":"clear"}}),&["kind"])],"description":"Authorized existing numeric still metallic map or explicit clear."},
       "occlusionSource":{"oneOf":[obj(json!({"kind":{"const":"image"},"assetId":id_schema()}),&["kind","assetId"]),obj(json!({"kind":{"const":"clear"}}),&["kind"])],"description":"Authorized existing numeric still occlusion map or explicit clear."},
       "heightSource":{"oneOf":[obj(json!({"kind":{"const":"image"},"assetId":id_schema()}),&["kind","assetId"]),obj(json!({"kind":{"const":"clear"}}),&["kind"])],"description":"Authorized existing still image as raw height source; clear also resets displacement to zero. Triplanar requires atomic closedSurfaceNormal direction and certified native closed geometry; actual welded projected samples."},
       "cavitySource":{"oneOf":[obj(json!({"kind":{"const":"image"},"assetId":id_schema()}),&["kind","assetId"]),obj(json!({"kind":{"const":"clear"}}),&["kind"])],"description":"Explicit raw numeric red-channel Local Cavity binding, mutually exclusive with pre-existing baked AO; clear removes cavity source. White open, black recessed, no geometry/shadow alteration."},
       "cavityStrength":{"type":"number","minimum":0,"maximum":1,"description":"Local cavity visibility strength, default 1 on first bind. Only affects ambient/environment diffuse, not direct light. Conservative strongest visibility with broad geometric AO."},
       "displacementDirection":{"enum":["worldZ","surfaceNormal","closedSurfaceNormal"],"description":"Default worldZ. surfaceNormal: certified planar imported mesh with continuous UVs, <=4096 faces. closedSurfaceNormal: opaque unshared native cube/sphere/cylinder or certified static convex straight 4–8 corner Bevel or Rounded Bevel Profile, or actual planar front cap of certified convex Chip/Bevel Profile stone. Chip cap pins all side and rim, actual support depth and optional material chip_cap_subdivisions govern refinement. Hard bevel edges pinned/tapered; rounded smooth joins share one welded vertex and continuous normals. Closed finite orthogonal transform. Cube aspect <=1000, amount <=80% shortest radius; curved aspect <=4 and amount <=20% shortest radius; Hard Bevel transform ratio <=2 and amount <=80% of world bevel width divided by layer unit. Rounded Bevel ratio <=2, total amount <=40% of conservative transformed minimum curvature radius divided by layer unit. Direct or authorized native Height graph only; no arbitrary imported closed, other modeled recipe, text or modified source."},
       "displacement":{"type":"number","minimum":-100,"maximum":100,"description":"Native bounded height displacement amount. Legacy world Z uses existing authored scale. SurfaceNormal and closedSurfaceNormal use distance along certified transformed surface normals, normalized by layer unit; closed mode additionally enforces the shortest-radius or certified bevel width/rounded curvature relief limit."},
       "mapping":mapping_schema(),"filter":{"enum":["bilinear","trilinear"]},"smooth":bool_schema(),"importedNormals":bool_schema()}))
}
/// Authored direct surface state includes defaults with no inferred shader graph.
pub fn mesh_surface_inspection(doc:&Document,comp:&str,layer:&str)->Option<Value>{
    let s=direct_mesh_surface(doc,comp,layer).ok().or_else(||{
        if !isolated_private_height(doc,layer){return None;}
        super::procedural_height::target_surface(doc,comp,layer).ok()
    })?;
    Some(json!({"enabled":s.enabled,"model":s.model,"color":s.color,"roughness":s.roughness,"metallic":s.metallic,
        "specular":s.specular,"emission":s.emission,"emissionColor":s.emission_color,"ior":s.ior,
        "transmission":s.transmission,"transmissionRoughness":s.transmission_roughness,"subsurface":s.subsurface,
        "objectField":s.object_field,"scatterRadius":s.scatter_radius,"texture":s.texture,"heightSource":s.maps.height,"normalSource":s.maps.normal,"roughnessSource":s.maps.roughness,"metallicSource":s.maps.metallic,"occlusionSource":if s.maps.cavity_strength.is_none(){s.maps.occlusion.clone()}else{None},"cavitySource":if s.maps.cavity_strength.is_some(){s.maps.occlusion.clone()}else{None},"cavityStrength":s.maps.cavity_strength,"bakedOcclusionSource":if s.maps.cavity_strength.is_none(){s.maps.occlusion.clone()}else{None},"displacement":s.maps.displacement,"displacementDirection":s.maps.displacement_direction,"mapping":s.mapping,"filter":s.filter,
        "smooth":s.smooth,"importedNormals":s.imported_normals,"retainedDataMapIds":s.maps.ids().collect::<Vec<_>>(),
        "scope":"Direct unshared native mesh; static existing data map bindings preserved, no graph edits"}))
}
pub fn text_region_inspection(doc:&Document,layer:&crate::document::Layer)->Option<Value>{
    let extrusion=layer.extrusion.as_ref()?;
    Some(json!(["front","back","side","bevel"].into_iter().zip(&extrusion.materials).map(|(region,id)|{
        let m=id.as_ref().and_then(|id|text3d::materials::get(doc,id));
        // Report existing material bindings, not rendered image bytes or
        // private file paths; graph-linked material is read-only.
        json!({"region":region,"materialId":id,"name":m.as_ref().map(|m|&m.name),
            "graphBound":m.as_ref().is_some_and(|m|m.graph.is_some()),
            "surface":m.as_ref().filter(|m|m.graph.is_none()).map(|m|&m.surface)})
    }).collect::<Vec<_>>()))
}
