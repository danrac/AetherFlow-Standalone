//! Source-item UV base color; bounded existing decode, premultiplied linear filtering.
use crate::{
    document::{Document, Layer, Time},
    error, lighting, media, Result,
};
use std::{cell::RefCell, collections::BTreeSet};

thread_local! {
    static GPU_MAP_EVALUATIONS: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
    #[cfg(test)]
    static CPU_TEXTURE_PIXEL_WORK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_cpu_texture_pixel_work() {
    CPU_TEXTURE_PIXEL_WORK.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn cpu_texture_pixel_work() -> u64 {
    CPU_TEXTURE_PIXEL_WORK.with(std::cell::Cell::get)
}

const MAX_NESTED_GPU_MAP_EVALUATIONS: usize = 16;

struct GpuMapEvaluationGuard(String);

impl GpuMapEvaluationGuard {
    fn enter(doc: &Document, reference: &str) -> Result<Self> {
        // Branch rendering creates disposable composition IDs. Use stable
        // document + canonical source identity to catch a real nested cycle.
        let key = format!("{}:{reference}",doc.document_id);
        GPU_MAP_EVALUATIONS.with(|evaluations| {
            let mut evaluations = evaluations.borrow_mut();
            if evaluations.len() >= MAX_NESTED_GPU_MAP_EVALUATIONS {
                return Err(error(
                    "WORKFLOW_DEPTH_EXCEEDED",
                    "gpu-material-maps",
                    "nested material-map evaluation exceeds the supported depth",
                ));
            }
            if !evaluations.insert(key.clone()) {
                return Err(error(
                    "WORKFLOW_CYCLE",
                    "gpu-material-maps",
                    "material map recursively references its own workflow",
                ));
            }
            Ok(Self(key))
        })
    }
}

impl Drop for GpuMapEvaluationGuard {
    fn drop(&mut self) {
        GPU_MAP_EVALUATIONS.with(|evaluations| {
            evaluations.borrow_mut().remove(&self.0);
        });
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Address {
    #[default]
    Clamp,
    Repeat,
    Mirror,
    /// Uncovered UVs have zero alpha rather than extending edge texels.
    Transparent,
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Projection {#[default] Uv,Triplanar}
impl Projection{pub fn is_default(&self)->bool{*self==Self::Uv}}
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    #[serde(default,skip_serializing_if="Projection::is_default")]
    pub projection:Projection,
    pub address: Address,
    /// Overrides the legacy shared address mode independently for X and Y.
    #[serde(default, rename="axisAddress", skip_serializing_if="Option::is_none")]
    pub axis_address: Option<[Address; 2]>,
    pub scale: [f64; 2],
    pub offset: [f64; 2],
    /// Rotation in degrees around the UV tile center, after scaling and before offset.
    #[serde(default, rename = "rotationDegrees", skip_serializing_if = "zero_rotation")]
    pub rotation_degrees: f64,
}
fn zero_rotation(v: &f64) -> bool { *v == 0. }
impl Default for Mapping {
    fn default() -> Self {
        Self {
            projection:Projection::Uv,
            address: Address::Clamp,
            axis_address: None,
            scale: [1.; 2],
            offset: [0.; 2],
            rotation_degrees: 0.,
        }
    }
}
impl Mapping {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn triplanar(&self)->bool{self.projection==Projection::Triplanar}
    pub fn validate(&self) -> Result<()> {
        if self.triplanar()&&(self.rotation_degrees!=0.||self.has_transparent_border()||self.has_mirror()){
            return Err(error("UNSUPPORTED_MATERIAL","texture mapping","Triplanar first tier accepts Clamp/Repeat and zero UV rotation"));
        }
        if self.scale.iter().any(|v| !v.is_finite() || v.abs() > 64.)
            || self
                .offset
                .iter()
                .any(|v| !v.is_finite() || v.abs() > 1024.)
            || !self.rotation_degrees.is_finite() || self.rotation_degrees.abs() > 3600.
        {
            return Err(error(
                "INVALID_VALUE",
                "texture mapping",
                "UV scale ±64, offset ±1024 and rotation ±3600° required",
            ));
        }
        Ok(())
    }
    /// Apply the linear part to a UV direction or differential (no translation).
    pub fn linear(&self, uv: [f64; 2]) -> [f64; 2] {
        let [u,v] = [uv[0]*self.scale[0], uv[1]*self.scale[1]];
        if self.rotation_degrees == 0. { return [u,v]; }
        let (sin,cos) = self.rotation_degrees.to_radians().sin_cos();
        [u*cos-v*sin, u*sin+v*cos]
    }
    /// Apply the same authored mapping to every texture role, preserving the
    /// original scale/offset semantics exactly when rotation is zero.
    pub fn transform(&self, uv: [f64; 2]) -> [f64; 2] {
        if self.rotation_degrees == 0. {
            return std::array::from_fn(|i| uv[i]*self.scale[i]+self.offset[i]);
        }
        let [u,v] = [uv[0]*self.scale[0]-0.5,uv[1]*self.scale[1]-0.5];
        let (sin,cos) = self.rotation_degrees.to_radians().sin_cos();
        [u*cos-v*sin+0.5+self.offset[0], u*sin+v*cos+0.5+self.offset[1]]
    }
    pub fn edge(&self, axis: usize) -> Address {
        self.axis_address.map_or(self.address, |a| a[axis])
    }
    pub fn set_repeat(&mut self, axis: usize, repeat: bool) {
        let mut modes = [self.edge(0),self.edge(1)].map(|m|if m==Address::Clamp {Address::Transparent}else{m});
        modes[axis] = if repeat { Address::Repeat } else { Address::Transparent };
        if modes[0] == modes[1] {
            self.address=modes[0];
            self.axis_address=None;
        } else {
            self.axis_address=Some(modes);
        }
    }
    pub fn has_mirror(&self) -> bool {
        self.edge(0)==Address::Mirror || self.edge(1)==Address::Mirror
    }
    pub fn has_transparent_border(&self) -> bool {
        self.edge(0)==Address::Transparent || self.edge(1)==Address::Transparent
    }
    pub fn uses_axis_addressing(&self) -> bool {
        self.axis_address.is_some() || self.has_transparent_border()
    }
    pub fn covered(&self, uv: [f64; 2]) -> bool {
        let uv=self.transform(uv);
        (0..2).all(|i|self.edge(i)!=Address::Transparent || (0. ..=1.).contains(&uv[i]))
    }
    pub fn phase(&self, uv: [f64; 2]) -> [f64; 2] {
        std::array::from_fn(|axis|match self.edge(axis) {
            Address::Clamp=>uv[axis].clamp(0.,1.),
            Address::Repeat=>uv[axis].rem_euclid(1.),
            Address::Mirror=>uv[axis].rem_euclid(2.),
            Address::Transparent=>uv[axis],
        })
    }
    pub fn code(&self) -> f32 {
        let code=|mode|match mode { Address::Clamp=>1., Address::Repeat=>2., Address::Mirror=>3.,Address::Transparent=>4. };
        if let Some([x,y])=self.axis_address {
            // Values 1/2/3 retain the historical both-axis sampler.
            8. + code(x) + 8.*code(y)
        } else { code(self.address) }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Filter {
    #[default]
    Bilinear,
    Trilinear,
}
impl Filter {
    pub fn is_default(&self) -> bool {
        *self == Self::Bilinear
    }
}
pub struct Texture {
    /// Offset, width, height for levels after the base, stored in pixels.
    pub levels: Vec<[usize; 3]>,
    pub mapping: Mapping,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[f32; 4]>,
    pub uvs: std::sync::Arc<media::CornerUvs>,
}

pub struct GpuTextureSource {
    pub texture: std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>,
    /// Decoder backend is retained for render telemetry, especially video fallback.
    pub decoder: String,
    pub pts: Option<Time>,
    pub source_size: [u32; 2],
    pub pixel_aspect: f64,
}

/// Resident scalar-map atlas input plus its material UV transform.
#[derive(Clone)]
pub struct GpuMaterialMaps {
    pub texture: std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>,
    pub mapping: Mapping,
}

/// Validate the sources a material edit would use through the same resident
/// loaders as rendering. Decoders may produce bounded source bytes, but this
/// path never builds CPU pixel textures or mip levels. Results are dropped
/// before the caller commits the document.
pub(crate) fn validate_gpu_surface_sources(
    doc: &Document,
    layer: &Layer,
    time: Time,
) -> Result<()> {
    if !lighting::surface(doc, &layer.id).is_some_and(|surface| surface.enabled) {
        return Ok(());
    }
    // Keep OBJ/primitive UV validation independent of GPU availability and
    // before any texture upload is submitted.
    let surface=lighting::surface(doc,&layer.id).unwrap();
    let uvs = mapped_coordinates(doc, layer, time, &surface.mapping)?;
    if lighting::surface(doc,&layer.id).is_some_and(|s|!s.maps.displacement_direction.is_default()){
        let item=layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).ok_or_else(||error("MISSING_SOURCE",&layer.id,"Planar mesh source missing"))?;
        let mesh=crate::primitives::source_geometry_at(doc,item,time)?;
        match lighting::surface(doc,&layer.id).unwrap().maps.displacement_direction {
            lighting::DisplacementDirection::ClosedSurfaceNormal=>{
                let primitive=item.primitive.as_ref().ok_or_else(||error("UNSUPPORTED_DISPLACEMENT",&layer.id,"Closed displacement requires a native primitive"))?;
                if surface.mapping.triplanar(){
                    crate::closed_displacement::validate_topology(primitive,&mesh)?;
                }else{
                    crate::closed_displacement::validate_source(primitive,&mesh,&uvs)?;
                }
            },
            _=>lighting::planar_displacement_source(&mesh,&uvs)?,
        }
    }
    let cancelled = || false;
    if surface.mapping.triplanar()&&!opaque_triplanar_base(doc,layer,time,true,&cancelled)?{
        return Err(error("UNSUPPORTED_MATERIAL",&layer.id,"Triplanar base image must have verified opaque still coverage"));
    }
    drop(load_gpu_base_source(doc, layer, time, &cancelled)?);
    drop(load_gpu_maps(doc, layer, time, &cancelled)?);
    drop(load_gpu_normal_source(doc, layer, time, &cancelled)?);
    Ok(())
}

/// Build the material data texture on the GPU. Codec decoding may produce raw
/// bytes on the host; channel interpretation, recipe derivation, bilinear
/// merge, and mip generation remain resident GPU operations.
pub fn load_gpu_maps(
    doc: &Document,
    layer: &Layer,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<GpuMaterialMaps>> {
    let Some(surface) =
        lighting::surface(doc, &layer.id).map(|mut s|{s.maps.suppress_inactive_closed_height();s}).filter(|s| s.enabled && !s.maps.is_empty())
    else {
        return Ok(None);
    };
    load_gpu_maps_for_surface(doc, layer, &surface, time, cancelled)
}

pub(crate) fn load_gpu_maps_for_surface(
    doc: &Document,
    layer: &Layer,
    surface: &lighting::Surface,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<GpuMaterialMaps>> {
    load_gpu_maps_for_surface_impl(doc,layer,surface,time,cancelled,None)
}
pub(crate) fn load_gpu_maps_for_surface_reuse(
    doc:&Document,layer:&Layer,surface:&lighting::Surface,time:Time,cancelled:&dyn Fn()->bool,
    cache:&mut crate::gpu_material_maps::SceneMergeCache,
)->Result<Option<GpuMaterialMaps>>{
    load_gpu_maps_for_surface_impl(doc,layer,surface,time,cancelled,Some(cache))
}
fn load_gpu_maps_for_surface_impl(
    doc: &Document,
    _layer: &Layer,
    surface: &lighting::Surface,
    time: Time,
    cancelled: &dyn Fn() -> bool,
    reuse:Option<&mut crate::gpu_material_maps::SceneMergeCache>,
) -> Result<Option<GpuMaterialMaps>> {
    if !surface.enabled || surface.maps.is_empty() {
        return Ok(None);
    }

    crate::surface_bump::validate_runtime(doc,surface)?;
    surface.mapping.validate()?;
    let mut inputs = Vec::with_capacity(4);
    for (port, id) in [
        ("Roughness", &surface.maps.roughness),
        ("Metallic", &surface.maps.metallic),
        ("Occlusion", &surface.maps.occlusion),
        (if lighting::emission_mask(surface){lighting::EMISSION_MASK_ROLE}else{"Height"}, &surface.maps.height),
    ] {
        if cancelled() {
            return Err(error(
                "CANCELLED",
                "gpu-material-maps",
                "map loading cancelled",
            ));
        }
        let texture = if let Some(id) = id {
            let item = doc
                .assets
                .iter()
                .find(|asset| &asset.id == id)
                .ok_or_else(|| error("MISSING_TEXTURE", id, "Data map missing"))?;
            if let Some(settings) = surface.maps.recipes.get(port) {
                Some(gpu_recipe_texture(
                    doc, item, time, port, settings, false, cancelled,
                )?)
            } else {
                Some(
                    load_gpu_source_cancelable(
                        item,
                        time,
                        crate::gpu_mesh_textures::Interpretation::NumericData,
                        false,
                        cancelled,
                    )?
                    .texture,
                )
            }
        } else if let Some(reference) = surface.maps.workflow.get(port) {
            Some(gpu_workflow_map(doc, reference, port, time, false, cancelled)?)
        } else {
            None
        };
        inputs.push(texture);
    }
    let inputs: [Option<std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>>; 4] =
        inputs.try_into().map_err(|_| {
            error(
                "GPU_MATERIAL_MAP_ERROR",
                "gpu-material-maps",
                "map input count changed",
            )
        })?;
    if inputs.iter().all(Option::is_none) {
        return Ok(None);
    }
    let fallback = [surface.roughness as f32, surface.metallic as f32, 1.0, 1.0];
    let closed=surface.maps.displacement_direction==lighting::DisplacementDirection::ClosedSurfaceNormal;
    let texture = if let Some(reuse)=reuse{
        reuse.merge(inputs,fallback,surface.filter==Filter::Trilinear,closed,cancelled)?
    }else if closed{
        crate::gpu_material_maps::merge_closed_cached(inputs,fallback,surface.filter==Filter::Trilinear,cancelled)?
    }else{
        crate::gpu_material_maps::merge(inputs,fallback,surface.filter==Filter::Trilinear,cancelled)?
    };
    Ok(Some(GpuMaterialMaps {
        texture,
        mapping: surface.mapping.clone(),
    }))
}

/// Dedicated optional optical image atlas. Separate from existing RGBA
/// roughness/metallic/cavity/height data; no allocation for inactive SSS.
pub(crate) fn load_gpu_subsurface_maps(doc:&Document,surface:&lighting::Surface,time:Time,cancelled:&dyn Fn()->bool,reuse:&mut crate::gpu_material_maps::SceneMergeCache)->Result<Option<GpuMaterialMaps>>{
    if !surface.enabled||surface.subsurface==0.||!lighting::subsurface_image_maps(surface){return Ok(None);}
    let load=|role:&str|surface.maps.workflow.get(role).map(|reference|gpu_workflow_map(doc,reference,role,time,false,cancelled)).transpose();
    let strength=load(lighting::SSS_STRENGTH_ROLE)?;
    let tint=load(lighting::SSS_TINT_ROLE)?;
    let texture=reuse.merge_optical(tint,strength,surface.filter==Filter::Trilinear,cancelled)?;
    Ok(Some(GpuMaterialMaps{texture,mapping:surface.mapping.clone()}))
}

// Bounded immutable resident texture cache only for standalone native
// procedural image nodes. Dependency-bearing graph branches still evaluate
// afresh; a pose change alone does not alter this numeric source.
type ProceduralMapCache = std::sync::Mutex<std::collections::VecDeque<(Vec<u8>,std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>,usize)>>;
static PROCEDURAL_MAPS:std::sync::OnceLock<ProceduralMapCache>=std::sync::OnceLock::new();
fn gpu_workflow_map(
    doc: &Document,
    reference: &str,
    destination_role:&str,
    time: Time,
    with_mips: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>> {
    let book=crate::workflows::read_material_book(doc).map_err(|message|error("INVALID_WORKFLOW",reference,&message))?;
    let (workflow,node,port)=crate::workflows::resolve_image_reference(&book,reference).map_err(|message|error("INVALID_REFERENCE",reference,&message))?;
    let effective=crate::material_instance_variation::effective_workflow(doc,workflow,reference)?;
    let workflow=effective.as_ref();
    let node=workflow.nodes.iter().find(|n|n.id==node.id).ok_or_else(||error("INVALID_REFERENCE",reference,"Effective Material node missing"))?;
    if destination_role=="Normal"&&port!="Normal"&&crate::workflows::contains_grid_branch(workflow,&node.id){
        return Err(error("INVALID_REFERENCE",reference,"Grid is scalar; use Texture Maps Normal output"));
    }
    if !crate::workflows::image_source_role_compatible(&port,destination_role){
        return Err(error("INVALID_REFERENCE",reference,"Incompatible typed shader image role"));
    }
    // A direct unchanged native still has precisely the material image extent.
    // Keep the graph reference for edit/Undo provenance, but use the same native
    // source interpretation as the six established material sockets. Rendering
    // an 8x8 still as a 1920x1080 Viewer composition pads it with transparency.
    if matches!(destination_role,crate::lighting::SSS_STRENGTH_ROLE|crate::lighting::SSS_TINT_ROLE|crate::lighting::EMISSION_MASK_ROLE)
        &&port=="Image"&&!node.muted&&matches!(node.kind.as_str(),"object"|"image_generate"|"hdri_generate")
        &&node.instance==crate::workflows::Instance::default()&&!crate::workflows::flux_placeholder(node){
        if let Some(item)=node.item.as_ref().and_then(|id|doc.assets.iter().find(|a|a.id==*id&&a.kind=="image")){
            let interpretation=if destination_role==crate::lighting::SSS_TINT_ROLE{crate::gpu_mesh_textures::Interpretation::Color}else{crate::gpu_mesh_textures::Interpretation::NumericData};
            return Ok(load_gpu_source_profiled_cancelable(doc,item,time,interpretation,with_mips,cancelled)?.texture);
        }
    }
    let node_id=node.id.as_str();let port=port.as_str();
    let canonical=crate::workflows::image_reference(&workflow.id,node_id,port);
    let _evaluation=GpuMapEvaluationGuard::enter(doc,&canonical)?;
    let standalone=port=="Image" && workflow.nodes.iter().find(|n|n.id==node_id)
        .is_some_and(|n|n.inputs.iter().all(Option::is_none)&&n.timeline_inputs.is_empty()&&n.item.is_none()
          && n.motion.is_none()&&n.effect.as_ref().is_some_and(|e|e.expressions.is_empty() && (crate::effects::grid_opaque_mask(e)||matches!(e.kind.as_str(),
             "gradient"|"voronoi"|"turbulence_noise"|"com.aetherflow.builtin.gradient"|"com.aetherflow.builtin.voronoi-noise"|"com.aetherflow.builtin.turbulence-noise"|"com.aetherflow.builtin.fractal-noise"))));
    let key=crate::plugin_api::external_effect_generation().and_then(|registry|{
        let canonical_time=crate::workflows::static_procedural_material_time(doc,workflow,node_id,time,registry);
        if canonical_time.is_some(){crate::profile_capture::count("3D static procedural material time witness",1);}
        let time=canonical_time.unwrap_or(time);
        if standalone {serde_json::to_vec(&(&doc.document_id,workflow,node_id,port,destination_role,time,with_mips,registry)).ok()}
        else {crate::workflows::equivalent_still_map_branch_key(doc,workflow,node_id,port,destination_role,time,with_mips,registry).or_else(||crate::workflows::image_branch_cache_key(doc,workflow,node_id,port,destination_role,time,with_mips,registry))}
    });
    let generation=RECIPE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    if cancelled(){return Err(error("CANCELLED",reference,"Workflow map cancelled"))}
    if let Some(key)=&key{
        if let Ok(mut c)=PROCEDURAL_MAPS.get_or_init(Default::default).lock(){
            if let Some(i)=c.iter().position(|e|&e.0==key){
                let e=c.remove(i).unwrap();let result=e.1.clone();c.push_back(e);
                if crate::gpu_scene::staged_atlas_active(){result.note_stable_atlas_identity("certified-native-workflow-branch",key);}
                crate::profile_capture::count(if standalone{"3D standalone procedural numeric cache hit"}else{"3D rendered shader branch resident cache hit"},1);
                return Ok(result)
            }
        }
    }
    let frame = crate::workflows::evaluate_material_image_branch_gpu_cancelable(
        doc, workflow, node_id, port, time, cancelled,
    )
    .map_err(|message| error("WORKFLOW_EVALUATION", node_id, &message))?;
    if frame.width() == 0 || frame.height() == 0 {
        return Err(error("INVALID_IMAGE", reference, "Workflow map is empty"));
    }
    validate_workflow_image_role(frame.role(),destination_role,reference)?;
    // Base color retains linear premultiplied RGBA. Data roles are explicit:
    // typed maps are raw, Color -> scalar uses straight linear red; Normal
    // uses straight RGB encoding. Numeric map merge already handles alpha.
    let interpretation=if matches!(destination_role,"Image"|crate::lighting::SSS_TINT_ROLE){crate::gpu_mesh_textures::Interpretation::Color}else{crate::gpu_mesh_textures::Interpretation::NumericData};
    let texture=crate::gpu_mesh_textures::copy_frame_to_mesh_texture(
        &frame,
        interpretation,
        with_mips,
    )?;
    if let Some(key)=key{
        if crate::gpu_scene::staged_atlas_active(){texture.note_stable_atlas_identity("certified-native-workflow-branch",&key);}
        if !standalone{crate::profile_capture::count("3D rendered shader branch resident cache miss",1);}
        let bytes=texture.atlas_texel_count().saturating_mul(16);
        // Retained generated maps own their accounted GPU reservation.
        // Do not reserve an unbounded scene cache; use at most one eighth of
        // the real context budget, capped at 256 MiB and 128 entries. If
        // pressure is already high, keep the original 32 MiB bound.
        let budget=texture.context().gpu_resource_usage().ok().map(|u|{
            let r=u.transient_reservations;
            if r.current_bytes>r.budget_limit_bytes.saturating_mul(3)/4{
                (r.budget_limit_bytes/8).min(32*1024*1024) as usize
            }else{(r.budget_limit_bytes/8).min(256*1024*1024) as usize}
        }).unwrap_or(32*1024*1024);
        if bytes<=budget&&!cancelled(){
            if let Ok(mut c)=PROCEDURAL_MAPS.get_or_init(Default::default).lock(){
                if RECIPE_GENERATION.load(std::sync::atomic::Ordering::SeqCst)==generation{
                    while !c.is_empty()&&(c.len()>=128||c.iter().map(|e|e.2).sum::<usize>().saturating_add(bytes)>budget){c.pop_front();}
                    c.push_back((key,texture.clone(),bytes));
                    crate::profile_capture::count("3D shader resident map cache retained bytes",c.iter().map(|e|e.2).sum::<usize>() as u64);
                    crate::profile_capture::count("3D shader resident map cache retained entries",c.len() as u64);
                }
            }
        }
    }
    Ok(texture)
}

pub(crate) fn gpu_texture_metadata(
    time: Time,
    doc: &Document,
    layer: &Layer,
    width: usize,
    height: usize,
    mapping: Mapping,
    with_mips: bool,
) -> Result<Texture> {
    let mut levels = Vec::new();
    let (mut offset, mut mip_width, mut mip_height) = (width.saturating_mul(height), width, height);
    while with_mips && (mip_width > 1 || mip_height > 1) {
        mip_width = (mip_width / 2).max(1);
        mip_height = (mip_height / 2).max(1);
        levels.push([offset, mip_width, mip_height]);
        offset = offset.saturating_add(mip_width.saturating_mul(mip_height));
    }
    let uvs=mapped_coordinates(doc,layer,time,&mapping)?;
    Ok(Texture {
        levels,mapping,width,height,pixels: Vec::new(),uvs,
    })
}

fn gpu_resident_source(
    texture: std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>,
    decoder: &str,
) -> GpuTextureSource {
    GpuTextureSource {
        source_size: [texture.width(), texture.height()],
        texture,
        decoder: decoder.to_owned(),
        pts: None,
        pixel_aspect: 1.,
    }
}

type RecipeTexture = std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>;
type RecipeCache = std::sync::Mutex<Vec<(Vec<u8>, RecipeTexture, usize)>>;
static RECIPE_CACHE: std::sync::OnceLock<RecipeCache> = std::sync::OnceLock::new();
static RECIPE_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(crate) fn purge_recipe_cache() {
    RECIPE_GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Some(c)=PROCEDURAL_MAPS.get(){if let Ok(mut c)=c.lock(){c.clear();}}
    if let Some(c) = RECIPE_CACHE.get() {
        if let Ok(mut c) = c.lock() {
            c.clear();
        }
    }
}
/// Optional still-map residency is subordinate to the unchanged native
/// transient budget. Evict on pressure before its ordinary retry, and do
/// not release a GPU reservation ahead of its tracked queue completion.
pub(crate) fn evict_static_recipe_cache_for_context(context:&std::sync::Arc<crate::gpu_context::GpuContext>)->bool {
    let Some(cache)=RECIPE_CACHE.get() else{return false;};
    let Ok(mut entries)=cache.lock()else{return false;};
    let mut evicted=Vec::new();
    let mut i=0;
    while i<entries.len() {
        if entries[i].1.device_identity()==std::sync::Arc::as_ptr(context)as usize {
            evicted.push(entries.remove(i));
        }else{i+=1;}
    }
    if evicted.is_empty(){return false;}
    RECIPE_GENERATION.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
    drop(entries);
    crate::profile_capture::count("3D still recipe pressure eviction",evicted.len()as u64);
    drop(evicted);
    true
}
/// Under real admission pressure, discard only idle generated shader maps
/// owned by this context. Live draw/material references remain cached and
/// cannot be replaced by a duplicate allocation during an in-flight scene.
/// The native texture's reservation remains charged until its actual queue
/// completion callback; no logical or physical early release.
pub(crate) fn evict_idle_shader_map_cache_for_context(context:&std::sync::Arc<crate::gpu_context::GpuContext>)->bool {
    let Some(cache)=PROCEDURAL_MAPS.get()else{return false;};
    let Ok(mut entries)=cache.try_lock()else{return false;};
    let mut evicted=Vec::new();let mut i=0;
    while i<entries.len(){
        let texture=&entries[i].1;
        if texture.device_identity()==std::sync::Arc::as_ptr(context)as usize&&std::sync::Arc::strong_count(texture)==1{
            evicted.push(entries.remove(i).unwrap());
        }else{i+=1;}
    }
    if evicted.is_empty(){return false;}
    RECIPE_GENERATION.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
    drop(entries);
    crate::profile_capture::count("3D idle shader map pressure eviction entries",evicted.len()as u64);
    crate::profile_capture::count("3D idle shader map pressure eviction bytes",evicted.iter().map(|e|e.2 as u64).sum());
    drop(evicted);true
}
#[cfg_attr(test,test)]
#[cfg_attr(test,ignore="exclusive native GPU: actual cache-owned texture reclamation, live reference and fence accounting")]
#[cfg(any(test,afs_reclaim_qualification))]
pub fn native_idle_shader_cache_pressure_reclaims_only_unused_textures(){
    use crate::{document::Time,gpu_frame::GpuFrame,gpu_mesh_textures::Interpretation,render::Image};
    let context=crate::gpu_context::shared().unwrap();
    let drain=||context.device.poll(wgpu::PollType::Wait{submission_index:None,timeout:Some(std::time::Duration::from_secs(5))}).unwrap();
    purge_recipe_cache();drain();let baseline=context.transient_usage().unwrap().0;
    let frame=GpuFrame::upload_image(&Image{role:crate::render::ImageRole::Color,width:128,height:128,time:Time::new(0,1).unwrap(),pixels:vec![[0.125,0.5,0.75,1.];128*128]},32,true).unwrap();
    let live=crate::gpu_mesh_textures::copy_frame_to_mesh_texture(&frame,Interpretation::Color,false).unwrap();
    let idle=crate::gpu_mesh_textures::copy_frame_to_mesh_texture(&frame,Interpretation::Color,false).unwrap();
    let bytes=128*128*16;let cache=PROCEDURAL_MAPS.get_or_init(Default::default);
    {let mut c=cache.lock().unwrap();c.push_back((b"live-pressure-fixture".to_vec(),live.clone(),bytes));c.push_back((b"idle-pressure-fixture".to_vec(),idle,bytes));}
    drain();let (before,limit,_)=context.transient_usage().unwrap();assert!(before>=baseline+2*bytes as u64);
    assert!(context.reserve_transient(limit+1,"oversized fixture").is_err());
    assert_eq!(cache.lock().unwrap().len(),2);
    let pressure=context.reserve_transient(limit-before+1,"native pressure fixture").unwrap();
    {let c=cache.lock().unwrap();assert_eq!(c.len(),1);assert!(std::sync::Arc::ptr_eq(&c[0].1,&live));}
    drop(pressure);drain();assert_eq!(live.readback_level(0).unwrap(),vec![[0.125,0.5,0.75,1.];128*128]);
    let labels=context.transient_usage_by_label().unwrap();assert_eq!(labels["resident material-map texture"].current_bytes,bytes as u64);assert_eq!(labels["resident material-map texture"].pending_completion_bytes,0);
    purge_recipe_cache();drop(live);drop(frame);drain();assert_eq!(context.transient_usage().unwrap().0,baseline);
}
/// The old 24 MiB cap could never keep a single Full-HD RGBA32F recipe.
/// Admit up to one eighth of the *existing* device transient budget; retain
/// the old cap under pressure. Every entry keeps its real GPU reservation.
fn recipe_cache_limit(used:u64,budget:u64)->usize {
    if used>budget.saturating_mul(3)/4 {
        (budget/8).min(24*1024*1024)as usize
    }else{
        (budget/8).min(128*1024*1024)as usize
    }
}
#[test]
fn still_recipe_cache_bound_respects_real_device_budget() {
    let budget=1024*1024*1024;
    let full_hd=1920*1080*16;
    assert!(recipe_cache_limit(0,budget)>=4*full_hd);
    assert!(recipe_cache_limit(budget-1,budget)<full_hd);
    assert!(recipe_cache_limit(0,32*1024*1024)<=4*1024*1024);
}
fn gpu_recipe_texture(
    doc: &Document,
    item: &crate::document::ProjectItem,
    time: Time,
    port: &str,
    settings: &crate::texture_maps::Settings,
    with_mips: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<RecipeTexture> {
    let generation = RECIPE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-material-maps",
            "map loading cancelled",
        ));
    }
    // Only still raster sources qualify. Graph and moving/video inputs continue
    // through their existing evaluator. File identity catches replacements;
    // the full render-affecting document context (not camera transforms) and
    // recipe parameters keep GPU output invalidation conservative.
    let key = if item.kind == "image" {
        item.path.as_deref().and_then(|path| {
            let ext = std::path::Path::new(path)
                .extension()?
                .to_str()?
                .to_ascii_lowercase();
            if !matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "tif" | "tiff" | "bmp" | "webp" | "exr"
            ) {
                return None;
            }
            let identity = media::gpu_source_cache_key(std::path::Path::new(path)).ok()?;
            let context = crate::gpu_context::shared().ok()?;
            let c = doc.composition();
            serde_json::to_vec(&(
                std::sync::Arc::as_ptr(&context) as usize,
                identity,
                item,
                port,
                settings,
                with_mips,
                c.width,
                c.height,
                &c.working_space,
                &c.coverage,
                c.fps,
                c.scene_samples,
                &doc.required_features,
                &doc.extensions,
            ))
            .ok()
        })
    } else {
        None
    };
    let cache = RECIPE_CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    if let Some(key) = &key {
        if let Ok(mut entries) = cache.lock() {
            if let Some(index) = entries.iter().position(|e| &e.0 == key) {
                let entry = entries.remove(index);
                let found = entry.1.clone();
                entries.push(entry);
                if crate::gpu_scene::staged_atlas_active(){found.note_stable_atlas_identity("certified-native-still-recipe",key);}
                crate::profile_capture::count("3D resident still recipe cache hit",1);
                return Ok(found);
            }
        }
    }
    crate::profile_capture::count("3D resident still recipe cache miss",1);
    let frame = gpu_recipe_frame(doc, item, time, port, settings, cancelled)?;
    let texture = crate::gpu_mesh_textures::copy_frame_to_mesh_texture(
        &frame,
        crate::gpu_mesh_textures::Interpretation::NumericData,
        with_mips,
    )?;
    if let Some(key) = key {
        if crate::gpu_scene::staged_atlas_active(){texture.note_stable_atlas_identity("certified-native-still-recipe",&key);}
        let bytes = texture
            .atlas_texel_count()
            .saturating_mul(16)
            .saturating_add(key.len());
        let limit=texture.context().gpu_resource_usage().ok().map(|usage|{
            let r=usage.transient_reservations;
            recipe_cache_limit(r.current_bytes,r.budget_limit_bytes)
        }).unwrap_or(24*1024*1024);
        if bytes <= limit && !cancelled() {
            if let Ok(mut entries) = cache.lock() {
                if generation == RECIPE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) {
                    while entries.len() >= 16
                        || entries.iter().map(|e| e.2).sum::<usize>() + bytes > limit
                    {
                        entries.remove(0);
                    }
                    entries.push((key, texture.clone(), bytes));
                    crate::profile_capture::count("3D resident still recipe retained bytes",entries.iter().map(|e|e.2).sum::<usize>()as u64);
                }
            }
        }
    }
    Ok(texture)
}

fn gpu_recipe_frame(
    doc: &Document,
    item: &crate::document::ProjectItem,
    time: Time,
    port: &str,
    settings: &crate::texture_maps::Settings,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-material-maps",
            "map loading cancelled",
        ));
    }
    let _evaluation = GpuMapEvaluationGuard::enter(doc, &format!("recipe:{}:{port}", item.id))?;
    let mut restored = doc.clone();
    restored.composition_mut().layer_order = doc
        .composition()
        .layers
        .iter()
        .map(|layer| layer.id.clone())
        .collect();
    let (instance_id, crate::session::Command::ReplaceDocument { document }) =
        crate::editor::instance(&restored, &item.id)?
    else {
        unreachable!()
    };
    let mut isolated = document;
    let composition_id = isolated.composition().id.clone();
    if let Some(graph) = isolated
        .extensions
        .get_mut(crate::node_graph::EXT)
        .and_then(serde_json::Value::as_object_mut)
    {
        graph.remove(&composition_id);
    }
    let source = crate::render::at_time_gpu_layer_subset_cancelable(
        &isolated,
        std::slice::from_ref(&instance_id),
        time,
        1,
        cancelled,
    )?;
    crate::gpu_texture_map::derive(&source, settings, port, cancelled)
}

/// Decode a file-backed mesh map and upload untouched samples for GPU
/// interpretation. Codec decode and raw byte IO stay at the media boundary;
/// pixel conversion and mip generation run on the GPU.
pub fn load_gpu_source(
    item: &crate::document::ProjectItem,
    time: Time,
    interpretation: crate::gpu_mesh_textures::Interpretation,
    with_mips: bool,
) -> Result<GpuTextureSource> {
    load_gpu_source_cancelable(item, time, interpretation, with_mips, &|| false)
}

pub fn load_gpu_source_cancelable(
    item: &crate::document::ProjectItem,
    time: Time,
    interpretation: crate::gpu_mesh_textures::Interpretation,
    with_mips: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuTextureSource> {
    load_gpu_source_with_video_decoder(
        item,
        time,
        interpretation,
        with_mips,
        cancelled,
        |path, time, cancelled| {
            media::decode_gpu_video_source_with_key_cancelable(path, time, cancelled)
        },
    )
}

/// Document-aware color map source. Numeric map consumers deliberately retain
/// the raw channel route; one item can be used for both color and normal data.
pub(crate) fn load_gpu_source_profiled_cancelable(
    doc: &Document,
    item: &crate::document::ProjectItem,
    time: Time,
    interpretation: crate::gpu_mesh_textures::Interpretation,
    with_mips: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuTextureSource> {
    if item.kind=="video"&&interpretation==crate::gpu_mesh_textures::Interpretation::Color&&crate::video_input_color::explicit(doc,&item.id){
        return Err(error("UNSUPPORTED_SOURCE_COLOR",&item.id,"Explicit raw video interpretation as a 3D color map is not yet qualified"));
    }
    if interpretation != crate::gpu_mesh_textures::Interpretation::Color ||
       crate::source_color::interpretation(doc,&item.id) == crate::source_color::Interpretation::Legacy {
        return load_gpu_source_cancelable(item,time,interpretation,with_mips,cancelled);
    }
    let (decoded,key) = crate::source_color::decode_for_item(doc,item,cancelled)?;
    let texture = crate::gpu_mesh_textures::upload_decoded_cached(&key,&decoded,interpretation,with_mips)?;
    if cancelled() {return Err(error("CANCELLED",&item.id,"Profiled texture upload cancelled"));}
    Ok(GpuTextureSource {texture, decoder:"image-rs · interpreted RGB".into(),pts:None,
        source_size:[decoded.width,decoded.height],pixel_aspect:1.0})
}

fn load_gpu_source_with_video_decoder(
    item: &crate::document::ProjectItem,
    time: Time,
    interpretation: crate::gpu_mesh_textures::Interpretation,
    with_mips: bool,
    cancelled: &dyn Fn() -> bool,
    decode_video: impl Fn(
        &std::path::Path,
        Time,
        &dyn Fn() -> bool,
    ) -> Result<(media::DecodedVideoFrame, String)>,
) -> Result<GpuTextureSource> {
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-mesh-texture",
            "texture loading cancelled",
        ));
    }
    let path = item.path.as_deref().ok_or_else(|| {
        error(
            "GPU_SOURCE_UNAVAILABLE",
            &item.id,
            "Texture has no file path",
        )
    })?;
    let path = std::path::Path::new(path);
    let (texture, decoder, pts, source_size, pixel_aspect) = match item.kind.as_str() {
        "image" => {
            let (decoded, key) = media::decode_gpu_source_with_key(path)?;
            if cancelled() {
                return Err(error(
                    "CANCELLED",
                    "gpu-mesh-texture",
                    "texture loading cancelled after image decode",
                ));
            }
            let dimensions = [decoded.width, decoded.height];
            let texture = crate::gpu_mesh_textures::upload_decoded_cached(
                &key,
                &decoded,
                interpretation,
                with_mips,
            )?;
            if cancelled() {
                return Err(error(
                    "CANCELLED",
                    "gpu-mesh-texture",
                    "texture loading cancelled after image upload",
                ));
            }
            (texture, "image-rs".to_owned(), None, dimensions, 1.0)
        }
        "video" => {
            let (frame, key) = decode_video(path, time, cancelled)?;
            if cancelled() {
                return Err(error(
                    "CANCELLED",
                    "gpu-mesh-texture",
                    "texture loading cancelled after video decode",
                ));
            }
            let target = frame.display_size;
            let gpu_frame = if interpretation == crate::gpu_mesh_textures::Interpretation::Color {
                crate::gpu_media::upload_video_frame_cached(
                    &key, &frame, target[0], target[1], frame.pts, 32, true, cancelled,
                )?
            } else {
                crate::gpu_media::upload_video_frame_numeric_cached(
                    &key, &frame, target[0], target[1], frame.pts, 32, true, cancelled,
                )?
            };
            let texture = crate::gpu_mesh_textures::copy_frame_to_mesh_texture(
                &gpu_frame,
                interpretation,
                with_mips,
            )?;
            (
                texture,
                frame.decoder,
                Some(frame.pts),
                frame.full_size,
                frame.pixel_aspect,
            )
        }
        _ => {
            return Err(error(
                "GPU_SOURCE_UNAVAILABLE",
                &item.id,
                "GPU mesh texture upload requires a file-backed raster or video source",
            ));
        }
    };
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-mesh-texture",
            "texture loading cancelled before publishing source",
        ));
    }
    Ok(GpuTextureSource {
        texture,
        decoder,
        pts,
        source_size,
        pixel_aspect,
    })
}

