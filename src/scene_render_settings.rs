//! Per-composition controls for real, currently implemented renderer passes.
use crate::document::Document;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Lens {
    pub radius:u32,
    pub focus_distance:u32,
    pub samples:u32,
}
impl Default for Lens {
    fn default()->Self{ Self{radius:0,focus_distance:1000,samples:4} }
}
impl Lens {
    fn is_default(&self)->bool{*self==Self::default()}
    fn valid(self)->bool{self.radius<=512 && (1..=1000000).contains(&self.focus_distance) && [2,4,8,16].contains(&self.samples)}
}
/// Finite-aperture parameters owned by one explicit camera. Absence retains
/// the composition's original independently authored preview/final lens.
pub const CAMERA_DOF_FEATURE:&str="camera-depth-of-field.v1";
pub const HARDWARE_DOF_FEATURE:&str="hardware-depth-dof.v1";
/// The conservative physical path remains the legacy/default. Hardware
/// depth blur is a deliberate screen-depth approximation, including Final
/// only when explicitly selected on a camera.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum DepthOfFieldMethod{#[default] PhysicalAperture,HardwareDepthBlur}
impl DepthOfFieldMethod{
    pub fn is_default(&self)->bool{*self==Self::PhysicalAperture}
    pub fn label(self)->&'static str{match self{Self::PhysicalAperture=>"Physical Aperture",Self::HardwareDepthBlur=>"Hardware Depth Blur"}}
    pub fn capability(self)->Capability{match self{Self::PhysicalAperture=>Capability::Lens,Self::HardwareDepthBlur=>Capability::HardwareDepthBlur}}
}

