//! GPU rasterization of unmasked mesh groups; shared CPU scene preparation.
//! One reusable wgpu context, tile lists bounded to 2M references, no frame cache.
use crate::{
    document::{Document, Layer},
    error,
    gpu::Gpu,
    Result,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, OnceLock,
};
use wgpu::util::DeviceExt;
static CACHE_EPOCH: AtomicU64 = AtomicU64::new(0);
pub(crate) fn local_shadow_epoch()->u64{CACHE_EPOCH.load(Ordering::SeqCst)}
/// Scene packet offsets are stored as f32 integers in the established shader
/// ABI. Keep atlas addresses within the exactly representable integer range.
pub const MAX_EXACT_ATLAS_TEXELS: usize = 1 << 24;
const SHADOW_NODE_WORDS: usize = 12;
const SHADOW_BVH_FLAG: u32 = 0x2000_0000;
const LINEAR_OPAQUE_SHADOW_LIMIT: usize = 4096;
thread_local! { static TEXTURE_UPLOAD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
thread_local! { static SCENE_ATLAS_TRANSFERS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) }; }
thread_local! { static SCENE_PACKET_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
thread_local! { static SCENE_TRIANGLES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
thread_local! { static SCENE_TRACE_PIXEL: std::cell::Cell<Option<(u32, u32)>> = const { std::cell::Cell::new(None) }; }
#[cfg(test)]
thread_local! { static SCENE_TRACE_RESULT: std::cell::RefCell<Option<Vec<u32>>> = const { std::cell::RefCell::new(None) }; }
#[cfg(test)]
pub(crate) const SCENE_TRACE_WORDS_PER_SAMPLE: usize = 152;
#[cfg(test)]
const SCENE_TRACE_MAX_SAMPLES: usize = 64;

#[cfg(test)]
pub(crate) fn set_scene_trace_pixel(x: u32, y: u32) {
    SCENE_TRACE_RESULT.with(|result| *result.borrow_mut() = None);
    SCENE_TRACE_PIXEL.with(|pixel| pixel.set(Some((x, y))));
}

#[cfg(test)]
pub(crate) fn take_scene_trace() -> Option<Vec<u32>> {
    SCENE_TRACE_PIXEL.with(|pixel| pixel.set(None));
    SCENE_TRACE_RESULT.with(|result| result.borrow_mut().take())
}
/// Texture bytes uploaded by the last mesh dispatch on this thread.
pub fn last_texture_upload_bytes() -> usize {
    TEXTURE_UPLOAD.with(|v| v.get())
}
/// CPU atlas bytes and direct GPU-copy bytes from the last resident scene dispatch.
pub fn last_scene_atlas_transfer_bytes() -> (usize, usize) {
    SCENE_ATLAS_TRANSFERS.with(|v| v.get())
}
/// Geometry plus interned material/lighting table bytes in last resident scene.
pub fn last_scene_packet_bytes() -> usize { SCENE_PACKET_BYTES.with(|v|v.get()) }
/// Triangle records in the last resident scene dispatch.
pub fn last_scene_triangle_count() -> usize {
    SCENE_TRIANGLES.with(|v| v.get())
}

#[derive(Default)]
struct AtlasUpload {
    offset: usize,
    bytes: Vec<u8>,
}
impl AtlasUpload {
    fn matches(&self, offset: usize, bytes: &[u8]) -> bool {
        self.offset == offset && self.bytes == bytes
    }
    fn remember(&mut self, offset: usize, bytes: &[u8]) {
        self.offset = offset;
        self.bytes.clear();
        self.bytes.extend_from_slice(bytes);
    }
}
static GPU: OnceLock<Mutex<std::result::Result<Resources, String>>> = OnceLock::new();
thread_local! { static USED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// Consume the calling render thread's acceleration marker (including nested comps).
pub fn take_used() -> bool {
    USED.with(|v| v.replace(false))
}
thread_local! { static LAST_ERROR: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) }; }
pub fn last_error() -> Option<String> {
    LAST_ERROR.with(|v| v.borrow().clone())
}
pub(crate) fn record_error(error: &crate::Error) {
    LAST_ERROR.with(|v| *v.borrow_mut() = Some(error.to_string()));
}
fn fail(e: impl std::fmt::Display) -> crate::Error {
    error("GPU_SCENE_ERROR", "scene3d", &e.to_string())
}

// A storage binding limit is per physical WGPU binding, not the sum of
// independent buffers. Overall resident/producer working-set admission is
// maintained separately and unchanged.
fn check_scene_allocation(path:&str,bytes:u64,storage:bool,limits:&wgpu::Limits)->Result<()>{
    if bytes>limits.max_buffer_size{
        return Err(error("GPU_SCENE_BUFFER_LIMIT",path,&format!("Requested {bytes} bytes; adapter max_buffer_size {} bytes",limits.max_buffer_size)));
    }
    if storage&&bytes>limits.max_storage_buffer_binding_size{
        return Err(error("GPU_SCENE_STORAGE_BINDING",path,&format!("Requested {bytes} bytes; adapter max_storage_buffer_binding_size {} bytes; max_buffer_size {} bytes",limits.max_storage_buffer_binding_size,limits.max_buffer_size)));
    }
    Ok(())
}
fn check_resident_scene_allocations(limits:&wgpu::Limits,input:u64,atlas_head:u64,atlas_tail:Option<u64>,output:u64,readback:u64,guide:u64,auxiliary:u64)->Result<()>{
    for (path,bytes,storage) in [
        ("scene3d.input",input,true),
        ("scene3d.atlas",atlas_head,true),
        ("scene3d.output",output,true),
        ("scene3d.readback",readback,false),
        ("scene3d.guide",guide,true),
        ("scene3d.reflection_radiance",auxiliary,true),
    ]{check_scene_allocation(path,bytes,storage,limits)?;}
    if let Some(bytes)=atlas_tail{check_scene_allocation("scene3d.atlas_tail",bytes,true,limits)?;}
    Ok(())
}

pub(crate) fn max_scene_atlas_texels() -> Result<usize> {
    let context = crate::gpu_context::shared().map_err(fail)?;
    let limits = context.device.limits();
    if crate::gpu_atlas_address::paged_requested()&&crate::gpu_atlas_address::requested(){
        if let Some(capacity)=crate::gpu_atlas_address::paged_capacity(limits.max_storage_buffer_binding_size,limits.max_buffer_size,limits.max_storage_buffers_per_shader_stage,crate::gpu_context::MAX_GPU_TRANSIENT_BYTES){
            crate::profile_capture::count("3D actual two-page candidate capacity texels",capacity as u64);
            return Ok(capacity);
        }
    }
    if crate::gpu_atlas_address::requested(){
        let limit=crate::gpu_atlas_address::exact_capacity(limits.max_storage_buffer_binding_size,limits.max_buffer_size,crate::gpu_context::MAX_GPU_TRANSIENT_BYTES);
        crate::profile_capture::count("3D exact integer atlas physical early limit texels",limit as u64);
        Ok(limit)
    }else{Ok(max_scene_atlas_texels_for_limits(
        limits.max_storage_buffer_binding_size,
        limits.max_buffer_size,
        crate::gpu_context::MAX_GPU_TRANSIENT_BYTES,
    ))}
}

fn max_scene_atlas_texels_for_limits(
    storage_binding_bytes: u64,
    max_buffer_bytes: u64,
    budget_bytes: u64,
) -> usize {
    storage_binding_bytes
        .min(max_buffer_bytes)
        .min(budget_bytes)
        .checked_div(16)
        .unwrap_or(0)
        .min(MAX_EXACT_ATLAS_TEXELS as u64) as usize
}

fn scene_working_set_fits(
    input_bytes: u64,
    source_texture_bytes: u64,
    output_bytes: u64,
    readback_bytes: u64,
    budget_bytes: u64,
) -> bool {
    input_bytes
        .checked_add(source_texture_bytes)
        .and_then(|bytes| bytes.checked_add(output_bytes))
        .and_then(|bytes| bytes.checked_add(readback_bytes))
        .is_some_and(|bytes| bytes <= budget_bytes)
}
/// Prepared flat source planes may enter the existing Surface shader only
/// when the material has no authored base Image input to replace. Other
/// material maps remain available to the normal resident material path.
pub(crate) fn prepared_flat_surface_can_be_lit(surface: Option<&crate::lighting::Surface>) -> bool {
    surface.is_some_and(|surface| {
        surface.enabled
            && surface.transmission == 0.
            && surface.texture.is_none()
            && !surface.maps.workflow.contains_key("Image")
            && !surface.maps.recipes.contains_key("Image")
    })
}

pub fn eligible(doc: &Document, layers: &[&Layer]) -> bool {
    eligible_with_background_input(doc, layers, false)
}

pub(crate) fn eligible_with_background(doc: &Document, layers: &[&Layer]) -> bool {
    eligible_with_background_input(doc, layers, true)
}

fn eligible_with_background_input(
    doc: &Document,
    layers: &[&Layer],
    has_gpu_background: bool,
) -> bool {
    !layers.is_empty()
        && layers.iter().all(|l| {
            let nested_source_plane = l.source.as_ref().is_some_and(|source| {
                doc.compositions
                    .iter()
                    .any(|composition| &composition.id == source)
            });
            let direct_image_video = l.source.as_ref().is_some_and(|source| {
                doc.assets.iter().any(|asset| {
                    &asset.id == source && matches!(asset.kind.as_str(), "image" | "video")
                })
            });
            let direct_vector_text = l.source.as_ref().is_some_and(|source| {
                doc.assets.iter().any(|asset| {
                    &asset.id == source
                        && matches!(asset.kind.as_str(), "vector" | "text")
                        && l.extrusion.is_none()
                })
            });
            let generated_shape_solid = (l.shape.is_some() || l.kind == "shape")
                && l.source.as_ref().is_none_or(|source| {
                    doc.assets
                        .iter()
                        .any(|asset| &asset.id == source && asset.kind == "solid")
                });
            let source_plane = nested_source_plane || direct_image_video;
            let prepared_direct_source = direct_image_video
                && (l.shape.is_some()
                    || !l.masks.is_empty()
                    || l.effects.iter().any(|effect| effect.enabled));
            let prepared_artwork_source = direct_vector_text;
            let prepared_shape_solid = generated_shape_solid
                || (l.kind == "solid"
                    && (l.shape.is_some()
                        || l.source.as_ref().is_some_and(|source| {
                            doc.assets.iter().any(|asset| {
                                &asset.id == source
                                    && asset.kind == "solid"
                                    && asset.path_geometry.is_some()
                            })
                        })
                        || !l.masks.is_empty()
                        || l.effects.iter().any(|effect| effect.enabled))
                    && l.source.as_ref().is_none_or(|source| {
                        doc.assets
                            .iter()
                            .any(|asset| &asset.id == source && asset.kind == "solid")
                    }));
            let surface = crate::scene_render_settings::surface(doc, &l.id);
            let unlit_prepared_surface = surface
                .as_ref()
                .is_none_or(|surface| !surface.enabled && surface.transmission == 0.);
            let lit_prepared_surface = prepared_flat_surface_can_be_lit(surface.as_ref());
            let source_only_prepared_surface = prepared_artwork_source
                || (prepared_shape_solid
                    && l.kind == "solid"
                    && (!l.masks.is_empty() || l.effects.iter().any(|effect| effect.enabled)));
            // The CPU compositor treats non-extruded artwork and masked/effected
            // solid source planes as source-only. Their attached Surface record,
            // including transmission, is unused by that established branch.
            let transmission_free = has_gpu_background
                || source_plane
                || source_only_prepared_surface
                || crate::scene_render_settings::surface(doc, &l.id)
                    .is_none_or(|surface| surface.transmission == 0.);
            l.camera.is_some()
                || l.kind == "null"
                || l.light.is_some()
                || (transmission_free
                    && l.matte.is_none()
                    && !crate::roto::attached(doc, l)
                    && (nested_source_plane
                        // Nested compositions and direct rasters with local
                        // shape/mask/effect work are prepared as a complete
                        // GPU frame before the result becomes a 3D plane.
                        || prepared_direct_source
                        || source_only_prepared_surface
                        || (prepared_shape_solid
                            && (unlit_prepared_surface
                                || (l.shape.is_some()
                                    && l.masks.is_empty()
                                    && l.effects.iter().all(|effect| !effect.enabled)
                                    && lit_prepared_surface)))
                        || (l.shape.is_none()
                            && l.masks.is_empty()
                            && l.effects.iter().all(|e| !e.enabled)
                            && ((l.kind == "solid"
                                && l.source.as_ref().is_none_or(|id| {
                                    doc.assets.iter().any(|a| {
                                        &a.id == id
                                            && a.kind == "solid"
                                            && a.path_geometry.is_none()
                                    })
                                }))
                                || l.source.as_ref().is_some_and(|id| {
                                    doc.assets.iter().any(|a| {
                                        &a.id == id
                                            && (a.kind == "mesh"
                                                || (a.kind == "text" && l.extrusion.is_some())
                                                || matches!(a.kind.as_str(), "image" | "video"))
                                    })
                                })))))
        })
}
/// Existing raster record, tile references, and material/light pointers
/// already use u32. Bound wider visible plans with explicit host/packet
/// byte preflight and the unchanged actual device/resource admission.
/// This does not change imported/procedural mesh topology certificates.
pub(crate) const LEGACY_VISIBLE_RASTER_TRIANGLES:usize=65_536;
pub(crate) const MAX_VISIBLE_RASTER_TRIANGLES:usize=131_072;
const EXPANDED_RASTER_PACKET_MAX_BYTES:usize=192*1024*1024;
const EXPANDED_RASTER_HOST_MAX_BYTES:usize=768*1024*1024;
fn expanded_raster_fits(count:usize)->bool{
    // Worst case every triangle owns both shared material/light records.
    // Bound input records, two packed streams, deterministic key/value
    // tables and one extra key/value copy (static block normalization).
    let geometry_words=112usize;let table_words=40usize+140;
    let packet=count.checked_mul((geometry_words+table_words)*4);
    let host=count.checked_mul(std::mem::size_of::<Triangle>()+2*(geometry_words+table_words)*4+3*table_words*4);
    count<=MAX_VISIBLE_RASTER_TRIANGLES
        && packet.is_some_and(|n|n<=EXPANDED_RASTER_PACKET_MAX_BYTES)
        && host.is_some_and(|n|n<=EXPANDED_RASTER_HOST_MAX_BYTES)
}
#[derive(Clone)]
pub(crate) struct Triangle {
    /// 64 records are the established material/light payload. Records 64–68
    /// carry either optional GPU-displacement camera/height settings or
    /// high/low perspective planes (selected by record 71); records 69–71
    /// retain their emission/unlit/feature metadata roles.
    pub packet: [[f32; 4]; 72],
    /// Preview-only original edge mask (low three bits) + 1/256 raster-pixel width.
    pub wire_edges:u32,
    pub bounds: [usize; 4],
}

// Immutable source blocks own their preexisting allocations. Dynamic CPU
// records stay in a small owned tail; when the next static block starts, move
// that tail into its own segment (no vertex packet copies). Logical indices
// are the original draw order, so the GPU ABI and tile tie semantics are unchanged.
struct RasterPiece {
    start:usize,
    records:std::rc::Rc<Vec<Triangle>>,
}
#[derive(Default)]
pub(crate) struct RasterPlan {
    pub(crate) depth_dof_preview:Option<crate::gpu_depth_dof::Params>,
    pub(crate) layout_contact:Option<crate::gpu_layout_contact::Params>,
    pub(crate) fog_depth_capture:bool,
    pub(crate) bounded_scene_dispatch:bool,
    pub(crate) wavefront_diffuse_gi:bool,
    pub(crate) wavefront_banded_residency:bool,
    pub(crate) local_shadow:Option<crate::instance_ray_bvh::local_shadow::Packet>,
    // Spot uses axis and cone cosines. Area uses two world-space edges and sample count.
    pub(crate) cones: Option<[[f32; 8]; 8]>,
    /// Optional angular plane table immediately BEFORE existing cone table.
    pub(crate) barn_doors:Option<[[f32;16];8]>,
    pub(crate) link_sh0:Option<Box<[[f32;4];256]>>,
    pieces:Vec<RasterPiece>,
    tail:Vec<Triangle>,
    len:usize,
}
impl RasterPlan {
    pub(crate) fn len(&self)->usize{self.len}
    pub(crate) fn push(&mut self,t:Triangle){self.tail.push(t);self.len+=1;}
    pub(crate) fn iter(&self)->impl Iterator<Item=&Triangle>{
        self.pieces.iter().flat_map(|piece|piece.records.iter()).chain(self.tail.iter())
    }
    // Only called for the freshly emitted current layer, wholly in the
    // owned tail. It never extracts from an immutable shared source block.
    pub(crate) fn take_tail_from(&mut self,start:usize)->Option<Vec<Triangle>>{
        let offset=start.checked_sub(self.len-self.tail.len())?;
        if offset>self.tail.len(){return None;}
        let out=if offset==0{std::mem::take(&mut self.tail)}else{self.tail.split_off(offset)};
        self.len-=out.len();Some(out)
    }
    pub(crate) fn append_shared(&mut self,records:std::rc::Rc<Vec<Triangle>>){
        if !self.tail.is_empty(){
            let start=self.len-self.tail.len();
            self.pieces.push(RasterPiece{start,records:std::rc::Rc::new(std::mem::take(&mut self.tail))});
        }
        let start=self.len;
        self.len+=records.len();
        self.pieces.push(RasterPiece{start,records});
    }
    pub(crate) fn flat_slice(&self)->Option<&[Triangle]>{
        self.pieces.is_empty().then_some(self.tail.as_slice())
    }
}
#[derive(Clone,Copy)]
enum TriangleView<'a> {Flat(&'a [Triangle]),Plan(&'a RasterPlan)}
impl<'a> TriangleView<'a>{
    fn len(self)->usize{match self{Self::Flat(t)=>t.len(),Self::Plan(p)=>p.len()}}
    fn is_empty(self)->bool{self.len()==0}
    fn iter(self)->impl Iterator<Item=&'a Triangle>{
        let (pieces,tail):(&'a [RasterPiece],&'a [Triangle])=match self{
            Self::Flat(t)=>(&[],t),
            Self::Plan(p)=>(&p.pieces,&p.tail),
        };
        pieces.iter().flat_map(|p|p.records.iter()).chain(tail.iter())
    }
    // A static range exactly corresponds to one source piece; dynamic gaps
    // exactly correspond to owned tail segments. Refuse inconsistent
    // planner metadata instead of inventing or reordering records.
    fn span(self,start:usize,end:usize)->Option<&'a [Triangle]>{
        if start>end||end>self.len(){return None;}
        match self{
            Self::Flat(t)=>t.get(start..end),
            Self::Plan(p)=>{
                if start==end{return Some(&[]);}
                let tail_start=p.len-p.tail.len();
                if start>=tail_start{return p.tail.get(start-tail_start..end-tail_start);}
                let piece=p.pieces.iter().find(|piece|start>=piece.start && end<=piece.start+piece.records.len())?;
                piece.records.get(start-piece.start..end-piece.start)
            }
        }
    }
}
#[derive(Clone,Copy,PartialEq,Eq)]
pub(crate) struct StaticFaceRange {
    pub start:usize,
    pub count:usize,
    pub token:u64,
}

// The native indexed producer can write a validated uncached range too.
// Static cache ownership is an upload optimization, not geometry permission.
fn validate_local_projected_ranges(triangles:TriangleView<'_>,static_ranges:&[StaticFaceRange],plan:&crate::gpu_local_raster::Plan)->Result<()>{
    let refusal=||crate::gpu_local_raster::unavailable("local instance missing exact ordered projected raster range");
    let mut previous=Vec::<std::ops::Range<usize>>::new();
    for placement in &plan.placements{
        let source=plan.sources.get(placement.source).ok_or_else(refusal)?;
        let count=source.geometry.1.len();
        let end=placement.raster_start.checked_add(count).ok_or_else(refusal)?;
        if count==0||previous.iter().any(|r|r.start<end&&placement.raster_start<r.end){return Err(refusal());}
        let span=triangles.span(placement.raster_start,end).ok_or_else(refusal)?;
        if span.iter().any(|t|t.packet[71][3]<=0.5||t.bounds!=[0;4]){return Err(refusal());}
        for r in static_ranges{
            let re=r.start.checked_add(r.count).ok_or_else(refusal)?;
            if r.start<end&&placement.raster_start<re&&(r.start!=placement.raster_start||re!=end){return Err(refusal());}
        }
        previous.push(placement.raster_start..end);
    }
    Ok(())
}

pub(crate) struct TextureAtlasCopy {
    /// Destination texel offset in the packed scene atlas.
    pub offset: usize,
    pub texture: std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>,
}
pub(crate) struct CpuTextureAtlasCopy {
    /// Destination texel offset in the packed scene atlas.
    pub offset: usize,
    pub pixels: Vec<[f32; 4]>,
}
#[cfg(test)]
fn pack(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &[Triangle],
    texels: &[[f32; 4]],
) -> Result<Vec<u8>> {
    if texels.iter().flatten().any(|value| !value.is_finite()) {
        return Err(fail("nonfinite reference atlas pixel"));
    }
    pack_scene(w, h, samples, triangles, texels, &[], &[], &[])
}
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn pack_scene(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &[Triangle],
    texels: &[[f32; 4]],
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    background: &[[f32; 4]],
) -> Result<Vec<u8>> {
    pack_scene_reflection(w,h,samples,TriangleView::Flat(triangles),texels,occluders,transparent_occluders,&[],background)
}
#[allow(clippy::too_many_arguments)]
fn pack_scene_reflection(
    w: u32,
    h: u32,
    samples: u32,
    triangles: TriangleView<'_>,
    texels: &[[f32;4]],
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    reflection_geometry:&[crate::ray_scene::ReflectionTriangle],
    background: &[[f32;4]],
)->Result<Vec<u8>> {
    let (prefix, suffix, atlas_offset_words, atlas_texel_count, _) = pack_scene_sections_view_mode(
        w,
        h,
        samples,
        triangles,
        texels.len(),
        occluders,
        transparent_occluders,
        &[],
        reflection_geometry,
        background, None, &[],
    )?;
    let atlas_bytes = texels
        .iter()
        .flat_map(|value| value.iter().flat_map(|component| component.to_le_bytes()))
        .collect::<Vec<_>>();
    let expected_atlas_bytes = atlas_texel_count
        .checked_mul(16)
        .ok_or_else(|| fail("scene atlas size overflow"))?;
    if atlas_bytes.len() != expected_atlas_bytes {
        return Err(fail("scene atlas packing mismatch"));
    }
    let mut input = Vec::with_capacity(prefix.len() + atlas_bytes.len() + suffix.len());
    input.extend_from_slice(&prefix);
    input.extend_from_slice(&atlas_bytes);
    input.extend_from_slice(&suffix);
    let expected_offset = u32::from_le_bytes(input[20..24].try_into().unwrap()) as usize * 4;
    if expected_offset != atlas_offset_words * 4 {
        return Err(fail("scene atlas offset mismatch"));
    }
    Ok(input)
}

// Packed pre-order tree. Each 12-word node stores bounds, an escape index,
// and (first, count) for leaves. Escape links make GPU traversal stackless.
// Only opaque candidates are reordered; transparent transport keeps its
// original multiplication order, and small scenes retain the original path.
fn preview_refit_allowed()->bool {
    // Native reduced, GPU-projected adaptive viewport only. Authoring
    // Full/Final and CPU projection diagnostics retain the exact rebuild.
    crate::render::gpu_projected_this_preview()
}

type BvhBounds=([f32;3],[f32;3]);
fn empty_bvh_bounds()->BvhBounds{([f32::INFINITY;3],[f32::NEG_INFINITY;3])}
fn include_bvh_point(bounds:&mut BvhBounds,point:&[f64;3]){
    for i in 0..3 {
        let v=point[i]as f32;
        bounds.0[i]=bounds.0[i].min(v);
        bounds.1[i]=bounds.1[i].max(v);
    }
}
fn union_bvh_bounds(a:BvhBounds,b:BvhBounds)->BvhBounds {
    (std::array::from_fn(|i|a.0[i].min(b.0[i])),std::array::from_fn(|i|a.1[i].max(b.1[i])))
}
fn write_bvh_bounds(words:&mut [u32],(low,high):BvhBounds){
    // Same conservative barycentric/rounding margins as a fresh rebuild.
    for i in 0..3 {
        let pad=((f64::from(high[i])-f64::from(low[i]))*0.00004+
            f64::from(low[i].abs().max(high[i].abs()).max(1.))*8.*f64::from(f32::EPSILON))as f32;
        words[i]=(low[i]-pad).max(f32::MIN).to_bits();
        words[4+i]=(high[i]+pad).min(f32::MAX).to_bits();
    }
}
fn tree_quality(tree:&[u32])->f64{
    tree.chunks_exact(SHADOW_NODE_WORDS).map(|n|{
        let d=std::array::from_fn::<f64,3,_>(|i|
            (f64::from(f32::from_bits(n[4+i]))-f64::from(f32::from_bits(n[i]))).max(0.));
        d[0]*d[1]+d[1]*d[2]+d[2]*d[0]
    }).sum()
}

/// Reuse only the immutable leaf membership/permutation, recomputing every
/// conservative bound from current geometry in reverse pre-order. No face is
/// added, dropped or culled because of its camera visibility.
fn refit_geometry_tree<T>(records:&[T],points:fn(&T)->&crate::scene_lights::Occluder,order:&[usize],old:&[u32])->Option<Vec<u32>>{
    if records.len()!=order.len()||old.is_empty()||!old.len().is_multiple_of(SHADOW_NODE_WORDS){return None;}
    let count=old.len()/SHADOW_NODE_WORDS;
    let mut tree=old.to_vec();
    let mut bounds=vec![empty_bvh_bounds();count];
    for node in (0..count).rev(){
        let at=node*SHADOW_NODE_WORDS;
        let escape=old[at+3]as usize;
        if escape<=node||escape>count{return None;}
        let first=old[at+7]as usize;
        let len=old[at+8]as usize;
        let b=if len>0 {
            let mut b=empty_bvh_bounds();
            for &index in order.get(first..first.checked_add(len)?)? {
                for p in points(records.get(index)?){include_bvh_point(&mut b,p);}
            }
            b
        }else{
            let left=node+1;
            let right=*old.get(left*SHADOW_NODE_WORDS+3)? as usize;
            if left>=count||right<=left||right>=escape{return None;}
            if old[right*SHADOW_NODE_WORDS+3]as usize!=escape{return None;}
            union_bvh_bounds(bounds[left],bounds[right])
        };
        if b.0.iter().chain(&b.1).any(|v|!v.is_finite()){return None;}
        bounds[node]=b;
        write_bvh_bounds(&mut tree[at..at+SHADOW_NODE_WORDS],b);
    }
    Some(tree)
}
fn pack_geometry_bvh<T>(casters:&mut [T], points:fn(&T)->&crate::scene_lights::Occluder)->Vec<u32> {
    fn emit<T>(casters: &mut [T], first: u32, words: &mut Vec<u32>, points:fn(&T)->&crate::scene_lights::Occluder) {
        let mut low = [f32::INFINITY; 3];
        let mut high = [f32::NEG_INFINITY; 3];
        for point in casters.iter().flat_map(points) {
            for axis in 0..3 {
                let v = point[axis] as f32;
                low[axis] = low[axis].min(v);
                high[axis] = high[axis].max(v);
            }
        }
        let axis = (0..3)
            .max_by(|&a, &b| (high[a] - low[a]).total_cmp(&(high[b] - low[b])))
            .unwrap();
        let base = words.len();
        words.resize(base + SHADOW_NODE_WORDS, 0);
        write_bvh_bounds(&mut words[base..base+SHADOW_NODE_WORDS],(low,high));
        if casters.len() <= 8 {
            words[base + 7] = first;
            words[base + 8] = casters.len() as u32;
        } else {
            let center = |triangle: &T| {
                points(triangle).iter().map(|p| p[axis]).sum::<f64>()
            };
            let mid = casters.len() / 2;
            casters.select_nth_unstable_by(mid, |a, b| center(a).total_cmp(&center(b)));
            let (left, right) = casters.split_at_mut(mid);
            emit(left, first, words, points);
            emit(right, first + mid as u32, words, points);
        }
        words[base + 3] = (words.len() / SHADOW_NODE_WORDS) as u32;
    }

    let mut words = Vec::new();
    emit(casters, 0, &mut words, points);
    words
}

// Bounded worker-local acceleration cache. World positions and their ordered
// eligibility set are the complete BVH inputs. Material, UV and atlas records
// are always fresh and follow the saved permutation; camera never enters it.
#[derive(Clone)]
struct GeometryBvh {
    epoch: u64,
    record_type: std::any::TypeId,
    // Exact immutable acceleration inputs and output shared across worker
    // caches. An adaptive refit replaces its local Arc; no shared tree mutates.
    positions: Arc<Vec<crate::scene_lights::Occluder>>,
    order: Arc<Vec<usize>>,
    tree: Arc<Vec<u32>>,
    refits:u8,
    initial_quality:f64,
}
thread_local! {
    static GEOMETRY_BVHS: std::cell::RefCell<Vec<GeometryBvh>> = const { std::cell::RefCell::new(Vec::new()) };
}
// Export/preview workers may be replaced between frames. Retain a bounded
// process-wide set of EXACT trees (never adaptive refits) to seed a new worker.
// Same nine IEEE position bits per ordered eligible record; no stale
// camera, material, UV or atlas data is held by this acceleration cache.
const SHARED_BVH_LIMIT:usize=32*1024*1024;
const SHARED_BVH_COUNT:usize=4;
static SHARED_EXACT_BVHS:OnceLock<Mutex<Vec<GeometryBvh>>>=OnceLock::new();
fn bvh_bytes(e:&GeometryBvh)->usize{e.positions.capacity()*std::mem::size_of::<crate::scene_lights::Occluder>()+e.order.capacity()*std::mem::size_of::<usize>()+e.tree.capacity()*4}
fn shared_exact_bvh<T:Clone+'static>(records:&[T],points:fn(&T)->&crate::scene_lights::Occluder,epoch:u64)->Option<GeometryBvh>{
    if !crate::scene_stage_cache::shared_bvh_requested()||CACHE_EPOCH.load(Ordering::SeqCst)!=epoch{return None}
    let mut cache=SHARED_EXACT_BVHS.get_or_init(Default::default).lock().ok()?;
    if CACHE_EPOCH.load(Ordering::SeqCst)!=epoch{return None}
    cache.retain(|e|e.epoch==epoch);
    let i=cache.iter().position(|e|e.record_type==std::any::TypeId::of::<T>()&&e.refits==0&&e.positions.len()==records.len()&&e.positions.iter().zip(records).all(|(a,r)|exact_numeric_f64(a.as_flattened(),points(r).as_flattened())))?;
    let e=cache.remove(i);cache.push(e.clone());
    crate::profile_capture::count("3D cross-worker exact BVH cache hit",1);
    Some(e)
}
fn retain_shared_exact_bvh(e:&GeometryBvh){
    if !crate::scene_stage_cache::shared_bvh_requested()||e.refits!=0||bvh_bytes(e)>SHARED_BVH_LIMIT||CACHE_EPOCH.load(Ordering::SeqCst)!=e.epoch{return}
    let Ok(mut cache)=SHARED_EXACT_BVHS.get_or_init(Default::default).lock() else{return};
    if CACHE_EPOCH.load(Ordering::SeqCst)!=e.epoch{return}
    cache.retain(|v|v.epoch==e.epoch);
    // A simultaneous worker may already have built this exact input; share
    // only one global entry, compare all bits rather than hash alone.
    if cache.iter().any(|v|v.record_type==e.record_type&&v.positions.len()==e.positions.len()&&v.positions.iter().zip(e.positions.iter()).all(|(a,b)|exact_numeric_f64(a.as_flattened(),b.as_flattened()))){return}
    while !cache.is_empty()&&(cache.len()>=SHARED_BVH_COUNT||cache.iter().map(bvh_bytes).sum::<usize>()+bvh_bytes(e)>SHARED_BVH_LIMIT){cache.remove(0);}
    cache.push(e.clone());crate::profile_capture::count("3D cross-worker exact BVH retained bytes",cache.iter().map(bvh_bytes).sum::<usize>()as u64);
}

#[cfg(test)]
fn cached_geometry_bvh<T: Clone + 'static>(records:&mut [T], points:fn(&T)->&crate::scene_lights::Occluder)->Vec<u32> {
    cached_geometry_bvh_mode(records,points,false).0
}
fn bvh_position_fingerprint(p:&crate::scene_lights::Occluder)->u64{
    // Compact index acceleration, not a correctness oracle. Every recovered
    // index below is checked against all nine exact original coordinate bits.
    let mut h=0xCBF29CE484222325u64;
    for value in p.iter().flatten(){
        h=(h^value.to_bits()).wrapping_mul(0x100000001B3).rotate_left(11);
    }
    h^(h>>33)
}
fn cached_geometry_bvh_mode<T:Clone+'static>(records:&mut[T],points:fn(&T)->&crate::scene_lights::Occluder,allow_refit:bool)->(Vec<u32>,bool){
    if records.len()<128 {return (pack_geometry_bvh(records,points),false);}
    let epoch=CACHE_EPOCH.load(Ordering::SeqCst);
    let record_type=std::any::TypeId::of::<T>();
    GEOMETRY_BVHS.with(|cell|{
        let mut cache=cell.borrow_mut();
        cache.retain(|e|e.epoch==epoch);
        let same=|a:&crate::scene_lights::Occluder,r:&T|exact_numeric_f64(a.as_flattened(),points(r).as_flattened());
        let hit=cache.iter().position(|e| e.record_type==record_type && e.positions.len()==records.len() &&
            (allow_refit||e.refits==0) && e.positions.iter().zip(records.iter()).all(|(a,r)|same(a,r)));
        let entry=if let Some(i)=hit{
            crate::profile_capture::count("3D world geometry BVH cache hit",1);
            let entry=cache.remove(i);
            // Turning on the host request after a normal parked render can
            // seed the exact shared pool without rebuilding a warm local tree.
            retain_shared_exact_bvh(&entry);entry
        }else{
            crate::profile_capture::count("3D world geometry BVH cache miss",1);
            let mut refitted=shared_exact_bvh(records,points,epoch);
            if allow_refit&&refitted.is_none(){
                let candidate=cache.iter().rposition(|e|e.record_type==record_type&&e.positions.len()==records.len()&&e.refits<24
                    && e.positions.iter().zip(records.iter()).filter(|(a,r)|same(a,r)).count()>=records.len()/4);
                if let Some(i)=candidate{
                    let _scope=crate::profile_capture::scope("3D adaptive BVH conservative refit");
                    let e=&cache[i];
                    if let Some(tree)=refit_geometry_tree(records,points,&e.order,&e.tree){
                        let quality=tree_quality(&tree);
                        // Bounded number of refits, and reject an inflated
                        // hierarchy before traversal cost can grow unchecked.
                        if quality.is_finite()&&quality<=e.initial_quality*1.30{
                            let mut entry=cache.remove(i);entry.tree=Arc::new(tree);
                            entry.positions=Arc::new(records.iter().map(|r|*points(r)).collect());entry.refits+=1;
                            crate::profile_capture::count("3D adaptive BVH refit hit",1);
                            crate::profile_capture::count("3D adaptive BVH refit records",records.len()as u64);
                            refitted=Some(entry);
                        }else{crate::profile_capture::count("3D adaptive BVH refit quality fallback",1);}
                    }
                }
            }
            if let Some(entry)=refitted {entry}else{
                let positions:Vec<_>=records.iter().map(|r|*points(r)).collect();
                // Sort the actual legacy record type, including centroid
                // ties. Compact positional fingerprints only recover the
                // permutation after that exact sort; collisions fall back
                // to uncached exact output, never an inferred association.
                let mut indices=std::collections::HashMap::with_capacity(positions.len());
                {
                    let _index=crate::profile_capture::scope("3D exact BVH compact position index");
                    for (i,p) in positions.iter().enumerate(){
                        if let Some(prior)=indices.insert(bvh_position_fingerprint(p),i){
                            let label=if exact_numeric_f64(p.as_flattened(),positions[prior].as_flattened()){
                                "3D world geometry BVH coincident-face fallback"
                            }else{"3D world geometry BVH fingerprint collision fallback"};
                            crate::profile_capture::count(label,1);
                            return (pack_geometry_bvh(records,points),false);
                        }
                    }
                }
                let tree={
                    let _sort=crate::profile_capture::scope("3D exact BVH actual-record sort");
                    pack_geometry_bvh(records,points)
                };
                let order={
                    let _recover=crate::profile_capture::scope("3D exact BVH verify permutation");
                    let mut order=Vec::with_capacity(records.len());
                    for record in records.iter(){
                        let p=points(record);
                        let Some(&index)=indices.get(&bvh_position_fingerprint(p))else{return (tree,false);};
                        if !exact_numeric_f64(p.as_flattened(),positions[index].as_flattened()){
                            crate::profile_capture::count("3D world geometry BVH fingerprint collision fallback",1);
                            return (tree,false);
                        }
                        order.push(index);
                    }
                    order
                };
                let quality=tree_quality(&tree);
                let result=tree.clone();
                // An exact rebuild becomes the new seed for this record type.
                cache.retain(|e|e.record_type!=record_type||e.refits==0);
                let entry=GeometryBvh{epoch,record_type,positions:Arc::new(positions),order:Arc::new(order),tree:Arc::new(tree),refits:0,initial_quality:quality};
                retain_shared_exact_bvh(&entry);cache.push(entry);
                if cache.len()>2{cache.remove(0);}
                crate::profile_capture::count("3D world geometry BVH cached bytes",cache.iter().map(|e|e.positions.capacity()*std::mem::size_of::<crate::scene_lights::Occluder>()+e.order.capacity()*std::mem::size_of::<usize>()+e.tree.capacity()*4).sum::<usize>()as u64);
                return (result,false);
            }
        };
        let original=records.to_vec();
        for (dest,&src) in records.iter_mut().zip(entry.order.iter()){*dest=original[src].clone();}
        let tree=entry.tree.as_ref().clone();let refitted=entry.refits>0;
        cache.push(entry);if cache.len()>2{cache.remove(0);}
        crate::profile_capture::count("3D world geometry BVH cached bytes",cache.iter().map(|e|e.positions.capacity()*std::mem::size_of::<crate::scene_lights::Occluder>()+e.order.capacity()*std::mem::size_of::<usize>()+e.tree.capacity()*4).sum::<usize>()as u64);
        (tree,refitted)
    })
}

pub(crate) struct ImageCaster {
    pub triangle: crate::scene_lights::Occluder,
    pub atlas: [f32; 3],
    pub second: bool,
    pub strength: f32,
}

/// Build the CPU-planned scene header/geometry and post-atlas records without
/// materializing atlas pixels. The resident route uploads only metadata and
/// CPU-only map ranges; file-backed textures are copied directly by GPU.
// Versioned transient GPU ABI: keep geometry local, intern immutable material
// and scene-lighting records by exact IEEE bits. Pointer words are absolute
// offsets in this upload, not persisted project data or floating-point IDs.
const TRIANGLE_WORDS: usize = 112;
#[cfg(test)]
const MATERIAL_SLOTS: [usize;10] = [8,9,18,19,20,58,59,60,61,69];
#[cfg(test)]
const LIGHTING_FIRST: usize = 23;
#[cfg(test)]
const LIGHTING_LAST: usize = 57;
#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq)]
struct SharedMaterial([u32;40]);
#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq)]
struct SharedLighting([u32;140]);

#[cfg(test)]
fn material_slot(index: usize) -> bool { MATERIAL_SLOTS.contains(&index) }

fn append_triangle_tables(words: &mut Vec<u32>, triangles: &[Triangle]) {
    let _profile=crate::profile_capture::scope("3D packet / shared material and triangle records");
    // Deterministic first-use IDs permit exact bitwise reconstructability and
    // reuse across layers, regions, and adjacent geometry.
    let mut materials = std::collections::BTreeMap::<SharedMaterial,usize>::new();
    let mut lighting = std::collections::BTreeMap::<SharedLighting,usize>::new();
    let mut material_values = Vec::new();
    let mut light_values = Vec::new();
    let start = words.len();
    words.extend([triangles.len() as u32,0,0,0]);
    words.reserve(triangles.len() * TRIANGLE_WORDS);
    let mut previous_material: Option<(SharedMaterial,usize)> = None;
    let mut previous_light: Option<(SharedLighting,usize)> = None;
    for t in triangles {
        // Both fixed-size arrays consist of initialized 32-bit words and have
        // identical size/layout. Preserve every IEEE bit, including signed zero.
        let bits: [[u32;4];72] = unsafe { std::mem::transmute(t.packet) };
        let flat=bits.as_flattened();
        let mut m=[0u32;40];
        m[..8].copy_from_slice(&flat[32..40]);
        m[8..20].copy_from_slice(&flat[72..84]);
        m[20..36].copy_from_slice(&flat[232..248]);
        m[36..].copy_from_slice(&flat[276..280]);
        let material=SharedMaterial(m);
        let light=SharedLighting(flat[92..232].try_into().expect("fixed light layout"));
        let mid=match previous_material {
            Some((key,id)) if key==material => id,
            _ => { let id=*materials.entry(material).or_insert_with(|| {let id=material_values.len();material_values.push(material);id});previous_material=Some((material,id));id }
        };
        let lid=match previous_light {
            Some((key,id)) if key==light => id,
            _ => { let id=*lighting.entry(light).or_insert_with(|| {let id=light_values.len();light_values.push(light);id});previous_light=Some((light,id));id }
        };
        words.extend([mid as u32,lid as u32,t.wire_edges,0]);
        // Copy the remaining contiguous geometry ranges in ABI order.
        words.extend_from_slice(&flat[..32]);
        words.extend_from_slice(&flat[40..72]);
        words.extend_from_slice(&flat[84..92]);
        words.extend_from_slice(&flat[248..276]);
        words.extend_from_slice(&flat[280..288]);
    }
    let material_start=words.len();
    for m in &material_values {words.extend(m.0);}
    let lighting_start=words.len();
    for l in &light_values {words.extend(l.0);}
    for i in 0..triangles.len() {
        let base=start+4+i*TRIANGLE_WORDS;
        words[base]=(material_start+words[base] as usize*40) as u32;
        words[base+1]=(lighting_start+words[base+1] as usize*140) as u32;
    }
    words[start+1]=material_values.len() as u32;
    words[start+2]=light_values.len() as u32;
}

// Camera-independent projected-source packet blocks. Only the source-template
// cache can provide process-local tokens, after exact world/material matching.
// The block is normalized to local material/light IDs, so source order and
// global first-use material ordering are preserved when composing a group.
struct PackedFaceBlock {
    token:u64,
    epoch:u64,
    words:Vec<u32>,
    validated_atlas:std::cell::Cell<usize>,
}
thread_local! {
    static PACKED_STATIC_FACES:std::cell::RefCell<Vec<std::rc::Rc<PackedFaceBlock>>>=const{std::cell::RefCell::new(Vec::new())};
}
const PACKED_STATIC_LIMIT:usize=48*1024*1024;
fn cached_packed_block(token:u64,count:usize)->Option<std::rc::Rc<PackedFaceBlock>>{
    let epoch=CACHE_EPOCH.load(Ordering::SeqCst);
    PACKED_STATIC_FACES.with(|slot|{
        let mut entries=slot.borrow_mut();entries.retain(|b|b.epoch==epoch);
        let index=entries.iter().position(|b|b.token==token&&b.words[0]as usize==count)?;
        let block=entries.remove(index);entries.push(block.clone());Some(block)
    })
}
fn normalized_face_block(triangles:&[Triangle])->Vec<u32>{
    let mut words=Vec::new();append_triangle_tables(&mut words,triangles);
    let mat_start=4+triangles.len()*TRIANGLE_WORDS;
    let light_start=mat_start+words[1]as usize*40;
    for record in words[4..mat_start].chunks_exact_mut(TRIANGLE_WORDS){
        record[0]=(record[0]-mat_start as u32)/40;
        record[1]=(record[1]-light_start as u32)/140;
    }
    words
}
fn get_packed_block(range:StaticFaceRange,triangles:&[Triangle],atlas_count:usize)->std::rc::Rc<PackedFaceBlock>{
    if let Some(block)=cached_packed_block(range.token,range.count){
        // Current atlas count was validated by the planner, or >= the
        // already qualified range. A smaller real atlas is checked afresh.
        block.validated_atlas.set(block.validated_atlas.get().min(atlas_count));
        crate::profile_capture::count("3D packed static source faces reused",range.count as u64);
        return block;
    }
    let mut words=normalized_face_block(triangles);
    // The appended shared material/light tail can double Vec capacity.
    // Retain only actual packet words so independent large layers fit the bounded cache.
    words.shrink_to_fit();
    let block=std::rc::Rc::new(PackedFaceBlock{token:range.token,epoch:CACHE_EPOCH.load(Ordering::SeqCst),words,validated_atlas:std::cell::Cell::new(atlas_count)});
    let bytes=block.words.capacity()*4;
    if bytes<=PACKED_STATIC_LIMIT{
        PACKED_STATIC_FACES.with(|slot|{
            let mut entries=slot.borrow_mut();
            while entries.iter().map(|e|e.words.capacity()*4).sum::<usize>().saturating_add(bytes)>PACKED_STATIC_LIMIT&&!entries.is_empty(){entries.remove(0);}
            entries.push(block.clone());
            crate::profile_capture::count("3D packed static source retained bytes",entries.iter().map(|e|e.words.capacity()*4).sum::<usize>()as u64);
        });
    }
    crate::profile_capture::count("3D packed static source cache miss",1);
    block
}
fn append_triangle_tables_cached(words:&mut Vec<u32>,triangles:TriangleView<'_>,ranges:&[StaticFaceRange],atlas_count:usize)->Result<()>{
    if ranges.is_empty(){
        append_triangle_tables(words,triangles.span(0,triangles.len()).ok_or_else(||fail("invalid flat raster plan"))?);
        return Ok(());
    }
    let _profile=crate::profile_capture::scope("3D packet / cached static blocks and shared tables");
    // Resolve global first-use table IDs before emitting geometry. This is
    // exactly the old deterministic order, but each record's material/light
    // pointer is relocated once directly to its final absolute offset.
    // Cached blocks are borrowed by Rc; only small per-block ID maps are new.
    let mut blocks:Vec<std::rc::Rc<PackedFaceBlock>>=Vec::new();
    let dynamic_block=|span:&[Triangle]|std::rc::Rc::new(PackedFaceBlock{
        token:0,epoch:0,words:normalized_face_block(span),validated_atlas:std::cell::Cell::new(atlas_count)});
    let mut at=0usize;
    for range in ranges{
        if at<range.start{
            blocks.push(dynamic_block(triangles.span(at,range.start).ok_or_else(||fail("invalid dynamic raster gap"))?));
        }
        let end=range.start+range.count;
        let span=triangles.span(range.start,end).ok_or_else(||fail("invalid static raster span"))?;
        blocks.push(get_packed_block(*range,span,atlas_count));at=end;
    }
    if at<triangles.len(){
        blocks.push(dynamic_block(triangles.span(at,triangles.len()).ok_or_else(||fail("invalid dynamic raster tail"))?));
    }
    let mut materials=std::collections::BTreeMap::<SharedMaterial,usize>::new();
    let mut lighting=std::collections::BTreeMap::<SharedLighting,usize>::new();
    let mut material_values=Vec::new();let mut light_values=Vec::new();
    let mut maps=Vec::with_capacity(blocks.len());
    for block in &blocks{
        let block=&block.words;
        let geometry_end=4+block[0]as usize*TRIANGLE_WORDS;
        let material_end=geometry_end+block[1]as usize*40;
        let mut mids=Vec::with_capacity(block[1]as usize);
        for m in block[geometry_end..material_end].chunks_exact(40){
            let m=SharedMaterial(m.try_into().unwrap());
            let id=*materials.entry(m).or_insert_with(||{let id=material_values.len();material_values.push(m);id});
            mids.push(id);
        }
        let mut lids=Vec::with_capacity(block[2]as usize);
        for l in block[material_end..].chunks_exact(140){
            let l=SharedLighting(l.try_into().unwrap());
            let id=*lighting.entry(l).or_insert_with(||{let id=light_values.len();light_values.push(l);id});
            lids.push(id);
        }
        maps.push((geometry_end,mids,lids));
    }
    let start=words.len();
    let material_start=start+4+triangles.len()*TRIANGLE_WORDS;
    let lighting_start=material_start+material_values.len()*40;
    words.extend([triangles.len()as u32,material_values.len()as u32,light_values.len()as u32,0]);
    words.reserve(triangles.len()*TRIANGLE_WORDS+material_values.len()*40+light_values.len()*140);
    for (block,(geometry_end,mids,lids)) in blocks.iter().zip(maps){
        let at=words.len();
        words.extend_from_slice(&block.words[4..geometry_end]);
        for record in words[at..].chunks_exact_mut(TRIANGLE_WORDS){
            record[0]=(material_start+mids[record[0]as usize]*40)as u32;
            record[1]=(lighting_start+lids[record[1]as usize]*140)as u32;
        }
    }
    debug_assert_eq!(words.len(),material_start);
    for m in &material_values{words.extend(m.0);}
    for l in &light_values{words.extend(l.0);}
    crate::profile_capture::count("3D static-plan record second relocation avoided",triangles.len() as u64);
    Ok(())
}

// The opaque shadow/AO packet has no camera/material fields. Keep the
// exact world caster array and original BVH's ordered GPU words together.
// Transparent transport/image casters retain their independent order and
// dynamic atlas/material payload. No hash collisions or float tolerance.
struct OpaqueCasterPacket {
    epoch:u64,
    positions:Vec<crate::scene_lights::Occluder>,
    use_bvh:bool,
    refitted:bool,
    records:Vec<u32>,
    tree:Vec<u32>,
}
thread_local! {
    static OPAQUE_CASTER_PACKET:std::cell::RefCell<Option<Arc<OpaqueCasterPacket>>>=const{std::cell::RefCell::new(None)};
}
// Opt-in, geometry-only CPU packet shared across explicit Interactive workers.
// No light/material/atlas data and no refitted approximation enters this tier.
// Same 16MiB bound as one existing worker-local packet; entries share Arcs.
const SHARED_OPAQUE_LIMIT:usize=16*1024*1024;
static SHARED_OPAQUE_PACKETS:OnceLock<Mutex<Vec<Arc<OpaqueCasterPacket>>>>=OnceLock::new();
fn opaque_packet_bytes(p:&OpaqueCasterPacket)->usize{
    p.positions.capacity()*std::mem::size_of::<crate::scene_lights::Occluder>()+(p.records.capacity()+p.tree.capacity())*4
}
fn same_opaque_packet(p:&OpaqueCasterPacket,casters:&[crate::scene_lights::Occluder],use_bvh:bool,allow_refit:bool,epoch:u64)->bool{
    p.epoch==epoch&&p.use_bvh==use_bvh&&(!p.refitted||allow_refit)&&
        exact_numeric_f64(p.positions.as_flattened().as_flattened(),casters.as_flattened().as_flattened())
}
fn exact_numeric_f64(a:&[f64],b:&[f64])->bool{
    a.len()==b.len() && unsafe{
        std::slice::from_raw_parts(a.as_ptr().cast::<u8>(),std::mem::size_of_val(a))==
        std::slice::from_raw_parts(b.as_ptr().cast::<u8>(),std::mem::size_of_val(b))
    }
}
fn exact_numeric_f32(a:&[f32],b:&[f32])->bool{
    a.len()==b.len() && unsafe{
        std::slice::from_raw_parts(a.as_ptr().cast::<u8>(),std::mem::size_of_val(a))==
        std::slice::from_raw_parts(b.as_ptr().cast::<u8>(),std::mem::size_of_val(b))
    }
}
fn opaque_caster_probe(casters:&[crate::scene_lights::Occluder],use_bvh:bool,allow_refit:bool)->Option<Arc<OpaqueCasterPacket>>{
    if casters.len()<128{return None;}
    let _profile=crate::profile_capture::scope("3D packet / exact opaque caster packet identity");
    let epoch=CACHE_EPOCH.load(Ordering::SeqCst);
    let local=OPAQUE_CASTER_PACKET.with(|slot|{
        let mut entry=slot.borrow_mut();if entry.as_ref().is_some_and(|e|e.epoch!=epoch){*entry=None;}
        entry.as_ref().filter(|e|same_opaque_packet(e,casters,use_bvh,allow_refit,epoch)).cloned()
    });
    if local.is_some()||!crate::scene_stage_cache::shared_bvh_requested(){return local;}
    let mut packets=SHARED_OPAQUE_PACKETS.get_or_init(Default::default).try_lock().ok()?;
    if CACHE_EPOCH.load(Ordering::SeqCst)!=epoch{return None;}
    packets.retain(|p|p.epoch==epoch);
    let i=packets.iter().position(|p|same_opaque_packet(p,casters,use_bvh,false,epoch))?;
    let p=packets.remove(i);packets.push(p.clone());
    OPAQUE_CASTER_PACKET.with(|slot|*slot.borrow_mut()=Some(p.clone()));
    crate::profile_capture::count("3D cross-worker exact opaque caster packet hit",1);
    Some(p)
}
fn opaque_caster_packet(casters:&[crate::scene_lights::Occluder],use_bvh:bool,probe:Option<Arc<OpaqueCasterPacket>>,allow_refit:bool)->Arc<OpaqueCasterPacket>{
    if let Some(hit)=probe{
        crate::profile_capture::count("3D opaque caster packed records reused",casters.len()as u64);
        return hit;
    }
    let build_epoch=CACHE_EPOCH.load(Ordering::SeqCst);
    let mut ordered=Vec::new();
    let (tree,refitted)=if use_bvh{
        let _scope=crate::profile_capture::scope("3D packet / shadow and AO BVH");
        ordered.extend_from_slice(casters);
        let (tree,refitted)=cached_geometry_bvh_mode(&mut ordered,|t|t,allow_refit);
        crate::profile_capture::count("3D shadow/AO BVH nodes",(tree.len()/SHADOW_NODE_WORDS)as u64);
        (tree,refitted)
    }else{(Vec::new(),false)};
    let source=if tree.is_empty(){casters}else{&ordered};
    let mut records=Vec::with_capacity(source.len()*12);
    for triangle in source{
        for point in triangle {
            records.extend(point.map(|v|(v as f32).to_bits()));records.push(0);
        }
    }
    let cache=Arc::new(OpaqueCasterPacket{epoch:build_epoch,positions:casters.to_vec(),use_bvh,refitted,records,tree});
    if casters.len()>=128{
        let bytes=opaque_packet_bytes(&cache);
        if bytes<=16*1024*1024 && CACHE_EPOCH.load(Ordering::SeqCst)==build_epoch{
            OPAQUE_CASTER_PACKET.with(|slot|*slot.borrow_mut()=Some(cache.clone()));
            crate::profile_capture::count("3D opaque caster exact packet retained bytes",bytes as u64);
            if !cache.refitted&&crate::scene_stage_cache::shared_bvh_requested(){
                if let Ok(mut packets)=SHARED_OPAQUE_PACKETS.get_or_init(Default::default).try_lock(){
                    if CACHE_EPOCH.load(Ordering::SeqCst)==build_epoch{
                        packets.retain(|p|p.epoch==build_epoch);
                        if !packets.iter().any(|p|same_opaque_packet(p,casters,use_bvh,false,build_epoch)){
                            while !packets.is_empty()&&(packets.len()>=2||packets.iter().map(|p|opaque_packet_bytes(p)).sum::<usize>()+bytes>SHARED_OPAQUE_LIMIT){packets.remove(0);}
                            packets.push(cache.clone());
                        }
                        crate::profile_capture::count("3D shared exact opaque caster bytes",packets.iter().map(|p|opaque_packet_bytes(p)).sum::<usize>()as u64);
                    }
                }
            }
        }
        crate::profile_capture::count("3D opaque caster packet cache miss",1);
    }
    cache
}

// Keep a bounded, exact GPU-record cache separately from camera-specific
// raster triangles. Only GPU-consumed fields participate; CPU-only sampling
// handles/UVs are not serialized by this path.
struct RayPacketCache {
    epoch:u64,
    geometry:Vec<crate::ray_scene::ReflectionTriangle>,
    relative_words:std::rc::Rc<Vec<u32>>,
    qualified_atlas:Option<usize>,
}
thread_local! {
    static RAY_PACKET:std::cell::RefCell<Option<RayPacketCache>>=const{std::cell::RefCell::new(None)};
}
fn same_ray_packet(a:&crate::ray_scene::ReflectionTriangle,b:&crate::ray_scene::ReflectionTriangle)->bool {
    a.receiver_mask==b.receiver_mask && a.triplanar==b.triplanar && exact_numeric_f64(a.points.as_flattened(),b.points.as_flattened()) &&
    exact_numeric_f64(a.gpu_uv.as_flattened(),b.gpu_uv.as_flattened()) &&
    exact_numeric_f64(&a.material.base_color,&b.material.base_color) &&
    exact_numeric_f64(&a.material.emission,&b.material.emission) &&
    exact_numeric_f64(&a.material.bsdf,&b.material.bsdf) &&
    a.mapped==b.mapped &&
    a.material.supported==b.material.supported &&
    a.material.pbr==b.material.pbr &&
    a.material.emission_follows_texture==b.material.emission_follows_texture &&
    exact_numeric_f32(&a.texture_info,&b.texture_info) &&
    exact_numeric_f32(&a.texture_mapping,&b.texture_mapping) &&
    a.dielectric_id==b.dielectric_id && a.mapped_scatter==b.mapped_scatter && a.optical_info==b.optical_info && a.emission_mask==b.emission_mask &&
    match (&a.dielectric_normals,&b.dielectric_normals) {
        (Some(a),Some(b))=>exact_numeric_f64(a.as_flattened(),b.as_flattened()),
        (None,None)=>true,
        _=>false,
    }
}
struct RayPacketProbe{
    words:std::rc::Rc<Vec<u32>>,
    qualified_atlas:Option<usize>,
    retained_bytes:u64,
}
fn probe_ray_packet(geometry:&[crate::ray_scene::ReflectionTriangle])->Option<RayPacketProbe>{
    if geometry.len()<128{return None;}
    let _profile=crate::profile_capture::scope("3D packet / exact secondary ray packet identity");
    let epoch=CACHE_EPOCH.load(Ordering::SeqCst);
    RAY_PACKET.with(|slot|{
        let mut cache=slot.borrow_mut();if cache.as_ref().is_some_and(|e|e.epoch!=epoch){*cache=None;}
        cache.as_ref().filter(|e|e.geometry.len()==geometry.len()&&e.geometry.iter().zip(geometry).all(|(a,b)|same_ray_packet(a,b))).map(|entry|RayPacketProbe{
            words:entry.relative_words.clone(),qualified_atlas:entry.qualified_atlas,
            retained_bytes:(entry.geometry.capacity()*std::mem::size_of::<crate::ray_scene::ReflectionTriangle>()+entry.relative_words.capacity()*4)as u64,
        })
    })
}
// Single-bounce reflection ray records carry unprojected positions and
// secondary material values alongside the sorted face. Their material
// association survives BVH reordering; unsupported opaque hit materials
// still block farther hits and fall back to environment shading.
#[cfg(test)]
fn append_reflection_geometry(words:&mut Vec<u32>,start:usize,geometry:&[crate::ray_scene::ReflectionTriangle]){
    append_reflection_geometry_qualified(words,start,geometry,probe_ray_packet(geometry),None);
}
fn append_reflection_geometry_qualified(words:&mut Vec<u32>, start:usize, geometry:&[crate::ray_scene::ReflectionTriangle],probe:Option<RayPacketProbe>,validated_atlas:Option<usize>) {
    if geometry.is_empty(){return;}
    let _records_profile=crate::profile_capture::scope("3D packet / ray geometry records (inclusive)");
    let cache_epoch=CACHE_EPOCH.load(Ordering::SeqCst);
    let cache_enabled=geometry.len()>=128;
    let offset=words.len();
    if let Some(probe)=probe{
        words[start+3]=offset as u32;
        words.extend_from_slice(&probe.words);
        words[offset+1]+=offset as u32;
        crate::profile_capture::count("3D exact ray packet cache hit",1);
        crate::profile_capture::count("3D ray packet retained bytes",probe.retained_bytes);
        if let Some(size)=validated_atlas{
            RAY_PACKET.with(|slot|if let Some(entry)=slot.borrow_mut().as_mut(){
                if std::rc::Rc::ptr_eq(&entry.relative_words,&probe.words){entry.qualified_atlas=Some(entry.qualified_atlas.map_or(size,|old|old.min(size)));}
            });
        }
        return;
    }
    if cache_enabled {crate::profile_capture::count("3D exact ray packet cache miss",1);}
    let mut ordered=geometry.to_vec();
    let tree={
        let _tree_profile=crate::profile_capture::scope("3D packet / reflection and refraction BVH");
        // Secondary nearest-hit ties can be traversal-order dependent.
        // Keep the exact reference tree/order until stable hit IDs qualify
        // a future ray refit. Adaptive opaque any-hit refits are independent.
        cached_geometry_bvh_mode(&mut ordered,|r|&r.points,false).0
    };
    crate::profile_capture::count("3D reflection/refraction BVH nodes",(tree.len()/SHADOW_NODE_WORDS) as u64);
    words[start+3]=offset as u32;
    let extras=ordered.iter().map(|r|if let Some(t)=&r.triplanar{(if t.normal.is_some(){32}else{16})+if t.bump[0]!=0.{8}else{0}}else if let Some(m)=&r.mapped{20+if m.residual!=[0.;2]{4}else{0}}else{0}).sum::<usize>()+4*ordered.iter().filter(|r|r.mapped_scatter.is_some()).count()+4*ordered.iter().filter(|r|r.optical_info.is_some()).count()+4*ordered.iter().filter(|r|r.emission_mask.is_some()).count();
    let fixed=offset+4+40*ordered.len();
    words.extend([ordered.len() as u32,(fixed+extras) as u32,0,0]);
    let mut auxiliary=Vec::with_capacity(extras);
    for record in ordered {
        let relative=if record.triplanar.is_some()||record.mapped.is_some(){(fixed+auxiliary.len()-words.len()) as u32}else{0};
        if let Some(tri)=&record.triplanar{
            for corner in tri.local {auxiliary.extend(corner.map(f32::to_bits));}
            auxiliary.extend(tri.data_info.map(f32::to_bits));
            if let Some(n)=&tri.normal{
                auxiliary.extend(n.normal_info.map(f32::to_bits));
                for basis in n.basis{auxiliary.extend([basis[0],basis[1],basis[2],0.].map(f32::to_bits));}
            }
            if tri.bump[0]!=0.{
                auxiliary.extend([tri.bump[0],tri.bump[1],tri.bump[2],0.].map(f32::to_bits));
                auxiliary.extend([tri.realized[0],tri.realized[1],tri.realized[2],0.].map(f32::to_bits));
            }
        }else if let Some(m)=&record.mapped{
            auxiliary.extend(m.normal_info.map(f32::to_bits));
            auxiliary.extend(m.data_info.map(f32::to_bits));
            auxiliary.extend([m.cavity,if m.has_basis{1.}else{0.},m.bump[0],m.bump[1]].map(f32::to_bits));
            for (i,tangent) in m.tangent.into_iter().enumerate(){auxiliary.extend([tangent[0],tangent[1],tangent[2],if i==0{m.bump[2]}else if m.residual!=[0.;2]{1.}else{0.}].map(f32::to_bits));}
            if m.residual!=[0.;2]{auxiliary.extend([m.residual[0],m.residual[1],0.,0.].map(f32::to_bits));}
        }
        if let Some(mut s)=record.mapped_scatter {if record.optical_info.is_some(){s[3]=-s[3];}auxiliary.extend(s.map(f32::to_bits));}
        if let Some(info)=record.optical_info{auxiliary.extend(info.map(f32::to_bits));}
        if let Some(rgb)=record.emission_mask{auxiliary.extend([rgb[0],rgb[1],rgb[2],0.].map(f32::to_bits));}
        for (index,point) in record.points.into_iter().enumerate() {
            words.extend(point.map(|v|(v as f32).to_bits()));
            // Spare xyz-record padding stores the authored smooth medium
            // boundary normals without increasing ray-record stride.
            let oct=record.dielectric_normals.map_or(0,|ns|{
                let n=ns[index];let sum=(n[0].abs()+n[1].abs()+n[2].abs()).max(1e-12);
                let x=n[0]/sum;let y=n[1]/sum;
                let (x,y)=if n[2]<0. {((1.-y.abs())*if x>=0. {1.}else{-1.},(1.-x.abs())*if y>=0. {1.}else{-1.})}else{(x,y)};
                let pack=|v:f64|((v.clamp(-1.,1.)*32767.).round() as i16) as u16 as u32;
                pack(x)|(pack(y)<<16)
            });
            words.push(oct);
        }
        words.extend(record.material.base_color.map(|v|(v as f32).to_bits()));
        words.push(if record.material.supported {record.receiver_mask.map_or(1f32,|m|2.+m as f32).to_bits()}else{0});
        if record.triplanar.is_some()||record.mapped.is_some(){
            // Record-relative pointer survives BVH sort and packet relocation.
            // A distinct optional mask radiance tail in the otherwise
            // unused material word. Legacy mapped/tri words unchanged.
            words.extend([relative,record.triplanar.as_ref().map_or(0.,|t|t.cavity).to_bits(),u32::from(record.triplanar.as_ref().is_some_and(|t|t.bump[0]!=0.)),if record.emission_mask.is_some(){1f32.to_bits()}else{0}]);
        }else{
            words.extend(record.material.emission.map(|v|(v as f32).to_bits()));
            words.push(if record.material.emission_follows_texture {1f32.to_bits()}else{0});
        }
        words.extend([record.gpu_uv[0][0],record.gpu_uv[0][1],record.gpu_uv[1][0],record.gpu_uv[1][1]].map(|v|(v as f32).to_bits()));
        words.extend([record.gpu_uv[2][0],record.gpu_uv[2][1],if record.material.pbr {1.}else{0.},if record.dielectric_normals.is_some(){if record.dielectric_id==0 && (record.texture_info[3]<0.||record.triplanar.is_some()||record.mapped.is_some()){-0.0}else{-(record.dielectric_id as f64)}}else{record.dielectric_id as f64}].map(|v|(v as f32).to_bits()));
        words.extend(record.texture_info.map(f32::to_bits));
        words.extend(record.texture_mapping.map(f32::to_bits));
        words.extend(record.material.bsdf.map(|v|(v as f32).to_bits()));
    }
    words.extend(auxiliary);
    words.extend(tree);
    if cache_enabled {
        let mut relative_words=words[offset..].to_vec();
        // The header's tree pointer is the only absolute value in this
        // region. Convert it to a local offset, and relocate on reuse.
        relative_words[1]-=offset as u32;
        RAY_PACKET.with(|slot|*slot.borrow_mut()=Some(RayPacketCache{
            epoch:cache_epoch,geometry:geometry.to_vec(),relative_words:std::rc::Rc::new(relative_words),qualified_atlas:validated_atlas,
        }));
    }

}

#[cfg(test)]
pub(crate) fn diagnostic_world_ray_packet_bytes(casters:&[crate::scene_lights::Occluder],geometry:&[crate::ray_scene::ReflectionTriangle],allow_refit:bool)->(usize,usize){
    let shadow=opaque_caster_packet(casters,true,opaque_caster_probe(casters,true,allow_refit),allow_refit);
    let mut words=vec![0u32;4];append_reflection_geometry_qualified(&mut words,0,geometry,probe_ray_packet(geometry),None);
    ((shadow.records.len()+shadow.tree.len())*4,(words.len()-4)*4)
}
fn words_to_le_bytes(words:&[u32])->Vec<u8> {
    #[cfg(target_endian="little")]
    {
        // u32 values are fully initialized; a same-length byte view has
        // alignment 1 and lives only until the owned byte copy is made.
        unsafe { std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), std::mem::size_of_val(words)) }.to_vec()
    }
    #[cfg(target_endian="big")]
    {
        words.iter().copied().flat_map(u32::to_le_bytes).collect()
    }
}

// Keep the original aligned word allocation alive through native upload.
// A byte view borrows initialized u32 storage, rather than duplicating the
// entire scene packet. Big-endian hosts normalize words in place first.
// The allocation is always owned and dropped as Vec<u32> (same alignment).
#[derive(Debug,PartialEq,Eq)]
struct PackedSceneBytes(Vec<u32>);
impl PackedSceneBytes {
    fn from_words(words:Vec<u32>)->Self {
        #[cfg(target_endian="big")]
        let mut words=words;
        #[cfg(target_endian="big")]
        words.iter_mut().for_each(|v|*v=v.to_le());
        Self(words)
    }
    fn or_word(&mut self,index:usize,bits:u32) {
        self.0[index]=(u32::from_le(self.0[index])|bits).to_le();
    }
}
impl std::ops::Deref for PackedSceneBytes {
    type Target=[u8];
    fn deref(&self)->&[u8] {
        // All u32 bit patterns are initialized and valid; read-only bytes
        // borrow the live properly aligned allocation for this lifetime.
        unsafe { std::slice::from_raw_parts(self.0.as_ptr().cast::<u8>(),std::mem::size_of_val(self.0.as_slice())) }
    }
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn pack_scene_sections_mode(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &[Triangle],
    atlas_texel_count: usize,
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    image_casters: &[ImageCaster],
    reflection_geometry: &[crate::ray_scene::ReflectionTriangle],
    background: &[[f32; 4]],
    requested_gpu_bins:Option<u32>,
    static_ranges:&[StaticFaceRange],
) -> Result<(PackedSceneBytes, PackedSceneBytes, usize, usize,Option<u32>)> {
    pack_scene_sections_view_mode(w,h,samples,TriangleView::Flat(triangles),atlas_texel_count,
        occluders,transparent_occluders,image_casters,reflection_geometry,background,requested_gpu_bins,static_ranges)
}
#[allow(clippy::too_many_arguments)]
fn pack_scene_sections_view_mode(
    w: u32,
    h: u32,
    samples: u32,
    triangles: TriangleView<'_>,
    atlas_texel_count: usize,
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    image_casters: &[ImageCaster],
    reflection_geometry: &[crate::ray_scene::ReflectionTriangle],
    background: &[[f32; 4]],
    requested_gpu_bins:Option<u32>,
    static_ranges:&[StaticFaceRange],
) -> Result<(PackedSceneBytes, PackedSceneBytes, usize, usize,Option<u32>)> {
    pack_scene_sections_view_addressing(w,h,samples,triangles,atlas_texel_count,occluders,
        transparent_occluders,image_casters,reflection_geometry,background,requested_gpu_bins,static_ranges,false)
}
// Both world streams use checked u32 offsets and full-width BVH records.
// Above the old aggregate count, bound host construction before allocating
// packet vectors (worst case: 2 nodes/face, 40 secondary auxiliary words).
// Actual packet bytes and real storage/working-set limits are still checked
// by the existing resident admission and GPU resource ledger.
const WORLD_PACKET_EXTENSION_MAX_BYTES:usize=192*1024*1024;
const WORLD_HOST_EXTENSION_MAX_BYTES:usize=512*1024*1024;
fn expanded_world_packet_fits(opaque:usize,secondary:usize,transparent:usize,local_words:usize)->bool{
    let packet=opaque.checked_mul((12+2*12)*4).and_then(|n|n.checked_add(secondary.checked_mul((40+40+2*12)*4)?))
        .and_then(|n|n.checked_add(transparent.checked_mul(16*4)?)).and_then(|n|n.checked_add(local_words.checked_mul(4)?));
    let host=opaque.checked_mul(4*std::mem::size_of::<crate::scene_lights::Occluder>()).and_then(|n|n.checked_add(secondary.checked_mul(4*std::mem::size_of::<crate::ray_scene::ReflectionTriangle>())?))
        .and_then(|n|n.checked_add(packet?));
    packet.is_some_and(|n|n<=WORLD_PACKET_EXTENSION_MAX_BYTES)&&host.is_some_and(|n|n<=WORLD_HOST_EXTENSION_MAX_BYTES)
}
fn opaque_header_count(flags:u32,packed:u32)->u32{(flags&0xffff0000)|(packed&0xffff)}
fn set_opaque_header_count(flags:&mut u32,packed:&mut u32,count:usize)->Result<()>{
    let n=u32::try_from(count).map_err(|_|fail("opaque caster count overflow"))?;
    if count>crate::scene_lights::MAX_OPAQUE_SHADOW_TRIANGLES{return Err(fail("opaque caster limit"))}
    *flags=(*flags&0xffff)|(n&0xffff0000);
    *packed=(*packed&0xffff0000)|(n&0xffff);
    debug_assert_eq!(opaque_header_count(*flags,*packed),n);
    Ok(())
}
#[allow(clippy::too_many_arguments)]
fn pack_scene_sections_view_addressing(
    w: u32,
    h: u32,
    samples: u32,
    triangles: TriangleView<'_>,
    atlas_texel_count: usize,
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    image_casters: &[ImageCaster],
    reflection_geometry: &[crate::ray_scene::ReflectionTriangle],
    background: &[[f32; 4]],
    requested_gpu_bins:Option<u32>,
    static_ranges:&[StaticFaceRange],
    wide_atlas:bool,
) -> Result<(PackedSceneBytes, PackedSceneBytes, usize, usize,Option<u32>)> {
    let _packing_profile=crate::profile_capture::scope("3D packet / total planning and packing (inclusive)");
    if triangles.len()>MAX_VISIBLE_RASTER_TRIANGLES
        || (triangles.len()>LEGACY_VISIBLE_RASTER_TRIANGLES&&!expanded_raster_fits(triangles.len())){
        return Err(fail("visible raster geometry exceeds bounded host/packet planning limit"));
    }
    if triangles.len()>LEGACY_VISIBLE_RASTER_TRIANGLES{
        crate::profile_capture::count("3D expanded visible raster faces",triangles.len()as u64);
    }
    let local_shadow=match triangles{TriangleView::Plan(p)=>p.local_shadow.as_ref(),_=>None};
    let local_faces=local_shadow.map_or(0,|p|p.faces);
    let aggregate=occluders.len().checked_add(local_faces).ok_or_else(||fail("opaque caster count overflow"))?;
    let transparent_count=transparent_occluders.len().checked_add(image_casters.len()).ok_or_else(||fail("transparent caster count overflow"))?;
    if aggregate>crate::scene_lights::MAX_OPAQUE_SHADOW_TRIANGLES || reflection_geometry.len()>crate::scene_lights::MAX_SECONDARY_RAY_TRIANGLES || transparent_count>4096{
        return Err(fail("world caster/secondary count exceeds bounded planner"));
    }
    if (aggregate>crate::scene_lights::LEGACY_OPAQUE_SHADOW_TRIANGLES||reflection_geometry.len()>crate::scene_lights::LEGACY_OPAQUE_SHADOW_TRIANGLES)
        && !expanded_world_packet_fits(occluders.len(),reflection_geometry.len(),transparent_count,local_shadow.map_or(0,|p|p.words.len())){
        return Err(fail("expanded world geometry exceeds bounded host/packet byte planning limit"));
    }
    if aggregate>crate::scene_lights::LEGACY_OPAQUE_SHADOW_TRIANGLES||reflection_geometry.len()>crate::scene_lights::LEGACY_OPAQUE_SHADOW_TRIANGLES{
        crate::profile_capture::count("3D expanded world opaque caster faces",aggregate as u64);
        crate::profile_capture::count("3D expanded world secondary faces",reflection_geometry.len()as u64);
    }
    let ray_probe=probe_ray_packet(reflection_geometry);
    let ray_already_valid=ray_probe.as_ref().is_some_and(|p|p.qualified_atlas.is_some_and(|n|n<=atlas_texel_count));
    if ray_already_valid{crate::profile_capture::count("3D secondary ray records skip prior exact validation",reflection_geometry.len()as u64);}
    let use_ao=triangles.iter().any(|t|t.packet[23][1]>0.);
    if let Some(p)=local_shadow {
        if use_ao||!reflection_geometry.is_empty()||p.words.first().copied()!=Some(p.words.len()as u32)
            ||p.faces>crate::scene_lights::LEGACY_OPAQUE_SHADOW_TRIANGLES{
            return Err(fail("local opaque shadow packet not certified for AO/secondary/invalid count"));
        }
    }
    let use_opaque_bvh=occluders.len()>LINEAR_OPAQUE_SHADOW_LIMIT||(use_ao&&occluders.len()>64);
    // Direct opaque shadows query any hit, whereas AO's legacy nearest
    // distance uses a previous-hit-dependent bias. Its exact numerical
    // result can therefore depend on traversal order. Keep AO on the
    // exact reference build, including when toggled on after a shadow refit.
    let allow_opaque_refit=preview_refit_allowed()&&!use_ao;
    let opaque_probe=opaque_caster_probe(occluders,use_opaque_bvh,allow_opaque_refit);
    if opaque_probe.is_some(){crate::profile_capture::count("3D opaque caster records skip prior exact validation",occluders.len()as u64);}
    if w == 0
        || h == 0
        || w > crate::document::MAX_GPU_CANVAS_DIMENSION
        || h > crate::document::MAX_GPU_CANVAS_DIMENSION
        || w as u64 * h as u64 > crate::document::MAX_GPU_CANVAS_PIXELS
        || ![1, 4, 16, 64].contains(&samples)
        || reflection_geometry.len()>crate::scene_lights::MAX_SECONDARY_RAY_TRIANGLES
        || (!ray_already_valid && {let _world_validation=crate::profile_capture::scope("3D packet / finite secondary ray validation");reflection_geometry.iter().any(|r|{
            let invalid=r.points.iter().flatten().chain(r.gpu_uv.iter().flatten()).chain(r.material.base_color.iter()).chain(r.material.emission.iter()).chain(r.material.bsdf.iter()).any(|v|!(*v as f32).is_finite())
                || r.texture_info.iter().chain(r.texture_mapping.iter()).any(|v|!v.is_finite());
            let [offset,width,height,code]=r.texture_info;
            let atlas_ok=|info:[f32;4]|{
                let [offset,width,height,code]=info;
                code==0.||(code>0.&&crate::gpu_atlas_address::reference_fits(offset,width,height,atlas_texel_count,wide_atlas))
            };
            let tri_invalid=r.triplanar.as_ref().is_some_and(|t|{
                let bump_invalid=t.bump.iter().chain(t.realized.iter()).any(|v|!v.is_finite())||(t.bump[0]!=0.&&(t.bump[0].abs()>100.||!(0. ..=1.).contains(&t.bump[1])||!(0.1 ..=8.).contains(&t.bump[2])||t.data_info[3]<=0.||r.mapped_scatter.is_some()||r.optical_info.is_some()));

                bump_invalid||!crate::triplanar::tagged(code)||!t.cavity.is_finite()||!(0. ..=2.).contains(&t.cavity)||(r.dielectric_id!=0&&r.mapped_scatter.is_none())||!atlas_ok(t.data_info)
                ||(crate::triplanar::normal_tagged(code)!=t.normal.is_some())
                ||t.normal.as_ref().is_some_and(|n|n.normal_info[3]<=0.||!atlas_ok(n.normal_info)||!crate::triplanar::valid_basis(n.basis))
                ||t.local.iter().any(|p|p[..3].iter().any(|v|!v.is_finite()||v.abs()>1.001)
                    ||!crate::triplanar::valid_normal(p[3]))
            }) || (crate::triplanar::tagged(code)!=r.triplanar.is_some());
            let mapped_invalid=r.mapped.as_ref().is_some_and(|m|{
                !crate::ray_scene::mapped_ray_tagged(code)||(r.dielectric_id!=0&&r.mapped_scatter.is_none())||r.triplanar.is_some()
                || !atlas_ok(m.normal_info)||!atlas_ok(m.data_info)||!m.cavity.is_finite()|| !(0. ..=2.).contains(&m.cavity)
                ||m.tangent.iter().flatten().any(|v|!v.is_finite())
                ||m.residual.iter().any(|v|!v.is_finite()||v.abs()>1e8)||(m.residual!=[0.;2]&&(m.bump[0]==0.||r.mapped_scatter.is_some()||r.optical_info.is_some()))||m.bump.iter().any(|v|!v.is_finite())||m.bump[0].abs()>100.||!(0. ..=1.).contains(&m.bump[1])||(m.bump[0]!=0.&&(!m.has_basis||m.data_info[3]<=0.||!(0.1 ..=8.).contains(&m.bump[2])))
            }) || (crate::ray_scene::mapped_ray_tagged(code)!=r.mapped.is_some());
            let scatter_invalid=r.mapped_scatter.is_some_and(|s|r.dielectric_id<65536||(r.mapped.is_none()&&r.triplanar.is_none())||!s[..3].iter().all(|v|(0.1..=10000.).contains(v))||!(0. ..=1.).contains(&s[3]));
            let emission_invalid=r.emission_mask.is_some_and(|rgb|
                !rgb.iter().all(|v|v.is_finite()&&(0. ..=10000.).contains(v))||r.dielectric_id!=0||r.mapped_scatter.is_some()||r.optical_info.is_some()
                ||!(r.mapped.as_ref().is_some_and(|m|m.data_info[3]>0.&&atlas_ok(m.data_info)&&m.bump[0]==0.&&m.residual==[0.;2])
                    ||r.triplanar.as_ref().is_some_and(|t|t.data_info[3]>0.&&atlas_ok(t.data_info)&&t.bump[0]==0.)));
            invalid || tri_invalid || mapped_invalid || scatter_invalid || emission_invalid || r.optical_info.is_some_and(|info|r.mapped_scatter.is_none()||info[3]<=0.||!atlas_ok(info)) || (code<0. && (r.dielectric_id!=0
                || crate::object_field::Field::unpack(code,r.texture_mapping).is_none()
                || r.gpu_uv.iter().flatten().any(|x|x.abs()>1.001)
                || r.texture_info[..3].iter().any(|x|x.abs()>1.001)))
                || (code>0. && code!=crate::ray_scene::MAPPED_RAY_TAG && !crate::gpu_atlas_address::reference_fits(offset,width,height,atlas_texel_count,wide_atlas))
        })})
        || triangles.len() > MAX_VISIBLE_RASTER_TRIANGLES
        || occluders.len() > crate::scene_lights::MAX_OPAQUE_SHADOW_TRIANGLES
        || (opaque_probe.is_none() && {let _caster_validation=crate::profile_capture::scope("3D packet / finite opaque caster validation");occluders
            .iter()
            .flatten()
            .flatten()
             .any(|v| !(*v as f32).is_finite())})
        || transparent_occluders.len().saturating_add(image_casters.len()) > 4096
        || image_casters.iter().any(|caster| {
            let [offset, width, height] = caster.atlas;
            caster.triangle.iter().flatten().any(|v| !(*v as f32).is_finite())
                || !(0. ..=1.).contains(&caster.strength)
                || !crate::gpu_atlas_address::reference_fits(offset,width,height,atlas_texel_count,wide_atlas)
        })
        || transparent_occluders.iter().any(|occluder| {
            occluder.triangle.iter().flatten().any(|v| !v.is_finite())
                || !occluder.transmission.is_finite()
                || !occluder.color.iter().all(|v| v.is_finite())
        })
        || (!background.is_empty() && background.len() != w as usize * h as usize)
        || background.iter().flatten().any(|v| !v.is_finite())
        || atlas_texel_count > if wide_atlas{crate::gpu_atlas_address::MAX_INTEGER_TEXELS}else{MAX_EXACT_ATLAS_TEXELS}
    {
        return Err(fail(
            "scene dimensions/triangle count exceed GPU planning bounds",
        ));
    }
    let binning_profile=crate::profile_capture::scope("3D packet / validate and tile binning");
    let cols = w.div_ceil(16) as usize;
    let rows = h.div_ceil(16) as usize;
    let tiles=cols*rows;
    let gpu_project_count=triangles.iter().filter(|t|t.packet[71][3]>0.5).count();
    let request=requested_gpu_bins.filter(|_|!triangles.is_empty()&&tiles>0&&tiles<=2_097_152);
    if gpu_project_count>0 && request.is_none(){return Err(fail("GPU projected records require ordered bins"));}
    crate::profile_capture::count("3D GPU projected raster source faces",gpu_project_count as u64);
    let mut bins=if request.is_none(){vec![Vec::new();tiles]}else{Vec::new()};
    let mut counts=if request.is_some(){vec![0u32;tiles]}else{Vec::new()};
    let mut references = 0usize;
    let mut range_end=0usize;
    for range in static_ranges{
        if range.count==0||range.start<range_end||range.start.checked_add(range.count).is_none_or(|end|end>triangles.len()){return Err(fail("invalid static source packet range"));}
        range_end=range.start+range.count;
    }
    let mut range_iter=static_ranges.iter().peekable();
    let mut current_static_end=0usize;
    let mut skip_validated_end=0usize;
    for (index, t) in triangles.iter().enumerate() {
        if range_iter.peek().is_some_and(|r|r.start==index){
            let range=range_iter.next().unwrap();current_static_end=range.start+range.count;
            if cached_packed_block(range.token,range.count).is_some_and(|b|b.validated_atlas.get()<=atlas_texel_count){
                skip_validated_end=current_static_end;
                crate::profile_capture::count("3D cached static source faces skip exact prior validation",range.count as u64);
            }
        }
        if index<skip_validated_end{continue;}
        if index<current_static_end && (t.packet[71][3]<=0.5||t.bounds!=[0;4]){
            return Err(fail("static range must contain only immutable GPU-projected source bounds"));
        }
        if t.packet.as_flattened().iter().any(|v| !v.is_finite()) {
            return Err(fail("nonfinite geometry"));
        }
        if t.packet[57][0] != 0. && atlas_texel_count < 43691 {
            return Err(fail("missing environment reflection atlas"));
        }
        let optical=[t.packet[59][2],t.packet[59][3],t.packet[62][3],t.packet[63][3]];
        if t.packet[9][2]<0.&&(t.packet[9][2]< -100.||t.packet[58][3]<=0.||optical[3]!=0.||t.packet[48][3]>=65536.
            ||t.packet[69][3]!=0.||t.packet[69][..3].iter().any(|v|!(0. ..=100.).contains(v))){return Err(fail("invalid emission mask packet"));}

        let projected_bump=crate::triplanar::tagged(t.packet[18][3])&&optical[3]== -1.;
        if projected_bump {
            if optical[0]==0.||optical[0].abs()>100.||!(0. ..=1.).contains(&optical[1])||!(0.1 ..=8.).contains(&optical[2])
                ||t.packet[58][3]<=0.||t.packet[48][3]>=65536.||t.packet[69][3]!=0.||t.packet[69][..3].iter().any(|v|v.abs()>1.){return Err(fail("invalid projected opaque Bump packet"));}
        }else if optical[3]== -2. {
            // Distinct from legacy authored emission RGB (blue can equal 1)
            // and from the -1 triplanar sentinel. No optical/emission reuse.
            if crate::triplanar::tagged(t.packet[18][3])||t.packet[61][1]==0.||t.packet[61][1].abs()>100.
                ||!(0. ..=1.).contains(&t.packet[61][2])||!(0.1 ..=8.).contains(&t.packet[61][3])
                ||t.packet[58][3]<=0.||t.packet[48][3]>=65536.||t.packet[69][3]!=0.
                ||t.packet[69][2]!=1.||t.packet[69][..2]==[0.;2]||t.packet[69][..2].iter().any(|v|v.abs()>1e8){
                return Err(fail("invalid opaque UV residual Bump packet"));
            }
        }else if optical[3]!=0.&&(optical[3]<=0.||!crate::gpu_atlas_address::reference_fits(optical[0],optical[1],optical[2],atlas_texel_count,wide_atlas)||t.packet[48][3]<65536.){return Err(fail("invalid subsurface optical atlas reference"));}
        for (slot, mip) in [(18, 20), (58, 59), (60, 61)] {
            let info = t.packet[slot];
            if slot==18 && crate::triplanar::tagged(info[3]){
                if t.packet[15..18].iter().any(|p|p[..3].iter().any(|v|v.abs()>1.001)||!crate::triplanar::valid_normal(p[3]))
                    || (crate::triplanar::normal_tagged(info[3])!=(t.packet[60][3]>0.))
                    || (crate::triplanar::normal_tagged(info[3])&&!crate::triplanar::valid_basis([
                        t.packet[62][..3].try_into().unwrap(),t.packet[63][..3].try_into().unwrap(),t.packet[61][1..].try_into().unwrap()
                    ])){return Err(fail("invalid triplanar material record"));}
            }
            if slot==18 && info[3]<0. {
                if crate::object_field::Field::unpack(info[3],t.packet[19]).is_none()
                    || t.packet[15..18].iter().any(|p|p[..3].iter().any(|x|x.abs()>1.001))
                    || t.packet[58][3]!=0. || t.packet[60][3]!=0. {
                    return Err(fail("invalid object-space field record"));
                }
                continue;
            }
            if info[3] != 0. {
                if !crate::gpu_atlas_address::reference_fits(info[0],info[1],info[2],atlas_texel_count,wide_atlas)
                {
                    return Err(fail("invalid texture atlas reference"));
                }
            }
            let levels = t.packet[mip][0];
            if !(0. ..=13.).contains(&levels) || levels.fract() != 0. {
                return Err(fail("invalid mip count"));
            }
            if info[3] != 0. {
                if !crate::gpu_atlas_address::mip_reference_fits(info[0],info[1],info[2],levels as usize,atlas_texel_count,wide_atlas) {
                    return Err(fail("invalid mip atlas reference"));
                }
            }
        }
        let [x, y, right, bottom] = t.bounds;
        if x > right || y > bottom || right > w as usize || bottom > h as usize {
            return Err(fail("invalid triangle bounds"));
        }
        if x == right || y == bottom {
            continue;
        }
        for by in y / 16..bottom.div_ceil(16) {
            for bx in x / 16..right.div_ceil(16) {
                references += 1;
                if references > 2_097_152 {
                    return Err(fail("scene tile references exceed bounded planner"));
                }
                if request.is_some(){counts[by*cols+bx]+=1;}else{bins[by*cols+bx].push(index as u32);}
            }
        }
    }
    let max_count=counts.iter().copied().max().unwrap_or(0);
    let ordered_capacity=request.map(|cap|(if cap==0{
        if gpu_project_count>0{triangles.len()as u32}else{max_count.max(1)}
    }else{cap}).min((2_097_152/tiles)as u32).max(1));
    // GPU-projected bounds are not known on the CPU. The GPU-only list
    // with complete source-order overflow scan is the bounded exact
    // coverage fallback; CPU-prepared layers retain their preexisting bounds.
    let gpu_only=ordered_capacity.is_some_and(|capacity|gpu_project_count>0||max_count<=capacity);
    if request.is_some() && !gpu_only {
        // The explicit cap is insufficient. Construct the full legacy
        // ordered list only for this fallback route, using validated bounds.
        bins=vec![Vec::new();tiles];
        for (index,t) in triangles.iter().enumerate(){
            let [x,y,right,bottom]=t.bounds;
            if x==right||y==bottom{continue;}
            for by in y/16..bottom.div_ceil(16){for bx in x/16..right.div_ceil(16){
                bins[by*cols+bx].push(index as u32);
            }}
        }
    }
    crate::profile_capture::count("3D raster tile references",references as u64);
    crate::profile_capture::count("3D raster tiles",tiles as u64);
    if gpu_only {
        crate::profile_capture::count("3D GPU-only tile references omitted from CPU packet",references as u64);
    }
    drop(binning_profile);
    let header=8+bins.len()*2;
    // Keep the existing shared packet, absolute ray pointers and tile list bounds.
    // The pre-triangle gap uploads even when all cached geometry is reused.
    let cones = match triangles { TriangleView::Plan(p) => p.cones.as_ref(), _ => None };
    let doors=match triangles{TriangleView::Plan(p)=>p.barn_doors.as_ref(),_=>None};
    let links=match triangles{TriangleView::Plan(p)=>p.link_sh0.as_ref(),_=>None};
    if (doors.is_some()||links.is_some())&&cones.is_none(){return Err(fail("optional light table needs cone suffix"))}
    let triangle_start = header + (if gpu_only { 0 } else { references })
        + (if links.is_some(){1024}else{0})
        + (if doors.is_some(){128}else{0})
        + (if cones.is_some() { 64 } else { 0 });
    let mut words=vec![0u32;header];
    words[..4].copy_from_slice(&[w,h,cols as u32,triangle_start as u32]);
    words[4]=samples | if triangles.iter().any(|t|t.packet[70][2]>0.){256}else{0};
    if ordered_capacity.is_some(){words[4]|=1024;}
    if gpu_only{words[4]|=2048;}
    if doors.is_some(){words[4]|=4096;}
    if links.is_some(){words[4]|=8192;}
    if local_shadow.is_some(){words[4]|=crate::instance_ray_bvh::local_shadow::FLAG;}
    for (i,bin) in bins.iter().enumerate(){
        words[8+i*2]=words.len()as u32;words.extend(bin);words[9+i*2]=words.len()as u32;
    }
    if let Some(table)=links{
        if table.iter().flatten().any(|v|!v.is_finite()){return Err(fail("invalid linked ambient SH0 table"))}
        words.extend(table.iter().flatten().map(|v|v.to_bits()));
    }
    if let Some(table)=doors{
        if table.iter().flatten().any(|v|!v.is_finite()){return Err(fail("invalid barn-door table"))}
        words.extend(table.iter().flatten().map(|v|v.to_bits()));
    }
    if let Some(table) = cones {
        if table.iter().flatten().any(|v| !v.is_finite()) { return Err(fail("invalid spotlight table")); }
        words.extend(table.iter().flatten().map(|v|v.to_bits()));
    }
    debug_assert_eq!(words.len(), triangle_start);
    append_triangle_tables_cached(&mut words,triangles,static_ranges,atlas_texel_count)?;
    append_reflection_geometry_qualified(&mut words,triangle_start,reflection_geometry,ray_probe,Some(atlas_texel_count));
    words[5] = words.len() as u32;
    let atlas_offset_words = words.len();
    let post_atlas_words = atlas_texel_count
        .checked_mul(4)
        .and_then(|value| atlas_offset_words.checked_add(value))
        .ok_or_else(|| fail("scene atlas offset overflow"))?;
    words[6] = u32::try_from(post_atlas_words).map_err(|_| fail("scene input too large"))?;
    // Preserve legacy header bytes through 65,535. Word 4's unused
    // upper 16 bits carry the opaque high bits; word 7 retains transparent
    // counts and flags. Native shader reads the combined full-width count.
    let mut flags=words[4];let mut packed=(transparent_count as u32)<<16;
    set_opaque_header_count(&mut flags,&mut packed,occluders.len())?;
    words[4]=flags;words[7]=packed;
    let caster_record_profile=crate::profile_capture::scope("3D packet / opaque transparent caster records");
    let opaque=opaque_caster_packet(occluders,use_opaque_bvh,opaque_probe,allow_opaque_refit);
    if use_opaque_bvh{words[7]|=SHADOW_BVH_FLAG;}
    let mut suffix_words=Vec::with_capacity(opaque.records.len()+opaque.tree.len()+(transparent_occluders.len()+image_casters.len())*16+background.len()*4);
    suffix_words.extend_from_slice(&opaque.records);
    for occluder in transparent_occluders {
        for point in &occluder.triangle {
            suffix_words.extend(point.map(|v| (v as f32).to_bits()));
            suffix_words.push(0);
        }
        suffix_words.extend(
            [
                occluder.transmission.clamp(0., 1.),
                occluder.color[0].clamp(0., 1.),
                occluder.color[1].clamp(0., 1.),
                occluder.color[2].clamp(0., 1.),
            ]
            .map(|v| (v as f32).to_bits()),
        );
    }
    // Same 16-word stride as transparent geometry. The unused vertex
    // w lanes hold atlas coordinates. Signed width identifies the UV half.
    for caster in image_casters {
        let mut info = caster.atlas;
        if caster.second { info[1] = -info[1]; }
        for (point, value) in caster.triangle.iter().zip(info) {
            suffix_words.extend(point.map(|v| (v as f32).to_bits()));
            suffix_words.push(value.to_bits());
        }
        suffix_words.extend([caster.strength.to_bits(), 0, 0, 0]);
    }
    suffix_words.extend_from_slice(&opaque.tree);
    if let Some(local)=local_shadow{suffix_words.extend_from_slice(&local.words);}
    suffix_words.extend(background.iter().flatten().map(|v| v.to_bits()));
    if post_atlas_words.checked_add(suffix_words.len()).is_none_or(|n|n>u32::MAX as usize){
        return Err(fail("scene full word-address range exceeds u32"));
    }
    drop(caster_record_profile);
    let byte_profile=crate::profile_capture::scope("3D packet / native byte serialization");
    let prefix = PackedSceneBytes::from_words(words);
    let suffix = PackedSceneBytes::from_words(suffix_words);
    #[cfg(target_endian="little")]
    crate::profile_capture::count("3D packet byte copy avoided",(prefix.len()+suffix.len()) as u64);
    drop(byte_profile);
    crate::profile_capture::count("3D packed CPU metadata bytes",(prefix.len()+suffix.len()) as u64);
    crate::profile_capture::count("3D planned atlas bytes",(atlas_texel_count as u64).saturating_mul(16));
    Ok((prefix, suffix, atlas_offset_words, atlas_texel_count,ordered_capacity))
}

#[cfg(test)]
fn scene_trace_shader_source() -> String {
    let replace_once = |source: String, marker: &str, replacement: &str| {
        let count = source.matches(marker).count();
        assert_eq!(
            count, 1,
            "scene trace marker must occur exactly once: {marker}"
        );
        source.replacen(marker, replacement, 1)
    };
    let source = replace_once(
        include_str!("../shaders/scene.wgsl").to_owned(),
        "@group(0) @binding(1) var<storage, read_write> output: array<vec4<f32>>;",
        "@group(0) @binding(1) var<storage, read_write> output: array<vec4<f32>>;\n@group(0) @binding(3) var<storage, read_write> trace: array<u32>;",
    );
    let source = replace_once(
        source,
        "rgba = vec4<f32>(rgb*rgba.a,rgba.a);",
        r#"rgba = vec4<f32>(rgb*rgba.a,rgba.a);
            if id.x == trace[0] && id.y == trace[1] && sample == 0u {
                trace[2] = data[index]; trace[3] = sample;
                trace[4] = bitcast<u32>(a); trace[5] = bitcast<u32>(b); trace[6] = bitcast<u32>(c); trace[7] = bitcast<u32>(z);
                trace[8] = bitcast<u32>(point.x); trace[9] = bitcast<u32>(point.y); trace[10] = bitcast<u32>(point.z);
                trace[11] = bitcast<u32>(view.x); trace[12] = bitcast<u32>(view.y); trace[13] = bitcast<u32>(view.z);
                trace[14] = bitcast<u32>(n.x); trace[15] = bitcast<u32>(n.y); trace[16] = bitcast<u32>(n.z);
                trace[17] = bitcast<u32>(l.x); trace[18] = bitcast<u32>(l.y); trace[19] = bitcast<u32>(l.z);
                trace[20] = bitcast<u32>(diffuse); trace[21] = bitcast<u32>(roughness); trace[22] = bitcast<u32>(exponent); trace[23] = bitcast<u32>(spec);
                trace[24] = bitcast<u32>(color.x); trace[25] = bitcast<u32>(color.y); trace[26] = bitcast<u32>(color.z);
                trace[27] = bitcast<u32>(rgb.x); trace[28] = bitcast<u32>(rgb.y); trace[29] = bitcast<u32>(rgb.z);
                trace[30] = bitcast<u32>(rgba.x); trace[31] = bitcast<u32>(rgba.y); trace[32] = bitcast<u32>(rgba.z); trace[33] = bitcast<u32>(rgba.a);
                trace[34] = bitcast<u32>(model.y); trace[35] = bitcast<u32>(model.z); trace[36] = bitcast<u32>(model.w); trace[37] = bitcast<u32>(occlusion); trace[51]=bitcast<u32>(direction.w);
            }"#,
    );
    let source = replace_once(
        source,
        "let sampled_background=background_refraction(p,refraction_normal,model.w);",
        "let sampled_background=background_refraction(p,refraction_normal,model.w);\n                    if id.x == trace[0] && id.y == trace[1] && sample < 64u { trace[143]=bitcast<u32>(sampled_background.r); trace[144]=bitcast<u32>(sampled_background.g); trace[145]=bitcast<u32>(sampled_background.b); trace[146]=bitcast<u32>(sampled_background.a); trace[147]=bitcast<u32>(refraction_normal.x); trace[148]=bitcast<u32>(refraction_normal.y); trace[149]=bitcast<u32>(refraction_normal.z); trace[150]=samples; trace[151]=bitcast<u32>(sample); }",
    );
    let source = replace_once(
        source,
        "let value=sample_numeric_maps(maps,uv,mapping,lod);params.x=value.r;model.z=value.g;occlusion=value.b;",
        "let value=sample_numeric_maps(maps,uv,mapping,lod);params.x=value.r;model.z=value.g;occlusion=value.b;\n                if id.x == trace[0] && id.y == trace[1] && sample == 0u { trace[52]=bitcast<u32>(maps.x); trace[53]=bitcast<u32>(maps.y); trace[54]=bitcast<u32>(maps.z); trace[55]=bitcast<u32>(maps.w); trace[56]=bitcast<u32>(uv.x); trace[57]=bitcast<u32>(uv.y); trace[58]=bitcast<u32>(value.r); trace[59]=bitcast<u32>(value.g); trace[60]=bitcast<u32>(value.b); trace[61]=bitcast<u32>(value.a); trace[62]=bitcast<u32>(lod); }",
    );
    let source = replace_once(
        source,
        "rgb+=radiance.xyz*radiance.w*attenuation*transport*response;",
        r#"rgb+=radiance.xyz*radiance.w*attenuation*transport*response;
                if id.x == trace[0] && id.y == trace[1] && sample == 0u {
                    trace[38] = index;
                    trace[39] = bitcast<u32>(direction.x); trace[40] = bitcast<u32>(direction.y); trace[41] = bitcast<u32>(direction.z);
                    trace[42] = bitcast<u32>(diffuse); trace[43] = bitcast<u32>(transport.x); trace[44] = bitcast<u32>(transport.y); trace[45] = bitcast<u32>(transport.z);
                    trace[46] = bitcast<u32>(response.x); trace[47] = bitcast<u32>(response.y); trace[48] = bitcast<u32>(response.z);
                    trace[49] = bitcast<u32>(attenuation); trace[50] = bitcast<u32>(radiance.w);
                }"#,
    );
    let source = replace_once(
        source,
        "let env=triangle_vector(base,57u);",
        r#"if id.x == trace[0] && id.y == trace[1] && sample == 0u {
                trace[63]=bitcast<u32>(irradiance.x); trace[64]=bitcast<u32>(irradiance.y); trace[65]=bitcast<u32>(irradiance.z);
                trace[66]=bitcast<u32>(rgb.x); trace[67]=bitcast<u32>(rgb.y); trace[68]=bitcast<u32>(rgb.z);
                for(var sh=0u;sh<9u;sh+=1u) { let coefficient=triangle_vector(base,48u+sh); trace[69u+sh*3u]=bitcast<u32>(coefficient.x); trace[70u+sh*3u]=bitcast<u32>(coefficient.y); trace[71u+sh*3u]=bitcast<u32>(coefficient.z); }
            }
            let env=triangle_vector(base,57u);"#,
    );
    let source = replace_once(
        source,
        "result = rgba;",
        r#"result = rgba;
        if id.x == trace[0] && id.y == trace[1] && sample == 0u {
            trace[2]=data[index]; trace[7]=bitcast<u32>(z); trace[97]+=1u;
            trace[98]=bitcast<u32>(s0.x); trace[99]=bitcast<u32>(s0.y); trace[100]=bitcast<u32>(s0.z);
            trace[101]=bitcast<u32>(s1.x); trace[102]=bitcast<u32>(s1.y); trace[103]=bitcast<u32>(s1.z);
            trace[104]=bitcast<u32>(s2.x); trace[105]=bitcast<u32>(s2.y); trace[106]=bitcast<u32>(s2.z);
            trace[107]=bitcast<u32>(area); trace[108]=bitcast<u32>(p.x); trace[109]=bitcast<u32>(p.y);
            trace[110]=bitcast<u32>(edge(s1.xy,s2.xy,p)); trace[111]=bitcast<u32>(edge(s2.xy,s0.xy,p));
            trace[112]=bitcast<u32>(a); trace[113]=bitcast<u32>(b); trace[114]=bitcast<u32>(c);
            trace[115]=bitcast<u32>(a*s0.z); trace[116]=bitcast<u32>(b*s1.z); trace[117]=bitcast<u32>(c*s2.z);
            let uv0=triangle_vector(base,15u).xy; let uv1=triangle_vector(base,16u).xy; let uv2=triangle_vector(base,17u).xy;
            trace[118]=bitcast<u32>(uv0.x); trace[119]=bitcast<u32>(uv0.y); trace[120]=bitcast<u32>(uv1.x); trace[121]=bitcast<u32>(uv1.y); trace[122]=bitcast<u32>(uv2.x); trace[123]=bitcast<u32>(uv2.y);
            trace[124]=bitcast<u32>(a*s0.z*uv0.x); trace[125]=bitcast<u32>(b*s1.z*uv1.x); trace[126]=bitcast<u32>(c*s2.z*uv2.x);
        trace[127]=bitcast<u32>(a*s0.z*uv0.y); trace[128]=bitcast<u32>(b*s1.z*uv1.y); trace[129]=bitcast<u32>(c*s2.z*uv2.y);
        let depth_pair=scene_plane_pair(base,0u,p); let u_pair=scene_plane_pair(base,1u,p); let v_pair=scene_plane_pair(base,2u,p);
        trace[130]=bitcast<u32>(triangle_vector(base,71u).x); trace[131]=bitcast<u32>(depth_pair.x); trace[132]=bitcast<u32>(depth_pair.y);
        trace[133]=bitcast<u32>(u_pair.x); trace[134]=bitcast<u32>(u_pair.y); trace[135]=bitcast<u32>(v_pair.x); trace[136]=bitcast<u32>(v_pair.y);
        trace[137]=bitcast<u32>(scene_plane_ratio(base,1u,p)); trace[138]=bitcast<u32>(scene_plane_ratio(base,2u,p));
        trace[139]=bitcast<u32>(legacy_z); trace[140]=bitcast<u32>(scene_plane_value(base,0u,p));
        trace[141]=bitcast<u32>((a*s0.z*uv0.x+b*s1.z*uv1.x+c*s2.z*uv2.x)/legacy_z);
        trace[142]=bitcast<u32>((a*s0.z*uv0.y+b*s1.z*uv1.y+c*s2.z*uv2.y)/legacy_z);
        }"#,
    );
    let source = replace_once(
        source,
        "accumulated += result / f32(samples);",
        "if id.x == trace[0] && id.y == trace[1] && sample == 0u { trace[96]=bitcast<u32>(depth); }\n    accumulated += result / f32(samples);",
    );
    let mut source = source.replace("sample == 0u", "sample < 64u");
    for index in 2..SCENE_TRACE_WORDS_PER_SAMPLE {
        for separator in [" =", "=", "+="] {
            let source_index = format!("trace[{index}]{separator}");
            let sample_index = format!(
                "trace[{}u * sample + {index}u]{separator}",
                SCENE_TRACE_WORDS_PER_SAMPLE
            );
            source = source.replace(&source_index, &sample_index);
        }
    }
    assert!(source.contains("var<storage, read_write> trace: array<u32>;"));
    assert!(source.contains("trace[152u * sample + 37u] = bitcast<u32>(occlusion);"));
    assert_eq!(source.matches("trace[152u * sample + 97u]+=1u;").count(), 1);
    source
}

// Pressure-only candidate: pack each immutable texture into a reserved
// scene buffer immediately, wait on its actual GPU submission, then the
// producer's caller may drop its strong reference. Keep the default route
// and all authored image/float/optical settings unchanged.
static STAGING_ACTIVE:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub(crate) fn staged_atlas_active()->bool{STAGING_ACTIVE.load(Ordering::Acquire)}
thread_local!{static STAGING_THREAD_ACTIVE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
static STAGING_RETIRE_WAIT:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
struct StageFlag{
    context:Arc<crate::gpu_context::GpuContext>,
    _not_send:std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Drop for StageFlag{
    fn drop(&mut self){
        STAGING_THREAD_ACTIVE.with(|v|v.set(false));
        // All stage resource/lease fields have just dropped and queued
        // their normal completion callbacks. Keep ordinary admission
        // closed until actual queued work completes, without empty submit.
        STAGING_RETIRE_WAIT.store(true,Ordering::Release);
        self.context.queue.on_submitted_work_done(||{
            STAGING_RETIRE_WAIT.store(false,Ordering::Release);
            STAGING_ACTIVE.store(false,Ordering::Release);
        });
        let _=self.context.device.poll(wgpu::PollType::Poll);
    }
}
// The ordinary resident worker and pressure owner share the same GPU
// mutex. Stage activation happens WHILE locked, so ordinary allocation
// cannot race across the transition. A competing worker waits without
// holding the mutex, and cancellation/revocation remains observable.
fn scene_gpu_admission(staged:bool,cancelled:&dyn Fn()->bool)->Result<std::sync::MutexGuard<'static,std::result::Result<Resources,String>>>{
    if !staged&&STAGING_THREAD_ACTIVE.with(|v|v.get()){
        return Err(fail("nested ordinary 3D scene is not qualified during an active pressure stage"));
    }
    let gpu=GPU.get_or_init(||Mutex::new(Resources::new().map_err(|e|e.to_string())));
    let start=std::time::Instant::now();
    loop{
        crate::render::check_cancelled(cancelled)?;
        match gpu.try_lock(){
            Ok(guard)=>{
                if staged||!STAGING_ACTIVE.load(Ordering::Acquire){return Ok(guard)}
                drop(guard);
            }
            Err(std::sync::TryLockError::WouldBlock)=>{}
            Err(std::sync::TryLockError::Poisoned(e))=>return Err(fail(e)),
        }
        if STAGING_RETIRE_WAIT.load(Ordering::Acquire){
            let context=crate::gpu_context::shared().map_err(fail)?;
            context.device.poll(wgpu::PollType::Poll).map_err(fail)?;
        }
        if start.elapsed()>=std::time::Duration::from_secs(30){return Err(fail("bounded native scene admission timed out waiting for prior GPU work"))}
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
}

fn automatic_staged_atlas_requested()->bool{crate::gpu_atlas_address::automatic_staged_atlas_requested()}
#[derive(Clone,Copy,Debug)]
pub(crate) enum AtlasDemandRequest{Final,Preview(u32),Interactive(u32),FastReview(u32),FinalRegion([u32;4]),PreviewRegion([u32;4])}
#[derive(Clone,Copy,PartialEq,Eq)]
struct ExactAtlasDemandKey([u8;32]);
static EXACT_ATLAS_DEMAND:OnceLock<Mutex<std::collections::VecDeque<ExactAtlasDemandKey>>>=OnceLock::new();
fn demand_hints()->&'static Mutex<std::collections::VecDeque<ExactAtlasDemandKey>>{EXACT_ATLAS_DEMAND.get_or_init(Default::default)}
fn exact_atlas_demand_key(doc:&Document,time:crate::document::Time,request:AtlasDemandRequest)->Option<ExactAtlasDemandKey>{
    // Cache only a route selection, never pixels or a GPU allocation. Exact
    // authored document bytes + sampled time + intended pass/raster/ROI;
    // no approximate material identity, cross-revision or cross-quality reuse.
    let mut bytes=serde_json::to_vec(doc).ok()?;
    if bytes.len()>2*1024*1024{return None;} // optimization only; ordinary render unchanged
    bytes.extend_from_slice(&time.num.to_le_bytes());bytes.extend_from_slice(&time.den.to_le_bytes());
    bytes.extend_from_slice(&CACHE_EPOCH.load(Ordering::Acquire).to_le_bytes());
    let (mode,divisor,roi)=match request{AtlasDemandRequest::Final=>(0,1,[0;4]),AtlasDemandRequest::Preview(d)=>(1,d,[0;4]),AtlasDemandRequest::Interactive(d)=>(2,d,[0;4]),AtlasDemandRequest::FastReview(d)=>(5,d,[0;4]),AtlasDemandRequest::FinalRegion(r)=>(3,1,r),AtlasDemandRequest::PreviewRegion(r)=>(4,1,r)};
    bytes.push(mode);bytes.extend_from_slice(&divisor.to_le_bytes());for v in roi{bytes.extend_from_slice(&v.to_le_bytes());}
    Some(ExactAtlasDemandKey(crate::particle_bake::sha256(&bytes)))
}
fn demand_hint_contains(key:ExactAtlasDemandKey)->bool{demand_hints().lock().is_ok_and(|h|h.contains(&key))}
fn demand_hint_remove(key:ExactAtlasDemandKey){if let Ok(mut h)=demand_hints().lock(){h.retain(|v|*v!=key);}}
fn demand_hint_record(key:ExactAtlasDemandKey){if let Ok(mut h)=demand_hints().lock(){h.retain(|v|*v!=key);while h.len()>=16{h.pop_front();}h.push_back(key);}}
fn run_automatic_atlas_stage<T>(work:&impl Fn()->Result<T>)->Result<T>{
    struct Restore;impl Drop for Restore{fn drop(&mut self){crate::gpu_atlas_address::set_automatic_staged_atlas(false);}}
    crate::gpu_atlas_address::set_automatic_staged_atlas(true);let _restore=Restore;work()
}
// One exact retry from the supported native whole-frame entrypoints. Never
// change quality, sample count, time, camera or input document. Ordinary
// successful frames retain their exact prior path; only an actual resource
// refusal can enter the pressure-only route.
pub(crate) fn with_native_atlas_pressure_retry<T>(doc:&crate::document::Document,time:crate::document::Time,request:AtlasDemandRequest,cancelled:&dyn Fn()->bool,work:impl Fn()->Result<T>)->Result<T>{
    // Preview and interactive render requests are background work in Studio.
    // Final is also used by a legacy synchronous Export Current Frame UI
    // action; leave that route's existing admission/behavior untouched.
    let _frame_admission=if matches!(request,AtlasDemandRequest::Preview(_)|AtlasDemandRequest::Interactive(_)|AtlasDemandRequest::FastReview(_)|AtlasDemandRequest::PreviewRegion(_)){
        Some(crate::native_render_admission::enter(doc,cancelled)?)
    }else{None};
    let explicit=std::env::var_os("AF_EXPERIMENT_STAGE_ATLAS").is_some();
    let eligible=!explicit&&!automatic_staged_atlas_requested()&&crate::gpu_atlas_address::requested()&&!crate::project_color::active(doc)&&doc.composition().layers.iter().any(|layer|layer.scene_3d&&layer.visible);
    // Never use a former transient working-set refusal as a demand hint.
    // Only a prior deterministic exact atlas capacity/binding failure whose
    // same request subsequently completed the supported native paged stage
    // can skip its one known-impossible ordinary allocation attempt.
    let key=if eligible&&demand_hints().lock().is_ok_and(|h|!h.is_empty()){exact_atlas_demand_key(doc,time,request)}else{None};
    if let Some(key)=key.filter(|k|demand_hint_contains(*k)){
        crate::render::check_cancelled(cancelled)?;
        crate::profile_capture::count("3D automatic exact atlas demand hint",1);
        match run_automatic_atlas_stage(&work){
            Ok(value)=>{crate::profile_capture::count("3D automatic exact atlas demand hint success",1);return Ok(value)},
            Err(_)=>{demand_hint_remove(key);crate::render::check_cancelled(cancelled)?;crate::profile_capture::count("3D automatic exact atlas demand hint fallback",1);/* Resume the ordinary path including its original bounded retry. A transient staged admission failure must not weaken prior recovery. */},
        }
    }
    let original=match work(){Ok(value)=>return Ok(value),Err(e)=>e};
    let resource=original.code=="GPU_RESOURCE_BUDGET"&&original.path=="gpu.transient";
    let atlas=matches!(original.code.as_str(),"GPU_UNSUPPORTED"|"LIMIT_EXCEEDED")&&original.message.contains("atlas exceeds the resident scene budget");
    let working=original.code=="GPU_SCENE_ERROR"&&original.path=="scene3d"&&original.message.contains("scene working set exceeds the GPU resource budget");
    // Only the independently allocated ordinary atlas can benefit from
    // the existing supported two-page representation. Other allocation
    // failures (scene metadata, output, guides, readback, tail) cannot.
    let atlas_binding=matches!(original.code.as_str(),"GPU_SCENE_STORAGE_BINDING"|"GPU_SCENE_BUFFER_LIMIT")&&original.path=="scene3d.atlas"
        &&crate::gpu_context::shared().is_ok_and(|g|{
            let l=g.device.limits();
            crate::gpu_atlas_address::paged_capacity(l.max_storage_buffer_binding_size,l.max_buffer_size,l.max_storage_buffers_per_shader_stage,crate::gpu_context::MAX_GPU_TRANSIENT_BYTES).is_some()
        });
    if !eligible||!(resource||atlas||working||atlas_binding){return Err(original);}
    crate::render::check_cancelled(cancelled)?;
    crate::profile_capture::count("3D automatic exact atlas pressure retry",1);
    match run_automatic_atlas_stage(&work){
        Ok(value)=>{crate::profile_capture::count("3D automatic exact atlas pressure retry success",1);
            if atlas||atlas_binding{if let Some(key)=key.or_else(||exact_atlas_demand_key(doc,time,request)){demand_hint_record(key);}}
            Ok(value)},
        Err(next)=>{if next.code=="GPU_UNSUPPORTED"&&next.message.contains("Two-page exact atlas"){
            // Unqualified optical/Region/domain conditions never force a
            // staging representation after the exact original refusal.
            Err(original)
        }else{Err(next)}}
    }
}
pub(crate) struct StagedAtlas{
    context:Arc<crate::gpu_context::GpuContext>,
    buffer:wgpu::Buffer,
    reservation:Mutex<crate::gpu_context::TransientReservation>,
    tail:Option<(wgpu::Buffer,Mutex<crate::gpu_context::TransientReservation>)>,
    logical_capacity:usize,
    packed_texels:usize,
    _adoption:crate::gpu_mesh_textures::PressureDecodedAdoption,
    // Rust drops fields in declaration order. End pressure admission only
    // after atlas and adopted source reservations have actually registered
    // completion callbacks; the next stage drains them before adoption.
    _stage_flag:StageFlag,
}
impl StagedAtlas{
    pub(crate) fn enabled()->bool{automatic_staged_atlas_requested()||std::env::var("AF_EXPERIMENT_STAGE_ATLAS").ok().as_deref()==Some("1")}
    pub(crate) fn begin(capacity:usize)->Result<Self>{Self::begin_cancelable(capacity,&||false)}
    pub(crate) fn begin_cancelable(capacity:usize,cancelled:&dyn Fn()->bool)->Result<Self>{
        // Acquire existing scene mutex first; ordinary dispatch cannot
        // allocate under a concurrently activated stage. The wait is on the
        // render worker only, releases the mutex and observes cancellation.
        let mut scene=scene_gpu_admission(false,cancelled)?;
        let context=crate::gpu_context::shared().map_err(fail)?;
        if STAGING_ACTIVE.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).is_err(){return Err(fail("another exact pressure atlas submission is active"));}
        STAGING_THREAD_ACTIVE.with(|v|v.set(true));let flag=StageFlag{context:context.clone(),_not_send:std::marker::PhantomData};
        if let Ok(r)=scene.as_mut(){r.buffers=None;r.resident_atlas=None;r.ordered_bin_buffers=None;r.project_camera_buffer=None;r.local_packet_producer=None;}
        drop(scene);
        let bytes=(capacity as u64).checked_mul(16).ok_or_else(||fail("staged atlas capacity overflow"))?;
        let limits=context.device.limits();
        let single=limits.max_storage_buffer_binding_size.min(limits.max_buffer_size);
        let paged=bytes>single;
        if bytes==0||if paged{!crate::gpu_atlas_address::paged_requested()||crate::gpu_atlas_address::paged_capacity(limits.max_storage_buffer_binding_size,limits.max_buffer_size,limits.max_storage_buffers_per_shader_stage,crate::gpu_context::MAX_GPU_TRANSIENT_BYTES).is_none_or(|cap|capacity>cap)}else{bytes>crate::gpu_context::MAX_GPU_TRANSIENT_BYTES/2}{return Err(fail("staged atlas physical capacity refused"));}
        let head_bytes=bytes.min(single/16*16);
        if head_bytes==0{return Err(fail("staged atlas page has no whole texels"));}
        // The just-completed independent caster pass may have filled
        // ordinary generated/merged map caches. Evict only exact idle values
        // before allocating the pressure atlas; live externally-held values
        // and outstanding completion reservations remain charged.
        let generated=crate::mesh_texture::evict_idle_shader_map_cache_for_context(&context);
        let merged=crate::gpu_material_maps::evict_idle_closed_merge_cache_for_context(&context);
        if generated||merged{crate::profile_capture::count("3D pressure staged idle producer retirement before atlas allocation",1);}
        // Drain prior completion-accounted guards before re-adopting the
        // same extant raw allocations. No double charge between stages.
        context.device.poll(wgpu::PollType::Wait{submission_index:None,timeout:Some(std::time::Duration::from_secs(5))}).map_err(fail)?;
        crate::render::check_cancelled(cancelled)?;
        let adoption=crate::gpu_mesh_textures::prepare_pressure_stage_static_sources(&context)?;
        crate::render::check_cancelled(cancelled)?;
        let reservation=context.reserve_transient(head_bytes,"pressure staged F32 atlas capacity")?;
        let buffer=context.device.create_buffer(&wgpu::BufferDescriptor{label:Some("Pressure staged exact F32 scene atlas"),size:head_bytes,usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false});
        crate::profile_capture::count("3D pressure staged atlas reserved capacity bytes",head_bytes);
        Ok(Self{context,buffer,reservation:Mutex::new(reservation),tail:None,logical_capacity:capacity,packed_texels:0,_adoption:adoption,_stage_flag:flag})
    }
    pub(crate) fn ensure_capacity(&mut self,end:usize)->Result<()>{
        if end>self.logical_capacity{return Err(fail("staged atlas range exceeds exact logical capacity"));}
        let needed=(end as u64*16).saturating_sub(self.buffer.size());
        let current=self.tail.as_ref().map_or(0,|(b,_)|b.size());
        if needed>current{
            let limit=self.logical_capacity as u64*16-self.buffer.size();
            // Do not charge a pessimistic entire tail. Grow in modest 16MiB
            // steps; any old+new overlap is genuinely reserved through copy.
            let chunk=16*1024*1024u64;
            let bytes=needed.div_ceil(chunk).saturating_mul(chunk).min(limit);
            let limits=self.context.device.limits();
            if bytes<needed||bytes>limits.max_storage_buffer_binding_size||bytes>limits.max_buffer_size{return Err(fail("paged atlas tail physical cap refused"));}
            self.reclaim_idle_producers_for(bytes)?;
            let mut reservation=self.context.reserve_transient(bytes,"pressure staged F32 atlas tail capacity")?;
            let tail=self.context.device.create_buffer(&wgpu::BufferDescriptor{label:Some("Pressure staged exact F32 scene atlas tail"),size:bytes,usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::COPY_SRC,mapped_at_creation:false});
            if let Some((old,old_reservation))=&self.tail{
                let mut encoder=self.context.device.create_command_encoder(&Default::default());
                encoder.copy_buffer_to_buffer(old,0,&tail,0,old.size());
                let fence=self.context.submit_scene_fence(encoder.finish());
                old_reservation.lock().map_err(fail)?.track_submission(&fence.submission);
                reservation.track_submission(&fence.submission);
                self.context.wait_scene_fence(&fence,std::time::Duration::from_secs(30)).map_err(fail)?;
                crate::profile_capture::count("3D pressure staged exact tail growth copy bytes",old.size());
            }
            crate::profile_capture::count("3D pressure staged atlas tail reserved capacity bytes",bytes);
            self.tail=Some((tail,Mutex::new(reservation)));
        }
        Ok(())
    }
    pub(crate) fn reclaim_idle_producers(&self)->Result<()>{self.reclaim_idle_producers_for(0)}
    fn reclaim_idle_producers_for(&self,additional:u64)->Result<()>{
        let usage=self.context.gpu_resource_usage()?.transient_reservations;
        if usage.current_bytes<=usage.budget_limit_bytes*3/4&&usage.current_bytes.saturating_add(additional)<=usage.budget_limit_bytes{return Ok(());}
        let generated=crate::mesh_texture::evict_idle_shader_map_cache_for_context(&self.context);
        let merged=crate::gpu_material_maps::evict_idle_closed_merge_cache_for_context(&self.context);
        let decoded=crate::gpu_mesh_textures::evict_idle_pressure_decoded_cache(&self.context);
        let pending_before=self.context.transient_usage_by_label()?.values().map(|v|v.pending_completion_bytes).sum::<u64>();
        if generated||merged||decoded||pending_before>0{
            // A previously dropped producer still charged to an in-flight
            // completion callback is real pressure even if no LRU entry was
            // evicted in this call. Drive actual completion before growth.
            // Actual completion and callback retirement, bounded; never credit
            // evicted handles until their submission history has completed.
            self.context.device.poll(wgpu::PollType::Wait{submission_index:None,timeout:Some(std::time::Duration::from_secs(5))}).map_err(fail)?;
            let pending_after=self.context.transient_usage_by_label()?.values().map(|v|v.pending_completion_bytes).sum::<u64>();
            crate::profile_capture::count("3D pressure staged completed pending bytes",pending_before.saturating_sub(pending_after));
            crate::profile_capture::count("3D pressure staged producer retirement polls",1);
        }
        Ok(())
    }
    fn actual_bytes(&self)->u64{self.buffer.size()+self.tail.as_ref().map_or(0,|(b,_)|b.size())}
    fn encode_copy(&self,texture:&Arc<crate::gpu_mesh_textures::GpuMeshTexture>,encoder:&mut wgpu::CommandEncoder,offset:usize)->Result<()>{
        if let Some((tail,_))=&self.tail{texture.encode_atlas_copy_paged(encoder,&self.buffer,tail,offset)}
        else{texture.encode_atlas_copy(encoder,&self.buffer,offset)}
    }
    pub(crate) fn pack(&mut self,texture:&Arc<crate::gpu_mesh_textures::GpuMeshTexture>,offset:usize)->Result<()>{
        if texture.device_identity()!=Arc::as_ptr(&self.context)as usize{return Err(fail("staged atlas source device differs"));}
        self.ensure_capacity(offset.checked_add(texture.atlas_texel_count()).ok_or_else(||fail("staged producer boundary overflow"))?)?;
        let mut encoder=self.context.device.create_command_encoder(&Default::default());
        self.encode_copy(texture,&mut encoder,offset)?;
        let fence=self.context.submit_scene_fence(encoder.finish());
        texture.track_transient_submission(&fence.submission);
        self.track(&fence.submission)?;
        self.context.wait_scene_fence(&fence,std::time::Duration::from_secs(30)).map_err(fail)?;
        self.packed_texels=self.packed_texels.checked_add(texture.atlas_texel_count()).ok_or_else(||fail("staged texture count overflow"))?;
        crate::profile_capture::count("3D pressure staged producer exact packed bytes",texture.atlas_texel_count() as u64*16);
        Ok(())
    }
    fn track(&self,submission:&wgpu::SubmissionIndex)->Result<()>{
        self.reservation.lock().map_err(fail)?.track_submission(submission);
        if let Some((_,reservation))=&self.tail{reservation.lock().map_err(fail)?.track_submission(submission);}
        Ok(())
    }
}
struct SceneRenderRequest<'a> {
    size: [u32; 2],
    region: Option<crate::region_render::RegionRect>,
    time: crate::document::Time,
    depth: u8,
    hdr: bool,
    gpu_background: Option<&'a crate::gpu_frame::GpuFrame>,
    prefix: &'a [u8],
    suffix: &'a [u8],
    atlas_texel_count: usize,
    cpu_atlas_copies: &'a [CpuTextureAtlasCopy],
    atlas_copies: &'a [TextureAtlasCopy],
    staged_atlas:Option<&'a StagedAtlas>,
    ordered_bounds:Option<&'a [[u32;4]]>,
    ordered_capacity:u32,
    gpu_project_count:usize,
    project_cameras:&'a [[[f32;4];6]],
    static_ranges:&'a [StaticFaceRange],
    local_plan:Option<&'a crate::gpu_local_raster::Plan>,
    batch_group_limit:Option<u32>,
    wavefront_stride:Option<u32>,
    wavefront_banded_residency:bool,
    optical_maps:bool,
    residual_bump:bool,
    caustic_plan:Option<crate::caustic_plan::Plan>,
    depth_dof_preview:Option<crate::gpu_depth_dof::Params>,
    layout_contact:Option<crate::gpu_layout_contact::Params>,
    fog_depth_capture:bool,
    cancelled:&'a dyn Fn()->bool,
}

// Alternate dispatch-only entrypoint. Same shader body, full-frame
// dimensions, tile bins, world points, ray seeds, coverage and storage writes.
/// Keep the exact validated R72 shader for every scene without active new
/// optical image payload. GPU floating-point codegen can change even if an
/// extra shader branch is never taken. Only real primary/secondary payloads
/// dispatch the separately compiled SSS image-map source.
fn has_optical_payload(triangles:TriangleView<'_>,reflection_geometry:&[crate::ray_scene::ReflectionTriangle])->bool{
    triangles.iter().any(|t|t.packet[63][3]>0.)||reflection_geometry.iter().any(|r|r.optical_info.is_some())
}
// Residual Bump is a separately compiled native variant. Even inactive
// additions to a WGSL function change Metal floating-point code generation.
// Preserve both exact R77 legacy sources for packets that do not use this
// actual new primitive/secondary payload. Dormant feature enrollment does not
// select the variant, nor do unrelated old optical-map records.
fn has_residual_bump_payload(triangles:TriangleView<'_>,reflection_geometry:&[crate::ray_scene::ReflectionTriangle])->bool{
    triangles.iter().any(|t|{
        let p=&t.packet;
        if crate::triplanar::tagged(p[18][3]){p[63][3]== -1.}
        else{p[63][3]== -2.}
    })||reflection_geometry.iter().any(|r|
        r.mapped.as_ref().is_some_and(|m|m.bump[0]!=0.&&m.residual!=[0.;2])
        ||r.triplanar.as_ref().is_some_and(|t|t.bump[0]!=0.))
}
fn scene_shader_source(optical_maps:bool)->&'static str{scene_shader_source_variant(optical_maps,false)}
fn scene_shader_source_variant(optical_maps:bool,residual_bump:bool)->&'static str{
    match (optical_maps,residual_bump){
        (false,false)=>include_str!("../shaders/scene.wgsl"),
        (true,false)=>include_str!("../shaders/scene_sss_maps.wgsl"),
        (false,true)=>include_str!("../shaders/scene_residual_bump.wgsl"),
        (true,true)=>include_str!("../shaders/scene_sss_maps_residual_bump.wgsl"),
    }
}
fn bounded_scene_shader_source()->Result<String>{bounded_scene_shader_source_variant(false)}
fn bounded_scene_shader_source_variant(optical_maps:bool)->Result<String>{bounded_scene_shader_source_full_variant(optical_maps,false)}
fn bounded_scene_shader_source_full_variant(optical_maps:bool,residual_bump:bool)->Result<String>{
    const MAIN:&str="@compute @workgroup_size(8,8)\nfn main(@builtin(global_invocation_id) id: vec3<u32>) {";
    let stock=scene_shader_source_variant(optical_maps,residual_bump);
    if stock.matches(MAIN).count()!=1{return Err(fail("bounded scene shader anchor changed"));}
    Ok(stock.replacen(MAIN,"@group(0) @binding(3) var<uniform> batch_origin: vec4<u32>;\n@compute @workgroup_size(8,8)\nfn main(@builtin(global_invocation_id) local_id: vec3<u32>) {\n    let id=vec3<u32>(local_id.xy+batch_origin.xy,local_id.z);",1))
}
struct Resources {
    gpu: Gpu,
    pipeline: wgpu::ComputePipeline,
    bounded_scene_pipeline:Option<wgpu::ComputePipeline>,
    optical_scene_pipeline:Option<wgpu::ComputePipeline>,
    bounded_optical_scene_pipeline:Option<wgpu::ComputePipeline>,
    residual_scene_pipelines:[Option<wgpu::ComputePipeline>;4],
    caustic_resident:Option<crate::gpu_caustic_forward::Resources>,
    #[cfg(test)]
    trace_pipeline: wgpu::ComputePipeline,
    empty_background: wgpu::Texture,
    frame_copy_pipeline: wgpu::ComputePipeline,
    region_copy_pipeline:Option<wgpu::ComputePipeline>,
    filter_storage_pipeline:wgpu::ComputePipeline,
    buffers: Option<Buffers>,
    empty_atlas: wgpu::Buffer,
    resident_atlas: Option<ResidentAtlas>,
    ordered_bin_pipeline:Option<wgpu::ComputePipeline>,
    project_packets_pipeline:Option<wgpu::ComputePipeline>,
    project_camera_buffer:Option<(wgpu::Buffer,u64)>,
    local_packet_producer:Option<crate::gpu_local_raster::LocalPacketProducer>,
    ordered_bin_buffers:Option<OrderedBinBuffers>,
    epoch: u64,
}
struct OrderedBinBuffers {
    bounds:wgpu::Buffer,
    config:wgpu::Buffer,
    output:wgpu::Buffer,
    group:wgpu::BindGroup,
    bounds_size:u64,
    output_size:u64,
}
struct ResidentAtlas {
    buffer: wgpu::Buffer,
    size: u64,
    // Weak identities neither keep transient texture leases alive nor permit
    // reusing a dropped allocation's pointer as a false cache hit.
    sources: Vec<(usize,std::sync::Weak<crate::gpu_mesh_textures::GpuMeshTexture>)>,
}
impl ResidentAtlas {
    fn matches(&self,copies:&[TextureAtlasCopy])->bool {
        self.sources.len()==copies.len() && self.sources.iter().zip(copies).all(|((offset,weak),copy)|
            *offset==copy.offset && weak.upgrade().is_some_and(|texture|Arc::ptr_eq(&texture,&copy.texture)))
    }
}
// Stable virtual regions in the existing shader input. The shader already
// addresses both sections through header pointers; keep their GPU bytes in
// place across camera-dependent raster packet size changes. Exact retained
// bytes (not a hash) qualify every reuse. Adjacent unused padding is bounded.
struct ResidentWorld {
    raster_capacity: usize,
    ray: Vec<u8>,
    suffix: Vec<u8>,
    ray_tree_relative: u32,
    raster_source: Option<ResidentRasterSource>,
}
// A source-token belongs to an exact immutable GPU_FACE_TEMPLATES entry,
// not a hash. Keep only the small shared table tail and range descriptors,
// never a second copy of the 112-word raster records. Shared tables must
// match in both value and absolute location: each record holds absolute
// material/light pointers. A different global first-use order is a miss.
#[derive(PartialEq,Eq)]
struct ResidentRasterSource {
    extent:[u32;2],
    triangle_start:usize,
    triangle_count:usize,
    raster_end:usize,
    ranges:Vec<StaticFaceRange>,
    shared_tables:Vec<u8>,
}
impl ResidentRasterSource {
    fn qualified(prefix:&[u8],extent:[u32;2],triangle_start:usize,raster_end:usize,
        ranges:&[StaticFaceRange],gpu_project_count:usize)->Option<Self>{
        if ranges.is_empty() || gpu_project_count==0 {return None;}
        let start=triangle_start.checked_mul(4)?;
        let word=|offset:usize|Some(u32::from_le_bytes(prefix.get(offset..offset.checked_add(4)?)?.try_into().ok()?));
        let count=word(start)? as usize;
        let geometry_start=start.checked_add(16)?;
        let geometry_end=geometry_start.checked_add(count.checked_mul(TRIANGLE_WORDS*4)?)?;
        let tables=prefix.get(geometry_end..raster_end)?;
        let expected_tables_len=(word(start.checked_add(4)?)? as usize).checked_mul(40*4)?
            .checked_add((word(start.checked_add(8)?)? as usize).checked_mul(140*4)?)?;
        // Reject exotic/large shared-table tails rather than add another
        // large per-frame snapshot. All ordinary data follows this ABI.
        if tables.len()!=expected_tables_len || tables.len()>256*1024{return None;}
        let mut end=0usize;let mut static_count=0usize;
        for r in ranges{
            if r.count==0 || r.start<end{return None;}
            end=r.start.checked_add(r.count)?;
            if end>count{return None;}
            static_count=static_count.checked_add(r.count)?;
        }
        if static_count>gpu_project_count{return None;}
        Some(Self{extent,triangle_start,triangle_count:count,raster_end,
            ranges:ranges.to_vec(),shared_tables:tables.to_vec()})
    }
    // Return gaps that must be uploaded. The header [0,32) is always
    // uploaded independently by run_frame; the ray pointer is repatched.
    // The existing project_scene_packets shader overwrites every camera
    // and screen XYZ and recomputes each eligible bound, including
    // degenerates. No other scene shader writes to the raster input.
    fn upload_gaps(&self)->Vec<std::ops::Range<usize>>{
        let start=self.triangle_start*4+16;
        let mut at=32usize;let mut gaps=Vec::with_capacity(self.ranges.len()+1);
        for r in &self.ranges{
            let begin=start+r.start*TRIANGLE_WORDS*4;
            if at<begin{gaps.push(at..begin);}
            at=begin+r.count*TRIANGLE_WORDS*4;
        }
        if at<self.raster_end{gaps.push(at..self.raster_end);}
        gaps
    }
}
fn ray_region_matches(old:&ResidentWorld,capacity:usize,ray:&[u8],tree_relative:u32)->bool {
    old.raster_capacity==capacity && old.ray.len()==ray.len()
        && old.ray_tree_relative==tree_relative
        && (ray.is_empty() || (old.ray[..4]==ray[..4] && old.ray[8..]==ray[8..]))
}
struct Buffers {
    input: wgpu::Buffer,
    output: wgpu::Buffer,
    readback: wgpu::Buffer,
    reflection_radiance:wgpu::Buffer,
    reflection_guides:wgpu::Buffer,
    filtered:Option<wgpu::Buffer>,
    denoise:bool,
    input_size: u64,
    output_size: u64,
    readback_size:u64,
    atlas: AtlasUpload,
    world: Option<ResidentWorld>,
}
impl Resources {
    fn new() -> Result<Self> {
        let gpu = Gpu::new()?;
        let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Shared mesh scene"),
                source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/scene.wgsl").into()),
            });
        let pipeline = gpu
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Mesh coverage depth lighting"),
                layout: None,
                module: &shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
        #[cfg(test)]
        let trace_pipeline = {
            let source = scene_trace_shader_source();
            let shader = gpu
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("Test-only scene sample trace"),
                    source: wgpu::ShaderSource::Wgsl(source.into()),
                });
            gpu.device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("Test-only scene trace pipeline"),
                    layout: None,
                    module: &shader,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    cache: None,
                })
        };
        let frame_copy_shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Scene buffer to resident frame"),
                source: wgpu::ShaderSource::Wgsl(
                    format!("{}\n{}",include_str!("../shaders/reflection_denoise.wgsl"),include_str!("../shaders/scene_output.wgsl")).into(),
                ),
            });
        let frame_copy_pipeline =
            gpu.device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("Scene resident output copy"),
                    layout: None,
                    module: &frame_copy_shader,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    cache: None,
                });
        let filter_shader=gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor{
            label:Some("Reflection-only guided filter to storage"),
            source:wgpu::ShaderSource::Wgsl(format!("{}\n{}",include_str!("../shaders/reflection_denoise.wgsl"),include_str!("../shaders/scene_filter_storage.wgsl")).into())
        });
        let filter_storage_pipeline=gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{
            label:Some("Reflection-only guided storage resolve"),layout:None,module:&filter_shader,
            entry_point:Some("main"),compilation_options:Default::default(),cache:None,
        });
        let empty_background = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Empty scene background binding"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(fail(e));
        }
        let empty_atlas=gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label:Some("Inline atlas compatibility binding"),size:16,
            usage:wgpu::BufferUsages::STORAGE,mapped_at_creation:false,
        });
        Ok(Self {
            gpu,
            pipeline,
            bounded_scene_pipeline:None,
            optical_scene_pipeline:None,
            bounded_optical_scene_pipeline:None,
            residual_scene_pipelines:std::array::from_fn(|_|None),
            caustic_resident:None,
            #[cfg(test)]
            trace_pipeline,
            empty_background,
            frame_copy_pipeline,
            region_copy_pipeline:None,
            filter_storage_pipeline,
            buffers: None,
            empty_atlas,
            resident_atlas:None,
            ordered_bin_pipeline:None,
            project_packets_pipeline:None,
            project_camera_buffer:None,
            local_packet_producer:None,
            ordered_bin_buffers:None,
            epoch: CACHE_EPOCH.load(Ordering::SeqCst),
        })
    }
    fn run(&mut self, w: u32, h: u32, input: &[u8]) -> Result<Vec<[f32; 4]>> {
        self.local_packet_producer=None;
        self.caustic_resident=None;
        let epoch = CACHE_EPOCH.load(Ordering::SeqCst);
        if self.epoch != epoch {
            self.buffers = None;
            self.caustic_resident=None;
            self.resident_atlas = None;
            self.ordered_bin_buffers=None;
            self.project_camera_buffer=None;
            self.local_packet_producer=None;
            self.epoch = epoch;
        }
        let g = &self.gpu;
        if !g.failure_messages().is_empty() {
            return Err(fail("device unavailable"));
        }
        let input_size = input.len() as u64;
        let output_size = w as u64 * h as u64 * 16;
        let denoise=(u32::from_le_bytes(input[16..20].try_into().unwrap())&256)!=0;
        let auxiliary_size=if denoise {output_size}else{16};
        if denoise && !scene_working_set_fits(input_size,output_size.saturating_mul(3),output_size,output_size,crate::gpu_context::MAX_GPU_TRANSIENT_BYTES) {
            return Err(fail("guided reflection working set exceeds GPU budget"));
        }
        let limits = g.device.limits();
        // This older inline path truly binds the combined packed input.
        check_scene_allocation("scene3d.inline_input",input_size,true,&limits)?;
        check_scene_allocation("scene3d.output",output_size,true,&limits)?;
        check_scene_allocation("scene3d.guide",auxiliary_size,true,&limits)?;
        check_scene_allocation("scene3d.readback",output_size,false,&limits)?;
        if self
            .buffers
            .as_ref()
            .is_none_or(|b| b.input_size < input_size || b.output_size != output_size || b.readback_size!=output_size || b.denoise!=denoise || (denoise&&b.filtered.is_none()))
        {
            let buffer = |label, size, usage| {
                g.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage,
                    mapped_at_creation: false,
                })
            };
            self.buffers = Some(Buffers {
                input: buffer(
                    "Scene triangles and bins",
                    input_size,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                ),
                output: buffer(
                    "Scene premultiplied pixels",
                    output_size,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                ),
                readback: buffer(
                    "Scene final readback",
                    output_size,
                    wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                ),
                reflection_radiance:buffer("Rough reflection radiance and variance",auxiliary_size,wgpu::BufferUsages::STORAGE),
                reflection_guides:buffer("Rough reflection depth normal material guides",auxiliary_size,wgpu::BufferUsages::STORAGE),
                filtered:denoise.then(||buffer("Filtered scene pixels",output_size,wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_SRC)),
                denoise,
                input_size,
                output_size,
                readback_size:output_size,
                atlas: AtlasUpload::default(),
                world: None,
            });
        }
        let b = self.buffers.as_mut().unwrap();
        b.world=None; // Legacy inline upload can overwrite stable resident regions.
        let scope = g.device.push_error_scope(wgpu::ErrorFilter::Validation);
        // The atlas moves when tile/geometry counts change. Match its exact bytes AND
        // its destination offset; buffer replacement also discards this record.
        let atlas_offset = u32::from_le_bytes(input[20..24].try_into().unwrap()) as usize * 4;
        let atlas = &input[atlas_offset..];
        g.queue.write_buffer(&b.input, 0, &input[..atlas_offset]);
        let uploaded = if !b.atlas.matches(atlas_offset, atlas) {
            if !atlas.is_empty() {
                g.queue.write_buffer(&b.input, atlas_offset as u64, atlas);
            }
            b.atlas.remember(atlas_offset, atlas);
            atlas.len()
        } else {
            0
        };
        TEXTURE_UPLOAD.with(|v| v.set(uploaded));
        let group = g.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: b.input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: b.output.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(
                        &self.empty_background.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry{binding:4,resource:b.reflection_radiance.as_entire_binding()},
                wgpu::BindGroupEntry{binding:5,resource:b.reflection_guides.as_entire_binding()},
                wgpu::BindGroupEntry{binding:6,resource:self.empty_atlas.as_entire_binding()},
                wgpu::BindGroupEntry{binding:7,resource:self.empty_atlas.as_entire_binding()},
            ],
        });
        let mut encoder = g.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        if let Some(filtered)=b.filtered.as_ref().filter(|_|denoise) {
            let params=g.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{
                label:Some("Guided reflection filter dimensions"),contents:&[w,h,1,0].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>(),usage:wgpu::BufferUsages::UNIFORM
            });
            let group=g.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Guided reflection storage bindings"),
                layout:&self.filter_storage_pipeline.get_bind_group_layout(0),entries:&[
                    wgpu::BindGroupEntry{binding:0,resource:b.output.as_entire_binding()},
                    wgpu::BindGroupEntry{binding:1,resource:filtered.as_entire_binding()},
                    wgpu::BindGroupEntry{binding:2,resource:params.as_entire_binding()},
                    wgpu::BindGroupEntry{binding:3,resource:b.reflection_radiance.as_entire_binding()},
                    wgpu::BindGroupEntry{binding:4,resource:b.reflection_guides.as_entire_binding()},
                ]});
            {
                let mut pass=encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(&self.filter_storage_pipeline);pass.set_bind_group(0,&group,&[]);
                pass.dispatch_workgroups(w.div_ceil(8),h.div_ceil(8),1);
            }
            encoder.copy_buffer_to_buffer(filtered,0,&b.readback,0,output_size);
        }else{encoder.copy_buffer_to_buffer(&b.output, 0, &b.readback, 0, output_size);}
        let fence = g.context.submit_scene_fence(encoder.finish());
        let (tx, rx) = std::sync::mpsc::channel();
        b.readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
        let completion = (|| {
            g.context.wait_scene_fence(&fence,std::time::Duration::from_secs(30)).map_err(fail)?;
            rx.recv_timeout(std::time::Duration::from_secs(2))
                .map_err(fail)?
                .map_err(fail)?;
            Ok(())
        })();
        let validation = pollster::block_on(scope.pop());
        if let Err(e) = completion {
            b.readback.unmap();
            return Err(e);
        }
        if let Some(e) = validation {
            b.readback.unmap();
            return Err(fail(e));
        }
        let result = (|| {
            let mapped = b.readback.slice(..).get_mapped_range().map_err(fail)?;
            let pixels: Vec<[f32; 4]> = mapped
                .chunks_exact(16)
                .map(|p| {
                    std::array::from_fn(|i| {
                        f32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap())
                    })
                })
                .collect();
            if pixels.iter().flatten().any(|v| !v.is_finite()) {
                return Err(fail("nonfinite GPU output"));
            }
            Ok(pixels)
        })();
        b.readback.unmap();
        if !g.failure_messages().is_empty() {
            return Err(fail("device failure"));
        }
        result
    }

    fn run_frame(&mut self, request: SceneRenderRequest<'_>) -> Result<crate::gpu_frame::GpuFrame> {
        let _resident_profile=crate::profile_capture::scope("3D resident GPU / total host setup and wait (inclusive)");
        let allocation_profile=crate::profile_capture::scope("3D resident GPU / admission and buffer allocation");
        let SceneRenderRequest {
            size,
            region,
            time,
            depth,
            hdr,
            gpu_background,
            prefix,
            suffix,
            atlas_texel_count,
            cpu_atlas_copies,
            atlas_copies, staged_atlas,
            ordered_bounds,ordered_capacity,gpu_project_count,project_cameras,static_ranges,local_plan,batch_group_limit,wavefront_stride,wavefront_banded_residency,optical_maps,residual_bump,caustic_plan,depth_dof_preview,layout_contact,fog_depth_capture,cancelled,
        } = request;
        if caustic_plan.is_none(){self.caustic_resident=None;}
        if STAGING_ACTIVE.load(Ordering::Acquire)&&staged_atlas.is_none(){return Err(fail("exclusive pressure atlas scene is active; retry ordinary scene"));}
        // The authoritative same-device/extent/color background checks and its full
        // F32 bytes enter source_texture_bytes/workspace reservation below. The
        // borrowed GpuFrame stays live through native submission and completion.
        if staged_atlas.is_some()&&(wavefront_stride.is_some()||wavefront_banded_residency||depth_dof_preview.is_some()){
            return Err(fail("pressure atlas supports ordinary native scene or bounded original-coordinate Region only"));
        }
        if batch_group_limit.is_some(){crate::render::check_cancelled(cancelled)?;}
        let local_plan=local_plan.filter(|plan|!plan.is_empty());
        if local_plan.is_none(){self.local_packet_producer=None;}
        let [w, h] = size;
        if let Some(rect)=region{
            rect.check(w,h)?;
            if batch_group_limit.is_none()||wavefront_stride.is_some()||wavefront_banded_residency||depth_dof_preview.is_some(){return Err(crate::region_render::unsupported("Region requires stock bounded native shading without wavefront or optical depth blur"));}
            if self.region_copy_pipeline.is_none(){
                let validation=self.gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
                let module=self.gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Original-coordinate region-only frame resolve"),source:wgpu::ShaderSource::Wgsl(format!("{}\n{}",include_str!("../shaders/reflection_denoise.wgsl"),include_str!("../shaders/scene_output_region.wgsl")).into())});
                let pipeline=self.gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("Native region output"),layout:None,module:&module,entry_point:Some("main"),compilation_options:Default::default(),cache:None});
                if let Some(e)=pollster::block_on(validation.pop()){return Err(fail(e));}
                self.region_copy_pipeline=Some(pipeline);
            }
        }
        let epoch = CACHE_EPOCH.load(Ordering::SeqCst);
        if self.epoch != epoch {
            self.buffers = None;
            self.caustic_resident=None;
            self.resident_atlas = None;
            self.ordered_bin_buffers=None;
            self.project_camera_buffer=None;
            self.local_packet_producer=None;
            self.epoch = epoch;
        }
        if ordered_bounds.is_some() && self.ordered_bin_pipeline.is_none(){
            let validation=self.gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let shader=self.gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor{
                label:Some("GPU ordered scene bounds"),source:wgpu::ShaderSource::Wgsl(include_str!("../shaders/ordered_scene_bounds.wgsl").into())
            });
            let pipeline=self.gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("Ordered scene raster bins diagnostic"),layout:None,module:&shader,entry_point:Some("ordered_scene_bins"),compilation_options:Default::default(),cache:None});
            if let Some(e)=pollster::block_on(validation.pop()){return Err(fail(e));}
            self.ordered_bin_pipeline=Some(pipeline);
        }
        let residual_pipeline_index=usize::from(optical_maps)*2+usize::from(batch_group_limit.is_some());
        if residual_bump&&self.residual_scene_pipelines[residual_pipeline_index].is_none(){
            let source=if batch_group_limit.is_some(){bounded_scene_shader_source_full_variant(optical_maps,true)?}else{scene_shader_source_variant(optical_maps,true).to_owned()};
            let validation=self.gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let module=self.gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor{
                label:Some("Native residual surface-gradient scene"),source:wgpu::ShaderSource::Wgsl(source.into())});
            let pipeline=self.gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{
                label:Some("Native residual surface-gradient scene pipeline"),layout:None,module:&module,
                entry_point:Some("main"),compilation_options:Default::default(),cache:None});
            if let Some(e)=pollster::block_on(validation.pop()){return Err(fail(e));}
            self.residual_scene_pipelines[residual_pipeline_index]=Some(pipeline);
        }
        if !residual_bump && optical_maps && batch_group_limit.is_none() && self.optical_scene_pipeline.is_none(){
            let validation=self.gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let module=self.gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor{
                label:Some("Optical image-map resident scene"),source:wgpu::ShaderSource::Wgsl(scene_shader_source(true).into())});
            let pipeline=self.gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{
                label:Some("Native SSS image-map scene"),layout:None,module:&module,
                entry_point:Some("main"),compilation_options:Default::default(),cache:None});
            if let Some(e)=pollster::block_on(validation.pop()){return Err(fail(e));}
            self.optical_scene_pipeline=Some(pipeline);
        }
        if !residual_bump && batch_group_limit.is_some() && (if optical_maps{self.bounded_optical_scene_pipeline.is_none()}else{self.bounded_scene_pipeline.is_none()}){
            let source=bounded_scene_shader_source_variant(optical_maps)?;
            let validation=self.gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let module=self.gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor{
                label:Some("Bounded resident 3D scene"),source:wgpu::ShaderSource::Wgsl(source.into())});
            let pipeline=self.gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{
                label:Some("Native resident 3D scene batch"),layout:None,module:&module,
                entry_point:Some("main"),compilation_options:Default::default(),cache:None});
            if let Some(e)=pollster::block_on(validation.pop()){return Err(fail(e));}
            if optical_maps{self.bounded_optical_scene_pipeline=Some(pipeline);}else{self.bounded_scene_pipeline=Some(pipeline);}
        }
        if gpu_project_count>0 && self.project_packets_pipeline.is_none(){
            let validation=self.gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let module=self.gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor{
                label:Some("GPU direct screen-record projection"),source:wgpu::ShaderSource::Wgsl(include_str!("../shaders/project_scene_packets.wgsl").into())});
            let pipeline=self.gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("GPU direct screen-record projection"),layout:None,module:&module,entry_point:Some("project_scene_packets"),compilation_options:Default::default(),cache:None});
            if let Some(e)=pollster::block_on(validation.pop()){return Err(fail(e));}
            self.project_packets_pipeline=Some(pipeline);
        }
        let g = &self.gpu;
        if !g.failure_messages().is_empty() {
            return Err(fail("device unavailable"));
        }
        if gpu_background.is_some_and(|frame| !std::sync::Arc::ptr_eq(&g.context, &frame.context()))
        {
            return Err(fail("scene background belongs to a different GPU context"));
        }
        let atlas_bytes = atlas_texel_count
            .checked_mul(16)
            .ok_or_else(|| fail("scene atlas size overflow"))?;
        if prefix.len()<32 || !prefix.len().is_multiple_of(4) || !suffix.len().is_multiple_of(4) {
            return Err(fail("invalid sparse scene buffer sections"));
        }
        let word=|offset:usize|->Result<u32>{
            let bytes=prefix.get(offset..offset+4).ok_or_else(||fail("invalid resident scene pointer"))?;
            Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
        };
        let triangle_start=word(12)? as usize;
        let local_triangle_count=word(triangle_start*4)? as usize;
        if let Some(plan)=local_plan {
            if crate::gpu_local_raster::forced_refusal(){
                return Err(crate::gpu_local_raster::unavailable("native fallback regression injection"));
            }
            // Native source ranges were verified against actual planned triangles
            // before packing. They need not have been retained in static cache.
            if ordered_bounds.is_none() || gpu_project_count==0 {
                return Err(crate::gpu_local_raster::unavailable("local instance missing ordered projected raster ranges"));
            }
            // Drop a stale producer before reallocating. Keeps source
            // memory bounded and cannot reuse a replaced mesh Arc.
            if self.local_packet_producer.as_ref().is_some_and(|p|!p.matches_plan(plan,local_triangle_count)){
                self.local_packet_producer=None;
            }
        }
        let ray_pointer_offset=(triangle_start+3)*4;
        let ray_start=word(ray_pointer_offset)? as usize*4;
        let raster_end=if ray_start==0 {prefix.len()}else{ray_start};
        if raster_end<ray_pointer_offset+4 || raster_end>prefix.len() || (ray_start!=0 && raster_end+16>prefix.len()) {
            return Err(fail("invalid resident ray region"));
        }
        let ray=&prefix[raster_end..];
        let tree_relative=if ray.is_empty(){0}else{
            word(ray_start+4)?.checked_sub((ray_start/4)as u32).ok_or_else(||fail("invalid ray tree pointer"))?
        };
        let world_bytes=ray.len().checked_add(suffix.len()).ok_or_else(||fail("scene world size overflow"))?;
        let packed_size=prefix.len().checked_add(suffix.len()).ok_or_else(||fail("scene input size overflow"))?;
        // Avoid a cache for tiny scenes, cap retained CPU exact snapshots, and
        // only reserve modest padding so the regular working-set limit holds.
        let candidate_capacity=if ordered_bounds.is_some() && (256*1024..=32*1024*1024).contains(&world_bytes) {
            Some(self.buffers.as_ref().and_then(|b|b.world.as_ref()).filter(|old|old.raster_capacity>=raster_end)
                .map_or(raster_end.div_ceil(1024*1024)*1024*1024,|old|old.raster_capacity))
        }else{None};
        let device_limit=g.device.limits().max_storage_buffer_binding_size.min(g.device.limits().max_buffer_size);
        let raster_capacity=candidate_capacity.filter(|cap|(*cap as u64).saturating_add(world_bytes as u64).saturating_add(atlas_bytes as u64)<=device_limit);
        let mut resident_capacity=raster_capacity;
        let mut input_size=resident_capacity.map_or(packed_size,|cap|cap+world_bytes) as u64;
        let frame_output_size = w as u64 * h as u64 * 16;
        let denoise=(u32::from_le_bytes(prefix[16..20].try_into().unwrap())&256)!=0;
        let samples=u32::from_le_bytes(prefix[16..20].try_into().unwrap())&255;
        let ring=if wavefront_banded_residency&&denoise&&batch_group_limit.is_some(){
            wavefront_stride.and_then(|stride|crate::gpu_scene_wavefront::band_plan(w,h,samples,stride))
        }else{None};
        if wavefront_banded_residency&&ring.is_none(){
            // Unsupported groups keep the exact existing full-storage route
            // and original admission checks; never lower quality to fit.
            crate::profile_capture::count("3D wavefront banded unsupported group full storage fallback",1);
        }
        let output_size=ring.as_ref().map_or(frame_output_size,|(p,_)|p.one_ring_bytes().unwrap());
        let readback_size=if ring.is_some(){16}else{output_size};
        let depth_preview=depth_dof_preview.is_some()||layout_contact.is_some()||fog_depth_capture;
        if depth_preview&&(ring.is_some()||wavefront_stride.is_some()){return Err(crate::gpu_depth_dof::unsupported("Hardware Depth Blur does not support active wavefront/banded GI capture yet; choose Physical Aperture or explicitly change GI scheduling."));}
        let auxiliary_enabled=denoise||depth_preview;
        let auxiliary_size=if auxiliary_enabled {output_size}else{16};
        // The same storage binding owns disjoint planes: filter geometry guides
        // first, actual pinhole depth/coverage second. No extra binding needed.
        let depth_guide_offset=if depth_preview&&denoise {w.checked_mul(h).ok_or_else(||fail("depth guide index overflow"))?}else{0};
        let guide_size=auxiliary_size.checked_add(if depth_guide_offset>0 {frame_output_size}else{0}).ok_or_else(||fail("depth guide storage overflow"))?;
        let limits = g.device.limits();
        let source_texture_bytes = atlas_copies
            .iter()
            .try_fold(0u64, |total, copy| {
                u64::try_from(copy.texture.atlas_texel_count())
                    .ok()?
                    .checked_mul(16)?
                    .checked_add(total)
            })
            .ok_or_else(|| fail("scene source texture size overflow"))?;
        let copied_source_texture_bytes=source_texture_bytes;
        // Observe physically shared source texture identities, but do not
        // credit potential deduplication before separate allocation proof.
        let unique_source_texture_bytes=if wavefront_stride.is_some()||wavefront_banded_residency{
            let mut unique_sources=std::collections::BTreeMap::new();
            for c in atlas_copies{
                let texture=c.texture.texture();let id=Arc::as_ptr(&texture) as usize;
                unique_sources.entry(id).or_insert(c.texture.atlas_texel_count()as u64*16);
            }
            unique_sources.values().copied().sum::<u64>()
        }else{copied_source_texture_bytes};
        let local_packet_extra=local_plan.map_or(0,|p|p.extra_bytes());
        let background_texture_bytes = if let Some(background) = gpu_background {
            if background.width() != w
                || background.height() != h
                || !Arc::ptr_eq(&background.context(), &g.context)
                || background.role() != crate::render::ImageRole::Color
            {
                return Err(fail("scene background frame metadata or device mismatch"));
            }
            u64::from(w)
                .checked_mul(u64::from(h))
                .and_then(|pixels| pixels.checked_mul(16))
                .ok_or_else(|| fail("scene background texture size overflow"))?
        } else {
            0
        };
        let tile_count=u64::from(w.div_ceil(16))*u64::from(h.div_ceil(16));
        let ordered_bounds_size=ordered_bounds.map_or(0,|b|b.len()as u64*16);
        let ordered_output_size=ordered_bounds.map_or(0,|_|tile_count*(3+u64::from(ordered_capacity))*4);
        let ordered_bytes=self.ordered_bin_buffers.as_ref().map_or(ordered_bounds_size+ordered_output_size+if ordered_bounds.is_some(){16}else{0},|b|
            b.bounds_size.max(ordered_bounds_size)+b.output_size.max(ordered_output_size)+16);
        let project_camera_bytes=(project_cameras.len()*96)as u64;
        let retained_camera_bytes=self.project_camera_buffer.as_ref().map_or(project_camera_bytes,|(_,n)|(*n).max(project_camera_bytes));
        let source_texture_bytes = source_texture_bytes
            .checked_add(retained_camera_bytes).and_then(|v|v.checked_add(ordered_bytes)).and_then(|v|v.checked_add(if auxiliary_enabled {output_size.saturating_mul(2)}else{0}))
            .and_then(|v|v.checked_add(guide_size-auxiliary_size))
            .and_then(|v|v.checked_add(if depth_dof_preview.is_some(){frame_output_size.saturating_mul(3)+u64::from(w.div_ceil(16))*u64::from(h.div_ceil(16))*4+48}else if layout_contact.is_some(){frame_output_size+32}else{0}))
            .and_then(|v|v.checked_add(if fog_depth_capture{frame_output_size+16}else{0}))
            .and_then(|v|v.checked_add(background_texture_bytes))
            .and_then(|v|v.checked_add(local_plan.map_or(0,|p|p.extra_bytes())))
            .ok_or_else(|| fail("scene source texture/instance size overflow"))?;
        // Explicit ledger for the diagnostic path. Count same source textures,
        // atlas, camera/bin/background/local resources, 3 ring buffers and full
        // output texture; conservatively include padded eventual readback or
        // reusable wavefront scratch, whichever phase is larger, and 16B placeholder.
        // Existing non-ring admission remains byte-for-byte unchanged.
        let charged_atlas_bytes=staged_atlas.map_or(atlas_bytes as u64,|a|a.actual_bytes());
        let working_set_fits=|input:u64|{
            if let Some((plan,scratch))=&ring{
                let static_bytes=source_texture_bytes.checked_sub(auxiliary_size.saturating_mul(2))
                    .and_then(|v|v.checked_add(input)).and_then(|v|v.checked_add(atlas_bytes as u64));
                let phase_peak=plan.staging_readback_bytes().map(|n|n.max(*scratch));
                static_bytes.and_then(|v|v.checked_add(plan.ring_bytes()?))
                    .and_then(|v|v.checked_add(frame_output_size))
                    .and_then(|v|v.checked_add(phase_peak?)).and_then(|v|v.checked_add(16))
                    .is_some_and(|n|n<=crate::gpu_context::MAX_GPU_TRANSIENT_BYTES)
            }else{scene_working_set_fits(input.saturating_add(charged_atlas_bytes),source_texture_bytes,output_size,output_size,
                crate::gpu_context::MAX_GPU_TRANSIENT_BYTES)}
        };
        // Optional padding must not turn a previously admitted packet into
        // a resource-budget failure. Fall back to compact full writes.
        if resident_capacity.is_some() && !working_set_fits(input_size) {
            resident_capacity=None; input_size=packed_size as u64;
        }
        let paged_tail=staged_atlas.and_then(|a|a.tail.as_ref().map(|(b,_)|b));
        // run_frame sets resident flag 512 and relocates suffix metadata;
        // b.input and atlas.buffer are independent actual shader bindings.
        // Charge the actual staged capacity (not only populated texels).
        let atlas_head_bytes=staged_atlas.map_or((atlas_bytes as u64).max(16),|a|a.buffer.size());
        check_resident_scene_allocations(&limits,input_size,atlas_head_bytes,paged_tail.map(wgpu::Buffer::size),output_size,readback_size,guide_size,auxiliary_size)?;
        if let Some((p,_))=&ring{
            let bytes=p.staging_readback_bytes().ok_or_else(||fail("scene ring readback size overflow"))?;
            check_scene_allocation("scene3d.ring_readback",bytes,false,&limits)?;
        }
        crate::profile_capture::count("3D admission input bytes",input_size);
        crate::profile_capture::count("3D admission retained source texture bytes",copied_source_texture_bytes);
        crate::profile_capture::count("3D admission observed unique source texture bytes",unique_source_texture_bytes);
        crate::profile_capture::count("3D admission local packet extra bytes",local_packet_extra);
        crate::profile_capture::count("3D admission source texture and auxiliary sum",source_texture_bytes);
        crate::profile_capture::count("3D admission atlas bytes",atlas_bytes as u64);
        crate::profile_capture::count("3D admission retained ordered bin bytes",ordered_bytes);
        crate::profile_capture::count("3D admission retained camera bytes",retained_camera_bytes);
        crate::profile_capture::count("3D admission background bytes",background_texture_bytes);
        crate::profile_capture::count("3D admission output texture bytes",frame_output_size);
        crate::profile_capture::count("3D admission actual output buffer bytes",output_size);
        crate::profile_capture::count("3D admission actual readback buffer bytes",readback_size);
        crate::profile_capture::count("3D admission auxiliary guide buffer bytes",auxiliary_size.saturating_add(guide_size));
        if let Some((plan,scratch))=&ring{
            crate::profile_capture::count("3D wavefront ring rows",u64::from(plan.ring_rows));
            crate::profile_capture::count("3D wavefront ring aggregate buffer bytes",plan.ring_bytes().unwrap());
            crate::profile_capture::count("3D wavefront ring admitted scratch bytes",*scratch);
            crate::profile_capture::count("3D wavefront ring admitted boundary staging bytes",plan.staging_readback_bytes().unwrap());
        }
        if !working_set_fits(input_size) {
            if fog_depth_capture{return Err(crate::error("PREVIEW_FOG_DEPTH_UNAVAILABLE","scene3d","Optional scene depth guide exceeds native resource budget"));}
            if layout_contact.is_some(){return Err(fail("Layout Contact AO depth/output exceeds existing scene working-set budget; disable the optional contact preview or use lower raster resolution"));}
            if depth_dof_preview.is_some(){return Err(crate::gpu_depth_dof::unsupported("Depth preview overscan exceeds existing scene working-set budget"));}
            if local_plan.is_some(){return Err(crate::gpu_local_raster::unavailable("local indexed working set exceeds GPU preview resource budget"));}
            // The numbers are resource accounting only: no layer names,
            // paths, prompt text or source content. Always report the unchanged
            // quota and charged atlas capacity on a real admission refusal.
            return Err(fail(format!("scene working set exceeds the GPU resource budget (budget {}, input {input_size}, atlas logical {atlas_bytes}, atlas charged {charged_atlas_bytes}, source textures {copied_source_texture_bytes} (observed unique {unique_source_texture_bytes}), local packet {local_packet_extra}, ordered {ordered_bytes}, camera {retained_camera_bytes}, background {background_texture_bytes}, output buffer {output_size}, guide buffers {}, readback allocation {readback_size}, full texture {frame_output_size}, ring {})",crate::gpu_context::MAX_GPU_TRANSIENT_BYTES,auxiliary_size.saturating_add(guide_size),ring.is_some())));
        }
        // In the candidate path reserve the real non-atlas working set as
        // well; existing optional cache pressure eviction remains exact.
        // This is conservative if a remaining source has its own reservation.
        let mut staged_workspace=if staged_atlas.is_some(){
            let bytes=input_size.checked_add(source_texture_bytes).and_then(|n|n.checked_add(output_size)).and_then(|n|n.checked_add(readback_size)).and_then(|n|n.checked_add(frame_output_size)).ok_or_else(||fail("staged scene workspace overflow"))?;
            staged_atlas.unwrap().reclaim_idle_producers_for(bytes)?;
            // The owned fog guide has its own reservation at publication.
            // Charge it in peak admission/reclamation above but not twice
            // in the device-wide ledger while the scene workspace is held.
            let workspace_bytes=bytes.saturating_sub(if fog_depth_capture{frame_output_size+16}else{0});
            Some(g.context.reserve_transient(workspace_bytes,"pressure staged scene other working set")?)
        }else{None};
        if let Some(plan)=local_plan{
            let _local_profile=crate::profile_capture::scope("3D local indexed source/instance upload");
            if let Some(producer)=self.local_packet_producer.as_mut(){
                let bytes=producer.update_plan(&g.context,plan).map_err(crate::gpu_local_raster::unavailable)?;
                crate::profile_capture::count("3D local source GPU upload bytes",0);
                crate::profile_capture::count("3D local changed instance descriptor bytes",bytes as u64);
                crate::profile_capture::count("3D local immutable source cache hit",1);
            }else{
                let producer=crate::gpu_local_raster::LocalPacketProducer::new(&g.context,plan.sources.clone(),plan.placements.clone(),local_triangle_count).map_err(crate::gpu_local_raster::unavailable)?;
                crate::profile_capture::count("3D local source GPU upload bytes",producer.source_upload_bytes as u64);
                crate::profile_capture::count("3D local initial instance descriptor bytes",producer.descriptor_upload_bytes as u64);
                crate::profile_capture::count("3D local immutable source cache miss",1);
                self.local_packet_producer=Some(producer);
            }
            crate::profile_capture::count("3D local instance allocation bytes",plan.extra_bytes());
        }
        if self
            .buffers
            .as_ref()
            .is_none_or(|b| b.input_size < input_size || b.output_size != output_size || b.readback_size!=readback_size || b.denoise!=auxiliary_enabled || b.reflection_guides.size()!=guide_size)
        {
            if ring.is_some(){self.buffers.take();}
            crate::profile_capture::count("3D newly allocated scene input buffer bytes",input_size);
            crate::profile_capture::count("3D newly allocated scene output/readback/guide bytes",output_size.saturating_add(readback_size).saturating_add(auxiliary_size.saturating_add(guide_size)));
            let buffer = |label, size, usage| {
                g.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage,
                    mapped_at_creation: false,
                })
            };
            self.buffers = Some(Buffers {
                input: buffer(
                    "Scene triangles and bins",
                    input_size,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                ),
                output: buffer(
                    "Scene premultiplied pixels",
                    output_size,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                ),
                readback: buffer(
                    "Scene final readback",
                    readback_size,
                    wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                ),
                reflection_radiance:buffer("Rough reflection radiance and variance",auxiliary_size,wgpu::BufferUsages::STORAGE),
                reflection_guides:buffer("Rough reflection guides and optional independent preview depth",guide_size,wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_SRC),
                filtered:None,
                denoise:auxiliary_enabled,
                input_size,
                output_size,
                readback_size,
                atlas: AtlasUpload::default(),
                world: None,
            });
        }
        let atlas_size=(atlas_bytes as u64).max(16);
        if staged_atlas.is_some_and(|a|a.actual_bytes()<atlas_size){return Err(fail("staged payload exceeds physically allocated pages"));}
        if staged_atlas.is_none() && self.resident_atlas.as_ref().is_none_or(|a|a.size!=atlas_size) {
            crate::profile_capture::count("3D resident atlas allocation bytes",atlas_size);
            self.resident_atlas=Some(ResidentAtlas {
                buffer:g.device.create_buffer(&wgpu::BufferDescriptor{
                    label:Some("Resident independent scene texels"),
                    size:atlas_size,usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation:false,
                }),size:atlas_size,sources:Vec::new(),
            });
        }
        let mut local_atlas=staged_atlas.map(|a|ResidentAtlas{buffer:a.buffer.clone(),size:a.buffer.size(),sources:Vec::new()});
        let atlas=if let Some(a)=local_atlas.as_mut(){a}else{self.resident_atlas.as_mut().unwrap()};
        // CPU-generated texels are always rewritten. They cannot invalidate
        // a cached GPU segment unless their actual ranges overlap.
        let mut gpu_ranges:Vec<_>=atlas_copies.iter().map(|copy|(copy.offset,copy.offset.saturating_add(copy.texture.atlas_texel_count()))).collect();
        gpu_ranges.sort_unstable();
        let disjoint=cpu_atlas_copies.iter().all(|copy| {
            let end=copy.offset.saturating_add(copy.pixels.len());
            !gpu_ranges.iter().any(|&(start,stop)|copy.offset<stop && start<end)
        });
        let reuse_atlas=staged_atlas.is_none() && disjoint && atlas.matches(atlas_copies);
        if !reuse_atlas {atlas.sources.clear();}
        crate::profile_capture::count(if reuse_atlas {"3D resident atlas hit"}else{"3D resident atlas miss"},1);
        for copy in atlas_copies {
            if copy.texture.device_identity()!=Arc::as_ptr(&g.context) as usize
                || copy.offset.checked_add(copy.texture.atlas_texel_count()).is_none_or(|end|end>atlas_texel_count) {
                return Err(fail("invalid resident mesh texture/device range"));
            }
        }
        drop(allocation_profile);
        let upload_profile=crate::profile_capture::scope("3D resident GPU / CPU buffer upload");
        let b = self.buffers.as_mut().unwrap();
        b.atlas=AtlasUpload::default(); // resident metadata may overlap a previous inline atlas

        let scope = g.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let atlas_offset = prefix.len();
        let suffix_offset = atlas_offset
            .checked_add(atlas_bytes)
            .ok_or_else(|| fail("scene suffix offset overflow"))?;
        if prefix.len() < 32 || !prefix.len().is_multiple_of(4) || !suffix.len().is_multiple_of(4) {
            return Err(fail("invalid sparse scene buffer sections"));
        }
        let declared_atlas_offset =
            u32::from_le_bytes(prefix[20..24].try_into().unwrap()) as usize * 4;
        let declared_suffix_offset =
            u32::from_le_bytes(prefix[24..28].try_into().unwrap()) as usize * 4;
        if declared_atlas_offset != atlas_offset || declared_suffix_offset != suffix_offset {
            return Err(fail("sparse scene offsets do not match the packed header"));
        }
        let triangle_start = u32::from_le_bytes(prefix[12..16].try_into().unwrap()) as usize;
        let triangle_end = declared_atlas_offset / 4;
        let triangle_words = triangle_end.saturating_sub(triangle_start);
        let count=u32::from_le_bytes(prefix[triangle_start*4..triangle_start*4+4].try_into().unwrap()) as usize;
        SCENE_TRIANGLES.with(|v| v.set(count));
        SCENE_PACKET_BYTES.with(|v| v.set(triangle_words*4));
        // Keep incoming pack contract for legacy tests; resident dispatch
        // marks independent atlas and rewrites the suffix pointer only.
        let mut header=prefix[..32].to_vec();
        let flags=u32::from_le_bytes(header[16..20].try_into().unwrap())|512;
        header[16..20].copy_from_slice(&flags.to_le_bytes());
        let previous=b.world.take();
        let mut next_world=None;
        let mut uploaded=0usize;
        if let Some(cap)=resident_capacity {
            let suffix_at=cap+ray.len();
            header[24..28].copy_from_slice(&((suffix_at/4) as u32).to_le_bytes());
            g.queue.write_buffer(&b.input,0,&header);
            let raster_source=ResidentRasterSource::qualified(prefix,[w,h],triangle_start,raster_end,static_ranges,gpu_project_count);
            let keep_raster=raster_source.as_ref().is_some_and(|current|previous.as_ref().is_some_and(|old|
                old.raster_capacity==cap && old.raster_source.as_ref()==Some(current)));
            uploaded+=32;
            if keep_raster{
                let mut gap_bytes=0usize;
                for gap in raster_source.as_ref().unwrap().upload_gaps(){
                    g.queue.write_buffer(&b.input,gap.start as u64,&prefix[gap.clone()]);
                    gap_bytes+=gap.len();
                }
                uploaded+=gap_bytes;
                crate::profile_capture::count("3D resident static raster bytes upload avoided",(raster_end-32-gap_bytes) as u64);
                crate::profile_capture::count("3D resident static raster source hit",1);
            }else{
                if raster_end>32 {g.queue.write_buffer(&b.input,32,&prefix[32..raster_end]);}
                uploaded+=raster_end-32;
                if raster_source.is_some(){crate::profile_capture::count("3D resident static raster source miss",1);}
            }
            if !ray.is_empty() {
                // Patch just the relocated pointer in raster metadata. The
                // only absolute word inside ray records is the tree header.
                g.queue.write_buffer(&b.input,ray_pointer_offset as u64,&((cap/4) as u32).to_le_bytes());
                uploaded+=4;
            }
            let keep_ray=previous.as_ref().is_some_and(|old|ray_region_matches(old,cap,ray,tree_relative));
            let keep_suffix=previous.as_ref().is_some_and(|old|old.raster_capacity==cap && old.ray.len()==ray.len() && old.suffix==suffix);
            if !ray.is_empty() && !keep_ray {
                g.queue.write_buffer(&b.input,cap as u64,&ray[..4]);
                g.queue.write_buffer(&b.input,cap as u64+4,&(tree_relative+(cap/4)as u32).to_le_bytes());
                g.queue.write_buffer(&b.input,cap as u64+8,&ray[8..]);
                uploaded+=ray.len();
            }
            if !suffix.is_empty() && !keep_suffix {
                g.queue.write_buffer(&b.input,suffix_at as u64,suffix);
                uploaded+=suffix.len();
            }
            let old=previous;
            crate::profile_capture::count(if keep_ray {"3D resident ray bytes hit"}else{"3D resident ray bytes miss"},ray.len() as u64);
            crate::profile_capture::count(if keep_suffix {"3D resident shadow/background bytes hit"}else{"3D resident shadow/background bytes miss"},suffix.len() as u64);
            crate::profile_capture::count("3D resident world saved CPU upload bytes",(if keep_ray{ray.len()}else{0}+if keep_suffix{suffix.len()}else{0})as u64);
            let mut old=old.unwrap_or(ResidentWorld{raster_capacity:cap,ray:Vec::new(),suffix:Vec::new(),ray_tree_relative:tree_relative,raster_source:None});
            old.raster_source=raster_source;
            old.raster_capacity=cap;old.ray_tree_relative=tree_relative;
            if !keep_ray{old.ray.clear();old.ray.extend_from_slice(ray);}
            if !keep_suffix{old.suffix.clear();old.suffix.extend_from_slice(suffix);}
            next_world=Some(old);
        }else{
            header[24..28].copy_from_slice(&(atlas_offset as u32/4).to_le_bytes());
            g.queue.write_buffer(&b.input,0,&header);
            if prefix.len()>32 {g.queue.write_buffer(&b.input,32,&prefix[32..]);}
            if !suffix.is_empty() {g.queue.write_buffer(&b.input,atlas_offset as u64,suffix);}
            uploaded=packed_size;
        }
        let ordered_upload=ordered_bounds.map_or(0,|b|b.len()*16+16);
        if gpu_project_count>0{
            if project_cameras.is_empty() || project_cameras.iter().flatten().flatten().any(|v|!v.is_finite()){return Err(fail("invalid per-layer GPU camera parameters"));}
            if self.project_camera_buffer.as_ref().is_none_or(|(_,n)|*n<project_camera_bytes){
                let buffer=g.device.create_buffer(&wgpu::BufferDescriptor{label:Some("Resident per-layer GPU projection cameras"),size:project_camera_bytes,usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false});
                self.project_camera_buffer=Some((buffer,project_camera_bytes));
            }
            let bytes=project_cameras.iter().flatten().flatten().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>();
            g.queue.write_buffer(&self.project_camera_buffer.as_ref().unwrap().0,0,&bytes);
            uploaded+=bytes.len();
            crate::profile_capture::count("3D GPU per-layer camera parameter upload bytes",bytes.len()as u64);
        }
        uploaded=uploaded.saturating_add(ordered_upload);
        crate::profile_capture::count("3D GPU ordered bounds CPU upload bytes",ordered_upload as u64);
        let mut cpu_atlas_bytes = 0usize;
        for copy in cpu_atlas_copies {
            if copy.pixels.iter().flatten().any(|value| !value.is_finite()) {
                return Err(fail("nonfinite CPU atlas segment"));
            }
            let bytes = copy
                .pixels
                .len()
                .checked_mul(16)
                .ok_or_else(|| fail("CPU atlas segment size overflow"))?;
            let relative_offset = copy
                .offset
                .checked_mul(16)
                .ok_or_else(|| fail("CPU atlas segment offset overflow"))?;
            let end = relative_offset
                .checked_add(bytes)
                .ok_or_else(|| fail("CPU atlas segment range overflow"))?;
            if end > atlas_bytes {
                return Err(fail("CPU atlas segment exceeds atlas bounds"));
            }
            let packed = copy
                .pixels
                .iter()
                .flat_map(|pixel| pixel.iter().flat_map(|value| value.to_le_bytes()))
                .collect::<Vec<_>>();
            if !packed.is_empty() {
                let boundary=atlas.buffer.size() as usize;
                if let Some(tail)=paged_tail{
                    let first=boundary.saturating_sub(relative_offset).min(packed.len());
                    if first>0{g.queue.write_buffer(&atlas.buffer,relative_offset as u64,&packed[..first]);}
                    if first<packed.len(){g.queue.write_buffer(tail,relative_offset.saturating_sub(boundary) as u64,&packed[first..]);}
                }else{g.queue.write_buffer(&atlas.buffer,relative_offset as u64,&packed);}
            }
            uploaded = uploaded.saturating_add(packed.len());
            cpu_atlas_bytes = cpu_atlas_bytes.saturating_add(packed.len());
        }
        let gpu_atlas_bytes = if reuse_atlas {0}else{atlas_copies.iter().fold(0usize, |total, copy| {
            total.saturating_add(copy.texture.atlas_texel_count().saturating_mul(16))
        })};
        SCENE_ATLAS_TRANSFERS.with(|v| v.set((cpu_atlas_bytes, gpu_atlas_bytes)));
        TEXTURE_UPLOAD.with(|v| v.set(uploaded));
        crate::profile_capture::count("3D CPU queue upload bytes",uploaded as u64);
        crate::profile_capture::count("3D GPU atlas copy bytes",gpu_atlas_bytes as u64);
        drop(upload_profile);
        let mut encode_profile=Some(crate::profile_capture::scope("3D resident GPU / bindings, encode and submit"));
        #[cfg(test)]
        let trace_target = SCENE_TRACE_PIXEL.with(std::cell::Cell::get);
        #[cfg(test)]
        let trace_storage = trace_target.map(|(x, y)| {
            let mut words = vec![0u32; SCENE_TRACE_WORDS_PER_SAMPLE * SCENE_TRACE_MAX_SAMPLES];
            words[0] = x;
            words[1] = y;
            g.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Test-only scene trace records"),
                    contents: &words
                        .iter()
                        .flat_map(|v| v.to_le_bytes())
                        .collect::<Vec<_>>(),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                })
        });
        #[cfg(test)]
        let trace_readback = trace_target.map(|_| {
            g.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Test-only scene trace readback"),
                size: (SCENE_TRACE_WORDS_PER_SAMPLE * SCENE_TRACE_MAX_SAMPLES * 4) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        });
        // Test-only trace uses binding 3 as diagnostic storage, so keep
        // that private mode on its original unbatched shader.
        #[cfg(test)]
        let batch_group_limit=if trace_target.is_some(){None}else{batch_group_limit};
        #[cfg(test)]
        if trace_target.is_some()&&(optical_maps||residual_bump){return Err(fail("legacy pixel trace unavailable for optical image-map or residual Bump scene"));}
        let scene_pipeline = if residual_bump {self.residual_scene_pipelines[residual_pipeline_index].as_ref().unwrap()}else if optical_maps {
            if batch_group_limit.is_some(){self.bounded_optical_scene_pipeline.as_ref().unwrap()}else{self.optical_scene_pipeline.as_ref().unwrap()}
        }else if batch_group_limit.is_some(){self.bounded_scene_pipeline.as_ref().unwrap()}else{&self.pipeline};
        #[cfg(test)]
        let scene_pipeline=if trace_target.is_some(){&self.trace_pipeline}else{scene_pipeline};
        #[cfg(test)]
        if ring.is_some()&&trace_target.is_some(){return Err(fail("ring unavailable for legacy pixel trace"));}
        let ring_stock=if ring.is_some(){Some(crate::gpu_scene_wavefront::ring_stock_source(&bounded_scene_shader_source_full_variant(optical_maps,residual_bump)?)?)}else{None};
        let ring_pipeline=ring_stock.as_ref().map(|source|{
            let module=g.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Native wavefront ring stock raster"),source:wgpu::ShaderSource::Wgsl(source.clone().into())});
            g.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("Native wavefront ring fallback raster"),layout:None,module:&module,entry_point:Some("main"),compilation_options:Default::default(),cache:None})
        });
        let scene_pipeline=ring_pipeline.as_ref().unwrap_or(scene_pipeline);
        let wide_atlas=atlas_texel_count>MAX_EXACT_ATLAS_TEXELS;
        #[cfg(test)]
        if wide_atlas&&trace_target.is_some(){return Err(fail("legacy pixel trace cannot use wide atlas"));}
        let wide_pipeline=if wide_atlas{
            if !crate::gpu_atlas_address::requested()||ring.is_some()||wavefront_stride.is_some(){
                return Err(fail("wide atlas native shader scope refused"));
            }
            let base=if batch_group_limit.is_some(){bounded_scene_shader_source_full_variant(optical_maps,residual_bump)?}else{scene_shader_source_variant(optical_maps,residual_bump).to_string()};
            let mut source=crate::gpu_atlas_address::shader_source(base).map_err(fail)?;
            if paged_tail.is_some(){source=crate::gpu_atlas_address::paged_shader_source(source).map_err(fail)?;crate::profile_capture::count("3D actual exact paged atlas dispatch",1);}
            let validation=g.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let module=g.device.create_shader_module(wgpu::ShaderModuleDescriptor{
                label:Some("Exact integer indexed wide resident atlas"),source:wgpu::ShaderSource::Wgsl(source.into())});
            let pipeline=g.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{
                label:Some("Exact integer atlas scene variant"),layout:None,module:&module,entry_point:Some("main"),compilation_options:Default::default(),cache:None});
            if let Some(e)=pollster::block_on(validation.pop()){return Err(fail(e));}
            crate::profile_capture::count("3D exact wide atlas dispatch",1);
            Some(pipeline)
        }else{None};
        let scene_pipeline=wide_pipeline.as_ref().unwrap_or(scene_pipeline);
        let caustics=if let Some(plan)=caustic_plan.as_ref(){
            let bounded=batch_group_limit.is_some();
            if self.caustic_resident.as_ref().is_none_or(|p|!p.matches(plan,bounded)){
                self.caustic_resident=None;
                let stock=if bounded{bounded_scene_shader_source_variant(false)?}else{scene_shader_source(false).to_owned()};
                self.caustic_resident=Some(crate::gpu_caustic_forward::Resources::new(g,&stock,&b.input,plan,bounded)?);
                crate::profile_capture::count("3D caustics cold pipeline/chart builds",1);
            }else{
                self.caustic_resident.as_mut().unwrap().prepare(g,&b.input,plan,bounded)?;
            }
            let pass=self.caustic_resident.as_ref().unwrap();
            pass.trace(g,cancelled)?;
            Some(pass)
        }else{self.caustic_resident=None;None};
        let scene_pipeline=caustics.map_or(scene_pipeline,|p|&p.scene_pipeline);
        let ring_uniform=ring.as_ref().map(|(plan,_)|g.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{
            label:Some("Native ring output rows"),contents:&words_to_le_bytes(&[plan.ring_rows,0,0,0]),usage:wgpu::BufferUsages::UNIFORM}));
        let empty_background_view = self.empty_background.create_view(&Default::default());
        let gpu_background_view = gpu_background
            .map(|frame| frame.texture().create_view(&Default::default()))
            .unwrap_or(empty_background_view);
        let ordered=if let Some(bounds)=ordered_bounds {
            let upload_scope=crate::profile_capture::scope("3D resident GPU / ordered bounds upload and resources");
            let cols=w.div_ceil(16);let rows=h.div_ceil(16);
            if self.ordered_bin_buffers.as_ref().is_none_or(|b|b.bounds_size<ordered_bounds_size||b.output_size<ordered_output_size){
                let pipeline=self.ordered_bin_pipeline.as_ref().unwrap();
                let make=|label,size,usage|g.device.create_buffer(&wgpu::BufferDescriptor{label:Some(label),size,usage,mapped_at_creation:false});
                let bounds_size=ordered_bounds_size.max(16);
                let output_size=ordered_output_size.max(16);
                let bounds_buffer=make("Resident CPU raster bounds for GPU ordered bins",bounds_size,wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_DST);
                let config=make("Resident GPU ordered bin config",16,wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST);
                let output=make("Resident GPU ordered raster bin output",output_size,wgpu::BufferUsages::STORAGE);
                let group=g.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Resident ordered bounds and bin output"),layout:&pipeline.get_bind_group_layout(0),entries:&[
                    wgpu::BindGroupEntry{binding:0,resource:bounds_buffer.as_entire_binding()},
                    wgpu::BindGroupEntry{binding:1,resource:config.as_entire_binding()},
                    wgpu::BindGroupEntry{binding:2,resource:output.as_entire_binding()},
                ]});
                self.ordered_bin_buffers=Some(OrderedBinBuffers{bounds:bounds_buffer,config,output,group,bounds_size,output_size});
                crate::profile_capture::count("3D GPU ordered bin newly allocated bytes",bounds_size+output_size+16);
            } else {crate::profile_capture::count("3D GPU ordered bin buffer reuse",1);}
            let b=self.ordered_bin_buffers.as_ref().unwrap();
            // The CPU projection still emits bounds for this bounded stage;
            // bulk-copy the exact initialized u32 words rather than 16 byte
            // iterator conversions per face. Future GPU projection removes
            // this upload completely.
            g.queue.write_buffer(&b.bounds,0,&words_to_le_bytes(bounds.as_flattened()));
            g.queue.write_buffer(&b.config,0,&words_to_le_bytes(&[bounds.len()as u32,cols,rows,ordered_capacity]));
            crate::profile_capture::count("3D diagnostic GPU ordered bins dispatched",1);
            drop(upload_scope);
            Some(b)
        } else {None};
        let batch_origin=batch_group_limit.map(|_|g.device.create_buffer(&wgpu::BufferDescriptor{
            label:Some("Native 3D batch workgroup origin"),size:16,
            usage:wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false}));
        let mut scene_entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: b.input.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: b.output.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&gpu_background_view),
            },
            wgpu::BindGroupEntry{binding:4,resource:b.reflection_radiance.as_entire_binding()},
            wgpu::BindGroupEntry{binding:5,resource:b.reflection_guides.as_entire_binding()},
            wgpu::BindGroupEntry{binding:6,resource:atlas.buffer.as_entire_binding()},
            wgpu::BindGroupEntry{binding:7,resource:ordered.map_or(&self.empty_atlas,|r|&r.output).as_entire_binding()},
        ];
        if let Some(tail)=paged_tail{scene_entries.push(wgpu::BindGroupEntry{binding:8,resource:tail.as_entire_binding()});}
        if let Some(origin)=&batch_origin {
            scene_entries.push(wgpu::BindGroupEntry{binding:3,resource:origin.as_entire_binding()});
        }
        if let Some(buffer)=&ring_uniform{
            scene_entries.push(wgpu::BindGroupEntry{binding:13,resource:buffer.as_entire_binding()});
        }
        #[cfg(test)]
        let scene_entries = {
            let mut scene_entries = scene_entries;
            if let Some(trace_storage) = &trace_storage {
                scene_entries.push(wgpu::BindGroupEntry {
                    binding: 3,
                    resource: trace_storage.as_entire_binding(),
                });
            }
            scene_entries
        };
        let mut scene_entries=scene_entries;
        if let Some(pass)=caustics{scene_entries.extend(pass.scene_entries());}
        let scene_group = g.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Scene resident render bindings"),
            layout: &scene_pipeline.get_bind_group_layout(0),
            entries: &scene_entries,
        });
        let wavefront=if let (Some(stride),Some(_))=(wavefront_stride,batch_group_limit){
            let samples=u32::from_le_bytes(prefix[16..20].try_into().unwrap())&255;
            let variant=ring_stock.clone().map_or_else(||bounded_scene_shader_source_full_variant(optical_maps,residual_bump),Ok)?;
            match crate::gpu_scene_wavefront::Resources::new(g,w,h,samples,stride,&variant,optical_maps,
                &b.input,&atlas.buffer,&scene_entries){
                Ok(v)=>Some(v),
                Err(e) if ring.is_some()=>{let _=pollster::block_on(scope.pop());return Err(fail(format!("ring wavefront admission refused: {e:?}")));},
                Err(_)=>{crate::profile_capture::count("3D wavefront scratch or pipeline admission stock fallback",1);None}
            }
        }else{None};
        let [output_w,output_h]=region.map_or([w,h],|r|r.extent());
        let output_texture =
            crate::gpu_frame::create_frame_texture(&g.context,output_w,output_h, "Resident 3D scene output");
        let output_view = output_texture.create_view(&Default::default());
        let ring_copy_pipeline=ring.as_ref().map(|_|{
            let module=g.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Exact full-neighborhood banded filter"),source:wgpu::ShaderSource::Wgsl(include_str!("../shaders/scene_output_ring.wgsl").into())});
            g.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("Native exact row-ring filter"),layout:None,module:&module,entry_point:Some("main"),compilation_options:Default::default(),cache:None})
        });
        let copy_pipeline=if region.is_some(){self.region_copy_pipeline.as_ref().unwrap()}else{ring_copy_pipeline.as_ref().unwrap_or(&self.frame_copy_pipeline)};
        let params=if let Some(rect)=region{let [x0,y0,x1,y1]=rect.pixels();vec![w,h,u32::from(denoise),0,x0,y0,x1,y1]}else if let Some((plan,_))=&ring{vec![w,h,u32::from(denoise),plan.ring_rows,0,0,0,0]}else{vec![w,h,u32::from(denoise),0]};
        let params_buffer = g
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Scene frame-copy dimensions"),
                contents: &params
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect::<Vec<_>>(),
                usage: if ring.is_some(){wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST}else{wgpu::BufferUsages::UNIFORM},
            });
        let copy_group = g.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Scene frame-copy bindings"),
            layout: &copy_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: b.output.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry{binding:3,resource:b.reflection_radiance.as_entire_binding()},
                wgpu::BindGroupEntry{binding:4,resource:b.reflection_guides.as_entire_binding()},
            ],
        });
        let mut encoder = g.device.create_command_encoder(&Default::default());
        if !reuse_atlas {
            for copy in atlas_copies {
                if let Some(a)=staged_atlas{a.encode_copy(&copy.texture,&mut encoder,copy.offset)?;}
                else{copy.texture.encode_atlas_copy(&mut encoder,&atlas.buffer,copy.offset)?;}
            }
        }
        if let Some(ordered)=ordered {
            if let Some(producer)=self.local_packet_producer.as_ref(){
                producer.encode(&g.context,&mut encoder,&b.input,triangle_start,count).map_err(crate::gpu_local_raster::unavailable)?;
                crate::profile_capture::count("3D GPU local packet producer dispatch",1);
            }
            if gpu_project_count>0{
                let pipeline=self.project_packets_pipeline.as_ref().unwrap();
                let group=g.device.create_bind_group(&wgpu::BindGroupDescriptor{
                    label:Some("GPU projected records and bounds"),layout:&pipeline.get_bind_group_layout(0),entries:&[
                        wgpu::BindGroupEntry{binding:0,resource:b.input.as_entire_binding()},
                        wgpu::BindGroupEntry{binding:1,resource:ordered.bounds.as_entire_binding()},
                        wgpu::BindGroupEntry{binding:2,resource:self.project_camera_buffer.as_ref().unwrap().0.as_entire_binding()},
                    ]});
                let timestamps=g.context.compute_pass_timestamp_writes("3d/GPU direct screen records");
                let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("GPU directs screen coordinates and raster bounds"),timestamp_writes:timestamps.as_ref().map(|t|t.descriptor())});
                pass.set_pipeline(pipeline);pass.set_bind_group(0,&group,&[]);pass.dispatch_workgroups((count as u32).div_ceil(64),1,1);
            }
            let timestamps=g.context.compute_pass_timestamp_writes("3d/ordered GPU scene bins");
            let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("GPU ordered bins before actual raster"),timestamp_writes:timestamps.as_ref().map(|t|t.descriptor())});
            pass.set_pipeline(self.ordered_bin_pipeline.as_ref().unwrap());pass.set_bind_group(0,&ordered.group,&[]);pass.dispatch_workgroups(w.div_ceil(16)*h.div_ceil(16),1,1);
        }
        if let Some(limit)=batch_group_limit {
            // Uploads, atlas copies, local projection and ordered bins
            // complete once. All subsequent commands reuse resident state.
            let result=(|| -> Result<wgpu::CommandEncoder> {
                let preparation=g.context.submit_scene_fence(encoder.finish());
                if let Some(a)=staged_atlas{a.track(&preparation.submission)?;}
                if let Some(a)=staged_workspace.as_mut(){a.track_submission(&preparation.submission);}
                for copy in atlas_copies {copy.texture.track_transient_submission(&preparation.submission);}
                drop(encode_profile.take());
                {
                    let _wait=crate::profile_capture::scope("3D resident GPU / completion wait (host)");
                    g.context.wait_scene_fence(&preparation,std::time::Duration::from_secs(30)).map_err(fail)?;
                }
                crate::profile_capture::count("3D bounded resident scene preparation submissions",1);
                crate::render::check_cancelled(cancelled)?;
                if !g.failure_messages().is_empty(){return Err(fail("device failure"));}
                let origin=batch_origin.as_ref().unwrap();
                if let Some(wavefront)=&wavefront{
                    if let Some((plan,_))=&ring{
                        wavefront.render_banded(g,origin,scene_pipeline,&scene_group,plan,cancelled,|span|{
                            crate::render::check_cancelled(cancelled)?;
                            g.queue.write_buffer(&params_buffer,0,&words_to_le_bytes(&[w,h,u32::from(denoise),plan.ring_rows,span.y,span.rows,0,0]));
                            let mut enc=g.device.create_command_encoder(&Default::default());
                            {let timestamps=g.context.compute_pass_timestamp_writes("3d/wavefront/ring-filter");
                             let mut pass=enc.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("Native full-neighborhood ring band resolve"),timestamp_writes:timestamps.as_ref().map(|t|t.descriptor())});
                             pass.set_pipeline(copy_pipeline);pass.set_bind_group(0,&copy_group,&[]);pass.dispatch_workgroups(w.div_ceil(8),span.rows.div_ceil(8),1);}
                            let submission=g.context.submit_scene_fence(enc.finish());
                            g.context.wait_scene_fence(&submission,std::time::Duration::from_secs(30)).map_err(fail)?;
                            if !g.failure_messages().is_empty(){return Err(fail("device failure"));}
                            crate::profile_capture::count("3D wavefront ring filter bands",1);crate::profile_capture::count("3D wavefront ring filtered original pixels",u64::from(w)*u64::from(span.rows));
                            Ok(())
                        })?;
                    }else{wavefront.render(g,origin,scene_pipeline,&scene_group,cancelled)?;}
                }else{
                let responsive=crate::scene_render_settings::preview_detail_active()&&limit>256
                    &&(region.is_some()||g.context.interactive_optical_batch_active());
                let mut planner=if let Some(rect)=region{
                    let halo=if denoise {4}else{0};
                    let p=if responsive{
                        crate::profile_capture::count("3D responsive bounded exact Preview Region dispatch",1);
                        crate::gpu_scene_batch::Planner::responsive_region(w,h,rect.pixels(),halo,limit)
                    }else{crate::gpu_scene_batch::Planner::region(w,h,rect.pixels(),halo,limit)}
                    .ok_or_else(||crate::region_render::unsupported("Invalid region workgroup extent"))?;
                    crate::profile_capture::count("3D region requested original pixels",u64::from(output_w)*u64::from(output_h));
                    crate::profile_capture::count("3D region full-frame baseline workgroups",u64::from(w.div_ceil(8))*u64::from(h.div_ceil(8)));
                    crate::profile_capture::count("3D region native halo pixels",halo as u64);
                    p
                }else if responsive{
                    crate::profile_capture::count("3D responsive bounded Preview dispatch",1);
                    crate::gpu_scene_batch::Planner::responsive(w,h,limit)
                }else{crate::gpu_scene_batch::Planner::new(w,h,limit)};
                crate::profile_capture::count("3D bounded resident scene maximum workgroups per submission",limit as u64);
                while let Some(chunk)=planner.next(){
                    crate::render::check_cancelled(cancelled)?;
                    let offset=chunk.pixel_offset();
                    let started=std::time::Instant::now();
                    let submission={
                        let _encode=crate::profile_capture::scope("3D resident GPU / bindings, encode and submit");
                        // All previous submissions have completed, so this
                        // one small uniform update cannot race older chunks.
                        g.queue.write_buffer(origin,0,&words_to_le_bytes(&[offset[0],offset[1],0,0]));
                        let mut encoder=g.device.create_command_encoder(&Default::default());
                        {
                            let timestamps=g.context.compute_pass_timestamp_writes("3d/raster-shading-rays/bounded");
                            let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{
                                label:Some("Bounded native raster shading and rays"),
                                timestamp_writes:timestamps.as_ref().map(|t|t.descriptor())});
                            pass.set_pipeline(scene_pipeline);
                            pass.set_bind_group(0,&scene_group,&[]);
                            pass.dispatch_workgroups(chunk.extent[0],chunk.extent[1],1);
                        }
                        g.context.submit_scene_fence(encoder.finish())
                    };
                    {
                        let _wait=crate::profile_capture::scope("3D resident GPU / completion wait (host)");
                        // Keep the original fence and report failure; never
                        // retry a timed-out submission or relax the watchdog.
                        g.context.wait_scene_fence(&submission,std::time::Duration::from_secs(30)).map_err(fail)?;
                    }
                    if !g.failure_messages().is_empty(){return Err(fail("device failure"));}
                    crate::profile_capture::count("3D bounded resident scene completed shading submissions",1);
                    crate::profile_capture::count("3D bounded resident scene completed workgroups",chunk.groups() as u64);
                    if region.is_some(){crate::profile_capture::count("3D region actual completed shading workgroups",chunk.groups() as u64);}
                    let elapsed=started.elapsed();
                    if responsive {crate::profile_capture::count("3D responsive bounded submission elapsed us",elapsed.as_micros().min(u128::from(u64::MAX))as u64);}
                    planner.completed(chunk,elapsed);
                }
                }
                crate::render::check_cancelled(cancelled)?;
                // Only now may the unchanged full-frame filter/copy sample
                // adjacent radiance and guides. No per-chunk filtering.
                Ok(g.device.create_command_encoder(&Default::default()))
            })();
            encoder=match result {
                Ok(next)=>next,
                Err(e)=>{
                    // Never publish partial output or mark scene caches valid.
                    // A timeout is still a failure; drop the fresh snapshot
                    // and leave future resource admission to existing logic.
                    let _=pollster::block_on(scope.pop());
                    return Err(e);
                }
            };
        }else{
        {
            let timestamps=g.context.compute_pass_timestamp_writes("3d/raster-shading-rays");
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Rasterize scene into resident output buffer"),
                timestamp_writes: timestamps.as_ref().map(|t|t.descriptor()),
            });
            pass.set_pipeline(scene_pipeline);
            pass.set_bind_group(0, &scene_group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        }
        #[cfg(test)]
        if let (Some(trace_storage), Some(trace_readback)) = (&trace_storage, &trace_readback) {
            encoder.copy_buffer_to_buffer(
                trace_storage,
                0,
                trace_readback,
                0,
                (SCENE_TRACE_WORDS_PER_SAMPLE * SCENE_TRACE_MAX_SAMPLES * 4) as u64,
            );
        }
        if ring.is_none(){
            let timestamps=g.context.compute_pass_timestamp_writes(if denoise {"3d/denoise-and-copy"}else{"3d/copy-output"});
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Copy 3D scene into resident frame texture"),
                timestamp_writes: timestamps.as_ref().map(|t|t.descriptor()),
            });
            pass.set_pipeline(copy_pipeline);
            pass.set_bind_group(0, &copy_group, &[]);
            pass.dispatch_workgroups(output_w.div_ceil(8), output_h.div_ceil(8), 1);
            if region.is_some(){crate::profile_capture::count("3D region actual resolve workgroups",u64::from(output_w.div_ceil(8))*u64::from(output_h.div_ceil(8)));}
        }
        let fence = g.context.submit_scene_fence(encoder.finish());
        let submission = &fence.submission;
        if let Some(a)=staged_atlas{a.track(submission)?;}
        if let Some(a)=staged_workspace.as_mut(){a.track_submission(submission);}
        drop(encode_profile.take());
        let wait_profile=crate::profile_capture::scope("3D resident GPU / completion wait (host)");
        #[cfg(test)]
        let trace_receiver = trace_readback.as_ref().map(|buffer| {
            let (tx, rx) = std::sync::mpsc::channel();
            buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = tx.send(result);
                });
            rx
        });
        // Generated environment/material textures keep a transient-pool lease
        // until the scene atlas has finished consuming them. The local atlas
        // copy list drops when this render returns, so tie each lease to the
        // actual submission before that can happen.
        if batch_group_limit.is_none(){
            for copy in atlas_copies {copy.texture.track_transient_submission(submission);}
        }
        let completion = g.context.wait_scene_fence(&fence,std::time::Duration::from_secs(30));
        if let Err(error) = completion {
            return Err(fail(error));
        }
        drop(wait_profile);
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(fail(error));
        }
        if !g.failure_messages().is_empty() {
            return Err(fail("device failure"));
        }
        #[cfg(test)]
        if let (Some(buffer), Some(receiver)) = (&trace_readback, trace_receiver) {
            receiver
                .recv_timeout(std::time::Duration::from_secs(2))
                .map_err(fail)?
                .map_err(fail)?;
            let mapped = buffer.slice(..).get_mapped_range().map_err(fail)?;
            let words = mapped
                .chunks_exact(4)
                .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
                .collect::<Vec<_>>();
            drop(mapped);
            buffer.unmap();
            SCENE_TRACE_RESULT.with(|result| *result.borrow_mut() = Some(words));
        }
        if batch_group_limit.is_some(){
            if ring.is_none(){crate::profile_capture::count(if region.is_some(){"3D region complete filter/copy submissions"}else{"3D bounded resident scene complete full-frame filter/copy submissions"},1);}
            crate::render::check_cancelled(cancelled)?;
        }
        b.world=next_world;
        if !reuse_atlas && disjoint {
            atlas.sources=atlas_copies.iter().map(|copy|(copy.offset,Arc::downgrade(&copy.texture))).collect();
        }
        if fog_depth_capture{
            crate::gpu_preview_depth::publish(&g.context,&b.output,&b.reflection_guides,depth_guide_offset,[w,h],cancelled)?;
        }
        if let Some(params)=layout_contact{
            return crate::gpu_layout_contact::filter(&g.context,&output_texture,&b.reflection_guides,depth_guide_offset,params,time,depth,hdr,cancelled);
        }
        if let Some(params)=depth_dof_preview{
            return crate::gpu_depth_dof::filter(&g.context,&output_texture,&b.reflection_guides,depth_guide_offset,params,time,depth,hdr,cancelled);
        }
        crate::gpu_frame::GpuFrame::from_texture(
            g.context.clone(),
            std::sync::Arc::new(output_texture),
            output_w,
            output_h,
            time,
            crate::render::ImageRole::Color,
            depth,
            hdr,
        )
    }
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn raster(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &RasterPlan,
    texels: &[[f32; 4]],
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    reflection_geometry: &[crate::ray_scene::ReflectionTriangle],
    background: &[[f32; 4]],
) -> Result<Vec<[f32; 4]>> {
    let input = pack_scene_reflection(
        w,
        h,
        samples,
        TriangleView::Plan(triangles),
        texels,
        occluders,
        transparent_occluders,
        reflection_geometry,
        background,
    )?;
    let mut guard=scene_gpu_admission(false,&||false)?;
    let result = guard.as_mut().map_err(|e| fail(&*e))?.run(w, h, &input)?;
    USED.with(|v| v.set(true));
    LAST_ERROR.with(|v| *v.borrow_mut() = None);
    Ok(result)
}

/// Rasterize one eligible scene into a detached, immutable resident frame.
/// Geometry planning and material inputs are packed on CPU; scene coverage,
/// depth, lighting, supersample resolve, and this frame copy remain on GPU.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn raster_frame(
    w:u32,h:u32,samples:u32,triangles:&[Triangle],atlas_texel_count:usize,
    cpu_atlas_copies:&[CpuTextureAtlasCopy],occluders:&[crate::scene_lights::Occluder],
    transparent_occluders:&[crate::scene_lights::TransparentOccluder],image_casters:&[ImageCaster],
    background:&[[f32;4]],time:crate::document::Time,depth:u8,hdr:bool,
    atlas_copies:&[TextureAtlasCopy],gpu_background:Option<&crate::gpu_frame::GpuFrame>,screen_refraction:bool
)->Result<crate::gpu_frame::GpuFrame> {
    raster_frame_reflection(w,h,samples,triangles,atlas_texel_count,cpu_atlas_copies,occluders,
        transparent_occluders,image_casters,&[],background,time,depth,hdr,atlas_copies,gpu_background,screen_refraction,None,&[],&[])
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn raster_frame_reflection(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &[Triangle],
    atlas_texel_count: usize,
    cpu_atlas_copies: &[CpuTextureAtlasCopy],
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    image_casters: &[ImageCaster],
    reflection_geometry: &[crate::ray_scene::ReflectionTriangle],
    background: &[[f32; 4]],
    time: crate::document::Time,
    depth: u8,
    hdr: bool,
    atlas_copies: &[TextureAtlasCopy],
    gpu_background: Option<&crate::gpu_frame::GpuFrame>,
    screen_refraction: bool,
    requested_gpu_bins:Option<u32>,
    project_cameras:&[[[f32;4];6]],
    static_ranges:&[StaticFaceRange],
) -> Result<crate::gpu_frame::GpuFrame> {
    raster_frame_reflection_view(w,h,samples,TriangleView::Flat(triangles),atlas_texel_count,cpu_atlas_copies,occluders,
        transparent_occluders,image_casters,reflection_geometry,background,time,depth,hdr,atlas_copies,
        gpu_background,screen_refraction,requested_gpu_bins,project_cameras,static_ranges,None,None,None,&||false)
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn raster_frame_reflection_plan(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &RasterPlan,
    atlas_texel_count: usize,
    cpu_atlas_copies: &[CpuTextureAtlasCopy],
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    image_casters: &[ImageCaster],
    reflection_geometry: &[crate::ray_scene::ReflectionTriangle],
    background: &[[f32; 4]],
    time: crate::document::Time,
    depth: u8,
    hdr: bool,
    atlas_copies: &[TextureAtlasCopy],
    gpu_background: Option<&crate::gpu_frame::GpuFrame>,
    screen_refraction: bool,
    requested_gpu_bins:Option<u32>,
    project_cameras:&[[[f32;4];6]],
    static_ranges:&[StaticFaceRange],
) -> Result<crate::gpu_frame::GpuFrame> {
    raster_frame_reflection_view(w,h,samples,TriangleView::Plan(triangles),atlas_texel_count,cpu_atlas_copies,occluders,
        transparent_occluders,image_casters,reflection_geometry,background,time,depth,hdr,atlas_copies,
        gpu_background,screen_refraction,requested_gpu_bins,project_cameras,static_ranges,None,None,None,&||false)
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn raster_frame_reflection_plan_local(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &RasterPlan,
    atlas_texel_count: usize,
    cpu_atlas_copies: &[CpuTextureAtlasCopy],
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    image_casters: &[ImageCaster],
    reflection_geometry: &[crate::ray_scene::ReflectionTriangle],
    background: &[[f32; 4]],
    time: crate::document::Time,
    depth: u8,
    hdr: bool,
    atlas_copies: &[TextureAtlasCopy],
    gpu_background: Option<&crate::gpu_frame::GpuFrame>,
    screen_refraction: bool,
    requested_gpu_bins:Option<u32>,
    project_cameras:&[[[f32;4];6]],
    static_ranges:&[StaticFaceRange],
    local_plan:&crate::gpu_local_raster::Plan,
    staged_atlas:Option<&StagedAtlas>,
    region:Option<crate::region_render::RegionRect>,
    cancelled:&dyn Fn()->bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    raster_frame_reflection_view(w,h,samples,TriangleView::Plan(triangles),atlas_texel_count,cpu_atlas_copies,occluders,
        transparent_occluders,image_casters,reflection_geometry,background,time,depth,hdr,atlas_copies,
        gpu_background,screen_refraction,requested_gpu_bins,project_cameras,static_ranges,Some(local_plan),staged_atlas,region,cancelled)
}
// Resolve selected authored triangles against the actual sorted native
// secondary packet and certify the matching visible primary world face.
fn prepare_caustic_plan(prefix:&PackedSceneBytes,triangles:TriangleView<'_>,geometry:&[crate::ray_scene::ReflectionTriangle],
    transparent:&[crate::scene_lights::TransparentOccluder],config:&crate::caustic_scope::Config)->Result<crate::caustic_plan::Plan>{
    let _profile=crate::profile_capture::scope("3D caustics / actual native packet and receiver plan");
    let refusal=||fail("Selected native glass/rectangular receiver/light not uniquely certified");
    let caster:Vec<_>=geometry.iter().filter(|r|r.caustic_tag.is_some_and(|t|t[0]==1)).collect();
    let water=crate::caustic_scope::water();
    if crate::caustic_scope::water_active()&&water.is_none(){return Err(refusal());}
    let shell=if water.is_some(){if !caster.is_empty(){return Err(refusal());}0}else{caster.first().ok_or_else(refusal)?.dielectric_id};
    if water.is_none()&&(shell==0||caster.iter().any(|r|r.dielectric_id!=shell)){return Err(refusal());}
    let points=|p:&crate::scene_lights::Occluder|p.map(|p|p.map(|x|(x as f32).to_bits()));
    let same=|a:[[u32;3];3],b:[[u32;3];3]|a.iter().all(|p|b.contains(p))&&b.iter().all(|p|a.contains(p));
    if transparent.iter().any(|r|!caster.iter().any(|c|same(points(&r.triangle),points(&c.points)))&&!water.as_ref().is_some_and(|w|w.triangles.iter().any(|t|same(points(&r.triangle),points(&t.points))))){return Err(refusal());}
    let words:Vec<u32>=prefix.0.iter().copied().map(u32::from_le).collect();
    let section=words[words[3]as usize+3]as usize;if section==0{return Err(refusal());}
    let first=section+4;let end=first+words[section]as usize*40;
    let mut records=[0u32;2];let mut receiver_points=[[[0u32;3];3];2];
    for (i,face) in config.receiver_faces.into_iter().enumerate(){
        let mut selected=geometry.iter().filter(|r|r.caustic_tag==Some([2,face]));
        let r=selected.next().ok_or_else(refusal)?;if selected.next().is_some(){return Err(refusal());}
        if r.dielectric_id!=0{return Err(refusal());}
        let p=points(&r.points);receiver_points[i]=p;
        let mut matches=(first..end).step_by(40).filter(|&at|same(p,std::array::from_fn(|j|std::array::from_fn(|k|words[at+j*4+k]))));
        records[i]=matches.next().ok_or_else(refusal)?as u32;if matches.next().is_some(){return Err(refusal());}
    }
    // Actual light direction/intensity in native primary packets and
    // the exact selected world triangles; no clipped or coincident receiver.
    let slot=config.light_slot as usize;let mut light=None;let mut occurrences=[0u32;2];
    for t in triangles.iter(){
        let p=&t.packet;
        if p[23][0]as usize<=slot||p[24+slot*3][3]!=0.||p[25+slot*3][3]<=0.||p[71][3]>0.5{return Err(refusal());}
        let pair=(p[24+slot*3],p[25+slot*3]);if light.is_some_and(|l|l!=pair){return Err(refusal());}light=Some(pair);
        let q=std::array::from_fn(|j|std::array::from_fn(|k|p[3+j][k].to_bits()));
        for i in 0..2{if same(q,receiver_points[i]){
            if p[12][3]!=1.||p[69][3]>0.||p[70][0]>0.5||p[70][1]>0.5||p[68][3]>0.5||t.wire_edges!=0{return Err(refusal());}
            occurrences[i]+=1;
        }}
    }
    if occurrences!=[1,1]{return Err(refusal());}
    let (v,r)=light.ok_or_else(refusal)?;
    let sel=crate::caustic_plan::Selection{shell,receiver_records:records,grid:config.photon_grid,chart:config.chart_size};
    let light=crate::caustic_plan::Directional{slot:config.light_slot,toward_light:[v[0],v[1],v[2]],color:[r[0],r[1],r[2]],intensity:r[3]};
    if let Some(w)=water.as_ref(){
        let mut plan=crate::caustic_plan::Plan::from_water_packet(&words,sel,light,w).map_err(fail)?;
        if crate::caustic_scope::submerged_cube().is_some(){
            // All six actual native quad pairs form one certified cube;
            // retain offscreen opaque receivers as photon destinations too.
            // A visible triangle must match only one native packet record.
            let cs:Vec<_>=geometry.iter().filter(|r|r.caustic_tag.is_some_and(|t|t[0]==3)).collect();
            if cs.len()!=12{return Err(refusal());}
            let mut actual=[0u32;12];let mut world=[[[0u32;3];3];12];let mut distinct=std::collections::BTreeSet::new();
            for face in 0..12{
                let mut matching=cs.iter().filter(|r|r.caustic_tag==Some([3,face as u32]));
                let selected=matching.next().ok_or_else(refusal)?;
                if matching.next().is_some()||selected.dielectric_id!=0{return Err(refusal());}
                let p=points(&selected.points);world[face]=p;distinct.extend(p);
                let mut matching=(first..end).step_by(40).filter(|&at|same(p,std::array::from_fn(|j|std::array::from_fn(|k|words[at+j*4+k]))));
                actual[face]=matching.next().ok_or_else(refusal)? as u32;
                if matching.next().is_some(){return Err(refusal());}
            }
            if distinct.len()!=8{return Err(refusal());}
            let submerged:Vec<_>=distinct.iter().map(|p|p.map(|word|f64::from(f32::from_bits(word)))).collect();
            if !w.fully_submerged_points(&submerged){return Err(refusal());}
            let center:[f64;3]=std::array::from_fn(|k|distinct.iter().map(|p|f64::from(f32::from_bits(p[k]))).sum::<f64>()/8.);
            let mut pairs=vec![crate::receiver_chart_atlas::FacePair{records,outward:std::array::from_fn(|k|f64::from(plan.chart_normal_area[k]))}];
            for i in 0..6{
                let at=i*2;
                let corners:std::collections::BTreeSet<_>=world[at].into_iter().chain(world[at+1]).collect();
                if corners.len()!=4{return Err(refusal());}
                let outward=std::array::from_fn(|k|corners.iter().map(|p|f64::from(f32::from_bits(p[k]))).sum::<f64>()/4.-center[k]);
                pairs.push(crate::receiver_chart_atlas::FacePair{records:[actual[at],actual[at+1]],outward});
            }
            let mut occ=[0u32;12];
            for t in triangles.iter(){
                let p=&t.packet;let q=std::array::from_fn(|j|std::array::from_fn(|k|p[3+j][k].to_bits()));
                for i in 0..12{if same(q,world[i]){
                    if p[12][3]!=1.||p[69][3]>0.||p[70][0]>0.5||p[70][1]>0.5||p[68][3]>0.5||t.wire_edges!=0{return Err(refusal());}
                    occ[i]+=1;
                }}
            }
            if occ.iter().any(|&n|n>1)||occ.iter().all(|&n|n==0){return Err(refusal());}
            let mut atlas=crate::receiver_chart_atlas::Atlas::from_native_packet(&words,&pairs,config.chart_size).map_err(fail)?;
            if crate::caustic_scope::camera_water(){atlas.adaptive_bandwidth(f64::from(plan.light_area[3]),config.photon_grid).map_err(fail)?;}
            plan.add_receiver_atlas(&atlas).map_err(fail)?;
            if crate::caustic_scope::camera_water(){
                let max_height=w.triangles.iter().flat_map(|t|t.points).map(|p|p.iter().zip(w.up).map(|(a,b)|a*b).sum::<f64>()).fold(f64::NEG_INFINITY,f64::max);
                // Initial camera-side path models air above one open interface.
                // Refuse underwater cameras or grazing below-wave poses.
                if triangles.iter().any(|t|{let camera=t.packet[7];camera[..3].iter().zip(w.up).map(|(a,b)|f64::from(*a)*b).sum::<f64>()<=max_height+0.1}){return Err(refusal());}
                let mut visible_water=0usize;
                for t in triangles.iter(){
                    let p=&t.packet;
                    if p[69][3]==0.{continue;}
                    if p[69][3]!=1.||p[71][1]!=0.||p[12][3]!=1.||p[18][3]!=0.||p[60][3]!=0.||p[70][0]>0.5||p[70][1]>0.5||p[68][3]>0.5||t.wire_edges!=0{return Err(refusal());}
                    let q=std::array::from_fn(|j|std::array::from_fn(|k|p[3+j][k].to_bits()));
                    let mut hits=w.triangles.iter().filter(|x|same(q,points(&x.points)));
                    let hit=hits.next().ok_or_else(refusal)?;if hits.next().is_some(){return Err(refusal());}
                    let wp=points(&hit.points);
                    for (i,seq) in [6usize,13,14].into_iter().enumerate(){
                        let j=wp.iter().position(|r|*r==q[i]).ok_or_else(refusal)?;
                        if (0..3).any(|k|(f64::from(p[seq][k])-hit.normals[j][k]).abs()>1e-5){return Err(refusal());}
                    }
                    visible_water+=1;
                }
                if visible_water==0{return Err(refusal());}
                plan.camera_water=true;
            }

        }
        Ok(plan)
    }else{crate::caustic_plan::Plan::from_native_packet(&words,sel,light).map_err(fail)}
}
#[allow(clippy::too_many_arguments)]
fn raster_frame_reflection_view(
    w: u32,
    h: u32,
    samples: u32,
    triangles: TriangleView<'_>,
    atlas_texel_count: usize,
    cpu_atlas_copies: &[CpuTextureAtlasCopy],
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    image_casters: &[ImageCaster],
    reflection_geometry: &[crate::ray_scene::ReflectionTriangle],
    background: &[[f32; 4]],
    time: crate::document::Time,
    depth: u8,
    hdr: bool,
    atlas_copies: &[TextureAtlasCopy],
    gpu_background: Option<&crate::gpu_frame::GpuFrame>,
    screen_refraction: bool,
    requested_gpu_bins:Option<u32>,
    project_cameras:&[[[f32;4];6]],
    static_ranges:&[StaticFaceRange],
    local_plan:Option<&crate::gpu_local_raster::Plan>,
    staged_atlas:Option<&StagedAtlas>,
    region:Option<crate::region_render::RegionRect>,
    cancelled:&dyn Fn()->bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    if let Some(rect)=region{rect.check(w,h)?;if matches!(triangles,TriangleView::Plan(p) if p.wavefront_diffuse_gi||p.wavefront_banded_residency||p.depth_dof_preview.is_some()){
        return Err(crate::region_render::unsupported("Active wavefront, banded filtering or depth of field is not region-qualified"));}}
    if let Some(plan)=local_plan.filter(|p|!p.is_empty()){
        validate_local_projected_ranges(triangles,static_ranges,plan)?;
    }
    // Actual packet admission, not feature marker: a dormant or disconnected
    // socket must not migrate a legacy scene to different shader codegen.
    // A reflected off-camera optical material independently selects it too.
    let optical_maps=has_optical_payload(triangles,reflection_geometry);
    let residual_bump=has_residual_bump_payload(triangles,reflection_geometry);
    // Second, actual payload gate: a future provider path must not accidentally
    // broaden staged background transmission through an incomplete early
    // material check. Leave the native feature bit and all shader math intact.
    if staged_atlas.is_some()&&gpu_background.is_some()&&screen_refraction
        &&(triangles.iter().any(|t|t.packet[69][3]>0.)||reflection_geometry.iter().any(|t|t.dielectric_id!=0)){
        return Err(crate::error("GPU_UNSUPPORTED","scene3d","Two-page exact atlas does not admit active background transmission"));
    }
    let batch_group_limit=if region.is_some()||matches!(triangles,TriangleView::Plan(p) if p.bounded_scene_dispatch) {
        // Quality-scaled upper bound, conservative direct/secondary costs.
        // The estimate never modifies packet values or sample budgets.
        let max_paths=triangles.iter().map(|t|{
            let p=&t.packet;
            (p[55][3] as u32).saturating_mul((p[56][3] as u32).max(1))
                .saturating_add(p[23][3] as u32).saturating_add(p[23][2] as u32)
                .saturating_add(p[53][3] as u32)
                .saturating_add((p[23][0] as u32).saturating_mul(16))
                .saturating_add(1)
        }).max().unwrap_or(1);
        let responsive_optical=crate::scene_render_settings::preview_detail_active()
            &&triangles.iter().all(|t|t.packet[55][3]==0.)
            &&(region.is_some()||crate::gpu_context::shared().is_ok_and(|g|g.interactive_optical_batch_active()));
        // Legacy non-GI optical Preview submitted the entire native frame.
        // Limit it instead to at most 2,048 workgroups per submission;
        // the measured planner starts at 480, adapts only after completion.
        // Keep the existing stricter GI-derived ceiling for actual GI.
        Some(if responsive_optical {2048}else{crate::gpu_scene_batch::quality_ceiling(samples,max_paths)})
    }else{None};
    if triangles.iter().any(|t|{let id=t.packet[71][3];id>0.5&&(id.fract()!=0.||id as usize>project_cameras.len())}){return Err(fail("invalid native layer camera table index"));}
    let wavefront_banded_residency=matches!(triangles,TriangleView::Plan(p) if p.wavefront_banded_residency);
    let wavefront_stride=if matches!(triangles,TriangleView::Plan(p) if p.wavefront_diffuse_gi) && batch_group_limit.is_some(){
        let unsafe_scope=triangles.iter().any(|t|{
            let p=&t.packet;
            p[12][3]!=1.0 || p[70][0]>0.5 || p[70][1]>0.5 || p[69][3]>0.0 ||
            t.wire_edges!=0 || p[23][3]>0.0 || p[56][3]>1.0
        });
        let max_paths=triangles.iter().map(|t|t.packet[55][3]as u32).max().unwrap_or(0);
        if unsafe_scope||max_paths==0||max_paths>128{
            crate::profile_capture::count("3D wavefront unsupported group stock fallback",1);None
        }else{Some(max_paths)}
    }else{None};
    let depth_dof_preview=match triangles{TriangleView::Plan(p)=>p.depth_dof_preview,_=>None};
    // Apply only to ordinary native groups without special depth semantics.
    // The contact compute pass requires actual group output alpha and guide
    // coverage exactly one at each sampled pixel; this excludes partial
    // image/mesh coverage without discarding otherwise opaque contacts.
    // Holdouts, receivers, transmission and baked wire ink still invalidate
    // the whole guide. No cross compositor stages, 2D effects or volumes.
    let layout_contact=match triangles{TriangleView::Plan(p)=>p.layout_contact,_=>None}
      .filter(|_|depth_dof_preview.is_none()&&region.is_none()&&!wavefront_banded_residency&&wavefront_stride.is_none()&&staged_atlas.is_none()
          &&triangles.iter().all(|t|{let p=&t.packet;p[70][1]<=0.5&&p[69][3]<=0.&&t.wire_edges==0}));
    if matches!(triangles,TriangleView::Plan(p) if p.layout_contact.is_some())&&layout_contact.is_none(){
        crate::profile_capture::count("Layout contact AO unsupported group skipped",1);
    }
    if let Some(params)=depth_dof_preview{
        if !params.valid(w,h){return Err(crate::gpu_depth_dof::unsupported("Hardware Depth Blur has invalid projection or overscan"));}
        if wavefront_stride.is_some()||wavefront_banded_residency {return Err(crate::gpu_depth_dof::unsupported("Hardware Depth Blur cannot share active wavefront/banded GI capture; no scheduling settings were changed"));}
        if !transparent_occluders.is_empty()||!image_casters.is_empty()
            ||triangles.iter().any(|t|{let p=&t.packet;p[12][3]!=1.0||p[70][0]>0.5||p[70][1]>0.5||p[69][3]>0.0||t.wire_edges!=0}){
            return Err(crate::gpu_depth_dof::unsupported("Hardware Depth Blur requires opaque visible geometry; transparent/image shadow casters, catchers, holdouts, transmission and wireframe are unsupported. No lighting settings were changed."));
        }
    }
    let wide_atlas=atlas_texel_count>MAX_EXACT_ATLAS_TEXELS;
    // The ordinary bounded Region pipeline uses the exact same wide F32
    // integer texel/mip rewrite. Region original-coordinate/halo/output
    // constraints remain independently validated by the existing guards.
    if wide_atlas && (!crate::gpu_atlas_address::requested()||wavefront_stride.is_some()||wavefront_banded_residency){
        return Err(fail("exact wide atlas requires enabled native addressing and ordinary bounded/unbounded raster path; wavefront/ring not qualified, no settings changed"));
    }
    let (mut prefix, suffix, packed_atlas_offset, packed_atlas_count,ordered_capacity) = pack_scene_sections_view_addressing(
        w,
        h,
        samples,
        triangles,
        atlas_texel_count,
        occluders,
        transparent_occluders,
        image_casters,
        reflection_geometry,
        background,
        requested_gpu_bins,static_ranges,wide_atlas,
    )?;
    let caustic_plan=if let Some(config)=crate::caustic_scope::config(){
        if optical_maps||residual_bump||wavefront_stride.is_some()||wavefront_banded_residency||depth_dof_preview.is_some()
            ||local_plan.is_some_and(|p|!p.is_empty())||!image_casters.is_empty()||wide_atlas||staged_atlas.is_some()||region.is_some(){
            return Err(fail("Caustic prototype excludes optical maps, residual Bump, wavefront, depth blur, local packets, image casters, wide/staged atlas or Region until qualified"));
        }
        Some(prepare_caustic_plan(&prefix,triangles,reflection_geometry,transparent_occluders,&config)?)
    }else{None};
    // The fog path uses the already authored native reciprocal depth/coverage
    // guide; unlike DOF it never filters or crops the scene output.
    let fog_depth_capture=matches!(triangles,TriangleView::Plan(p) if p.fog_depth_capture)
        &&region.is_none()&&wavefront_stride.is_none()&&!wavefront_banded_residency&&depth_dof_preview.is_none()
        // Partial-alpha image/mesh samples are independently excluded using
        // raw native output alpha and guide coverage in the validation pass.
        // Keep whole-group refusal for special/noncoherent depth semantics.
        &&triangles.iter().all(|t|t.packet[70][1]<=0.5&&t.packet[69][3]==0.&&t.wire_edges==0);
    if depth_dof_preview.is_some()||layout_contact.is_some()||fog_depth_capture{prefix.or_word(4,32768);}
    if let Some(frame) = gpu_background {
        if frame.width() != w || frame.height() != h || frame.depth() != depth || frame.hdr() != hdr
        {
            return Err(fail("scene background frame extent or precision mismatch"));
        }
        prefix.or_word(7,0x8000_0000);
    }
    if gpu_background.is_some() && screen_refraction {
        prefix.or_word(7,0x4000_0000);
    }
    let ordered_bounds=ordered_capacity.map(|cap|{
        crate::profile_capture::count("3D diagnostic GPU bin refs per tile",cap as u64);
        triangles.iter().map(|t|t.bounds.map(|v|v as u32)).collect::<Vec<_>>()
    });
    let mut guard=scene_gpu_admission(staged_atlas.is_some(),cancelled)?;
    let expected_offset = u32::from_le_bytes(prefix[20..24].try_into().unwrap()) as usize;
    if expected_offset != packed_atlas_offset || packed_atlas_count != atlas_texel_count {
        return Err(fail("scene sparse pack metadata mismatch"));
    }
    let resource=guard.as_mut().map_err(|e|fail(&*e))?;
    let result = resource.run_frame(SceneRenderRequest {
            size: [w, h],
            region,
            time,
            depth,
            hdr,
            gpu_background,
            prefix: &prefix,
            suffix: &suffix,
            atlas_texel_count,
            cpu_atlas_copies,
            atlas_copies, staged_atlas,
            ordered_bounds:ordered_bounds.as_deref(),ordered_capacity:ordered_capacity.unwrap_or(0),
            gpu_project_count:triangles.iter().filter(|t|t.packet[71][3]>0.5).count(),project_cameras,static_ranges,local_plan,batch_group_limit,wavefront_stride,wavefront_banded_residency,optical_maps,residual_bump,caustic_plan,depth_dof_preview,layout_contact,fog_depth_capture,cancelled,
        });
    if staged_atlas.is_some(){resource.buffers=None;resource.resident_atlas=None;resource.ordered_bin_buffers=None;resource.project_camera_buffer=None;resource.local_packet_producer=None;}
    let result=result?;
    if crate::caustic_scope::active(){crate::caustic_scope::note_dispatched();}
    USED.with(|v| v.set(true));
    LAST_ERROR.with(|v| *v.borrow_mut() = None);
    Ok(result)
}
pub fn purge() {
    crate::scene3d::invalidate_world_geometry_cache();
    // A purge racing a dispatch invalidates the next dispatch even if try_lock fails.
    CACHE_EPOCH.fetch_add(1, Ordering::SeqCst);
    if let Some(cache)=SHARED_EXACT_BVHS.get(){if let Ok(mut cache)=cache.try_lock(){cache.clear();}}
    if let Some(cache)=SHARED_OPAQUE_PACKETS.get(){if let Ok(mut cache)=cache.try_lock(){cache.clear();}}
    crate::scene_stage_cache::purge();
    if let Some(gpu) = GPU.get() {
        if let Ok(mut guard) = gpu.try_lock() {
            if let Ok(gpu) = guard.as_mut() {
                gpu.buffers = None;
                gpu.caustic_resident=None;
                gpu.resident_atlas = None;
                gpu.ordered_bin_buffers=None;
                gpu.project_camera_buffer=None;
                gpu.local_packet_producer=None;
            }
        }
    }
}
#[cfg(any(test,afs_scene_stage_diagnostic))]
#[cfg_attr(test,test)]
pub(crate) fn exact_world_bvh_survives_worker_replacement_without_old_material_records(){
    #[derive(Clone,Debug,PartialEq)]
    struct CrossWorkerFixture{p:crate::scene_lights::Occluder,tag:u32}
    fn points(r:&CrossWorkerFixture)->&crate::scene_lights::Occluder{&r.p}
    let records=|tag:u32|(0..192).map(|i|{
        let x=f64::from(i%17)*3.;let y=f64::from(i/17)*4.;let z=f64::from(i%5);
        CrossWorkerFixture{p:[[x,y,z],[x+1.,y,z],[x,y+1.,z]],tag:tag+i}
    }).collect::<Vec<_>>();
    let first=records(1);let warm=records(1000);
    let tree=std::thread::spawn(move||{
        let mut ordinary=first.clone();
        let c=crate::profile_capture::begin();let (legacy,_)=cached_geometry_bvh_mode(&mut ordinary,points,false);
        assert!(!c.finish_report().counters.iter().any(|c|c.label.starts_with("3D cross-worker exact BVH")));
        let mut f=first;
        let (seed,refitted)=crate::scene_stage_cache::with_shared_bvh(true,||cached_geometry_bvh_mode(&mut f,points,false));assert!(!refitted);
        assert_eq!(legacy,seed);assert_eq!(ordinary,f);seed
    }).join().unwrap();
    let (tree2,ordered,hit)=std::thread::spawn(move||{
        let mut f=warm;let cap=crate::profile_capture::begin();let (tree,refitted)=crate::scene_stage_cache::with_shared_bvh(true,||cached_geometry_bvh_mode(&mut f,points,true));assert!(!refitted);
        let r=cap.finish_report();let hit=r.counters.iter().any(|c|c.label=="3D cross-worker exact BVH cache hit"&&c.sum==1);(tree,f,hit)
    }).join().unwrap();
    let default_records=records(1000);
    let (default_tree,default_ordered,default_shared)=std::thread::spawn(move||{
        let mut f=default_records;let cap=crate::profile_capture::begin();
        let (tree,_)=cached_geometry_bvh_mode(&mut f,points,false);
        let r=cap.finish_report();(tree,f,r.counters.iter().any(|c|c.label.starts_with("3D cross-worker exact BVH")))
    }).join().unwrap();
    assert!(!default_shared);assert_eq!(default_tree,tree2);assert_eq!(default_ordered,ordered);
    let mut direct=records(1000);let reference=pack_geometry_bvh(&mut direct,points);
    assert!(hit);assert_eq!(tree,tree2);assert_eq!(tree2,reference);assert_eq!(ordered,direct);
    // A changed transform/geometry invalidates exact positions, and
    // fresh secondary material tags always follow the newly sorted faces.
    let mut changed=records(2000);changed[5].p[0][0]+=0.25;
    let mut direct=changed.clone();let reference=pack_geometry_bvh(&mut direct,points);
    let (next,ordered,hit)=std::thread::spawn(move||{let mut f=changed;let cap=crate::profile_capture::begin();let (tree,_)=crate::scene_stage_cache::with_shared_bvh(true,||cached_geometry_bvh_mode(&mut f,points,false));let r=cap.finish_report();(tree,f,r.counters.iter().any(|c|c.label=="3D cross-worker exact BVH cache hit"&&c.sum>0))}).join().unwrap();
    assert!(!hit);assert_eq!(next,reference);assert_eq!(ordered,direct);
}

#[cfg(test)]
mod tests {
    use super::*;



    #[test]
    fn interactive_shared_opaque_caster_packet_exact_cross_worker_and_ordinary_isolated(){
        let points:Vec<_>=(0..192).map(|i|{
            let x=10000.+i as f64*3.;[[x,0.,0.],[x+1.,0.,0.],[x,1.,0.]]
        }).collect();
        let seed_points=points.clone();
        let seed=std::thread::spawn(move||crate::scene_stage_cache::with_shared_bvh(true,||opaque_caster_packet(&seed_points,true,None,false))).join().unwrap();
        assert!(!seed.refitted);
        let warm_points=points.clone();
        let warm=std::thread::spawn(move||crate::scene_stage_cache::with_shared_bvh(true,||opaque_caster_probe(&warm_points,true,false).unwrap())).join().unwrap();
        assert!(Arc::ptr_eq(&seed,&warm));
        let cold_points=points.clone();
        let cold=std::thread::spawn(move||{
            assert!(opaque_caster_probe(&cold_points,true,false).is_none());
            opaque_caster_packet(&cold_points,true,None,false)
        }).join().unwrap();
        assert_eq!(cold.records,warm.records);assert_eq!(cold.tree,warm.tree);
        let mut changed=points;changed[3][1][2]=-0.;
        std::thread::spawn(move||crate::scene_stage_cache::with_shared_bvh(true,||{
            assert!(opaque_caster_probe(&changed,true,false).is_none());
        })).join().unwrap();
    }

    #[test]
    fn packed_scene_bytes_borrow_exact_little_endian_words_and_update_flags() {
        let words=vec![0x01020304,0,0xffffffff,0x12345678];
        #[cfg(target_endian="little")]
        let original_ptr=words.as_ptr().cast::<u8>();
        let mut packed=PackedSceneBytes::from_words(words.clone());
        assert_eq!(&*packed,&words_to_le_bytes(&words));
        packed.or_word(1,0x80000003);
        assert_eq!(&packed[4..8],&[3,0,0,128]);
        assert_eq!(&packed[0..4],&[4,3,2,1]);
        #[cfg(target_endian="little")]
        {
            let owned=words;
            let ptr=owned.as_ptr().cast::<u8>();
            let exact=PackedSceneBytes::from_words(owned);
            assert_eq!(exact.as_ptr(),ptr,"no detached byte allocation");
            assert_eq!(ptr,original_ptr);
        }
    }

    #[test]
    fn qualified_world_packets_reuse_exact_records_and_recheck_smaller_atlas(){
        let occluders:Vec<_>=(0..128).map(|i|{
            let x=i as f64;[[x,0.,0.],[x+0.5,1.,0.],[x,1.,1.]]
        }).collect();
        let mat=crate::ray_scene::ReflectionMaterial::from_surface(None,false);
        let rays:Vec<_>=occluders.iter().map(|&points|{
            let mut r=crate::ray_scene::ReflectionTriangle::new(points,mat);
            r.texture_info=[0.,2.,2.,1.];r
        }).collect();
        let t=Triangle {wire_edges:0,packet:[[0.;4];72],bounds:[0,0,1,1]};
        let draw=|atlas|pack_scene_sections_mode(1,1,1,&[t.clone()],atlas,&occluders,&[],&[],&rays,&[],None,&[]);
        let a=draw(4).unwrap();
        let capture=crate::profile_capture::begin();let b=draw(4).unwrap();
        let proof=capture.finish_report();
        assert!(a.0==b.0&&a.1==b.1);
        assert!(proof.counters.iter().any(|c|c.label=="3D secondary ray records skip prior exact validation"&&c.sum==128));
        assert!(proof.counters.iter().any(|c|c.label=="3D opaque caster packed records reused"&&c.sum==128));
        assert!(draw(3).is_err(),"smaller actual ray atlas always revalidates");
        let mut moved=occluders.clone();moved[0][0][1]=-0.;
        assert!(opaque_caster_probe(&moved,false,false).is_none(),"exact bit-change invalidates caster packet");
    }
    #[test]
    fn packed_static_blocks_preserve_global_first_use_and_exact_atlas_admission(){
        let triangles:Vec<_>=(0..7).map(|i|{
            let mut t=Triangle {wire_edges:0,packet:[[0.;4];72],bounds:[0;4]};
            t.packet[8]=[(i%3)as f32,0.25,0.5,1.];
            t.packet[24]=[0.,(i%2)as f32,1.,0.];
            if (1..3).contains(&i)||(4..6).contains(&i){t.packet[71][3]=1.;}
            t
        }).collect();
        let ranges=[StaticFaceRange{start:1,count:2,token:u64::MAX-40},StaticFaceRange{start:4,count:2,token:u64::MAX-41}];
        let expected=pack_scene_sections_mode(32,16,1,&triangles,0,&[],&[],&[],&[],&[],Some(0),&[]).unwrap();
        for _ in 0..2{
            let cached=pack_scene_sections_mode(32,16,1,&triangles,0,&[],&[],&[],&[],&[],Some(0),&ranges).unwrap();
            assert!(cached.0==expected.0&&cached.1==expected.1,"exact global shared packet across static ranges");
        }
        let mut mapped=triangles[1].clone();mapped.packet[18]=[0.,2.,2.,1.];
        let range=[StaticFaceRange{start:0,count:1,token:u64::MAX-42}];
        assert!(pack_scene_sections_mode(16,16,1,&[mapped.clone()],4,&[],&[],&[],&[],&[],Some(0),&range).is_ok());
        assert!(pack_scene_sections_mode(16,16,1,&[mapped],3,&[],&[],&[],&[],&[],Some(0),&range).is_err(),"smaller atlas must revalidate actual ranges");
    }
    #[test]
    fn compact_raster_plan_mixed_static_dynamic_packets_match_flat_reference_bitwise(){
        let triangles:Vec<_>=(0..9).map(|i|{
            let mut t=Triangle {wire_edges:0,packet:[[0.;4];72],bounds:[0,0,16,16]};
            // Reuse and change first-use material/light IDs across source
            // boundaries, interleave real CPU bounds and projected blocks,
            // preserve signed-zero and distinct world/source attributes.
            t.packet[8]=[(i%3)as f32,0.1,0.2,1.];
            t.packet[24]=[(i%2)as f32,0.3,0.4,0.];
            t.packet[3]=[i as f32,-0.0,1.,0.];
            if (1..4).contains(&i)||(6..8).contains(&i){t.packet[71][3]=1.;t.bounds=[0;4];}
            t
        }).collect();
        let a=std::rc::Rc::new(triangles[1..4].to_vec());
        let b=std::rc::Rc::new(triangles[6..8].to_vec());
        let ranges=[StaticFaceRange{start:1,count:3,token:u64::MAX-93},
            StaticFaceRange{start:6,count:2,token:u64::MAX-94}];
        let make_plan=|source:&[Triangle]|{
            let mut p=RasterPlan::default();
            p.push(source[0].clone());p.append_shared(a.clone());
            p.push(source[4].clone());p.push(source[5].clone());
            p.append_shared(b.clone());p.push(source[8].clone());p
        };
        let plan=make_plan(&triangles);
        assert_eq!(plan.len(),9);
        let refs:Vec<_>=plan.iter().collect();
        assert!(std::ptr::eq(refs[1],&a[0])&&std::ptr::eq(refs[7],&b[1]));
        assert_eq!(refs[1].packet[3][1].to_bits(),(-0.0f32).to_bits());
        for _ in 0..2{
            let reference=pack_scene_sections_mode(32,16,1,&triangles,0,&[],&[],&[],&[],&[],Some(0),&[]).unwrap();
            let actual=pack_scene_sections_view_mode(32,16,1,TriangleView::Plan(&plan),0,&[],&[],&[],&[],&[],Some(0),&ranges).unwrap();
            assert!(actual.0==reference.0&&actual.1==reference.1,"complete exact packets");
            assert_eq!((actual.2,actual.3,actual.4),(reference.2,reference.3,reference.4));
        }
        // Dynamic material first-use order changes; neither static block
        // changed, but absolute shared record pointers need relocation again.
        let mut changed=triangles.clone();changed[0].packet[8]=[0.4,0.5,0.6,1.];
        changed[4].packet[24]=[0.7,0.8,0.9,0.];
        let edited=make_plan(&changed);
        let reference=pack_scene_sections_mode(32,16,1,&changed,0,&[],&[],&[],&[],&[],Some(0),&[]).unwrap();
        let actual=pack_scene_sections_view_mode(32,16,1,TriangleView::Plan(&edited),0,&[],&[],&[],&[],&[],Some(0),&ranges).unwrap();
        assert!(actual.0==reference.0&&actual.1==reference.1);
        assert!(TriangleView::Plan(&edited).span(2,6).is_none(),"spans cannot misrepresent discontiguous pieces");
    }
    #[test]
    fn resident_static_raster_spans_require_exact_layout_and_tables() {
        let start=8usize;let n=4usize;let geometry_start=start*4+16;
        let geometry_end=geometry_start+n*TRIANGLE_WORDS*4;
        let end=geometry_end+(40+140)*4;
        let mut prefix=vec![0u8;end];
        for (at,value) in [(start*4,n as u32),(start*4+4,1),(start*4+8,1)]{
            prefix[at..at+4].copy_from_slice(&value.to_le_bytes());
        }
        let ranges=[StaticFaceRange{start:0,count:2,token:11},StaticFaceRange{start:3,count:1,token:22}];
        let key=ResidentRasterSource::qualified(&prefix,[240,135],start,end,&ranges,3).unwrap();
        let gap=key.upload_gaps();
        assert_eq!(gap,vec![32..geometry_start,
            geometry_start+2*TRIANGLE_WORDS*4..geometry_start+3*TRIANGLE_WORDS*4,geometry_end..end]);
        assert!(ResidentRasterSource::qualified(&prefix,[240,135],start,end,&ranges,2).is_none());
        let changed=[ranges[0],StaticFaceRange{token:23,..ranges[1]}];
        assert!(key!=ResidentRasterSource::qualified(&prefix,[240,135],start,end,&changed,3).unwrap());
        assert!(key!=ResidentRasterSource::qualified(&prefix,[480,270],start,end,&ranges,3).unwrap());
        prefix[geometry_end]=1;
        assert!(key!=ResidentRasterSource::qualified(&prefix,[240,135],start,end,&ranges,3).unwrap());
        let invalid=[StaticFaceRange{start:3,count:2,token:9}];
        assert!(ResidentRasterSource::qualified(&prefix,[240,135],start,end,&invalid,3).is_none());
    }
    #[test]
    #[ignore = "requires native GPU; mixed projected and CPU raster spans with camera and source changes"]
    fn native_resident_static_raster_spans_match_forced_cold_with_dynamic_cpu_gap(){
        // A real projected world triangle, plus a CPU-prepared translucent
        // triangle. A bounded inert ray world admits the existing stable
        // world-region path; its data is outside the visible scene.
        let mut projected=Triangle {wire_edges:0,packet:[[0.;4];72],bounds:[0;4]};
        projected.packet[3]=[-50.,-50.,-100.,0.];
        projected.packet[4]=[50.,-50.,-100.,0.];
        projected.packet[5]=[0.,50.,-100.,0.];
        projected.packet[12]=[0.9,0.1,0.1,1.];
        projected.packet[71][3]=1.;
        let mut dynamic=Triangle {wire_edges:0,packet:[[0.;4];72],bounds:[4,4,40,40]};
        dynamic.packet[0]=[4.,4.,0.02,0.];
        dynamic.packet[1]=[40.,4.,0.02,0.];
        dynamic.packet[2]=[4.,40.,0.02,0.];
        dynamic.packet[12]=[0.1,0.8,0.2,0.5];
        let casters:Vec<_>=(0..4096).map(|i|{
            let x=10000.+f64::from(i);
            [[x,0.,-100.],[x+0.5,1.,-100.],[x,1.,-101.]]
        }).collect();
        let material=crate::ray_scene::ReflectionMaterial::from_surface(None,false);
        let rays:Vec<_>=casters.iter().map(|&points|crate::ray_scene::ReflectionTriangle::new(points,material)).collect();
        let draw=|projected:&Triangle,dynamic:&Triangle,camera_x:f32,token:u64,width:u32,reverse:bool|{
            let cameras=[[[1.,0.,0.,0.],[0.,1.,0.,0.],[0.,0.,1.,0.],
                [width as f32,64.,64.,1.],[0.;4],[camera_x,0.,0.,0.]]];
            let mut triangles=RasterPlan::default();
            if reverse{triangles.push(dynamic.clone());}
            triangles.append_shared(std::rc::Rc::new(vec![projected.clone()]));
            if !reverse{triangles.push(dynamic.clone());}
            let static_ranges=[StaticFaceRange{start:if reverse{1}else{0},count:1,token}];
            raster_frame_reflection_plan(width,64,1,&triangles,0,&[],&casters,&[],&[],&rays,&[],
                crate::document::Time::new(0,1).unwrap(),32,true,&[],None,false,Some(0),&cameras,&static_ranges)
                .unwrap().readback_image().unwrap().pixels
        };
        let count=|report:&crate::profile_capture::CaptureReport,label:&str|report.counters.iter()
            .find(|c|c.label==label).map_or(0,|c|c.sum);
        purge();
        let before=draw(&projected,&dynamic,0.,u64::MAX-81,64,false);
        dynamic.packet[12]=[0.15,0.25,0.9,0.5];
        let capture=crate::profile_capture::begin();
        let warm=draw(&projected,&dynamic,18.,u64::MAX-81,64,false);
        let report=capture.finish_report();
        assert_eq!(count(&report,"3D resident static raster bytes upload avoided"),(TRIANGLE_WORDS*4)as u64);
        assert_ne!(before,warm,"camera motion plus translucent CPU gap must alter pixels");
        purge();
        let cold=draw(&projected,&dynamic,18.,u64::MAX-81,64,false);
        assert_eq!(warm,cold,"reuse must match actual cold render including alpha");
        projected.packet[12]=[0.1,0.2,0.9,1.];
        let capture=crate::profile_capture::begin();
        let changed=draw(&projected,&dynamic,18.,u64::MAX-82,64,false);
        let report=capture.finish_report();
        assert_eq!(count(&report,"3D resident static raster source miss"),1);
        assert_eq!(count(&report,"3D resident static raster bytes upload avoided"),0);
        assert_ne!(changed,cold,"new source token must update old GPU bytes");
        // The dynamic CPU layer changes shared material ordering/content.
        // Its direct record is always uploaded, but the entire static range
        // must also miss because its absolute table pointers may change.
        dynamic.packet[8]=[0.125,0.25,0.5,1.];
        let capture=crate::profile_capture::begin();
        let dynamic_material=draw(&projected,&dynamic,18.,u64::MAX-82,64,false);
        let report=capture.finish_report();
        assert_eq!(count(&report,"3D resident static raster source miss"),1);
        purge();
        assert_eq!(dynamic_material,draw(&projected,&dynamic,18.,u64::MAX-82,64,false));
        let capture=crate::profile_capture::begin();
        let reordered=draw(&projected,&dynamic,18.,u64::MAX-82,64,true);
        let report=capture.finish_report();
        assert_eq!(count(&report,"3D resident static raster source miss"),1);
        purge();
        assert_eq!(reordered,draw(&projected,&dynamic,18.,u64::MAX-82,64,true));
        let capture=crate::profile_capture::begin();
        let resized=draw(&projected,&dynamic,18.,u64::MAX-82,80,true);
        let report=capture.finish_report();
        assert_eq!(count(&report,"3D resident static raster source miss"),1);
        purge();
        assert_eq!(resized,draw(&projected,&dynamic,18.,u64::MAX-82,80,true));
    }
    #[test]
    fn resident_ray_identity_ignores_only_relocated_tree_pointer(){
        let mut ray=words_to_le_bytes(&[1,100,0,0,11,12,13,14]);
        let old=ResidentWorld{raster_capacity:1024,ray:ray.clone(),suffix:vec![3;16],ray_tree_relative:20,raster_source:None};
        ray[4..8].copy_from_slice(&200u32.to_le_bytes());
        assert!(ray_region_matches(&old,1024,&ray,20));
        assert!(!ray_region_matches(&old,2048,&ray,20));
        assert!(!ray_region_matches(&old,1024,&ray,21));
        ray[20]^=1;
        assert!(!ray_region_matches(&old,1024,&ray,20));
        assert!(!ray_region_matches(&old,1024,&ray[..16],20));
    }
    #[test]
    fn spot_table_offsets_survive_both_bin_layouts_and_slot_seven() {
        let mut plan = RasterPlan::default();
        let mut t = Triangle { wire_edges:0, packet: [[0.;4];72], bounds: [0,0,16,16] };
        t.packet[23][0] = 8.;
        t.packet[45][3] = 2.;
        plan.push(t);
        let pack = |p: &RasterPlan, cap| pack_scene_sections_view_mode(
            16,16,1,TriangleView::Plan(p),0,&[],&[],&[],&[],&[],cap,&[]);
        let word = |b: &[u8], i:usize| u32::from_le_bytes(b[i*4..i*4+4].try_into().unwrap());
        let mut cones = [[0.;8];8];
        cones[7] = [0.,0.,-1.,0.5,0.75,0.,0.,0.];
        plan.cones = Some(cones);
        for (cap,start) in [(None,11usize),(Some(0),8)] {
            let bytes = pack(&plan,cap).unwrap().0;
            assert_eq!(word(&bytes,3) as usize,start+64);
            assert_eq!(word(&bytes,4)&4096,0);
            assert_eq!(word(&bytes,start+64),1);
            assert_eq!(f32::from_bits(word(&bytes,start+58)),-1.);
            assert_eq!(f32::from_bits(word(&bytes,start+60)),0.75);
            if cap.is_none() { assert_eq!(word(&bytes,9),11); }
        }
        // Optional table precedes the old fixed cone suffix, so both
        // old Spot and Area addressing remain unchanged at every slot.
        let mut doors=[[0.;16];8];doors[7]=[1.,0.,0.,3.,0.,1.,0.,0.,0.25,0.5,0.75,1.,0.1,0.2,0.3,0.4];
        plan.barn_doors=Some(doors);plan.cones.as_mut().unwrap()[7][5]=1.;
        for (cap,start) in [(None,11usize),(Some(0),8)]{
            let bytes=pack(&plan,cap).unwrap().0;
            assert_eq!(word(&bytes,3)as usize,start+128+64);
            assert_ne!(word(&bytes,4)&4096,0);
            assert_eq!(f32::from_bits(word(&bytes,start+7*16+3)),3.);
            assert_eq!(f32::from_bits(word(&bytes,start+7*16+9)),0.5);
            assert_eq!(f32::from_bits(word(&bytes,start+128+7*8+5)),1.);
            assert_eq!(word(&bytes,start+192),1);
        }
        plan.barn_doors.as_mut().unwrap()[7][0]=f32::NAN;
        assert!(pack(&plan,None).is_err());
        plan.barn_doors=None;plan.cones.as_mut().unwrap()[7][5]=0.;
        plan.cones.as_mut().unwrap()[7][0] = f32::NAN;
        assert!(pack(&plan,None).is_err());
    }

    #[test]
    fn exact_gpu_bin_preflight_omits_refs_only_when_capacity_fits(){
        let triangles=vec![Triangle {wire_edges:0,packet:[[0.;4];72],bounds:[0,0,16,16]},Triangle {wire_edges:0,packet:[[0.;4];72],bounds:[0,0,16,16]}];
        let pack=|cap|pack_scene_sections_mode(16,16,1,&triangles,0,&[],&[],&[],&[],&[],cap,&[]).unwrap();
        let word=|p:&[u8],i:usize|u32::from_le_bytes(p[i*4..i*4+4].try_into().unwrap());
        let legacy=pack(None);let only=pack(Some(0));let overflow=pack(Some(1));
        assert_eq!(only.4,Some(2));assert_eq!(overflow.4,Some(1));assert_eq!(legacy.4,None);
        assert_eq!(word(&only.0,3),8);assert_eq!(word(&legacy.0,3),12);assert_eq!(word(&overflow.0,3),12);
        assert_eq!(word(&only.0,4)&(1024|2048),1024|2048);
        assert_eq!(word(&overflow.0,4)&(1024|2048),1024);
        assert_eq!(word(&overflow.0,8),10);assert_eq!(word(&overflow.0,9),12);
        assert_eq!(word(&overflow.0,10),0);assert_eq!(word(&overflow.0,11),1);
    }

    #[test]
    fn cached_world_bvh_preserves_order_and_refreshes_payload() {
        #[derive(Clone,Debug,PartialEq)]
        struct Face { points: crate::scene_lights::Occluder, payload: usize }
        let fresh=(0..513).map(|i| {
            let x=(i%17) as f64;let y=(i/17%7) as f64;let z=(i/119) as f64;
            Face{points:[[x,y,z],[x+0.2,y+0.4,z],[x,y+0.2,z+0.1]],payload:i}
        }).collect::<Vec<_>>();
        let mut reference=fresh.clone();
        let expected=pack_geometry_bvh(&mut reference,|r|&r.points);
        let mut first=fresh.clone();
        let profiler=crate::profile_capture::begin();
        let tree=cached_geometry_bvh(&mut first,|r|&r.points);
        assert_eq!(tree,expected);
        assert_eq!(first,reference);
        let mut updated=fresh.clone();for r in &mut updated {r.payload+=700;}
        assert_eq!(cached_geometry_bvh(&mut updated,|r|&r.points),expected);
        assert!(updated.iter().zip(&reference).all(|(a,b)|a.points==b.points && a.payload==b.payload+700));
        let mut moved=fresh.clone();moved[0].points[0][0]+=20.;
        let mut moved_reference=moved.clone();
        let moved_tree=pack_geometry_bvh(&mut moved_reference,|r|&r.points);
        assert_eq!(cached_geometry_bvh(&mut moved,|r|&r.points),moved_tree);
        assert_eq!(moved,moved_reference);
        let report=profiler.finish_report();
        assert!(report.counters.iter().any(|c|c.label=="3D world geometry BVH cache hit" && c.sum==1));
        assert!(report.counters.iter().any(|c|c.label=="3D world geometry BVH cache miss" && c.sum==2));
        assert_eq!(words_to_le_bytes(&[0x01020304,0,0xffffffff]),[4,3,2,1,0,0,0,0,255,255,255,255]);
    }

    #[test]
    fn adaptive_bvh_refit_preserves_all_current_faces_bounds_and_exact_final() {
        #[derive(Clone,Debug,PartialEq)]
        struct Face {points:crate::scene_lights::Occluder,payload:usize}
        let fresh=(0..512).map(|i|{
            let x=(i%32)as f64;let y=(i/32)as f64;
            Face{points:[[x,y,0.],[x+0.25,y+0.1,0.],[x,y+0.5,0.1]],payload:i}
        }).collect::<Vec<_>>();
        let mut initial=fresh.clone();let (tree,refit)=cached_geometry_bvh_mode(&mut initial,|r|&r.points,true);assert!(!refit);
        let mut moved=fresh.clone();
        for face in moved.iter_mut().take(128){for p in &mut face.points{p[0]+=0.23;p[2]+=0.1;}face.payload+=10000;}
        let source=moved.clone();
        let report=crate::profile_capture::begin();
        let (refitted,was_refit)=cached_geometry_bvh_mode(&mut moved,|r|&r.points,true);
        assert!(was_refit);
        assert!(report.finish_report().counters.iter().any(|c|c.label=="3D adaptive BVH refit hit"));
        assert_eq!(refitted.len(),tree.len());
        let mut seen=vec![false;512];
        for (node,old) in refitted.chunks_exact(SHADOW_NODE_WORDS).zip(tree.chunks_exact(SHADOW_NODE_WORDS)){
            assert_eq!([node[3],node[7],node[8]],[old[3],old[7],old[8]]);
            if node[8]>0{for f in &moved[node[7]as usize..(node[7]+node[8])as usize]{
                let original=f.payload%10000;
                assert!(!seen[original]);seen[original]=true;
                assert_eq!(*f,source[original]);
                for p in f.points{for axis in 0..3{
                    assert!((p[axis]as f32)>=f32::from_bits(node[axis])&&(p[axis]as f32)<=f32::from_bits(node[4+axis]));
                }}
            }}
        }
        assert!(seen.into_iter().all(|v|v));
        let mut rebuilt=source.clone();let expected=pack_geometry_bvh(&mut rebuilt,|r|&r.points);
        let mut final_records=source.clone();
        let (final_tree,refit)=cached_geometry_bvh_mode(&mut final_records,|r|&r.points,false);
        assert!(!refit);assert_eq!(final_tree,expected);assert_eq!(final_records,rebuilt);
        let mut distant=source;
        for f in distant.iter_mut().take(128){for p in &mut f.points{p[0]+=10000.;}}
        let (_,refit)=cached_geometry_bvh_mode(&mut distant,|r|&r.points,true);
        assert!(!refit,"large hierarchy degradation must rebuild");
    }

    #[test]
    fn adaptive_bvh_opaque_packet_cannot_leak_into_final(){
        let source:Vec<crate::scene_lights::Occluder>=(0..256).map(|i|{
            let x=(i%16)as f64;let y=(i/16)as f64;
            [[x,y,0.],[x+0.1,y,0.],[x,y+0.2,0.]]
        }).collect();
        let mut moved=source.clone();
        for f in moved.iter_mut().take(64){for p in f{p[2]+=0.01;}}
        crate::render::with_ordered_gpu_bins(Some(0x80000000),||{
            let seed=opaque_caster_packet(&source,true,None,true);assert!(!seed.refitted);
            let current=opaque_caster_packet(&moved,true,None,true);assert!(current.refitted);
            assert!(opaque_caster_probe(&moved,true,true).is_some());
        });
        assert!(opaque_caster_probe(&moved,true,false).is_none(),"refitted preview packet is not a final packet");
        let final_packet=opaque_caster_packet(&moved,true,None,false);assert!(!final_packet.refitted);
        assert!(opaque_caster_probe(&moved,true,false).is_some());
    }

    #[test]
    fn adaptive_opaque_refit_is_disabled_when_ao_toggles_on() {
        let casters:Vec<crate::scene_lights::Occluder>=(0..4200).map(|i|{
            let x=(i%100)as f64;let y=(i/100)as f64;
            [[x,y,0.],[x+0.1,y,0.],[x,y+0.2,0.]]
        }).collect();
        let mut moved=casters.clone();for f in moved.iter_mut().take(800){for p in f{p[2]+=0.01;}}
        let tri=Triangle {wire_edges:0,packet:[[0.;4];72],bounds:[0,0,1,1]};
        let pack=|tri:&Triangle,casters:&[crate::scene_lights::Occluder]|{
            crate::render::with_ordered_gpu_bins(Some(0x80000000),||{
                pack_scene_sections_mode(1,1,1,&[tri.clone()],0,casters,&[],&[],&[],&[],None,&[]).unwrap()
            })
        };
        let _=pack(&tri,&casters);
        let profile=crate::profile_capture::begin();
        let _=pack(&tri,&moved);
        assert!(profile.finish_report().counters.iter().any(|c|c.label=="3D adaptive BVH refit hit"));
        let mut ao=tri;ao.packet[23][1]=4.;
        let profile=crate::profile_capture::begin();
        let a=pack(&ao,&moved);
        let report=profile.finish_report();
        assert!(!report.counters.iter().any(|c|c.label=="3D adaptive BVH refit hit"));
        assert!(report.counters.iter().any(|c|c.label=="3D opaque caster packet cache miss"));
        let b=pack_scene_sections_mode(1,1,1,&[ao],0,&moved,&[],&[],&[],&[],None,&[]).unwrap();
        assert!(a.0==b.0&&a.1==b.1,"AO adaptive packet must agree exactly with final build");
    }

    #[test]
    fn coincident_world_bvh_faces_keep_legacy_payload_order() {
        #[derive(Clone,Debug,PartialEq)]
        struct Face { points: crate::scene_lights::Occluder, payload: usize }
        let fresh=(0..256).map(|i| {
            let x=(i%32) as f64;
            Face{points:[[x,0.,0.],[x+0.2,0.4,0.],[x,0.2,0.1]],payload:i}
        }).collect::<Vec<_>>();
        let mut reference=fresh.clone();
        let expected=pack_geometry_bvh(&mut reference,|r|&r.points);
        let mut actual=fresh;
        let profile=crate::profile_capture::begin();
        assert_eq!(cached_geometry_bvh(&mut actual,|r|&r.points),expected);
        assert_eq!(actual,reference);
        assert!(profile.finish_report().counters.iter().any(|c|c.label=="3D world geometry BVH coincident-face fallback"));
    }

    #[test]
    fn test_only_scene_trace_shader_is_valid_wgsl_and_tracks_final_winner() {
        let source = scene_trace_shader_source();
        let module = wgpu::naga::front::wgsl::parse_str(&source)
            .expect("generated test-only scene trace WGSL parses");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("generated test-only scene trace WGSL validates");
        assert!(source.contains("trace[152u * sample + 96u]=bitcast<u32>(depth);"));
        assert!(source.contains("trace[152u * sample + 97u]+=1u;"));
    }

    #[test]
    #[ignore = "requires native GPU; probes high/low perspective planes at large and near-degenerate screen coordinates"]
    fn native_perspective_plane_probe_matches_f64_at_large_and_steep_gradients() {
        fn probe(
            screen: [[f64; 3]; 3],
            uvs: [[f64; 2]; 3],
            width: u32,
            height: u32,
            pixel: (u32, u32),
        ) {
            let screen = screen.map(|point| point.map(|value| f64::from(value as f32)));
            let plane = crate::scene3d::perspective_plane_packet(screen, uvs)
                .expect("accepted triangle packs bounded finite planes");
            let mut packet = [[0.0f32; 4]; 72];
            for (index, point) in screen.iter().enumerate() {
                packet[index][..3].copy_from_slice(&point.map(|value| value as f32));
                packet[15 + index][..2].copy_from_slice(&uvs[index].map(|value| value as f32));
            }
            packet[12] = [0.75, 0.5, 0.25, 1.0];
            for (index, value) in plane.into_iter().enumerate() {
                packet[64 + index / 4][index % 4] = value;
            }
            packet[71][0] = 1.0;
            let min_x = screen
                .iter()
                .map(|point| point[0])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .max(0.0) as usize;
            let min_y = screen
                .iter()
                .map(|point| point[1])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .max(0.0) as usize;
            let max_x = screen
                .iter()
                .map(|point| point[0])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .min(width as f64) as usize;
            let max_y = screen
                .iter()
                .map(|point| point[1])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .min(height as f64) as usize;
            let triangle = Triangle {
                wire_edges:0,
                packet,
                bounds: [min_x, min_y, max_x, max_y],
            };
            set_scene_trace_pixel(pixel.0, pixel.1);
            let frame = raster_frame(
                width,
                height,
                1,
                &[triangle],
                0,
                &[],
                &[],
                &[],
                &[],
                &[],
                crate::document::Time::new(0, 1).unwrap(),
                32,
                false,
                &[],
                None,
                false,
            )
            .expect("native plane probe dispatches")
            .readback_image()
            .unwrap();
            assert!(frame.pixels[pixel.1 as usize * width as usize + pixel.0 as usize][3] > 0.0);
            let trace = take_scene_trace().expect("test-only actual shader plane trace");
            assert!(trace[97] > 0, "shader trace must have a committed hit");
            assert_eq!(
                f32::from_bits(trace[130]),
                1.0,
                "coefficient mode must be active"
            );
            let p = [pixel.0 as f64 + 0.5, pixel.1 as f64 + 0.5];
            let edge = |a: [f64; 3], b: [f64; 3], point: [f64; 2]| {
                (b[0] - a[0]) * (point[1] - a[1]) - (b[1] - a[1]) * (point[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            let a = edge(screen[1], screen[2], p) / area;
            let b = edge(screen[2], screen[0], p) / area;
            let c = 1.0 - a - b;
            let expected_z = a * screen[0][2] + b * screen[1][2] + c * screen[2][2];
            let expected_uv = std::array::from_fn::<_, 2, _>(|axis| {
                (a * uvs[0][axis] * screen[0][2]
                    + b * uvs[1][axis] * screen[1][2]
                    + c * uvs[2][axis] * screen[2][2])
                    / expected_z
            });
            let f = |index: usize| f32::from_bits(trace[index]) as f64;
            let gpu_z = f(140);
            let gpu_uv = [f(137), f(138)];
            eprintln!(
                "PERSPECTIVE_PLANE_NATIVE pixel={pixel:?} area={area} cpu_z={expected_z} gpu_z={gpu_z} cpu_uv={expected_uv:?} gpu_uv={gpu_uv:?}"
            );
            assert!(
                (gpu_z - expected_z).abs() <= 2e-7,
                "plane depth error: CPU={expected_z} GPU={gpu_z}"
            );
            assert!(
                (gpu_uv[0] - expected_uv[0]).abs() <= 2e-6,
                "plane u error: CPU={} GPU={}",
                expected_uv[0],
                gpu_uv[0]
            );
            assert!(
                (gpu_uv[1] - expected_uv[1]).abs() <= 2e-6,
                "plane v error: CPU={} GPU={}",
                expected_uv[1],
                gpu_uv[1]
            );
        }

        probe(
            [
                [8190.0, 0.0, 0.001],
                [8193.0, 0.25, 0.003],
                [8190.5, 2.0, 0.006],
            ],
            [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            8192,
            2,
            (8190, 0),
        );
        probe(
            [
                [20.0, 0.49999976, 0.01],
                [22.0, 0.49999976, 0.2],
                [20.0, 0.50000024, 0.3],
            ],
            [[0.0, 0.0], [1.0, 0.25], [0.125, 1.0]],
            64,
            2,
            (20, 0),
        );
    }

    #[test]
    fn prepared_flat_surface_lighting_refuses_only_authored_base_image_inputs() {
        let mut surface = crate::lighting::Surface {
            enabled: true,
            ..Default::default()
        };
        assert!(prepared_flat_surface_can_be_lit(Some(&surface)));
        assert!(!prepared_flat_surface_can_be_lit(None));
        surface.enabled = false;
        assert!(!prepared_flat_surface_can_be_lit(Some(&surface)));
        surface.enabled = true;
        surface.transmission = 0.25;
        assert!(!prepared_flat_surface_can_be_lit(Some(&surface)));
        surface.transmission = 0.;
        surface.texture = Some("authored-image".into());
        assert!(!prepared_flat_surface_can_be_lit(Some(&surface)));
        surface.texture = None;
        surface.maps.workflow.insert("Image".into(), "base".into());
        assert!(!prepared_flat_surface_can_be_lit(Some(&surface)));
        surface.maps.workflow.clear();
        surface
            .maps
            .recipes
            .insert("Image".into(), crate::texture_maps::Settings::default());
        assert!(!prepared_flat_surface_can_be_lit(Some(&surface)));
        surface.maps.recipes.clear();
        surface.maps.roughness = Some("roughness-map".into());
        assert!(prepared_flat_surface_can_be_lit(Some(&surface)));
    }

    #[test]
    fn atlas_upload_requires_exact_contents_and_destination() {
        let mut cache = AtlasUpload::default();
        cache.remember(400, &[1, 2, 3, 4]);
        assert!(cache.matches(400, &[1, 2, 3, 4]));
        assert!(!cache.matches(404, &[1, 2, 3, 4]));
        assert!(!cache.matches(400, &[1, 2, 3, 5]));
        assert!(!cache.matches(400, &[1, 2, 3]));
        assert!(!AtlasUpload::default().matches(400, &[1, 2, 3, 4]));
    }

    #[test]
    fn atlas_texel_cap_uses_exact_f32_index_range() {
        assert_eq!(MAX_EXACT_ATLAS_TEXELS, 16_777_216);
        assert_eq!(MAX_EXACT_ATLAS_TEXELS as f32, 16_777_216.0);
        assert!(((MAX_EXACT_ATLAS_TEXELS - 1) as f32) < MAX_EXACT_ATLAS_TEXELS as f32);
        assert_eq!(
            max_scene_atlas_texels_for_limits(512 * 1024 * 1024, 512 * 1024 * 1024, u64::MAX),
            MAX_EXACT_ATLAS_TEXELS
        );
        assert_eq!(
            max_scene_atlas_texels_for_limits(128 * 1024 * 1024, 512 * 1024 * 1024, u64::MAX),
            8_388_608
        );
        assert_eq!(
            max_scene_atlas_texels_for_limits(512 * 1024 * 1024, 512 * 1024 * 1024, 64),
            4
        );
    }

    #[test]
    fn scene_working_set_admission_accounts_for_texture_copies_and_readback() {
        assert!(scene_working_set_fits(100, 100, 100, 100, 400));
        assert!(!scene_working_set_fits(100, 100, 100, 101, 400));
        assert!(!scene_working_set_fits(u64::MAX, 1, 1, 1, u64::MAX));
    }
    #[test]
    fn enabled_artwork_surface_keeps_source_plane_cpu_semantics() {
        let (mut doc, id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .unwrap();
        let source_id = layer.source.clone().unwrap();
        let asset = doc
            .assets
            .iter_mut()
            .find(|asset| asset.id == source_id)
            .unwrap();
        asset.kind = "vector".into();
        asset.primitive = None;
        asset.path = Some("fixture.svg".into());
        let mut surface = crate::lighting::Surface {
            enabled: true,
            color: [0.7, 0.4, 0.2],
            ..Default::default()
        };
        crate::lighting::set(&mut doc, &id, surface.clone(), Default::default()).unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .unwrap();
        assert!(eligible(&doc, &[layer]));
        doc.assets
            .iter_mut()
            .find(|asset| asset.id == source_id)
            .unwrap()
            .kind = "text".into();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .unwrap();
        assert!(eligible(&doc, &[layer]));
        surface.transmission = 0.35;
        crate::lighting::set(&mut doc, &id, surface, Default::default()).unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .unwrap();
        assert!(eligible(&doc, &[layer]));
        doc.assets
            .iter_mut()
            .find(|asset| asset.id == source_id)
            .unwrap()
            .kind = "vector".into();
    }

    #[test]
    fn simple_planes_use_resident_scene_path() {
        let (mut doc, id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let index = doc
            .composition()
            .layers
            .iter()
            .position(|l| l.id == id)
            .unwrap();
        assert!(eligible(&doc, &[&doc.composition().layers[index]]));
        // A plain solid with an enabled material now shares mesh lighting.
        doc.composition_mut().layers[index].source = None;
        assert!(eligible(&doc, &[&doc.composition().layers[index]]));
        let mut surface = crate::lighting::surface(&doc, &id).unwrap();
        surface.enabled = false;
        let light = crate::lighting::light(&doc);
        crate::lighting::set(&mut doc, &id, surface, light).unwrap();
        assert!(eligible(&doc, &[&doc.composition().layers[index]]));
    }
    #[test]
    fn exact_ray_packet_relocates_and_invalidates_material_changes() {
        let geometry:Vec<_>=(0..257).rev().map(|i|{
            let mut r=crate::ray_scene::ReflectionTriangle::new(
                [[i as f64,0.,0.],[i as f64,1.,0.],[i as f64,0.,1.]],
                crate::ray_scene::ReflectionMaterial{base_color:[i as f64/257.,0.,0.],bsdf:[0.5,0.,1.5,0.],pbr:true,emission:[0.;3],supported:true,emission_follows_texture:false}
            );
            r.gpu_uv[0]=[i as f64/257.,0.];
            r
        }).collect();
        RAY_PACKET.with(|c|*c.borrow_mut()=None);
        let capture=crate::profile_capture::begin();
        let mut first=vec![0;4];
        append_reflection_geometry(&mut first,0,&geometry);
        let mut relocated=vec![0;101];
        append_reflection_geometry(&mut relocated,0,&geometry);
        assert_eq!(relocated[3],101);
        assert_eq!(relocated[102]-101,first[5]-4);
        assert_eq!(&relocated[103..],&first[6..]);
        let mut updated=geometry.clone();updated[2].material.base_color[1]=0.9;
        let mut changed=vec![0;101];
        append_reflection_geometry(&mut changed,0,&updated);
        assert_ne!(changed,relocated);
        let report=capture.finish_report();
        assert!(report.counters.iter().any(|c|c.label=="3D exact ray packet cache hit"&&c.sum==1));
        assert!(report.counters.iter().any(|c|c.label=="3D exact ray packet cache miss"&&c.sum==2));
        RAY_PACKET.with(|c|*c.borrow_mut()=None);
        let mut cold=vec![0;101];append_reflection_geometry(&mut cold,0,&updated);
        assert_eq!(cold,changed);
    }

    #[test]
    fn triplanar_ray_auxiliary_survives_sort_and_relocation(){
        let mut geometry:Vec<_>=(0..25).rev().map(|i|{
            let mut r=crate::ray_scene::ReflectionTriangle::new(
                [[i as f64,0.,0.],[i as f64,1.,0.],[i as f64,0.,1.]],
                crate::ray_scene::ReflectionMaterial{base_color:[i as f64/25.,0.,0.],bsdf:[0.5,0.,1.5,0.],pbr:true,emission:[0.;3],supported:true,emission_follows_texture:false});
            if i%2==0{
                let packed=crate::triplanar::pack_normal([1.,0.,0.]);
                r.triplanar=Some(std::sync::Arc::new(crate::ray_scene::TriplanarRay{
                    cavity:0.,normal:None,local:[[i as f32/25.,0.,0.,packed],[0.,1.,0.,packed],[0.,0.,1.,packed]],data_info:[0.,2.,2.,1.],cpu_data:None,bump:[0.;3],realized:[0.;3]}));
                r.texture_info=[0.,2.,2.,257.];
            }
            r
        }).collect();
        RAY_PACKET.with(|c|*c.borrow_mut()=None);
        let mut words=vec![0;4];append_reflection_geometry(&mut words,0,&geometry);
        let fixed=8+25*40;
        assert_eq!(words[5] as usize,fixed+13*16);
        for j in 0..25{
            let p=8+j*40;let x=f32::from_bits(words[p]) as usize;
            if x%2==0{
                let a=p+words[p+16] as usize;
                assert!(a>=fixed&&a+16<=words[5] as usize);
                assert_eq!(f32::from_bits(words[a]),x as f32/25.);
            }else{assert_eq!(words[p+16],0);}
        }
        let mut relocated=vec![0;101];append_reflection_geometry(&mut relocated,0,&geometry);
        assert_eq!(relocated[102]-101,words[5]-4);
        assert_eq!(&relocated[103..],&words[6..]);
        let r=geometry.iter_mut().find(|r|r.triplanar.is_some()).unwrap();
        std::sync::Arc::make_mut(r.triplanar.as_mut().unwrap()).local[0][0]=0.31;
        let mut changed=vec![0;101];append_reflection_geometry(&mut changed,0,&geometry);
        assert_ne!(changed,relocated);
    }

    #[test]
    fn reflection_geometry_preserves_material_identity_after_bvh_sort() {
        let geometry:Vec<_>=(0..25).rev().map(|i|{
            let mut r=crate::ray_scene::ReflectionTriangle::new(
                [[i as f64,0.,0.],[i as f64,1.,0.],[i as f64,0.,1.]],
                crate::ray_scene::ReflectionMaterial{base_color:[i as f64/25.,0.,0.],bsdf:[0.5,0.,1.5,0.],pbr:true,emission:[0.;3],supported:true,emission_follows_texture:false}
            );
            r.gpu_uv[0]=[i as f64/25.,0.];
            r
        }).collect();
        let mut words=vec![0;4];
        append_reflection_geometry(&mut words,0,&geometry);
        assert_eq!(words[3],4);
        assert_eq!(words[4],25);
        for i in 0..25 {
            let start=8+i*40;
            let x=f32::from_bits(words[start]);
            let red=f32::from_bits(words[start+12]);
            assert_eq!(red,(x as f64/25.) as f32);
            assert_eq!(f32::from_bits(words[start+20]),red);
        }
        let tree=words[5] as usize;
        assert!(words[tree+3]>1);
    }
    #[test]
    fn shared_triangle_records_preserve_every_bit_and_reduce_dense_upload() {
        let triangles:Vec<_>=(0..1000).map(|i| {
            let mut t=Triangle {wire_edges:0,packet:[[0.;4];72],bounds:[0;4]};
            for j in 0..72 {
                let seed=if material_slot(j) {i%4} else if (LIGHTING_FIRST..=LIGHTING_LAST).contains(&j) {i%2} else {i};
                t.packet[j]=std::array::from_fn(|k| (seed*256+j*4+k) as f32);
            }
            if i%2==0 {t.packet[8][0]=-0.;}
            t
        }).collect();
        let mut words=vec![0;8];
        append_triangle_tables(&mut words,&triangles);
        let start=8;
        assert_eq!(&words[start..start+3], &[1000,4,2]);
        for (i,t) in triangles.iter().enumerate(){
            let base=start+4+i*TRIANGLE_WORDS;
            let mut geometry=base+4;
            for j in 0..72{
                let address=if let Some(k)=MATERIAL_SLOTS.iter().position(|&slot| slot==j) {
                    words[base] as usize + k*4
                } else if (LIGHTING_FIRST..=LIGHTING_LAST).contains(&j) {
                    words[base+1] as usize+(j-LIGHTING_FIRST)*4
                } else {let old=geometry;geometry+=4;old};
                assert_eq!(&words[address..address+4],&t.packet[j].map(f32::to_bits));
            }
            assert_eq!(geometry,base+TRIANGLE_WORDS);
        }
        let old=triangles.len()*72*16;
        let new=(words.len()-start)*4;
        eprintln!("Scene packet 1,000 triangles: legacy {old} B, shared {new} B, savings {:.2}%",100.*(1.-new as f64/old as f64));
        assert!(new < old/2);
    }
    #[test]
    fn bins_and_bounds() {
        let t = Triangle {
            wire_edges:0,
            packet: [[0.; 4]; 72],
            bounds: [0, 0, 17, 1],
        };
        let bytes = pack(17, 1, 1, &[t], &[]).unwrap();
        let words: Vec<u32> = bytes
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        assert_eq!(
            &words[..14],
            &[17, 1, 2, 14, 1, 310, 310, 0, 12, 13, 13, 14, 0, 0]
        );
        assert_eq!(words.len(), 310);
        assert!(pack(0, 1, 1, &[], &[]).is_err());
        assert!(pack(
            1,
            1,
            1,
            &[Triangle {
                wire_edges:0,
                packet: [[0.; 4]; 72],
                bounds: [0, 0, 2, 1]
            }],
            &[]
        )
        .is_err());
    }
    #[test]
    fn texture_atlas_rejects_invalid_references_and_values() {
        let mut t = Triangle {
            wire_edges:0,
            packet: [[0.; 4]; 72],
            bounds: [0, 0, 1, 1],
        };
        t.packet[18] = [0., 2., 2., 1.];
        let pixels = [[1., 0., 0., 1.]; 4];
        assert!(pack(1, 1, 1, std::slice::from_ref(&t), &pixels).is_ok());
        t.packet[18][0] = 1.;
        assert!(pack(1, 1, 1, std::slice::from_ref(&t), &pixels).is_err());
        t.packet[18] = [0., 2., 0., 1.];
        assert!(pack(1, 1, 1, std::slice::from_ref(&t), &pixels).is_err());
        t.packet[18] = [0., 2., 2., 1.];
        let mut bad = pixels;
        bad[0][0] = f32::NAN;
        assert!(pack(1, 1, 1, &[t], &bad).is_err());
    }

    #[test]
    fn transparent_transport_is_packed_after_opaque_records() {
        let triangle = [[1., 2., 3.], [4., 5., 6.], [7., 8., 9.]];
        let transparent = crate::scene_lights::TransparentOccluder {
            triangle,
            transmission: 0.75,
            color: [0.2, 0.6, 1.0],
        };
        let bytes = pack_scene(1, 1, 1, &[], &[], &[], &[transparent], &[]).unwrap();
        let words: Vec<u32> = bytes
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        assert_eq!(words[7], 1 << 16);
        let payload = words.len() - 16;
        // Tile-bin header is 10 words; the shared packet's 4-word
        // empty geometry/table header follows before the shadow payload.
        assert_eq!(payload, 14);
        assert_eq!(&words[10..14], &[0,0,0,0]);
        assert_eq!(words[6] as usize, payload);
        let values: Vec<f32> = words[payload..]
            .iter()
            .map(|word| f32::from_bits(*word))
            .collect();
        assert_eq!(&values[..3], &[1., 2., 3.]);
        assert_eq!(&values[4..7], &[4., 5., 6.]);
        assert_eq!(&values[12..], &[0.75, 0.2, 0.6, 1.0]);
    }

    #[test]
    fn dense_opaque_shadow_packet_preserves_every_triangle_and_background_offset() {
        let n = LINEAR_OPAQUE_SHADOW_LIMIT + 1;
        let opaque: Vec<_> = (0..n)
            .rev()
            .map(|i| {
                let x = i as f64;
                [[x, -1., 0.], [x, 1., 0.], [x, 0., 1.]]
            })
            .collect();
        let transparent = crate::scene_lights::TransparentOccluder {
            triangle: opaque[0],
            transmission: 0.75,
            color: [1.; 3],
        };
        let background = [[0.125, 0.25, 0.5, 1.]];
        let bytes = pack_scene(1, 1, 1, &[], &[], &opaque, &[transparent], &background).unwrap();
        let words: Vec<_> = bytes
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        assert_eq!(words[7], SHADOW_BVH_FLAG | (1 << 16) | n as u32);
        let records = words[6] as usize;
        let tree = records + n * 12 + 16;
        let node_count = words[tree + 3] as usize;
        assert!(node_count > 1);
        let mut seen_records = vec![false; n];
        let mut seen_triangles = vec![false; n];
        for (i, node) in words[tree..tree + node_count * SHADOW_NODE_WORDS]
            .chunks_exact(SHADOW_NODE_WORDS)
            .enumerate()
        {
            assert!((i + 1..=node_count).contains(&(node[3] as usize)));
            for j in node[7] as usize..(node[7] + node[8]) as usize {
                assert!(!std::mem::replace(&mut seen_records[j], true));
                let x = f32::from_bits(words[records + j * 12]);
                assert!(f32::from_bits(node[0]) <= x && f32::from_bits(node[4]) >= x);
                assert!(!std::mem::replace(&mut seen_triangles[x as usize], true));
            }
        }
        assert!(seen_records.into_iter().all(|v| v));
        assert!(seen_triangles.into_iter().all(|v| v));
        assert_eq!(
            &words[tree + node_count * SHADOW_NODE_WORDS..],
            &background[0].map(f32::to_bits)
        );
        let too_many = vec![opaque[0]; crate::scene_lights::MAX_OPAQUE_SHADOW_TRIANGLES + 1];
        assert!(pack_scene(1, 1, 1, &[], &[], &too_many, &[], &[]).is_err());
    }

    #[test]
    fn shader_transport_contract_matches_packet_layout() {
        let shader = include_str!("../shaders/scene.wgsl");
        assert!(shader.contains("fn opaque_shadow_count()->u32"));
        assert!(shader.contains("(data[4]&0xffff0000u)|(data[7]&65535u)"));
        assert!(shader.contains("let transparent_count=(data[7]>>16u)&8191u"));
        assert!(shader.contains("let start=data[6]+opaque_count*12u"));
        assert!(shader.contains("if (data[7]&0x80000000u)!=0u"));
        assert!(shader.contains("if (data[7]&0x40000000u)!=0u"));
        assert!(shader.contains("fn shadow_transport"));
        assert!(shader.contains("transport*response"));
        assert!(shader.contains("fn background_start"));
        assert!(shader.contains("fn background_refraction"));
        assert!(shader.contains("let sampled_background=background_refraction"));

        let transparent = crate::scene_lights::TransparentOccluder {
            triangle: [[1., 2., 3.], [4., 5., 6.], [7., 8., 9.]],
            transmission: 0.75,
            color: [0.2, 0.6, 1.0],
        };
        let mut bytes = pack_scene(1, 1, 1, &[], &[], &[], &[transparent], &[]).unwrap();
        let mut header = u32::from_le_bytes(bytes[28..32].try_into().unwrap());
        assert_eq!(header & 0xffff, 0);
        assert_eq!((header >> 16) & 0x1fff, 1);
        header |= 0x8000_0000;
        header |= 0x4000_0000;
        bytes[28..32].copy_from_slice(&header.to_le_bytes());
        let packed_header = u32::from_le_bytes(bytes[28..32].try_into().unwrap());
        assert_eq!(packed_header & 0xffff, 0);
        assert_eq!((packed_header >> 16) & 0x1fff, 1);
        assert_ne!(packed_header & 0x8000_0000, 0);
        assert_ne!(packed_header & 0x4000_0000, 0);
    }

    #[test]
    #[ignore = "requires native GPU; exercises compensated plane ordering and exact ties"]
    fn native_depth_pairs_preserve_f64_near_ties_and_first_hit_ties() {
        fn triangle(screen: [[f64; 3]; 3], color: [f32; 4], plane: bool) -> Triangle {
            let screen = screen.map(|point| point.map(|value| f64::from(value as f32)));
            let packed = crate::scene3d::perspective_plane_packet(screen, [[0.0; 2]; 3])
                .expect("finite non-degenerate screen triangle packs depth plane");
            let mut packet = [[0.0f32; 4]; 72];
            for (index, point) in screen.iter().enumerate() {
                packet[index][..3].copy_from_slice(&point.map(|value| value as f32));
            }
            packet[12] = color;
            for (index, value) in packed.into_iter().enumerate() {
                packet[64 + index / 4][index % 4] = value;
            }
            packet[71][0] = if plane { 1.0 } else { 0.0 };
            let min_x = screen
                .iter()
                .map(|point| point[0])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .max(0.0) as usize;
            let min_y = screen
                .iter()
                .map(|point| point[1])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .max(0.0) as usize;
            let max_x = screen
                .iter()
                .map(|point| point[0])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .min(640.0) as usize;
            let max_y = screen
                .iter()
                .map(|point| point[1])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .min(360.0) as usize;
            Triangle {
                wire_edges:0,
                packet,
                bounds: [min_x, min_y, max_x, max_y],
            }
        }
        fn reference_depth(screen: [[f64; 3]; 3], point: [f64; 2]) -> f64 {
            let edge = |a: [f64; 3], b: [f64; 3], p: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            let a = edge(screen[1], screen[2], point) / area;
            let b = edge(screen[2], screen[0], point) / area;
            let c = 1.0 - a - b;
            a * screen[0][2] + b * screen[1][2] + c * screen[2][2]
        }
        fn render_pixel(triangles: &[Triangle]) -> [f32; 4] {
            let frame = raster_frame(
                640,
                360,
                4,
                triangles,
                0,
                &[],
                &[],
                &[],
                &[],
                &[],
                crate::document::Time::new(0, 1).unwrap(),
                32,
                false,
                &[],
                None,
                false,
            )
            .expect("depth-pair native probe dispatches")
            .readback_image()
            .unwrap();
            frame.pixels[282 * 640 + 438]
        }

        const RED: [f32; 4] = [0.8, 0.1, 0.05, 1.0];
        const BLUE: [f32; 4] = [0.05, 0.2, 0.9, 1.0];
        let first = [
            [437.4432678222656, 307.1754455566406, 0.0010607322910800576],
            [
                441.42828369140625,
                232.68585205078125,
                0.0010642469860613346,
            ],
            [476.28350830078125, 233.5252685546875, 0.0010541208321228623],
        ];
        let nearer = [
            [437.4432678222656, 307.1754455566406, 0.0010607322910800576],
            [457.8452453613281, 237.43673706054688, 0.0011123798321932554],
            [
                441.42828369140625,
                232.68585205078125,
                0.0010642469860613346,
            ],
        ];
        let first = first.map(|vertex| vertex.map(|value| f64::from(value as f32)));
        let nearer = nearer.map(|vertex| vertex.map(|value| f64::from(value as f32)));
        let point = [438.75, 282.75];
        let first_depth = reference_depth(first, point);
        let nearer_depth = reference_depth(nearer, point);
        assert!(nearer_depth > first_depth);
        assert!((first_depth - 0.0010618847657068902).abs() < 1e-15);
        assert!((nearer_depth - 0.0010618848582235611).abs() < 1e-15);
        assert_eq!(nearer_depth as f32, first_depth as f32);
        let near_pixel = render_pixel(&[triangle(first, RED, true), triangle(nearer, BLUE, true)]);
        for channel in 0..4 {
            assert!((near_pixel[channel] - BLUE[channel] * 0.25).abs() < 1e-6);
        }

        let tied_pixel = render_pixel(&[triangle(first, RED, true), triangle(first, BLUE, true)]);
        for channel in 0..4 {
            assert!((tied_pixel[channel] - RED[channel] * 0.25).abs() < 1e-6);
        }

        let legacy_tie_pixel =
            render_pixel(&[triangle(first, RED, false), triangle(first, BLUE, false)]);
        for channel in 0..4 {
            assert!((legacy_tie_pixel[channel] - RED[channel] * 0.25).abs() < 1e-6);
        }

        let negative_zero = first.map(|point| [point[0], point[1], -0.0]);
        let signed_zero_pixel = render_pixel(&[
            triangle(negative_zero, RED, true),
            triangle(negative_zero, BLUE, true),
        ]);
        for channel in 0..4 {
            assert!((signed_zero_pixel[channel] - RED[channel] * 0.25).abs() < 1e-6);
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks exact Sterbenz offset and signed fallback depth ordering"]
    fn native_depth_offset_fast_and_fallback_match_f64_order() {
        fn triangle(screen: [[f64; 3]; 3], color: [f32; 4]) -> Triangle {
            let screen = screen.map(|point| point.map(|value| f64::from(value as f32)));
            let packed = crate::scene3d::perspective_plane_packet(screen, [[0.0; 2]; 3])
                .expect("finite non-degenerate screen triangle packs depth plane");
            let mut packet = [[0.0f32; 4]; 72];
            for (index, point) in screen.iter().enumerate() {
                packet[index][..3].copy_from_slice(&point.map(|value| value as f32));
            }
            packet[12] = color;
            for (index, value) in packed.into_iter().enumerate() {
                packet[64 + index / 4][index % 4] = value;
            }
            packet[71][0] = 1.0;
            Triangle {
                wire_edges:0,
                packet,
                bounds: [0, 0, 640, 360],
            }
        }
        fn depth(screen: [[f64; 3]; 3], point: [f64; 2]) -> f64 {
            let edge = |a: [f64; 3], b: [f64; 3], p: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            let a = edge(screen[1], screen[2], point) / area;
            let b = edge(screen[2], screen[0], point) / area;
            let c = 1.0 - a - b;
            a * screen[0][2] + b * screen[1][2] + c * screen[2][2]
        }
        fn render_pixel(triangles: &[Triangle]) -> [f32; 4] {
            raster_frame(
                640,
                360,
                4,
                triangles,
                0,
                &[],
                &[],
                &[],
                &[],
                &[],
                crate::document::Time::new(0, 1).unwrap(),
                32,
                false,
                &[],
                None,
                false,
            )
            .expect("depth offset native probe dispatches")
            .readback_image()
            .unwrap()
            .pixels[282 * 640 + 438]
        }

        let far = [
            [-10_000.0, -10_000.0, 0.001],
            [20_000.0, -10_000.0, 0.0012],
            [-10_000.0, 20_000.0, 0.0014],
        ];
        let near = far.map(|point| [point[0], point[1], point[2] * 2.0]);
        let far = far.map(|point| point.map(|value| f64::from(value as f32)));
        let near = near.map(|point| point.map(|value| f64::from(value as f32)));
        for offset in [[0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75]] {
            let point = [438.0 + offset[0], 282.0 + offset[1]];
            assert!(depth(near, point) > depth(far, point));
        }
        const RED: [f32; 4] = [0.8, 0.1, 0.05, 1.0];
        const BLUE: [f32; 4] = [0.05, 0.2, 0.9, 1.0];
        let pixel = render_pixel(&[triangle(far, RED), triangle(near, BLUE)]);
        for channel in 0..4 {
            assert!((pixel[channel] - BLUE[channel]).abs() < 1e-6);
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks large-coordinate steep-plane winner ordering"]
    fn native_legacy_depth_selector_orders_large_steep_planes() {
        fn triangle(screen: [[f64; 3]; 3], color: [f32; 4]) -> Triangle {
            let screen = screen.map(|point| point.map(|value| f64::from(value as f32)));
            let packed = crate::scene3d::perspective_plane_packet(screen, [[0.0; 2]; 3])
                .expect("finite non-degenerate screen triangle packs depth plane");
            let mut packet = [[0.0f32; 4]; 72];
            for (index, point) in screen.iter().enumerate() {
                packet[index][..3].copy_from_slice(&point.map(|value| value as f32));
            }
            packet[12] = color;
            for (index, value) in packed.into_iter().enumerate() {
                packet[64 + index / 4][index % 4] = value;
            }
            packet[71][0] = 1.0;
            Triangle {
                wire_edges:0,
                packet,
                bounds: [8178, 0, 8192, 16],
            }
        }
        fn reference_depth(screen: [[f64; 3]; 3], point: [f64; 2]) -> f64 {
            let edge = |a: [f64; 3], b: [f64; 3], p: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            let a = edge(screen[1], screen[2], point) / area;
            let b = edge(screen[2], screen[0], point) / area;
            let c = 1.0 - a - b;
            a * screen[0][2] + b * screen[1][2] + c * screen[2][2]
        }
        fn render_pixel(triangles: &[Triangle]) -> [f32; 4] {
            raster_frame(
                8192,
                16,
                4,
                triangles,
                0,
                &[],
                &[],
                &[],
                &[],
                &[],
                crate::document::Time::new(0, 1).unwrap(),
                32,
                false,
                &[],
                None,
                false,
            )
            .expect("large-coordinate depth render dispatches")
            .readback_image()
            .unwrap()
            .pixels[2 * 8192 + 8180]
        }

        const RED: [f32; 4] = [0.8, 0.1, 0.05, 1.0];
        const BLUE: [f32; 4] = [0.05, 0.2, 0.9, 1.0];
        let far = [
            [8178.0, 0.0, 0.001],
            [8192.0, 0.0, 0.006],
            [8178.0, 16.0, 0.0012],
        ];
        let near = far.map(|point| [point[0], point[1], point[2] + 4.0e-9]);
        let far = far.map(|point| point.map(|value| f64::from(value as f32)));
        let near = near.map(|point| point.map(|value| f64::from(value as f32)));
        for offset in [[0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75]] {
            let point = [8180.0 + offset[0], 2.0 + offset[1]];
            assert!(reference_depth(near, point) > reference_depth(far, point));
        }
        let pixel = render_pixel(&[triangle(far, RED), triangle(near, BLUE)]);
        for channel in 0..4 {
            assert!((pixel[channel] - BLUE[channel]).abs() < 1e-6);
        }
    }
}

#[cfg(test)]
#[test]
#[ignore="native GPU; visible-depth wireframe coverage test"]
fn native_wireframe_depth_winner_does_not_show_hidden_triangle(){
    fn triangle(z:f32,wire:u32)->Triangle{let mut t=Triangle{packet:[[0.;4];72],wire_edges:wire,bounds:[0,0,64,64]};t.packet[0]=[8.,8.,z,0.];t.packet[1]=[56.,8.,z,0.];t.packet[2]=[8.,56.,z,0.];t.packet[12]=[0.3,0.15,0.1,1.];t}
    fn image(t:&[Triangle])->Vec<[f32;4]>{raster_frame(64,64,4,t,0,&[],&[],&[],&[],&[],crate::document::Time::new(0,1).unwrap(),32,false,&[],None,false).unwrap().readback_image().unwrap().pixels}
    let wire=(205u32<<3)|7;let front=triangle(0.8,0);let rear=triangle(0.4,wire);
    let clean=image(std::slice::from_ref(&front));assert_eq!(clean,image(&[front,rear.clone()]));
    let plain=image(&[triangle(0.4,0)]);let edges=image(&[rear]);assert_ne!(plain,edges);assert_eq!(plain.iter().map(|v|v[3]).collect::<Vec<_>>(),edges.iter().map(|v|v[3]).collect::<Vec<_>>());
}

#[cfg(test)]
mod bounded_scene_native_tests {
    use super::*;
    fn triangle(points:[[f32;3];3],color:[f32;4])->Triangle{
        let mut packet=[[0.;4];72];for i in 0..3{packet[i][..3].copy_from_slice(&points[i]);}
        packet[12]=color;Triangle{packet,wire_edges:0,bounds:[0,0,67,53]}
    }
    fn plan(on:bool)->RasterPlan{
        let mut p=RasterPlan::default();p.bounded_scene_dispatch=on;
        p.push(triangle([[0.,0.,0.2],[73.,2.,0.3],[1.,57.,0.4]],[0.1,0.2,0.3,1.]));
        p.push(triangle([[2.,1.,0.6],[70.,5.,0.75],[4.,51.,0.9]],[0.8,0.1,0.02,1.]));
        p.push(triangle([[1.,0.,0.8],[67.,13.,0.9],[4.,47.,0.86]],[0.2,0.1,0.06,0.5]));
        p
    }
    fn native(p:&RasterPlan,n:u32,cancelled:&dyn Fn()->bool)->Result<crate::gpu_frame::GpuFrame>{
        raster_frame_reflection_view(67,53,n,TriangleView::Plan(p),0,&[],&[],&[],&[],&[],&[],
            crate::document::Time::new(0,1).unwrap(),32,true,&[],None,false,None,&[],&[],None,None,None,cancelled)
    }
    #[test]
    fn bounded_shader_only_adds_global_offset(){
        let src=bounded_scene_shader_source().unwrap();assert!(src.contains("local_id.xy+batch_origin.xy"));
        assert!(src.contains("let index=id.y*data[0]+id.x;"));
        let stock=include_str!("../shaders/scene.wgsl");assert!(!stock.contains("batch_origin"));
    }
    #[test]
    #[ignore="native GPU: exact non-multiple-of-eight extent, coverage/depth/alpha, cancellation then next exact frame"]
    fn bounded_native_global_coordinates_and_cancellation(){
        for n in [1,4,16] {
            let a=native(&plan(false),n,&||false).unwrap().readback_image().unwrap().pixels;
            let cap=crate::profile_capture::begin();
            let b=native(&plan(true),n,&||false).unwrap().readback_image().unwrap().pixels;
            let report=cap.finish_report();
            assert_eq!(a,b);assert!(a.iter().any(|p|p[3]>0.0&&p[3]<1.0));
            // Cancel between completed chunks, never return partially written
            // frame. Exactly two initial callback checks then first chunk.
            let calls=std::cell::Cell::new(0u32);
            let result=native(&plan(true),n,&||{let x=calls.get()+1;calls.set(x);x>=4});
            assert!(matches!(result,Err(ref e) if e.code=="RENDER_SUPERSEDED"));
            assert!(calls.get()>=4);
            let after=native(&plan(true),n,&||false).unwrap().readback_image().unwrap().pixels;
            assert_eq!(a,after);
            let _=report;
        }
    }
}


#[cfg(test)]
#[test]
fn native_sss_shader_variant_uses_only_actual_primary_or_secondary_payload(){
    let mut t=Triangle{packet:[[0.;4];72],wire_edges:0,bounds:[0;4]};
    let mut reflected=crate::ray_scene::ReflectionTriangle::new([[0.;3];3],crate::ray_scene::ReflectionMaterial::unlit([1.;3],false));
    assert!(!has_optical_payload(TriangleView::Flat(std::slice::from_ref(&t)),std::slice::from_ref(&reflected)));
    t.packet[63][3]=1.;assert!(has_optical_payload(TriangleView::Flat(std::slice::from_ref(&t)),&[]));
    t.packet[63][3]=0.;reflected.optical_info=Some([0.,1.,1.,1.]);assert!(has_optical_payload(TriangleView::Flat(&[]),std::slice::from_ref(&reflected)));
    assert!(!scene_shader_source(false).contains("let optical=vec4<f32>(triangle_vector(base,59u).zw"));
    assert!(scene_shader_source(true).contains("let optical=vec4<f32>(triangle_vector(base,59u).zw"));
    let legacy=crate::gpu_scene_wavefront::visibility_capture_source(bounded_scene_shader_source_variant(false).unwrap(),false).unwrap();
    assert!(!legacy.contains("&& triangle_vector(base,63u).w==0.0"));
    let optical=crate::gpu_scene_wavefront::visibility_capture_source(bounded_scene_shader_source_variant(true).unwrap(),true).unwrap();
    assert!(optical.contains("&& triangle_vector(base,63u).w==0.0"));
}

// Diagnostic qualification only. No normal production path can invoke these
// packet tests; actual wide allocation requires exclusive native GPU lease.
#[cfg(any(test,afs_wide_atlas_qualification))]
#[cfg_attr(test,test)]
pub fn wide_atlas_actual_packet_validation_cpu(){
    let count=MAX_EXACT_ATLAS_TEXELS+12;
    let offset=crate::gpu_atlas_address::encode(MAX_EXACT_ATLAS_TEXELS+3);
    let mut t=Triangle{packet:[[0.;4];72],wire_edges:0,bounds:[0,0,16,16]};
    t.packet[12]=[1.;4];t.packet[18]=[offset,2.,2.,1.];t.packet[20][0]=1.;
    let pack=|tri:&Triangle,wide:bool,count:usize|pack_scene_sections_view_addressing(
        16,16,1,TriangleView::Flat(std::slice::from_ref(tri)),count,&[],&[],&[],&[],&[],None,&[],wide);
    assert!(pack(&t,false,count).is_err());
    let(p,_,_,actual,_)=pack(&t,true,count).unwrap();assert_eq!(actual,count);
    assert!(p.windows(4).any(|b|b==offset.to_bits().to_le_bytes()),"encoded offset survives actual packed scene table");
    assert!(pack(&t,true,MAX_EXACT_ATLAS_TEXELS+7).is_err(),"mip end beyond atlas is refused");
    t.packet[18][0]=crate::gpu_atlas_address::encode(crate::gpu_atlas_address::MAX_INTEGER_TEXELS);
    assert!(pack(&t,true,crate::gpu_atlas_address::MAX_INTEGER_TEXELS).is_err(),"end overflow is refused");
    // The actual source ray/transparent-image caster path must use the
    // exact same address validator, never signed numeric cast.
    t.packet[18]=[0.;4];t.packet[20][0]=0.;
    let r=crate::ray_scene::ReflectionTriangle::new([[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]],crate::ray_scene::ReflectionMaterial::unlit([1.;3],false));
    let mut r=r;r.texture_info=[offset,2.,2.,1.];
    let c=||ImageCaster{triangle:[[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]],atlas:[offset,2.,2.],strength:0.5,second:false};
    assert!(pack_scene_sections_view_addressing(16,16,1,TriangleView::Flat(&[t.clone()]),count,&[],&[],&[c()],&[r.clone()],&[],None,&[],true).is_ok());
    assert!(pack_scene_sections_view_addressing(16,16,1,TriangleView::Flat(&[t]),MAX_EXACT_ATLAS_TEXELS+6,&[],&[],&[c()],&[r],&[],None,&[],true).is_err());
}

#[cfg(any(test,afs_wide_atlas_qualification))]
#[cfg_attr(test,test)]
#[cfg_attr(test,ignore="actual native Metal wide atlas >256MiB and F32 retained pixel parity")]
pub fn wide_atlas_actual_native_distinct_resources_and_high_odd_address(){
    use crate::gpu_mesh_textures::{self,Interpretation};
    std::env::set_var("AF_EXPERIMENT_STAGE_ATLAS_ACCOUNT","1");
    let gpu=crate::gpu_context::shared().unwrap();let limits=gpu.device.limits();
    eprintln!("actual wide atlas device storage {} buffer {} budget {}",limits.max_storage_buffer_binding_size,limits.max_buffer_size,crate::gpu_context::MAX_GPU_TRANSIENT_BYTES);
    let make=|w:u32,h:u32,seed:u8,role:Interpretation,mips:bool|{
        let img=image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(w,h,|x,y|{
            let a=(x.wrapping_mul(11)^y.wrapping_mul(7)) as u8;
            image::Rgba([seed.wrapping_add(a),80u8.wrapping_add(a/3),if role==Interpretation::NumericData{255}else{128},255])
        }));
        let decoded=crate::gpu_media::DecodedRaster::from_dynamic_image(&img,true).unwrap();
        Arc::new(gpu_mesh_textures::upload_decoded(&decoded,role,mips).unwrap())
    };
    let target=[make(128,128,41,Interpretation::Color,true),make(128,128,61,Interpretation::NumericData,true),make(128,128,120,Interpretation::NumericData,true)];
    let mips=target.each_ref().map(|t|t.mip_count()-1);
    let triangle=|offsets:[usize;3]|{
        let mut t=Triangle{packet:[[0.;4];72],wire_edges:0,bounds:[0,0,37,29]};
        for(i,p)in [[2.,2.,1.,0.],[35.,2.,1.,0.],[2.,27.,1.,0.]].into_iter().enumerate(){t.packet[i]=p;}
        for(i,p)in [[0.,0.,0.,0.],[1.,0.,0.,0.],[0.,1.,0.,0.]].into_iter().enumerate(){t.packet[3+i]=p;}
        t.packet[6]=[0.,0.,1.,0.];t.packet[13]=t.packet[6];t.packet[14]=t.packet[6];t.packet[7]=[0.5,0.5,10.,0.];
        t.packet[8]=[0.75,0.65,0.55,0.];t.packet[9]=[0.6,0.2,0.,1.];t.packet[10]=[1.,1.,1.,1.];t.packet[11]=[0.,0.,1.,0.1];
        t.packet[12]=[1.;4];t.packet[15]=[0.,0.,0.,0.];t.packet[16]=[1.,0.,0.,0.];t.packet[17]=[0.,1.,0.,0.];t.packet[19]=[1.,1.,0.,0.];
        t.packet[20]=[mips[0]as f32,1.,0.2,1.5];
        t.packet[59][0]=mips[1]as f32;t.packet[61][0]=mips[2]as f32;
        t.packet[62]=[1.,0.,0.,0.];t.packet[63]=[0.,1.,0.,0.];
        for(i,slot)in [18,58,60].into_iter().enumerate(){
            t.packet[slot]=[crate::gpu_atlas_address::encode(offsets[i]),128.,128.,1.];
        }
        t
    };
    let mut low=Vec::new();let mut low_offsets=[0usize;3];let mut n=0;
    for(i,t)in target.iter().enumerate(){low_offsets[i]=n;low.push(TextureAtlasCopy{offset:n,texture:t.clone()});n+=t.atlas_texel_count();}
    let render=|t:&Triangle,count,copies:&[TextureAtlasCopy]|raster_frame_reflection(37,29,4,std::slice::from_ref(t),count,&[],&[],&[],&[],&[],&[],crate::document::Time::new(0,1).unwrap(),32,true,copies,None,false,None,&[],&[]);
    std::env::remove_var("AF_EXPERIMENT_WIDE_ATLAS");
    let reference=render(&triangle(low_offsets),n,&low).unwrap().readback_image().unwrap();
    assert!(reference.pixels.iter().any(|p|p[3]>0.&&p[0]>0.));
    // Device admission remains an actual hard gate. Do not manufacture
    // a fake pass or allocate filler if this adapter cannot support it.
    std::env::remove_var("AF_EXPERIMENT_WIDE_ATLAS");
    assert!(max_scene_atlas_texels().unwrap()>MAX_EXACT_ATLAS_TEXELS+n+1,"device has no physically admitted headroom above legacy cap");
    let mut high=Vec::new();let mut n=0usize;
    for i in 0..16{
        let x=make(1024,1024,(i*11)as u8,Interpretation::NumericData,false);
        assert_eq!(x.atlas_texel_count(),1024*1024);high.push(TextureAtlasCopy{offset:n,texture:x});n+=1024*1024;
    }
    assert_eq!(n,MAX_EXACT_ATLAS_TEXELS);
    let one=make(1,1,9,Interpretation::NumericData,false);assert_eq!(one.atlas_texel_count(),1);high.push(TextureAtlasCopy{offset:n,texture:one});n+=1;
    let mut high_offsets=[0usize;3];
    for(i,t)in target.iter().enumerate(){high_offsets[i]=n;high.push(TextureAtlasCopy{offset:n,texture:t.clone()});n+=t.atlas_texel_count();}
    assert_eq!(high_offsets[0],MAX_EXACT_ATLAS_TEXELS+1);
    assert_ne!(high_offsets[0] as f32 as usize,high_offsets[0],"old float address would be wrong");
    std::env::set_var("AF_EXPERIMENT_WIDE_ATLAS","0");
    assert!(render(&triangle(high_offsets),n,&high).is_err(),"legacy cap must still refuse");
    std::env::remove_var("AF_EXPERIMENT_WIDE_ATLAS");
    let trace=crate::profile_capture::begin();let wide=render(&triangle(high_offsets),n,&high).unwrap().readback_image().unwrap();let profile=trace.finish_report();
    std::env::remove_var("AF_EXPERIMENT_WIDE_ATLAS");
    assert!(profile.counters.iter().any(|c|c.label=="3D exact wide atlas dispatch"&&c.sum==1));
    assert_eq!(reference.pixels.len(),wide.pixels.len());assert!(reference.pixels.iter().zip(&wide.pixels).all(|(a,b)|a.iter().zip(b).all(|(x,y)|x.to_bits()==y.to_bits())),"actual high-address native F32 RGBA/mips/maps changed");
    eprintln!("actual wide atlas {} texels {} bytes, high odd offset {}, native mapped color/Roughness/Normal mip parity exact",n,n*16,high_offsets[0]);
    let rect=crate::region_render::RegionRect::new(37,29,[5,3,23,21]).unwrap();
    let render_roi=||raster_frame_reflection_view(37,29,4,TriangleView::Flat(std::slice::from_ref(&triangle(high_offsets))),n,&[],&[],&[],&[],&[],&[],crate::document::Time::new(0,1).unwrap(),32,true,&high,None,false,None,&[],&[],None,None,Some(rect),&||false);
    let capture=crate::profile_capture::begin();let roi=render_roi().unwrap().readback_image().unwrap();let profile=capture.finish_report();
    assert_eq!((roi.width,roi.height),(18,18));
    let expected:Vec<_>=(3usize..21).flat_map(|y|wide.pixels[y*37+5..y*37+23].iter().copied()).collect();
    assert!(roi.pixels.iter().zip(&expected).all(|(a,b)|a.iter().zip(b).all(|(x,y)|x.to_bits()==y.to_bits())),"wide native original coordinate ROI crop differs");
    assert!(profile.counters.iter().any(|c|c.label=="3D exact wide atlas dispatch"&&c.sum==1));
    let count=|name|profile.counters.iter().find(|c|c.label==name).unwrap().sum;
    assert!(count("3D region actual completed shading workgroups")<count("3D region full-frame baseline workgroups"));
    assert!(roi.pixels.iter().any(|p|p[3]>0.&&p[0]>0.));
    eprintln!("actual wide original-coordinate ROI with high odd F32 color/data/normal and mips exact; {} actual vs {} full groups",count("3D region actual completed shading workgroups"),count("3D region full-frame baseline workgroups"));

    // Existing old live physical textures are adopted with real bytes,
    // deduplicated across target/low/high handles rather than force-evicted.
    let old_stage=StagedAtlas::begin(n).unwrap();
    assert_eq!(gpu.transient_usage_by_label().unwrap()["pressure adopted prior decoded sources"].current_bytes,n as u64*16);
    drop(old_stage);
    gpu.device.poll(wgpu::PollType::Wait{submission_index:None,timeout:Some(std::time::Duration::from_secs(30))}).unwrap();
    assert_eq!(gpu.transient_usage_by_label().unwrap().get("pressure adopted prior decoded sources").map_or(0,|v|v.current_bytes),0);
    drop(high);drop(low);drop(target);
    let baseline_budget=gpu.transient_usage().unwrap().0;
    // Same actual native scene with one staged producer at a time. Each
    // unique source's GPU object can become unreachable after its real fence.
    let mut staged=StagedAtlas::begin(n).unwrap();let mut offset=0;
    let target=[make(128,128,41,Interpretation::Color,true),make(128,128,61,Interpretation::NumericData,true),make(128,128,120,Interpretation::NumericData,true)];
    for i in 0..16{
        let x=make(1024,1024,(i*11)as u8,Interpretation::NumericData,false);
        assert!(gpu.transient_usage_by_label().unwrap()["pressure staged decoded source texture"].current_bytes>=x.atlas_texel_count() as u64*16);
        let weak=Arc::downgrade(&x);staged.pack(&x,offset).unwrap();offset+=x.atlas_texel_count();drop(x);
        assert!(weak.upgrade().is_none(),"staged source must not be held by copy list");
    }
    let one=make(1,1,9,Interpretation::NumericData,false);staged.pack(&one,offset).unwrap();offset+=1;drop(one);
    for x in &target{staged.pack(x,offset).unwrap();offset+=x.atlas_texel_count();}
    assert_eq!(offset,n);assert_eq!(staged.packed_texels,n);
    let cap=crate::profile_capture::begin();let out=raster_frame_reflection_view(37,29,4,TriangleView::Flat(std::slice::from_ref(&triangle(high_offsets))),n,&[],&[],&[],&[],&[],&[],
        crate::document::Time::new(0,1).unwrap(),32,true,&[],None,false,None,&[],&[],None,Some(&staged),None,&||false).unwrap().readback_image().unwrap();let report=cap.finish_report();
    assert!(out.pixels.iter().zip(&wide.pixels).all(|(a,b)|a.iter().zip(b).all(|(x,y)|x.to_bits()==y.to_bits())),"pressure staged atlas changed F32 native result");
    assert!(report.counters.iter().any(|c|c.label=="3D admission retained source texture bytes"&&c.sum==0));
    drop(staged);drop(target);
    gpu.device.poll(wgpu::PollType::Wait{submission_index:None,timeout:Some(std::time::Duration::from_secs(30))}).unwrap();
    assert_eq!(gpu.transient_usage().unwrap().0,baseline_budget,"all staged atlas, producer and scratch leases must drain");
    eprintln!("actual staged high atlas F32 parity; no all-producer source copy retention");
    // Separate two-physical-binding actual native proof. A real source begins
    // just below the physical 512MiB boundary and its mip chain crosses into
    // the minimally allocated tail. Later normal/data begin at odd indices
    // above 2^25. Original low-address oracle uses these exact target pixels.
    std::env::set_var("AF_EXPERIMENT_STAGE_ATLAS","1");
    std::env::set_var("AF_EXPERIMENT_PAGED_ATLAS","1");
    let boundary=(limits.max_storage_buffer_binding_size.min(limits.max_buffer_size)/16) as usize;
    assert_eq!(boundary,1<<25,"this specific device-capacity native fixture expects established 512MiB binding; smaller device refusal instead of fake proof");
    let first=boundary-16384+1;
    let target_texels=(0..=mips[0]).map(|level|((128u32>>level).max(1) as usize).pow(2)).sum::<usize>();
    let page_count=first+target_texels*3;
    assert!(max_scene_atlas_texels().unwrap()>=page_count);
    let mut staged=StagedAtlas::begin(page_count).unwrap();let mut offset=0;
    let target=[make(128,128,41,Interpretation::Color,true),make(128,128,61,Interpretation::NumericData,true),make(128,128,120,Interpretation::NumericData,true)];
    for i in 0..31{
        let x=make(1024,1024,(i*11)as u8,Interpretation::NumericData,false);
        staged.pack(&x,offset).unwrap();offset+=x.atlas_texel_count();drop(x);
    }
    let filler=make(1024,1008,11,Interpretation::NumericData,false);
    staged.pack(&filler,offset).unwrap();offset+=filler.atlas_texel_count();drop(filler);
    let one=make(1,1,9,Interpretation::NumericData,false);staged.pack(&one,offset).unwrap();offset+=1;drop(one);
    assert_eq!(offset,first);
    let mut offsets=[0;3];
    for(i,x)in target.iter().enumerate(){offsets[i]=offset;staged.pack(x,offset).unwrap();offset+=x.atlas_texel_count();}
    assert_eq!(offset,page_count);
    assert!(offsets[0]<boundary&&offsets[2]>boundary&&offsets[2]%2==1);
    assert!(staged.tail.is_some());
    let cap=crate::profile_capture::begin();let out=raster_frame_reflection_view(37,29,4,TriangleView::Flat(std::slice::from_ref(&triangle(offsets))),page_count,&[],&[],&[],&[],&[],&[],
        crate::document::Time::new(0,1).unwrap(),32,true,&[],None,false,None,&[],&[],None,Some(&staged),None,&||false).unwrap().readback_image().unwrap();let report=cap.finish_report();
    assert!(out.pixels.iter().zip(&reference.pixels).all(|(a,b)|a.iter().zip(b).all(|(x,y)|x.to_bits()==y.to_bits())),"two-page high odd mapped and crossing source mip native F32 differs");
    assert!(report.counters.iter().any(|c|c.label=="3D actual exact paged atlas dispatch"&&c.sum==1));
    assert!(report.counters.iter().any(|c|c.label=="3D admission retained source texture bytes"&&c.sum==0));
    eprintln!("actual >512MiB two-page F32 source atlas, crossing map at {}, odd high map at {}, exact raw; admitted bytes {}",offsets[0],offsets[2],staged.actual_bytes());
    drop(staged);drop(target);
    gpu.device.poll(wgpu::PollType::Wait{submission_index:None,timeout:Some(std::time::Duration::from_secs(30))}).unwrap();
    assert_eq!(gpu.transient_usage().unwrap().0,baseline_budget,"paged and producer reservations fully drained");
    std::env::remove_var("AF_EXPERIMENT_STAGE_ATLAS");std::env::remove_var("AF_EXPERIMENT_PAGED_ATLAS");std::env::remove_var("AF_EXPERIMENT_STAGE_ATLAS_ACCOUNT");


}

/// Native proof: retain the original scene packet shape while addressing
/// opaque counts across the old 16-bit boundary. Test is compiled only for
/// the explicit qualification executable or ordinary native test builds.
#[cfg(any(test,afs_wide_world_qualification))]
#[cfg_attr(test,test)]
pub fn wide_world_caster_native_packet_cpu(){
    use crate::scene_lights::{MAX_OPAQUE_SHADOW_TRIANGLES,MAX_SECONDARY_RAY_TRIANGLES};
    for n in [0usize,65534,65535,65536,65537,131073,MAX_OPAQUE_SHADOW_TRIANGLES]{
        let mut flags=4|256|512|1024|2048|4096|8192|16384|32768;
        let old=flags;let mut packed=SHADOW_BVH_FLAG|(3<<16)|0x40000000|0x80000000;
        let old_packed=packed;
        set_opaque_header_count(&mut flags,&mut packed,n).unwrap();
        assert_eq!(flags&0xffff,old);assert_eq!(packed&0xffff0000,old_packed);
        assert_eq!(opaque_header_count(flags,packed),n as u32);
        if n<=65535{assert_eq!(flags,old);assert_eq!(packed,old_packed|n as u32);}
    }
    assert!(set_opaque_header_count(&mut 0,&mut 0,MAX_OPAQUE_SHADOW_TRIANGLES+1).is_err());
    assert!(expanded_world_packet_fits(65536,65536,1,0));
    assert!(!expanded_world_packet_fits(usize::MAX,0,0,0));
    assert!(!expanded_world_packet_fits(65536,MAX_SECONDARY_RAY_TRIANGLES,1,usize::MAX));
    let n=65_537usize;
    let casters:Vec<_>=(0..n).map(|i|{let x=i as f64;[[x,-1.,0.],[x,1.,0.],[x,0.,1.]]}).collect();
    let transparent=crate::scene_lights::TransparentOccluder{triangle:casters[0],transmission:0.75,color:[1.;3]};
    let background=[[0.125,0.25,0.5,1.]];
    let (prefix,suffix,_,_,_)=pack_scene_sections_view_mode(1,1,1,TriangleView::Flat(&[]),0,&casters,&[transparent],&[],&[],&background,None,&[]).unwrap();
    let word=|p:&[u8],i:usize|u32::from_le_bytes(p[i*4..i*4+4].try_into().unwrap());
    assert_eq!(opaque_header_count(word(&prefix,4),word(&prefix,7)),n as u32);
    assert_eq!((word(&prefix,7)>>16)&8191,1);
    let tree=n*12+16;let count=word(&suffix,tree+3)as usize;
    let mut seen=vec![false;n];let mut indexed=vec![false;n];let mut high_leaf=false;
    for i in 0..count{
        let at=tree+i*12;let first=word(&suffix,at+7)as usize;let size=word(&suffix,at+8)as usize;
        assert!((i+1..=count).contains(&(word(&suffix,at+3)as usize)));
        for j in first..first+size{assert!(!std::mem::replace(&mut seen[j],true));let x=f32::from_bits(word(&suffix,j*12))as usize;assert!(!std::mem::replace(&mut indexed[x],true));high_leaf|=j>=65536;}
    }
    assert!(high_leaf&&seen.into_iter().all(|v|v)&&indexed.into_iter().all(|v|v));
    assert_eq!(word(&suffix,n*12+12),0.75f32.to_bits());
    assert_eq!((0..4).map(|i|word(&suffix,tree+count*12+i)).collect::<Vec<_>>(),background[0].map(f32::to_bits));
    eprintln!("native wide world packet: {n} opaque, {count} nodes; all high-index records visited; {} bytes",prefix.len()+suffix.len());
}

/// Actual resident Metal dispatch, not a synthetic CPU ray oracle. A single
/// receiver sees one real blocker/transparent/secondary hit; >65k remote
/// filler faces are outside all rays. A low-count reference must match.
#[cfg(any(test,afs_wide_world_qualification))]
#[cfg_attr(test,test)]
#[cfg_attr(test,ignore="exclusive native Metal expanded world proof")]
pub fn wide_world_caster_actual_native_shadow_ao_transparent_secondary(){
    use crate::ray_scene::{ReflectionMaterial,ReflectionTriangle};
    let gpu=crate::gpu_context::shared().unwrap();let limits=gpu.device.limits();
    eprintln!("native wide world device storage {} max buffer {} transient {}",limits.max_storage_buffer_binding_size,limits.max_buffer_size,crate::gpu_context::MAX_GPU_TRANSIENT_BYTES);
    let filler=(0..65_536usize).map(|i|{let x=-10.-i as f64;[[x,-1.,1.],[x+0.25,-1.,1.],[x,1.,1.]]}).collect::<Vec<_>>();
    let blocker=[[-100.,-100.,1.],[100.,-100.,1.],[0.,100.,1.]];
    let mut t=Triangle{packet:[[0.;4];72],wire_edges:0,bounds:[0,0,37,29]};
    for(i,p)in [[2.,2.,1.,0.],[35.,2.,1.,0.],[2.,27.,1.,0.]].into_iter().enumerate(){t.packet[i]=p;}
    for(i,p)in [[0.,0.,0.,0.],[1.,0.,0.,0.],[0.,1.,0.,0.]].into_iter().enumerate(){t.packet[3+i]=p;}
    t.packet[6]=[0.,0.,1.,0.];t.packet[13]=t.packet[6];t.packet[14]=t.packet[6];t.packet[7]=[0.5,0.5,10.,0.];
    t.packet[8]=[0.75,0.65,0.55,0.];t.packet[9]=[0.6,0.,0.,1.];t.packet[10]=[0.,0.,0.,0.];t.packet[11]=[0.,0.,1.,0.1];
    t.packet[12]=[1.;4];t.packet[23][0]=1.;t.packet[24]=[0.,0.,1.,0.];t.packet[25]=[1.,1.,1.,1.];t.packet[26]=[1.,1.,0.01,0.];
    let time=crate::document::Time::new(0,1).unwrap();
    let render=|t:&Triangle,o:&[crate::scene_lights::Occluder],tr:&[crate::scene_lights::TransparentOccluder],r:&[ReflectionTriangle]|{
        raster_frame_reflection(37,29,4,std::slice::from_ref(t),0,&[],o,tr,&[],r,&[],time,32,true,&[],None,false,None,&[],&[]).unwrap().readback_image().unwrap().pixels
    };
    let clear=render(&t,&[],&[],&[]);
    let shadow=render(&t,&[blocker],&[],&[]);
    assert_ne!(clear,shadow,"real direct shadow witness");
    assert_eq!(render(&t,&filler,&[],&[]),clear);
    let mut many=filler.clone();many.push(blocker);
    assert_eq!(render(&t,&many,&[],&[]),shadow);
    let tr=crate::scene_lights::TransparentOccluder{triangle:blocker,transmission:0.25,color:[1.,0.7,0.4]};
    let tinted=render(&t,&[],std::slice::from_ref(&tr),&[]);
    assert_ne!(tinted,clear);assert_ne!(tinted,shadow);
    assert_eq!(render(&t,&filler,&[tr],&[]),tinted);
    let mut ao=t.clone();ao.packet[23]=[0.,5.,4.,0.];ao.packet[11][3]=1.;
    let open=render(&ao,&[],&[],&[]);let occluded=render(&ao,&[blocker],&[],&[]);
    assert_ne!(open,occluded,"real AO witness");
    assert_eq!(render(&ao,&many,&[],&[]),occluded);
    let mut mirror=t.clone();mirror.packet[23]=[0.,0.,0.,1.];mirror.packet[9]=[0.05,1.,0.,1.];mirror.packet[11][3]=0.;
    let emissive=ReflectionMaterial::unlit([0.9,0.05,0.01],false);
    let target=ReflectionTriangle::new(blocker,emissive);
    let reflected=render(&mirror,&[],&[],std::slice::from_ref(&target));
    assert_ne!(reflected,render(&mirror,&[],&[],&[]),"actual secondary reflection witness");
    let mut ray_filler=filler.iter().map(|p|ReflectionTriangle::new(*p,ReflectionMaterial::unlit([0.05,0.9,0.1],false))).collect::<Vec<_>>();
    ray_filler.push(target);
    assert_eq!(render(&mirror,&[],&[],&ray_filler),reflected);
    eprintln!("native 65,536/65,537 world direct/transparent/AO/secondary actual resident comparisons exact");
}


#[cfg(any(test,afs_decoded_adoption_qualification))]
#[cfg_attr(test,test)]
#[cfg_attr(test,ignore="exclusive native Metal pressure adoption/lifetime/concurrency proof")]
pub fn actual_native_pressure_adopts_held_decoded_sources_and_retires_after_real_fence(){
    use crate::gpu_mesh_textures::{self,Interpretation};
    use std::sync::atomic::{AtomicBool,Ordering};
    let gpu=crate::gpu_context::shared().unwrap();
    gpu_mesh_textures::purge();gpu.device.poll(wgpu::PollType::Wait{submission_index:None,timeout:Some(std::time::Duration::from_secs(5))}).unwrap();
    let make=|w,h,seed|crate::gpu_media::DecodedRaster::from_dynamic_image(&image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(w,h,|x,y|image::Rgba([seed,(x^y)as u8,70,255]))),true).unwrap();
    let decoded=make(64,64,31);
    let old=gpu_mesh_textures::upload_decoded_cached("pressure-old-held",&decoded,Interpretation::Color,true).unwrap();
    let duplicate=gpu_mesh_textures::upload_decoded_cached("pressure-old-held",&decoded,Interpretation::Color,true).unwrap();
    assert!(Arc::ptr_eq(&old,&duplicate));
    // Raw allocation outside the cache/wrapper lifetime must still be
    // adopted, never assumed freed merely because its wrapper went away.
    let outside=gpu_mesh_textures::upload_decoded(&make(32,32,69),Interpretation::NumericData,false).unwrap();
    let outside_bytes=outside.atlas_texel_count()as u64*16;let raw=outside.texture();drop(outside);
    let expected=old.atlas_texel_count()as u64*16+outside_bytes;
    let usage=||gpu.transient_usage_by_label().unwrap().get("pressure adopted prior decoded sources").map_or(0,|v|v.current_bytes);
    assert_eq!(usage(),0,"ordinary route remains uncharged");
    // Genuine ledger refusal: the guard represents existing admitted
    // reservation pressure, while old decoded native allocations are real.
    // A too-small remaining budget must not enter a stage or force eviction.
    let existing=gpu.transient_usage().unwrap().0;
    let pressure_bytes=crate::gpu_context::MAX_GPU_TRANSIENT_BYTES-existing-expected+1;
    let pressure=gpu.reserve_transient(pressure_bytes,"qualification occupied transient budget").unwrap();
    assert!(StagedAtlas::begin(16).is_err());
    gpu.device.poll(wgpu::PollType::Wait{submission_index:None,timeout:Some(std::time::Duration::from_secs(5))}).unwrap();
    assert!(!staged_atlas_active());assert_eq!(usage(),0);
    drop(pressure);
    let count=old.atlas_texel_count();
    let mut stage=StagedAtlas::begin(count).unwrap();
    assert_eq!(usage(),expected,"all unique live prior mip bytes charged once");
    // Existing native cached wrapper remains usable without re-decoding
    // or replacing it while the stage borrows the same physical source.
    let current=gpu_mesh_textures::upload_decoded_cached("pressure-old-held",&decoded,Interpretation::Color,true).unwrap();
    assert!(Arc::ptr_eq(&old,&current));
    stage.pack(&current,0).unwrap();
    // Actual competing render worker waits without holding the GPU mutex;
    // revoke/cancel must be observed before it enters a native submission.
    let cancelled=Arc::new(AtomicBool::new(false));let child=cancelled.clone();
    let(cancel_tx,cancel_rx)=std::sync::mpsc::channel();
    let worker=std::thread::spawn(move||{
        cancel_tx.send(()).unwrap();
        let err=match scene_gpu_admission(false,&||child.load(Ordering::Acquire)){Ok(_)=>panic!("ordinary scene admitted during pressure stage"),Err(e)=>e};
        assert_eq!(err.code,"RENDER_SUPERSEDED");
    });
    cancel_rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(15));cancelled.store(true,Ordering::Release);worker.join().unwrap();
    // A second actual noncancelled worker should render after the stage,
    // not fail transient 'exclusive pressure' or steal its GPU resources.
    let(done_tx,done_rx)=std::sync::mpsc::channel();
    let waiter=std::thread::spawn(move||{
        let mut t=Triangle{packet:[[0.;4];72],wire_edges:0,bounds:[0,0,4,4]};
        t.packet[0]=[0.,0.,1.,0.];t.packet[1]=[4.,0.,1.,0.];t.packet[2]=[0.,4.,1.,0.];t.packet[12]=[0.2,0.4,0.6,1.];
        let frame=raster_frame_reflection(4,4,1,&[t],0,&[],&[],&[],&[],&[],&[],crate::document::Time::new(0,1).unwrap(),32,true,&[],None,false,None,&[],&[]).unwrap();
        let pixels=frame.readback_image().unwrap().pixels;
        assert!(pixels.iter().any(|p|p[3]>0.9));done_tx.send(()).unwrap();
    });
    assert!(matches!(done_rx.recv_timeout(std::time::Duration::from_millis(30)),Err(std::sync::mpsc::RecvTimeoutError::Timeout)));
    drop(stage);
    done_rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();waiter.join().unwrap();
    gpu.device.poll(wgpu::PollType::Wait{submission_index:None,timeout:Some(std::time::Duration::from_secs(5))}).unwrap();
    assert_eq!(usage(),0,"adoption retires after real completion while external raw refs still held");
    // Same external holders survive; next stage re-adopts exactly once.
    let again=StagedAtlas::begin(count).unwrap();assert_eq!(usage(),expected);drop(again);
    gpu.device.poll(wgpu::PollType::Wait{submission_index:None,timeout:Some(std::time::Duration::from_secs(5))}).unwrap();assert_eq!(usage(),0);
    drop(raw);drop(current);drop(duplicate);drop(old);gpu_mesh_textures::purge();
    eprintln!("actual native held cached+raw decoded sources adopted {expected} bytes; quota refusal, cancellable wait, real subsequent native dispatch, completion and repeat exact");
}



#[cfg(any(test,afs_independent_scene_bindings_qualification))]
#[cfg_attr(test,test)]
pub fn independent_scene_binding_admission_cpu(){
    let mib=1024*1024u64;
    let limits=wgpu::Limits{max_storage_buffer_binding_size:512*mib,max_buffer_size:1024*mib,..Default::default()};
    assert!(check_resident_scene_allocations(&limits,96*mib,448*mib,None,32*mib,32*mib,32*mib,32*mib).is_ok());
    assert!(scene_working_set_fits(544*mib,320*mib,32*mib,32*mib,1024*mib));
    assert!(!scene_working_set_fits(544*mib,480*mib,32*mib,32*mib,1024*mib));
    for (path,result) in [
        ("scene3d.input",check_resident_scene_allocations(&limits,512*mib+16,16,None,16,16,16,16)),
        ("scene3d.atlas",check_resident_scene_allocations(&limits,16,512*mib+16,None,16,16,16,16)),
        ("scene3d.atlas_tail",check_resident_scene_allocations(&limits,16,512*mib,Some(512*mib+16),16,16,16,16)),
        ("scene3d.guide",check_resident_scene_allocations(&limits,16,16,None,16,16,512*mib+16,16)),
    ]{
        let e=result.unwrap_err();assert_eq!(e.code,"GPU_SCENE_STORAGE_BINDING");assert_eq!(e.path,path);
        assert!(e.message.contains(&(512*mib+16).to_string())&&e.message.contains(&(512*mib).to_string()));
    }
    assert!(check_scene_allocation("scene3d.readback",768*mib,false,&limits).is_ok());
    let e=check_scene_allocation("scene3d.readback",1024*mib+16,false,&limits).unwrap_err();assert_eq!(e.code,"GPU_SCENE_BUFFER_LIMIT");
    // Inline legacy really is one combined binding and must still refuse.
    assert!(check_scene_allocation("scene3d.inline_input",544*mib,true,&limits).is_err());
}

#[cfg(any(test,afs_independent_scene_bindings_qualification))]
#[cfg_attr(test,test)]
#[cfg_attr(test,ignore="real Metal independent scene and full-size resident atlas bindings")]
pub fn actual_native_independent_scene_and_atlas_storage_bindings(){
    let gpu=crate::gpu_context::shared().unwrap();let limits=gpu.device.limits();
    let cap=(limits.max_storage_buffer_binding_size.min(limits.max_buffer_size)/16) as usize;
    assert_eq!(cap,1<<25,"actual fixture expects established 512MiB binding");
    assert!(max_scene_atlas_texels().unwrap()>=cap);
    let tri=|offset:usize|{
        let mut t=Triangle{packet:[[0.;4];72],wire_edges:0,bounds:[0,0,37,29]};
        for(i,p)in [[2.,2.,1.,0.],[35.,2.,1.,0.],[2.,27.,1.,0.]].into_iter().enumerate(){t.packet[i]=p;}
        for(i,p)in [[0.,0.,0.,0.],[1.,0.,0.,0.],[0.,1.,0.,0.]].into_iter().enumerate(){t.packet[3+i]=p;}
        t.packet[6]=[0.,0.,1.,0.];t.packet[13]=t.packet[6];t.packet[14]=t.packet[6];t.packet[7]=[0.5,0.5,10.,0.];
        t.packet[8]=[0.75,0.65,0.55,0.];t.packet[9]=[0.6,0.2,0.,1.];t.packet[10]=[1.;4];t.packet[11]=[0.,0.,1.,0.1];
        t.packet[12]=[1.;4];t.packet[16]=[1.,0.,0.,0.];t.packet[17]=[0.,1.,0.,0.];t.packet[19]=[1.,1.,0.,0.];
        t.packet[18]=[crate::gpu_atlas_address::encode(offset),1.,1.,1.];
        t.packet[62]=[1.,0.,0.,0.];t.packet[63]=[0.,1.,0.,0.];t
    };
    let render=|count,offset|{
        let texels=[CpuTextureAtlasCopy{offset,pixels:vec![[0.35,0.6,0.15,1.]]}];
        raster_frame_reflection(37,29,4,&[tri(offset)],count,&texels,&[],&[],&[],&[],&[],crate::document::Time::new(0,1).unwrap(),32,true,&[],None,false,None,&[],&[]).unwrap().readback_image().unwrap()
    };
    let small=render(1,0);
    let trace=crate::profile_capture::begin();let large=render(cap,cap-1);let receipt=trace.finish_report();
    let metric=|label:&str|receipt.counters.iter().find(|c|c.label==label).unwrap().sum;
    let input=metric("3D admission input bytes");let atlas=metric("3D admission atlas bytes");
    assert_eq!(atlas,limits.max_storage_buffer_binding_size);
    assert!(input>0&&input+atlas>limits.max_storage_buffer_binding_size);
    assert!(small.pixels.iter().any(|p|p[3]>0.&&p[0]>0.));
    assert!(small.pixels.iter().zip(&large.pixels).all(|(a,b)|a.iter().zip(b).all(|(x,y)|x.to_bits()==y.to_bits())));
    assert!(receipt.counters.iter().any(|c|c.label=="3D exact wide atlas dispatch"&&c.sum==1));
    eprintln!("native independent binding raw exact, input {input}, atlas {atlas}, old false total {}, max binding {}",input+atlas,limits.max_storage_buffer_binding_size);
    purge();
}


/// Expanded raster addressing qualification: no new production shader
/// entry point or document switch. Use the existing packet and native
/// renderer with actual >65k logical record IDs and original draw order.
#[cfg(any(test,afs_wide_visible_qualification))]
#[cfg_attr(test,test)]
pub fn wide_visible_raster_packet_cpu(){
    crate::gpu_local_raster::expanded_local_preflight_preserves_full_width_source_and_checked_limits();
    // Actual uncached local placement is valid only over the exact
    // native projected records; one ordinary record or overlapping
    // cache/raster range cannot be written by the indexed producer.
    let source=crate::gpu_local_raster::Source{geometry:std::sync::Arc::new((vec![[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]],vec![[0usize,1,2];2])),imported_normals:None};
    let rows=[[1.,0.,0.,0.],[0.,1.,0.,0.],[0.,0.,1.,0.]];
    let mut plan=crate::gpu_local_raster::Plan::default();plan.add(&source,0..2,rows,rows).unwrap();
    let mut projected=Triangle{packet:[[0.;4];72],wire_edges:0,bounds:[0;4]};projected.packet[71][3]=1.;
    let good=vec![projected.clone(),projected.clone(),projected.clone()];
    assert!(validate_local_projected_ranges(TriangleView::Flat(&good),&[],&plan).is_ok());
    assert!(validate_local_projected_ranges(TriangleView::Flat(&good),&[StaticFaceRange{start:1,count:2,token:0}],&plan).is_err());
    let mut invalid=good.clone();invalid[1].packet[71][3]=0.;
    assert!(validate_local_projected_ranges(TriangleView::Flat(&invalid),&[],&plan).is_err());
    plan.add(&source,1..3,rows,rows).unwrap();
    assert!(validate_local_projected_ranges(TriangleView::Flat(&good),&[],&plan).is_err());

    assert!(expanded_raster_fits(65_537));
    assert!(expanded_raster_fits(MAX_VISIBLE_RASTER_TRIANGLES));
    assert!(!expanded_raster_fits(MAX_VISIBLE_RASTER_TRIANGLES+1));
    assert!(!expanded_raster_fits(usize::MAX));
    let t=|i:usize|{
        let mut t=Triangle{packet:[[0.;4];72],wire_edges:0,bounds:[0,0,1,1]};
        t.packet[0]=[0.,0.,1.,0.];t.packet[1]=[1.,0.,1.,0.];t.packet[2]=[0.,1.,1.,0.];
        t.packet[12]=[0.25,0.5,0.75,1.];t.packet[12][0]=(i%1024)as f32/1024.;t
    };
    let n=100_001usize;let triangles=(0..n).map(t).collect::<Vec<_>>();
    let (prefix,suffix,_,_,_)=pack_scene_sections_view_mode(1,1,1,TriangleView::Flat(&triangles),0,&[],&[],&[],&[],&[],None,&[]).unwrap();
    assert!(suffix.is_empty());
    let word=|i:usize|u32::from_le_bytes(prefix[i*4..i*4+4].try_into().unwrap());
    let first=word(8)as usize;let end=word(9)as usize;let start=word(3)as usize;
    assert_eq!(end-first,n);assert_eq!(word(start),n as u32);
    for i in 0..n{assert_eq!(word(first+i),i as u32);}
    assert!(word(start+4+(n-1)*TRIANGLE_WORDS)<prefix.len()as u32/4);
    assert!(word(start+5+(n-1)*TRIANGLE_WORDS)<prefix.len()as u32/4);
    eprintln!("wide visible packet: {n} original ordered u32 records, {} bytes",prefix.len());
}

#[cfg(any(test,afs_wide_visible_qualification))]
#[cfg_attr(test,test)]
#[cfg_attr(test,ignore="exclusive native Metal expanded visible proof")]
pub fn wide_visible_raster_actual_native_high_ids_and_order(){
    let gpu=crate::gpu_context::shared().unwrap();let limits=gpu.device.limits();
    eprintln!("native visible raster adapter binding {} buffer {}",limits.max_storage_buffer_binding_size,limits.max_buffer_size);
    let (w,h)=(384u32,288u32);
    let n=100_352usize;
    let t=|i:usize|{
        let x=(i%w as usize)as f32;let y=(i/w as usize)as f32;
        let mut t=Triangle{packet:[[0.;4];72],wire_edges:0,bounds:[x as usize,y as usize,x as usize+1,y as usize+1]};
        // Full center sample inside a nondegenerate triangle. Each record
        // owns one distinct pixel except final intentional depth tie.
        t.packet[0]=[x,y,1.,0.];t.packet[1]=[x+1.5,y,1.,0.];t.packet[2]=[x,y+1.5,1.,0.];
        t.packet[12]=if i<65_536{[0.25,0.5,0.75,1.]}else{[0.75,0.25,0.1,1.]};
        t
    };
    let mut triangles=(0..n).map(t).collect::<Vec<_>>();
    let mut tie=t(0);tie.packet[12]=[0.9,0.1,0.8,1.];triangles.push(tie);
    let render=|v:&[Triangle]|raster_frame_reflection(w,h,1,v,0,&[],&[],&[],&[],&[],&[],crate::document::Time::new(0,1).unwrap(),32,true,&[],None,false,None,&[],&[]).unwrap().readback_image().unwrap().pixels;
    let wide=render(&triangles);
    let early=render(&triangles[..65_536]);
    let late=render(&triangles[65_536..n]);
    let tie_only=render(&[t(0),triangles[n].clone()]);
    assert_eq!(wide[0],tie_only[0],"actual equal-depth winner retained across high record ordinal");
    for i in 1..wide.len(){
        let expected=if i<65_536{early[i]}else{late[i]};
        assert_eq!(wide[i],expected,"actual high index {i}");
    }
    assert!(wide[100_000][3]>0.9,"actual high raster record is visible");
    assert_ne!(wide[100_000],wide[1000],"high records retain their actual color");
    eprintln!("actual native {n}+1 visible records, exact partition reference and high-index depth tie");
}

#[cfg(test)]
#[test]
fn native_residual_shader_variants_are_payload_selected_and_exact_legacy(){
    let hex=|s:&str|crate::particle_bake::sha256(s.as_bytes()).iter().map(|x|format!("{x:02x}")).collect::<String>();
    assert_eq!(hex(scene_shader_source(false)),"e78c68c686d8a29bb582ca893990233cc32a901de0fe20da994d6a2ba9950062");
    assert_eq!(hex(scene_shader_source(true)),"630a50e0040bb4f600acf9f697e000318ff54b98cc830140e75f4bf56f79c97e");
    let mut t=Triangle{packet:[[0.;4];72],wire_edges:0,bounds:[0;4]};
    let mut reflected=crate::ray_scene::ReflectionTriangle::new([[0.;3];3],crate::ray_scene::ReflectionMaterial::unlit([1.;3],false));
    let selected=|t:&Triangle,r:&crate::ray_scene::ReflectionTriangle|has_residual_bump_payload(TriangleView::Flat(std::slice::from_ref(t)),std::slice::from_ref(r));
    assert!(!selected(&t,&reflected));
    // Old Bump or unrelated emissive blue does not enroll the new kernel.
    t.packet[61][1]=2.; assert!(!selected(&t,&reflected));
    t.packet[69]=[1.,1.,1.,0.]; assert!(!selected(&t,&reflected),"legacy white emission tint is not residual evidence");
    t.packet[63][3]= -2.; assert!(selected(&t,&reflected));
    t.packet[63][3]=0.;t.packet[61][1]=0.; assert!(!selected(&t,&reflected));
    t.packet[18][3]=crate::triplanar::TAG;t.packet[63][3]= -1.;
    assert!(selected(&t,&reflected));
    t.packet[63][3]=0.; assert!(!selected(&t,&reflected));
    reflected.mapped=Some(std::sync::Arc::new(crate::ray_scene::MappedRay{
        normal_info:[0.;4],data_info:[0.,1.,1.,1.],tangent:[[1.,0.,0.],[0.,1.,0.]],
        has_basis:true,bump:[1.,1.,1.],residual:[0.;2],cavity:0.,cpu_normal:None,cpu_data:None,
    }));
    assert!(!has_residual_bump_payload(TriangleView::Flat(&[]),std::slice::from_ref(&reflected)));
    std::sync::Arc::make_mut(reflected.mapped.as_mut().unwrap()).residual=[0.125,0.];
    assert!(has_residual_bump_payload(TriangleView::Flat(&[]),std::slice::from_ref(&reflected)));
    reflected.mapped=None;
    reflected.triplanar=Some(std::sync::Arc::new(crate::ray_scene::TriplanarRay{
        cavity:0.,normal:None,local:[[0.;4];3],data_info:[0.,1.,1.,1.],cpu_data:None,
        bump:[0.;3],realized:[0.;3],
    }));
    assert!(!has_residual_bump_payload(TriangleView::Flat(&[]),std::slice::from_ref(&reflected)));
    std::sync::Arc::make_mut(reflected.triplanar.as_mut().unwrap()).bump=[1.,1.,1.];
    assert!(has_residual_bump_payload(TriangleView::Flat(&[]),std::slice::from_ref(&reflected)));
    // Test normal and actual bounded and wide-address rewrite entry points.
    // The wide and ring/capture transforms must use the selected source too.
    let validate=|source:&str|{
        let module=wgpu::naga::front::wgsl::parse_str(source).unwrap();
        wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(),wgpu::naga::valid::Capabilities::all()).validate(&module).unwrap();
    };
    for optical in [false,true]{
        for residual in [false,true]{
            let base=scene_shader_source_variant(optical,residual);
            assert_eq!(base.contains("fn tri_bump_metric"),residual);
            validate(base);
            let bounded=bounded_scene_shader_source_full_variant(optical,residual).unwrap();
            validate(&bounded);
            validate(&crate::gpu_atlas_address::shader_source(bounded.clone()).unwrap());
            validate(&crate::gpu_scene_wavefront::ring_stock_source(&bounded).unwrap());
            let capture=crate::gpu_scene_wavefront::shader_source(bounded.clone(),true).unwrap();
            validate(&capture);
            validate(&crate::gpu_scene_wavefront::visibility_capture_source(capture.clone(),optical).unwrap());
            validate(&crate::gpu_scene_wavefront::recompose_source(bounded).unwrap());
        }
    }
}