/// Only a verified opaque, direct still-image base map may enter opaque
/// triangle shadow transport. Reuse the same bounded decoder/cached identity
/// used for native upload. Alpha-capable/animated/workflow textures keep their
/// existing conservative exclusion until UV-aware mesh shadow sampling exists.
pub(crate) fn opaque_still_base_for_shadow(
    doc: &Document,
    layer: &Layer,
    cancelled: &dyn Fn() -> bool,
) -> Result<bool> {
    let Some(surface) = lighting::surface(doc, &layer.id).filter(|s| {
        s.enabled && s.transmission == 0. && !s.mapping.has_transparent_border()
            && !s.maps.workflow.contains_key("Image") && !s.maps.recipes.contains_key("Image")
    }) else { return Ok(false); };
    let Some(id) = surface.texture.as_deref() else { return Ok(false); };
    let Some(item) = doc.assets.iter().find(|a| a.id == id && a.kind == "image") else { return Ok(false); };
    let Some(path) = item.path.as_deref() else { return Ok(false); };
    let (decoded, _) = media::decode_gpu_source_with_key_cancelable(std::path::Path::new(path), cancelled)?;
    Ok(decoded.alpha_mode == crate::gpu_media::AlphaMode::Opaque)
}

/// A rendered graph base must prove exact opaque coverage at this source
/// time. Keep the proof weakly tied to the actual resident texture, never a
/// mutable path or graph-node ID. Complex dependency branches cannot be
/// guaranteed one resident evaluation and are rejected for opaque transport.
/// Controller-owned triplanar material uses the same exact graph alpha
/// witness and the real still decode, not the original source layer's
/// authored material or an invented texture proxy.
pub(crate) fn opaque_instance_triplanar_base(doc:&Document,surface:&lighting::Surface,time:Time,resident:bool,cancelled:&dyn Fn()->bool)->Result<bool>{
    if !surface.enabled||surface.transmission!=0.||!surface.mapping.triplanar()||surface.mapping.has_transparent_border(){return Ok(false)}
    if let Some(id)=surface.texture.as_deref(){
        let Some(item)=doc.assets.iter().find(|a|a.id==id&&a.kind=="image")else{return Ok(false)};
        return opaque_direct_still_for_secondary(item,cancelled);
    }
    let Some(reference)=surface.maps.workflow.get("Image")else{return Ok(false)};
    opaque_workflow_base(doc,reference,time,resident,true,cancelled)
}