pub const CAMERA_DOF_PROPERTIES:[&str;2]=["cameraApertureRadius","cameraFocusDistance"];
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct CameraDepthOfField {
    #[serde(default,skip_serializing_if="DepthOfFieldMethod::is_default")]
    pub method:DepthOfFieldMethod,
    pub enabled:bool,
    pub aperture_radius:f64,
    pub focus_distance:f64,
}
impl Default for CameraDepthOfField {
    fn default()->Self{Self{method:DepthOfFieldMethod::PhysicalAperture,enabled:false,aperture_radius:12.,focus_distance:1000.}}
}
impl CameraDepthOfField {
    pub fn from_legacy(lens:Lens)->Self{
        Self{method:DepthOfFieldMethod::PhysicalAperture,enabled:lens.radius>0,aperture_radius:if lens.radius>0{lens.radius as f64}else{12.},focus_distance:lens.focus_distance as f64}
    }
    pub fn valid(self)->bool{
        (0. ..=512.).contains(&self.aperture_radius)&&(1. ..=1000000.).contains(&self.focus_distance)
    }
    pub fn base(&self,property:&str)->Option<f64>{match property{
        "cameraApertureRadius"=>Some(self.aperture_radius),"cameraFocusDistance"=>Some(self.focus_distance),_=>None
    }}
    pub fn set(&mut self,property:&str,value:f64)->bool{match property{
        "cameraApertureRadius"=>self.aperture_radius=value,"cameraFocusDistance"=>self.focus_distance=value,_=>return false
    }true}
}
pub fn camera_dof_bounds(property:&str)->Option<std::ops::RangeInclusive<f64>>{match property{
    "cameraApertureRadius"=>Some(0. ..=512.),"cameraFocusDistance"=>Some(1. ..=1000000.),_=>None
}}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct EvaluatedLens{pub radius:f64,pub focus_distance:f64,pub samples:u32,pub method:DepthOfFieldMethod}
impl From<Lens> for EvaluatedLens{
    fn from(l:Lens)->Self{Self{radius:l.radius as f64,focus_distance:l.focus_distance as f64,samples:l.samples,method:DepthOfFieldMethod::PhysicalAperture}}
}
/// Match the renderer's visible and timed camera selection exactly. No
/// camera or absent explicit owner keeps legacy per-pass optics unchanged.
pub fn active_camera(doc:&Document,time:crate::document::Time)->Option<&crate::document::Layer>{
    doc.composition().layers.iter().find(|l|l.camera.is_some()&&crate::evaluate::layer_active(l,time))
}
pub fn effective_lens(doc:&Document,time:crate::document::Time)->crate::Result<EvaluatedLens>{
    let legacy=effective(doc).lens;
    if layout_active(doc)||hardware_active(doc){return Ok(Lens::default().into());}
    let settings=doc.composition().render_engine;
    let Some(layer)=active_camera(doc,time)else{return Ok(legacy.into())};
    let Some(authored)=layer.camera.as_ref().and_then(|c|c.depth_of_field)else{return Ok(legacy.into())};
    let samples=if preview_detail_active(){settings.preview.lens.samples}else{settings.final_render.lens.samples};
    if !authored.enabled || !settings.engine.supports(authored.method.capability()){
        return Ok(EvaluatedLens{radius:0.,focus_distance:authored.focus_distance,samples,method:authored.method});
    }
    let read=|property:&str|->crate::Result<f64>{
        let value=crate::evaluate::value(layer,property,time)?.as_f64().ok_or_else(||crate::error("INVALID_VALUE",property,"Camera optics must be scalar"))?;
        if !camera_dof_bounds(property).unwrap().contains(&value){return Err(crate::error("INVALID_VALUE",property,"Camera optics exceed supported range"));}
        Ok(value)
    };
    Ok(EvaluatedLens{radius:read(CAMERA_DOF_PROPERTIES[0])?,focus_distance:read(CAMERA_DOF_PROPERTIES[1])?,samples,method:authored.method})
}
/// Scope-bounded native editor/MCP command. Preserve enable, radius, focus,
/// both per-pass sample budgets, animation tracks, and every other camera.
pub fn set_camera_dof_method(doc:&mut Document,composition:&str,layer:&str,method:DepthOfFieldMethod)->crate::Result<()>{
    let c=doc.compositions.iter_mut().find(|c|c.id==composition).ok_or_else(||crate::error("MISSING_OBJECT","composition","Composition missing"))?;
    let legacy=c.render_engine.final_render.lens;
    let camera=c.layers.iter_mut().find(|l|l.id==layer).and_then(|l|l.camera.as_mut()).ok_or_else(||crate::error("INVALID_PROPERTY","cameraDepthOfField","Choose an existing native camera in the scoped composition"))?;
    let mut lens=camera.depth_of_field.unwrap_or_else(||CameraDepthOfField::from_legacy(legacy));
    lens.method=method;camera.depth_of_field=Some(lens);
    crate::editor::feature(doc,CAMERA_DOF_FEATURE);
    if method==DepthOfFieldMethod::HardwareDepthBlur{crate::editor::feature(doc,HARDWARE_DOF_FEATURE);}
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Passes {
    /// Bounded native resident 3D GPU submission scheduling.
    /// Preserves exact authored samples, lighting and output.
    #[serde(default,skip_serializing_if="is_off")]
    pub bounded_scene_dispatch:bool,
    /// Experimental native wavefront directional GI, same authored path counts.
    #[serde(default,skip_serializing_if="is_off")]
    pub wavefront_diffuse_gi:bool,
    /// Experimental full-neighborhood row-ring storage, same native output and rays.
    #[serde(default,skip_serializing_if="is_off")]
    pub wavefront_banded_residency:bool,
    /// Experimental exact object-local Boolean direct opaque shadow acceleration.
    #[serde(default,skip_serializing_if="is_off")]
    pub local_opaque_shadow_acceleration:bool,
    /// Zero preserves the transport-sample fallback and legacy spiral.
    /// Nonzero selects independent nested low-discrepancy diffuse GI paths.
    #[serde(default,skip_serializing_if="is_zero")]
    pub diffuse_path_samples:u32,
    /// Energy-preserving guide-aware reconstruction of only the diffuse-GI residual.
    #[serde(default,skip_serializing_if="is_off")]
    pub diffuse_gi_denoise:bool,
    /// Direction-dependent diffuse BSDF and physically valid continuation hemisphere.
    #[serde(default,skip_serializing_if="is_off")]
    pub directional_diffuse_transport:bool,
    /// Explicit certified opaque UV-mapped secondary materials and casters.
    #[serde(default,skip_serializing_if="is_off")]
    pub mapped_secondary:bool,
    #[serde(default,skip_serializing_if="Lens::is_default")]
    pub lens:Lens,
    #[serde(default="transport_default",skip_serializing_if="transport_is_default")]
    pub transport_samples: u32,
    #[serde(default,skip_serializing_if="is_off")]
    pub diffuse_bounce:bool,
    /// Diffuse events per path. Separate from transport sample count.
    #[serde(default="default_depth",skip_serializing_if="is_single_bounce")]
    pub diffuse_bounce_depth:u32,
    pub direct_lights: bool,
    pub direct_shadows: bool,
    pub environment_diffuse: bool,
    pub environment_reflections: bool,
    pub background_transmission: bool,
    #[serde(default)]
    pub geometry_ao: bool,
    #[serde(default)]
    pub scene_reflections: bool,
    #[serde(default = "reflection_samples_default")]
    pub reflection_samples: u32,
    #[serde(default)]
    pub reflection_denoise: bool,
    #[serde(default)]
    pub scene_refraction: bool,
    #[serde(default = "ao_radius_default")]
    pub ao_radius: u32,
    #[serde(default = "ao_samples_default")]
    pub ao_samples: u32,
}
pub const WAVEFRONT_DIFFUSE_GI_FEATURE:&str="wavefront-diffuse-gi.v1";
pub const WAVEFRONT_BANDED_RESIDENCY_FEATURE:&str="wavefront-banded-residency.v1";
pub const LOCAL_OPAQUE_SHADOW_FEATURE:&str="local-opaque-shadow-acceleration.v1";
pub const BOUNDED_SCENE_DISPATCH_FEATURE:&str="bounded-scene-dispatch.v1";
pub const DIFFUSE_PATH_SAMPLES_FEATURE:&str="diffuse-path-samples.v1";
pub const DIFFUSE_GI_DENOISE_FEATURE:&str="diffuse-gi-denoise.v1";
pub const DIRECTIONAL_DIFFUSE_FEATURE:&str="directional-diffuse-transport.v1";
pub const MAPPED_SECONDARY_FEATURE:&str="mapped-secondary-materials.v1";
fn default_depth()->u32 {1}
fn is_single_bounce(d:&u32)->bool {*d==1}
fn is_off(value:&bool)->bool{!*value}
fn is_zero(value:&u32)->bool{*value==0}
fn transport_default()->u32 {4}
fn transport_is_default(n:&u32)->bool {*n==transport_default()}
fn ao_radius_default()->u32 {80}
fn ao_samples_default()->u32 {8}
fn reflection_samples_default()->u32 {8}
impl Default for Passes {
    fn default() -> Self {
        Self { bounded_scene_dispatch:false,wavefront_diffuse_gi:false,wavefront_banded_residency:false,local_opaque_shadow_acceleration:false,diffuse_path_samples:0,diffuse_gi_denoise:false,directional_diffuse_transport:false,mapped_secondary:false,lens:Lens::default(), diffuse_bounce:false, diffuse_bounce_depth:default_depth(), transport_samples:transport_default(), direct_lights: true, direct_shadows: true, environment_diffuse: true,
            environment_reflections: true, background_transmission: true, geometry_ao:false, scene_reflections:false, reflection_samples:reflection_samples_default(), reflection_denoise:false, scene_refraction:false, ao_radius:ao_radius_default(), ao_samples:ao_samples_default() }
    }
}
/// Authored renderer choice. Absence is byte-compatible with existing projects.
pub const ENGINE_FEATURE:&str="composition-render-engine.v1";
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Engine {
    #[default] Advanced3d,
    FastRaster,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Capability {
    VectorCompositing, RasterGeometry, DirectLight, Environment,
    DirectShadow, DiffuseGi, GeometryAo, SceneReflection, SceneRefraction,
    Transmission, Subsurface, Lens, HardwareDepthBlur, SecondaryMaterial,
}
impl Engine {
    pub fn is_default(&self)->bool{*self==Self::Advanced3d}
    pub fn label(self)->&'static str{match self{Self::Advanced3d=>"Advanced 3D",Self::FastRaster=>"Fast Raster"}}
    /// Capabilities are an engine-limit intersection with authored state,
    /// not a document mutation, manual node mute, or compatibility promise
    /// beyond native renderer's existing validation.
    pub fn supports(self,c:Capability)->bool {
        self==Self::Advanced3d || matches!(c,Capability::VectorCompositing|Capability::RasterGeometry|Capability::DirectLight|Capability::Environment|Capability::HardwareDepthBlur)
    }
    pub fn effective(self,mut p:Passes)->Passes {
        if self==Self::FastRaster {
            p.direct_shadows=false;p.diffuse_bounce=false;p.diffuse_gi_denoise=false;
            p.directional_diffuse_transport=false;p.mapped_secondary=false;
            p.wavefront_diffuse_gi=false;p.wavefront_banded_residency=false;
            p.local_opaque_shadow_acceleration=false;
            p.geometry_ao=false;p.scene_reflections=false;p.reflection_denoise=false;
            p.scene_refraction=false;p.background_transmission=false;p.lens=Lens::default();
        }
        p
    }
    pub(crate) fn project_surface(self,s:&mut crate::lighting::Surface){
        if !self.supports(Capability::Transmission){s.transmission=0.;s.transmission_roughness=0.;}
        if !self.supports(Capability::Subsurface){s.subsurface=0.;}
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    #[serde(default,skip_serializing_if="Engine::is_default")]
    pub engine:Engine,
    pub preview: Passes,
    pub final_render: Passes,
    #[serde(default,skip_serializing_if="crate::color_finishing::ToneMapping::is_default")]
    pub tone_mapping:crate::color_finishing::ToneMapping,
}
impl Settings {
    pub fn is_default(&self) -> bool { *self == Self::default() }
    pub fn valid(&self)->bool {
        self.tone_mapping.valid() && [self.preview,self.final_render].iter().all(|p|(!p.wavefront_diffuse_gi||p.bounded_scene_dispatch)&&(!p.wavefront_banded_residency||p.wavefront_diffuse_gi)&&!(p.diffuse_gi_denoise&&p.diffuse_bounce&&p.reflection_denoise&&p.scene_reflections)&&p.lens.valid() && [0,1,2,4,8,16,32,64,128].contains(&p.diffuse_path_samples) && (1..=3).contains(&p.diffuse_bounce_depth) && [1,4,9,16].contains(&p.transport_samples)&&(1..=5000).contains(&p.ao_radius)&&[4,8,16,32].contains(&p.ao_samples)&&[4,8,16,32,64,128,256].contains(&p.reflection_samples))
    }
}
thread_local! { static PREVIEW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
pub(crate) fn preview<T>(f: impl FnOnce() -> T) -> T {
    struct Guard(bool);
    impl Drop for Guard {
        fn drop(&mut self) { PREVIEW.with(|p| p.set(self.0)); }
    }
    let _guard = Guard(PREVIEW.with(|p| p.replace(true)));
    f()
}
const HARDWARE_VIEWPORT:&str="org.aetherflow.hardware-viewport";
/// Disposable editor/inspection demand, intentionally not an authored engine.
/// It follows the nested composition traversal; Final never enters preview.
pub fn request_hardware_viewport(doc:&mut Document,approximate_fog:bool){
    doc.extensions.remove(LAYOUT_VIEWPORT);
    doc.extensions.remove(LAYOUT_FOG_VIEWPORT);
    doc.extensions.insert(HARDWARE_VIEWPORT.into(),serde_json::Value::Bool(approximate_fog));
}
pub fn hardware_requested(doc:&Document)->Option<bool>{doc.extensions.get(HARDWARE_VIEWPORT).and_then(|v|v.as_bool())}
pub(crate) fn hardware_active(doc:&Document)->bool{PREVIEW.with(|p|p.get())&&hardware_requested(doc).is_some()}
pub(crate) fn effective_engine(doc:&Document)->Engine{if hardware_active(doc){Engine::FastRaster}else{doc.composition().render_engine.engine}}
/// The selector is useful in the actual scene comp and in its visible parent
/// composites. Only visible layer-source composition links are followed.
pub fn hardware_scene(doc:&Document)->bool{
    let mut stack=vec![doc.composition()];let mut seen=std::collections::BTreeSet::new();
    while let Some(c)=stack.pop(){
        if !seen.insert(c.id.as_str()){continue}
        for l in c.layers.iter().filter(|l|l.visible){
            if l.scene_3d&&l.camera.is_none()&&l.light.is_none()&&l.kind!="null"{return true}
            if let Some(source)=l.source.as_deref(){if let Some(child)=doc.compositions.iter().find(|x|x.id==source){stack.push(child);}}
        }
    }
    false
}
const LAYOUT_VIEWPORT:&str="org.aetherflow.layout-viewport";
const LAYOUT_CONTACT_VIEWPORT:&str="org.aetherflow.layout-contact-preview";
/// Strength 0 (off) to 100, radius 1..24 actual raster pixels. Disposable
/// native viewport copy only; no lighting or saved/export changes.
pub fn request_layout_contact(doc:&mut Document,strength:u8,radius:u8){
    doc.extensions.remove(LAYOUT_CONTACT_VIEWPORT);
    if strength>0&&strength<=100&&(1..=24).contains(&radius){
        let id=doc.composition().id.clone();
        doc.extensions.insert(LAYOUT_CONTACT_VIEWPORT.into(),serde_json::json!([id,strength,radius]));
    }
}
pub(crate) fn layout_contact_active(doc:&Document)->Option<crate::gpu_layout_contact::Params>{
    if !layout_active(doc){return None;}
    let a=doc.extensions.get(LAYOUT_CONTACT_VIEWPORT)?.as_array()?;
    if a.first()?.as_str()!=Some(doc.composition().id.as_str()){return None;}
    let p=crate::gpu_layout_contact::Params{strength:u8::try_from(a.get(1)?.as_u64()?).ok()?,radius:u8::try_from(a.get(2)?.as_u64()?).ok()?};
    p.valid().then_some(p)
}
const LAYOUT_FOG_VIEWPORT:&str="org.aetherflow.layout-volume-preview";
pub fn request_layout_fog_preview(doc:&mut Document,enabled:bool){
    doc.extensions.insert(LAYOUT_FOG_VIEWPORT.into(),serde_json::Value::Bool(enabled));
}
pub(crate) fn volume_preview_mode(doc:&Document)->Option<bool>{
    if !PREVIEW.with(|p|p.get()){return None}
    hardware_requested(doc).or_else(||doc.extensions.get(LAYOUT_FOG_VIEWPORT).and_then(|v|v.as_bool()))
}
/// Only Studio's disposable timeline preview worker copy may request this.
/// The final renderer has no preview scope and ignores the marker.
pub fn request_layout_viewport(doc:&mut Document){
    doc.extensions.remove(HARDWARE_VIEWPORT);
    request_layout_fog_preview(doc,false);
    let composition=doc.composition().id.clone();
    doc.extensions.insert(LAYOUT_VIEWPORT.into(),serde_json::Value::String(composition));
}
pub fn layout_requested(doc:&Document)->bool {
    doc.extensions.get(LAYOUT_VIEWPORT).and_then(|v|v.as_str())==Some(doc.composition().id.as_str())
}
const WIREFRAME_VIEWPORT:&str="org.aetherflow.wireframe-viewport";
/// Disposable viewport marker. Only the native preview scope can consume it;
/// a document carrying this marker still renders an unchanged Final/export.
pub fn request_wireframe_viewport(doc:&mut Document,width:f32){
    if width.is_finite()&&width>0.{let id=doc.composition().id.clone();doc.extensions.insert(WIREFRAME_VIEWPORT.into(),serde_json::json!([id,width.clamp(0.15,4.)]));}
}
pub fn wireframe_requested(doc:&Document)->bool{wireframe_width(doc).is_some()}
fn wireframe_width(doc:&Document)->Option<f32>{let a=doc.extensions.get(WIREFRAME_VIEWPORT)?.as_array()?;if a.first()?.as_str()!=Some(doc.composition().id.as_str()){return None;}a.get(1)?.as_f64().filter(|w|w.is_finite()&&(0.15..=4.).contains(w)).map(|w|w as f32)}
pub(crate) fn wireframe_active(doc:&Document)->Option<f32>{PREVIEW.with(|p|p.get()).then(||wireframe_width(doc)).flatten()}
const LAYOUT_MOTION_RASTER:&str="org.aetherflow.layout-motion-raster";
/// Ephemeral explicit native reduced projection for a moving Layout worker.
/// No authored composition size, final projection or parked mode changes.
pub fn request_layout_motion_raster(doc:&mut Document){
    if layout_requested(doc){doc.extensions.insert(LAYOUT_MOTION_RASTER.into(),serde_json::Value::String(doc.composition().id.clone()));}
}
pub fn layout_motion_raster_requested(doc:&Document)->bool{
    layout_requested(doc)&&doc.extensions.get(LAYOUT_MOTION_RASTER).and_then(|v|v.as_str())==Some(doc.composition().id.as_str())
}
const LAYOUT_MOTION_LOD:&str="org.aetherflow.layout-motion-lod";
/// Ephemeral editor request only. No saved project or final-render option.
pub fn request_layout_motion_lod(doc:&mut Document,display_scale:f64){
    if display_scale.is_finite() && display_scale>=1. {
        let key=doc.composition().id.clone();
        doc.extensions.insert(LAYOUT_MOTION_LOD.into(),serde_json::json!([key,display_scale]));
    }
}
pub(crate) fn layout_motion_lod_active(doc:&Document)->bool{
    layout_active(doc)&&layout_motion_lod_scale(doc).is_some()
}
pub(crate) fn layout_motion_lod_scale(doc:&Document)->Option<f64>{
    let a=doc.extensions.get(LAYOUT_MOTION_LOD)?.as_array()?;
    if a.first()?.as_str()!=Some(doc.composition().id.as_str()){return None}
    a.get(1)?.as_f64().filter(|v|v.is_finite()&&*v>=1.)
}
const CLOSED_RELIEF_MOTION:&str="org.aetherflow.closed-relief-motion";
/// Disposable Studio Proxy request, never stored into authored project or final.
pub fn request_closed_relief_motion(doc:&mut Document){
    let fissure=doc.required_features.iter().any(|f|f==crate::stone_modifiers::FISSURE_FEATURE||f==crate::stone_modifiers::FACET_FEATURE)&&doc.composition().layers.iter().any(|l|l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|a.id==*id)).and_then(crate::geometry::recipe).is_some_and(|g|matches!(g,crate::geometry::Geometry::StoneModifiers(s) if s.active_fissure()||s.active_facet())));
    if fissure || doc.required_features.iter().any(|f|f==crate::closed_displacement::FEATURE)
        &&doc.composition().layers.iter().any(|l|crate::lighting::authored_surface(doc,&l.id)
            .is_some_and(|s|s.enabled&&((s.maps.displacement!=0.&&s.maps.displacement_direction==crate::lighting::DisplacementDirection::ClosedSurfaceNormal)
                ||s.object_field.is_some_and(|f|f.displacement!=0.)))){
        let id=doc.composition().id.clone();doc.extensions.insert(CLOSED_RELIEF_MOTION.into(),serde_json::Value::String(id));
    }
}
pub(crate) fn closed_relief_motion_active(doc:&Document)->bool{
    PREVIEW.with(|p|p.get())&&doc.extensions.get(CLOSED_RELIEF_MOTION).and_then(|v|v.as_str())==Some(doc.composition().id.as_str())
}
pub(crate) fn layout_active(doc:&Document)->bool{
    PREVIEW.with(|p|p.get()) && layout_requested(doc)
}
/// Native geometry only. Compositing-oriented 2.5D footage, masks, effects,
/// matte/roto and catcher layers retain their own coverage/source path.
pub fn layout_geometry(doc:&Document,layer:&crate::document::Layer)->bool{
    if !layer.scene_3d || layer.camera.is_some() || layer.light.is_some() || layer.kind=="null"
        || layer.matte.is_some() || !layer.masks.is_empty() || layer.effects.iter().any(|e|e.enabled)
        || crate::roto::attached(doc,layer) || crate::camera_solve::is_shadow_catcher(doc,&layer.id){return false;}
    let item=layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id));
    item.is_some_and(|a|a.kind=="mesh" || (a.kind=="text" && layer.extrusion.is_some()))
        || (layer.kind=="solid" && layer.shape.is_none()
            && (layer.source.is_none() || item.is_some_and(|a|a.kind=="solid" && a.path_geometry.is_none())))
}
/// The renderer resolves a visible MoGraph controller to its hidden source
/// mesh; count that real geometry for the editor Layout mode as well.
pub fn layout_scene(doc:&Document)->bool{
    let c=doc.composition();
    c.layers.iter().any(|l|l.visible&&(layout_geometry(doc,l)||
        matches!(crate::mograph::source(l),Some(crate::mograph::Source::Mesh(id))
            if crate::mograph3d::mesh(doc,c,id).is_some_and(|source|layout_geometry(doc,source)))))
}
pub(crate) fn layout_light()->crate::lighting::Light{
    // Darker neutral clay and inexpensive single world key. A .13 floor
    // increases genuine directional face contrast; this is not claimed AO.
    crate::lighting::Light{ambient:0.13,intensity:0.98,direction:[0.35,-0.55,0.76],color:[1.;3],..Default::default()}
}
pub fn effective(doc: &Document) -> Passes {
    if layout_active(doc){
        return Passes{direct_lights:false,direct_shadows:false,environment_diffuse:false,
            environment_reflections:false,background_transmission:false,geometry_ao:false,
            scene_reflections:false,reflection_denoise:false,scene_refraction:false,..Default::default()};
    }
    let s = doc.composition().render_engine;
    let mut p=effective_engine(doc).effective(if PREVIEW.with(|p| p.get()) { s.preview } else { s.final_render });
    if hardware_active(doc){
        // Keep actual direct light and authored environment diffuse, but no
        // environment specular/reflection or expensive secondary passes.
        p.environment_reflections=false;
        p.lens=Lens::default();
    }
    p
}
/// Preserve camera framing for same-aspect authored resolution changes only.
pub const CAMERA_RESIZE_FEATURE:&str="camera-resolution-framing.v1";
/// The implicit camera's position is authored world space. Its focal is
/// always computed from the actual source projection dimensions, not this pose.
pub(crate) fn implicit_camera_position(c:&crate::document::Composition,source_width:f64,source_height:f64)->[f64;3]{
    let [w,h]=c.default_camera_reference.map(|v|v.map(f64::from)).unwrap_or([source_width,source_height]);
    [w*0.5,h*0.5,w.max(h)*1.5]
}
/// Shared UI/MCP transaction. Lens zoom and principal offset are pixel
/// quantities; world transforms, optical aperture/focus and tracks are not.
pub(crate) fn resize_projection(c:&mut crate::document::Composition,width:u32,height:u32)->crate::Result<bool>{
    let [old_w,old_h]=[c.width,c.height];
    if [old_w,old_h]==[width,height]{return Ok(false);}
    if old_w==0||old_h==0||width==0||height==0{return Err(crate::error("INVALID_VALUE","dimensions","Composition dimensions must be positive"));}
    let same=u64::from(old_w)*u64::from(height)==u64::from(old_h)*u64::from(width);
    let spatial=c.default_camera_reference.is_some()||c.layers.iter().any(|l|l.scene_3d||l.camera.is_some()||l.effects.iter().any(|e|matches!(e.kind.as_str(),"density3d"|"density_instance"|"particles3d")));
    if same&&spatial{
        let factor=f64::from(width)/f64::from(old_w);
        for camera in c.layers.iter().filter_map(|l|l.camera.as_ref()){
            let zoom=camera.zoom*factor;
            if !(1.0..=100000.).contains(&zoom)||camera.projection_offset.iter().any(|v|!(*v*factor).is_finite()||(*v*factor).abs()>32768.){
                return Err(crate::error("LIMIT_EXCEEDED","camera","Preserving framing exceeds bounded camera zoom or principal offset; choose a smaller resolution change"));
            }
        }
        for camera in c.layers.iter_mut().filter_map(|l|l.camera.as_mut()){
            camera.zoom*=factor;
            camera.projection_offset=camera.projection_offset.map(|v|v*factor);
        }
        c.default_camera_reference.get_or_insert([old_w,old_h]);
        // A resize back to the exact implicit reference no longer needs a pose override.
        if c.default_camera_reference==Some([width,height]){c.default_camera_reference=None;}
    }else if !same{
        // Intentional aspect-ratio change keeps legacy reframing behavior.
        c.default_camera_reference=None;
    }
    c.width=width;c.height=height;
    Ok(c.default_camera_reference.is_some())
}