pub(crate) fn opaque_triplanar_base(doc:&Document,layer:&Layer,time:Time,resident:bool,cancelled:&dyn Fn()->bool)->Result<bool>{
    let Some(surface)=lighting::surface(doc,&layer.id) else{return Ok(false)};
    if lighting::scalar_triplanar_height(&surface){
        // Absence of a color texture is an actual opaque scalar material,
        // not an invented opacity proof for a missing image.
        return Ok(layer.scene_3d&&layer.opacity==1.&&layer.extrusion.is_none()&&layer.masks.is_empty()&&layer.matte.is_none()&&layer.effects.iter().all(|e|!e.enabled)&&layer.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"&&a.color_linear[3]==1.)))
    }
    let Some(reference)=surface.maps.workflow.get("Image") else{return opaque_still_base_for_shadow(doc,layer,cancelled)};
    if !surface.mapping.triplanar()||surface.mapping.has_transparent_border(){return Ok(false)};
    opaque_workflow_base(doc,reference,time,resident,true,cancelled)
}

/// UV graph albedo participates in opaque direct shadows only after the
/// same exact resident/CPU alpha witness as triplanar. This is not an
/// admission to arbitrary mapped-secondary reflection/GI material shading.
pub(crate) fn opaque_uv_graph_base_for_shadow(doc:&Document,layer:&Layer,time:Time,resident:bool,cancelled:&dyn Fn()->bool)->Result<bool>{
    let Some(surface)=lighting::surface(doc,&layer.id).filter(|s|s.enabled&&s.transmission==0.
        &&!s.mapping.triplanar()&&!s.mapping.has_transparent_border())else{return Ok(false)};
    let Some(reference)=surface.maps.workflow.get("Image")else{return Ok(false)};
    opaque_workflow_base(doc,reference,time,resident,false,cancelled)
}

fn opaque_workflow_base(doc:&Document,reference:&str,time:Time,resident:bool,strict_triplanar:bool,cancelled:&dyn Fn()->bool)->Result<bool>{
    let book=crate::workflows::read_material_book(doc).map_err(|e|error("INVALID_WORKFLOW",reference,&e))?;
    let (workflow,node,port)=crate::workflows::resolve_image_reference(&book,reference).map_err(|e|error("INVALID_REFERENCE",reference,&e))?;
    let effective=crate::material_instance_variation::effective_workflow(doc,workflow,reference)?;
    let workflow=effective.as_ref();
    let node=workflow.nodes.iter().find(|n|n.id==node.id).ok_or_else(||error("INVALID_REFERENCE",reference,"Effective Material node missing"))?;
    let registry=crate::plugin_api::external_effect_generation().unwrap_or(0);
    if crate::workflows::image_branch_cache_key(doc,workflow,&node.id,&port,"Image",time,false,registry).is_none(){
        return if strict_triplanar{Err(error("UNSUPPORTED_MATERIAL",reference,"Triplanar rendered albedo needs a bounded deterministic image/effect/composition dependency branch"))}else{Ok(false)};
    }
    if !resident{
        return Ok(workflow_image(doc,reference,"Image",time)?.pixels.iter().all(|p|p[3]==1.));
    }
    let texture=gpu_workflow_map(doc,reference,"Image",time,false,cancelled)?;
    type Proof=(std::sync::Weak<crate::gpu_mesh_textures::GpuMeshTexture>,bool);
    static PROOFS:std::sync::OnceLock<std::sync::Mutex<std::collections::VecDeque<Proof>>>=std::sync::OnceLock::new();
    let cache=PROOFS.get_or_init(Default::default);
    if let Some(proof)=cache.lock().unwrap().iter().find_map(|(weak,v)|weak.upgrade().filter(|t|std::sync::Arc::ptr_eq(t,&texture)).map(|_|*v)){return Ok(proof);}
    if cancelled(){return Err(error("CANCELLED",reference,"Triplanar opacity proof cancelled"));}
    let opaque=texture.opaque_alpha(cancelled)?;
    if cancelled(){return Err(error("CANCELLED",reference,"Triplanar opacity proof cancelled"));}
    let mut proofs=cache.lock().unwrap();proofs.retain(|(weak,_)|weak.strong_count()>0);if proofs.len()>=16{proofs.pop_front();}proofs.push_back((std::sync::Arc::downgrade(&texture),opaque));
    crate::profile_capture::count(if strict_triplanar{"3D triplanar rendered base opacity proof"}else{"3D UV graph base opacity proof"},1);
    Ok(opaque)
}

pub(crate) fn opaque_base_for_subsurface(doc:&Document,surface:&lighting::Surface,time:Time,resident:bool,cancelled:&dyn Fn()->bool)->Result<bool>{
    if !lighting::subsurface_maps_compatible(surface){return Ok(false);}
    if let Some(reference)=surface.maps.workflow.get("Image"){return opaque_workflow_base(doc,reference,time,resident,surface.mapping.triplanar(),cancelled);}
    if surface.maps.recipes.contains_key("Image"){return Ok(false);}
    let Some(id)=surface.texture.as_deref()else{return Ok(true)};
    let Some(item)=doc.assets.iter().find(|a|a.id==id&&a.kind=="image")else{return Ok(false)};
    opaque_direct_still_for_secondary(item,cancelled)
}

pub(crate) fn opaque_base_for_emission_mask(doc:&Document,surface:&lighting::Surface,time:Time,resident:bool,cancelled:&dyn Fn()->bool)->Result<bool>{
    if !lighting::emission_mask_compatible(surface){return Ok(false)}
    if let Some(reference)=surface.maps.workflow.get("Image"){return opaque_workflow_base(doc,reference,time,resident,surface.mapping.triplanar(),cancelled);}
    opaque_base_for_mapped_secondary(doc,surface,cancelled)
}
pub(crate) fn opaque_base_for_mapped_secondary(doc:&Document,surface:&lighting::Surface,cancelled:&dyn Fn()->bool)->Result<bool>{
    if surface.mapping.has_transparent_border()||surface.maps.workflow.contains_key("Image"){return Ok(false)}
    let Some(id)=surface.texture.as_deref()else{return Ok(true)};
    let Some(item)=doc.assets.iter().find(|a|a.id==id&&a.kind=="image")else{return Ok(false)};
    opaque_direct_still_for_secondary(item,cancelled)
}

/// Proof of fully opaque still-image coverage for a direct 3D plane.
/// Do not promote alpha-bearing footage, transparent borders or arbitrary
/// composited source frames to opaque secondary-ray geometry. Alpha-capable
/// stills are admitted only after checking every raw alpha sample. Cache the
/// result by the actual decoded source identity, not by the mutable file path.
pub(crate) fn opaque_direct_still_for_secondary(item:&crate::document::ProjectItem,
    cancelled:&dyn Fn()->bool)->Result<bool>{
    if item.kind!="image"{return Ok(false);}
    let Some(path)=item.path.as_deref()else{return Ok(false)};
    let (r,key)=media::decode_gpu_source_with_key_cancelable(std::path::Path::new(path),cancelled)?;
    use crate::gpu_media::{AlphaMode,ChannelOrder};
    if r.alpha_mode==AlphaMode::Opaque{return Ok(true);}
    if r.alpha_mode!=AlphaMode::Straight||r.channel_order!=ChannelOrder::Native||!matches!(r.channels,2|4){return Ok(false);}
    static PROOFS:std::sync::OnceLock<std::sync::Mutex<std::collections::VecDeque<(String,bool)>>> = std::sync::OnceLock::new();
    let cache=PROOFS.get_or_init(||std::sync::Mutex::new(std::collections::VecDeque::new()));
    if let Some(value)=cache.lock().unwrap().iter().find(|(k,_)|k==&key).map(|(_,v)|*v){return Ok(value);}
    let bytes=(r.sample_bits/8) as usize;
    if !matches!(bytes,1|2|4){return Ok(false);}
    let stride=bytes*r.channels as usize;
    let mut opaque=true;
    for (i,pixel) in r.bytes.chunks_exact(stride).enumerate(){
        if i%65536==0&&cancelled(){return Err(error("CANCELLED",&item.id,"Opaque still alpha proof cancelled"));}
        let a=&pixel[stride-bytes..];
        if !(match bytes{1=>a[0]==255,2=>a==[255,255],4=>f32::from_ne_bytes(a.try_into().unwrap())==1.,_=>false}){
            opaque=false;break;
        }
    }
    let mut cache=cache.lock().unwrap();
    if cache.len()>=64{cache.pop_front();}
    cache.push_back((key,opaque));Ok(opaque)
}

/// CPU secondary reference for the same native direct-still plane UVs and
/// source-color interpretation used by the resident visible plane renderer.
pub(crate) fn direct_still_secondary_texture(doc:&Document,item:&crate::document::ProjectItem,time:Time)->Result<Texture>{
    let raster=crate::source_color::reference_raster(doc,item,time,None)?;
    Ok(Texture{levels:vec![],mapping:Mapping::default(),width:raster.width as usize,height:raster.height as usize,
        pixels:linear_pixels(&raster),uvs:std::sync::Arc::new(vec![
            Some([[0.,1.],[1.,1.],[1.,0.]]),Some([[0.,1.],[1.,0.],[0.,0.]])
        ])})
}

/// Load a base-color map as GPU data plus CPU-only sampling metadata. File
/// sources decode raw samples; workflow image branches stay resident through
/// evaluation and mip generation. The returned `Texture` has no pixel payload
/// and must only enter a renderer path that uploads the resident source.
pub(crate) fn load_gpu_base_source(
    doc: &Document,
    layer: &Layer,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<(Texture, GpuTextureSource)>> {
    let Some(surface) = lighting::surface(doc, &layer.id).filter(|surface| surface.enabled) else {
        return Ok(None);
    };
    load_gpu_base_source_for_surface(doc, layer, &surface, time, cancelled)
}

pub(crate) fn load_gpu_base_source_for_surface(
    doc: &Document,
    layer: &Layer,
    surface: &lighting::Surface,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<(Texture, GpuTextureSource)>> {
    if !surface.enabled {
        return Ok(None);
    }

    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-mesh-texture",
            "texture loading cancelled",
        ));
    }
    surface.mapping.validate()?;
    let with_mips = surface.filter == Filter::Trilinear;
    if let Some(id) = surface.texture.as_ref() {
        let Some(item) = doc.assets.iter().find(|asset| &asset.id == id) else {
            return Err(error("MISSING_TEXTURE", id, "Image item missing"));
        };
        if !matches!(item.kind.as_str(), "image" | "video") {
            return Err(error(
                "GPU_UNSUPPORTED",
                id,
                "resident mesh base maps require a file-backed image or video source",
            ));
        }
        let source = load_gpu_source_profiled_cancelable(
            doc, item,
            time,
            crate::gpu_mesh_textures::Interpretation::Color,
            with_mips,
            cancelled,
        )?;
        let metadata = gpu_texture_metadata(
            time,
            doc,
            layer,
            source.texture.width() as usize,
            source.texture.height() as usize,
            surface.mapping.clone(),
            with_mips,
        )?;
        return Ok(Some((metadata, source)));
    }
    if let Some(reference) = surface.maps.workflow.get("Image") {
        let texture = gpu_workflow_map(doc, reference, "Image", time, with_mips, cancelled)?;
        let metadata = gpu_texture_metadata(
            time,
            doc,
            layer,
            texture.width() as usize,
            texture.height() as usize,
            surface.mapping.clone(),
            with_mips,
        )?;
        return Ok(Some((
            metadata,
            gpu_resident_source(texture, "workflow-gpu"),
        )));
    }
    Ok(None)
}