pub(crate) fn preview_detail_active()->bool{PREVIEW.with(|p|p.get())}
pub(crate) fn preview_cache_domain(doc: &Document) -> bool {
    PREVIEW.with(|p| p.get()) && (layout_requested(doc) || hardware_requested(doc).is_some() || wireframe_requested(doc) || crate::lighting::inspection_light_requested(doc) || doc.assets.iter().any(|a|matches!(crate::geometry::recipe(a),Some(crate::geometry::Geometry::Solid(s)) if s.edge_relief&&s.linear_levels.is_some_and(|l|l[0]!=l[1]))) || doc.compositions.iter().any(|c| c.render_engine.preview != c.render_engine.final_render))
}
pub(crate) fn surface(doc: &Document, layer: &str) -> Option<crate::lighting::Surface> {
    crate::lighting::surface(doc, layer).map(|mut s| {
        effective_engine(doc).project_surface(&mut s);
        s.maps.suppress_inactive_closed_height();
        if s.transmission_roughness>0. && !effective(doc).scene_refraction {s.transmission=0.;s.transmission_roughness=0.;}
        if !effective(doc).background_transmission && !(effective(doc).scene_refraction && doc.composition().layers.iter().find(|l|l.id==layer).is_some_and(|l|closed_dielectric(doc,l,&s))) { s.transmission = 0.; }
        s
    })
}