/// Load a normal image as numeric GPU data. File-backed sources, workflows,
/// and recipes stay resident through channel interpretation and mip generation.
pub(crate) fn load_gpu_normal_source(
    doc: &Document,
    layer: &Layer,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<(Texture, GpuTextureSource)>> {
    let Some(surface) = lighting::surface(doc, &layer.id).filter(|surface| surface.enabled) else {
        return Ok(None);
    };
    load_gpu_normal_source_for_surface(doc, layer, &surface, time, cancelled)
}

pub(crate) fn load_gpu_normal_source_for_surface(
    doc: &Document,
    layer: &Layer,
    surface: &lighting::Surface,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<(Texture, GpuTextureSource)>> {
    if !surface.enabled {
        return Ok(None);
    }

    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-mesh-texture",
            "normal map loading cancelled",
        ));
    }
    surface.mapping.validate()?;
    let with_mips = surface.filter == Filter::Trilinear;
    if let Some(id) = &surface.maps.normal {
        let item = doc
            .assets
            .iter()
            .find(|asset| &asset.id == id)
            .ok_or_else(|| error("MISSING_TEXTURE", id, "Normal map missing"))?;
        let source = if let Some(settings) = surface.maps.recipes.get("Normal") {
            let texture =
                gpu_recipe_texture(doc, item, time, "Normal", settings, with_mips, cancelled)?;
            gpu_resident_source(texture, "recipe-gpu")
        } else if matches!(item.kind.as_str(), "image" | "video") {
            load_gpu_source_cancelable(
                item,
                time,
                crate::gpu_mesh_textures::Interpretation::NumericData,
                with_mips,
                cancelled,
            )?
        } else {
            return Err(error(
                "GPU_UNSUPPORTED",
                &item.id,
                "resident mesh normal maps require a file-backed image or video source, a recipe, or a workflow",
            ));
        };
        let metadata = gpu_texture_metadata(
            time,
            doc,
            layer,
            source.texture.width() as usize,
            source.texture.height() as usize,
            surface.mapping.clone(),
            with_mips,
        )?;
        return Ok(Some((metadata, source)));
    }
    if let Some(reference) = surface.maps.workflow.get("Normal") {
        let texture = gpu_workflow_map(doc, reference, "Normal", time, with_mips, cancelled)?;
        let metadata = gpu_texture_metadata(
            time,
            doc,
            layer,
            texture.width() as usize,
            texture.height() as usize,
            surface.mapping.clone(),
            with_mips,
        )?;
        return Ok(Some((
            metadata,
            gpu_resident_source(texture, "workflow-gpu"),
        )));
    }
    Ok(None)
}
fn validate_workflow_image_role(role:crate::render::ImageRole,destination:&str,reference:&str)->Result<()>{
    use crate::render::ImageRole;
    let valid=match destination{
        "Image"|crate::lighting::SSS_STRENGTH_ROLE|crate::lighting::SSS_TINT_ROLE|crate::lighting::EMISSION_MASK_ROLE=>role==ImageRole::Color,
        "Normal"=>matches!(role,ImageRole::Color|ImageRole::Normal),
        "Roughness"=>matches!(role,ImageRole::Color|ImageRole::Roughness),
        "Metallic"=>matches!(role,ImageRole::Color|ImageRole::Metallic),
        "Height"=>matches!(role,ImageRole::Color|ImageRole::Height),
        "Occlusion"=>matches!(role,ImageRole::Color|ImageRole::Occlusion),
        _=>false,
    };
    if valid{Ok(())}else{Err(error("INVALID_IMAGE_ROLE",reference,"Shader image branch role does not match destination material socket"))}
}
fn workflow_image(doc:&Document,reference:&str,destination:&str,time:Time)->Result<crate::render::Image>{
    let book=crate::workflows::read(doc).map_err(|e|error("INVALID_WORKFLOW",reference,&e))?;
    let (workflow,node,port)=crate::workflows::resolve_image_reference(&book,reference).map_err(|e|error("INVALID_REFERENCE",reference,&e))?;
    let effective=crate::material_instance_variation::effective_workflow(doc,workflow,reference)?;
    let workflow=effective.as_ref();
    let node=workflow.nodes.iter().find(|n|n.id==node.id).ok_or_else(||error("INVALID_REFERENCE",reference,"Effective Material node missing"))?;
    if !crate::workflows::image_source_role_compatible(&port,destination){return Err(error("INVALID_REFERENCE",reference,"Incompatible typed shader image role"));}
    let canonical=crate::workflows::image_reference(&workflow.id,&node.id,&port);
    let _evaluation=GpuMapEvaluationGuard::enter(doc,&canonical)?;
    let image=crate::workflows::evaluate_image_branch(doc,workflow,&node.id,&port,time).map_err(|e|error("WORKFLOW_EVALUATION",&node.id,&e))?;
    validate_workflow_image_role(image.role,destination,reference)?;
    Ok(image)
}
pub fn load(doc: &Document, layer: &Layer, time: Time) -> Result<Option<Texture>> {
    let Some(surface) = lighting::surface(doc, &layer.id).filter(|s| s.enabled) else {
        return Ok(None);
    };
    load_for_surface(doc, layer, &surface, time)
}