/// The first traced tier admits known closed, unmodified native primitives.
/// Open planes, imported meshes, metallic maps and displaced media retain
/// legacy transmission until topology/medium boundaries can be qualified.
/// Normal and roughness maps are admitted: actual entry/exit normals use
/// the normal map; roughness remains surface shading until rough BTDF.
pub(crate) fn closed_dielectric(doc:&Document,layer:&crate::document::Layer,s:&crate::lighting::Surface)->bool {
    s.enabled && s.model==crate::lighting::Model::MetallicRoughness && s.metallic==0. && s.transmission>0. && s.texture.is_none()
        && s.maps.metallic.is_none() && s.maps.occlusion.is_none() && s.maps.height.is_none() && s.maps.displacement==0.
        && s.maps.recipes.keys().all(|key|matches!(key.as_str(),"Normal"|"Roughness")) && s.maps.workflow.is_empty()
        && layer.opacity>=1. && layer.modifiers.is_empty() && layer.masks.is_empty() && layer.effects.iter().all(|e|!e.enabled)
        && layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).and_then(|a|a.primitive.as_ref()).is_some_and(|p|p.geometry.is_none())
}

#[cfg(test)]
mod layout_tests{
    use super::*;
    #[test]
    fn layout_clay_contrast_preserves_neutral_face_range_without_clipping(){
        let s=crate::lighting::layout_surface(None);
        let key=layout_light();
        let old=crate::lighting::Light{ambient:0.48,intensity:0.72,direction:key.direction,..key.clone()};
        let toward=key.direction;
        let away=toward.map(|v|-v);
        let read=|light:&crate::lighting::Light,n:&[f64;3]|crate::lighting::shade(&s,light,*n,*n);
        let dark=read(&key,&away);let bright=read(&key,&toward);
        assert!((dark[0]-0.0442).abs()<1e-12 && (bright[0]-0.3774).abs()<1e-12);
        assert!(bright[0]/dark[0]>8. && read(&old,&toward)[0]/read(&old,&away)[0]<2.6);
        assert!(dark.iter().all(|c|*c==dark[0])&&bright.iter().all(|c|*c==bright[0]));
        assert!(bright[0]<0.4 && dark[0]>0.04);
        let face=[0.,0.,1.];let side=[1.,0.,0.];let light_face=read(&key,&face)[0];let light_side=read(&key,&side)[0];
        assert!(light_face-light_side>read(&old,&face)[0]-read(&old,&side)[0]);
        assert!(key.fill.is_none() && key.environment.is_none());
    }