pub(crate) fn load_for_surface(
    doc: &Document,
    layer: &Layer,
    surface: &lighting::Surface,
    time: Time,
) -> Result<Option<Texture>> {
    if !surface.enabled {
        return Ok(None);
    }

    let workflow = surface.maps.workflow.get("Image").cloned();
    let Some(id) = surface.texture.as_ref() else {
        let Some(reference) = workflow else {
            return Ok(None);
        };
        let image = workflow_image(doc, &reference, "Image", time)?;
        let mut texture = Texture {
            levels: vec![],
            mapping: surface.mapping.clone(),
            width: image.width as usize,
            height: image.height as usize,
            pixels: image.pixels,
            uvs: mapped_coordinates(doc,layer,time,&surface.mapping)?,
        };
        if surface.filter == Filter::Trilinear {
            texture.build_mips();
        }
        return Ok(Some(texture));
    };
    let image = doc
        .assets
        .iter()
        .find(|a| &a.id == id)
        .ok_or_else(|| error("MISSING_TEXTURE", id, "Image item missing"))?;
    let uvs = mapped_coordinates(doc,layer,time,&surface.mapping)?;
    let raster = crate::source_color::reference_raster(doc, image, time, None)?;
    let mut texture = Texture {
        levels: vec![],
        mapping: surface.mapping.clone(),
        width: raster.width as usize,
        height: raster.height as usize,
        pixels: linear_pixels(&raster),
        uvs,
    };
    if surface.filter == Filter::Trilinear {
        texture.build_mips();
    }
    Ok(Some(texture))
}
fn mapped_coordinates(doc:&Document,layer:&Layer,time:Time,mapping:&Mapping)->Result<std::sync::Arc<media::CornerUvs>>{
    // No UV lookup, no generated/baked chart. Geometry producer owns local
    // vertex coordinates and normals for this projection.
    if mapping.triplanar(){
        static EMPTY:std::sync::OnceLock<std::sync::Arc<media::CornerUvs>>=std::sync::OnceLock::new();
        return Ok(EMPTY.get_or_init(||std::sync::Arc::new(Vec::new())).clone());
    }
    coordinates(doc,layer,time)
}
pub(crate) fn coordinates(doc: &Document, layer: &Layer, time: Time) -> Result<std::sync::Arc<media::CornerUvs>> {
    if layer.extrusion.is_some() {
        return crate::text3d::texture_coordinates(doc, layer);
    }
    let source = layer
        .source
        .as_ref()
        .and_then(|id| doc.assets.iter().find(|a| &a.id == id))
        .ok_or_else(|| error("MISSING_MEDIA", &layer.id, "Mesh source missing"))?;
    if layer.scene_3d && source.kind == "image" {
        return Ok(std::sync::Arc::new(vec![
            Some([[0., 1.], [1., 1.], [1., 0.]]),
            Some([[0., 1.], [1., 0.], [0., 0.]]),
        ]));
    }
    let uvs = if let Some(primitive) = &source.primitive {
        if let Some(g)=&primitive.geometry {crate::geometry::evaluate(doc,g,time)?.uvs.clone()}
        else {crate::primitives::texture_coordinates(primitive)?}
    } else {
        let path = source
            .path
            .as_deref()
            .ok_or_else(|| error("MISSING_MEDIA", &layer.id, "OBJ source missing"))?;
        media::mesh_uvs(std::path::Path::new(path))?
    };
    if uvs.iter().any(Option::is_none) {
        return Err(error(
            "MISSING_UV",
            &layer.id,
            "Every textured triangle needs complete OBJ UV coordinates",
        ));
    }
    crate::uv_placement::apply(doc,layer,uvs)
}
/// Scalar maps use numeric red-channel data, never display-linearized color.
/// Undo the existing high-bit PNG transfer without quantizing back to eight bits.
pub fn data_pixels(raster: &media::Raster, exr: bool) -> Vec<[f32; 4]> {
    #[cfg(test)]
    CPU_TEXTURE_PIXEL_WORK.with(|count| {
        count.set(
            count
                .get()
                .saturating_add(raster.width as u64 * raster.height as u64),
        );
    });
    (0..raster.width as usize * raster.height as usize)
        .map(|i| {
            let mut p = if let Some(values) = &raster.linear {
                values[i]
            } else {
                std::array::from_fn(|j| raster.rgba[i * 4 + j] as f32 / 255.)
            };
            if raster.linear.is_some() && !exr {
                for v in &mut p[..3] {
                    *v = if *v <= 0.0031308 {
                        12.92 * *v
                    } else {
                        1.055 * v.powf(1. / 2.4) - 0.055
                    };
                }
            }
            p[3] = 1.;
            p
        })
        .collect()
}
fn map_image(
    doc: &Document,
    item: &crate::document::ProjectItem,
    time: Time,
    surface: &lighting::Surface,
    port: &str,
) -> Result<crate::render::Image> {
    if let Some(settings) = surface.maps.recipes.get(port) {
        let mut restored = doc.clone();
        restored.composition_mut().layer_order = doc
            .composition()
            .layers
            .iter()
            .map(|l| l.id.clone())
            .collect();
        let (
            id,
            crate::session::Command::ReplaceDocument {
                document: mut isolated,
            },
        ) = crate::editor::instance(&restored, &item.id)?
        else {
            unreachable!()
        };
        let cid = isolated.composition().id.clone();
        if let Some(graph) = isolated
            .extensions
            .get_mut(crate::node_graph::EXT)
            .and_then(serde_json::Value::as_object_mut)
        {
            graph.remove(&cid);
        }
        isolated.composition_mut().layer_order = vec![id];
        let image = crate::render::at_time_inner(&isolated, time, 1)?;
        crate::texture_maps::derive(&image, settings, port)
    } else {
        let raster = media::raster(item, time)?;
        let exr = item.path.as_ref().is_some_and(|p| {
            std::path::Path::new(p)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exr"))
        });
        Ok(crate::render::Image {
            time,
            width: raster.width,
            height: raster.height,
            pixels: data_pixels(&raster, exr),
            role: crate::render::ImageRole::Color,
        })
    }
}
/// Normal RGB is numeric data; alpha never attenuates the normal.
pub fn load_normal(doc: &Document, layer: &Layer, time: Time) -> Result<Option<Texture>> {
    let Some(surface) = lighting::surface(doc, &layer.id).filter(|s| s.enabled) else {
        return Ok(None);
    };
    load_normal_for_surface(doc, layer, &surface, time)
}