    #[test]
    fn layout_clay_cpu_native_frame_is_neutral_and_final_marker_exact(){
        use crate::document::Time;
        let mut doc=crate::editor::blank();
        let c=doc.composition_mut();c.layers.clear();c.layer_order.clear();c.width=96;c.height=72;
        let (mut doc,id)=crate::primitives::add(&doc,"cube").unwrap();
        let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        let transform=l.object_transform.as_mut().unwrap();transform.position=[48.,36.,0.];transform.scale=[0.35;3];transform.rotation=[22.,36.,12.];
        let mut s=crate::lighting::surface(&doc,&id).unwrap();s.color=[0.12,0.45,0.7];s.specular=0.;
        crate::lighting::set(&mut doc,&id,s,Default::default()).unwrap();
        let before=doc.serialize().unwrap();let time=Time::new(0,1).unwrap();
        let shaded=crate::render::at_time(&doc,time).unwrap();
        let mut work=doc.clone();request_layout_viewport(&mut work);
        let layout=preview(||crate::render::at_time(&work,time)).unwrap();
        assert_eq!(crate::render::at_time(&work,time).unwrap().pixels,shaded.pixels);
        assert_eq!(doc.serialize().unwrap(),before);
        assert!(shaded.pixels.iter().zip(&layout.pixels).all(|(a,b)|a[3]==b[3]));
        assert_ne!(shaded.pixels,layout.pixels);
        let opaque:Vec<_>=layout.pixels.iter().filter(|v|v[3]>0.99).collect();
        assert!(opaque.len()>20 && layout.pixels.iter().any(|v|v[3]==0.));
        assert!(opaque.iter().all(|v|(v[0]-v[1]).abs()<1e-5&&(v[0]-v[2]).abs()<1e-5&&v[0]>0.04&&v[0]<0.4));
        let lo=opaque.iter().map(|v|v[0]).fold(f32::INFINITY,f32::min);
        let hi=opaque.iter().map(|v|v[0]).fold(0.,f32::max);
        assert!(hi-lo>0.08,"native rotating cube has distinguishable planes: {lo}..{hi}");
    }
    #[test]
    fn layout_marker_only_changes_preview_passes_and_native_surface(){
        let (mut doc,id)=crate::primitives::add(&crate::editor::blank(),"cube").unwrap();
        let mut authored=crate::lighting::surface(&doc,&id).unwrap();
        authored.model=crate::lighting::Model::MetallicRoughness;authored.transmission=0.95;authored.color=[0.2,0.4,0.8];
        crate::lighting::set(&mut doc,&id,authored.clone(),Default::default()).unwrap();
        let backdrop=doc.composition().layers.iter().find(|l|!l.scene_3d).map(|l|l.id.clone());
        let backdrop_surface=backdrop.as_deref().and_then(|id|crate::lighting::surface(&doc,id));
        let final_pass=effective(&doc);
        let mut work=doc.clone();request_layout_viewport(&mut work);
        assert!(layout_requested(&work));
        assert_eq!(effective(&work),final_pass);
        assert_eq!(crate::lighting::surface(&work,&id),Some(authored.clone()));
        preview(||{
            let pass=effective(&work);
            assert!(!pass.direct_lights&&!pass.direct_shadows&&!pass.geometry_ao&&!pass.scene_reflections&&!pass.scene_refraction&&!pass.background_transmission&&!pass.environment_reflections&&!pass.environment_diffuse);
            let s=crate::lighting::surface(&work,&id).unwrap();
            assert_eq!(s.color,[0.34;3]);assert_eq!(s.transmission,0.);assert!(s.texture.is_none()&&s.maps.is_empty());
            assert!(preview_cache_domain(&work));
            assert_eq!(backdrop.as_deref().and_then(|id|crate::lighting::surface(&work,id)),backdrop_surface);
        });
        assert_eq!(crate::lighting::surface(&work,&id),Some(authored));
        assert!(!layout_requested(&doc));
    }
}

#[cfg(test)]
mod engine_tests {
    use super::*;
    fn enable(doc:&mut Document){
        crate::editor::feature(doc,"render-engine-properties.v1");
        crate::editor::feature(doc,ENGINE_FEATURE);
        doc.composition_mut().render_engine.engine=Engine::FastRaster;
    }
    #[test]
    fn engine_default_omitted_and_fast_requires_feature(){
        let mut d=crate::editor::blank();
        let legacy=d.serialize().unwrap();
        assert_eq!(crate::storage::parse_project(&legacy).unwrap().serialize().unwrap(),legacy);
        assert!(!serde_json::to_string(&Settings::default()).unwrap().contains("\"engine\""));
        d.composition_mut().render_engine.engine=Engine::FastRaster;
        assert!(d.validate().is_err());
        enable(&mut d);
        let parsed=crate::storage::parse_project(&d.serialize().unwrap()).unwrap();
        assert_eq!(parsed,d);
        assert_eq!(serde_json::to_value(d.composition().render_engine).unwrap()["engine"],"fastRaster");
        assert_eq!(serde_json::to_value(Engine::Advanced3d).unwrap(),"advanced3d");
    }
    #[test]
    fn engine_effective_capabilities_do_not_mutate_authored_passes_or_surfaces(){
        let mut p=Passes::default();
        p.direct_lights=true;p.direct_shadows=true;p.diffuse_bounce=true;p.geometry_ao=true;
        p.scene_reflections=true;p.scene_refraction=true;p.background_transmission=true;
        p.diffuse_path_samples=128;p.diffuse_gi_denoise=true;p.directional_diffuse_transport=true;
        p.lens.radius=5;p.mapped_secondary=true;p.bounded_scene_dispatch=true;p.wavefront_diffuse_gi=true;
        p.wavefront_banded_residency=true;p.local_opaque_shadow_acceleration=true;
        let f=Engine::FastRaster.effective(p);
        assert!(f.direct_lights&&f.environment_diffuse&&f.environment_reflections&&f.bounded_scene_dispatch);
        assert!(!f.direct_shadows&&!f.diffuse_bounce&&!f.geometry_ao&&!f.scene_reflections&&!f.scene_refraction&&!f.background_transmission&&!f.mapped_secondary&&!f.diffuse_gi_denoise&&!f.directional_diffuse_transport&&!f.wavefront_diffuse_gi&&!f.wavefront_banded_residency&&!f.local_opaque_shadow_acceleration);
        assert_eq!(f.lens,Lens::default());assert_eq!(Engine::Advanced3d.effective(p),p);
        let mut surface=crate::lighting::Surface{transmission:0.8,transmission_roughness:0.2,subsurface:0.5,color:[0.2,0.4,0.8],..Default::default()};
        let authored=surface.clone();
        Engine::FastRaster.project_surface(&mut surface);
        assert_eq!(surface.transmission,0.);assert_eq!(surface.subsurface,0.);assert_eq!(surface.transmission_roughness,0.);
        assert_eq!(surface.color,authored.color);let mut advanced=authored.clone();Engine::Advanced3d.project_surface(&mut advanced);assert_eq!(advanced,authored);
    }
    #[test]
    fn engine_switch_one_undo_save_reopen_restores_passes(){
        use crate::session::{Command,Session};
        let mut d=crate::editor::blank();
        d.composition_mut().render_engine.final_render.diffuse_bounce=true;
        d.composition_mut().render_engine.final_render.lens.radius=8;
        d.composition_mut().render_engine.preview.geometry_ao=true;
        crate::editor::feature(&mut d,"render-engine-properties.v1");
        let mut session=Session::new(d.clone()).unwrap();
        let mut switched=d.clone();enable(&mut switched);
        session.apply(session.revision(),&[Command::ReplaceDocument{document:switched.clone()}]).unwrap();
        assert!(!effective(&switched).diffuse_bounce);
        assert!(!preview(||effective(&switched).geometry_ao));
        assert_eq!(session.document().composition().render_engine.final_render,d.composition().render_engine.final_render);
        let b=switched.serialize().unwrap();assert_eq!(crate::storage::parse_project(&b).unwrap(),switched);
        session.undo(session.revision()).unwrap();
        assert_eq!(session.document(),&d);
        session.redo(session.revision()).unwrap();
        assert_eq!(session.document(),&switched);
        switched.composition_mut().render_engine.engine=Engine::Advanced3d;
        assert_eq!(effective(&switched),d.composition().render_engine.final_render);
        assert_eq!(preview(||effective(&switched)),d.composition().render_engine.preview);
        assert_eq!(switched.composition().layers,d.composition().layers);
    }
    #[test]
    #[ignore="exclusive GPU lease required; actual resident vector and 3D raster output"]
    fn native_fast_raster_compatible_output_and_reversible_optics(){
        let mut flat=crate::editor::blank();
        crate::editor::feature(&mut flat,"shape-masks.v1");
        {let c=flat.composition_mut();c.width=96;c.height=96;let l=&mut c.layers[0];
         l.position=[18.,19.];l.size=[60.,54.];l.color_linear=[0.6,0.25,0.1,1.];
         l.shape=Some(crate::document::Shape{kind:"ellipse".into(),points:vec![[0.,0.],[60.,54.]]});}
        let t=crate::document::Time::new(0,1).unwrap();
        let render=|d:&Document|crate::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap().pixels;
        let before=render(&flat);
        enable(&mut flat);
        assert_eq!(render(&flat),before);
        let mut empty=crate::editor::blank();empty.composition_mut().width=96;empty.composition_mut().height=96;
        let (mut original,id)=crate::primitives::add(&empty,"cube").unwrap();
        original.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().scale=[0.18;3];
        crate::editor::feature(&mut original,"render-engine-properties.v1");
        original.composition_mut().render_engine.final_render.geometry_ao=true;
        original.composition_mut().render_engine.final_render.diffuse_bounce=true;
        let advanced=render(&original);
        let mut fast=original.clone();enable(&mut fast);
        let pixels=render(&fast);
        let mut manual=original.clone();
        manual.composition_mut().render_engine.final_render=Engine::FastRaster.effective(manual.composition().render_engine.final_render);
        assert_eq!(pixels,render(&manual));
        assert!(pixels.iter().any(|p|p[3]>0.&&p[..3].iter().any(|v|*v>0.)));
        assert_ne!(pixels,render(&empty),"actual 3D geometry must be visible");
        fast.composition_mut().render_engine.engine=Engine::Advanced3d;
        assert_eq!(render(&fast),advanced);
        assert_eq!(fast.composition().render_engine.final_render,original.composition().render_engine.final_render);
    }
}