pub(crate) fn load_normal_for_surface(
    doc: &Document,
    layer: &Layer,
    surface: &lighting::Surface,
    time: Time,
) -> Result<Option<Texture>> {
    if !surface.enabled {
        return Ok(None);
    }

    if let Some(reference)=surface.maps.workflow.get("Normal").filter(|_|surface.maps.normal.is_none()){
        let image=workflow_image(doc,reference,"Normal",time)?;
        let mut texture=Texture{levels:vec![],mapping:surface.mapping.clone(),width:image.width as usize,height:image.height as usize,pixels:image.pixels,
            uvs:mapped_coordinates(doc,layer,time,&surface.mapping)?};
        if surface.filter==Filter::Trilinear{texture.build_mips();}
        return Ok(Some(texture));
    }
    let Some(id) = &surface.maps.normal else {
        return Ok(None);
    };
    let item = doc
        .assets
        .iter()
        .find(|a| &a.id == id)
        .ok_or_else(|| error("MISSING_TEXTURE", id, "Normal map missing"))?;
    let raster = map_image(doc, item, time, &surface, "Normal")?;
    let mut texture = Texture {
        levels: vec![],
        mapping: surface.mapping.clone(),
        width: raster.width as usize,
        height: raster.height as usize,
        pixels: raster.pixels,
        uvs: mapped_coordinates(doc,layer,time,&surface.mapping)?,
    };
    if surface.filter == Filter::Trilinear {
        texture.build_mips();
    }
    Ok(Some(texture))
}
pub fn load_maps(doc: &Document, layer: &Layer, time: Time) -> Result<Option<Texture>> {
    let Some(surface) =
        lighting::surface(doc, &layer.id).map(|mut s|{s.maps.suppress_inactive_closed_height();s}).filter(|s| s.enabled && !s.maps.is_empty())
    else {
        return Ok(None);
    };
    load_maps_for_surface(doc, layer, &surface, time)
}

pub(crate) fn load_maps_for_surface(
    doc: &Document,
    layer: &Layer,
    surface: &lighting::Surface,
    time: Time,
) -> Result<Option<Texture>> {
    if !surface.enabled || surface.maps.is_empty() {
        return Ok(None);
    }

    crate::surface_bump::validate_runtime(doc,surface)?;
    let uvs = mapped_coordinates(doc,layer,time,&surface.mapping)?;
    let mut inputs = Vec::new();
    for (port, id) in [
        ("Roughness", &surface.maps.roughness),
        ("Metallic", &surface.maps.metallic),
        ("Occlusion", &surface.maps.occlusion),
        ("Height", &surface.maps.height),
    ] {
        inputs.push(if let Some(id) = id {
            let item = doc
                .assets
                .iter()
                .find(|a| &a.id == id)
                .ok_or_else(|| error("MISSING_TEXTURE", id, "Data map missing"))?;
            let raster = map_image(doc, item, time, &surface, port)?;
            Some(Texture {
                levels: vec![],
                mapping: Default::default(),
                width: raster.width as usize,
                height: raster.height as usize,
                pixels: raster.pixels,
                uvs: uvs.clone(),
            })
        } else if let Some(reference) = surface.maps.workflow.get(port) {
            let image = workflow_image(doc, reference, port, time)?;
            Some(Texture {
                levels: vec![],
                mapping: Default::default(),
                width: image.width as usize,
                height: image.height as usize,
                pixels: image.pixels,
                uvs: uvs.clone(),
            })
        } else {
            None
        });
    }
    let width = inputs.iter().flatten().map(|t| t.width).max().unwrap_or(1);
    let height = inputs.iter().flatten().map(|t| t.height).max().unwrap_or(1);
    // Preserve the legacy opaque alpha for material data textures when no
    // height map is connected. Height occupies channel four only when it is
    // authored, so existing roughness/metallic/occlusion consumers retain
    // their previous [.., 1] contract.
    let fallback = [surface.roughness as f32, surface.metallic as f32, 1., 1.];
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let uv = [
                (x as f64 + 0.5) / width as f64,
                1. - (y as f64 + 0.5) / height as f64,
            ];
            let mut p = [1.; 4];
            for i in 0..4 {
                p[i] = inputs[i]
                    .as_ref()
                    .map_or(fallback[i], |t| t.sample(uv)[0].clamp(0., 1.));
            }
            pixels.push(p);
        }
    }
    let mut texture = Texture {
        levels: vec![],
        mapping: surface.mapping.clone(),
        width,
        height,
        pixels,
        uvs,
    };
    if surface.filter == Filter::Trilinear {
        texture.build_mips();
    }
    Ok(Some(texture))
}
pub fn linear_pixels(raster: &media::Raster) -> Vec<[f32; 4]> {
    #[cfg(test)]
    CPU_TEXTURE_PIXEL_WORK.with(|count| {
        count.set(
            count
                .get()
                .saturating_add(raster.width as u64 * raster.height as u64),
        );
    });
    (0..raster.width as usize * raster.height as usize)
        .map(|i| {
            let mut p = if let Some(linear) = &raster.linear {
                linear[i]
            } else {
                let p = &raster.rgba[i * 4..i * 4 + 4];
                let convert = |b: u8| {
                    let v = b as f32 / 255.;
                    if v <= 0.04045 {
                        v / 12.92
                    } else {
                        ((v + 0.055) / 1.055).powf(2.4)
                    }
                };
                [
                    convert(p[0]),
                    convert(p[1]),
                    convert(p[2]),
                    p[3] as f32 / 255.,
                ]
            };
            p[3] = p[3].clamp(0., 1.);
            for j in 0..3 {
                p[j] *= p[3];
            }
            p
        })
        .collect()
}
impl Texture {
    /// OBJ origin bottom-left; image origin top-left. Clamp-to-edge, bilinear.
    pub fn sample(&self, uv: [f64; 2]) -> [f32; 4] {
        self.sample_lod(uv, 0.)
    }
    pub fn level(&self, index: usize) -> [usize; 3] {
        if index == 0 {
            [0, self.width, self.height]
        } else {
            self.levels[index - 1]
        }
    }
    pub fn build_mips(&mut self) {
        self.pixels.truncate(self.width * self.height);
        self.levels.clear();
        let (mut offset, mut w, mut h) = (0, self.width, self.height);
        while w > 1 || h > 1 {
            let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
            let next = self.pixels.len();
            #[cfg(test)]
            CPU_TEXTURE_PIXEL_WORK.with(|count| {
                count.set(count.get().saturating_add(nw as u64 * nh as u64));
            });
            for y in 0..nh {
                for x in 0..nw {
                    let (x0, x1) = (
                        x as f64 * w as f64 / nw as f64,
                        (x + 1) as f64 * w as f64 / nw as f64,
                    );
                    let (y0, y1) = (
                        y as f64 * h as f64 / nh as f64,
                        (y + 1) as f64 * h as f64 / nh as f64,
                    );
                    let mut sum = [0f64; 4];
                    for sy in y0.floor() as usize..y1.ceil() as usize {
                        for sx in x0.floor() as usize..x1.ceil() as usize {
                            let weight = (x1.min((sx + 1) as f64) - x0.max(sx as f64))
                                * (y1.min((sy + 1) as f64) - y0.max(sy as f64));
                            let pixel = self.pixels[offset + sy.min(h - 1) * w + sx.min(w - 1)];
                            for i in 0..4 {
                                sum[i] += pixel[i] as f64 * weight;
                            }
                        }
                    }
                    self.pixels
                        .push(sum.map(|v| (v / ((x1 - x0) * (y1 - y0))) as f32));
                }
            }
            self.levels.push([next, nw, nh]);
            offset = next;
            w = nw;
            h = nh;
        }
    }
    /// Perspective-correct screen derivatives; isotropic footprint in image pixels.
    pub fn lod(&self, screen: [[f64; 3]; 3], coords: [[f64; 2]; 3], weights: [f64; 3]) -> f64 {
        if self.levels.is_empty() {
            return 0.;
        }
        let area = (screen[1][0] - screen[0][0]) * (screen[2][1] - screen[0][1])
            - (screen[1][1] - screen[0][1]) * (screen[2][0] - screen[0][0]);
        let z: f64 = (0..3).map(|i| weights[i] * screen[i][2]).sum();
        let uv: [f64; 2] = std::array::from_fn(|j| {
            (0..3)
                .map(|i| weights[i] * screen[i][2] * coords[i][j])
                .sum::<f64>()
                / z
        });
        let mut rho = 1f64;
        for axis in 0..2 {
            let dw = if axis == 0 {
                [
                    (screen[1][1] - screen[2][1]) / area,
                    (screen[2][1] - screen[0][1]) / area,
                    (screen[0][1] - screen[1][1]) / area,
                ]
            } else {
                [
                    (screen[2][0] - screen[1][0]) / area,
                    (screen[0][0] - screen[2][0]) / area,
                    (screen[1][0] - screen[0][0]) / area,
                ]
            };
            let dz: f64 = (0..3).map(|i| dw[i] * screen[i][2]).sum();
            let derivative: [f64; 2] = std::array::from_fn(|j| {
                let dq: f64 = (0..3).map(|i| dw[i] * screen[i][2] * coords[i][j]).sum();
                (dq - uv[j] * dz) / z
            });
            let derivative = self.mapping.linear(derivative);
            rho = rho.max((derivative[0]*self.width as f64).hypot(derivative[1]*self.height as f64));
        }
        rho.log2().clamp(0., self.levels.len() as f64)
    }
    pub fn sample_lod(&self, uv: [f64; 2], lod: f64) -> [f32; 4] {
        let lod = lod.clamp(0., self.levels.len() as f64);
        let lo = lod.floor() as usize;
        let a = self.sample_level(uv, lo);
        let b = self.sample_level(uv, (lo + 1).min(self.levels.len()));
        let fraction = (lod - lo as f64) as f32;
        let mut p: [f32; 4] = std::array::from_fn(|i| a[i] * (1. - fraction) + b[i] * fraction);
        if p[3] > 1e-8 {
            for i in 0..3 {
                p[i] /= p[3];
            }
        } else {
            p = [0.; 4];
        }
        p
    }
    /// Packed scalar material data is not premultiplied color. Alpha
    /// contains independent Height, including zero; do not divide RGB.
    pub fn sample_numeric_lod(&self,uv:[f64;2],lod:f64)->[f32;4]{
        let lod=lod.clamp(0.,self.levels.len() as f64);
        let lo=lod.floor() as usize;
        let a=self.sample_level(uv,lo);
        let b=self.sample_level(uv,(lo+1).min(self.levels.len()));
        let fraction=(lod-lo as f64) as f32;
        std::array::from_fn(|i|a[i]*(1.-fraction)+b[i]*fraction)
    }
    fn sample_level(&self, uv: [f64; 2], level: usize) -> [f32; 4] {
        let [offset, width, height] = self.level(level);
        if !self.mapping.covered(uv) {return [0.;4];}
        let uv = self.mapping.phase(self.mapping.transform(uv));
        let x = uv[0] * width as f64 - 0.5;
        let y = (1. - uv[1]) * height as f64 - 0.5;
        let ix = x.floor() as i64;
        let iy = y.floor() as i64;
        let fx = (x - ix as f64) as f32;
        let fy = (y - iy as f64) as f32;
        let index = |i: i64, n: usize, axis: usize| match self.mapping.edge(axis) {
            Address::Clamp => Some(i.clamp(0, n as i64 - 1) as usize),
            Address::Repeat => Some(i.rem_euclid(n as i64) as usize),
            Address::Transparent => (0..n as i64).contains(&i).then_some(i as usize),
            Address::Mirror => {
                let p = i.rem_euclid(n as i64 * 2) as usize;
                Some(if p < n { p } else { 2*n-1-p })
            }
        };
        let mut p = [0.; 4];
        for (j, wy) in [(iy, 1. - fy), (iy + 1, fy)] {
            for (i, wx) in [(ix, 1. - fx), (ix + 1, fx)] {
                let (Some(y),Some(x))=(index(j,height,1),index(i,width,0)) else {continue;};
                let pixel = self.pixels[offset + y * width + x];
                for (channel, v) in p.iter_mut().enumerate() {
                    *v += pixel[channel] * wx * wy;
                }
            }
        }
        p
    }
}