#[cfg(test)]
mod camera_dof_tests {
    use super::*;
    #[test]
    fn legacy_preview_final_and_explicit_camera_lens_resolution(){
        let (mut d,id)=crate::scene3d::create_camera(&crate::editor::blank()).unwrap();
        let t=crate::document::Time::new(0,1).unwrap();
        d=crate::scene3d::activate_camera(&d,Some(&id)).unwrap();
        d.composition_mut().render_engine.preview.lens=Lens{radius:3,focus_distance:100,samples:2};
        d.composition_mut().render_engine.final_render.lens=Lens{radius:10,focus_distance:200,samples:8};
        crate::editor::feature(&mut d,"render-engine-properties.v1");
        assert_eq!(effective_lens(&d,t).unwrap(),d.composition().render_engine.final_render.lens.into());
        preview(||assert_eq!(effective_lens(&d,t).unwrap(),d.composition().render_engine.preview.lens.into()));
        crate::editor::feature(&mut d,CAMERA_DOF_FEATURE);
        d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().camera.as_mut().unwrap().depth_of_field=Some(CameraDepthOfField{enabled:true,aperture_radius:14.5,focus_distance:300.,method:DepthOfFieldMethod::PhysicalAperture});
        assert_eq!(effective_lens(&d,t).unwrap(),EvaluatedLens{radius:14.5,focus_distance:300.,samples:8,method:DepthOfFieldMethod::PhysicalAperture});
        preview(||assert_eq!(effective_lens(&d,t).unwrap(),EvaluatedLens{radius:14.5,focus_distance:300.,samples:2,method:DepthOfFieldMethod::PhysicalAperture}));
        let mut layout=d.clone();request_layout_viewport(&mut layout);
        preview(||assert_eq!(effective_lens(&layout,t).unwrap().radius,0.));
    }
}