#[cfg(test)]
mod gpu_material_map_guard_tests {
    use super::*;

    #[test]
    fn lighting_edit_rejects_non_image_texture_without_mutating_document() {
        let (mut doc, layer_id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let source_id = layer.source.clone().unwrap();
        let mut surface = lighting::surface(&doc, &layer_id).unwrap();
        surface.texture = Some(source_id.clone());
        let before = doc.serialize().unwrap();

        reset_cpu_texture_pixel_work();
        let error = crate::lighting::set(
            &mut doc,
            &layer_id,
            surface,
            crate::lighting::Light::default(),
        )
        .expect_err("mesh geometry is not accepted as a material image texture");

        assert_eq!(error.code, "MISSING_TEXTURE");
        assert_eq!(doc.serialize().unwrap(), before, "failed edits are atomic");
        assert_eq!(cpu_texture_pixel_work(), 0);
    }

    #[test]
    fn lighting_edit_rejects_missing_texture_source_without_mutating_document() {
        let (mut doc, layer_id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let path = std::env::temp_dir().join(format!(
            "afs-lighting-missing-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let texture_id = "missing-lighting-texture".to_owned();
        doc.assets.push(crate::document::ProjectItem {
            id: texture_id.clone(),
            name: "Missing lighting texture".into(),
            kind: "image".into(),
            path: Some(path.display().to_string()),
            size: [2.0, 2.0],
            duration: None,
            color_linear: [0.0; 4],
            path_geometry: None,
            primitive: None,
            shape: None,
        });
        crate::editor::feature(&mut doc, "media-sources.v1");
        doc.validate().unwrap();
        let mut surface = lighting::surface(&doc, &layer_id).unwrap();
        surface.texture = Some(texture_id);
        let before = doc.serialize().unwrap();

        reset_cpu_texture_pixel_work();
        assert!(crate::lighting::set(
            &mut doc,
            &layer_id,
            surface,
            crate::lighting::Light::default(),
        )
        .is_err());
        assert_eq!(doc.serialize().unwrap(), before, "failed edits are atomic");
        assert_eq!(cpu_texture_pixel_work(), 0);
    }

    #[test]
    fn disabled_textured_surface_skips_uv_and_pixel_source_validation() {
        let (mut doc, layer_id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let mesh_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let obj_path = std::env::temp_dir().join(format!(
            "afs-lighting-no-uv-{}-{}.obj",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&obj_path, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        let mesh = doc
            .assets
            .iter_mut()
            .find(|asset| asset.id == mesh_id)
            .unwrap();
        mesh.primitive = None;
        mesh.path = Some(obj_path.display().to_string());
        doc.assets.push(crate::document::ProjectItem {
            id: "disabled-texture-source".into(),
            name: "Unavailable texture source".into(),
            kind: "image".into(),
            path: Some("/missing/disabled-texture-source.png".into()),
            size: [2.0, 2.0],
            duration: None,
            color_linear: [0.0; 4],
            path_geometry: None,
            primitive: None,
            shape: None,
        });
        crate::editor::feature(&mut doc, "media-sources.v1");
        doc.validate().unwrap();
        let mut surface = lighting::surface(&doc, &layer_id).unwrap();
        surface.enabled = false;
        surface.texture = Some("disabled-texture-source".into());

        reset_cpu_texture_pixel_work();
        let result = crate::lighting::set(
            &mut doc,
            &layer_id,
            surface,
            crate::lighting::Light::default(),
        );

        let _ = std::fs::remove_file(&obj_path);
        result.unwrap();
        assert!(!lighting::surface(&doc, &layer_id).unwrap().enabled);
        assert_eq!(cpu_texture_pixel_work(), 0);
    }

    #[test]
    #[ignore = "requires host Metal GPU; validates a material edit through resident source loaders"]
    fn valid_textured_lighting_edit_uses_gpu_without_cpu_texture_pixels() {
        let (mut doc, layer_id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let path = std::env::temp_dir().join(format!(
            "afs-lighting-set-gpu-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        image::save_buffer(
            &path,
            &[
                255, 20, 10, 255, 10, 200, 40, 255, 20, 30, 220, 255, 180, 80, 10, 255,
            ],
            2,
            2,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let texture_id = "lighting-validation-texture".to_owned();
        doc.assets.push(crate::document::ProjectItem {
            id: texture_id.clone(),
            name: "Lighting validation texture".into(),
            kind: "image".into(),
            path: Some(path.display().to_string()),
            size: [2.0, 2.0],
            duration: None,
            color_linear: [0.0; 4],
            path_geometry: None,
            primitive: None,
            shape: None,
        });
        crate::editor::feature(&mut doc, "media-sources.v1");
        doc.validate().unwrap();
        let mut surface = lighting::surface(&doc, &layer_id).unwrap();
        surface.texture = Some(texture_id);

        reset_cpu_texture_pixel_work();
        let result = crate::lighting::set(
            &mut doc,
            &layer_id,
            surface,
            crate::lighting::Light::default(),
        );

        let _ = std::fs::remove_file(&path);
        result.unwrap();
        assert_eq!(cpu_texture_pixel_work(), 0);
        assert!(lighting::surface(&doc, &layer_id)
            .unwrap()
            .texture
            .is_some());
    }

    #[test]
    fn gpu_video_source_cancellation_stops_before_decode_and_after_decode_before_upload() {
        let requested = Time::new(0, 1).unwrap();
        let item = crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some("cancel-probe.mp4".into()),
            duration: None,
            id: "cancel-probe".into(),
            name: "Cancel probe".into(),
            kind: "video".into(),
            size: [1.0, 1.0],
            color_linear: [0.0; 4],
        };
        let decode_calls = std::cell::Cell::new(0usize);
        let before_decode = load_gpu_source_with_video_decoder(
            &item,
            requested,
            crate::gpu_mesh_textures::Interpretation::Color,
            false,
            &|| true,
            |_, _, _| {
                decode_calls.set(decode_calls.get() + 1);
                panic!("pre-cancelled source must not decode");
            },
        );
        assert!(matches!(before_decode, Err(ref err) if err.code == "CANCELLED"));
        assert_eq!(decode_calls.get(), 0);

        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let decode_calls = std::cell::Cell::new(0usize);
        let after_decode = load_gpu_source_with_video_decoder(
            &item,
            requested,
            crate::gpu_mesh_textures::Interpretation::Color,
            false,
            &|| cancelled.load(std::sync::atomic::Ordering::SeqCst),
            |_, time, cancel| {
                decode_calls.set(decode_calls.get() + 1);
                assert!(!cancel());
                cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
                let raster = crate::gpu_media::DecodedRaster {
                    source_color: None,
                    width: 1,
                    height: 1,
                    channels: 4,
                    sample_bits: 8,
                    transfer_srgb: true,
                    source_transfer: 0,
                    source_primaries: 0,
                    channel_order: crate::gpu_media::ChannelOrder::Native,
                    alpha_mode: crate::gpu_media::AlphaMode::Straight,
                    bytes: std::sync::Arc::from([0u8, 0, 0, 255]),
                };
                Ok((
                    media::DecodedVideoFrame {
                        pixels: media::DecodedVideoPixels::Packed(std::sync::Arc::new(raster)),
                        pts: time,
                        full_size: [1, 1],
                        pixel_aspect: 1.0,
                        rotation_degrees: 0,
                        display_size: [1, 1],
                        decoder: "test".into(),
                    },
                    "same-source-key".into(),
                ))
            },
        );
        assert!(matches!(after_decode, Err(ref err) if err.code == "CANCELLED"));
        assert_eq!(decode_calls.get(), 1);
    }

    #[test]
    fn nested_material_workflow_guard_rejects_cycles_and_bounds_depth() {
        let doc = crate::editor::demo();
        let first = GpuMapEvaluationGuard::enter(&doc, "workflow:node-a:Image").unwrap();
        assert!(GpuMapEvaluationGuard::enter(&doc, "workflow:node-a:Image").is_err());
        drop(first);

        let mut guards = Vec::new();
        for index in 0..MAX_NESTED_GPU_MAP_EVALUATIONS {
            guards.push(
                GpuMapEvaluationGuard::enter(&doc, &format!("workflow:node-{index}:Image"))
                    .unwrap(),
            );
        }
        assert!(GpuMapEvaluationGuard::enter(&doc, "workflow:too-deep:Image").is_err());
        drop(guards);
    }

    #[test]
    fn cpu_texture_work_counter_covers_conversion_and_mip_filtering() {
        reset_cpu_texture_pixel_work();
        let raster = media::Raster {
            width: 2,
            height: 2,
            rgba: vec![
                255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
            ],
            linear: None,
        };
        let mut texture = Texture {
            levels: Vec::new(),
            mapping: Mapping::default(),
            width: 2,
            height: 2,
            pixels: linear_pixels(&raster),
            uvs: Default::default(),
        };
        texture.build_mips();
        assert_eq!(cpu_texture_pixel_work(), 5);
    }

    #[test]
    fn resident_base_and_normal_loaders_refuse_unsupported_sources_without_cpu_pixels() {
        let (mut doc, layer_id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        crate::editor::feature(&mut doc, "mesh-textures.v1");
        crate::editor::feature(&mut doc, "primitive-textures.v1");
        let source_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .clone();
        for kind in ["vector", "text", "mesh"] {
            doc.assets
                .iter_mut()
                .find(|item| item.id == source_id)
                .unwrap()
                .kind = kind.to_owned();
            let mut surface = lighting::surface(&doc, &layer_id).unwrap();
            surface.enabled = true;
            surface.texture = Some(source_id.clone());
            let mut materials = serde_json::Map::new();
            materials.insert(layer_id.clone(), serde_json::to_value(&surface).unwrap());
            doc.extensions.insert(
                lighting::EXT.into(),
                serde_json::json!({
                    "version": 1,
                    "materials": materials,
                    "lights": {}
                }),
            );

            reset_cpu_texture_pixel_work();
            let base = load_gpu_base_source(&doc, &layer, Time::new(0, 1).unwrap(), &|| false);
            let base_error = match base {
                Err(error) => error,
                Ok(_) => panic!("unsupported resident base source must be refused"),
            };
            assert_eq!(base_error.code, "GPU_UNSUPPORTED", "base kind {kind}");
            assert_eq!(cpu_texture_pixel_work(), 0);

            surface.texture = None;
            surface.maps.normal = Some(source_id.clone());
            let mut materials = serde_json::Map::new();
            materials.insert(layer_id.clone(), serde_json::to_value(&surface).unwrap());
            doc.extensions.insert(
                lighting::EXT.into(),
                serde_json::json!({
                    "version": 1,
                    "materials": materials,
                    "lights": {}
                }),
            );
            reset_cpu_texture_pixel_work();
            let normal = load_gpu_normal_source(&doc, &layer, Time::new(0, 1).unwrap(), &|| false);
            let normal_error = match normal {
                Err(error) => error,
                Ok(_) => panic!("unsupported resident normal source must be refused"),
            };
            assert_eq!(normal_error.code, "GPU_UNSUPPORTED", "normal kind {kind}");
            assert_eq!(cpu_texture_pixel_work(), 0);
        }
    }

    #[test]
    #[ignore = "requires host Metal GPU and FFmpeg; forces raw fallback through mesh Color and NumericData callers"]
    fn mesh_video_color_and_numeric_sources_use_forced_fallback_gpu_upload() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let requested = Time::new(19, 12).unwrap();
        let item = crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.display().to_string()),
            duration: None,
            id: "mesh-forced-video".into(),
            name: "Mesh forced video".into(),
            kind: "video".into(),
            size: [960.0, 540.0],
            color_linear: [0.0; 4],
        };
        for interpretation in [
            crate::gpu_mesh_textures::Interpretation::Color,
            crate::gpu_mesh_textures::Interpretation::NumericData,
        ] {
            reset_cpu_texture_pixel_work();
            let source = load_gpu_source_with_video_decoder(
                &item,
                requested,
                interpretation,
                false,
                &|| false,
                |path, time, cancelled| {
                    media::decode_gpu_video_source_forced_ffmpeg_test(path, time, cancelled)
                },
            )
            .unwrap();
            assert_eq!(source.decoder, "ffmpeg-fallback-raw-test");
            let pts = source.pts.expect("video source must retain decoded PTS");
            assert_eq!(
                i128::from(pts.num) * i128::from(requested.den),
                i128::from(requested.num) * i128::from(pts.den)
            );
            assert_eq!(source.source_size, [960, 540]);
            assert_eq!(
                (source.texture.width(), source.texture.height()),
                (960, 540)
            );
            assert_eq!(source.texture.interpretation(), interpretation);
            assert_eq!(cpu_texture_pixel_work(), 0);
            let pixels = source.texture.readback_level(0).unwrap();
            let distinct = pixels
                .iter()
                .map(|pixel| [pixel[0].to_bits(), pixel[1].to_bits(), pixel[2].to_bits()])
                .collect::<std::collections::HashSet<_>>();
            assert!(
                distinct.len() >= 8,
                "{interpretation:?} upload returned only {} distinct colors",
                distinct.len()
            );
            if interpretation == crate::gpu_mesh_textures::Interpretation::NumericData {
                assert!(pixels
                    .iter()
                    .all(|pixel| (pixel[3] - 1.0).abs() <= f32::EPSILON));
            }
        }

        let high_depth_fixture =
            media::gpu_video_source_tests::generated_yuv420p10_fixture().unwrap();
        let high_depth_item = crate::document::ProjectItem {
            path: Some(high_depth_fixture.video.display().to_string()),
            ..item
        };
        reset_cpu_texture_pixel_work();
        let numeric = load_gpu_source_with_video_decoder(
            &high_depth_item,
            Time::new(0, 1).unwrap(),
            crate::gpu_mesh_textures::Interpretation::NumericData,
            false,
            &|| false,
            |path, time, cancelled| {
                media::decode_gpu_video_source_forced_ffmpeg_test(path, time, cancelled)
            },
        )
        .unwrap();
        assert_eq!(numeric.source_size, [64, 48]);
        assert_eq!(
            numeric.texture.interpretation(),
            crate::gpu_mesh_textures::Interpretation::NumericData
        );
        assert_eq!(cpu_texture_pixel_work(), 0);
        let numeric_pixels = numeric.texture.readback_level(0).unwrap();
        assert!(numeric_pixels.iter().all(|pixel| pixel[3] == 1.0));
        let legacy = media::gpu_video_source_tests::legacy_png_raster(
            &high_depth_fixture.video,
            Time::new(0, 1).unwrap(),
            1920,
        )
        .unwrap();
        assert_eq!([legacy.width, legacy.height], numeric.source_size);
        let expected_numeric = data_pixels(&legacy, false);
        assert_eq!(
            cpu_texture_pixel_work(),
            u64::from(legacy.width) * u64::from(legacy.height)
        );
        reset_cpu_texture_pixel_work();
        let encoded_u16 =
            |value: f32| -> u16 { (value.clamp(0.0, 1.0) * 65535.0 + 0.5).floor() as u16 };
        for (index, pixel) in numeric_pixels.iter().enumerate() {
            for channel in 0..3 {
                let expected = encoded_u16(expected_numeric[index][channel]);
                let actual = encoded_u16(pixel[channel]);
                assert_eq!(
                    actual, expected,
                    "high-depth NumericData RGB48 oracle mismatch at pixel {index}, channel {channel}"
                );
            }
        }
        assert!(
            numeric_pixels
                .iter()
                .map(|pixel| [pixel[0].to_bits(), pixel[1].to_bits(), pixel[2].to_bits()])
                .collect::<std::collections::HashSet<_>>()
                .len()
                >= 8
        );
    }

    #[test]
    fn replaced_source_gets_a_distinct_gpu_cache_identity() {
        let path = std::env::temp_dir().join(format!(
            "aetherflow-gpu-source-identity-{}-{}.bin",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, b"old source bytes").unwrap();
        let first = media::gpu_source_cache_key(&path).unwrap();
        std::fs::write(&path, b"replacement source bytes").unwrap();
        let second = media::gpu_source_cache_key(&path).unwrap();
        assert_ne!(
            first, second,
            "fixture must represent a changed file identity"
        );
        let _ = std::fs::remove_file(path);
    }
}


#[cfg(test)]
mod packed_numeric_sample_tests {
    use super::*;
    #[test]
    fn packed_height_is_not_opacity_and_other_channels_are_independent(){
        let tex=Texture{width:2,height:1,levels:vec![],pixels:vec![[0.41,0.12,0.72,0.],[0.41,0.12,0.72,0.01]],uvs:std::sync::Arc::new(vec![]),mapping:Default::default()};
        for uv in [[0.25,0.5],[0.5,0.5],[0.75,0.5]]{
            let raw=tex.sample_numeric_lod(uv,0.);
            assert_eq!(&raw[..3],&[0.41,0.12,0.72]);
            assert!((0. ..=0.01).contains(&raw[3]));
        }
    }
}

/// Narrow pre-loader witness for the exact certified file-backed emission
/// Collection tier. No decoded pixels/GPU references are retained here.
/// Any graph composition, procedural source, instance variation or unsupported
/// material role falls through to the ordinary loader.
pub(crate) fn staged_still_emission_files(doc:&Document,s:&lighting::Surface)->Option<Vec<String>>{
    if !lighting::emission_mask_compatible(s)||!lighting::emission_mask(s)||s.mapping.triplanar()||s.mapping.has_transparent_border()
        ||s.maps.workflow.len()!=1||!s.maps.recipes.is_empty()||s.maps.normal.is_some()||s.maps.roughness.is_some()||s.maps.metallic.is_some()
        ||s.maps.occlusion.is_some()||s.maps.height.is_some()||s.maps.cavity_strength.is_some()||s.maps.bump.is_some()||s.maps.displacement!=0.
        ||!s.maps.displacement_direction.is_default()||s.maps.chip_cap_subdivisions.is_some()||s.transmission!=0.||s.transmission_roughness!=0.
        ||s.subsurface!=0.||s.object_field.is_some()||!s.enabled{return None;}
    let base=s.texture.as_deref()?;
    let reference=s.maps.workflow.get(lighting::EMISSION_MASK_ROLE)?;
    if crate::material_instance_variation::is_reference(reference){return None;}
    let book=crate::workflows::read_material_book(doc).ok()?;
    let (_,node,port)=crate::workflows::resolve_image_reference(&book,reference).ok()?;
    // Exact same native direct-still fast route as gpu_workflow_map.
    if port!="Image"||node.kind!="object"||node.mode!="projectSource"||node.muted
        ||node.instance!=crate::workflows::Instance::default()||!node.inputs.is_empty()
        ||!node.timeline_inputs.is_empty()||node.motion.is_some()||node.effect.is_some()
        ||crate::workflows::flux_placeholder(node){return None;}
    let mask=node.item.as_deref()?;
    [base,mask].into_iter().map(|id|{
        let asset=doc.assets.iter().find(|a|a.id==id&&a.kind=="image")?;
        let path=asset.path.as_deref()?;
        let key=crate::media::gpu_source_cache_key(std::path::Path::new(path)).ok()?;
        Some(format!("{}:{}:{}",id.len(),id,key))
    }).collect()
}