#[cfg(test)]
mod hardware_preview_policy_tests{
    use super::*;
    #[test]
    fn hardware_scoped_only_preserves_material_identity_and_strips_physical_passes(){
        let(d,id)=crate::primitives::add(&crate::editor::blank(),"cube").unwrap();
        let mut d=d; crate::editor::feature(&mut d,"render-engine-properties.v1");
        let mut surface=crate::lighting::surface(&d,&id).unwrap();surface.color=[0.22,0.57,0.11];surface.transmission=0.5;surface.subsurface=0.;
        crate::lighting::set(&mut d,&id,surface.clone(),Default::default()).unwrap();
        for p in [&mut d.composition_mut().render_engine.preview]{
            p.direct_lights=true;p.direct_shadows=true;p.environment_diffuse=true;p.environment_reflections=true;p.geometry_ao=true;p.scene_reflections=true;p.scene_refraction=true;p.background_transmission=true;p.diffuse_bounce=true;
        }
        let before=d.clone();let mut work=d.clone();request_hardware_viewport(&mut work,true);
        assert_eq!(effective(&work),effective(&before));assert_eq!(effective_engine(&work),effective_engine(&before));assert_eq!(d,before);
        preview(||{
            let p=effective(&work);
            assert!(p.direct_lights&&p.environment_diffuse);
            assert!(!p.direct_shadows&&!p.environment_reflections&&!p.geometry_ao&&!p.scene_reflections&&!p.scene_refraction&&!p.background_transmission&&!p.diffuse_bounce);
            let actual=super::surface(&work,&id).unwrap();assert_eq!(actual.color,surface.color);assert_eq!(actual.texture,surface.texture);assert_eq!(actual.mapping,surface.mapping);assert_eq!(actual.transmission,0.);assert_eq!(actual.subsurface,0.);
            assert_eq!(volume_preview_mode(&work),Some(true));
            assert!(preview_cache_domain(&work));
        });
        assert_eq!(volume_preview_mode(&work),None);assert_eq!(d,before);
        request_layout_viewport(&mut work);assert!(hardware_requested(&work).is_none());preview(||assert_eq!(volume_preview_mode(&work),Some(false)));
        request_layout_fog_preview(&mut work,true);preview(||assert_eq!(volume_preview_mode(&work),Some(true)));
    }
}
