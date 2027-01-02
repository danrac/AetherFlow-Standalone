//! A shared perspective camera and depth buffer for contiguous 3D layer groups.
use crate::{
    document::{Document, Layer, Time},
    evaluate, render, Result,
};

#[cfg(test)]
#[derive(Clone)]
struct MainTriangleTrace {
    layer_id: String,
    world: [[f64; 3]; 3],
    camera: [[f64; 3]; 3],
    screen: [[f64; 3]; 3],
    normals: [[f64; 3]; 3],
    rgba: [f32; 4],
    material: [f32; 8],
    height_uvs: Option<[[f64; 2]; 3]>,
    height_samples: Option<[f32; 3]>,
}

#[cfg(test)]
thread_local! {
    static MAIN_TRIANGLE_TRACE: std::cell::RefCell<Option<Vec<MainTriangleTrace>>> = const { std::cell::RefCell::new(None) };
    static CPU_TRANSMISSION_BACKGROUND_PIXELS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CPU_TRANSMISSION_TRACE_TARGET: std::cell::Cell<Option<(usize, usize)>> = const { std::cell::Cell::new(None) };
    static CPU_TRANSMISSION_TRACE: std::cell::RefCell<Option<Vec<CpuTransmissionSampleTrace>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
#[derive(Clone, Debug)]
struct CpuTransmissionSampleTrace {
    layer_id: String,
    sample: usize,
    face_index: usize,
    depth: f64,
    screen_point: [f64; 2],
    normal: [f64; 3],
    ior: f64,
    sample_position: [f64; 2],
    sampled_background: [f64; 4],
    transmitted_rgb: Option<[f64; 3]>,
}

#[cfg(test)]
fn set_cpu_transmission_trace_pixel(x: usize, y: usize) {
    CPU_TRANSMISSION_TRACE_TARGET.with(|target| target.set(Some((x, y))));
    CPU_TRANSMISSION_TRACE.with(|trace| *trace.borrow_mut() = Some(Vec::new()));
}

#[cfg(test)]
fn take_cpu_transmission_trace() -> Vec<CpuTransmissionSampleTrace> {
    CPU_TRANSMISSION_TRACE_TARGET.with(|target| target.set(None));
    CPU_TRANSMISSION_TRACE.with(|trace| trace.borrow_mut().take().unwrap_or_default())
}

#[cfg(test)]
fn screen_refraction_sample_trace(
    background: &[[f32; 4]],
    width: usize,
    height: usize,
    x: f64,
    y: f64,
    normal: [f64; 3],
    ior: f64,
) -> Option<([f64; 2], [f64; 4])> {
    if width == 0 || height == 0 || background.len() != width * height {
        return None;
    }
    let length = normal.iter().map(|v| v * v).sum::<f64>().sqrt();
    if !length.is_finite() || length <= 1e-9 || !ior.is_finite() {
        return None;
    }
    let n = normal.map(|v| v / length);
    let edge = (n[0] * n[0] + n[1] * n[1]).sqrt().min(1.);
    let clamped_ior = ior.clamp(1., 3.);
    let eta = ((clamped_ior - 1.) / clamped_ior).clamp(0., 2. / 3.);
    let distance = 12. * eta * edge;
    let sx = (x + n[0] * distance).clamp(0., (width - 1) as f64);
    let sy = (y + n[1] * distance).clamp(0., (height - 1) as f64);
    let x0 = sx.floor() as usize;
    let y0 = sy.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = sx - x0 as f64;
    let fy = sy - y0 as f64;
    let pixel = |px: usize, py: usize| background[py * width + px];
    let mut value = [0.; 4];
    for (channel, result) in value.iter_mut().enumerate() {
        let top =
            f64::from(pixel(x0, y0)[channel]) * (1. - fx) + f64::from(pixel(x1, y0)[channel]) * fx;
        let bottom =
            f64::from(pixel(x0, y1)[channel]) * (1. - fx) + f64::from(pixel(x1, y1)[channel]) * fx;
        *result = top * (1. - fy) + bottom * fy;
    }
    Some(([sx, sy], value))
}

#[cfg(test)]
pub(crate) fn take_cpu_transmission_background_pixels() -> usize {
    CPU_TRANSMISSION_BACKGROUND_PIXELS.with(|pixels| pixels.replace(0))
}

#[cfg(test)]
fn begin_main_triangle_trace() {
    MAIN_TRIANGLE_TRACE.with(|trace| *trace.borrow_mut() = Some(Vec::new()));
}

#[cfg(test)]
fn take_main_triangle_trace() -> Vec<MainTriangleTrace> {
    MAIN_TRIANGLE_TRACE.with(|trace| trace.borrow_mut().take().unwrap_or_default())
}

/// Sample the already-composited image behind a transmissive 3D group.
///
/// This is intentionally a bounded screen-space approximation: it refracts
/// the background entering the scene group, not geometry from the same group,
/// and it does not produce transparent shadows. Keeping this helper separate
/// makes the CPU/GPU admission boundary and its eventual device implementation
/// explicit.
fn screen_refraction(
    background: &[[f32; 4]],
    width: usize,
    height: usize,
    x: f64,
    y: f64,
    normal: [f64; 3],
    ior: f64,
) -> Option<[f64; 3]> {
    if width == 0 || height == 0 || background.len() != width * height {
        return None;
    }
    let length = normal.iter().map(|v| v * v).sum::<f64>().sqrt();
    if !length.is_finite() || length <= 1e-9 || !ior.is_finite() {
        return None;
    }
    let n = normal.map(|v| v / length);
    let edge = (n[0] * n[0] + n[1] * n[1]).sqrt().min(1.);
    let clamped_ior = ior.clamp(1., 3.);
    let eta = ((clamped_ior - 1.) / clamped_ior).clamp(0., 2. / 3.);
    let distance = 12. * eta * edge;
    let sx = (x + n[0] * distance).clamp(0., (width - 1) as f64);
    let sy = (y + n[1] * distance).clamp(0., (height - 1) as f64);
    let x0 = sx.floor() as usize;
    let y0 = sy.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = sx - x0 as f64;
    let fy = sy - y0 as f64;
    let sample = |xx: usize, yy: usize| background[yy * width + xx];
    let mut value = [0.; 4];
    for (i, channel) in value.iter_mut().enumerate() {
        let top = sample(x0, y0)[i] as f64 * (1. - fx) + sample(x1, y0)[i] as f64 * fx;
        let bottom = sample(x0, y1)[i] as f64 * (1. - fx) + sample(x1, y1)[i] as f64 * fx;
        *channel = top * (1. - fy) + bottom * fy;
    }
    if value[3] <= 1e-6 {
        return None;
    }
    Some([
        value[0] / value[3],
        value[1] / value[3],
        value[2] / value[3],
    ])
}

// Reuse exact transformed indexed source positions independently of
// camera/time when evaluated transforms and source geometry are unchanged.
// Height refinement is still evaluated fresh after this base geometry.
static WORLD_VERTEX_EPOCH:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
struct CachedWorldVertices {
    epoch:u64,
    source:std::sync::Weak<crate::media::MeshGeometry>,
    key:Vec<u64>,
    vertices:Vec<[f64;3]>,
}
thread_local! {
    static WORLD_VERTICES:std::cell::RefCell<Vec<CachedWorldVertices>>=const{std::cell::RefCell::new(Vec::new())};
}
// Indexed source world positions/normals, UV identities, material state and
// shared lighting are independent of camera motion. Reuse the exact immutable
// prepared face templates; the projection dispatch consumes one camera record
// per eligible layer. Byte snapshots compare exact IEEE representations.
static GPU_FACE_TEMPLATE_TOKEN:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
struct GpuFaceTemplateCache {
    epoch:u64,
    token:u64,
    layer:String,
    key:Vec<u8>,
    uvs:Vec<Option<std::sync::Weak<crate::media::CornerUvs>>>,
    local_source:Option<crate::gpu_local_raster::WeakSource>,
    triangles:std::rc::Rc<Vec<crate::gpu_scene::Triangle>>,
}
thread_local! {
    static GPU_FACE_TEMPLATES:std::cell::RefCell<Vec<GpuFaceTemplateCache>>=const{std::cell::RefCell::new(Vec::new())};
}
const GPU_FACE_TEMPLATE_LIMIT:usize=96*1024*1024;
fn gpu_face_template_bytes(e:&GpuFaceTemplateCache)->usize{
    e.key.capacity()+e.triangles.capacity()*std::mem::size_of::<crate::gpu_scene::Triangle>()
}
fn raw_f64(key:&mut Vec<u8>,values:&[f64]){
    key.extend_from_slice(&values.len().to_ne_bytes());
    // Contiguous initialized scalar arrays; cache is process-local and never persisted.
    key.extend_from_slice(unsafe{std::slice::from_raw_parts(values.as_ptr().cast::<u8>(),std::mem::size_of_val(values))});
}
fn raw_usize(key:&mut Vec<u8>,values:&[usize]){
    key.extend_from_slice(&values.len().to_ne_bytes());
    key.extend_from_slice(unsafe{std::slice::from_raw_parts(values.as_ptr().cast::<u8>(),std::mem::size_of_val(values))});
}
fn raw_f32(key:&mut Vec<u8>,values:&[f32]){
    key.extend_from_slice(&values.len().to_ne_bytes());
    key.extend_from_slice(unsafe{std::slice::from_raw_parts(values.as_ptr().cast::<u8>(),std::mem::size_of_val(values))});
}
// Append into the caller's allocation directly: the previous cache hit
// cloned the entire immutable 72-vec4 face array then copied it again.
fn gpu_face_templates_append(
    layer:&str,key:&[u8],uvs:&[Option<std::sync::Arc<crate::media::CornerUvs>>],
    local_source:Option<&crate::gpu_local_raster::Source>,
    triangles:&mut crate::gpu_scene::RasterPlan,
)->crate::Result<Option<crate::gpu_scene::StaticFaceRange>> {
    let epoch=WORLD_VERTEX_EPOCH.load(std::sync::atomic::Ordering::SeqCst);
    GPU_FACE_TEMPLATES.with(|slot|{
        let mut entries=slot.borrow_mut();
        entries.retain(|e|e.epoch==epoch && e.local_source.as_ref().is_none_or(|s|s.alive()) && e.uvs.iter().all(|u|u.as_ref().is_none_or(|w|w.strong_count()>0)));
        let Some(index)=entries.iter().position(|e|e.layer==layer&&e.key==key&&e.uvs.len()==uvs.len()&&
            match (&e.local_source,local_source){(None,None)=>true,(Some(a),Some(b))=>a.matches(b),_=>false} &&
            e.uvs.iter().zip(uvs).all(|(a,b)|match(a,b){
                (None,None)=>true,
                (Some(w),Some(b))=>w.upgrade().is_some_and(|a|std::sync::Arc::ptr_eq(&a,b)),
                _=>false,
            }))else{return Ok(None);};
        let entry=entries.remove(index);
        let range=crate::gpu_scene::StaticFaceRange{start:triangles.len(),count:entry.triangles.len(),token:entry.token};
        if range.start.checked_add(range.count).is_none_or(|n|n>crate::gpu_scene::MAX_VISIBLE_RASTER_TRIANGLES) {
            entries.push(entry);
            return Err(crate::error("GPU_UNSUPPORTED","scene3d","GPU source template packet exceeds bounded visible raster triangle limit"));
        }
        triangles.append_shared(entry.triangles.clone());
        crate::profile_capture::count("3D GPU static face template cache hit",1);
        crate::profile_capture::count("3D GPU static source faces reused",range.count as u64);
        crate::profile_capture::count("3D GPU static face duplicate copy avoided bytes",(range.count*std::mem::size_of::<crate::gpu_scene::Triangle>())as u64);
        crate::profile_capture::count("3D CPU static triangle records held by reference",(range.count)as u64);
        crate::profile_capture::count("3D CPU static triangle append bytes avoided",(range.count*std::mem::size_of::<crate::gpu_scene::Triangle>())as u64);
        entries.push(entry);
        Ok(Some(range))
    })
}
fn gpu_face_templates_store(
    layer:&str,key:Vec<u8>,uvs:&[Option<std::sync::Arc<crate::media::CornerUvs>>],local_source:Option<&crate::gpu_local_raster::Source>,triangles:&mut crate::gpu_scene::RasterPlan,start:usize
)->Option<u64>{
    let count=triangles.len().checked_sub(start)?;
    if count==0{return None;}
    let size=key.capacity().saturating_add(count.saturating_mul(std::mem::size_of::<crate::gpu_scene::Triangle>()));
    if size>GPU_FACE_TEMPLATE_LIMIT{return None;}
    let epoch=WORLD_VERTEX_EPOCH.load(std::sync::atomic::Ordering::SeqCst);
    let token=GPU_FACE_TEMPLATE_TOKEN.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
    // Newly emitted faces become a shared immutable block in original
    // logical order. Cache and draw plan reference the same allocation.
    let mut records=triangles.take_tail_from(start)?;
    records.shrink_to_fit();
    let size=key.capacity().saturating_add(records.capacity().saturating_mul(std::mem::size_of::<crate::gpu_scene::Triangle>()));
    if size>GPU_FACE_TEMPLATE_LIMIT{
        // Some allocators may retain excess capacity after shrink. Keep
        // exact dynamic records instead of exceeding the cache budget.
        for triangle in records{triangles.push(triangle);}
        return None;
    }
    let records=std::rc::Rc::new(records);
    triangles.append_shared(records.clone());
    let entry=GpuFaceTemplateCache{epoch,token,layer:layer.to_owned(),key,uvs:uvs.iter().map(|u|u.as_ref().map(std::sync::Arc::downgrade)).collect(),local_source:local_source.map(|s|s.weak()),triangles:records};
    GPU_FACE_TEMPLATES.with(|slot|{
        let mut entries=slot.borrow_mut();entries.retain(|e|e.layer!=layer&&e.epoch==epoch);
        while entries.iter().map(gpu_face_template_bytes).sum::<usize>().saturating_add(size)>GPU_FACE_TEMPLATE_LIMIT&&!entries.is_empty(){entries.remove(0);}
        entries.push(entry);
        crate::profile_capture::count("3D GPU static retained template bytes",entries.iter().map(gpu_face_template_bytes).sum::<usize>()as u64);
    });
    Some(token)
}

pub(crate) fn invalidate_world_geometry_cache(){
    WORLD_VERTEX_EPOCH.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
}
fn cached_world_vertices(
    source:&std::sync::Arc<crate::media::MeshGeometry>,key:Vec<u64>,
    map_vertex:impl Fn(&[f32;3])->[f64;3],
)->Vec<[f64;3]> {
    const LIMIT:usize=32*1024*1024;
    if source.0.len()<128 || source.0.len().saturating_mul(std::mem::size_of::<[f64;3]>())>LIMIT {
        return source.0.iter().map(map_vertex).collect();
    }
    let epoch=WORLD_VERTEX_EPOCH.load(std::sync::atomic::Ordering::SeqCst);
    WORLD_VERTICES.with(|slot|{
        let mut entries=slot.borrow_mut();
        entries.retain(|e|e.epoch==epoch && e.source.strong_count()>0);
        if let Some(index)=entries.iter().position(|e|e.key==key && e.source.upgrade().is_some_and(|old|std::sync::Arc::ptr_eq(&old,source))) {
            let e=entries.remove(index);
            let vertices=e.vertices.clone();entries.push(e);
            crate::profile_capture::count("3D world indexed vertex cache hit",1);
            return vertices;
        }
        crate::profile_capture::count("3D world indexed vertex cache miss",1);
        let vertices=source.0.iter().map(map_vertex).collect::<Vec<_>>();
        let bytes=vertices.capacity()*std::mem::size_of::<[f64;3]>();
        while !entries.is_empty() && (entries.len()>=8 || entries.iter().map(|e|e.vertices.capacity()*std::mem::size_of::<[f64;3]>()).sum::<usize>()+bytes>LIMIT) {
            entries.remove(0);
        }
        entries.push(CachedWorldVertices{epoch,source:std::sync::Arc::downgrade(source),key,vertices:vertices.clone()});
        crate::profile_capture::count("3D world indexed vertex retained bytes",entries.iter().map(|e|e.vertices.capacity()*std::mem::size_of::<[f64;3]>()).sum::<usize>()as u64);
        vertices
    })
}

// Barycentric weights of each triangle corner after clipping against the
// camera's near plane, before projection. The same affine weights propagate
// all world-space positions, normals and UVs without splitting mesh assets.
const FACE_IDENTITY: [[f64; 3]; 3] = [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
pub(crate) fn clip_face_near(camera: [[f64;3];3], max_z: f64) -> ([[[f64;3];3];2], usize) {
    let mut result = [FACE_IDENTITY; 2];
    let inside = camera.map(|v| v[2] <= max_z);
    if inside.into_iter().all(|v|v) { return (result, 1); }
    if !inside.into_iter().any(|v|v) { return (result, 0); }
    let mut polygon = [[0.;3];4];
    let mut n = 0;
    for current in 0..3 {
        let previous = (current + 2) % 3;
        if inside[current] != inside[previous] {
            let t = ((max_z-camera[previous][2])/(camera[current][2]-camera[previous][2])).clamp(0.,1.);
            polygon[n][previous] = 1.-t;
            polygon[n][current] = t;
            n += 1;
        }
        if inside[current] {
            polygon[n] = FACE_IDENTITY[current];
            n += 1;
        }
    }
    for i in 0..n.saturating_sub(2) { result[i] = [polygon[0],polygon[i+1],polygon[i+2]]; }
    (result,n.saturating_sub(2))
}
/// Every clipped corner retains barycentric coordinates in the original
/// evaluated (including displacement) triangle. Both endpoints must lie
/// on the same original edge: neither the near-plane cut nor the fan's
/// artificial diagonal becomes a displayed mesh edge.
fn original_edge_mask(weights:[[f64;3];3])->u32{
    let mut mask=0;
    for opposite in 0..3{let a=weights[(opposite+1)%3];let b=weights[(opposite+2)%3];if (0..3).any(|i|a[i].abs()<1e-12&&b[i].abs()<1e-12){mask|=1<<opposite;}}
    mask
}
pub(crate) fn clip_attributes<const N:usize>(values:[[f64;N];3],weights:[[f64;3];3])->[[f64;N];3] {
    // Preserve the original in-front path bit-for-bit.
    if weights == FACE_IDENTITY { return values; }
    weights.map(|w|std::array::from_fn(|axis|w[0]*values[0][axis]+w[1]*values[1][axis]+w[2]*values[2][axis]))
}

/// Pack CPU-planned high/low affine planes for reciprocal depth and the two
/// perspective UV numerators. The screen points are the final projected
/// vertices after displacement, quantized to the f32 values the raster shader
/// consumes. Values are anchored at vertex zero to avoid large-coordinate
/// cancellation in the constant term. The fixed 72-vec4 triangle ABI stores
/// the origin plus eighteen coefficient words in records 64–68.
pub(crate) fn perspective_plane_packet(
    screen: [[f64; 3]; 3],
    uvs: [[f64; 2]; 3],
) -> Option<[f32; 20]> {
    if screen
        .iter()
        .flatten()
        .chain(uvs.iter().flatten())
        .any(|v| !v.is_finite())
    {
        return None;
    }
    let x1 = screen[1][0] - screen[0][0];
    let y1 = screen[1][1] - screen[0][1];
    let x2 = screen[2][0] - screen[0][0];
    let y2 = screen[2][1] - screen[0][1];
    let determinant = x1 * y2 - y1 * x2;
    if !determinant.is_finite() || determinant.abs() < 1e-9 {
        return None;
    }
    let values = [
        screen.map(|p| p[2]),
        std::array::from_fn(|i| uvs[i][0] * screen[i][2]),
        std::array::from_fn(|i| uvs[i][1] * screen[i][2]),
    ];
    let mut packet = [0.0f32; 20];
    packet[0] = screen[0][0] as f32;
    packet[1] = screen[0][1] as f32;
    if !packet[0].is_finite() || !packet[1].is_finite() {
        return None;
    }
    for (plane, at_vertices) in values.into_iter().enumerate() {
        let f1 = at_vertices[1] - at_vertices[0];
        let f2 = at_vertices[2] - at_vertices[0];
        let dx = (f1 * y2 - f2 * y1) / determinant;
        let dy = (x1 * f2 - x2 * f1) / determinant;
        let coefficients = [at_vertices[0], dx, dy];
        for (axis, value) in coefficients.into_iter().enumerate() {
            let high = value as f32;
            let low = (value - f64::from(high)) as f32;
            if !high.is_finite() || !low.is_finite() {
                return None;
            }
            let offset = 2 + plane * 6 + axis * 2;
            packet[offset] = high;
            packet[offset + 1] = low;
        }
    }
    Some(packet)
}

#[cfg(test)]
thread_local! {
    static FORCE_CPU_SCENE_COMPOSITE_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CPU_SCENE_COMPOSITE_OVERRIDE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Scoped test-only switch for independent CPU render oracles. The default
/// `composite` entry point may select the resident renderer when eligible;
/// tests that claim a CPU reference must explicitly hold this guard.
#[cfg(test)]
pub(crate) struct CpuSceneReferenceScope {
    previous_depth: usize,
    _thread_affinity: std::marker::PhantomData<std::rc::Rc<()>>,
}

#[cfg(test)]
pub(crate) fn force_cpu_scene_reference() -> CpuSceneReferenceScope {
    let previous_depth = FORCE_CPU_SCENE_COMPOSITE_DEPTH.with(|depth| {
        let previous = depth.get();
        depth.set(previous.saturating_add(1));
        previous
    });
    CpuSceneReferenceScope {
        previous_depth,
        _thread_affinity: std::marker::PhantomData,
    }
}

#[cfg(test)]
impl Drop for CpuSceneReferenceScope {
    fn drop(&mut self) {
        FORCE_CPU_SCENE_COMPOSITE_DEPTH.with(|depth| depth.set(self.previous_depth));
    }
}

#[cfg(test)]
pub(crate) fn reset_cpu_scene_reference_override_calls() {
    CPU_SCENE_COMPOSITE_OVERRIDE_CALLS.with(|calls| calls.set(0));
}

#[cfg(test)]
pub(crate) fn cpu_scene_reference_override_calls() -> usize {
    CPU_SCENE_COMPOSITE_OVERRIDE_CALLS.with(std::cell::Cell::get)
}

#[cfg(test)]
fn cpu_scene_reference_override_active() -> bool {
    let active = FORCE_CPU_SCENE_COMPOSITE_DEPTH.with(|depth| depth.get() > 0);
    if active {
        CPU_SCENE_COMPOSITE_OVERRIDE_CALLS.with(|calls| calls.set(calls.get().saturating_add(1)));
    }
    active
}

#[cfg(not(test))]
fn cpu_scene_reference_override_active() -> bool {
    false
}

pub fn composite(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    pixels: &mut [[f32; 4]],
    nesting: usize,
) -> Result<()> {
    let _ = composite_impl(
        doc,
        layers,
        time,
        pixels,
        nesting,
        !cpu_scene_reference_override_active(),
        None,
        None,
        None,
        false,
        None,
        &|| false,
    )?;
    Ok(())
}
/// Reference path: identical scene preparation, CPU rasterization and lighting.
pub fn composite_cpu(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    pixels: &mut [[f32; 4]],
    nesting: usize,
) -> Result<()> {
    let _ = composite_impl(
        doc,
        layers,
        time,
        pixels,
        nesting,
        false,
        None,
        None,
        None,
        false,
        None,
        &|| false,
    )?;
    Ok(())
}
/// Render an eligible scene group to an immutable resident frame without
/// crossing through a CPU pixel buffer. Geometry and material planning remain
/// CPU-owned; rasterization, lighting, and supersample resolve run on GPU.
#[cfg(test)]
pub(crate) fn render_gpu_frame(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
) -> Result<crate::gpu_frame::GpuFrame> {
    render_gpu_frame_cancelable(doc, layers, time, nesting, &|| false)
}
#[cfg(test)]
pub(crate) fn render_gpu_frame_cancelable(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    render_gpu_frame_depth_cancelable(doc, layers, time, nesting, cancelled)
}

/// Render a scene against a resident composited canvas snapshot. The frame is
/// consumed by the scene submission synchronously and must not be retained for
/// later work; this preserves the canvas ping-pong ordering without a CPU copy.
pub(crate) fn render_gpu_frame_with_background_cancelable(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
    background: &crate::gpu_frame::GpuFrame,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    if crate::caustic_scope::active()||crate::gpu_preview_depth::capture_requested(doc,time,[background.width(),background.height()]){return render_gpu_frame_depth_cancelable_with_background(doc,layers,time,nesting,Some(background),cancelled);}
    crate::scene_stage_cache::render(doc,layers,time,nesting,cancelled,||
        render_gpu_frame_depth_cancelable_with_background(
            doc,layers,time,nesting,Some(background),cancelled,
        )
    )
}

/// Render an isolated resident scene contribution for tests while preserving
/// the caller's composition nesting budget.
#[cfg(test)]
pub(crate) fn render_gpu_frame_depth(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
) -> Result<crate::gpu_frame::GpuFrame> {
    render_gpu_frame_depth_cancelable(doc, layers, time, nesting, &|| false)
}
pub(crate) fn render_gpu_frame_depth_cancelable(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    let needs_transparent_background = layers.iter().any(|layer| {
        crate::scene_render_settings::surface(doc, &layer.id).is_some_and(|surface| surface.transmission > 0.)
    });
    if needs_transparent_background {
        render::check_cancelled(cancelled)?;
        let composition = doc.composition();
        let transparent_background = crate::gpu_compositor::GpuCanvas::new(
            composition.width,
            composition.height,
            time,
            crate::precision::depth(doc) as u8,
            crate::precision::hdr(doc),
        )?
        .finish()?;
        render::check_cancelled(cancelled)?;
        return render_gpu_frame_depth_cancelable_with_background(
            doc,
            layers,
            time,
            nesting,
            Some(&transparent_background),
            cancelled,
        );
    }
    render_gpu_frame_depth_cancelable_with_background(doc, layers, time, nesting, None, cancelled)
}

fn render_gpu_frame_depth_cancelable_with_background(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
    gpu_background: Option<&crate::gpu_frame::GpuFrame>,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    let eligible = if gpu_background.is_some() {
        crate::gpu_scene::eligible_with_background(doc, layers)
    } else {
        crate::gpu_scene::eligible(doc, layers)
    };
    if !eligible {
        return Err(crate::error(
            "GPU_UNSUPPORTED",
            "scene3d",
            "scene contains a feature without a resident GPU stage",
        ));
    }
    let mut transparent = Vec::new();
    let mut draw=||composite_impl(
        doc,layers,time,&mut transparent,nesting,true,None,None,None,true,gpu_background,cancelled,
    );
    let frame=match draw(){
        // Local-specific refusal bubbles to the complete adaptive frame
        // owner, which replans with the old GPU world projection. Forced
        // native tests must never turn an actual local failure into a
        // successful legacy fallback.
        Err(e) if e.code==crate::gpu_local_raster::UNAVAILABLE
            || (crate::gpu_local_raster::explicit_diagnostic()&&crate::gpu_local_raster::active())=>return Err(e),
        Err(_) if crate::render::gpu_projected_this_preview()&&!cancelled()=>{
            // Optional preparation must never strand a previously legal
            // scene (e.g. retained offscreen faces exceed the packet cap).
            // Render the established exact CPU-prepared native route once.
            crate::profile_capture::count("3D GPU screen-record compatibility retries",1);
            crate::render::with_ordered_gpu_bins(None,draw)?
        }
        result=>result?,
    };
    frame.ok_or_else(|| {
        crate::error(
            "GPU_UNSUPPORTED",
            "scene3d",
            "scene could not be rendered as a resident GPU frame",
        )
    })
}
/// Compact depth-tested editor overlay input in authored composition pixels,
/// after native tessellation/displacement and near clipping. A zero mask
/// contributes geometric occlusion but no visible edge (e.g. footage planes).
#[derive(Clone,Copy,Debug)]
pub(crate) struct WireTriangle { pub points:[[f32;3];3],pub mask:u32 }
const MAX_WIRE_TRIANGLES:usize=262_144;
struct WireCapture{doc:*const Document,faces:Vec<WireTriangle>}
thread_local!{
    static WIRE_CAPTURE:std::cell::RefCell<Option<WireCapture>>=const{std::cell::RefCell::new(None)};
}
pub(crate) fn capture_wireframe_geometry(doc:&Document,time:Time,cancelled:&dyn Fn()->bool)->Result<Vec<WireTriangle>>{
    doc.validate()?;time.validated()?;
    if time.num<0||!time.compare(doc.composition().duration).is_lt(){return Err(crate::error("TIME_OUT_OF_RANGE","wireframe","Geometry sample outside the composition"));}
    if crate::node_graph::active(doc)||crate::render_3d_image::has_binding(doc)||render::viewport_projection(doc).is_some(){
        return Err(crate::error("UNSUPPORTED_WIREFRAME","viewport","Wireframe inspection needs a direct native composition camera, not an active composition graph or nested Render 3D Image output"));
    }
    let production=crate::guide_layer::production(doc);let clean=production.as_ref().unwrap_or(doc);
    let solo=evaluate::solo_render_scope(clean);let scene=solo.as_ref().unwrap_or(clean);
    let expanded=if crate::modifiers::active(scene){Some(crate::modifiers::expand(scene,time)?)}else{None};
    let scene=expanded.as_ref().unwrap_or(scene);
    if crate::modifiers::active(scene){return Err(crate::error("UNSUPPORTED_WIREFRAME","viewport","Unresolved native modifier expansion"));}
    let c=scene.composition();let mut layers=Vec::new();let mut separated=false;
    for id in &c.layer_order{
        render::check_cancelled(cancelled)?;
        let Some(layer)=c.layers.iter().find(|l|&l.id==id)else{continue;};
        if layer.camera.is_some()||layer.scene_3d&&(layer.light.is_some()||layer.kind=="null"&&!crate::mograph3d::generator(layer)){continue;}
        if layer.scene_3d {
            if !evaluate::layer_active(layer,time)&&!(crate::mograph3d::generator(layer)&&evaluate::layer_enabled(layer,time)){continue;}
            if separated||layer.blend!="normal"{return Err(crate::error("UNSUPPORTED_WIREFRAME","viewport","Wireframe geometry depth needs one contiguous native 3D group; no cross-group compositing approximation"));}
            layers.push(layer);
        }else if !layers.is_empty(){separated=true;}
    }
    if layers.is_empty(){return Err(crate::error("UNSUPPORTED_WIREFRAME","viewport","No visible native 3D geometry in this composition"));}
    struct Reset;
    impl Drop for Reset{fn drop(&mut self){WIRE_CAPTURE.with(|c|{c.borrow_mut().take();});}}
    if WIRE_CAPTURE.with(|v|v.borrow().is_some()){return Err(crate::error("UNSUPPORTED_WIREFRAME","viewport","Recursive wireframe request"));}
    WIRE_CAPTURE.with(|v|*v.borrow_mut()=Some(WireCapture{doc:scene as *const Document,faces:Vec::new()}));let _reset=Reset;
    // Use the same real native draw/placement and post-Height geometry
    // evaluator as the caster path, never its shadow visibility policy.
    // No shaded output, optical/reflection prepass, base or normal atlas.
    render::with_validated_material_source(doc,||crate::scene_render_settings::preview(||{
        let mut unused=Vec::new();
        composite_impl(scene,&layers,time,&mut [],0,false,Some(&mut unused),None,None,true,None,cancelled)
    }))?;
    let faces=WIRE_CAPTURE.with(|v|v.borrow_mut().take().map(|c|c.faces).unwrap_or_default());
    if faces.is_empty(){return Err(crate::error("UNSUPPORTED_WIREFRAME","viewport","No supported native triangles in this composition"));}
    Ok(faces)
}
fn capture_wire_faces(vertices:&[[f64;3]],faces:&[[usize;3]],camera_point:&dyn Fn([f64;3])->[f64;3],
    focal:f64,width:f64,height:f64,offset:[f64;2],wire:bool,cancelled:&dyn Fn()->bool)->Result<()>{
    let camera:Vec<_>=vertices.iter().copied().map(camera_point).collect();
    WIRE_CAPTURE.with(|slot|{
        let mut slot=slot.borrow_mut();let out=&mut slot.as_mut().ok_or_else(||crate::error("INVALID_STATE","viewport","Wireframe capture not active"))?.faces;
        for (index,face) in faces.iter().enumerate(){
            if index%256==0{render::check_cancelled(cancelled)?;}
            let corners=face.map(|i|camera[i]);let (clipped,count)=clip_face_near(corners,focal-1.);
            for weights in &clipped[..count]{
                if out.len()>=MAX_WIRE_TRIANGLES{return Err(crate::error("LIMIT_EXCEEDED","viewport","Independent wireframe exceeds 262,144 projected triangles"));}
                let points=clip_attributes(corners,*weights).map(|p|{
                    let z=1./(focal-p[2]);
                    [(width*0.5+(p[0]-width*0.5)*focal*z+offset[0]) as f32,
                     (height*0.5+(p[1]-height*0.5)*focal*z+offset[1]) as f32,z as f32]
                });
                if points.iter().flatten().any(|v|!v.is_finite()){return Err(crate::error("INVALID_TRANSFORM","viewport","Nonfinite wireframe geometry"));}
                out.push(WireTriangle{points,mask:if wire{original_edge_mask(*weights)}else{0}});
            }
        }
        Ok(())
    })
}

/// Exact native group in original coordinates; no full-frame stage cache or
/// ROI propagation to nested material/shadow/reflection geometry prepasses.
pub(crate) fn render_region_gpu_frame(
    doc:&Document,layers:&[&Layer],time:Time,background:&crate::gpu_frame::GpuFrame,
    region:crate::region_render::RegionRect,cancelled:&dyn Fn()->bool
)->Result<crate::gpu_frame::GpuFrame>{
    let c=doc.composition();region.check(c.width,c.height)?;
    if crate::scene_render_settings::effective_lens(doc,time)?.radius!=0.{return Err(crate::region_render::unsupported("Depth of field is not region-qualified"));}
    let draws=crate::mograph_graph_density::render_scope(true,||crate::mograph3d::draws(doc,layers,time,cancelled))?;
    let resolved:Vec<_>=draws.iter().map(|draw|draw.layer).collect();
    if resolved.iter().any(|l|!crate::region_render::native_layer(doc,l))||!crate::gpu_scene::eligible_with_background(doc,&resolved){
        return Err(crate::region_render::unsupported("Region requires native 3D geometry and material-local sources"));
    }
    let mut transparent=Vec::new();
    let frame=composite_draws(&draws,doc,&resolved,time,&mut transparent,0,true,None,None,None,true,Some(background),cancelled,[0.;2],None,Some(region),None)?
        .ok_or_else(||crate::region_render::unsupported("Native region frame unavailable"))?;
    let [w,h]=region.extent();
    if frame.width()!=w||frame.height()!=h{return Err(crate::region_render::unsupported("Unexpected whole-frame fallback; no region published"));}
    Ok(frame)
}
/// Native look-development group in an independent smaller raster. The
/// immutable authored document remains the source for materials, cameras,
/// scene light and all offscreen shadow/ray geometry. Region/exact/Final
/// paths never pass this target. No physical-lens approximation is admitted.
pub(crate) fn render_fast_review_scene_group(doc:&Document,layers:&[&Layer],time:Time,nesting:usize,
    background:&crate::gpu_frame::GpuFrame,target:render::RenderTarget,cancelled:&dyn Fn()->bool
)->Result<crate::gpu_frame::GpuFrame>{
    let c=doc.composition();
    if target.authored!=[c.width,c.height]||target.divisor==1
        ||target.authored.iter().any(|v|v%target.divisor!=0)
        ||[background.width(),background.height()]!=target.extent
        ||crate::scene_render_settings::effective_lens(doc,time)?.radius!=0.
        ||!crate::gpu_scene::eligible_with_background(doc,layers){
        return Err(crate::error("GPU_UNSUPPORTED","fastReview","Unqualified independent native scene target"));
    }
    let mut transparent=Vec::new();
    let draws=crate::mograph_graph_density::render_scope(true,||crate::mograph3d::draws(doc,layers,time,cancelled))?;
    let resolved:Vec<_>=draws.iter().map(|draw|draw.layer).collect();
    let frame=composite_draws(&draws,doc,&resolved,time,&mut transparent,nesting,true,None,None,None,true,Some(background),cancelled,[0.;2],None,None,Some(target))?
        .ok_or_else(||crate::error("GPU_UNSUPPORTED","fastReview","No resident scene raster"))?;
    if [frame.width(),frame.height()]!=target.extent{
        return Err(crate::error("RENDER_FAILED","fastReview","Unexpected native scene raster extent"));
    }
    Ok(frame)
}
/// Actual native world mesh witness via the ordinary CPU geometry/caster
/// prepass, without submitting a frame or fabricating geometry.
pub fn capture_open_water_native(doc:&Document,layer_id:&str,time:Time,cancelled:&dyn Fn()->bool)->Result<crate::caustic_water::WaterField>{
    let layer=doc.composition().layers.iter().find(|l|l.id==layer_id).ok_or_else(||crate::error("CAUSTIC_WATER_REFUSED",layer_id,"Missing native water layer"))?;
    let mut blockers=Vec::new();
    crate::caustic_water::capture_scope(layer_id,||composite_impl(doc,&[layer],time,&mut [],0,false,Some(&mut blockers),None,None,false,None,cancelled).map(|_|()))
}
pub(crate) fn particle_occluders(doc:&Document,time:Time,cancelled:&dyn Fn()->bool)->Result<Vec<crate::scene_lights::Occluder>>{
let layers:Vec<_>=doc.composition().layers.iter().filter(|l|crate::mograph3d::generator(l)||l.object_transform.is_some()&&l.light.is_none()&&l.camera.is_none()&&l.effects.iter().all(|e|!e.enabled)&&l.source.as_ref().is_none_or(|id|doc.assets.iter().any(|a|&a.id==id && matches!(a.kind.as_str(),"solid"|"primitive"|"mesh")))).collect();
let mut triangles=Vec::new();
if !layers.is_empty(){ composite_impl(doc,&layers,time,&mut [],0,false,Some(&mut triangles),None,None,true,None,cancelled)?; }
Ok(triangles)
}
#[cfg(any(test,afs_mograph3d_delay_diagnostic))]
pub(crate) fn diagnostic_mograph3d_casters(doc:&Document,layers:&[&Layer],time:Time)->Result<Vec<crate::scene_lights::Occluder>>{
    let mut casters=Vec::new();
    composite_impl(doc,layers,time,&mut [],0,false,Some(&mut casters),None,None,false,None,&||false)?;
    Ok(casters)
}
#[cfg(any(test,afs_mograph3d_delay_diagnostic))]
pub(crate) fn diagnostic_mograph3d_cpu_alphas(doc:&Document,owner:&Layer,time:Time)->Result<Vec<(String,f32)>>{
    let draws=crate::mograph3d::draws(doc,&[owner],time,&||false)?;
    let mut result=vec![];
    for draw in &draws{
        let mut pixels=vec![[0.;4];doc.composition().width as usize*doc.composition().height as usize];
        composite_resolved(std::slice::from_ref(draw),doc,&[draw.layer],time,&mut pixels,0,false,None,None,None,false,None,&||false)?;
        result.push((draw.id().to_owned(),pixels.iter().map(|p|p[3]).fold(0.,f32::max)));
    }
    Ok(result)
}

#[cfg(test)]
pub(crate) fn diagnostic_local_shadow_prepass(doc:&Document,layers:&[&Layer],time:Time,compact:bool)->Result<(Vec<crate::scene_lights::Occluder>,Option<crate::instance_ray_bvh::local_shadow::Packet>)>{
    let mut casters=Vec::new();let mut transparent=Vec::new();let target=&casters as *const Vec<crate::scene_lights::Occluder> as usize;
    let mut draw=||composite_impl(doc,layers,time,&mut [],0,false,Some(&mut casters),Some(&mut transparent),None,false,None,&||false);
    let (result,packet)=if compact {crate::instance_ray_bvh::local_shadow::capture(target,draw)}else{(draw(),None)};
    result?;Ok((casters,packet))
}

#[allow(clippy::too_many_arguments)]
fn composite_impl(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    pixels: &mut [[f32; 4]],
    nesting: usize,
    accelerated: bool,
    collect: Option<&mut Vec<crate::scene_lights::Occluder>>,
    collect_transparent: Option<&mut Vec<crate::scene_lights::TransparentOccluder>>,
    collect_reflection: Option<&mut crate::ray_scene::ReflectionCollection>,
    resident_output: bool,
    gpu_background: Option<&crate::gpu_frame::GpuFrame>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<crate::gpu_frame::GpuFrame>> {
    let draws=crate::mograph_graph_density::render_scope(resident_output,||crate::mograph3d::draws(doc,layers,time,cancelled))?;
    let resolved:Vec<_>=draws.iter().map(|draw|draw.layer).collect();
    composite_resolved(&draws,doc,&resolved,time,pixels,nesting,accelerated,collect,collect_transparent,collect_reflection,resident_output,gpu_background,cancelled)
}
#[allow(clippy::too_many_arguments)]
/// Eligibility of the background-preserving pressure route is a draw-local
/// property, not a global document feature declaration. A hidden/other-comp
/// glass layer can leave the required feature marker behind. Collection
/// selections count as draws even when their source prototype is hidden.
fn staged_background_has_transmitting_draw(
    doc:&Document,draws:&[crate::mograph3d::Draw<'_>],time:Time,
)->bool{
    let transmitting=|s:&crate::lighting::Surface|s.transmission>0.;
    draws.iter().any(|draw|{
        let l=draw.layer;
        if l.camera.is_some()||matches!(l.kind.as_str(),"null"|"light")||
            (draw.placement.is_none()&&!evaluate::layer_active(l,time)){return false;}
        // Count authored effective base/selected provider and all text
        // regions. Independent native Instance and face/profile slots are
        // currently opaque-only; keep source conservative if overridden.
        crate::lighting::surface(doc,&l.id).as_ref().is_some_and(transmitting)
            ||draw.collection_material.as_ref().is_some_and(transmitting)
            ||l.extrusion.is_some()&&crate::text3d::surfaces(doc,l).0.iter().any(transmitting)
    })
}

fn composite_resolved(
    draws:&[crate::mograph3d::Draw<'_>],
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    pixels: &mut [[f32; 4]],
    nesting: usize,
    accelerated: bool,
    collect: Option<&mut Vec<crate::scene_lights::Occluder>>,
    collect_transparent: Option<&mut Vec<crate::scene_lights::TransparentOccluder>>,
    collect_reflection: Option<&mut crate::ray_scene::ReflectionCollection>,
    resident_output: bool,
    gpu_background: Option<&crate::gpu_frame::GpuFrame>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<crate::gpu_frame::GpuFrame>> {
    let lens=crate::scene_render_settings::effective_lens(doc,time)?;
    if lens.radius==0. || collect.is_some() || collect_reflection.is_some(){
        return composite_draws(draws,doc,layers,time,pixels,nesting,accelerated,collect,collect_transparent,collect_reflection,resident_output,gpu_background,cancelled,[0.;2],None,None,None);
    }
    if !accelerated || !resident_output {
        return Err(crate::error("GPU_UNSUPPORTED","camera","Finite aperture needs resident scene rendering"));
    }
    if lens.method==crate::scene_render_settings::DepthOfFieldMethod::HardwareDepthBlur {
        let p=crate::scene_render_settings::effective(doc);
        let mut incompatible=Vec::new();
        if p.scene_refraction {incompatible.push("scene refraction");}
        if crate::scene_render_settings::wireframe_active(doc).is_some(){incompatible.push("viewport wireframe");}
        if layers.iter().any(|l|crate::scene_render_settings::surface(doc,&l.id).is_some_and(|s|s.transmission>0.)){incompatible.push("transmission");}
        if layers.iter().any(|l|crate::scene_render_settings::surface(doc,&l.id).is_some_and(|s|s.subsurface>0.)){incompatible.push("subsurface scattering");}
        if layers.iter().any(|l|crate::scene_render_settings::surface(doc,&l.id).is_some_and(|s|s.model==crate::lighting::Model::Holdout)){incompatible.push("holdout");}
        if !crate::gpu_scene::eligible(doc,layers){incompatible.push("unsupported 3D geometry/source scope");}
        if !incompatible.is_empty(){
            return Err(crate::gpu_depth_dof::unsupported(&format!("Hardware Depth Blur is incompatible with {} in this 3D group. Use Physical Aperture in Advanced 3D; no lighting settings were changed.",incompatible.join(", "))));
        }
        let crop=[doc.composition().width,doc.composition().height];
        let halo=crate::gpu_depth_dof::HALO;
        let extent=crop.map(|v|v.checked_add(2*halo));
        let Some((w,h))=extent[0].zip(extent[1]).filter(|(w,h)|
            *w<=crate::document::MAX_GPU_CANVAS_DIMENSION&&*h<=crate::document::MAX_GPU_CANVAS_DIMENSION
            &&u64::from(*w)*u64::from(*h)<=crate::document::MAX_GPU_CANVAS_PIXELS as u64)
            else{return Err(crate::gpu_depth_dof::unsupported("Hardware Depth Blur overscan exceeds native canvas limits; use a smaller extent or Physical Aperture."));};
        let mut expanded=doc.clone();
        let v=render::viewport_projection(doc).unwrap_or([0.,0.,1.,f64::from(crop[0]),f64::from(crop[1])]);
        let id=expanded.composition().id.clone();
        expanded.composition_mut().width=w;expanded.composition_mut().height=h;
        expanded.extensions.insert("org.aetherflow.viewport-projection".into(),serde_json::json!({"composition":id,
            "view":[v[0]-f64::from(halo)/v[2],v[1]-f64::from(halo)/v[2],v[2],v[3],v[4]]}));
        // Overscan camera coordinates, not the authored stack. The original
        // 2D backdrop remains untouched; cropped 3D pixels composite normally.
        // Deliberate selection never silently substitutes a physical lens.
        return composite_draws(draws,&expanded,layers,time,pixels,nesting,true,None,None,None,true,None,cancelled,[0.;2],Some(crop),None,None);
    }
    let mut accumulated:Option<crate::gpu_frame::GpuFrame>=None;
    let mut streaming:Option<crate::gpu_sample_accum::Stream>=None;
    for i in 0..lens.samples {
        render::check_cancelled(cancelled)?;
        // Antipodal pairs give the aperture zero centroid at every budget.
        let pair=(i/2) as f64;
        let radius=lens.radius as f64*((2.*pair+1.)/lens.samples as f64).sqrt()*if i%2==0 {1.}else{-1.};
        let (sin,cos)=(pair*2.399963229728653+0.7853981633974483).sin_cos();
        let sample=composite_draws(draws,doc,layers,time,pixels,nesting,true,None,None,None,true,gpu_background,cancelled,[radius*cos,radius*sin],None,None,None)?
            .ok_or_else(||crate::error("GPU_UNSUPPORTED","camera","Missing resident lens sample"))?;
        if i==0 && lens.samples>1 && crate::gpu_sample_accum::requested(sample.width(),sample.height()){
            streaming=crate::gpu_sample_accum::Stream::new(sample.context(),sample.width(),sample.height(),sample.time(),sample.depth(),sample.hdr(),lens.samples as usize,crate::gpu_sample_accum::Mode::Lens)?;
        }
        if let Some(stream)=streaming.as_mut(){stream.push(&sample,cancelled)?;continue;}
        accumulated=Some(if let Some(ref previous)=accumulated {
            crate::gpu_graph_ops::mix_adjustment(previous,&sample,1./(i+1) as f32,cancelled)?
        }else{sample});
    }
    if let Some(stream)=streaming{return stream.finish(cancelled).map(Some);}
    Ok(accumulated)
}

/// Conservative scheduling only: no changes to authored pass or AA values.
/// Tiny previews keep the existing single dispatch; larger sampled GI jobs
/// get existing bounded, cancellable submissions without a new schema flag.
fn preview_gi_bounded_dispatch(c:&crate::document::Composition,p:&crate::scene_render_settings::Passes,resident:bool,preview:bool)->bool{
    if !resident||!preview||!p.diffuse_bounce{return false;}
    let paths=if p.diffuse_path_samples>0{p.diffuse_path_samples}else{p.transport_samples};
    let work=u64::from(c.width).saturating_mul(u64::from(c.height))
        .saturating_mul(u64::from(c.scene_samples)).saturating_mul(u64::from(paths))
        .saturating_mul(u64::from(p.diffuse_bounce_depth));
    work>=262_144
}

/// Non-GI optical work can monopolize the single native graphics queue
/// just as diffuse GI can. Only the shared presentation device and authored
/// Preview qualify. No quality settings or scene packet values are changed.
fn preview_optics_bounded_dispatch(c:&crate::document::Composition,p:&crate::scene_render_settings::Passes,resident:bool,preview:bool,interactive:bool)->bool{
    if !resident||!preview||!interactive{return false;}
    let paths=if p.scene_reflections{u64::from(p.reflection_samples)}else{0}
        +if p.geometry_ao{u64::from(p.ao_samples)}else{0}
        +if p.scene_refraction{1}else{0};
    if paths==0{return false;}
    let work=u64::from(c.width).saturating_mul(u64::from(c.height))
        .saturating_mul(u64::from(c.scene_samples)).saturating_mul(paths);
    work>=262_144
}
#[cfg(test)]
#[test]
fn automatic_responsive_optics_dispatch_preserves_authored_quality(){
    let mut d=crate::editor::blank();let c=d.composition_mut();c.width=1920;c.height=1080;c.scene_samples=4;
    let mut p=c.render_engine.preview;p.scene_reflections=true;p.reflection_samples=8;p.reflection_denoise=true;
    assert!(preview_optics_bounded_dispatch(c,&p,true,true,true));
    assert!(!preview_optics_bounded_dispatch(c,&p,true,false,true));
    assert!(!preview_optics_bounded_dispatch(c,&p,true,true,false));
    assert!(!preview_optics_bounded_dispatch(c,&p,false,true,true));
    p.scene_reflections=false;p.geometry_ao=true;p.ao_samples=8;
    assert!(preview_optics_bounded_dispatch(c,&p,true,true,true));
    p.geometry_ao=false;
    assert!(!preview_optics_bounded_dispatch(c,&p,true,true,true));
    assert_eq!(c.render_engine.preview,Default::default());
}

#[cfg(test)]
#[test]
fn automatic_preview_gi_dispatch_is_bounded_without_authored_mutation(){
    let mut doc=crate::editor::blank();let c=doc.composition_mut();c.width=128;c.height=96;
    let mut p=c.render_engine.preview;p.diffuse_bounce=true;
    assert!(!preview_gi_bounded_dispatch(c,&p,true,true));
    c.width=256;c.height=192;
    assert!(preview_gi_bounded_dispatch(c,&p,true,true));
    assert!(!preview_gi_bounded_dispatch(c,&p,true,false)); // Final
    assert!(!preview_gi_bounded_dispatch(c,&p,false,true)); // nonresident reference
    assert_eq!(c.render_engine.preview,Default::default());
    p.diffuse_bounce=false;
    assert!(!preview_gi_bounded_dispatch(c,&p,true,true));
}


/// An atlas offset belongs to the immutable GPU texture resource, never its
/// drawing layer or material graph label. The copies vector retains the Arc
/// until submission, so pointer identity cannot be recycled in this draw.
// CPU-only reuse of an already-packed staged atlas range. The first draw
// takes the ordinary opaque/material loader and atlas admission path. Later
// exact native direct-still emission Collection draws may reuse its offsets
// and actual UV metadata without reconstructing or retaining GPU producers.
#[derive(Clone,PartialEq)]
struct StagedEmissionKey {
    provider:String,source_layer:String,source_asset:String,time:Time,
    surface:Vec<u8>,files:Vec<String>,
}
struct StagedEmissionEntry {
    key:StagedEmissionKey,base:crate::mesh_texture::Texture,
    base_info:[f32;4],data_info:[f32;4],data_mips:u32,
}
fn copy_staged_base(t:&crate::mesh_texture::Texture)->crate::mesh_texture::Texture {
    debug_assert!(t.pixels.is_empty());
    crate::mesh_texture::Texture{levels:t.levels.clone(),mapping:t.mapping.clone(),width:t.width,height:t.height,pixels:vec![],uvs:t.uvs.clone()}
}
impl StagedEmissionEntry {
    fn replay(&self)->Self{Self{key:self.key.clone(),base:copy_staged_base(&self.base),base_info:self.base_info,data_info:self.data_info,data_mips:self.data_mips}}
}
fn staged_emission_key(doc:&Document,provider:&str,layer:&Layer,asset:&crate::document::ProjectItem,s:&crate::lighting::Surface,time:Time)->Option<StagedEmissionKey>{
    if asset.kind!="mesh"||asset.primitive.as_ref().is_none_or(|p|p.geometry.is_some())||layer.extrusion.is_some()
        ||layer.matte.is_some()||!layer.masks.is_empty()||layer.effects.iter().any(|e|e.enabled)||crate::roto::attached(doc,layer)
        ||!layer.animation_nodes.is_empty()||!layer.expressions.is_empty()||!layer.tracks.is_empty(){return None;}
    let files=crate::mesh_texture::staged_still_emission_files(doc,s)?;
    if files.iter().any(|x|x.len()>4096)||provider.len()>512||layer.id.len()>256||asset.id.len()>256{return None;}
    let surface=serde_json::to_vec(s).ok()?;if surface.len()>8192{return None;}
    Some(StagedEmissionKey{provider:provider.into(),source_layer:layer.id.clone(),source_asset:asset.id.clone(),time,surface,files})
}
#[derive(Default)]
struct ResidentAtlasIdentity{
    offsets:std::collections::HashMap<usize,usize>,
    // Weak identity retains the control block without retaining GPU pixels.
    // An expired strong Arc's address cannot be recycled while remembered.
    staged_witnesses:Vec<std::sync::Weak<crate::gpu_mesh_textures::GpuMeshTexture>>,
    staged_stable_offsets:std::collections::HashMap<[u8;32],usize>,
    staging:Option<crate::gpu_scene::StagedAtlas>,
}
impl ResidentAtlasIdentity{
    fn add(&mut self,texture:&std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>,mapping_code:f32,limit:usize,len:&mut usize,copies:&mut Vec<crate::gpu_scene::TextureAtlasCopy>,role:&str)->crate::Result<[f32;4]>{
        let key=std::sync::Arc::as_ptr(texture) as usize;
        let stable=if self.staging.is_some(){texture.stable_atlas_identity()}else{None};
        let staged_hit=stable.and_then(|id|self.staged_stable_offsets.get(&id).copied());
        let offset=if let Some(offset)=staged_hit{
            crate::profile_capture::count("3D staged immutable producer reuse texels",texture.atlas_texel_count()as u64);
            offset
        }else if let Some(&offset)=self.offsets.get(&key){
            crate::profile_capture::count("3D resident atlas exact resource reuse texels",texture.atlas_texel_count() as u64);
            offset
        }else{
            let count=texture.atlas_texel_count();
            let offset=*len;
            let end=offset.checked_add(count).filter(|end|*end<=limit).ok_or_else(||crate::error("GPU_UNSUPPORTED","scene3d",&format!("{role} atlas exceeds the resident scene budget")))?;
            if let Some(staged)=self.staging.as_mut(){
                staged.pack(texture,offset)?;
                self.staged_witnesses.push(std::sync::Arc::downgrade(texture));
                if let Some(id)=stable{self.staged_stable_offsets.insert(id,offset);}
            }else{copies.push(crate::gpu_scene::TextureAtlasCopy{offset,texture:texture.clone()});}
            self.offsets.insert(key,offset);
            *len=end;
            offset
        };
        // Mapping, UVs, filter and region shading remain per draw. Reusing
        // storage does not copy the first material's addressing/projection.
        Ok([crate::gpu_atlas_address::encode(offset),texture.width() as f32,texture.height() as f32,mapping_code])
    }
}

#[cfg(any(test,afs_atlas_qualification))]
#[cfg_attr(test,test)]
#[cfg_attr(test,ignore="Exclusive native Metal atlas identity proof")]
pub fn actual_resident_atlas_resource_identity_keeps_mapping_and_real_limits(){
    use crate::gpu_mesh_textures::{self,Interpretation};
    use std::sync::Arc;
    let make=|v:u8|{
        let image=image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(8,8,image::Rgba([v,64,128,255])));
        let decoded=crate::gpu_media::DecodedRaster::from_dynamic_image(&image,true).unwrap();
        Arc::new(gpu_mesh_textures::upload_decoded(&decoded,Interpretation::NumericData,true).unwrap())
    };
    let a=make(17);let b=make(31);let c=make(48);
    let n=a.atlas_texel_count();assert_ne!(a.readback_level(0).unwrap(),b.readback_level(0).unwrap());
    let mut cache=ResidentAtlasIdentity::default();let mut len=0;let mut copies=Vec::new();
    let x=cache.add(&a,1.,n*2,&mut len,&mut copies,"normal-map").unwrap();
    let y=cache.add(&a,2.,n*2,&mut len,&mut copies,"normal-map").unwrap();
    assert_eq!(x[..3],y[..3]);assert_ne!(x[3],y[3]);assert_eq!(len,n);assert_eq!(copies.len(),1);
    let z=cache.add(&b,1.,n*2,&mut len,&mut copies,"normal-map").unwrap();assert_ne!(x[0],z[0]);assert_eq!(len,n*2);
    assert!(cache.add(&c,1.,n*2,&mut len,&mut copies,"normal-map").is_err());assert_eq!(len,n*2);assert_eq!(copies.len(),2);
    let mut merge=crate::gpu_material_maps::SceneMergeCache::default();
    let inputs=||[Some(a.clone()),None,Some(b.clone()),None];
    let first=merge.merge(inputs(),[0.5,0.,1.,1.],false,false,&||false).unwrap();
    let repeat=merge.merge(inputs(),[0.5,0.,1.,1.],false,false,&||false).unwrap();
    assert!(Arc::ptr_eq(&first,&repeat));
    let legacy=crate::gpu_material_maps::merge(inputs(),[0.5,0.,1.,1.],false,&||false).unwrap();
    assert_eq!(first.readback_level(0).unwrap(),legacy.readback_level(0).unwrap());
    let varied=merge.merge(inputs(),[0.5,0.8,1.,1.],false,false,&||false).unwrap();
    assert!(!Arc::ptr_eq(&first,&varied));assert_ne!(first.readback_level(0).unwrap(),varied.readback_level(0).unwrap());
}

#[cfg(any(test,afs_atlas_qualification))]
#[cfg_attr(test,test)]
#[cfg_attr(test,ignore="Exclusive native Metal color/numeric and per-draw atlas settings proof")]
pub fn actual_shared_atlas_preserves_explicit_srgb_raw_numeric_and_per_draw_settings(){
    use std::sync::Arc;
    let dir=std::env::temp_dir().join(format!("af-atlas-color-{}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path=dir.join("same-128.png");
    image::RgbaImage::from_pixel(8,8,image::Rgba([128,128,128,255])).save(&path).unwrap();
    let mut doc=crate::editor::blank();
    let item="atlas-exact-color-numeric";
    doc.assets.push(crate::document::ProjectItem{
        path_geometry:None,primitive:None,shape:None,path:Some(path.to_str().unwrap().into()),duration:None,
        id:item.into(),name:"One explicit PNG".into(),kind:"image".into(),size:[8.,8.],color_linear:[1.;4],
    });
    crate::editor::feature(&mut doc,"project-items.v1");
    crate::editor::feature(&mut doc,"media-sources.v1");
    crate::source_color::set(&mut doc,item,crate::source_color::Interpretation::Srgb).unwrap();
    let (doc,a)=crate::primitives::add(&doc,"cube").unwrap();let (doc,b)=crate::primitives::add(&doc,"cube").unwrap();
    let layer=|id:&str|doc.composition().layers.iter().find(|l|l.id==id).unwrap();
    let t=Time::new(0,1).unwrap();let cancel=||false;
    let mut sa=crate::lighting::Surface::default();sa.texture=Some(item.into());sa.maps.normal=Some(item.into());
    sa.maps.roughness=Some(item.into());sa.maps.height=Some(item.into());sa.maps.occlusion=Some(item.into());
    sa.maps.cavity_strength=Some(0.2);sa.maps.displacement=0.1;
    let mut sb=sa.clone();sb.mapping.address=crate::mesh_texture::Address::Repeat;sb.mapping.scale=[3.,2.];
    sb.maps.cavity_strength=Some(0.8);sb.maps.displacement=0.7;
    let (color_meta,color)=crate::mesh_texture::load_gpu_base_source_for_surface(&doc,layer(&a),&sa,t,&cancel).unwrap().unwrap();
    let (normal_a,normal)=crate::mesh_texture::load_gpu_normal_source_for_surface(&doc,layer(&a),&sa,t,&cancel).unwrap().unwrap();
    let (normal_b,normal_repeat)=crate::mesh_texture::load_gpu_normal_source_for_surface(&doc,layer(&b),&sb,t,&cancel).unwrap().unwrap();
    assert!(Arc::ptr_eq(&normal.texture,&normal_repeat.texture));assert!(!Arc::ptr_eq(&normal.texture,&color.texture));
    assert_ne!(normal_a.mapping,normal_b.mapping);assert_eq!(normal_a.mapping.scale,[1.,1.]);assert_eq!(normal_b.mapping.scale,[3.,2.]);
    assert_eq!(color_meta.mapping,sa.mapping);
    let color_px=color.texture.readback_level(0).unwrap();let raw_px=normal.texture.readback_level(0).unwrap();
    let expected_srgb=((128./255.+0.055f32)/1.055).powf(2.4);let expected_raw=128./255.;
    for sample in &color_px{assert!((sample[0]-expected_srgb).abs()<0.00002,"sRGB prelighting {sample:?}");}
    for sample in &raw_px{assert!((sample[0]-expected_raw).abs()<0.00002,"raw numeric prelighting {sample:?}");}
    let mut merge=crate::gpu_material_maps::SceneMergeCache::default();
    let ma=crate::mesh_texture::load_gpu_maps_for_surface_reuse(&doc,layer(&a),&sa,t,&cancel,&mut merge).unwrap().unwrap();
    let mb=crate::mesh_texture::load_gpu_maps_for_surface_reuse(&doc,layer(&b),&sb,t,&cancel,&mut merge).unwrap().unwrap();
    assert!(Arc::ptr_eq(&ma.texture,&mb.texture));assert_eq!(ma.mapping,sa.mapping);assert_eq!(mb.mapping,sb.mapping);
    let legacy=crate::mesh_texture::load_gpu_maps_for_surface(&doc,layer(&a),&sa,t,&cancel).unwrap().unwrap();
    let packed=ma.texture.readback_level(0).unwrap();
    assert_eq!(packed,legacy.texture.readback_level(0).unwrap(),"exact legacy numeric RGBA bytes");
    for sample in &packed{
        assert!((sample[0]-expected_raw).abs()<0.00002,"Roughness raw {sample:?}");
        assert!((sample[3]-expected_raw).abs()<0.00002,"Height raw {sample:?}");
    }
    let mut atlas=ResidentAtlasIdentity::default();let mut len=0;let mut copies=Vec::new();
    let c=atlas.add(&color.texture,1.,1024,&mut len,&mut copies,"base").unwrap();
    let n=atlas.add(&normal.texture,normal_a.mapping.code(),1024,&mut len,&mut copies,"normal").unwrap();
    let n2=atlas.add(&normal_repeat.texture,normal_b.mapping.code(),1024,&mut len,&mut copies,"normal").unwrap();
    let x=atlas.add(&ma.texture,ma.mapping.code(),1024,&mut len,&mut copies,"data").unwrap();
    let y=atlas.add(&mb.texture,mb.mapping.code(),1024,&mut len,&mut copies,"data").unwrap();
    assert_ne!(c[0],n[0]);assert_eq!(n[..3],n2[..3]);assert_ne!(n[3],n2[3]);assert_eq!(x[..3],y[..3]);assert_ne!(x[3],y[3]);assert_eq!(copies.len(),3);
    assert_ne!(sa.maps.displacement,sb.maps.displacement);
    assert_ne!(crate::lighting::ambient_map_visibility(expected_raw as f64,1.,sa.maps.cavity_strength),
               crate::lighting::ambient_map_visibility(expected_raw as f64,1.,sb.maps.cavity_strength));
    eprintln!("actual same PNG sRGB {:.8}, raw Height/Roughness {:.8}/{:.8}; two per-draw mapping/strengths retained, shared storage {} texels in {} copies",color_px[0][0],packed[0][3],packed[0][0],len,copies.len());
    std::fs::remove_dir_all(dir).unwrap();
}

/// One immutable resident draw pass can contain many occurrences of the same
/// native instance material. Their placement/rigid delay does not change the
/// source material evaluation clock. Reuse its exact merged texture, not the
/// per-placement geometry, shading, or atlas identity. This cache never
/// crosses a document, render pass or frame.
#[derive(Clone, PartialEq)]
struct ResidentDataMapKey {
    owner: String,
    source_layer: String,
    source_asset: Option<String>,
    time: Time,
    route: u8,
    surface: Option<crate::lighting::Surface>,
}
struct ResidentDataMapReuse<T> {
    entries: std::collections::VecDeque<(ResidentDataMapKey, T, usize)>,
    bytes: usize,
}
impl<T: Clone> ResidentDataMapReuse<T> {
    const MAX_ENTRIES: usize = 16;
    const MAX_BYTES: usize = 128 * 1024 * 1024;
    fn new() -> Self {
        Self { entries: std::collections::VecDeque::new(), bytes: 0 }
    }
    fn get(&mut self, key: &ResidentDataMapKey) -> Option<T> {
        let i = self.entries.iter().position(|(k, _, _)| k == key)?;
        let entry = self.entries.remove(i)?;
        let value = entry.1.clone();
        self.entries.push_back(entry);
        Some(value)
    }
    fn insert(&mut self, key: ResidentDataMapKey, value: T, bytes: usize) {
        if bytes > Self::MAX_BYTES || crate::gpu_scene::staged_atlas_active() { return; }
        while self.entries.len() >= Self::MAX_ENTRIES || self.bytes + bytes > Self::MAX_BYTES {
            if let Some((_, _, size)) = self.entries.pop_front() { self.bytes -= size; }
            else { break; }
        }
        self.bytes += bytes;
        self.entries.push_back((key, value, bytes));
    }
}

#[cfg(test)]
#[test]
fn placement_data_map_reuse_is_bounded_and_does_not_alias_owners_routes_or_time() {
    let key = ResidentDataMapKey {
        owner: "controller".into(), source_layer: "layer".into(), source_asset: Some("mesh".into()),
        time: Time { num: 0, den: 1 }, route: 1, surface: None,
    };
    let mut cache = ResidentDataMapReuse::new();
    cache.insert(key.clone(), None::<u32>, 0);
    assert_eq!(cache.get(&key), Some(None));
    for variant in 0..4 {
        let mut distinct = key.clone();
        match variant { 0 => distinct.owner.push('2'), 1 => distinct.source_asset = None,
            2 => distinct.route = 2, _ => distinct.time.num = 1 }
        assert_eq!(cache.get(&distinct), None);
    }
    for i in 0..20 { let mut k=key.clone(); k.owner=format!("controller-{i}"); cache.insert(k,Some(i),16*1024*1024); }
    assert!(cache.entries.len()<=8);
    assert!(cache.bytes<=ResidentDataMapReuse::<Option<u32>>::MAX_BYTES);
    assert_eq!(cache.get(&key),None);
}

fn composite_draws(
    draws:&[crate::mograph3d::Draw<'_>],
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    pixels: &mut [[f32; 4]],
    nesting: usize,
    accelerated: bool,
    mut collect: Option<&mut Vec<crate::scene_lights::Occluder>>,
    mut collect_transparent: Option<&mut Vec<crate::scene_lights::TransparentOccluder>>,
    mut collect_reflection: Option<&mut crate::ray_scene::ReflectionCollection>,
    resident_output: bool,
    gpu_background: Option<&crate::gpu_frame::GpuFrame>,
    cancelled: &dyn Fn() -> bool,
    aperture:[f64;2],
    depth_preview_crop:Option<[u32;2]>,
    region:Option<crate::region_render::RegionRect>,
    review_target:Option<render::RenderTarget>,
) -> Result<Option<crate::gpu_frame::GpuFrame>> {
    let wire_scope=WIRE_CAPTURE.with(|v|v.borrow().as_ref().map(|c|c.doc));
    let wire_capture=wire_scope==Some(doc as *const Document);
    if wire_scope.is_some()&&!wire_capture{return Err(crate::error("UNSUPPORTED_WIREFRAME","viewport","Geometry Height/density dependency cannot trigger a nested shaded 3D render"));}
    // CPU-only immutable metadata scope: no retained GPU texture/resource
    // references, even during pressure staging. Nested render docs revalidate.
    let _material_scope=(!wire_capture).then(||crate::workflows::begin_material_preparation_scope(doc));
    let _scene_profile=crate::profile_capture::scope(if wire_capture{"3D wireframe geometry-only capture"}else if collect_reflection.is_some() {"3D / CPU ray geometry prepass"}
        else if collect.is_some() {"3D / shadow and AO caster prepass"}else{"3D / scene preparation and raster (inclusive)"});
    let accelerated = accelerated
        && if gpu_background.is_some() {
            crate::gpu_scene::eligible_with_background(doc, layers)
        } else {
            crate::gpu_scene::eligible(doc, layers)
        };
    if resident_output && !accelerated && collect.is_none() {
        return Err(crate::error(
            "GPU_UNSUPPORTED",
            "scene3d",
            "scene is not eligible for resident GPU rasterization",
        ));
    }
    // Preserve the legacy reference cap. The resident route follows the
    // actual requested device binding limit and the scene shader's exact-f32
    // texel-index range; final packed-byte and whole-scene budgets are checked
    // again before GPU allocation.
    let atlas_texel_limit = if resident_output {
        {let cap=crate::gpu_scene::max_scene_atlas_texels()?;if collect.is_some()||collect_reflection.is_some(){cap.min(1<<25)}else{cap}}
    } else {
        4_194_304
    };
    let wire_width=crate::scene_render_settings::wireframe_active(doc).map_or(0,|v|(v*256.).round()as u32);
    let mut triangles = crate::gpu_scene::RasterPlan::default();
    let mut project_cameras:Vec<[[f32;4];6]>=Vec::new();
    let mut static_face_ranges:Vec<crate::gpu_scene::StaticFaceRange>=Vec::new();
    let mut local_raster=crate::gpu_local_raster::Plan::default();
    let mut atlas = Vec::new();
    let mut atlas_len = 0usize;
    let mut cpu_atlas_copies = Vec::new();
    let mut atlas_copies = Vec::new();
    let mut atlas_items = std::collections::HashMap::new();
    let mut resident_data_maps = ResidentDataMapReuse::new();
    let mut resident_merge_cache=crate::gpu_material_maps::SceneMergeCache::default();
    let mut resident_atlas_identity=ResidentAtlasIdentity::default();
    // At most 32 exact native raw-chart entries; no GPU Arc ownership.
    let mut staged_emission_replays=Vec::<StagedEmissionEntry>::new();
    let mut resident_optical_maps = ResidentDataMapReuse::new();
    let c = doc.composition();
    let projection = review_target.map_or_else(
        ||render::viewport_projection(doc).unwrap_or([0.,0.,1.,c.width as f64,c.height as f64]),
        |target|[0.,0.,1./target.divisor as f64,target.authored[0] as f64,target.authored[1] as f64]);
    let [raster_width,raster_height]=review_target.map_or([c.width,c.height],|t|t.extent);
    triangles.fog_depth_capture=resident_output&&collect.is_none()&&collect_reflection.is_none()&&region.is_none()
        &&crate::gpu_preview_depth::capture_requested(doc,time,[raster_width,raster_height]);
    let (source_width, source_height) = (projection[3], projection[4]);
    if ![1, 4, 16, 64].contains(&c.scene_samples)
        || raster_width == 0
        || raster_height == 0
        || if resident_output {
            raster_width > crate::document::MAX_GPU_CANVAS_DIMENSION
                || raster_height > crate::document::MAX_GPU_CANVAS_DIMENSION
                || raster_width as u64 * raster_height as u64 > crate::document::MAX_GPU_CANVAS_PIXELS
        } else {
            raster_width as u64 * raster_height as u64 > crate::document::MAX_PIXELS as u64
        }
        || (resident_output && !pixels.is_empty())
        || (!resident_output
            && collect.is_none()
            && pixels.len() != raster_width as usize * raster_height as usize)
    {
        return Err(crate::error(
            "INVALID_VALUE",
            "scene3d",
            "Bounded dimensions, matching output and 1/4/16/64 samples required",
        ));
    }
    let passes = if wire_capture { crate::scene_render_settings::Passes {
        direct_lights:false,direct_shadows:false,environment_diffuse:false,environment_reflections:false,
        background_transmission:false,geometry_ao:false,scene_reflections:false,reflection_denoise:false,scene_refraction:false,
        ..Default::default()
    }}else{crate::scene_render_settings::effective(doc)};
    let lens=if wire_capture{crate::scene_render_settings::Lens::default().into()}else{crate::scene_render_settings::effective_lens(doc,time)?};
    let stage_atlas_for_visible=crate::gpu_scene::StagedAtlas::enabled()&&resident_output&&collect.is_none()&&collect_reflection.is_none()&&lens.radius==0.
        &&!passes.wavefront_diffuse_gi&&!passes.wavefront_banded_residency&&depth_preview_crop.is_none()
        &&(gpu_background.is_none()||!doc.required_features.iter().any(|feature|feature=="screen-refraction.v1")
            ||!staged_background_has_transmitting_draw(doc,draws,time));
    if !stage_atlas_for_visible&&collect.is_none()&&collect_reflection.is_none()&&crate::gpu_atlas_address::paged_requested()&&atlas_texel_limit>1<<25{
        return Err(crate::error("GPU_UNSUPPORTED","scene3d","Two-page exact atlas candidate requires staged ordinary scene scope"));
    }
    // Same authored sample grid and complete lighting. Never alter legacy CPU/flat raster.
    // The resident Preview worker must remain cancellable for expensive
    // authored GI. This is a scheduling guard, not a pass/sample override.
    // It is independent of the saved developer flag and never affects Final.
    let automatic_preview_batches=preview_gi_bounded_dispatch(c,&passes,resident_output,crate::scene_render_settings::preview_detail_active());
    if automatic_preview_batches&&!passes.bounded_scene_dispatch{
        crate::profile_capture::count("3D preview automatic bounded GI scheduling",1);
    }
    let responsive_optics=preview_optics_bounded_dispatch(c,&passes,resident_output,crate::scene_render_settings::preview_detail_active(),
        resident_output&&crate::gpu_context::shared().is_ok_and(|g|g.interactive_optical_batch_active()));
    if responsive_optics&&!passes.bounded_scene_dispatch{
        crate::profile_capture::count("3D preview automatic bounded optical scheduling",1);
    }
    triangles.bounded_scene_dispatch=resident_output && (passes.bounded_scene_dispatch||automatic_preview_batches||responsive_optics);
    triangles.wavefront_diffuse_gi=resident_output&&passes.wavefront_diffuse_gi&&passes.bounded_scene_dispatch&&passes.diffuse_bounce&&passes.directional_diffuse_transport&&passes.diffuse_gi_denoise&&passes.diffuse_path_samples>0;
    triangles.wavefront_banded_residency=triangles.wavefront_diffuse_gi&&passes.wavefront_banded_residency;
    let entries=if passes.direct_lights{crate::scene_lights::resolved_with_ids(doc,time)?}else{Vec::new()};
    // Preserve geometric slot order and the exact legacy Ambient fold.
    let mut ambient=[0.;3];let mut lights=Vec::new();let mut light_ids=Vec::new();let mut ambient_ids=Vec::new();
    for (id,l) in entries{
        if l.source.kind==crate::scene_lights::Kind::Ambient{
            let rgb=l.source.color.map(|c|l.source.intensity*c);
            for (a,c) in ambient.iter_mut().zip(rgb){*a+=c;}
            ambient_ids.push((id,rgb));
        }else{light_ids.push(id);lights.push(l);}
    }
    if crate::scene_render_settings::hardware_active(doc){
        // One direct area sample keeps the artist's authored emitter center,
        // color and intensity without expensive multi-sample area shading.
        for light in &mut lights {if let Some(rect)=light.area.as_mut(){rect.samples=1;}}
    }
    for (i, light) in lights.iter().enumerate() {
        if let Some(rect)=light.area {
            let row=&mut triangles.cones.get_or_insert([[0.;8];8])[i];
            row[..3].copy_from_slice(&rect.u.map(|x|x as f32));
            row[4..7].copy_from_slice(&rect.v.map(|x|x as f32));
            row[3]=rect.samples as f32;
            if rect.shape==crate::scene_lights::AreaShape::Disk{row[7]=1.;}
        } else if light.source.kind == crate::scene_lights::Kind::Spot {
            let row = &mut triangles.cones.get_or_insert([[0.; 8]; 8])[i];
            row[..3].copy_from_slice(&light.emission.map(|v| v as f32));
            row[3..5].copy_from_slice(&light.source.cone_cosines().map(|v| v as f32));
            if let Some(doors)=light.barn_doors{
                row[5]=1.;
                triangles.barn_doors.get_or_insert([[0.;16];8])[i]=doors.packet();
            }
        }
    }
    if !passes.direct_shadows { for light in &mut lights { light.source.shadows = false; } }
    let (mut environment, reflection, gpu_reflection, reflection_rotation) = if collect.is_some() {
        // Shadow collection needs only caster geometry and material metadata.
        // Loading an environment here decodes pixels and builds SH/reflection
        // data that cannot affect the occluder list.
        ([[0.; 3]; 9], None, None, 0.)
    } else if resident_output {
        let scene = crate::gpu_environment::load_scene(doc)?;
        (scene.coefficients, None, scene.reflection, scene.rotation)
    } else {
        let (coefficients, reflection) = crate::environment::load_scene(doc)?;
        let rotation = reflection.as_ref().map_or(0.0, |map| map.rotation);
        (coefficients, reflection, None, rotation)
    };
    let receiver_links=crate::light_linking::Runtime::new(doc,&light_ids,&ambient_ids,environment[0])?;
    if let Some(table)=receiver_links.gpu_table(){triangles.link_sh0=Some(table);triangles.cones.get_or_insert([[0.;8];8]);}
    if ambient!=[0.;3] {
        for (coefficient,value) in environment[0].iter_mut().zip(ambient){*coefficient+=value/0.2820947918;}
    }
    let has_reflection = reflection.is_some() || gpu_reflection.is_some();
    if let Some(texture) = &gpu_reflection {
        atlas_len = texture.atlas_texel_count();
        atlas_copies.push(crate::gpu_scene::TextureAtlasCopy {
            offset: 0,
            texture: texture.clone(),
        });
    } else if let Some(map) = &reflection {
        if resident_output {
            atlas_len = map.pixels.len();
            cpu_atlas_copies.push(crate::gpu_scene::CpuTextureAtlasCopy {
                offset: 0,
                pixels: map.pixels.clone(),
            });
        } else {
            atlas.extend_from_slice(&map.pixels);
            atlas_len = atlas.len();
        }
    }
    if atlas_len > atlas_texel_limit {
        return Err(crate::error(
            "GPU_RESOURCE_BUDGET",
            "scene3d",
            "environment atlas exceeds the resident scene budget",
        ));
    }
    let mut occluders = Vec::new();
    let mut transparent_occluders = Vec::new();
    let mut image_casters = Vec::new();
    let mut reflection_collection=crate::ray_scene::ReflectionCollection::default();
    // The GPU shades only after its entire geometry/atlas packet is built.
    // The independent CPU raster shades one layer at a time; gather the
    // complete ray scene first so later/offscreen objects can be reflected.
    // No additional production GPU texture decode or upload is incurred.
    if collect.is_none() && (passes.scene_reflections || passes.scene_refraction) && !accelerated {
        let mut unused=Vec::new();
        composite_resolved(draws,doc,layers,time,pixels,nesting,false,Some(&mut unused),None,
            Some(&mut reflection_collection),false,None,cancelled)?;
    }
    let scatter_active=!wire_capture&&crate::scene_render_settings::effective_engine(doc).supports(crate::scene_render_settings::Capability::Subsurface)
        && !crate::scene_render_settings::layout_active(doc)
        && doc.required_features.iter().any(|f|f=="subsurface.v1")
        && (layers.iter().any(|l|crate::lighting::surface(doc,&l.id).is_some_and(|s|s.subsurface>0.))||draws.iter().any(|d|crate::geometry_material::instance_authored_subsurface(doc,d.receiver)));
    if passes.diffuse_bounce && !accelerated && collect.is_none(){
        return Err(crate::error("GPU_UNSUPPORTED","diffuse_bounce","Indirect light needs a GPU ray scene"));
    }
    if scatter_active && !accelerated && collect.is_none(){
        return Err(crate::error("GPU_UNSUPPORTED","subsurface","Single scattering needs the GPU ray scene"));
    }
    // Local float affine replay has been qualified for directional/point
    // lighting and existing opaque reflections, not cone/area boundaries
    // or the expanded optical paths. A combined dense Spotlight test
    // exceeded the RGB parity gate. Preserve the exact world stream for
    // those domains instead of widening that optical tolerance.
    let local_optical_refusal=if lights.iter().any(|l|l.source.intensity>0.
        && matches!(l.source.kind,crate::scene_lights::Kind::Spot|crate::scene_lights::Kind::Area)) {
        Some("Spot/Area light visibility is not qualified for local raster replay")
    } else if passes.geometry_ao || passes.diffuse_bounce || passes.scene_refraction
        || scatter_active || lens.radius!=0.
        || layers.iter().any(|l|crate::scene_render_settings::surface(doc,&l.id).is_some_and(|s|s.enabled&&s.transmission>0.)) {
        Some("AO, GI, dielectric transmission, SSS or lens optics require exact world raster replay")
    } else {None};
    let collect_ray_now=collect_reflection.is_some() || (collect.is_none()&&accelerated&&(passes.scene_reflections||passes.scene_refraction||scatter_active||passes.diffuse_bounce));
    if collect.is_none() && (passes.geometry_ao || lights.iter().any(|l| l.source.shadows)) {
        let target=&occluders as *const Vec<crate::scene_lights::Occluder> as usize;
        let shadow_collect=||composite_resolved(draws,
            doc,
            layers,
            time,
            pixels,
            nesting,
            false,
            Some(&mut occluders),
            Some(&mut transparent_occluders),
            None,
            resident_output,
            gpu_background,
            cancelled,
        );
        // Qualified resident direct opaque Boolean route only. AO, secondary
        // GI/reflections/refractions/SSS retain exact original world geometry.
        if accelerated&&resident_output&&!passes.geometry_ao&&!collect_ray_now&&!scatter_active
            &&passes.local_opaque_shadow_acceleration&&!crate::instance_ray_bvh::local_shadow::active(){
            let (result,packet)=crate::instance_ray_bvh::local_shadow::capture(target,shadow_collect);
            result?;
            triangles.local_shadow=packet;
        }else{let mut shadow_collect=shadow_collect;shadow_collect()?;}
        if stage_atlas_for_visible{crate::profile_capture::count("3D pressure staged caster prepass completed before atlas allocation",1);}
    }
    // Caster collection above is native, synchronous and owns its own
    // temporary numeric maps/texture references. Their lifetimes must end
    // before reserving the F32 atlas for the visible/ray draw. Neither pass
    // loses genuine Height, opacity, shadow or source-clock evaluation.
    if stage_atlas_for_visible{
        resident_atlas_identity.staging=Some(crate::gpu_scene::StagedAtlas::begin_cancelable(atlas_texel_limit,cancelled)?);
        if gpu_background.is_some(){crate::profile_capture::count("3D staged exact retained background admission",1);}
        if region.is_some(){crate::profile_capture::count("3D staged native original-coordinate region admission",1);}
    }
    let samples = c.scene_samples as usize;
    let grid = if samples == 64 {
        8
    } else if samples == 16 {
        4
    } else if samples == 4 {
        2
    } else {
        1
    };
    let offsets: Vec<[f64; 2]> = (0..samples)
        .map(|i| {
            [
                (i % grid) as f64 / grid as f64 + 0.5 / grid as f64,
                (i / grid) as f64 / grid as f64 + 0.5 / grid as f64,
            ]
        })
        .collect();
    let width = raster_width as usize;
    let height = raster_height as usize;
    // Keep one immutable copy for screen-space transmission. It is the
    // composited input to this contiguous 3D group, so later transmissive
    // layers cannot accidentally sample their own output.
    let needs_cpu_background = !resident_output
        && collect.is_none()
        && layers.iter().any(|layer| {
            crate::scene_render_settings::surface(doc, &layer.id)
                .is_some_and(|surface| surface.transmission > 0.)
        });
    let background = if needs_cpu_background {
        #[cfg(test)]
        CPU_TRANSMISSION_BACKGROUND_PIXELS.with(|count| {
            count.set(count.get().saturating_add(pixels.len()));
        });
        pixels.to_vec()
    } else {
        Vec::new()
    };
    let default_focal = source_width.max(source_height) * 1.5;
    let camera = crate::scene_render_settings::active_camera(doc,time);
    let focal = camera
        .and_then(|l| l.camera.as_ref())
        .map_or(default_focal, |camera| camera.zoom);
    triangles.layout_contact=crate::scene_render_settings::layout_contact_active(doc);
    if let Some(crop)=depth_preview_crop {
        triangles.depth_dof_preview=Some(crate::gpu_depth_dof::Params{crop,
            recip_focus:(1.0/lens.focus_distance) as f32,
            aperture_projection:(lens.radius*focal*projection[2]) as f32});
    }
    let projection_offset = camera
        .and_then(|l| l.camera.as_ref())
        .map_or([0.; 2], |camera| camera.projection_offset);
    // Off-axis projection keeps the chosen focus plane invariant.
    let projection_offset=if aperture==[0.;2]{projection_offset}else{
        std::array::from_fn(|i|projection_offset[i]+aperture[i]*focal/lens.focus_distance)
    };
    let mut depth = if accelerated || collect.is_some() {
        Vec::new()
    } else {
        vec![f64::NEG_INFINITY; width * height * samples]
    };
    let mut front = if collect.is_some() || resident_output {
        Vec::new()
    } else {
        vec![[0f32; 4]; width * height * if accelerated { 1 } else { samples }]
    };
    let reference_catchers = !accelerated
        && collect.is_none()
        && layers
            .iter()
            .any(|layer| crate::camera_solve::is_shadow_catcher(doc, &layer.id));
    let mut catcher_samples = if reference_catchers {
        vec![(f64::NEG_INFINITY, 0.); front.len()]
    } else {
        Vec::new()
    };
    // Initial physical Instance relief tier admits at most 16 raw Cube draws
    // globally per pass (12 base faces × 4^4 subdivision < 65,535).
    // Existing exact scene/ray/caster budgets remain independently checked.
    let mut instance_relief_draws=0usize;
    for (scene_layer_index,draw) in draws.iter().enumerate() {
        if let Some(staged)=resident_atlas_identity.staging.as_ref(){staged.reclaim_idle_producers()?;}
        let layer=&draw.layer;
        let receiver_mask=receiver_links.mask(draw.receiver);
        let receiver_sh0=receiver_links.sh0(receiver_mask);
        let receiver_environment=receiver_sh0.map(|sh0|{let mut e=environment;e[0]=sh0;e});
        let occurrence=draw.id();
        let _layer_profile=crate::profile_capture::scope_named(||format!("3D layer / {} ({})",layer.name,if collect_reflection.is_some(){"ray prepass"}else if collect.is_some(){"caster prepass"}else{"visible"}));
        if cancelled() {
            return Err(crate::error(
                "CANCELLED",
                "scene3d",
                "scene preparation cancelled",
            ));
        }
        // Source-local native normalization, rotation and Y reflection are
        // evaluated by base_vertex. Subtract its authored translation there,
        // leaving exactly one placement transform shared by all scene passes.
        let modifier_matrix = draw.placement.as_ref().map_or_else(
            ||crate::modifiers::render_matrix(doc,layer),
            |p|std::array::from_fn(|i|std::array::from_fn(|j|p.world[i*4+j]))
        );
        let parent_matrix = if draw.placement.is_some(){crate::parenting3d::correction_without_spatial(doc,layer,time)?}
            else{crate::parenting3d::correction(doc,layer,time)?};
        let modified = |p: [f64; 3]| {
            crate::parenting3d::point(parent_matrix, crate::modifiers::point3(modifier_matrix, p))
        };
        let view = camera
            .map(|l| crate::rigging::evaluated_transform(doc,l,layer.render_time.unwrap_or(time)))
            .transpose()?
            .flatten();
        let camera_position=view.as_ref().map_or(
            crate::scene_render_settings::implicit_camera_position(c,source_width,source_height),|v|v.position);
        let camera_rotation=view.as_ref().map(|v|v.rotation.map(|r|(-r).to_radians().sin_cos()));
        let camera_position=if aperture==[0.;2]{camera_position}else{
            let mut displacement=[aperture[0],aperture[1],0.];
            if let Some(rotation)=camera_rotation{
                for (axis,(a,b)) in [(1,2),(2,0),(0,1)].into_iter().enumerate(){
                    let (s,c)=rotation[axis];
                    let x=displacement[a];
                    displacement[a]=x*c+displacement[b]*s;
                    displacement[b]=displacement[b]*c-x*s;
                }
            }
            std::array::from_fn(|i|camera_position[i]+displacement[i])
        };
        let camera_point = |mut p: [f64; 3]| {
            for i in 0..3 {p[i]-=camera_position[i];}
            if let Some(rotation)=camera_rotation {
                for (axis,(a,b)) in [(1,2),(2,0),(0,1)].into_iter().enumerate().rev() {
                    let (s,co)=rotation[axis];
                    let x=p[a]*co-p[b]*s;
                    p[b]=p[a]*s+p[b]*co;
                    p[a]=x;
                }
            }
            [
                p[0] + source_width * 0.5,
                p[1] + source_height * 0.5,
                p[2] + focal,
            ]
        };
        if draw.placement.is_none() && !evaluate::layer_active(layer, time) {
            continue;
        }
        if layer.camera.is_some() || layer.kind == "null" {
            continue;
        }
        // Evaluate only the rigid source transform/opacity on the
        // delayed instance clock. Camera, controller, material/texture,
        // shared source geometry and lighting keep their original time.
        let (sampled_source,source_sample)=crate::mograph::source_sample_at_delay(layer,time,draw.placement.as_ref().and_then(|p|p.source_delay).unwrap_or(0.))?;
        let Some(object) = crate::rigging::evaluated_transform(doc,&sampled_source,source_sample)? else {
            continue;
        };
        let object_rotation=object.rotation.map(|r|r.to_radians().sin_cos());
        let (position, mut opacity) = evaluate::layer_values(&sampled_source, source_sample)?;
        if let Some(p)=&draw.placement { opacity *= p.opacity; }
        let extrusion = if layer.extrusion.is_some() {
            Some(crate::text3d::geometry(doc, layer)?)
        } else {
            None
        };
        let text_surfaces = extrusion.as_ref().map(|_| {
            let (mut surfaces, alpha) = crate::text3d::surfaces(doc, layer);
            for s in &mut surfaces {crate::scene_render_settings::effective_engine(doc).project_surface(s);}
            if !passes.background_transmission { for s in &mut surfaces { s.transmission = 0.; } }
            (surfaces, alpha)
        });
        if let Some((_, alpha)) = &text_surfaces {
            opacity *= alpha;
        }
        let transform = if layer.spatial_coordinates {
            crate::document::Transform {
                anchor: layer.spatial_anchor,
                ..Default::default()
            }
        } else {
            evaluate::transform(layer, time)?
        };
        let item = draw.asset_override.or(layer.source.as_deref())
            .and_then(|id| doc.assets.iter().find(|a| a.id == id));
        let procedural=item.and_then(crate::geometry::recipe).map(|g|crate::geometry::evaluate(doc,g,time)).transpose()?;
        let source_time = evaluate::source_time(layer, time)?;
        if item.is_some_and(|item| {
            item.kind == "video"
                && item
                    .duration
                    .is_some_and(|duration| source_time.seconds() >= duration)
        }) {
            continue;
        }
        let is_mesh = item.is_some_and(|item| item.kind == "mesh");
        let nested_composition_source = layer.source.as_ref().is_some_and(|source| {
            doc.compositions
                .iter()
                .any(|composition| &composition.id == source)
        });
        let selected_collection_material=draw.collection_material.as_ref().filter(|_|!crate::scene_render_settings::layout_active(doc));
        let staged_emission_candidate=if resident_output&&accelerated&&!wire_capture&&collect.is_none()&&collect_reflection.is_none()
            &&resident_atlas_identity.staging.is_some()&&is_mesh&&opacity==1.&&draw.placement.is_some(){
            selected_collection_material.zip(draw.collection_material_id.as_deref()).zip(item).and_then(|((surface,provider),asset)|staged_emission_key(doc,provider,layer,asset,surface,time))
        }else{None};
        let staged_emission_hit=staged_emission_candidate.as_ref().and_then(|key|staged_emission_replays.iter().find(|entry|&entry.key==key).map(StagedEmissionEntry::replay));
        if staged_emission_hit.is_some(){
            crate::render::check_cancelled(cancelled)?;
            crate::profile_capture::count("3D staged Collection emission preloader replay",1);
        }
        let draw_surface=if let Some(choice)=selected_collection_material{
            let mut surface=choice.clone();
            if staged_emission_hit.is_none()&&!wire_capture&&!surface.mapping.triplanar()&&!crate::face_materials::scalar(&surface)
                &&!(if crate::lighting::emission_mask(&surface){
                    crate::mesh_texture::opaque_base_for_emission_mask(doc,&surface,time,resident_output,cancelled)?
                }else{crate::mesh_texture::opaque_base_for_mapped_secondary(doc,&surface,cancelled)?}){
                return Err(crate::error("INVALID_COLLECTION_MATERIAL",draw.receiver,"Material Collection UV provider needs an actual fully opaque base still"))
            }
            if let Some(src)=crate::scene_render_settings::surface(doc,&layer.id){surface.smooth=src.smooth;surface.imported_normals=src.imported_normals;}
            crate::scene_render_settings::effective_engine(doc).project_surface(&mut surface);surface.maps.suppress_inactive_closed_height();Some(surface)
        } else if wire_capture{crate::geometry_material::instance_wire_surface(doc,draw.receiver,layer,cancelled)?}
        else {crate::geometry_material::instance_draw_surface(doc,draw.receiver,layer,cancelled)?};
        let independent_material=selected_collection_material.is_some()||draw.receiver!=layer.id&&crate::geometry_material::instance_whole_override(doc,draw.receiver);
        // A field/density may retain stable occurrence IDs at exactly zero
        // weight. Such a draw contributes neither visible pixels nor a
        // caster/ray surface. Skip it before triplanar opacity/Height work;
        // intermediate opacity is still unsupported and never promoted.
        // Restrict to this new graph-projected controller domain so legacy
        // UV/scalar draw ordering and saved output remain byte-exact.
        if independent_material&&draw.placement.is_some()&&opacity==0.
            &&(draw_surface.as_ref().is_some_and(|s|s.mapping.triplanar()||s.subsurface>0.||crate::lighting::emission_mask(s))
                ||crate::scene_render_settings::layout_active(doc)&&crate::geometry_material::instance_authored_triplanar(doc,draw.receiver)){continue;}
        // Native loaders need the actual evaluated item's UV chart, not the
        // original raw source UV count. This ephemeral descriptor never
        // enters the document, graph, project tree or geometry plan.
        let texture_descriptor=if independent_material{draw.asset_override.map(|id|{let mut l=(**layer).clone();l.source=Some(id.into());l})}else{None};
        let texture_layer=texture_descriptor.as_ref().unwrap_or(layer);
        // Atlas/data/normal IDs must vary by the actual bucket provider and
        // selected native asset chart, not just the controller. Otherwise
        // two material entries sharing dimensions could alias one atlas row.
        let collection_texture_owner=selected_collection_material.and(draw.collection_material_id.as_ref()).map(|provider|
            format!("collection-material:{}:{}:{}:{}:{}:{}",draw.receiver.len(),draw.receiver,provider.len(),provider,
                texture_layer.source.as_deref().unwrap_or("").len(),texture_layer.source.as_deref().unwrap_or("")));
        let texture_owner=collection_texture_owner.as_deref().unwrap_or(if independent_material{draw.receiver}else{layer.id.as_str()});

        let shadow_collection = collect.is_some();
        let catcher = crate::camera_solve::is_shadow_catcher(doc, &layer.id);
        let holdout=doc.required_features.iter().any(|f|f==crate::lighting::HOLDOUT_FEATURE) && crate::lighting::surface(doc,&layer.id)
            .is_some_and(|s|s.model==crate::lighting::Model::Holdout);
        // A holdout is a camera-depth matte, never a secondary transport surface.
        if holdout && (opacity!=1.||draw.placement.is_some()||!crate::lighting::holdout_layer_compatible(doc,layer)){
            return Err(crate::error("UNSUPPORTED_MATERIAL",&layer.id,"Holdout needs an opaque direct native geometry instance"));
        }
        if wire_capture{
            if opacity==0.{continue;}
            if catcher||holdout||layer.matte.is_some()||!layer.masks.is_empty()||layer.effects.iter().any(|e|e.enabled)
                ||crate::roto::attached(doc,layer)||(!is_mesh&&extrusion.is_none()&&layer.shape.is_some()){
                return Err(crate::error("UNSUPPORTED_WIREFRAME",&layer.id,"Native geometry-depth overlay refuses holdout/catcher, masks, effects, roto, or non-rectangular 3D source coverage"));
            }
        }
        if (catcher||holdout) && shadow_collection {
            continue;
        }
        let material_profile=crate::profile_capture::scope("3D / material and texture preparation");
        let has_base_texture = item
            .is_some_and(|item| matches!(item.kind.as_str(), "image" | "video"))
            || draw_surface.clone()
                .is_some_and(|surface| surface.texture.is_some())
            || draw_surface.clone()
                .is_some_and(|surface| surface.maps.workflow.contains_key("Image"));
        let has_base_texture = has_base_texture
            || draw_surface.clone()
                .is_some_and(|surface| surface.maps.recipes.contains_key("Image"))
            || text_surfaces.as_ref().is_some_and(|(surfaces, _)| {
                surfaces
                    .iter()
                    .any(|s| s.texture.is_some() || s.maps.workflow.contains_key("Image"))
            });
        let solid_plane = layer.shape.is_none()
            && layer.kind == "solid"
            && !nested_composition_source
            && item.is_none_or(|a| a.kind == "solid" && a.path_geometry.is_none())
            && layer.masks.is_empty()
            && layer.effects.iter().all(|e| !e.enabled);
        let plane_surface = solid_plane.then(|| {
            draw_surface.clone().unwrap_or_else(|| {
                let rgba = evaluate::material(doc, layer).1;
                crate::lighting::Surface {
                    enabled: c.layers.iter().any(|l| l.light.is_some()),
                    color: [rgba[0], rgba[1], rgba[2]],
                    specular: 0.,
                    ..Default::default()
                }
            })
        });
        let lit_plane = plane_surface.as_ref().is_some_and(|s| s.enabled);
        if lit_plane {
            opacity *= evaluate::material(doc, layer).1[3];
        }

        let resident_image_video_plane_source = resident_output
            && !is_mesh
            && layer.matte.is_none()
            && !crate::roto::attached(doc, layer)
            && layer.masks.is_empty()
            && layer.shape.is_none()
            && layer.effects.iter().all(|effect| !effect.enabled)
            && item.is_some_and(|item| matches!(item.kind.as_str(), "image" | "video"));
        let prepared_surface = draw_surface.clone();
        let emission_mask=!wire_capture&&prepared_surface.as_ref().is_some_and(crate::lighting::emission_mask);
        if emission_mask {
            let surface=prepared_surface.as_ref().unwrap();
            if !is_mesh||!resident_output||(!accelerated&&!(collect.is_some()&&collect_reflection.is_none()))||independent_material&&!(selected_collection_material.is_some()&&draw.collection_material_id.is_some())||opacity!=1.||layer.matte.is_some()||!layer.masks.is_empty()
                ||layer.effects.iter().any(|e|e.enabled)||staged_emission_hit.is_none()&&!crate::mesh_texture::opaque_base_for_emission_mask(doc,surface,time,resident_output,cancelled)?{
                return Err(crate::error("UNSUPPORTED_MATERIAL",&layer.id,"Emission Mask needs native opaque direct mesh with proven opaque base and no masks/effects/mattes/independent material override"));
            }
        }

        let scalar_projected_height=prepared_surface.as_ref().is_some_and(|s|crate::lighting::scalar_triplanar_height(s)||s.mapping.triplanar()&&s.texture.is_none()&&s.maps.is_empty()&&crate::lighting::surface(doc,&layer.id).is_some_and(|original|crate::lighting::scalar_triplanar_height(&original)));
        if scalar_projected_height&&(!is_mesh||opacity!=1.||independent_material){return Err(crate::error("UNSUPPORTED_MATERIAL",&layer.id,"Scalar-base triplanar Height requires an opaque direct native mesh, not an independent Instance"));}
        // Projection is needed only to sample the geometric Height before
        // the world triangles are emitted. Once consumed, appearance is
        // ordinary scalar PBR; there is no invented color image or base atlas.
        let triplanar=prepared_surface.as_ref().is_some_and(|s|s.mapping.triplanar())&&!scalar_projected_height;
        if !wire_capture&&triplanar&&(opacity!=1.||!(if independent_material{
            crate::mesh_texture::opaque_instance_triplanar_base(doc,prepared_surface.as_ref().unwrap(),time,resident_output,cancelled)?
        }else{crate::mesh_texture::opaque_triplanar_base(doc,layer,time,resident_output,cancelled)?})){
            return Err(crate::error("UNSUPPORTED_MATERIAL",&layer.id,"Triplanar requires verified opaque base image at the current source frame and opaque mesh draw"));
        }
        // Layout keeps its neutral shading but must not hide true closed relief.
        // Only the original numeric height assembly is used for geometry, not
        // the original base/normal appearance. Preserve merged dimensions.
        let layout_closed_surface=if crate::scene_render_settings::layout_active(doc)
            && crate::scene_render_settings::layout_geometry(doc,layer){
            (if independent_material{crate::geometry_material::instance_authored_relief_surface(doc,draw.receiver)}else{crate::lighting::authored_surface(doc,&layer.id)}).filter(|s|s.enabled&&((s.maps.has_height_displacement()
                &&s.maps.displacement_direction==crate::lighting::DisplacementDirection::ClosedSurfaceNormal)
                ||s.object_field.is_some_and(|f|f.displacement!=0.)))
        }else{None};
        let displacement_surface=layout_closed_surface.as_ref().or(prepared_surface.as_ref());
        if independent_material&&displacement_surface.is_some_and(|s|s.maps.has_height_displacement()){
            instance_relief_draws+=1;
            if instance_relief_draws>16{return Err(crate::error("LIMIT_EXCEEDED",draw.receiver,"Independent closed Height supports at most 16 actual opaque native Cube draws per scene pass"));}
        }
        let resident_prepared_direct_source_plane = resident_output
            && !is_mesh
            && layer.matte.is_none()
            && !crate::roto::attached(doc, layer)
            && (item.is_some_and(|item| {
                (matches!(item.kind.as_str(), "vector" | "text") && layer.extrusion.is_none())
                    || (matches!(item.kind.as_str(), "image" | "video")
                        && (layer.shape.is_some()
                            || !layer.masks.is_empty()
                            || layer.effects.iter().any(|effect| effect.enabled)))
            }) || ((layer.shape.is_some() || layer.kind == "shape")
                && item.is_none_or(|item| item.kind == "solid"))
                || (layer.kind == "solid"
                    && item.is_none_or(|item| item.kind == "solid")
                    && (layer.shape.is_some()
                        || item.is_some_and(|item| item.path_geometry.is_some())
                        || !layer.masks.is_empty()
                        || layer.effects.iter().any(|effect| effect.enabled))))
            && item.is_none_or(|item| {
                !matches!(item.kind.as_str(), "vector" | "text" | "solid")
                    || prepared_surface
                        .as_ref()
                        .is_none_or(|surface| !surface.enabled && surface.transmission == 0.)
                    || matches!(item.kind.as_str(), "vector" | "text")
                    || (item.kind == "solid"
                        && layer.kind == "solid"
                        && (!layer.masks.is_empty()
                            || layer.effects.iter().any(|effect| effect.enabled)))
                    || (matches!(item.kind.as_str(), "solid")
                        && layer.shape.is_some()
                        && layer.masks.is_empty()
                        && layer.effects.iter().all(|effect| !effect.enabled)
                        && crate::gpu_scene::prepared_flat_surface_can_be_lit(
                            prepared_surface.as_ref(),
                        ))
            });
        let resident_nested_source_plane = resident_output
            && nested_composition_source
            && layer.matte.is_none()
            && !crate::roto::attached(doc, layer);
        let resident_prepared_source_plane =
            resident_prepared_direct_source_plane || resident_nested_source_plane;
        let prepared_flat_source = (layer.shape.is_some() || layer.kind == "shape")
            && item.is_none_or(|item| item.kind == "solid")
            && layer.masks.is_empty()
            && layer.effects.iter().all(|effect| !effect.enabled);
        let prepared_lit_surface = resident_output
            && prepared_flat_source
            && crate::gpu_scene::prepared_flat_surface_can_be_lit(prepared_surface.as_ref());
        let resident_lit_prepared_source_plane =
            resident_output && resident_prepared_direct_source_plane && prepared_lit_surface;
        // A light alone must never relight existing footage. Direct photos
        // opt in with an enabled Surface and keep the source as their albedo.
        let lit_photo = resident_image_video_plane_source
            && item.is_some_and(|a| a.kind == "image")
            && prepared_surface.as_ref().is_some_and(|s| s.enabled);
        let resident_unlit_plane_source = (resident_image_video_plane_source && !lit_photo)
            || (resident_prepared_source_plane && !resident_lit_prepared_source_plane);
        // A plain solid plane with no enabled Surface/light uses its authored
        // material color on both reference and resident paths. The resident
        // path previously applied this branch while CPU composition fell
        // through to the default shaded color, so toggling an unchanged 2D
        // solid into 3D changed its appearance even under the default camera.
        let unlit_solid = solid_plane && !lit_plane;
        if unlit_solid {
            opacity *= evaluate::material(doc, layer).1[3];
        }
        let (mut base_texture, mut gpu_base_texture) =
            if let Some(hit)=&staged_emission_hit{(Some(copy_staged_base(&hit.base)),None)}
            else if (shadow_collection && collect_reflection.is_none()) || resident_unlit_plane_source || lit_photo {
                (None, None)
            } else if resident_output {
                match if independent_material{match &draw_surface{Some(s)=>crate::mesh_texture::load_gpu_base_source_for_surface(doc,texture_layer,s,time,cancelled)?,None=>None}}else{crate::mesh_texture::load_gpu_base_source(doc, layer, time, cancelled)?} {
                    Some((metadata, source)) => (Some(metadata), Some(source)),
                    None if resident_unlit_plane_source => (None, None),
                    // `None` means there is no enabled base image map. Authored
                    // but unsupported GPU sources fail in load_gpu_base_source;
                    // never decode or build pixels through the CPU reference here.
                    None => (None, None),
                }
            } else {
                (if independent_material{match &draw_surface{Some(s)=>crate::mesh_texture::load_for_surface(doc,texture_layer,s,time)?,None=>None}}else{crate::mesh_texture::load(doc, layer, time)?}, None)
            };
        if !shadow_collection && resident_image_video_plane_source && base_texture.is_none() {
            let item = item.unwrap();
            let source = crate::mesh_texture::load_gpu_source_profiled_cancelable(
                doc, item,
                source_time,
                crate::gpu_mesh_textures::Interpretation::Color,
                false,
                cancelled,
            )?;
            let width = source.texture.width() as usize;
            let height = source.texture.height() as usize;
            let uvs = std::sync::Arc::new(vec![
                Some([[0., 1.], [1., 1.], [1., 0.]]),
                Some([[0., 1.], [1., 0.], [0., 0.]]),
            ]);
            base_texture = Some(crate::mesh_texture::Texture {
                levels: Vec::new(),
                mapping: crate::mesh_texture::Mapping::default(),
                width,
                height,
                pixels: Vec::new(),
                uvs,
            });
            gpu_base_texture = Some(source);
        }
        if resident_prepared_source_plane && !wire_capture {
            let (size, _) = evaluate::material(doc, layer);
            let local_width = size[0].ceil().clamp(1., 4096.) as u32;
            let local_height = size[1].ceil().clamp(1., 4096.) as u32;
            // Match the CPU plane source: render the authored layer in an
            // isolated local canvas, with its own 2D transforms removed, then
            // project that complete result through the 3D plane geometry.
            // Keeping the original layer in the cloned document preserves its
            // source clock, masks, effects, and nested 2D/Roto composition.
            let mut isolated = doc.clone();
            isolated.composition_mut().width = local_width;
            isolated.composition_mut().height = local_height;
            if let Some(links) = isolated
                .extensions
                .get_mut(crate::parenting::EXT)
                .and_then(|value| value.as_object_mut())
            {
                links.remove(&layer.id);
            }
            let mut local = (*layer).clone();
            local.scene_3d = false;
            local.object_transform = None;
            local.position = [0., 0.];
            local.transform = Default::default();
            local.matte = None;
            local.blend = "normal".into();
            local.tracks.retain(|track| track.property == "opacity");
            // Pass an immutable local-layer override directly to the resident
            // source renderer. The validated document keeps its authored 3D
            // layer flags, complete order, camera/light context, and all
            // parent links; only the override is presented as a 2D source.
            // This also bypasses only the consumer composition's graph while
            // recursive nested-source rendering still evaluates source graphs.
            let frame = render::gpu_layer_frame_with_matte_depth(
                &isolated,
                &local,
                time,
                nesting + 1,
                cancelled,
            )?
            .ok_or_else(|| {
                crate::error(
                    "GPU_UNSUPPORTED",
                    &layer.id,
                    "local 3D plane source has no resident layer stage",
                )
            })?;
            let source_texture = crate::gpu_mesh_textures::copy_frame_to_mesh_texture(
                &frame,
                crate::gpu_mesh_textures::Interpretation::Color,
                false,
            )?;
            let width = source_texture.width() as usize;
            let height = source_texture.height() as usize;
            let uvs = std::sync::Arc::new(vec![
                Some([[0., 1.], [1., 1.], [1., 0.]]),
                Some([[0., 1.], [1., 0.], [0., 0.]]),
            ]);
            base_texture = Some(crate::mesh_texture::Texture {
                levels: Vec::new(),
                mapping: crate::mesh_texture::Mapping::default(),
                width,
                height,
                pixels: Vec::new(),
                uvs,
            });
            gpu_base_texture = Some(crate::mesh_texture::GpuTextureSource {
                texture: source_texture,
                decoder: "resident-composition".into(),
                pts: Some(frame.time()),
                source_size: [width as u32, height as u32],
                pixel_aspect: 1.,
            });
        }
        // Secondary visibility is not a shadow-caster policy. A direct
        // opaque still plane can be seen by reflection/refraction rays
        // even though it was not previously an opaque shadow caster.
        let secondary_still_plane=if collect_ray_now && !is_mesh && extrusion.is_none()
            && opacity>=1. && layer.shape.is_none() && layer.masks.is_empty()
            && layer.matte.is_none() && !crate::roto::attached(doc,layer)
            && layer.effects.iter().all(|e|!e.enabled)
            && prepared_surface.as_ref().is_none_or(|s|!s.enabled||(s.transmission==0.&&s.maps.is_empty()&&s.texture.is_none()))
            && item.is_some_and(|a|a.kind=="image")
        {crate::mesh_texture::opaque_direct_still_for_secondary(item.unwrap(),cancelled)?}else{false};
        // The resident route already owns the exact visible image atlas.
        // Only the reference/nonresident route needs a separate CPU texture
        // for the secondary record; do not change its primary plane raster.
        let secondary_still_texture=if secondary_still_plane&&!resident_output {
            Some(crate::mesh_texture::direct_still_secondary_texture(doc,item.unwrap(),source_time)?)
        }else{None};
        let mut secondary_still_info=[0.;4];
        if accelerated {
            if let Some(texture)=&secondary_still_texture {
                if atlas_len.checked_add(texture.pixels.len()).is_none_or(|n|n>atlas_texel_limit) {
                    return composite_resolved(draws,doc,layers,time,pixels,nesting,false,None,None,None,false,None,cancelled);
                }
                secondary_still_info=[crate::gpu_atlas_address::encode(atlas_len),texture.width as f32,texture.height as f32,1.];
                atlas.extend_from_slice(&texture.pixels);atlas_len=atlas.len();
            }
        }
        let mut texture_info = [0.; 4];
        if let Some(hit)=&staged_emission_hit{texture_info=hit.base_info;}
        else if accelerated {
            if let Some(texture) = &base_texture {
                let id = if independent_material{format!("instance-base:{}:{}",texture_owner,texture.levels.len())}else{draw_surface.clone()
                    .and_then(|surface| surface.texture)
                    .map_or_else(|| format!("plane-source:{}", layer.id),|id| format!("{id}:{}", texture.levels.len()))};
                if let Some(source)=gpu_base_texture.as_ref().filter(|_|resident_output){
                    texture_info=resident_atlas_identity.add(&source.texture,1.,atlas_texel_limit,&mut atlas_len,&mut atlas_copies,"texture")?;
                }else if let Some(info) = atlas_items.get(&id) {
                    texture_info = *info;
                } else {
                    let source_texel_count = gpu_base_texture
                        .as_ref()
                        .map_or(texture.pixels.len(), |source| {
                            source.texture.atlas_texel_count()
                        });
                    if atlas_len
                        .checked_add(source_texel_count)
                        .is_none_or(|next| next > atlas_texel_limit)
                    {
                        if resident_output {
                            return Err(crate::error(
                                "GPU_UNSUPPORTED",
                                "scene3d",
                                "texture atlas exceeds the resident scene budget",
                            ));
                        }
                        return composite_resolved(draws,
                            doc, layers, time, pixels, nesting, false, None, None, None, false, None,
                            cancelled,
                        );
                    }
                    texture_info = [
                        crate::gpu_atlas_address::encode(atlas_len),
                        texture.width as f32,
                        texture.height as f32,
                        1.,
                    ];
                    if let Some(source) = &gpu_base_texture {
                        let offset = atlas_len;
                        atlas_len += source_texel_count;
                        atlas_copies.push(crate::gpu_scene::TextureAtlasCopy {
                            offset,
                            texture: source.texture.clone(),
                        });
                    } else if resident_output {
                        let offset = atlas_len;
                        atlas_len += texture.pixels.len();
                        cpu_atlas_copies.push(crate::gpu_scene::CpuTextureAtlasCopy {
                            offset,
                            pixels: texture.pixels.clone(),
                        });
                    } else {
                        atlas.extend_from_slice(&texture.pixels);
                        atlas_len = atlas.len();
                    }
                    atlas_items.insert(id, texture_info);
                }
            }
        }
        let needs_gpu_displacement_query = resident_output
            && displacement_surface.is_some_and(|surface| {
                surface.enabled && surface.maps.has_height_displacement()
            });
        // Actual geometric Height sampling must preserve the native merged
        // numeric map resolution when authored. Ordinary color/normal/SSS
        // maps and all data maps without active geometric Height are skipped.
        let gpu_data_texture = if staged_emission_hit.is_some(){None}
        else if resident_output && (!wire_capture||needs_gpu_displacement_query) {
            let mut load = || {
                if let Some(surface)=&layout_closed_surface{
                    crate::mesh_texture::load_gpu_maps_for_surface_reuse(doc,texture_layer,surface,time,cancelled,&mut resident_merge_cache)
                }else if independent_material{
                    match &draw_surface{Some(s)=>crate::mesh_texture::load_gpu_maps_for_surface_reuse(doc,texture_layer,s,time,cancelled,&mut resident_merge_cache),None=>Ok(None)}
                }else{
                    match crate::lighting::surface(doc,&layer.id).map(|mut s|{s.maps.suppress_inactive_closed_height();s}).filter(|s|s.enabled&&!s.maps.is_empty()){
                        Some(surface)=>crate::mesh_texture::load_gpu_maps_for_surface_reuse(doc,layer,&surface,time,cancelled,&mut resident_merge_cache),None=>Ok(None)
                    }
                }
            };
            if draw.placement.is_some() {
                let key = ResidentDataMapKey {
                    owner: texture_owner.into(), source_layer: layer.id.clone(),
                    source_asset: texture_layer.source.clone(), time,
                    route: if layout_closed_surface.is_some() { 0 } else if independent_material { 1 } else { 2 },
                    surface: layout_closed_surface.as_ref().or(draw_surface.as_ref()).cloned(),
                };
                if let Some(maps) = resident_data_maps.get(&key) { maps }
                else {
                    let maps = load()?;
                    let bytes = maps.as_ref().map_or(0, |m| m.texture.atlas_texel_count().saturating_mul(16));
                    resident_data_maps.insert(key, maps.clone(), bytes);
                    maps
                }
            } else { load()? }
        } else {
            None
        };
        // Shader Bump needs resident UV/extent metadata even without geometric
        // displacement. The Height image already resides in the same numeric
        // GPU atlas; request only metadata, never a CPU readback.
        let needs_bump_metadata=!wire_capture&&resident_output&&draw_surface.as_ref().is_some_and(|s|s.enabled&&s.maps.active_bump().is_some());
        let data_texture = if needs_gpu_displacement_query||needs_bump_metadata {
            let maps = gpu_data_texture.as_ref().ok_or_else(|| {
                crate::error(
                    "MISSING_TEXTURE",
                    &layer.id,
                    "displacement map did not produce a resident texture",
                )
            })?;
            Some(crate::mesh_texture::gpu_texture_metadata(time,
                doc,
                texture_layer,
                maps.texture.width() as usize,
                maps.texture.height() as usize,
                maps.mapping.clone(),
                false,
            )?)
        } else if resident_output {
            None
        } else if let Some(surface)=&layout_closed_surface {
            crate::mesh_texture::load_maps_for_surface(doc,texture_layer,surface,time)?
        } else if shadow_collection
            && draw_surface.clone().is_some_and(|surface| {
                surface.enabled && (surface.maps.has_height_displacement()||surface.mapping.triplanar())
            })
        {
            // Named CPU reference collection retains the original full CPU
            // sampler. Resident paths use only compact queried heights from
            // their GPU material texture, for both main geometry and casters.
            if independent_material{match &draw_surface{Some(s)=>crate::mesh_texture::load_maps_for_surface(doc,texture_layer,s,time)?,None=>None}}else{crate::mesh_texture::load_maps(doc, layer, time)?}
        } else if shadow_collection {
            None
        } else {
            if independent_material{match &draw_surface{Some(s)=>crate::mesh_texture::load_maps_for_surface(doc,texture_layer,s,time)?,None=>None}}else{crate::mesh_texture::load_maps(doc, layer, time)?}
        };
        let mut optical_info=[0.;4];
        let mut optical_texture=None;
        if let Some(surface)=prepared_surface.as_ref().filter(|s|scatter_active&&s.subsurface>0.&&crate::lighting::subsurface_image_maps(s)){
            if !resident_output||!accelerated||!surface.filter.is_default(){return Err(crate::error("GPU_UNSUPPORTED",&layer.id,"SSS image maps currently require native resident rendering and bilinear mapping"));}
            let key=ResidentDataMapKey{owner:texture_owner.into(),source_layer:layer.id.clone(),source_asset:texture_layer.source.clone(),time,route:3,surface:Some(surface.clone())};
            let maps=if let Some(maps)=resident_optical_maps.get(&key){maps}else{
                let maps=crate::mesh_texture::load_gpu_subsurface_maps(doc,surface,time,cancelled,&mut resident_merge_cache)?.ok_or_else(||crate::error("MISSING_TEXTURE",&layer.id,"Missing subsurface image map"))?;
                let bytes=maps.texture.atlas_texel_count().saturating_mul(16);
                resident_optical_maps.insert(key,maps.clone(),bytes);maps
            };
            let texture=&maps.texture;
            // Packed optical identity (actual tint+strength resources, exact
            // component layout and mip policy) owns storage, not the scene
            // draw ID. Sample coordinates/strength/radius remain per draw.
            optical_info=resident_atlas_identity.add(texture,maps.mapping.code(),atlas_texel_limit,&mut atlas_len,&mut atlas_copies,"SSS optical texture").map_err(|_|crate::error("LIMIT_EXCEEDED",&layer.id,"SSS optical texture atlas exceeds resident scene budget"))?;
            optical_texture=Some(crate::mesh_texture::gpu_texture_metadata(time,doc,texture_layer,texture.width() as usize,texture.height() as usize,maps.mapping.clone(),false)?);
        }
        let mut data_info = [0.; 4];
        if let Some(hit)=&staged_emission_hit{data_info=hit.data_info;}
        else if accelerated && layout_closed_surface.is_none() && !scalar_projected_height {
            if let Some(maps) = &gpu_data_texture {
                data_info=resident_atlas_identity.add(&maps.texture,maps.mapping.code(),atlas_texel_limit,&mut atlas_len,&mut atlas_copies,"data-map")?;
            } else if let Some(texture) = &data_texture {
                let id = format!("data:{}", texture_owner);
                if let Some(info) = atlas_items.get(&id) {
                    data_info = *info;
                } else {
                    if atlas_len
                        .checked_add(texture.pixels.len())
                        .is_none_or(|next| next > atlas_texel_limit)
                    {
                        if resident_output {
                            return Err(crate::error(
                                "GPU_UNSUPPORTED",
                                "scene3d",
                                "data-map atlas exceeds the resident scene budget",
                            ));
                        }
                        return composite_resolved(draws,
                            doc, layers, time, pixels, nesting, false, None, None, None, false, None,
                            cancelled,
                        );
                    }
                    data_info = [
                        crate::gpu_atlas_address::encode(atlas_len),
                        texture.width as f32,
                        texture.height as f32,
                        texture.mapping.code(),
                    ];
                    if resident_output {
                        let offset = atlas_len;
                        atlas_len += texture.pixels.len();
                        cpu_atlas_copies.push(crate::gpu_scene::CpuTextureAtlasCopy {
                            offset,
                            pixels: texture.pixels.clone(),
                        });
                    } else {
                        atlas.extend_from_slice(&texture.pixels);
                        atlas_len = atlas.len();
                    }
                    atlas_items.insert(id, data_info);
                }
            }
        }
        // Only this admitted direct-still emission tier has no later
        // geometric Height query, bump, optical texture or normal handle.
        // Keep the actual packed data mip count in the same packet lanes.
        let staged_data_mips=staged_emission_hit.as_ref().map(|entry|entry.data_mips);
        if staged_emission_hit.is_none()&&staged_emission_replays.len()<32&&texture_info[3]>0.&&data_info[3]>0.{
            if let (Some(key),Some(base),Some(maps),Some(choice),Some(provider),Some(asset))=(staged_emission_candidate.as_ref(),base_texture.as_ref(),gpu_data_texture.as_ref(),selected_collection_material,draw.collection_material_id.as_deref(),item){
                // Revalidate both actual source witnesses after the producer
                // was packed. A file replacement cannot publish an old range.
                if base.pixels.is_empty()&&base.uvs.len()<=4096&&staged_emission_key(doc,provider,layer,asset,choice,time).as_ref()==Some(key){
                    staged_emission_replays.push(StagedEmissionEntry{key:key.clone(),base:copy_staged_base(base),base_info:texture_info,data_info,data_mips:maps.texture.mip_count()});
                    crate::profile_capture::count("3D staged Collection emission preloader certified",1);
                }
            }
        }
        let (normal_texture, gpu_normal_texture) = if staged_emission_hit.is_some()||(shadow_collection && collect_reflection.is_none()) {
            (None, None)
        } else if resident_output {
            match if independent_material{match &draw_surface{Some(s)=>crate::mesh_texture::load_gpu_normal_source_for_surface(doc,texture_layer,s,time,cancelled)?,None=>None}}else{crate::mesh_texture::load_gpu_normal_source(doc, layer, time, cancelled)?} {
                Some((metadata, source)) => (Some(metadata), Some(source)),
                // An absent normal map is empty. Unsupported authored sources
                // are reported by the GPU loader instead of falling through
                // to CPU rasterization and mip generation.
                None => (None, None),
            }
        } else {
            (if independent_material{match &draw_surface{Some(s)=>crate::mesh_texture::load_normal_for_surface(doc,texture_layer,s,time)?,None=>None}}else{crate::mesh_texture::load_normal(doc, layer, time)?}, None)
        };
        // Numeric-only resident UV maps still need an actual geometry chart:
        // the packed data atlas carries pixels/extent, not corner coordinates.
        // Existing albedo, normal, optical and displacement routes retain their
        // established metadata and packet ordering. No CPU pixel readback or
        // new texture allocation is required for this fallback.
        let data_texture=if resident_output&&accelerated&&is_mesh&&!triplanar
            &&(!shadow_collection||collect_reflection.is_some())&&data_info[3]>0.
            &&data_texture.is_none()&&base_texture.is_none()&&normal_texture.is_none()&&optical_texture.is_none()
        {
            let maps=gpu_data_texture.as_ref().ok_or_else(||crate::error("MISSING_TEXTURE",&layer.id,"Resident numeric UV map metadata missing"))?;
            Some(crate::mesh_texture::gpu_texture_metadata(time,doc,texture_layer,
                maps.texture.width()as usize,maps.texture.height()as usize,maps.mapping.clone(),false)?)
        }else{data_texture};
        let mut normal_info = [0.; 4];
        if accelerated {
            if let Some(texture) = &normal_texture {
                let id = format!("normal:{}", texture_owner);
                if let Some(source)=gpu_normal_texture.as_ref().filter(|_|resident_output){
                    normal_info=resident_atlas_identity.add(&source.texture,texture.mapping.code(),atlas_texel_limit,&mut atlas_len,&mut atlas_copies,"normal-map")?;
                }else if let Some(info) = atlas_items.get(&id) {
                    normal_info = *info;
                } else {
                    let source_texel_count = gpu_normal_texture
                        .as_ref()
                        .map_or(texture.pixels.len(), |source| {
                            source.texture.atlas_texel_count()
                        });
                    if atlas_len
                        .checked_add(source_texel_count)
                        .is_none_or(|next| next > atlas_texel_limit)
                    {
                        if resident_output {
                            return Err(crate::error(
                                "GPU_UNSUPPORTED",
                                "scene3d",
                                "normal-map atlas exceeds the resident scene budget",
                            ));
                        }
                        return composite_resolved(draws,
                            doc, layers, time, pixels, nesting, false, None, None, None, false, None,
                            cancelled,
                        );
                    }
                    normal_info = [
                        crate::gpu_atlas_address::encode(atlas_len),
                        texture.width as f32,
                        texture.height as f32,
                        texture.mapping.code(),
                    ];
                    if let Some(source) = &gpu_normal_texture {
                        let offset = atlas_len;
                        atlas_len += source_texel_count;
                        atlas_copies.push(crate::gpu_scene::TextureAtlasCopy {
                            offset,
                            texture: source.texture.clone(),
                        });
                    } else if resident_output {
                        let offset = atlas_len;
                        atlas_len += texture.pixels.len();
                        cpu_atlas_copies.push(crate::gpu_scene::CpuTextureAtlasCopy {
                            offset,
                            pixels: texture.pixels.clone(),
                        });
                    } else {
                        atlas.extend_from_slice(&texture.pixels);
                        atlas_len = atlas.len();
                    }
                    atlas_items.insert(id, normal_info);
                }
            }
        }
        // Named extrusion-region textures differ by face, not by layer.
        // Load each material once through the existing mesh texture loaders
        // and retain the GPU atlas metadata per region. Unmapped legacy text
        // keeps the existing path and projection unchanged.
        struct RegionTextureSet {
            base: Option<crate::mesh_texture::Texture>,
            normal: Option<crate::mesh_texture::Texture>,
            data: Option<crate::mesh_texture::Texture>,
            gpu_data: Option<crate::mesh_texture::GpuMaterialMaps>,
            base_info: [f32; 4],
            normal_info: [f32; 4],
            data_info: [f32; 4],
        }
        let mut text_region_textures = Vec::new();
        if !shadow_collection {
            if let Some((surfaces, _)) = &text_surfaces {
                if surfaces
                    .iter()
                    .any(|surface| surface.texture.is_some() || !surface.maps.is_empty())
                {
                    // Region textures cannot inherit another region's atlas
                    // binding. No CPU texture construction on resident paths.
                    let mut append =
                        |metadata: &Option<crate::mesh_texture::Texture>,
                         gpu: Option<&std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>>,
                         info_mapping: bool|
                         -> Result<[f32; 4]> {
                            if !accelerated {
                                return Ok([0.; 4]);
                            }
                            let Some(t) = metadata.as_ref() else {
                                return Ok([0.; 4]);
                            };
                            let count = gpu.map_or(t.pixels.len(), |g| g.atlas_texel_count());
                            let next = atlas_len.checked_add(count).ok_or_else(|| {
                                crate::error(
                                    "LIMIT_EXCEEDED",
                                    "text-materials",
                                    "text region atlas overflow",
                                )
                            })?;
                            if next > atlas_texel_limit {
                                return Err(crate::error(
                                    "GPU_UNSUPPORTED",
                                    "text-materials",
                                    "text region textures exceed the resident atlas budget",
                                ));
                            }
                            let offset = atlas_len;
                            let info = [
                                crate::gpu_atlas_address::encode(offset),
                                t.width as f32,
                                t.height as f32,
                                if info_mapping { t.mapping.code() } else { 1. },
                            ];
                            if let Some(gpu) = gpu {
                                atlas_copies.push(crate::gpu_scene::TextureAtlasCopy {
                                    offset,
                                    texture: gpu.clone(),
                                });
                                atlas_len = next;
                            } else if resident_output {
                                return Err(crate::error(
                                    "GPU_UNSUPPORTED",
                                    "text-materials",
                                    "resident region map has no GPU texture",
                                ));
                            } else {
                                atlas.extend_from_slice(&t.pixels);
                                atlas_len = atlas.len();
                            }
                            Ok(info)
                        };
                    for surface in surfaces {
                        let (base, gpu_base) = if resident_output {
                            crate::mesh_texture::load_gpu_base_source_for_surface(
                                doc, layer, surface, time, cancelled,
                            )?
                            .map_or((None, None), |(t, gpu)| (Some(t), Some(gpu)))
                        } else {
                            (
                                crate::mesh_texture::load_for_surface(doc, layer, surface, time)?,
                                None,
                            )
                        };
                        let (normal, gpu_normal) = if resident_output {
                            crate::mesh_texture::load_gpu_normal_source_for_surface(
                                doc, layer, surface, time, cancelled,
                            )?
                            .map_or((None, None), |(t, gpu)| (Some(t), Some(gpu)))
                        } else {
                            (
                                crate::mesh_texture::load_normal_for_surface(
                                    doc, layer, surface, time,
                                )?,
                                None,
                            )
                        };
                        let gpu_data = if resident_output {
                            crate::mesh_texture::load_gpu_maps_for_surface(
                                doc, layer, surface, time, cancelled,
                            )?
                        } else {
                            None
                        };
                        let data = if let Some(maps) = &gpu_data {
                            Some(crate::mesh_texture::gpu_texture_metadata(time,
                                doc,
                                layer,
                                maps.texture.width() as usize,
                                maps.texture.height() as usize,
                                maps.mapping.clone(),
                                maps.texture.mip_count() > 1,
                            )?)
                        } else if resident_output {
                            None
                        } else {
                            crate::mesh_texture::load_maps_for_surface(doc, layer, surface, time)?
                        };
                        let base_info =
                            append(&base, gpu_base.as_ref().map(|g| &g.texture), false)?;
                        let normal_info =
                            append(&normal, gpu_normal.as_ref().map(|g| &g.texture), true)?;
                        let data_info = append(&data, gpu_data.as_ref().map(|g| &g.texture), true)?;
                        text_region_textures.push(RegionTextureSet {
                            base,
                            normal,
                            data,
                            gpu_data,
                            base_info,
                            normal_info,
                            data_info,
                        });
                    }
                }
            }
        }
        drop(material_profile);
        let world_profile=crate::profile_capture::scope("3D / world geometry, normals and displacement");
        let mut texture = None;
        let mut smooth_normals = None;
        let mut field_vertices:Option<Vec<[f32;3]>>=None;
        let mut tri_source_normals:Option<Vec<[[f64;3];3]>>=None;
        let mut tri_normal_basis:Option<[[f32;3];3]>=None;
        let mut local_candidate:Option<(crate::gpu_local_raster::Source,[[f32;4];3],[[f32;4];3])>=None;
        let mut gpu_displacement = false;
        let mut gpu_displacement_amount = 0.;
        // Displacement may refine a mesh per face. Keep the generated UV
        // corners beside the generated triangles so base/data/normal maps
        // continue to address the refined geometry correctly.
        let mut refined_uvs: Option<std::sync::Arc<crate::media::CornerUvs>> = None;
        let mut bump_realized:Option<std::sync::Arc<Vec<[f32;3]>>>=None;
        #[cfg(test)]
        let mut refined_height_samples: Option<std::sync::Arc<Vec<[f32; 3]>>> = None;
        let retained_mesh;
        let retained_lod;
        let mut packet_placement = None;
        let (vertices, faces) = if let Some(geometry) = &extrusion {
            let project_text_vertex = |v: &[f32;3]| {
                    // Use the same local anchor as the 2D-to-3D conversion
                    // and the selection cage. Extruded live type must rotate
                    // about its authored center rather than the SVG top-left.
                    let anchor = if layer.spatial_coordinates { layer.spatial_anchor } else { [0.; 2] };
                    let mut p = [
                        (v[0] as f64 - anchor[0] - object.anchor[0]) * object.scale[0],
                        (v[1] as f64 - anchor[1] - object.anchor[1]) * object.scale[1],
                        (v[2] as f64 - object.anchor[2]) * object.scale[2],
                    ];
                    for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                        let (sin, cos) = object_rotation[axis];
                        let x = p[a] * cos - p[b] * sin;
                        p[b] = p[a] * sin + p[b] * cos;
                        p[a] = x;
                    }
                    modified(std::array::from_fn(|i| {
                        p[i] + object.anchor[i] + object.position[i]
                    }))
                };
            if let Some(normals)=&geometry.profile_normals {
                let origin=project_text_vertex(&[0.;3]);
                let basis=std::array::from_fn(|i|{
                    let mut unit=[0.;3];unit[i]=1.;
                    let p=project_text_vertex(&unit);
                    std::array::from_fn(|j|p[j]-origin[j])
                });
                smooth_normals=Some(normals.iter().map(|face|face.map(|n|crate::lighting::transform_normal(n,basis))).collect());
            }
            let vertices=geometry.mesh.0.iter().map(project_text_vertex).collect();
            (vertices, std::borrow::Cow::Borrowed(geometry.mesh.1.as_slice()))
        } else if is_mesh {
            retained_mesh = if let Some(mesh)=&draw.mesh {mesh.clone()} else {
                let _mesh_profile=crate::profile_capture::scope("3D / indexed source mesh lookup");
                crate::primitives::source_geometry_at(doc,item.unwrap(),time)?
            };
            let mesh=&retained_mesh;
            crate::profile_capture::count(if collect.is_some() {"3D mesh source vertices / prepass"}else{"3D mesh source vertices / visible"},mesh.0.len() as u64);
            crate::profile_capture::count(if collect.is_some() {"3D mesh source faces / prepass"}else{"3D mesh source faces / visible"},mesh.1.len() as u64);
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for v in &mesh.0 {
                for i in 0..3 {
                    lo[i] = lo[i].min(v[i] as f64);
                    hi[i] = hi[i].max(v[i] as f64);
                }
            }
            let radius = (0..3)
                .map(|i| (hi[i] - lo[i]) * 0.5)
                .fold(0., f64::max)
                .max(1e-9);
            let unit = layer.size[0].min(layer.size[1]) * 0.32;
            let source_scale = crate::primitives::source_scale(
                draw.asset_override.and_then(|_|layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id))).unwrap_or_else(||item.unwrap())
            );
            let base_vertex = |v: &[f32; 3]| {
                let mut p = [0.; 3];
                for i in 0..3 {
                    p[i] =
                        (if let Some(g)=&procedural{
                            (v[i] as f64-g.center.get(i).copied().unwrap_or(0.))*source_scale[i]
                        }else{(v[i] as f64 - (lo[i] + hi[i]) * 0.5) / radius * source_scale[i] * unit}
                            - object.anchor[i])
                            * object.scale[i];
                }
                for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                    let (s, co) = object_rotation[axis];
                    let x = p[a] * co - p[b] * s;
                    p[b] = p[a] * s + p[b] * co;
                    p[a] = x;
                }
                if layer.spatial_coordinates {
                    return [
                        object.position[0] + object.anchor[0] + p[0],
                        object.position[1] - object.anchor[1] - p[1],
                        object.position[2] + object.anchor[2] + p[2],
                    ];
                }
                let local = [
                    layer.size[0] * 0.5 + p[0] + object.anchor[0] + object.position[0] * unit,
                    layer.size[1] * 0.5 - p[1] - object.anchor[1] - object.position[1] * unit,
                ];
                let world = evaluate::world(local, position, &transform);
                [
                    world[0],
                    world[1],
                    (p[2] + object.position[2] * unit)
                        * (transform.scale[0] * transform.scale[1]).sqrt(),
                ]
            };
            let map_vertex = |v: &[f32; 3]| {
                let mut point=base_vertex(v);
                if draw.placement.is_some(){for i in 0..3 {point[i]-=object.position[i];}}
                modified(point)
            };
            // Keep the original source bounds and affine for both tiers and
            // every MoGraph placement. Only visible Layout-motion geometry can
            // select a ready independently certified source. Final, parked,
            // secondary ray and shadow collection always use original.
            retained_lod=if collect.is_none()&&collect_reflection.is_none()
                &&collect_transparent.is_none()&&resident_output&&accelerated
                &&crate::scene_render_settings::layout_motion_lod_active(doc)
                &&displacement_surface.is_none_or(|s|!s.maps.has_height_displacement()&&s.object_field.is_none_or(|f|f.displacement==0.))
                &&layer.modifiers.is_empty()&&extrusion.is_none()
            {
                let display=crate::scene_render_settings::layout_motion_lod_scale(doc).unwrap_or(1.);
                let mut mn=[f64::INFINITY;2];let mut mx=[f64::NEG_INFINITY;2];
                let mut min_depth=f64::INFINITY;let mut max_lateral=0f64;
                for mask in 0..8{
                    let p=camera_point(map_vertex(&std::array::from_fn(|j|
                        if mask&(1<<j)==0{lo[j] as f32}else{hi[j] as f32})));
                    let depth=focal-p[2];min_depth=min_depth.min(depth);
                    let lateral=[p[0]-source_width*0.5,p[1]-source_height*0.5];
                    max_lateral=max_lateral.max((lateral[0]*lateral[0]+lateral[1]*lateral[1]).sqrt());
                    if depth>2. {
                        for j in 0..2{let x=lateral[j]*focal/depth*display;mn[j]=mn[j].min(x);mx[j]=mx[j].max(x);}
                    }
                }
                let diameter=((mx[0]-mn[0]).powi(2)+(mx[1]-mn[1]).powi(2)).sqrt();
                // Bound projection sensitivity for the affine's largest
                // singular value by the Frobenius norm; account for depth
                // variation away from the optical axis. Near-plane fallback.
                let origin=map_vertex(&[0.;3]);
                let norm=(0..3).map(|j|{
                    let mut v=[0.;3];v[j]=1.;let q=map_vertex(&v);
                    (0..3).map(|i|(q[i]-origin[i]).powi(2)).sum::<f64>()
                }).sum::<f64>().sqrt();
                let scale=2.*radius*norm*focal/min_depth*(1.+max_lateral/min_depth)*display;
                if min_depth>2.&&diameter.is_finite()&&scale.is_finite(){
                    crate::mesh_lod::select(doc,layer,item.unwrap(),occurrence,mesh,diameter,scale,opacity)
                }else{None}
            }else{None};
            let mesh=retained_lod.as_ref().map_or(mesh,|lod|&lod.mesh);
            if triplanar||draw_surface.clone().is_some_and(|s|s.object_field.is_some()) {
                let center=std::array::from_fn(|i|(lo[i]+hi[i])*0.5);
                field_vertices=Some(mesh.0.iter().map(|p|crate::object_field::normalized(*p,center,radius)).collect());
                if triplanar&&prepared_surface.as_ref().is_some_and(|s|s.maps.normal.is_some()||s.maps.workflow.contains_key("Normal")||(independent_material&&s.maps.recipes.contains_key("Normal"))){
                    let origin=map_vertex(&[0.;3]);let basis=std::array::from_fn(|axis|{
                        let mut v=[0.;3];v[axis]=1.;let p=map_vertex(&v);
                        std::array::from_fn(|i|p[i]-origin[i])
                    });
                    tri_normal_basis=Some(crate::triplanar::affine_basis(basis).ok_or_else(||crate::error("UNSUPPORTED_MATERIAL",&layer.id,"Triplanar normal map requires an invertible finite instance transform"))?);
                }
            }
            // Exact evaluated inputs rather than project revision: a camera
            // edit changes neither source topology nor instance world pose.
            let transform_key=layer.size.iter().chain(source_scale.iter())
                .chain(object.position.iter()).chain(object.rotation.iter())
                .chain(object.scale.iter()).chain(object.anchor.iter())
                .chain(position.iter()).chain(std::iter::once(&transform.rotation))
                .chain(transform.scale.iter()).chain(transform.anchor.iter())
                .chain(modifier_matrix.iter().flatten()).chain(parent_matrix.iter())
                .map(|v|v.to_bits()).chain(std::iter::once(u64::from(layer.spatial_coordinates))).collect();
            // Keep at most a transient transformed scratch buffer per draw.
            // Never retain generated world geometry in the source cache.
            let mut vertices=if draw.placement.is_some() {
                mesh.0.iter().map(map_vertex).collect::<Vec<_>>()
            }else{cached_world_vertices(mesh,transform_key,map_vertex)};
            let mut faces = std::borrow::Cow::Borrowed(mesh.1.as_slice());
            // Height is a geometry input, not a color multiplier. Apply the
            // authored displacement before normal preparation so lighting and
            // shadows see the displaced surface. Refine each source triangle
            // in UV space first, then sample the height at the refined
            // corners. The bounded refinement avoids changing the source mesh
            // while giving low-resolution geometry useful displacement detail.
            if let Some(field)=displacement_surface.and_then(|s|s.object_field).filter(|f|f.displacement!=0.){
                if draw.placement.is_some()||opacity!=1. {
                    return Err(crate::error("UNSUPPORTED_DISPLACEMENT",&layer.id,"Object-field relief requires an opaque non-MoGraph draw"));
                }
                let primitive=item.unwrap().primitive.as_ref().ok_or_else(||crate::error(
                    "UNSUPPORTED_DISPLACEMENT",&layer.id,"Object-field relief requires a certified closed native primitive"))?;
                let origin=map_vertex(&[0.;3]);
                let basis=std::array::from_fn(|axis|{
                    let mut v=[0.;3];v[axis]=1.;let p=map_vertex(&v);
                    std::array::from_fn(|i|p[i]-origin[i])
                });
                let coarse=crate::scene_render_settings::closed_relief_motion_active(doc);
                let build=|coarse|crate::closed_displacement::field_relief(primitive,mesh,&vertices,basis,field,coarse,cancelled);
                let relief=match build(coarse){
                    Err(e) if coarse&&e.code=="UNSUPPORTED_DISPLACEMENT"=>{
                        crate::profile_capture::count("3D object-field relief proxy full-detail fallback",1);
                        build(false)?
                    },result=>result?,
                };
                crate::profile_capture::count(if coarse{"3D closed relief motion faces"}else{"3D closed relief authored faces"},relief.faces.len() as u64);
                vertices=relief.vertices;
                faces=std::borrow::Cow::Owned(relief.faces);
                field_vertices=relief.field_points;
                // Topology is refined, but no image UV is generated or
                // sampled. Keep the refined marker for all raster/ray paths.
                refined_uvs=Some(std::sync::Arc::new(relief.uvs));
                if displacement_surface.is_some_and(|s|s.smooth){smooth_normals=Some(relief.normals);}
                #[cfg(test)]
                {refined_height_samples=Some(std::sync::Arc::new(relief.heights));}
            } else if let (Some(surface), Some(height_texture)) = (
                displacement_surface,
                data_texture.as_ref(),
            ) {
                if surface.enabled && surface.maps.has_height_displacement() {
                    if surface.maps.displacement_direction==crate::lighting::DisplacementDirection::ClosedSurfaceNormal {
                        let residual=surface.maps.active_bump().is_some();
                        if residual&&item.and_then(|a|a.primitive.as_ref()).is_none_or(|p|p.kind!="cube"||p.geometry.is_some()){
                            return Err(crate::error("UNSUPPORTED_BUMP",&layer.id,"Combined residual Height + Bump first tier requires actual unmodified native closed Cube"));
                        }

                        if opacity!=1.||draw.placement.is_some()&&!(independent_material&&crate::geometry_material::instance_relief_admitted(doc,draw.receiver,surface)){
                            return Err(crate::error("UNSUPPORTED_DISPLACEMENT",&layer.id,"Closed normal displacement requires an opaque native draw or certified independent raw Cube Instance"));
                        }
                        let primitive=item.unwrap().primitive.as_ref().ok_or_else(||crate::error(
                            "UNSUPPORTED_DISPLACEMENT",&layer.id,"Closed displacement requires a native primitive"))?;
                        let origin=map_vertex(&[0.;3]);
                        let basis=std::array::from_fn(|axis|{
                            let mut v=[0.;3];v[axis]=1.;let p=map_vertex(&v);
                            std::array::from_fn(|i|p[i]-origin[i])
                        });
                        let coarse=crate::scene_render_settings::closed_relief_motion_active(doc);
                        // Preserve first-tier source projection orientation,
                        // rather than using the deformed or camera-facing
                        // normals to decide where Height is sampled.
                        let source_normals=surface.mapping.triplanar().then(||{
                            let identity=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
                            if let Some(g)=&procedural{
                                g.normals.iter().map(|n|n.map(|v|crate::lighting::transform_normal(v,identity))).collect::<Vec<_>>()
                            }else if surface.smooth{
                                crate::primitives::shading_normals(primitive,mesh,identity)
                            }else{
                                mesh.1.iter().map(|f|{
                                    let p=f.map(|i|mesh.0[i].map(f64::from));
                                    let a=std::array::from_fn::<_,3,_>(|i|p[1][i]-p[0][i]);
                                    let b=std::array::from_fn::<_,3,_>(|i|p[2][i]-p[0][i]);
                                    [[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];3]
                                }).collect()
                            }
                        });
                        let build=|coarse| -> Result<crate::closed_displacement::Displaced>{
                            if let Some(normals)=&source_normals{
                                if needs_gpu_displacement_query{
                                    let maps=gpu_data_texture.as_ref().ok_or_else(||crate::error("MISSING_TEXTURE",&layer.id,"Triplanar displacement requires resident numeric Height"))?;
                                    return crate::closed_displacement::resident_triplanar_relief(primitive,mesh,normals,&vertices,basis,surface.maps.displacement*unit,coarse,surface.maps.chip_cap_subdivisions,maps,cancelled,residual);
                                }
                                return crate::closed_displacement::cpu_triplanar_relief(primitive,mesh,normals,&vertices,basis,surface.maps.displacement*unit,coarse,surface.maps.chip_cap_subdivisions,height_texture,cancelled,residual);
                            }
                            if needs_gpu_displacement_query {
                                let maps=gpu_data_texture.as_ref().ok_or_else(||crate::error(
                                    "MISSING_TEXTURE",&layer.id,"Closed displacement requires resident height map"))?;
                                crate::closed_displacement::resident_relief(
                                    primitive,mesh,&height_texture.uvs,&vertices,basis,surface.maps.displacement*unit,coarse,surface.maps.chip_cap_subdivisions,maps,cancelled,residual)
                            }else{
                                let plan=crate::closed_displacement::Plan::new_with_stone_detail(
                                    primitive,mesh,&height_texture.uvs,&vertices,basis,surface.maps.displacement*unit,coarse,surface.maps.chip_cap_subdivisions)?;
                                let samples=plan.query_uvs.iter().map(|uv|height_texture.sample_numeric_lod(*uv,0.)[3]).collect::<Vec<_>>();
                                plan.finish_with_residual(&samples,residual)
                            }
                        };
                        let relief=match build(coarse){
                            Err(e) if coarse&&e.code=="UNSUPPORTED_DISPLACEMENT"=>{
                                // Coarse topology must never create a folded
                                // surface; retain the exact certified tier.
                                crate::profile_capture::count("3D closed relief proxy full-detail fallback",1);
                                build(false)?
                            },
                            result=>result?,
                        };
                        crate::profile_capture::count(if coarse{"3D closed relief motion faces"}else{"3D closed relief authored faces"},relief.faces.len() as u64);
                        if residual {bump_realized=Some(std::sync::Arc::new(relief.realized_height.clone().ok_or_else(||crate::error("UNSUPPORTED_BUMP",&layer.id,"Missing actual realized closed Height witness"))?));}
                        vertices=relief.vertices;
                        faces=std::borrow::Cow::Owned(relief.faces);
                        if source_normals.is_some(){
                            field_vertices=relief.field_points;
                            tri_source_normals=relief.projection_normals;
                        }
                        refined_uvs=Some(std::sync::Arc::new(relief.uvs));
                        // Keep hard source charts separate for lighting;
                        // sphere and cylinder sides smooth across UV seams.
                        if surface.smooth{smooth_normals=Some(relief.normals);}
                        #[cfg(test)]
                        {refined_height_samples=Some(std::sync::Arc::new(relief.heights));}
                    } else {
                    // Legacy world Z and authored Z scale remain untouched.
                    // Opt-in planar normal uses one unit world normal of the
                    // actual transformed source; scalar distance is normalized
                    // by layer unit, not the object's arbitrary Z scale.
                    let normal_mode=!surface.maps.displacement_direction.is_default();
                    let direction=if normal_mode {
                        crate::lighting::planar_displacement_source(mesh,&height_texture.uvs)?;
                        crate::lighting::planar_normal(&vertices,&faces)?
                    }else{[0.,0.,1.]};
                    let amount=if normal_mode {surface.maps.displacement*unit}else{surface.maps.displacement * unit * object.scale[2]};
                    // GPU displacement is intentionally limited to the shared
                    // mapping, flat-normal, no-shadow case. The CPU path keeps
                    // exact smooth normals and shadow casters until those
                    // inputs have their own GPU contracts.
                    gpu_displacement = accelerated
                        && !normal_mode
                        && !passes.geometry_ao && !passes.scene_reflections && !passes.scene_refraction && !passes.diffuse_bounce
                        && !lights.iter().any(|light| light.source.shadows)
                        && !surface.smooth
                        && base_texture
                            .as_ref()
                            .is_none_or(|texture| texture.mapping == height_texture.mapping)
                        && normal_texture
                            .as_ref()
                            .is_none_or(|texture| texture.mapping == height_texture.mapping);
                    if gpu_displacement {
                        gpu_displacement_amount = amount;
                    }
                    let levels = if height_texture.width.max(height_texture.height) >= 256
                        && mesh.1.len() <= 4096
                    {
                        2
                    } else {
                        1
                    };
                    let multiplier=if levels==2{16}else{4};
                    if mesh.1.len().checked_mul(multiplier).is_none_or(|n|n>crate::scene_lights::LEGACY_OPAQUE_SHADOW_TRIANGLES){
                        return Err(crate::error("LIMIT_EXCEEDED",&layer.id,"Refined height displacement exceeds the native 65,535 triangle budget"));
                    }
                    let mut triangles = Vec::with_capacity(mesh.1.len());
                    for (face_index, face) in mesh.1.iter().enumerate() {
                        let Some(uvs) = height_texture.uvs.get(face_index).copied().flatten()
                        else {
                            continue;
                        };
                        triangles.push((
                            [
                                map_vertex(&mesh.0[face[0]]),
                                map_vertex(&mesh.0[face[1]]),
                                map_vertex(&mesh.0[face[2]]),
                            ],
                            uvs,
                        ));
                    }
                    for _ in 0..levels {
                        let mut next = Vec::with_capacity(triangles.len() * 4);
                        for (points, uvs) in triangles {
                            let midpoint = |a: [f64; 3], b: [f64; 3]| {
                                std::array::from_fn(|i| (a[i] + b[i]) * 0.5)
                            };
                            let uv_midpoint = |a: [f64; 2], b: [f64; 2]| {
                                std::array::from_fn(|i| (a[i] + b[i]) * 0.5)
                            };
                            let points_mid = [
                                midpoint(points[0], points[1]),
                                midpoint(points[1], points[2]),
                                midpoint(points[2], points[0]),
                            ];
                            let uvs_mid = [
                                uv_midpoint(uvs[0], uvs[1]),
                                uv_midpoint(uvs[1], uvs[2]),
                                uv_midpoint(uvs[2], uvs[0]),
                            ];
                            next.extend([
                                (
                                    [points[0], points_mid[0], points_mid[2]],
                                    [uvs[0], uvs_mid[0], uvs_mid[2]],
                                ),
                                (
                                    [points_mid[0], points[1], points_mid[1]],
                                    [uvs_mid[0], uvs[1], uvs_mid[1]],
                                ),
                                (
                                    [points_mid[2], points_mid[1], points[2]],
                                    [uvs_mid[2], uvs_mid[1], uvs[2]],
                                ),
                                (
                                    [points_mid[0], points_mid[1], points_mid[2]],
                                    [uvs_mid[0], uvs_mid[1], uvs_mid[2]],
                                ),
                            ]);
                        }
                        triangles = next;
                    }
                    let compact_height_samples = if needs_gpu_displacement_query {
                        let maps = gpu_data_texture.as_ref().ok_or_else(|| {
                            crate::error(
                                "MISSING_TEXTURE",
                                &layer.id,
                                "displacement map did not produce a resident texture",
                            )
                        })?;
                        let query_uvs = triangles
                            .iter()
                            .flat_map(|(_, corners)| corners.iter().copied())
                            .collect::<Vec<_>>();
                        if query_uvs.is_empty() {
                            None
                        } else {
                            Some(crate::gpu_material_maps::sample_height_vertices(
                                &maps.texture,
                                &maps.mapping,
                                &query_uvs,
                                cancelled,
                            )?)
                        }
                    } else {
                        None
                    };
                    // The resident height query returns only the compact
                    // per-vertex samples. Materialize displacement from those
                    // GPU samples before projection so subsequent packet
                    // coefficients are built from the final geometry. This
                    // keeps pixel rasterization resident while avoiding a
                    // second, approximate per-pixel height interpolation.
                    if compact_height_samples.is_some() {
                        gpu_displacement = false;
                    }
                    vertices.clear();
                    faces=std::borrow::Cow::Owned(Vec::with_capacity(triangles.len()));
                    let mut uvs = Vec::with_capacity(triangles.len());
                    #[cfg(test)]
                    let mut sampled_heights = Vec::with_capacity(triangles.len() * 3);
                    for (triangle_index, (points, corners)) in triangles.into_iter().enumerate() {
                        let start = vertices.len();
                        for (corner_index, (point, uv)) in
                            points.into_iter().zip(corners).enumerate()
                        {
                            let h = if gpu_displacement {
                                0.5
                            } else if let Some(samples) = &compact_height_samples {
                                samples[triangle_index * 3 + corner_index] as f64
                            } else {
                                height_texture.sample_numeric_lod(uv,0.)[3] as f64
                            };
                            #[cfg(test)]
                            sampled_heights.push(h as f32);
                            let mut displaced = point;
                            if normal_mode{
                                for axis in 0..3 {displaced[axis]+=(h-0.5)*amount*direction[axis];}
                            }else{displaced[2] += (h - 0.5) * amount;}
                            vertices.push(displaced);
                        }
                        faces.to_mut().push([start, start + 1, start + 2]);
                        uvs.push(Some(corners));
                    }
                    #[cfg(test)]
                    {
                        refined_height_samples = Some(std::sync::Arc::new(
                            sampled_heights
                                .chunks_exact(3)
                                .map(|values| [values[0], values[1], values[2]])
                                .collect(),
                        ));
                    }
                    refined_uvs = Some(std::sync::Arc::new(uvs));
                    }
                }
            }
            // Refined triangles are intentionally emitted per face so UV seams
            // remain independent. Rebuild smooth normals by joining only
            // coincident displaced positions; this keeps seams sharp while
            // avoiding the visibly faceted result of a flat normal per tile.
            if refined_uvs.is_some() && smooth_normals.is_none()
                && draw_surface.clone().is_some_and(|s| s.enabled && s.smooth)
            {
                let key = |p: &[f64; 3]| {
                    [
                        (p[0] * 1_000_000.).round() as i64,
                        (p[1] * 1_000_000.).round() as i64,
                        (p[2] * 1_000_000.).round() as i64,
                    ]
                };
                let mut sums = std::collections::HashMap::<[i64; 3], [f64; 3]>::new();
                for face in faces.iter() {
                    let p = face.map(|i| vertices[i]);
                    let a: [f64; 3] = std::array::from_fn(|i| p[1][i] - p[0][i]);
                    let b: [f64; 3] = std::array::from_fn(|i| p[2][i] - p[0][i]);
                    let n = [
                        a[1] * b[2] - a[2] * b[1],
                        a[2] * b[0] - a[0] * b[2],
                        a[0] * b[1] - a[1] * b[0],
                    ];
                    for point in p {
                        let entry = sums.entry(key(&point)).or_insert([0.; 3]);
                        for i in 0..3 {
                            entry[i] += n[i];
                        }
                    }
                }
                let normal = |mut n: [f64; 3]| {
                    let length = n.iter().map(|v| v * v).sum::<f64>().sqrt();
                    if length > 1e-12 {
                        n.iter_mut().for_each(|v| *v /= length);
                    } else {
                        n = [0., 0., 1.];
                    }
                    n
                };
                smooth_normals = Some(
                    faces
                        .iter()
                        .map(|face| {
                            face.map(|i| {
                                normal(*sums.get(&key(&vertices[i])).unwrap_or(&[0., 0., 1.]))
                            })
                        })
                        .collect(),
                );
            }
            if refined_uvs.is_none()
                && draw_surface.clone().is_some_and(|s| s.enabled && s.smooth)
            {
                if let Some(primitive) = &item.unwrap().primitive {
                    let origin = map_vertex(&[0.; 3]);
                    let basis = std::array::from_fn(|i| {
                        let mut unit = [0.; 3];
                        unit[i] = 1.;
                        let point = map_vertex(&unit);
                        std::array::from_fn(|j| point[j] - origin[j])
                    });
                    smooth_normals =
                        Some(if let Some(g)=&procedural{
                            g.normals.iter().map(|n|n.map(|v|crate::lighting::transform_normal(v,basis))).collect()
                        }else{crate::primitives::shading_normals(primitive, &mesh, basis)});
                }
            }
            let mut local_normals=None;
            if refined_uvs.is_none()
                && draw_surface.clone()
                    .is_some_and(|s| s.enabled && s.imported_normals)
            {
                let source = if let Some(lod)=retained_lod.as_ref(){lod.normals.clone()}else{
                    crate::media::mesh_normals(std::path::Path::new(
                        item.unwrap().path.as_deref().ok_or_else(|| {
                            crate::error("MISSING_MEDIA", &layer.id, "Mesh path missing")
                        })?,
                    ))?
                };
                local_normals=Some(source.clone());
                let origin = map_vertex(&[0.; 3]);
                let basis = std::array::from_fn(|i| {
                    let mut unit = [0.; 3];
                    unit[i] = 1.;
                    let point = map_vertex(&unit);
                    std::array::from_fn(|j| point[j] - origin[j])
                });
                smooth_normals = Some(
                    mesh.1
                        .iter()
                        .zip(source.iter())
                        .map(|(face, n)| {
                            if let Some(n) = n {
                                return n.map(|n| crate::lighting::transform_normal(n, basis));
                            }
                            let p = face.map(|i| vertices[i]);
                            let a: [f64; 3] = std::array::from_fn(|i| p[1][i] - p[0][i]);
                            let b: [f64; 3] = std::array::from_fn(|i| p[2][i] - p[0][i]);
                            [[
                                a[1] * b[2] - a[2] * b[1],
                                a[2] * b[0] - a[0] * b[2],
                                a[0] * b[1] - a[1] * b[0],
                            ]; 3]
                        })
                        .collect(),
                );
            }
            if triplanar&&tri_source_normals.is_none(){
                let flat=|face:&[usize;3]|{
                    let p=face.map(|i|mesh.0[i].map(f64::from));
                    let a=std::array::from_fn::<_,3,_>(|i|p[1][i]-p[0][i]);
                    let b=std::array::from_fn::<_,3,_>(|i|p[2][i]-p[0][i]);
                    [[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];3]
                };
                let identity=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
                tri_source_normals=Some(if let Some(local)=&local_normals{
                    faces.iter().zip(local.iter()).map(|(f,n)|n.unwrap_or_else(||flat(f))).collect()
                }else if let Some(g)=&procedural{
                    // Projection weights are tied to generated source geometry,
                    // even when the artist selects flat lighting normals.
                    g.normals.iter().map(|n|n.map(|v|crate::lighting::transform_normal(v,identity))).collect()
                }else if prepared_surface.as_ref().is_some_and(|s|s.smooth){
                    if let Some(primitive)=&item.unwrap().primitive{crate::primitives::shading_normals(primitive,&mesh,identity)}
                    else{faces.iter().map(flat).collect()}
                }else{faces.iter().map(flat).collect()});
            }
            if !triplanar && crate::gpu_local_raster::active() && collect.is_none()
                && resident_output && accelerated && crate::render::gpu_projected_this_preview()
                && draw.placement.as_ref().is_none_or(|_|opacity==1.)
                && item.unwrap().primitive.is_none() && refined_uvs.is_none()
                && !gpu_displacement && faces.len()>=128
                && normal_texture.is_none() && gpu_normal_texture.is_none()
                && layer.effects.is_empty() && layer.masks.is_empty() && layer.matte.is_none()
                && !crate::roto::attached(doc,layer)
            {
                if let Some(reason)=local_optical_refusal {
                    if crate::gpu_local_raster::explicit_diagnostic() {
                        return Err(crate::gpu_local_raster::unavailable(reason));
                    }
                    crate::profile_capture::count("3D local raster optical compatibility fallback",1);
                } else {
                let origin=map_vertex(&[0.;3]);
                let basis=std::array::from_fn(|i|{
                    let mut v=[0.;3];v[i]=1.;
                    let p=map_vertex(&v);std::array::from_fn(|j|p[j]-origin[j])
                });
                if let Some((rows,cofactors))=crate::gpu_local_raster::qualified_affine(origin,basis,&mesh,&vertices){
                    if let Some(p)=&draw.placement {
                        // Compose the native source transform before the packet
                        // admission oracle. This includes the source Y reflection.
                        let mut world=crate::parenting3d::IDENTITY;
                        for i in 0..3 {
                            world[i*4+3]=origin[i];
                            for j in 0..3{world[i*4+j]=basis[j][i];}
                        }
                        packet_placement=Some(crate::mograph3d::Placement{
                            world,rows,cofactors,identity:p.identity.clone(),ordinal:p.ordinal,opacity,
                            source_delay:p.source_delay,
                            mirrored:crate::curve3d::dot(basis[0],crate::curve3d::cross(basis[1],basis[2]))<0.,
                        });
                    }
                    local_candidate=Some((crate::gpu_local_raster::Source{geometry:mesh.clone(),imported_normals:local_normals},rows,cofactors));
                }
                }
            }
            (vertices, faces)
        } else {
            let (size, _) = evaluate::material(doc, layer);
            let width = size[0].ceil().clamp(1., 4096.) as u32;
            let height = size[1].ceil().clamp(1., 4096.) as u32;
            if !resident_output
                && !lit_plane
                && width as usize * height as usize > crate::document::MAX_PIXELS
            {
                return Err(crate::error(
                    "LIMIT_EXCEEDED",
                    &layer.id,
                    "3D plane texture exceeds pixel limit",
                ));
            }
            if !shadow_collection
                && !lit_plane
                && !resident_unlit_plane_source
                && !lit_photo
                && !unlit_solid
                && !resident_lit_prepared_source_plane
            {
                let mut isolated = doc.clone();
                isolated.composition_mut().width = width;
                isolated.composition_mut().height = height;
                // Keep the authored order valid while isolating this local
                // source canvas. Siblings are hidden rather than leaving an
                // invalid singleton layer_order in a document that still
                // contains them. The consumer graph is bypassed, but source
                // composition graphs remain available to nested rendering.
                for candidate in &mut isolated.composition_mut().layers {
                    if candidate.id != layer.id {
                        candidate.visible = false;
                    }
                }
                let consumer_composition_id = isolated.composition().id.clone();
                if let Some(graphs) = isolated
                    .extensions
                    .get_mut(crate::node_graph::EXT)
                    .and_then(|value| value.as_object_mut())
                {
                    graphs.remove(&consumer_composition_id);
                }
                if let Some(links) = isolated
                    .extensions
                    .get_mut(crate::parenting3d::EXT)
                    .and_then(|value| value.as_object_mut())
                {
                    links.retain(|id, value| {
                        id != &layer.id
                            && value.get("parent").and_then(serde_json::Value::as_str)
                                != Some(layer.id.as_str())
                    });
                }
                let local = isolated
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|l| l.id == layer.id)
                    .unwrap();
                local.scene_3d = false;
                local.object_transform = None;
                local.position = [0., 0.];
                local.transform = Default::default();
                local.matte = None;
                local.blend = "normal".into();
                local.tracks.retain(|t| t.property == "opacity");
                texture = Some(render::at_time_inner(&isolated, time, nesting + 1)?);
            }
            let world = crate::parenting::world(doc, layer, time)?;
            let vertices = vec![[0., 0.], [size[0], 0.], size, [0., size[1]]]
                .into_iter()
                .map(|point| {
                    let mut p = [
                        (point[0] - transform.anchor[0] - object.anchor[0]) * object.scale[0],
                        (point[1] - transform.anchor[1] - object.anchor[1]) * object.scale[1],
                        -object.anchor[2] * object.scale[2],
                    ];
                    for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                        let (s, co) = object_rotation[axis];
                        let x = p[a] * co - p[b] * s;
                        p[b] = p[a] * s + p[b] * co;
                        p[a] = x;
                    }
                    if layer.spatial_coordinates {
                        return [
                            p[0] + object.anchor[0] + object.position[0],
                            p[1] + object.anchor[1] + object.position[1],
                            p[2] + object.anchor[2] + object.position[2],
                        ];
                    }
                    let xy = crate::parenting::point(
                        world,
                        [
                            p[0] + transform.anchor[0] + object.anchor[0] + object.position[0],
                            p[1] + transform.anchor[1] - object.anchor[1] + object.position[1],
                        ],
                    );
                    [xy[0], xy[1], p[2] + object.position[2]]
                })
                .map(modified)
                .collect();
            (vertices, std::borrow::Cow::Owned(vec![[0, 1, 2], [0, 2, 3]]))
        };
        let data_texture=if layout_closed_surface.is_some()||scalar_projected_height{None}else{data_texture};
        let gpu_data_texture=if layout_closed_surface.is_some()||scalar_projected_height{None}else{gpu_data_texture};
        crate::profile_capture::count(if collect.is_some() {"3D world vertices / prepass"}else{"3D world vertices / visible"},vertices.len() as u64);
        crate::profile_capture::count(if collect.is_some() {"3D world faces / prepass"}else{"3D world faces / visible"},faces.len() as u64);
        drop(world_profile);
        if wire_capture{
            if gpu_displacement{return Err(crate::error("UNSUPPORTED_WIREFRAME",&layer.id,"Wireframe requires actual evaluated displaced vertices, not an unresolved GPU-only displacement"));}
            capture_wire_faces(&vertices,faces.as_ref(),&camera_point,focal,source_width,source_height,projection_offset,
                crate::scene_render_settings::layout_geometry(doc,layer),cancelled)?;
            continue;
        }
        let medium=prepared_surface.as_ref().filter(|s|scatter_active && s.subsurface>0.);

        let medium_id=65536u32+(scene_layer_index+1) as u32;
        let mapped_medium=if let Some(s)=medium.filter(|s|crate::lighting::mapped_subsurface(s)){
            if !crate::mesh_texture::opaque_base_for_subsurface(doc,s,time,resident_output,cancelled)? {
                return Err(crate::error("UNSUPPORTED_MATERIAL",&layer.id,"Mapped subsurface requires opaque base pixels and nonmetal maps; transparent coverage is not a closed medium"));
            }
            true
        }else{false};
        if medium.is_some() && (!is_mesh || opacity<1. || extrusion.is_some() || (has_base_texture&&!mapped_medium)
            ||((mapped_medium||independent_material||item.is_some_and(|a|crate::geometry::recipe(a).is_some()))&&!item.is_some_and(|a|crate::lighting::closed_subsurface_item(doc,a,time)))){
            return Err(crate::error("GPU_UNSUPPORTED","subsurface","Requires an opaque certified closed native shell at the sampled time"));
        }
        let dielectric_id=if passes.scene_refraction && opacity>=1. && draw_surface.clone().is_some_and(|s|crate::scene_render_settings::closed_dielectric(doc,layer,&s)) { (scene_layer_index+1) as u32 }else{0};
        let rough_entry=prepared_surface.as_ref().map_or(0.,|s|s.transmission_roughness);
        if !crate::scene_render_settings::layout_active(doc) && rough_entry>0. && collect.is_none() && (!accelerated || dielectric_id==0) {
            return Err(crate::error("GPU_UNSUPPORTED","transmission_roughness","Rough entry requires resident closed dielectric geometry at the sampled time"));
        }
        let native_face_surfaces=crate::face_materials::draw_surfaces(doc,layer,draw.receiver,item,procedural.as_deref(),&faces)?;
        if crate::caustic_scope::water_active()&&crate::caustic_scope::config().is_some_and(|c|c.caster!=layer.id)
            &&(draw_surface.as_ref().is_some_and(|s|s.transmission>0.||s.subsurface>0.)
              ||native_face_surfaces.as_ref().is_some_and(|ss|ss.iter().flatten().any(|s|s.transmission>0.||s.subsurface>0.))){
            return Err(crate::error("CAUSTIC_WATER_REFUSED",&layer.id,"Separate/nested transmissive or scattering media unsupported in first open-water tier"));
        }
        if emission_mask&&collect.is_none()&&data_info[3]<=0.{return Err(crate::error("MISSING_TEXTURE",&layer.id,"Emission Mask did not produce a resident scalar atlas"));}
        if emission_mask&&(native_face_surfaces.is_some()||extrusion.is_some()){return Err(crate::error("GPU_UNSUPPORTED",&layer.id,"Emission Mask does not support regional or text materials"));}
        if optical_info[3]>0.&&(native_face_surfaces.is_some()||extrusion.is_some()){return Err(crate::error("GPU_UNSUPPORTED",&layer.id,"SSS image maps are not qualified with regional or text materials"));}
        let bump_surface=draw_surface.as_ref().filter(|s|!crate::scene_render_settings::layout_active(doc)&&s.maps.active_bump().is_some());
        if native_face_surfaces.as_ref().is_some_and(|v|v.iter().flatten().any(|s|s.maps.active_bump().is_some()))
            ||text_surfaces.as_ref().is_some_and(|(v,_)|v.iter().any(|s|s.maps.active_bump().is_some())){
            return Err(crate::error("UNSUPPORTED_BUMP",&layer.id,"Shader Bump first tier requires one whole-mesh material, not per-region or text materials"));
        }
        if let Some(s)=bump_surface{
            if !is_mesh||extrusion.is_some()||native_face_surfaces.is_some()||opacity<1.||!layer.masks.is_empty()||layer.effects.iter().any(|e|e.enabled)
                ||independent_material&&(s.mapping.triplanar()||s.maps.displacement!=0.)
                ||!crate::mesh_texture::opaque_base_for_mapped_secondary(doc,s,cancelled)?{
                return Err(crate::error("UNSUPPORTED_BUMP",&layer.id,"Shader Bump requires opaque native mesh, full UV coverage and no layer opacity, masks or effects"));
            }
        }
        if !holdout && (collect.is_some() || collect_ray_now) {
            // Capture actual time-evaluated native geometry for optical
            // transport; never append open interface to stock closed BVH.
            if crate::caustic_water::selected(&layer.id){
                crate::caustic_water::capture_world(layer,draw_surface.as_ref(),is_mesh,opacity,&vertices,&faces,smooth_normals.as_deref())?;
            }
            if crate::caustic_scope::water_active()&&crate::caustic_scope::config().is_some_and(|c|c.caster==layer.id){
                crate::caustic_scope::capture_water_frame(layer,draw_surface.as_ref(),is_mesh,opacity,&vertices,&faces,smooth_normals.as_deref())?;
            }
            let _collection_profile=crate::profile_capture::scope("3D / ray and caster face collection");
            // Geometry with known opaque coverage is collected for bounded
            // shadow transport. Direct RGB still maps do not change the mesh
            // silhouette; alpha-capable and procedural maps are not promoted
            // to opaque casters. Transmissive materials retain prior rules.
            let shadow_surface = plane_surface
                .clone()
                .or_else(|| draw_surface.clone())
                .filter(|s| s.enabled);
            let bump_mapped=shadow_surface.as_ref().is_some_and(|s|s.maps.active_bump().is_some());
            let mapped_direct_opaque=mapped_medium||(emission_mask&&!triplanar)||((passes.mapped_secondary||bump_mapped)&&is_mesh
                &&match shadow_surface.as_ref(){Some(s) if crate::ray_scene::mapped_surface_eligible(s)=>crate::mesh_texture::opaque_base_for_mapped_secondary(doc,s,cancelled)?,_=>false});
            let mapped_text_opaque=if passes.mapped_secondary && extrusion.is_some(){
                let mut ok=true;
                if let Some((surfaces,_))=&text_surfaces {for s in surfaces{
                    if s.transmission!=0.||s.subsurface!=0.||!crate::mesh_texture::opaque_base_for_mapped_secondary(doc,s,cancelled)?{ok=false;break;}
                }}else{ok=false;}
                ok
            }else{false};
            let can_cast = (is_mesh
                || extrusion.is_some()
                || (solid_plane && evaluate::material(doc, layer).1[3] >= 1.))
                && opacity >= 1.
                && (!has_base_texture || mapped_direct_opaque || mapped_text_opaque || triplanar || (is_mesh
                    && (crate::mesh_texture::opaque_still_base_for_shadow(doc, layer, cancelled)?
                        || (collect.is_some()&&collect_reflection.is_none()
                            && crate::mesh_texture::opaque_uv_graph_base_for_shadow(doc,layer,time,resident_output,cancelled)?))))
                && layer.masks.is_empty()
                && layer.effects.iter().all(|e| !e.enabled);
            let transmissive = shadow_surface
                .as_ref()
                .filter(|s| {
                    s.transmission > 0.
                        && doc
                            .required_features
                            .iter()
                            .any(|feature| feature == "transparent-shadows.v1")
                })
                .is_some();
            if collect_ray_now && ((can_cast && (dielectric_id!=0 || (!transmissive && shadow_surface.as_ref().is_none_or(|s|s.transmission==0.)))) || secondary_still_plane) {
                let collection=collect_reflection.as_deref_mut().unwrap_or(&mut reflection_collection);
                if collection.geometry.len().checked_add(faces.len()).is_none_or(|n|n>crate::scene_lights::MAX_SECONDARY_RAY_TRIANGLES) {
                    return Err(crate::error("LIMIT_EXCEEDED","scene-reflections","Bounded secondary world geometry exceeds 262,144 faces"));
                }
                // The actual projected material has already resolved its
                // source and atlas. Share that texture rather than decoding
                // or flattening it a second time for reflection.
                // In a closed dielectric record the otherwise-unused
                // secondary base-texture slots carry its numeric normal map.
                // Both interfaces share the exact resolved atlas/UV mapping.
                let ray_texture=if dielectric_id!=0 {normal_texture.as_ref()}
                    else if secondary_still_plane {secondary_still_texture.as_ref().or(base_texture.as_ref())}
                    else {base_texture.as_ref().filter(|_|is_mesh && has_base_texture)};
                let ray_texture_info=if dielectric_id!=0 {normal_info}
                    else if secondary_still_texture.is_some(){secondary_still_info}else{texture_info};
                let cpu_texture=ray_texture.filter(|t|!t.pixels.is_empty()).map(|t|{
                    let index=collection.textures.len();
                    collection.textures.push(crate::mesh_texture::Texture{
                        levels:t.levels.clone(),mapping:t.mapping.clone(),width:t.width,height:t.height,pixels:t.pixels.clone(),uvs:t.uvs.clone()
                    });
                    index
                });
                let tri_cpu_data=if triplanar{data_texture.as_ref().filter(|t|!t.pixels.is_empty()).map(|t|{
                    let index=collection.textures.len();
                    collection.textures.push(crate::mesh_texture::Texture{levels:t.levels.clone(),mapping:t.mapping.clone(),width:t.width,height:t.height,pixels:t.pixels.clone(),uvs:t.uvs.clone()});index
                })}else{None};
                let tri_normal=if let Some(basis)=tri_normal_basis{
                    let texture=normal_texture.as_ref().ok_or_else(||crate::error("MISSING_TEXTURE",&layer.id,"Missing projected normal image in secondary material"))?;
                    let cpu_normal=(!texture.pixels.is_empty()).then(||{
                        let i=collection.textures.len();collection.textures.push(crate::mesh_texture::Texture{
                            levels:texture.levels.clone(),mapping:texture.mapping.clone(),width:texture.width,height:texture.height,pixels:texture.pixels.clone(),uvs:texture.uvs.clone()
                        });i
                    });
                    Some(std::sync::Arc::new(crate::ray_scene::TriplanarNormalRay{normal_info,basis,cpu_normal}))
                }else{None};
                let mut mapped_cpu_slots:[Option<[Option<usize>;3]>;5]=[None;5];
                for (i,face) in faces.iter().enumerate() {
                    let region_index=extrusion.as_ref().map(|g|g.regions[i].index());
                    let region=native_face_surfaces.as_ref().and_then(|v|v.get(i)).and_then(Option::as_ref)
                        .or_else(||extrusion.as_ref().and_then(|geometry|text_surfaces.as_ref().map(|(materials,_)|&materials[geometry.regions[i].index()])));
                    if (passes.mapped_secondary||mapped_medium||bump_mapped||emission_mask) && dielectric_id==0 && !triplanar &&
                        ((region.is_some()&&mapped_text_opaque)||(region.is_none()&&mapped_direct_opaque)){
                        if let Some(s)=region.or(shadow_surface.as_ref()).filter(|s|crate::ray_scene::mapped_surface_eligible(s)||mapped_medium){
                            let region_maps=region_index.and_then(|idx|text_region_textures.get(idx));
                            let base=region_maps.map_or(base_texture.as_ref(),|r|r.base.as_ref());
                            let normal=region_maps.map_or(normal_texture.as_ref(),|r|r.normal.as_ref());
                            let data=region_maps.map_or(data_texture.as_ref(),|r|r.data.as_ref());
                            let source_uv=base.or(normal).or(data).or(optical_texture.as_ref()).and_then(|t|refined_uvs.as_ref().unwrap_or(&t.uvs).get(i).copied().flatten());
                            if let Some(uv)=source_uv{
                                let slot=region_index.unwrap_or(4);
                                let cpu=*mapped_cpu_slots[slot].get_or_insert_with(||[base,normal,data].map(|texture|{
                                    texture.filter(|t|!t.pixels.is_empty()).map(|t|{
                                        let index=collection.textures.len();collection.textures.push(crate::mesh_texture::Texture{
                                            levels:t.levels.clone(),mapping:t.mapping.clone(),width:t.width,height:t.height,pixels:t.pixels.clone(),uvs:t.uvs.clone()
                                        });index
                                    })
                                }));
                                // All channels use one resolved authored UV space and mapping.
                                // Tangents follow the same transformed coordinates as primary shading.
                                let world=face.map(|v|vertices[v]);
                                let bump=s.maps.active_bump().map_or([0.;3],|b|b.pack());
                                let basis=if normal.is_some()||bump[0]!=0.{crate::normal_map::basis(world,uv.map(|v|s.mapping.transform(v)))}else{None};
                                let residual=if bump[0]!=0.&&s.maps.displacement!=0. {
                                    let h=bump_realized.as_ref().and_then(|v|v.get(i)).ok_or_else(||crate::error("UNSUPPORTED_BUMP",&layer.id,"Missing actual displaced face Height"))?;
                                    crate::surface_bump::uv_gradient(uv.map(|q|s.mapping.transform(q)),h.map(f64::from)).ok_or_else(||crate::error("UNSUPPORTED_BUMP",&layer.id,"Singular displaced UV residual metric"))?
                                }else{[0.;2]};

                                if bump[0]!=0.&&(basis.is_none()||data.is_none()){return Err(crate::error("UNSUPPORTED_BUMP",&layer.id,"Shader Bump requires finite nondegenerate UV/world derivatives and actual resident Height"));}
                                let mut record=crate::ray_scene::ReflectionTriangle::new(world,crate::ray_scene::ReflectionMaterial::from_mapped_surface(s));
                                record.receiver_mask=receiver_mask;record.receiver_sh0=receiver_sh0;
                                record.uv=uv;record.gpu_uv=if s.mapping.rotation_degrees!=0.{uv.map(|v|s.mapping.transform(v))}else{uv};
                                record.cpu_texture=cpu[0];
                                record.texture_info=region_maps.map_or(texture_info,|r|r.base_info);
                                if base.is_none(){record.texture_info=[0.;4];}
                                record.texture_info[3]=crate::ray_scene::MAPPED_RAY_TAG+if base.is_some()&&record.texture_info[1]>0.{s.mapping.code()}else{0.};
                                record.texture_mapping=if s.mapping.rotation_degrees!=0.{[1.,1.,0.,0.]}else{[s.mapping.scale[0]as f32,s.mapping.scale[1]as f32,s.mapping.offset[0]as f32,s.mapping.offset[1]as f32]};
                                record.dielectric_normals=smooth_normals.as_ref().and_then(|n|n.get(i).copied());
                                record.mapped=Some(std::sync::Arc::new(crate::ray_scene::MappedRay{
                                    normal_info:region_maps.map_or(normal_info,|r|r.normal_info),
                                    data_info:region_maps.map_or(data_info,|r|r.data_info),
                                    tangent:basis.map_or([[0.;3];2],|v|v.map(|t|t.map(|x|x as f32))),
                                    has_basis:basis.is_some(),bump,residual,cavity:s.maps.cavity_strength.map_or(0.,|v|1.+v as f32),
                                    cpu_normal:cpu[1],cpu_data:cpu[2],
                                }));
                                if let Some(s)=medium {record.dielectric_id=medium_id;let [r,g,b]=s.scatter_radius;record.mapped_scatter=Some([r as f32,g as f32,b as f32,s.subsurface as f32]);if optical_info[3]>0.{record.optical_info=Some(optical_info);}}
                                if crate::lighting::emission_mask(s){
                                    if data_info[3]<=0.{return Err(crate::error("MISSING_TEXTURE",&layer.id,"Emission Mask requires native scalar map atlas"))}
                                    record.emission_mask=Some(s.emission_color.map(|v|(v*s.emission) as f32));
                                }
                                record.caustic_tag=crate::caustic_scope::tag(doc,layer,i,Some(s),record.dielectric_id)?;
                                collection.geometry.push(record);continue;
                            }
                        }
                    }
                    if emission_mask&&!triplanar{return Err(crate::error("UNSUPPORTED_MATERIAL",&layer.id,"Emission Mask secondary needs complete native UV chart and material packet"));}
                    let uv=ray_texture.and_then(|t|refined_uvs.as_ref().unwrap_or(&t.uvs).get(i).copied().flatten());
                    let material=if secondary_still_plane && shadow_surface.is_none(){
                        crate::ray_scene::ReflectionMaterial::unlit([1.;3],true)
                    }else if unlit_solid{
                        let rgba=evaluate::material(doc,layer).1;
                        crate::ray_scene::ReflectionMaterial::unlit([rgba[0],rgba[1],rgba[2]],false)
                    }else{
                        crate::ray_scene::ReflectionMaterial::from_surface(region.or(shadow_surface.as_ref()),uv.is_some()||triplanar)
                    };
                    let mut record=crate::ray_scene::ReflectionTriangle::new(face.map(|i|vertices[i]),material);
                    record.receiver_mask=receiver_mask;record.receiver_sh0=receiver_sh0;
                    record.dielectric_id=dielectric_id;
                    if let (Some(field),Some(local))=(shadow_surface.as_ref().and_then(|s|s.object_field),field_vertices.as_ref()){
                        record.pack_object_field(field,face.map(|i|local[i]));
                        // Reuse the existing octahedral normal payload for
                        // field secondary hits as well as closed glass.
                        record.dielectric_normals=smooth_normals.as_ref().and_then(|n|n.get(i).copied());
                    }
                    if triplanar {
                        let local=field_vertices.as_ref().ok_or_else(||crate::error("INVALID_MATERIAL",&layer.id,"Missing triplanar local vertices"))?;
                        let ns=tri_source_normals.as_ref().and_then(|n|n.get(i)).ok_or_else(||crate::error("INVALID_MATERIAL",&layer.id,"Missing triplanar source normals"))?;
                        let corners=std::array::from_fn(|corner|{
                            let p=local[face[corner]];
                            [p[0],p[1],p[2],crate::triplanar::pack_normal(ns[corner].map(|x|x as f32))]
                        });
                        let mapping=&ray_texture.ok_or_else(||crate::error("MISSING_TEXTURE",&layer.id,"Missing triplanar base texture"))?.mapping;
                        let tri_bump=shadow_surface.as_ref().and_then(|s|s.maps.active_bump()).map_or([0.;3],|b|b.pack());
                        let tri_realized=if tri_bump[0]!=0.&&shadow_surface.as_ref().is_some_and(|s|s.maps.displacement!=0.){
                            *bump_realized.as_ref().and_then(|h|h.get(i)).ok_or_else(||crate::error("UNSUPPORTED_BUMP",&layer.id,"Missing native projected secondary Height witness"))?
                        }else{[0.;3]};
                        record.triplanar=Some(std::sync::Arc::new(crate::ray_scene::TriplanarRay{cavity:shadow_surface.as_ref().and_then(|s|s.maps.cavity_strength).map_or(0.,|v|1.+v as f32),normal:tri_normal.clone(),local:corners,data_info,cpu_data:tri_cpu_data,bump:tri_bump,realized:tri_realized}));
                        record.cpu_texture=cpu_texture;
                        record.texture_info=ray_texture_info;
                        record.texture_info[3]=if tri_normal.is_some(){crate::triplanar::NORMAL_TAG}else{crate::triplanar::TAG}+mapping.code();
                        record.texture_mapping=[mapping.scale[0] as f32,mapping.scale[1] as f32,mapping.offset[0] as f32,mapping.offset[1] as f32];
                        record.dielectric_normals=smooth_normals.as_ref().and_then(|n|n.get(i).copied());
                        if emission_mask{
                            let s=shadow_surface.as_ref().unwrap();if data_info[3]<=0.{return Err(crate::error("MISSING_TEXTURE",&layer.id,"Emission Mask requires native projected scalar atlas"))}
                            record.emission_mask=Some(s.emission_color.map(|v|(v*s.emission) as f32));
                        }
                    }
                    if dielectric_id!=0 {record.dielectric_normals=smooth_normals.as_ref().and_then(|n|n.get(i).copied());}
                    if let (Some(t),Some(uv))=(ray_texture,uv) {
                        if record.material.supported || dielectric_id!=0 {
                            record.uv=uv;
                            record.gpu_uv=if t.mapping.rotation_degrees!=0. {uv.map(|uv|t.mapping.transform(uv))}else{uv};
                            record.cpu_texture=cpu_texture;
                            record.texture_info=ray_texture_info;
                            if accelerated {record.texture_info[3]=t.mapping.code();}
                            record.texture_mapping=if t.mapping.rotation_degrees!=0. {[1.,1.,0.,0.]}else{
                                [t.mapping.scale[0] as f32,t.mapping.scale[1] as f32,t.mapping.offset[0] as f32,t.mapping.offset[1] as f32]
                            };
                        }
                    }
                    if let Some(s)=medium {
                        let [r,g,b]=s.scatter_radius;
                        record.dielectric_id=medium_id;
                        let scatter=[r as f32,g as f32,b as f32,s.subsurface as f32];
                        if record.triplanar.is_some(){record.mapped_scatter=Some(scatter);if optical_info[3]>0.{record.optical_info=Some(optical_info);}}
                        else if mapped_medium{return Err(crate::error("UNSUPPORTED_MATERIAL",&layer.id,"Mapped subsurface requires complete native UV charts and map payload"));}
                        else{record.texture_mapping=scatter;}
                    }
                    record.caustic_tag=crate::caustic_scope::tag(doc,layer,i,region.or(shadow_surface.as_ref()),record.dielectric_id)?;
                    collection.geometry.push(record);
                }
            }
            if collect_reflection.is_some() {continue;}
            if let Some(casters)=collect.as_deref_mut() {
            if can_cast && transmissive {
                if let Some(casters) = collect_transparent.as_deref_mut() {
                    if casters.len() + faces.len() > 4096 {
                        return Err(crate::error(
                            "LIMIT_EXCEEDED",
                            "shadows",
                            "Shadow transport supports at most 4096 triangles in a 3D group",
                        ));
                    }
                    let transmission = shadow_surface.as_ref().unwrap().transmission;
                    let color = if doc
                        .required_features
                        .iter()
                        .any(|feature| feature == "colored-transparent-shadows.v1")
                    {
                        shadow_surface.as_ref().map_or([1.; 3], |surface| {
                            surface.color.map(|value| value.clamp(0., 1.))
                        })
                    } else {
                        [1.; 3]
                    };
                    if transmission < 1. {
                        casters.extend(faces.iter().map(|face| {
                            crate::scene_lights::TransparentOccluder {
                                triangle: face.map(|i| vertices[i]),
                                transmission,
                                color,
                            }
                        }));
                    }
                }
            } else if can_cast {
                if casters.len().checked_add(faces.len()).and_then(|n|n.checked_add(crate::instance_ray_bvh::local_shadow::count(casters))).is_none_or(|n|n>crate::scene_lights::MAX_OPAQUE_SHADOW_TRIANGLES) {
                    return Err(crate::error(
                        "LIMIT_EXCEEDED",
                        "shadows",
                        "Opaque shadows exceed the bounded 262,144 world caster faces in a 3D group",
                    ));
                }
                if !crate::instance_ray_bvh::local_shadow::admit(occurrence,&vertices,faces.as_ref(),casters){
                    casters.extend(faces.iter().map(|face| face.map(|i| vertices[i])));
                }
            }
            continue;
            }
        }
        // Collect photos here, before camera clipping, once their atlas
        // offsets are known. Both faces use the same UVs as the visible pass.
        if lit_photo && lights.iter().any(|l| l.source.shadows) {
            let strength = opacity * (1. - prepared_surface.as_ref().unwrap().transmission);
            if strength > 0. {
                for (index, face) in faces.iter().enumerate() {
                    image_casters.push(crate::gpu_scene::ImageCaster {
                        triangle: face.map(|i| vertices[i]),
                        atlas: [texture_info[0], texture_info[1], texture_info[2]],
                        second: index == 1,
                        strength: strength as f32,
                    });
                }
            }
        }
        let source_only_plane = !is_mesh
            && ((item.is_some_and(|item| matches!(item.kind.as_str(), "image" | "video")) && !lit_photo)
                || ((matches!(item.map(|item| item.kind.as_str()), Some("vector" | "text"))
                    && layer.extrusion.is_none())
                    && !prepared_lit_surface)
                || nested_composition_source
                || (resident_prepared_source_plane
                    && (layer.shape.is_some() || layer.kind == "shape")
                    && !prepared_lit_surface)
                || (layer.kind == "solid"
                    && item.is_none_or(|item| item.kind == "solid")
                    && (!layer.masks.is_empty()
                        || layer.effects.iter().any(|effect| effect.enabled))
                    && !prepared_lit_surface));
        let authored = if source_only_plane {
            None
        } else {
            plane_surface
                .or_else(|| draw_surface.clone())
                .filter(|s| s.enabled)
        };
        let layout=crate::scene_render_settings::layout_active(doc) && crate::scene_render_settings::layout_geometry(doc,layer);
        let mut scene_light=if layout {crate::scene_render_settings::layout_light()}else {crate::lighting::at_time(doc,time)?};
        if layout{
            crate::profile_capture::count("3D Layout neutral geometry layers",1);
        }else if !passes.direct_lights || (c.layers.iter().any(|l| l.light.as_ref().is_some_and(|s|s.kind!=crate::scene_lights::Kind::Ambient))
            // The item inspector explicitly replaces scene lighting, with
            // all authored lights hidden. Preserve ordinary render semantics.
            && !(crate::scene_render_settings::preview_detail_active()
                && crate::lighting::inspection_light_requested(doc) && lights.is_empty())) {
            scene_light.intensity = 0.;
            scene_light.fill = None;
        }
        let _projection_profile=crate::profile_capture::scope("3D / camera projection, clipping and triangle records");
        let world_vertices = vertices;
        // This first direct raster path admits only fully-front, material
        // shaded mesh layers without effects or GPU displacement. The
        // transformed AABB corners conservatively prove no near clipping
        // is needed; all other layers preserve the exact CPU route.
        let gpu_project_layer=!emission_mask && optical_info[3]==0. && native_face_surfaces.is_none() && !triplanar && accelerated && resident_output && crate::render::gpu_projected_this_preview()
            && is_mesh && extrusion.is_none() && authored.is_some() && layer.effects.is_empty()
            && !gpu_displacement && !catcher && !holdout && !world_vertices.is_empty()
            && {
                let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
                for v in &world_vertices {for i in 0..3{lo[i]=lo[i].min(v[i]);hi[i]=hi[i].max(v[i]);}}
                (0..8).all(|mask|camera_point(std::array::from_fn(|i|if mask&(1<<i)!=0{hi[i]}else{lo[i]}))[2]<=focal-2.)
            };
        if !gpu_project_layer || layout || authored.is_none() {
            local_candidate=None;
        }
        let vertices: Vec<_> = if gpu_project_layer {Vec::new()}else{world_vertices.iter().copied().map(camera_point).collect()};
        let gpu_camera_basis=if gpu_project_layer{
            let center=camera_point(camera_position);
            let mut basis=[[0.;3];3];
            for axis in 0..3{
                let mut point=camera_position;point[axis]+=1.;let transformed=camera_point(point);
                for row in 0..3{basis[row][axis]=(transformed[row]-center[row])as f32;}
            }
            Some(basis)
        }else{None};
        // Project indexed vertices once. Near-clipped fragments still
        // project newly generated corners using exactly the same arithmetic.
        let project = |p:[f64;3]| {
            let z=1. / (focal-p[2]);
            let screen=[source_width*0.5+(p[0]-source_width*0.5)*focal*z,
                source_height*0.5+(p[1]-source_height*0.5)*focal*z,z];
            [(screen[0]+projection_offset[0]-projection[0])*projection[2],
             (screen[1]+projection_offset[1]-projection[1])*projection[2],screen[2]].map(|v|f64::from(v as f32))
        };
        let near_z=focal-1.-gpu_displacement_amount.abs();
        let projected:Vec<_>=vertices.iter().copied().map(|p|if p[2]<=near_z { project(p) } else {[0.;3]}).collect();
        crate::profile_capture::count("3D indexed camera projected vertices",projected.len() as u64);
        let layer_packet = if accelerated {
            let mut packet = [[0f32; 4]; 72];
            // Preserve the legacy white emission tint when no authored
            // material is present. A zeroed reserved record would make
            // old projects render differently on the GPU.
            packet[69] = [1., 1., 1., 0.];
            if resident_unlit_plane_source {
                // The source frame is premultiplied linear RGBA in the
                // atlas. Apply its texel and alpha exactly once in the
                // unlit path; packet[12].a carries layer/parent opacity.
                packet[70][0] = 1.;
            }
            for (i, coefficient) in environment.iter().enumerate() {
                packet[48 + i][..3].copy_from_slice(&coefficient.map(|v| v as f32));
            }
            if has_reflection {
                packet[57] = [1., reflection_rotation.to_radians() as f32, 0., 0.];
            }
            packet[23][0] = lights.len() as f32;
            packet[57][2]=receiver_mask.map_or(0.,|m|1.+m as f32);
            // Padding in SH rows. All radiance origins need the same count.
            if passes.diffuse_bounce {
                // Shared SH padding flags: 1 directional weights, 2 nested
                // diffuse sample stream. Zero preserves the old shader path.
                packet[57][3]=u32::from(passes.directional_diffuse_transport) as f32;
                if passes.diffuse_path_samples>0 {
                    packet[57][3]+=2.;
                    packet[55][3]=passes.diffuse_path_samples as f32;
                } else {packet[55][3]=passes.transport_samples as f32;}
                if passes.diffuse_bounce_depth>1 {packet[56][3]=passes.diffuse_bounce_depth as f32;}
            }
            if scatter_active {packet[53][3]=passes.transport_samples as f32;}
            if let Some(s)=medium {
                packet[48][3]=medium_id as f32;
                for (i,v) in s.scatter_radius.iter().enumerate(){packet[49+i][3]=*v as f32;}
                packet[52][3]=s.subsurface as f32;
            }
            if rough_entry>0. && dielectric_id!=0 {
                packet[54][3]=rough_entry as f32;
                packet[53][3]=passes.transport_samples as f32;
            }
            packet[71][1]=dielectric_id as f32;
            packet[71][2]=if passes.background_transmission {0.}else{1.};
            packet[23][3] = if passes.scene_reflections {passes.reflection_samples as f32} else {0.};
            if passes.diffuse_bounce && passes.diffuse_gi_denoise {
                packet[70][2]=2.;
                packet[70][3]=(scene_layer_index+1) as f32;
            } else if passes.scene_reflections && passes.reflection_denoise {
                packet[70][2]=1.;
                packet[70][3]=(scene_layer_index+1) as f32;
            }
            if passes.geometry_ao {
                packet[23][1] = passes.ao_radius as f32;
                packet[23][2] = passes.ao_samples as f32;
            }
            for (i, light) in lights.iter().enumerate() {
                let j = 24 + 3 * i;
                packet[j][..3].copy_from_slice(&light.vector.map(|v| v as f32));
                packet[j][3] = if light.area.is_some() {3.} else if light.source.kind == crate::scene_lights::Kind::Spot {
                    2.
                } else if light.source.kind == crate::scene_lights::Kind::Point {
                    1.
                } else {
                    0.
                };
                packet[j + 1][..3].copy_from_slice(&light.source.color.map(|v| v as f32));
                packet[j + 1][3] = light.source.intensity as f32;
                packet[j + 2] = [
                    light.source.distance as f32,
                    if light.source.shadows {
                        light.source.shadow_samples as f32
                    } else {
                        0.
                    },
                    light.source.bias as f32,
                    (if light.source.kind == crate::scene_lights::Kind::Directional {
                        light.source.softness.to_radians().tan()
                    } else {
                        light.source.softness
                    }) as f32,
                ];
            }
            packet
        } else { [[0f32;4];72] };
        let gpu_camera_id=if let Some(basis)=gpu_camera_basis{
            let mut camera=[[0f32;4];6];
            for row in 0..3{camera[row][..3].copy_from_slice(&basis[row]);}
            camera[3]=[source_width as f32,source_height as f32,focal as f32,projection[2]as f32];
            camera[4]=[(projection_offset[0]-projection[0])as f32,(projection_offset[1]-projection[1])as f32,0.,0.];
            camera[5][..3].copy_from_slice(&camera_position.map(|v|v as f32));
            project_cameras.push(camera);project_cameras.len()as f32
        }else{0.};
        // Only the fully-front static face template path can reuse this
        // packet. Includes exact evaluated geometry, all source UV
        // identities, atlas slot/levels/mapping, surface, lighting and
        // opacity. Camera state is solely in the per-layer GPU table.
        let template_uvs=[base_texture.as_ref().map(|t|t.uvs.clone()),normal_texture.as_ref().map(|t|t.uvs.clone()),data_texture.as_ref().map(|t|t.uvs.clone())];
        let template_key=if procedural.is_none() && gpu_project_layer && refined_uvs.is_none() && faces.len()>=128{
            let _key_profile=crate::profile_capture::scope("3D GPU static source attribute key");
            (||->Option<Vec<u8>>{
                let mut key=Vec::new();
                key.extend_from_slice(&wire_width.to_ne_bytes());
                if local_candidate.is_some(){
                    // Immutable source weak identity is checked separately.
                    // Position/normal slots are rewritten each frame by GPU
                    // producer. All remaining authored/static keys stay exact.
                    key.push(2);
                }else{
                    raw_f64(&mut key,world_vertices.as_flattened());
                    raw_usize(&mut key,faces.as_flattened());
                    if let Some(n)=&smooth_normals{key.push(1);raw_f64(&mut key,n.as_flattened().as_flattened());}else{key.push(0);}
                }
                raw_f32(&mut key,layer_packet.as_flattened());
                raw_f32(&mut key,&[gpu_camera_id,opacity as f32]);
                raw_f32(&mut key,&texture_info);raw_f32(&mut key,&normal_info);raw_f32(&mut key,&data_info);
                key.extend_from_slice(&staged_data_mips.unwrap_or_else(||gpu_data_texture.as_ref().map_or(0,|m|m.texture.mip_count())).to_ne_bytes());
                let state=serde_json::to_vec(&(&authored,&scene_light,base_texture.as_ref().map(|t|(&t.mapping,t.levels.len())),normal_texture.as_ref().map(|t|(&t.mapping,t.levels.len())),data_texture.as_ref().map(|t|(&t.mapping,t.levels.len())))).ok()?;
                key.extend_from_slice(&state);
                Some(key)
            })()
        }else{None};
        // A candidate that has no stable static template must remain
        // unmodified legacy for this pose, not accidentally reuse stale
        // transformed output from another raster range.
        if template_key.is_none(){local_candidate=None;}
        if let Some(key)=&template_key{
            let _cache_profile=crate::profile_capture::scope("3D GPU static face template lookup and reuse");
            if let Some(range)=gpu_face_templates_append(occurrence,key,&template_uvs,local_candidate.as_ref().map(|v|&v.0),&mut triangles)?{
                if let Some((source,rows,cofactors))=&local_candidate{
                    if let Some(p)=&packet_placement {
                        crate::gpu_local_raster::add_mograph_placement(&mut local_raster,source,p,range.start..range.start+range.count,&world_vertices)
                    }else{local_raster.add(source,range.start..range.start+range.count,*rows,*cofactors)}
                        .map_err(crate::gpu_local_raster::unavailable)?;
                    crate::profile_capture::count("3D local instance template faces reused",range.count as u64);
                }
                crate::profile_capture::count("3D resident GPU shaded faces avoiding CPU shade",range.count as u64);
                static_face_ranges.push(range);
                continue;
            }
            crate::profile_capture::count("3D GPU static face template cache miss",1);
        }
        let wire_geometry=wire_width!=0&&crate::scene_render_settings::layout_geometry(doc,layer);
        let template_start=triangles.len();
        let mut skipped_raster=0_u64;
        let mut native_rgb_faces=0_u64;
        for (face_index, face) in faces.iter().enumerate() {
            let camera_corners = if gpu_project_layer {[[0.;3];3]}else{face.map(|i| vertices[i])};
            // GPU-only displacement legacy packets still need their existing
            // conservative margin until displacement can be clipped post-evaluation.
            if gpu_displacement && camera_corners.iter().any(|v|v[2] > near_z) { continue; }
            let (clipped, count) = if gpu_project_layer{([FACE_IDENTITY;2],1)}else{clip_face_near(camera_corners,near_z)};
            for &weights in &clipped[..count] {
            let world = clip_attributes(camera_corners, weights);
            let points = clip_attributes(face.map(|i|world_vertices[i]),weights);
            let field_corners=field_vertices.as_ref().map(|vertices|{
                clip_attributes(face.map(|i|vertices[i].map(f64::from)),weights).map(|v|v.map(|x|x as f32))
            });
            let tri_corners=if triplanar{
                let local=field_corners.ok_or_else(||crate::error("INVALID_MATERIAL",&layer.id,"Missing local triplanar corners"))?;
                let normals=tri_source_normals.as_ref().and_then(|n|n.get(face_index)).ok_or_else(||crate::error("INVALID_MATERIAL",&layer.id,"Missing triplanar source corner normals"))?;
                let ns=clip_attributes(*normals,weights);
                Some(std::array::from_fn::<_,3,_>(|i|[local[i][0],local[i][1],local[i][2],crate::triplanar::pack_normal(ns[i].map(|x|x as f32))]))
            }else{None};
            let region = extrusion
                .as_ref()
                .and_then(|g| text_region_textures.get(g.regions[face_index].index()));
            let base_texture = region.map_or(&base_texture, |r| &r.base);
            let normal_texture = region.map_or(&normal_texture, |r| &r.normal);
            let data_texture = region.map_or(&data_texture, |r| &r.data);
            let gpu_data_texture = region.map_or(&gpu_data_texture, |r| &r.gpu_data);
            let texture_info = region.map_or(texture_info, |r| r.base_info);
            let normal_info = region.map_or(normal_info, |r| r.normal_info);
            let data_info = region.map_or(data_info, |r| r.data_info);
            let uv_corners = |texture: &crate::mesh_texture::Texture| {
                refined_uvs
                    .as_ref()
                    .and_then(|uvs| uvs.get(face_index).copied().flatten())
                    .or_else(|| texture.uvs.get(face_index).copied().flatten())
                    .map(|uv|clip_attributes(uv,weights))
            };
            let gpu_uv_corners = |texture: &crate::mesh_texture::Texture| {
                uv_corners(texture).map(|coords| if texture.mapping.rotation_degrees == 0. {
                    coords
                } else {
                    coords.map(|uv| texture.mapping.transform(uv))
                })
            };
            let side_surface=procedural.as_ref().filter(|g|!layout && refined_uvs.is_none()
                && g.regions.get(face_index)==Some(&crate::procedural_geometry::Region::Side))
                .and_then(|g|authored.clone().map(|mut s|{
                    for (v,k) in s.color.iter_mut().zip(g.side_tint){*v*=k;}
                    s
                }));
            let authored =
                if let (Some(geometry), Some((surfaces, _))) = (&extrusion, &text_surfaces) {
                    Some(&surfaces[geometry.regions[face_index].index()])
                } else {
                    native_face_surfaces.as_ref().and_then(|v|v.get(face_index)).and_then(Option::as_ref)
                        .or(side_surface.as_ref()).or(authored.as_ref())
                };
            let screen = if gpu_project_layer {[[0.;3];3]}else if weights==FACE_IDENTITY {
                face.map(|i|projected[i])
            } else { world.map(project) };
            let edge = |a: [f64; 3], b: [f64; 3], p: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            if !gpu_project_layer && area.abs() < 1e-9 {
                continue;
            }
            let mut minx = screen
                .iter()
                .map(|p| p[0])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .clamp(0., width as f64) as usize;
            let mut maxx = screen
                .iter()
                .map(|p| p[0])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .clamp(0., width as f64) as usize;
            let mut miny = screen
                .iter()
                .map(|p| p[1])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .clamp(0., height as f64) as usize;
            let mut maxy = screen
                .iter()
                .map(|p| p[1])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .clamp(0., height as f64) as usize;
            if gpu_displacement {
                // Height changes camera-space Z, which can move projected
                // edges outside the undisplaced CPU bounds. The bounded
                // full-view bin keeps those GPU samples from being clipped.
                minx = 0;
                miny = 0;
                maxx = width;
                maxy = height;
            }
            // Empty clamped bounds cannot contribute any raster sample.
            // World casters and secondary rays were collected earlier and
            // remain intact, including entirely off-camera geometry.
            if resident_output && !gpu_project_layer && (minx==maxx || miny==maxy) {
                skipped_raster+=1;
                continue;
            }
            // A resident lit face is shaded on the GPU; its packet RGB is
            // not read by that branch. Keep authored alpha and full CPU
            // shade when any effect could transform the face color.
            let native_recompute_rgb=accelerated && resident_output && authored.is_some() && layer.effects.is_empty();
            let mut color = if native_recompute_rgb {
                native_rgb_faces+=1;
                [0.,0.,0.,1.]
            } else if resident_unlit_plane_source {
                [1.;4]
            } else if unlit_solid {
                let material=evaluate::material(doc,layer).1;
                [material[0],material[1],material[2],1.]
            } else if authored.is_some() {
                // Replaced unconditionally by authored lighting below.
                [0.,0.,0.,1.]
            } else {
                let u = [
                    world[1][0] - world[0][0],
                    world[1][1] - world[0][1],
                    world[1][2] - world[0][2],
                ];
                let v = [
                    world[2][0] - world[0][0],
                    world[2][1] - world[0][1],
                    world[2][2] - world[0][2],
                ];
                let n = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let len = n.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
                let light =
                    (0.25 + 0.75 * ((n[0] * 0.3 - n[1] * 0.5 + n[2] * 0.8) / len).abs()).min(1.);
                [0.4 * light, 0.28 * light, 0.8 * light, 1.]
            };
            let mut lighting_basis = None;
            if let Some(surface) = &authored {
                let a: [f64; 3] = std::array::from_fn(|i| points[1][i] - points[0][i]);
                let b: [f64; 3] = std::array::from_fn(|i| points[2][i] - points[0][i]);
                let normal = [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ];
                let normals = smooth_normals
                    .as_ref()
                    .map_or([normal; 3], |n| clip_attributes(n[face_index],weights));
                lighting_basis = Some((points, normals, camera_position));
                if !native_recompute_rgb {
                    let to_camera = std::array::from_fn(|i| {
                        camera_position[i] - (points[0][i] + points[1][i] + points[2][i]) / 3.
                    });
                    let rgb=crate::lighting::shade(surface,&scene_light,normal,to_camera);
                    color=[rgb[0],rgb[1],rgb[2],1.];
                }
            }
            evaluate::effects_precision(&mut color, &layer.effects, crate::precision::hdr(doc));
            let alpha = opacity as f32;
            let rgba = [
                color[0] as f32 * alpha,
                color[1] as f32 * alpha,
                color[2] as f32 * alpha,
                alpha,
            ];
            #[cfg(test)]
            MAIN_TRIANGLE_TRACE.with(|slot| {
                if let Some(trace) = slot.borrow_mut().as_mut() {
                    let edge_a: [f64; 3] = std::array::from_fn(|i| points[1][i] - points[0][i]);
                    let edge_b: [f64; 3] = std::array::from_fn(|i| points[2][i] - points[0][i]);
                    let face_normal = [
                        edge_a[1] * edge_b[2] - edge_a[2] * edge_b[1],
                        edge_a[2] * edge_b[0] - edge_a[0] * edge_b[2],
                        edge_a[0] * edge_b[1] - edge_a[1] * edge_b[0],
                    ];
                    let normals = smooth_normals
                        .as_ref()
                        .map_or([face_normal; 3], |values| clip_attributes(values[face_index],weights));
                    let material = authored.as_ref().map_or([0.; 8], |surface| {
                        [
                            surface.color[0] as f32,
                            surface.color[1] as f32,
                            surface.color[2] as f32,
                            surface.roughness as f32,
                            surface.metallic as f32,
                            surface.specular as f32,
                            surface.emission as f32,
                            surface.transmission as f32,
                        ]
                    });
                    trace.push(MainTriangleTrace {
                        layer_id: occurrence.to_owned(),
                        world: points,
                        camera: world,
                        screen,
                        normals,
                        rgba,
                        material,
                        height_uvs: data_texture.as_ref().and_then(uv_corners),
                        height_samples: refined_height_samples
                            .as_ref()
                            .and_then(|samples| samples.get(face_index).copied()),
                    });
                }
            });
            let bump=authored.and_then(|s|s.maps.active_bump()).map_or([0.;3],|b|b.pack());
            let tangent_texture=normal_texture.as_ref().or_else(||if bump[0]!=0.{data_texture.as_ref()}else{None});
            let tangent_basis = tangent_texture.and_then(|texture| {
                let uv = uv_corners(texture)?;
                let uv = uv.map(|v| texture.mapping.transform(v));
                crate::normal_map::basis(points, uv)
            });
            let residual=if !triplanar&&bump[0]!=0.&&authored.is_some_and(|s|s.maps.displacement!=0.){
                let h=bump_realized.as_ref().and_then(|v|v.get(face_index)).ok_or_else(||crate::error("UNSUPPORTED_BUMP",&layer.id,"Missing actual realized displaced Height"))?;
                let tex=data_texture.as_ref().ok_or_else(||crate::error("UNSUPPORTED_BUMP",&layer.id,"Missing resident Height metadata"))?;
                let uv=uv_corners(tex).ok_or_else(||crate::error("UNSUPPORTED_BUMP",&layer.id,"Missing clipped displaced UV"))?.map(|q|tex.mapping.transform(q));
                let clipped=clip_attributes(h.map(|v|[f64::from(v)]),weights).map(|v|v[0]);
                crate::surface_bump::uv_gradient(uv,clipped).ok_or_else(||crate::error("UNSUPPORTED_BUMP",&layer.id,"Singular clipped displaced UV residual metric"))?
            }else{[0.;2]};
            let tri_bump_realized=if triplanar&&bump[0]!=0.&&authored.is_some_and(|s|s.maps.displacement!=0.){
                let h=bump_realized.as_ref().and_then(|v|v.get(face_index)).ok_or_else(||crate::error("UNSUPPORTED_BUMP",&layer.id,"Missing actual projected closed Height witness"))?;
                clip_attributes(h.map(|v|[f64::from(v)]),weights).map(|v|v[0] as f32)
            }else{[0.;3]};
            if bump[0]!=0.&&((!triplanar&&tangent_basis.is_none())||(triplanar&&tri_corners.is_none())||data_texture.is_none()||accelerated&&data_info[3]<=0.){
                return Err(crate::error("UNSUPPORTED_BUMP",&layer.id,"Shader Bump requires complete finite world/UV derivatives and actual sampled Height"));
            }
            if accelerated {
                if triangles.len() >= crate::gpu_scene::MAX_VISIBLE_RASTER_TRIANGLES {
                    if resident_output {
                        return Err(crate::error(
                            "GPU_UNSUPPORTED",
                            "scene3d",
                            "scene exceeds the bounded 131,072 visible raster triangle limit",
                        ));
                    }
                    return composite_resolved(draws,
                        doc, layers, time, pixels, nesting, false, None, None, None, false, None,
                        cancelled,
                    );
                }
                let mut packet=layer_packet;
                for i in 0..3 {
                    for j in 0..3 { packet[i][j]=screen[i][j] as f32; }
                }
                packet[12] = rgba;
                if holdout {packet[70][1]=2.;}
                if catcher {
                    packet[70][1] = 1.;
                    for (index, point) in points.into_iter().enumerate() {
                        packet[3 + index][..3].copy_from_slice(&point.map(|v| v as f32));
                    }
                }
                if resident_prepared_source_plane {
                    // Unlike a direct decoded file, the local composition
                    // frame already contains its layer opacity and premultiplied
                    // source color. Avoid applying the outer value twice.
                    packet[12] = [1.; 4];
                }
                packet[18] = texture_info;
                packet[60] = normal_info;
                packet[61][0] = normal_texture
                    .as_ref()
                    .map_or(0., |t| t.levels.len() as f32);
                if !triplanar&&bump[0]!=0.{packet[61][1..].copy_from_slice(&bump);}
                if let Some(basis)=tri_normal_basis{
                    if normal_texture.is_none()||normal_info[3]<=0.{
                        return Err(crate::error("MISSING_TEXTURE",&layer.id,"Missing native projected normal atlas"));
                    }
                    packet[62][..3].copy_from_slice(&basis[0]);
                    packet[63][..3].copy_from_slice(&basis[1]);
                    packet[61][1..].copy_from_slice(&basis[2]);
                }else if let Some([t, b]) = tangent_basis {
                    for i in 0..3 {
                        packet[62][i] = t[i] as f32;
                        packet[63][i] = b[i] as f32;
                    }
                } else {
                    packet[60][3] = 0.;
                }
                packet[58] = data_info;
                packet[59][2..4].copy_from_slice(&optical_info[..2]);
                packet[62][3]=optical_info[2];packet[63][3]=optical_info[3];

                if triplanar&&bump[0]!=0.{
                    // Negative marker in optical dimension lane: opaque
                    // triplanar Bump explicitly excludes SSS/mapped optics.
                    // Keep RGB Normal affine basis in 61.yzw/62.xyz/63.xyz.
                    packet[59][2..4].copy_from_slice(&bump[..2]);
                    packet[62][3]=bump[2];packet[63][3]=-1.;
                }
                // Existing reserved material word: 0 = legacy AO; 1..2 = local
                // cavity with strength 0..1. Full material table/key already
                // covers this word; no added atlas binding or packet stride.
                packet[59][1] = if data_info[3]!=0. {
                    authored.and_then(|s|s.maps.cavity_strength).map_or(0.,|v|1.+v as f32)
                } else {0.};
                packet[59][0] = if let Some(mips)=staged_data_mips{mips.saturating_sub(1) as f32}else{gpu_data_texture.as_ref().map_or_else(
                    || {
                        data_texture
                            .as_ref()
                            .map_or(0., |texture| texture.levels.len() as f32)
                    },
                    |maps| maps.texture.mip_count().saturating_sub(1) as f32,
                )};
                if let Some(texture) = base_texture
                    .as_ref()
                    .or(data_texture.as_ref())
                    .or(normal_texture.as_ref())
                    .or(optical_texture.as_ref())
                {
                    packet[18][3] = if base_texture.is_some() {
                        texture.mapping.code()
                    } else {
                        0.
                    };
                    packet[20][0] = texture.levels.len() as f32;
                    packet[19] = [
                        texture.mapping.scale[0] as f32,
                        texture.mapping.scale[1] as f32,
                        texture.mapping.offset[0] as f32,
                        texture.mapping.offset[1] as f32,
                    ];
                    if texture.mapping.rotation_degrees != 0. {
                        // Rotation is affine: pre-map corner UVs for every
                        // shader channel, mip differential and height sample.
                        packet[19] = [1., 1., 0., 0.];
                    }
                    if let Some(corners)=tri_corners {
                        packet[18][3]=if tri_normal_basis.is_some(){crate::triplanar::NORMAL_TAG}else{crate::triplanar::TAG}+texture.mapping.code();
                        for i in 0..3{packet[15+i]=corners[i];}
                    }else{
                        let corners = gpu_uv_corners(texture).unwrap();
                        for (i, uv) in corners.iter().enumerate() {
                            packet[15 + i][0] = uv[0] as f32;
                            packet[15 + i][1] = uv[1] as f32;
                        }
                    }
                }
                if let (Some(field),Some(corners))=(authored.and_then(|s|s.object_field),field_corners) {
                    packet[18]=[0.,0.,0.,field.marker()];
                    packet[19]=field.params();
                    for i in 0..3 {packet[15+i][..3].copy_from_slice(&corners[i]);}
                }
                // Store high/low affine planes only after all geometry
                // displacement has been materialized and the packet's chosen
                // texture UVs are known. Dynamic legacy displacement packets
                // retain records 64–68 for their camera basis.
                if !gpu_displacement && !gpu_project_layer {
                    let plane_uvs = base_texture
                        .as_ref()
                        .or(data_texture.as_ref())
                        .or(normal_texture.as_ref())
                        .or(optical_texture.as_ref())
                        .and_then(gpu_uv_corners)
                        .unwrap_or([[0.; 2]; 3]);
                    if let Some(planes) = perspective_plane_packet(screen, plane_uvs) {
                        for (index, value) in planes.into_iter().enumerate() {
                            packet[64 + index / 4][index % 4] = value;
                        }
                        packet[71][0] = 1.;
                    }
                }
                if let (Some(surface), Some((points, normals, camera_position))) =
                    (&authored, lighting_basis)
                {
                    for i in 0..3 {
                        for j in 0..3 {
                            packet[3 + i][j] = points[i][j] as f32;
                        }
                        packet[6][i] = normals[0][i] as f32;
                        packet[13][i] = normals[1][i] as f32;
                        packet[14][i] = normals[2][i] as f32;
                        packet[7][i] = camera_position[i] as f32;
                        packet[8][i] = surface.color[i] as f32;
                        packet[10][i] = scene_light.color[i] as f32;
                        packet[11][i] = scene_light.direction[i] as f32;
                    }
                    packet[20][1] = if surface.model == crate::lighting::Model::MetallicRoughness {
                        1.
                    } else {
                        0.
                    };
                    packet[20][2] = surface.metallic as f32;
                    packet[20][3] = surface.ior as f32;
                    packet[9] = [
                        surface.roughness as f32,
                        surface.specular as f32,
                        if crate::lighting::emission_mask(surface){-(surface.emission as f32)}else{surface.emission as f32},
                        1.,
                    ];
                    packet[69][..3].copy_from_slice(&surface.emission_color.map(|v| v as f32));
                    packet[69][3] = surface.transmission as f32;
                    packet[10][3] = scene_light.intensity as f32;
                    packet[11][3] = scene_light.ambient as f32;
                    if let Some(fill) = &scene_light.fill {
                        packet[21][..3].copy_from_slice(&fill.color.map(|v| v as f32));
                        packet[22][..3].copy_from_slice(&fill.direction.map(|v| v as f32));
                        packet[21][3] = fill.intensity as f32;
                    }
                }
                // Keep material emission available even for geometry that does
                // not enter the full lighting-basis branch (legacy solid planes
                // still use the authored surface in the CPU reference).
                if let Some(surface) = &authored {
                    packet[9][2] = if crate::lighting::emission_mask(surface){-(surface.emission as f32)}else{surface.emission as f32};
                    packet[69][..3].copy_from_slice(&surface.emission_color.map(|v| v as f32));
                    packet[69][3] = surface.transmission as f32;
                }
                if gpu_displacement {
                    let center = camera_point(camera_position);
                    let mut basis = [[0.; 3]; 3];
                    for axis in 0..3 {
                        let mut point = camera_position;
                        point[axis] += 1.;
                        let transformed = camera_point(point);
                        for row in 0..3 {
                            basis[row][axis] = transformed[row] - center[row];
                        }
                    }
                    for row in 0..3 {
                        packet[64 + row][..3].copy_from_slice(&basis[row].map(|v| v as f32));
                    }
                    packet[67] = [
                        source_width as f32,
                        source_height as f32,
                        focal as f32,
                        projection[2] as f32,
                    ];
                    packet[68] = [
                        (projection[0] - projection_offset[0]) as f32,
                        (projection[1] - projection_offset[1]) as f32,
                        gpu_displacement_amount as f32,
                        1.,
                    ];
                }
                if gpu_camera_id>0.{
                    packet[7]=[0.;4]; // GPU writes camera position and screen records.
                    packet[71][3]=gpu_camera_id;
                }
                // Actual post-displacement faces from the existing native
                // geometry loop. Planes/holdouts/catchers are not mesh wires.
                let wire_edges=if wire_geometry{(wire_width<<3)|original_edge_mask(weights)}else{0};
                if triplanar&&bump[0]!=0.{
                    // No emitted light in qualified Bump scope. Actual
                    // normalized welded/tapered heights at clipped corners.
                    packet[69][..3].copy_from_slice(&tri_bump_realized);
                }
                if !triplanar&&bump[0]!=0.&&residual!=[0.;2]{
                    // Opaque residual Bump excludes emission and optics;
                    // keep actual SSS atlas dimensions untouched.
                    packet[69][..3].copy_from_slice(&[residual[0],residual[1],1.]);
                    packet[63][3]= -2.; // distinct native UV residual sentinel, no optical atlas
                }
                triangles.push(crate::gpu_scene::Triangle {
                    packet,wire_edges,
                    bounds: [minx, miny, maxx, maxy],
                });
                continue;
            }
            for y in miny..maxy {
                for x in minx..maxx {
                    for (sample, offset) in offsets.iter().enumerate() {
                        let p = [x as f64 + offset[0], y as f64 + offset[1]];
                        let a = edge(screen[1], screen[2], p) / area;
                        let b = edge(screen[2], screen[0], p) / area;
                        let cc = 1. - a - b;
                        // Include shared triangle edges despite barycentric roundoff.
                        if a >= -1e-7 && b >= -1e-7 && cc >= -1e-7 {
                            let z = a * screen[0][2] + b * screen[1][2] + cc * screen[2][2];
                            if holdout {
                                let i=(y*width+x)*samples+sample;
                                if z>depth[i] && render::coverage(layer,evaluate::local(p,position,&transform)){
                                    depth[i]=z;
                                    front[i]=[0.;4];
                                }
                                continue;
                            }
                            if catcher {
                                let i = (y * width + x) * samples + sample;
                                if z > catcher_samples[i].0 {
                                    let point: [f64; 3] = std::array::from_fn(|axis| {
                                        (a * points[0][axis] * screen[0][2]
                                            + b * points[1][axis] * screen[1][2]
                                            + cc * points[2][axis] * screen[2][2])
                                            / z
                                    });
                                    let obscured = lights
                                        .iter().enumerate()
                                        .filter(|(slot,light)| {
                                            crate::light_linking::includes(receiver_mask,*slot)&&light.source.shadows && light.source.intensity > 0.
                                        }).map(|(_,l)|l)
                                        .map(|light| {
                                            light.beam(point) * (1. - crate::scene_lights::visibility_with_transparent(
                                                light,
                                                point,
                                                &occluders,
                                                &transparent_occluders,
                                            ))
                                        })
                                        .fold(0., f64::max);
                                    catcher_samples[i] = (z, obscured as f32 * alpha);
                                }
                                continue;
                            }
                            let prepared_source_texel = texture.as_ref().map(|image| {
                                let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
                                let coords = clip_attributes(face.map(|index|uv[index]),weights);
                                let u = (a * coords[0][0] * screen[0][2]
                                    + b * coords[1][0] * screen[1][2]
                                    + cc * coords[2][0] * screen[2][2])
                                    / z;
                                let v = (a * coords[0][1] * screen[0][2]
                                    + b * coords[1][1] * screen[1][2]
                                    + cc * coords[2][1] * screen[2][2])
                                    / z;
                                crate::effects::pixel(
                                    &image.pixels,
                                    image.width as usize,
                                    image.height as usize,
                                    u * image.width as f64 - 0.5,
                                    v * image.height as f64 - 0.5,
                                )
                            });
                            let rgba = if let Some(texel) =
                                prepared_source_texel.filter(|_| !prepared_lit_surface)
                            {
                                texel
                            } else if let (
                                Some(surface),
                                Some((points, normals, camera_position)),
                            ) = (&authored, lighting_basis)
                            {
                                let to_camera = std::array::from_fn(|i| {
                                    camera_position[i]
                                        - (a * points[0][i] * screen[0][2]
                                            + b * points[1][i] * screen[1][2]
                                            + cc * points[2][i] * screen[2][2])
                                            / z
                                });
                                let normal = std::array::from_fn(|i| {
                                    (a * normals[0][i] * screen[0][2]
                                        + b * normals[1][i] * screen[1][2]
                                        + cc * normals[2][i] * screen[2][2])
                                        / z
                                });
                                let edge1: [f64;3]=std::array::from_fn(|i|points[1][i]-points[0][i]);
                                let edge2: [f64;3]=std::array::from_fn(|i|points[2][i]-points[0][i]);
                                let mut geometric_normal=[
                                    edge1[1]*edge2[2]-edge1[2]*edge2[1],
                                    edge1[2]*edge2[0]-edge1[0]*edge2[2],
                                    edge1[0]*edge2[1]-edge1[1]*edge2[0]
                                ];
                                if geometric_normal.iter().zip(to_camera).map(|(a,b)|a*b).sum::<f64>()<0. {
                                    geometric_normal=geometric_normal.map(|v|-v);
                                }
                                let object_sample=surface.object_field.zip(field_corners).map(|(field,corners)|{
                                    let p=std::array::from_fn(|i|((a*corners[0][i] as f64*screen[0][2]+b*corners[1][i] as f64*screen[1][2]+cc*corners[2][i] as f64*screen[2][2])/z) as f32);
                                    (field,corners,field.sample(p))
                                });
                                let normal=object_sample.map_or(normal,|(field,corners,sample)|{
                                    let n=if normal.iter().zip(to_camera).map(|(a,b)|a*b).sum::<f64>()<0.{normal.map(|v|-v)}else{normal};
                                    field.perturb(n,points,corners,sample)
                                });
                                let normal = normal_texture.as_ref().filter(|_|!triplanar).map_or(normal, |texture| {
                                    let uv = uv_corners(texture).unwrap();
                                    let coords=std::array::from_fn(|i| {
                                            (a * uv[0][i] * screen[0][2]
                                                + b * uv[1][i] * screen[1][2]
                                                + cc * uv[2][i] * screen[2][2])/z
                                    });
                                    if !texture.mapping.covered(coords) {return normal;}
                                    let value=texture.sample_lod(coords,texture.lod(screen,uv,[a,b,cc]));
                                    if value[3]<=1e-8{return normal;}
                                    crate::normal_map::apply(
                                        normal,
                                        tangent_basis,
                                        [value[0], value[1], value[2]],
                                        1.,
                                        false,
                                    )
                                });
                                let normal=if let (Some(texture),Some(basis))=(data_texture.as_ref(),tangent_basis){
                                    if !triplanar&&bump[0]!=0.{
                                        let uv=uv_corners(texture).ok_or_else(||crate::error("UNSUPPORTED_BUMP",&layer.id,"Missing UV for Shader Bump"))?;
                                        let coords=std::array::from_fn(|i|((a*uv[0][i]*screen[0][2]+b*uv[1][i]*screen[1][2]+cc*uv[2][i]*screen[2][2])/z));
                                        crate::surface_bump::sample_texture_residual(normal,geometric_normal,basis,coords,texture,texture.lod(screen,uv,[a,b,cc]),bump,residual)
                                    }else{normal}
                                }else{normal};
                                let tri_sample=tri_corners.map(|corners|{
                                    let p=std::array::from_fn(|i|((a*corners[0][i] as f64*screen[0][2]+b*corners[1][i] as f64*screen[1][2]+cc*corners[2][i] as f64*screen[2][2])/z) as f32);
                                    let ns=corners.map(|p|crate::triplanar::unpack_normal(p[3]));
                                    let n=crate::triplanar::normalized(std::array::from_fn(|i|((a*ns[0][i] as f64*screen[0][2]+b*ns[1][i] as f64*screen[1][2]+cc*ns[2][i] as f64*screen[2][2])/z) as f32));
                                    (p,n)
                                });
                                let normal=match (tri_sample,tri_normal_basis,normal_texture.as_ref()){
                                    (Some((p,n)),Some(basis),Some(texture))=>crate::triplanar::perturb(texture,p,n,normal,basis),
                                    _=>normal,
                                };
                                let normal=if triplanar&&bump[0]!=0.{
                                    if let (Some(corners),Some(texture))=(tri_corners,data_texture.as_ref()){
                                        crate::surface_bump::sample_triplanar(normal,geometric_normal,points,corners,[a*screen[0][2]/z,b*screen[1][2]/z,cc*screen[2][2]/z],texture,bump,tri_bump_realized)
                                    }else{normal}
                                }else{normal};
                                let texel = prepared_source_texel.unwrap_or_else(|| {
                                    base_texture.as_ref().map_or([1.; 4], |texture| {
                                        if let Some((p,n))=tri_sample{
                                            let mut sample=crate::triplanar::sample(texture,p,n,false);sample[3]=1.;return sample;
                                        }
                                        let uv = uv_corners(texture).unwrap();
                                        let lod = texture.lod(screen, uv, [a, b, cc]);
                                        texture.sample_lod(
                                            std::array::from_fn(|i| {
                                                (a * uv[0][i] * screen[0][2]
                                                    + b * uv[1][i] * screen[1][2]
                                                    + cc * uv[2][i] * screen[2][2])
                                                    / z
                                            }),
                                            lod,
                                        )
                                    })
                                });
                                let maps = data_texture.as_ref().and_then(|texture| {
                                    if let Some((p,n))=tri_sample{return Some(crate::triplanar::sample(texture,p,n,true));}
                                    let uv=uv_corners(texture).unwrap();
                                    let coords=std::array::from_fn(|i| (a*uv[0][i]*screen[0][2]+b*uv[1][i]*screen[1][2]+cc*uv[2][i]*screen[2][2])/z);
                                    texture.mapping.covered(coords).then(||texture.sample_numeric_lod(coords,texture.lod(screen,uv,[a,b,cc])))
                                });
                                let cavity_strength=surface.maps.cavity_strength;
                                let mapped = maps.map(|v| crate::lighting::Surface {
                                    roughness: v[0] as f64,
                                    metallic: v[1] as f64,
                                    model: surface.model,
                                    ior: surface.ior,
                                    color: surface.color,
                                    specular: surface.specular,
                                    emission: surface.emission,
                                    transmission: surface.transmission,
                                    emission_color: surface.emission_color,
                                    ..Default::default()
                                });
                                let surface = mapped.as_ref().unwrap_or(surface);
                                let field_mapped=object_sample.map(|(field,_,sample)|{
                                    let mut next=surface.clone();next.roughness=field.roughness(surface.roughness,sample);
                                    next.color=surface.color.map(|v|v*field.multiplier(sample));next
                                });
                                let surface=field_mapped.as_ref().unwrap_or(surface);
                                let point = std::array::from_fn(|i| camera_position[i]-to_camera[i]);
                                let geometric_visibility = if passes.geometry_ao {
                                    crate::scene_lights::ambient_visibility(point,geometric_normal,passes.ao_radius as f64,passes.ao_samples,&occluders)
                                } else {1.};
                                let occlusion = crate::lighting::ambient_map_visibility(maps.map_or(1., |v| v[2] as f64),geometric_visibility,cavity_strength);
                                let sample_light = crate::lighting::Light {
                                    ambient: scene_light.ambient * occlusion,
                                    intensity: scene_light.intensity,
                                    color: scene_light.color,
                                    direction: scene_light.direction,
                                    fill: scene_light.fill.clone(),
                                    environment: None,
                                    controller: None,
                                };
                                let overlay=base_texture.as_ref().is_some_and(|t|t.mapping.has_transparent_border());
                                let color=std::array::from_fn(|i|surface.color[i]*if overlay {1.-texel[3] as f64+texel[i] as f64*texel[3] as f64}else{texel[i] as f64});
                                let alpha=if overlay{alpha}else{alpha*texel[3]};
                                let mut rgb = crate::lighting::shade_color(
                                    surface,
                                    &sample_light,
                                    normal,
                                    to_camera,
                                    color,
                                );
                                let point =
                                    std::array::from_fn(|i| camera_position[i] - to_camera[i]);
                                let direct = crate::scene_lights::contribution_with_transparent_mask(
                                    surface,point,normal,to_camera,color,&lights,&occluders,&transparent_occluders,receiver_mask,
                                );
                                let diffuse =
                                    crate::environment::evaluate(receiver_environment.as_ref().unwrap_or(&environment), normal, to_camera)
                                        .map(|v| v * occlusion);
                                let rough_specular=if passes.scene_reflections && surface.model==crate::lighting::Model::MetallicRoughness && surface.roughness>0.04 && surface.transmission==0. {
                                    crate::ray_scene::ggx_specular(surface,color,point,normal,to_camera,geometric_normal,passes.reflection_samples,
                                        &reflection_collection.geometry,&reflection_collection.textures,&scene_light,&lights,&environment,reflection.as_ref(),&occluders,&transparent_occluders)
                                }else{None};
                                let sharp=if surface.model==crate::lighting::Model::MetallicRoughness {surface.roughness<=0.04}else{surface.roughness<=0.15};
                                let reflected_scene=if passes.scene_reflections && sharp && surface.transmission==0. {
                                    crate::ray_scene::reflected_radiance(point,normal,to_camera,geometric_normal,
                                        &reflection_collection.geometry,&reflection_collection.textures,&scene_light,&lights,&environment,&occluders,&transparent_occluders)
                                } else {None};
                                let reflected = if rough_specular.is_some() {[0.;3]}else{reflected_scene.unwrap_or_else(||reflection.as_ref().map_or([0.; 3], |map| {
                                    map.evaluate(normal, to_camera, surface.roughness)
                                }))};
                                let indirect = crate::pbr::indirect(
                                    surface, color, normal, to_camera, diffuse, reflected,
                                );
                                for i in 0..3 {
                                    rgb[i] += direct[i]+rough_specular.map_or(0.,|v|v[i])
                                        + if surface.model
                                            == crate::lighting::Model::MetallicRoughness
                                        {
                                            indirect[i]
                                        } else {
                                            color[i] * diffuse[i] + surface.specular * reflected[i]
                                        };
                                }
                                // New material edits use a deterministic
                                // background-aware refraction sample. Legacy
                                // projects without the feature retain their
                                // environment-only transmission behavior.
                                if surface.transmission>0. && dielectric_id!=0 {
                                    let transmitted=crate::ray_scene::refracted_radiance(point,to_camera,normal,geometric_normal,surface.ior,dielectric_id,
                                        &reflection_collection.geometry,&reflection_collection.textures,&scene_light,&lights,&environment,reflection.as_ref(),&occluders,&transparent_occluders);
                                    for i in 0..3 {rgb[i]=rgb[i]*(1.-surface.transmission)+transmitted[i]*surface.transmission;}
                                } else if surface.transmission > 0. && passes.background_transmission {
                                    let screen = doc
                                        .required_features
                                        .iter()
                                        .any(|feature| feature == "screen-refraction.v1")
                                        .then(|| {
                                            screen_refraction(
                                                &background,
                                                width,
                                                height,
                                                x as f64 + offset[0],
                                                y as f64 + offset[1],
                                                normal,
                                                surface.ior,
                                            )
                                        })
                                        .flatten();
                                    #[cfg(test)]
                                    if CPU_TRANSMISSION_TRACE_TARGET.with(std::cell::Cell::get)
                                        == Some((x, y))
                                    {
                                        if let Some((sample_position, sampled_background)) =
                                            screen_refraction_sample_trace(
                                                &background,
                                                width,
                                                height,
                                                x as f64 + offset[0],
                                                y as f64 + offset[1],
                                                normal,
                                                surface.ior,
                                            )
                                        {
                                            CPU_TRANSMISSION_TRACE.with(|trace| {
                                                if let Some(trace) = trace.borrow_mut().as_mut() {
                                                    trace.push(CpuTransmissionSampleTrace {
                                                        layer_id: occurrence.to_owned(),
                                                        sample,
                                                        face_index,
                                                        depth: z,
                                                        screen_point: [
                                                            x as f64 + offset[0],
                                                            y as f64 + offset[1],
                                                        ],
                                                        normal,
                                                        ior: surface.ior,
                                                        sample_position,
                                                        sampled_background,
                                                        transmitted_rgb: screen,
                                                    });
                                                }
                                            });
                                        }
                                    }
                                    let has_screen = screen.is_some();
                                    let transmitted: [f64; 3] = screen.unwrap_or_else(|| {
                                        std::array::from_fn(|i| {
                                            color[i] * diffuse[i] + reflected[i] * 0.25
                                        })
                                    });
                                    let weight = if has_screen
                                        || environment.iter().flatten().any(|v| v.abs() > 1e-9)
                                        || has_reflection
                                    {
                                        surface.transmission
                                    } else {
                                        0.
                                    };
                                    for i in 0..3 {
                                        rgb[i] = rgb[i] * (1. - weight) + transmitted[i] * weight;
                                    }
                                }
                                let mut color = [rgb[0], rgb[1], rgb[2], 1.];
                                evaluate::effects_precision(
                                    &mut color,
                                    &layer.effects,
                                    crate::precision::hdr(doc),
                                );
                                [
                                    color[0] as f32 * alpha,
                                    color[1] as f32 * alpha,
                                    color[2] as f32 * alpha,
                                    alpha,
                                ]
                            } else {
                                rgba
                            };
                            let i = (y * width + x) * samples + sample;
                            if z > depth[i]
                                && rgba[3] > 0.
                                && (texture.is_some()
                                    || render::coverage(
                                        layer,
                                        evaluate::local(p, position, &transform),
                                    ))
                            {
                                depth[i] = z;
                                front[i] = rgba;
                            }
                        }
                    }
                }
            }
            }
        }
        if let Some(key)=template_key{
            let _save_profile=crate::profile_capture::scope("3D GPU static face template store");
            let count=triangles.len()-template_start;
            let stored=gpu_face_templates_store(occurrence,key,&template_uvs,local_candidate.as_ref().map(|v|&v.0),&mut triangles,template_start);
            if let Some(token)=stored{
                static_face_ranges.push(crate::gpu_scene::StaticFaceRange{start:template_start,count,token});
            }
            // Local output slots are intentionally empty until the indexed
            // producer writes them. A dense source can exceed the existing
            // 96MiB CPU template retention budget. It is still a valid
            // dynamic raster range and MUST schedule the same producer,
            // rather than skipping it because the cache declined retention.
            if let Some((source,rows,cofactors))=&local_candidate{
                if let Some(p)=&packet_placement {
                    crate::gpu_local_raster::add_mograph_placement(&mut local_raster,source,p,template_start..template_start+count,&world_vertices)
                }else{local_raster.add(source,template_start..template_start+count,*rows,*cofactors)}
                    .map_err(crate::gpu_local_raster::unavailable)?;
                crate::profile_capture::count(if stored.is_some(){"3D local instance template faces built"}else{"3D local instance uncached visible faces"},count as u64);
            }
        }
        if native_rgb_faces>0 {crate::profile_capture::count("3D resident GPU shaded faces avoiding CPU shade",native_rgb_faces);}
        if skipped_raster>0 {
            crate::profile_capture::count("3D offscreen raster records skipped",skipped_raster);
        }
    }
    if collect.is_some() {
        return Ok(None);
    }
    crate::profile_capture::count("3D visible raster triangle records",triangles.len() as u64);
    crate::profile_capture::count("3D opaque shadow/AO faces",(occluders.len()+triangles.local_shadow.as_ref().map_or(0,|p|p.faces)) as u64);
    crate::profile_capture::count("3D transparent and image shadow faces",(transparent_occluders.len()+image_casters.len()) as u64);
    crate::profile_capture::count("3D reflection and refraction faces",reflection_collection.geometry.len() as u64);
    if accelerated {
        let cpu_background = if gpu_background.is_none()
            && layers.iter().any(|layer| {
                crate::scene_render_settings::surface(doc, &layer.id)
                    .is_some_and(|surface| surface.transmission > 0.)
            }) {
            background.as_slice()
        } else {
            &[]
        };
        if resident_output {
            if let Some(staged)=resident_atlas_identity.staging.as_mut(){
                staged.ensure_capacity(atlas_len)?;
                drop(resident_data_maps);drop(resident_merge_cache);drop(resident_optical_maps);
                let context=crate::gpu_context::shared().map_err(|e|crate::error("GPU_UNAVAILABLE","scene3d",&e))?;
                crate::mesh_texture::evict_idle_shader_map_cache_for_context(&context);
                crate::gpu_material_maps::evict_idle_closed_merge_cache_for_context(&context);
                crate::gpu_mesh_textures::evict_idle_pressure_decoded_cache(&context);
            }
            return crate::gpu_scene::raster_frame_reflection_plan_local(
                raster_width,
                raster_height,
                c.scene_samples,
                &triangles,
                atlas_len,
                &cpu_atlas_copies,
                &occluders,
                &transparent_occluders,
                &image_casters,
                &reflection_collection.geometry,
                cpu_background,
                time,
                crate::precision::depth(doc) as u8,
                crate::precision::hdr(doc),
                &atlas_copies,
                gpu_background,
                doc.required_features
                    .iter()
                    .any(|feature| feature == "screen-refraction.v1"),
                if crate::render::gpu_projected_this_preview() && !triangles.iter().any(|t|t.packet[71][3]>0.5) {
                    None
                }else{crate::render::ordered_gpu_bins_this_preview()},
                &project_cameras,
                &static_face_ranges,
                &local_raster,
                resident_atlas_identity.staging.as_ref(),
                region,
                cancelled,
            )
            .map(Some);
        } else {
            // This reference route never admits GPU static templates.
            // Refuse a logically inconsistent plan rather than silently
            // drop a cached block; the caller keeps the CPU reference fallback.
            let Some(_)=triangles.flat_slice() else{
                return composite_resolved(draws,doc,layers,time,pixels,nesting,false,None,None,None,false,None,cancelled);
            };
            match crate::gpu_scene::raster(
                raster_width,
                raster_height,
                c.scene_samples,
                &triangles,
                &atlas,
                &occluders,
                &transparent_occluders,
                &reflection_collection.geometry,
                cpu_background,
            ) {
                Ok(result) => front = result,
                Err(error) => {
                    crate::gpu_scene::record_error(&error);
                    return composite_resolved(draws,
                        doc, layers, time, pixels, nesting, false, None, None, None, false, None,
                        cancelled,
                    );
                }
            }
        }
    }
    for ((pixel, depth), (receiver_depth, alpha)) in
        front.iter_mut().zip(depth).zip(catcher_samples)
    {
        if receiver_depth > depth && alpha > 0. {
            for channel in pixel.iter_mut() {
                *channel *= 1. - alpha;
            }
            pixel[3] += alpha;
        }
    }
    let resolve_samples = if accelerated { 1 } else { samples };
    for (dst, group) in pixels.iter_mut().zip(front.chunks_exact(resolve_samples)) {
        let mut src = [0f32; 4];
        for sample in group {
            for i in 0..4 {
                src[i] += sample[i] / resolve_samples as f32;
            }
        }
        for i in 0..4 {
            dst[i] = src[i] + dst[i] * (1. - src[3]);
        }
    }
    Ok(None)
}

/// Preserve sampled pose while changing the static native XYZ pivot. Position
/// keys shift together without changing their timing/tangents; rotation and
/// scale animation remain authored. Motion-node and mixed modifier cases refuse.
pub fn set_anchor_preserving_pose(doc:&Document,id:&str,anchor:[f64;3],time:Time)->Result<Document>{
    let time=time.validated()?;
    let l=doc.composition().layers.iter().find(|l|l.id==id).ok_or_else(||crate::error("MISSING_OBJECT",id,"Layer missing"))?;
    let fail=||crate::error("UNSUPPORTED_PROPERTY",id,"Preserve-pose 3D pivot supports an ordinary spatial mesh or plain Null without modifiers, motion-node overrides, or mesh children");
    let mesh=l.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"));
    let null=l.kind=="null"&&crate::curve3d::get(doc,l).is_none()&&l.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|a.id==*id&&a.kind=="null"));
    if crate::rigging::owns(doc,id)||!l.scene_3d||!l.spatial_coordinates||!(mesh||null)||!l.modifiers.is_empty()||!l.animation_nodes.is_empty()||!l.expressions.is_empty()||crate::mograph_spatial_publication::member(doc,id)||mesh&&doc.composition().layers.iter().any(|c|crate::parenting3d::link(doc,&c.id).is_some_and(|v|v.parent.as_deref()==Some(id))){return Err(fail());}
    if anchor.iter().any(|v|!v.is_finite()||v.abs()>1e9){return Err(crate::error("INVALID_VALUE",id,"Anchor Point must be finite XYZ scene units"));}
    let current=evaluate::object_transform(l,time)?.ok_or_else(fail)?;
    let mut changed=current.clone();changed.anchor=anchor;
    let a=crate::parenting3d::local(&current);let b=crate::parenting3d::local(&changed);
    let mut delta=[a[3]-b[3],a[7]-b[7],a[11]-b[11]];if mesh{delta[1]= -delta[1];}
    let mut next=doc.clone();let target=next.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=target.object_transform.as_mut().ok_or_else(fail)?;
    tr.anchor=anchor;for i in 0..3{tr.position[i]+=delta[i];}
    for track in &mut target.tracks{if let Some((0,axis))=crate::document::object_property(&track.property){for key in &mut track.keys{let value=key.value.as_f64().ok_or_else(fail)?+delta[axis];crate::document::property_value(&track.property,&serde_json::json!(value))?;key.value=serde_json::json!(value);}}}
    next.validate()?;Ok(next)
}
pub fn toggle(doc: &Document, ids: &[String], enabled: bool) -> Result<Document> {
    let mut next = doc.clone();
    for layer in &mut next.composition_mut().layers {
        if !ids.contains(&layer.id) || layer.camera.is_some() {
            continue;
        }
        if enabled && !layer.spatial_coordinates {
            let mut object = layer.object_transform.clone().unwrap_or_default();
            object.position[0] += layer.position[0];
            object.position[1] += layer.position[1];
            object.rotation[2] += layer.transform.rotation;
            object.scale[0] *= layer.transform.scale[0];
            object.scale[1] *= layer.transform.scale[1];
            crate::channels::split(layer, "position")?;
            crate::channels::split(layer, "scale")?;
            for (source, target) in [
                ("positionX", "objectPositionX"),
                ("positionY", "objectPositionY"),
                ("scaleX", "objectScaleX"),
                ("scaleY", "objectScaleY"),
                ("rotation", "objectRotationZ"),
            ] {
                if !layer.tracks.iter().any(|t| t.property == target) {
                    if let Some(track) = layer.tracks.iter().find(|t| t.property == source) {
                        let mut track = track.clone();
                        track.property = target.into();
                        layer.tracks.push(track);
                    }
                }
            }
            layer.object_transform = Some(object);
            layer.spatial_coordinates = true;
            layer.spatial_anchor = layer.transform.anchor;
        }
        layer.scene_3d = enabled;
        // Retain the 3D values/animation when disabled so toggling back is lossless.
    }
    if next
        .composition()
        .layers
        .iter()
        .any(|l| l.scene_3d && !l.modifiers.is_empty())
    {
        crate::editor::feature(&mut next, "layer-modifiers-3d.v1");
        if enabled {
            next.composition_mut().scene_samples = 4;
            crate::editor::feature(&mut next, "scene-antialias.v1");
        }
    }
    crate::editor::feature(&mut next, "spatial-coordinates.v1");
    crate::editor::feature(&mut next, "separate-dimensions.v1");
    crate::editor::feature(&mut next, "animated-3d.v1");
    crate::editor::feature(&mut next, "scene-3d.v1");
    crate::editor::feature(&mut next, "object-transform-3d.v1");
    next.validate()?;
    Ok(next)
}
pub fn add_camera(doc: &Document) -> Result<(Document, String)> {
    if let Some(camera) = doc.composition().layers.iter().find(|l| l.camera.is_some()) {
        return Ok((doc.clone(), camera.id.clone()));
    }
    create_camera(doc)
}
/// Create an additional camera without reusing or overwriting existing animation.
pub fn create_camera(doc: &Document) -> Result<(Document, String)> {
    let mut next = doc.clone();
    let id = crate::editor::unique_layer_id(&next);
    let c = next.composition_mut();
    let focal = c.width.max(c.height) as f64 * 1.5;
    let implicit_position=crate::scene_render_settings::implicit_camera_position(c,f64::from(c.width),f64::from(c.height));
    c.layers.push(Layer {
        guide_layer: false,
        solo: false,
        scale_unlinked: false,
        modifiers: vec![],
        light: None,
        extrusion: None,
        material: None,
        expressions: Default::default(),
        animation_nodes: vec![],
        render_time: None,
        edge_feather: 0.0,
        spatial_coordinates: false,
        spatial_anchor: [0.; 2],
        motion_blur: false,
        camera: Some(crate::document::Camera {
            zoom: focal,
            depth_of_field:None,
            projection_offset: [0.; 2],
        }),
        matte: None,
        shape: None,
        path_style: None,
        masks: vec![],
        scene_3d: true,
        timing: None,
        object_transform: Some(crate::document::ObjectTransform {
            position: implicit_position,
            rotation: [0.; 3],
            scale: [1.; 3],
            ..Default::default()
        }),
        source: None,
        transform: Default::default(),
        effects: vec![],
        id: id.clone(),
        kind: "camera".into(),
        name: format!(
            "Camera {}",
            c.layers.iter().filter(|l| l.camera.is_some()).count() + 1
        ),
        size: [1., 1.],
        color_linear: [0.; 4],
        position: [0.; 2],
        opacity: 1.,
        visible: true,
        blend: "normal".into(),
        tracks: vec![],
    });
    c.layer_order.push(id.clone());
    if c.layers.iter().filter(|l| l.camera.is_some()).count() > 1 {
        crate::editor::feature(&mut next, "multiple-cameras.v1");
    }
    for feature in ["camera-layers.v1", "scene-3d.v1", "object-transform-3d.v1"] {
        crate::editor::feature(&mut next, feature);
    }
    next.validate()?;
    Ok((next, id))
}

pub type SelectionGeometry = (Vec<[f64; 3]>, Vec<[usize; 2]>, [f64; 3]);

/// World-space selection cage and pivot; independent of viewport projection.
pub fn selection_geometry(doc: &Document, layer: &Layer, time: Time) -> Result<SelectionGeometry> {
    if crate::mograph3d::generator(layer) {
        let batch=crate::mograph3d::plan(doc,&layer.id,time,crate::parenting3d::IDENTITY)?;
        if let Some(collection)=crate::mograph_collections::owner(doc,&layer.id,time)?{
            let mut all=Vec::new();let mut lines=Vec::new();
            for mut p in batch.placements{
                p.apply_collection(collection.transform)?;
                let (source,asset_override)=collection.geometry_choice(&p.identity,p.ordinal).unwrap_or((batch.source_layer,None));
                let src=crate::rigging::evaluated_transform(doc,source,time)?.unwrap_or_default();
                let (points,edges,_)=base_selection_geometry_with_item(doc,source,time,time,asset_override)?;
                let offset=all.len();
                all.extend(points.iter().map(|v|crate::parenting3d::point(p.world,crate::curve3d::sub(*v,src.position))));
                lines.extend(edges.iter().map(|e|[e[0]+offset,e[1]+offset]));
            }
            let pivot=crate::parenting3d::point(crate::curve3d::world(doc,layer,time)?,[0.;3]);
            return Ok((all,lines,pivot))
        }
        let asset_override=crate::mograph_geometry::override_item(doc,&layer.id);
        let source_layer=batch.source_layer;
        let (points,edges,_)=base_selection_geometry_with_item(doc,source_layer,time,time,asset_override)?;
        let src=crate::rigging::evaluated_transform(doc,source_layer,time)?.unwrap_or_default();
        let mut all=Vec::new();
        let mut lines=Vec::new();
        for p in batch.placements {
            let offset=all.len();
            if let Some(delay)=p.source_delay.filter(|v|*v>0.){
                let (layer,sample)=crate::mograph::source_sample_at_delay(source_layer,time,delay)?;
                let object=crate::rigging::evaluated_transform(doc,&layer,sample)?.unwrap_or_default();
                let (points,edges,_)=base_selection_geometry_with_item(doc,&layer,sample,time,asset_override)?;
                all.extend(points.iter().map(|v|crate::parenting3d::point(p.world,crate::curve3d::sub(*v,object.position))));
                lines.extend(edges.iter().map(|e|[e[0]+offset,e[1]+offset]));
            }else{
                all.extend(points.iter().map(|v|crate::parenting3d::point(p.world,crate::curve3d::sub(*v,src.position))));
                lines.extend(edges.iter().map(|e|[e[0]+offset,e[1]+offset]));
            }
        }
        let pivot=crate::parenting3d::point(crate::curve3d::world(doc,layer,time)?,[0.;3]);
        return Ok((all,lines,pivot));
    }
    let (mut points, edges, mut pivot) = base_selection_geometry(doc, layer, time)?;
    if layer.modifiers.is_empty()&&crate::parenting3d::link(doc,&layer.id).is_some(){
        let m=crate::parenting3d::correction_without_spatial(doc,layer,time)?;
        for p in &mut points{*p=crate::parenting3d::point(m,*p);}pivot=crate::parenting3d::point(m,pivot);
    }
    if crate::mograph_spatial_publication::member(doc,&layer.id){
        let m=crate::mograph_spatial_publication::correction(doc,&layer.id,time)?;
        for p in &mut points{*p=crate::parenting3d::point(m,*p);}
        pivot=crate::parenting3d::point(m,pivot);
    }
    if !layer.scene_3d || layer.modifiers.is_empty() {
        return Ok((points, edges, pivot));
    }
    let mut all = Vec::new();
    let mut lines = Vec::new();
    for (matrix, _) in crate::modifiers::instances3(layer, time, pivot)? {
        let offset = all.len();
        all.extend(points.iter().map(|p| crate::modifiers::point3(matrix, *p)));
        lines.extend(edges.iter().map(|e| [e[0] + offset, e[1] + offset]));
    }
    Ok((all, lines, pivot))
}
pub(crate) fn base_selection_geometry(
    doc: &Document,
    layer: &Layer,
    time: Time,
) -> Result<SelectionGeometry> {
    base_selection_geometry_at(doc,layer,time,time)
}
fn base_selection_geometry_at(
    doc:&Document,layer:&Layer,time:Time,geometry_time:Time,
)->Result<SelectionGeometry>{
    base_selection_geometry_with_item(doc,layer,time,geometry_time,None)
}
pub(crate) fn base_selection_geometry_with_item(
    doc:&Document,layer:&Layer,time:Time,geometry_time:Time,asset_override:Option<&str>,
)->Result<SelectionGeometry>{
    let pose=if layer.light.is_some(){crate::light_graph::world_pose(doc,layer,time)?}else{crate::rigging::evaluated_transform(doc,layer,time)?};
    if layer.light.is_some()&&pose.is_none(){return Ok((vec![],vec![],[0.;3]));}
    let object=pose.unwrap_or_default();
    if layer.light.is_some() {
        let mut points = Vec::new();
        for axis in 0..3 {
            for sign in [-1., 1.] {
                let mut p = object.position;
                p[axis] += sign * 18.;
                points.push(p);
            }
        }
        return Ok((points, vec![[0, 1], [2, 3], [4, 5]], object.position));
    }
    if layer.camera.is_some() || layer.kind == "null" {
        let pivot=if layer.kind=="null"&&layer.scene_3d {std::array::from_fn(|i|object.position[i]+object.anchor[i])}else{object.position};
        return Ok((vec![], vec![], pivot));
    }
    let mesh = layer
        .source
        .as_ref()
        .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "mesh"));
    let (position, _) = evaluate::layer_values(layer, time)?;
    let tr = evaluate::transform(layer, time)?;
    let unit = layer.size[0].min(layer.size[1]) * 0.32;
    let source_scale = layer
        .source
        .as_ref()
        .and_then(|id| doc.assets.iter().find(|a| &a.id == id))
        .map_or([1.; 3], crate::primitives::source_scale);
    let base_map = |point: [f64; 3]| {
        let anchor = if layer.spatial_coordinates {
            layer.spatial_anchor
        } else {
            tr.anchor
        };
        let mut p = if mesh {
            point
        } else {
            [point[0] - anchor[0], point[1] - anchor[1], point[2]]
        };
        for (i, p) in p.iter_mut().enumerate() {
            *p = if mesh&&layer.spatial_coordinates&&object.anchor!=[0.;3]{(*p*source_scale[i]-object.anchor[i])*object.scale[i]}
                else{(*p - object.anchor[i]) * object.scale[i] * if mesh { source_scale[i] } else { 1. }};
        }
        for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
            let (s, c) = object.rotation[axis].to_radians().sin_cos();
            let x = p[a] * c - p[b] * s;
            p[b] = p[a] * s + p[b] * c;
            p[a] = x;
        }
        if layer.spatial_coordinates {
            return [
                object.position[0] + object.anchor[0] + p[0],
                object.position[1] + if mesh {-object.anchor[1]-p[1]}else{object.anchor[1]+p[1]},
                object.position[2] + object.anchor[2] + p[2],
            ];
        }
        let local = if mesh {
            [
                layer.size[0] * 0.5 + p[0] + object.anchor[0] + object.position[0] * unit,
                layer.size[1] * 0.5 - p[1] - object.anchor[1] - object.position[1] * unit,
            ]
        } else {
            [
                p[0] + anchor[0] + object.anchor[0] + object.position[0],
                p[1] + anchor[1] - object.anchor[1] + object.position[1],
            ]
        };
        let xy = evaluate::world(local, position, &tr);
        [
            xy[0],
            xy[1],
            if mesh {
                (p[2] + object.anchor[2] + object.position[2] * unit)
                    * (tr.scale[0] * tr.scale[1]).sqrt()
            } else {
                p[2] + object.anchor[2] + object.position[2]
            },
        ]
    };
    let matrix = crate::modifiers::render_matrix(doc, layer);
    let map = |p| crate::modifiers::point3(matrix, base_map(p));
    if mesh || layer.extrusion.is_some() {
        let procedural=asset_override.or(layer.source.as_deref()).and_then(|id|doc.assets.iter().find(|a|a.id==id)).and_then(crate::geometry::recipe);
        let points = if let Some(g)=procedural{
            let data=crate::geometry::evaluate(doc,g,geometry_time)?;
            let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
            for v in &data.mesh.0{for i in 0..3{
                let x=v[i] as f64-data.center.get(i).copied().unwrap_or(0.);
                lo[i]=lo[i].min(x); hi[i]=hi[i].max(x);
            }}
            [0,1,3,2,4,5,7,6].map(|bits|std::array::from_fn(|i|if bits&(1<<i)==0{lo[i]}else{hi[i]})).to_vec()
        }else if let Some(extrusion) = &layer.extrusion {
            let (size, _) = evaluate::material(doc, layer);
            vec![
                [0., 0., 0.],
                [size[0], 0., 0.],
                [size[0], size[1], 0.],
                [0., size[1], 0.],
                [0., 0., -extrusion.depth],
                [size[0], 0., -extrusion.depth],
                [size[0], size[1], -extrusion.depth],
                [0., size[1], -extrusion.depth],
            ]
        } else {
            vec![
                [-unit, -unit, -unit],
                [unit, -unit, -unit],
                [unit, unit, -unit],
                [-unit, unit, -unit],
                [-unit, -unit, unit],
                [unit, -unit, unit],
                [unit, unit, unit],
                [-unit, unit, unit],
            ]
        };
        Ok((
            points.into_iter().map(map).collect(),
            vec![
                [0, 1],
                [1, 2],
                [2, 3],
                [3, 0],
                [4, 5],
                [5, 6],
                [6, 7],
                [7, 4],
                [0, 4],
                [1, 5],
                [2, 6],
                [3, 7],
            ],
            if mesh&&layer.spatial_coordinates&&object.anchor!=[0.;3]{crate::modifiers::point3(matrix,[object.position[0]+object.anchor[0],object.position[1]-object.anchor[1],object.position[2]+object.anchor[2]])}
            else {map(if mesh {[0.;3]}else{[layer.spatial_anchor[0],layer.spatial_anchor[1],0.]})},
        ))
    } else {
        let (size, _) = evaluate::material(doc, layer);
        let anchor = if layer.spatial_coordinates {
            layer.spatial_anchor
        } else {
            tr.anchor
        };
        Ok((
            vec![
                [0., 0., 0.],
                [size[0], 0., 0.],
                [size[0], size[1], 0.],
                [0., size[1], 0.],
            ]
            .into_iter()
            .map(map)
            .collect(),
            vec![[0, 1], [1, 2], [2, 3], [3, 0]],
            map([anchor[0], anchor[1], 0.]),
        ))
    }
}

/// Immutable camera projection evaluated once for a selection paint pass.
/// The caller must evaluate a new projector for a different document/frame.
pub struct SelectionProjection {
    width:f64,height:f64,position:[f64;3],rotation:Option<[f64;3]>,focal:f64,projection_offset:[f64;2],
}
impl SelectionProjection {
    pub fn new(doc:&Document,time:Time)->Result<Self>{
    let c = doc.composition();
    let default = c.width.max(c.height) as f64 * 1.5;
    let camera = c
        .layers
        .iter()
        .find(|l| l.camera.is_some() && evaluate::layer_active(l, time));
    let object = camera
        .map(|l| crate::rigging::evaluated_transform(doc,l,time))
        .transpose()?
        .flatten();
    let position = object.as_ref().map_or(
        crate::scene_render_settings::implicit_camera_position(c,f64::from(c.width),f64::from(c.height)),
        |o| o.position,
    );
    let focal = camera
        .and_then(|l| l.camera.as_ref())
        .map_or(default, |c| c.zoom);
    let projection_offset = camera
        .and_then(|l| l.camera.as_ref())
        .map_or([0.; 2], |camera| camera.projection_offset);
    Ok(Self{width:c.width as f64,height:c.height as f64,position,rotation:object.map(|o|o.rotation),focal,projection_offset})
    }
    pub fn project(&self,mut p:[f64;3])->Option<[f64;2]>{
    for i in 0..3 {
        p[i] -= self.position[i];
    }
    if let Some(rotation) = self.rotation {
        for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate().rev() {
            let (s, c) = (-rotation[axis]).to_radians().sin_cos();
            let x = p[a] * c - p[b] * s;
            p[b] = p[a] * s + p[b] * c;
            p[a] = x;
        }
    }
    if p[2] > -1. {
        return None;
    }
    Some([
        self.width * 0.5 + self.projection_offset[0] + p[0] * self.focal / -p[2],
        self.height * 0.5 + self.projection_offset[1] + p[1] * self.focal / -p[2],
    ])
}
}
pub fn project_point(doc:&Document,p:[f64;3],time:Time)->Result<Option<[f64;2]>>{
    Ok(SelectionProjection::new(doc,time)?.project(p))
}

/// Activate by the established visibility convention. Trims/animation remain intact.
pub fn activate_camera(doc: &Document, id: Option<&str>) -> Result<Document> {
    if id.is_some_and(|id| {
        !doc.composition()
            .layers
            .iter()
            .any(|l| l.id == id && l.camera.is_some())
    }) {
        return Err(crate::error(
            "MISSING_CAMERA",
            "layer",
            "Camera must belong to the active composition",
        ));
    }
    let mut next = doc.clone();
    for layer in &mut next.composition_mut().layers {
        if layer.camera.is_some() || (layer.kind == "null" && !crate::mograph3d::generator(layer)) {
            layer.visible = id == Some(layer.id.as_str());
        }
    }
    next.validate()?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::{
        cpu_scene_reference_override_active, force_cpu_scene_reference, perspective_plane_packet,
        screen_refraction,
    };

    #[test]
    #[ignore="requires native GPU and exact AF_FLOOR_ORBIT_FIXTURE Review18 acceptance project"]
    fn native_near_clipped_floor_world_point_stays_on_plane_without_self_hits(){
        use crate::document::Time;
        // Use the exact artist fixture, with the furniture/backdrop disabled
        // in a temporary document copy. No source or project writes. Thus a
        // single opaque reflective plane, light and camera remain: the floor
        // must never see itself in shadow or upward rough reflection rays.
        let path=std::env::var_os("AF_FLOOR_ORBIT_FIXTURE").expect("exact frozen comp01 fixture");
        let mut doc=crate::storage::open(std::path::Path::new(&path)).unwrap();
        let comp=doc.compositions.iter().find(|c|c.name=="01 Orbit and Profiler").unwrap().id.clone();
        doc.active_composition=Some(comp);
        for l in &mut doc.composition_mut().layers{
            if l.name!="Simple native floor plane" && l.camera.is_none() && l.light.is_none(){l.visible=false;}
        }
        let floor=doc.composition().layers.iter().find(|l|l.name=="Simple native floor plane").unwrap();
        assert_eq!(floor.size,[2400.,2400.]);
        assert_eq!(floor.object_transform.as_ref().unwrap().position,[480.,390.,0.]);
        doc.validate().unwrap();
        for (divisor,frame,x,y) in [(1,18,918,225),(1,23,107,271),(1,23,950,496),(4,18,7,59),(4,23,31,69),(4,23,239,124)]{
            let mut preview=doc.clone();
            if divisor==4{
                crate::render::request_adaptive_native_viewport(&mut preview);
                preview.composition_mut().render_engine.preview.reflection_samples=4;
            }
            let time=Time::new(frame,24).unwrap();
            crate::gpu_scene::purge();
            crate::gpu_scene::set_scene_trace_pixel(x,y);
            let _trace_frame=crate::render::at_time_gpu_preview_cancelable(&preview,time,divisor,&||false).unwrap().readback_image().unwrap();
            let trace=crate::gpu_scene::take_scene_trace().expect("actual native floor shader trace");
            assert!(trace[97]>0,"sample must cover real floor geometry: frame {frame}, divisor {divisor}, ({x},{y})");
            let actual_y=f32::from_bits(trace[9]);
            assert!((actual_y-390.).abs()<0.002,"sample has drifted off the plane: frame {frame}, divisor {divisor}, ({x},{y}): {actual_y}");
            crate::gpu_scene::purge();
            let all=crate::render::at_time_gpu_preview_cancelable(&preview,time,divisor,&||false).unwrap().readback_image().unwrap();
            let warm=crate::render::at_time_gpu_preview_cancelable(&preview,time,divisor,&||false).unwrap().readback_image().unwrap();
            assert_eq!(warm.pixels,all.pixels,"warm geometry state cannot alter fixed frame");
            for (shadows,reflections) in [(false,true),(true,false),(false,false)]{
                let mut toggles=preview.clone();
                toggles.composition_mut().render_engine.preview.direct_shadows=shadows;
                toggles.composition_mut().render_engine.preview.scene_reflections=reflections;
                let off=crate::render::at_time_gpu_preview_cancelable(&toggles,time,divisor,&||false).unwrap().readback_image().unwrap();
                // There is no other geometry to occlude/reflect, and this
                // exact fixture has no environment image. Allow only tiny
                // color arithmetic error, never a self-hit or alpha change.
                let mut max=0f32;
                for (a,b) in all.pixels.iter().zip(&off.pixels){
                    assert_eq!(a[3].to_bits(),b[3].to_bits());
                    for i in 0..3{max=max.max((a[i]-b[i]).abs());}
                }
                assert!(max<0.001,"unexpected isolated floor pass effect: {frame}/{divisor} shadows={shadows} reflections={reflections} max={max}");
            }
        }
    }

    #[test]
    #[ignore="native GPU; AF_LAYOUT_DENSE_FIXTURE exact furniture project"]
    fn native_layout_viewport_gray_geometry_skips_material_atlas_and_rays_export_exact(){
        use crate::document::Time;
        use crate::scene_render_settings::request_layout_viewport;
        let path=std::env::var_os("AF_LAYOUT_DENSE_FIXTURE").expect("frozen furniture acceptance");
        let mut doc=crate::storage::open(std::path::Path::new(&path)).unwrap();
        if let Some(c)=doc.compositions.iter().find(|c|c.name=="01 Orbit and Profiler"){doc.active_composition=Some(c.id.clone());}
        doc.validate().unwrap();
        let before=doc.serialize().unwrap();
        for divisor in [4,1]{
            let mut shaded=doc.clone();
            if divisor==4{crate::render::request_adaptive_native_viewport(&mut shaded);}
            let mut layout=shaded.clone();request_layout_viewport(&mut layout);
            for frame in [0,18,23]{
                let time=Time::new(frame,24).unwrap();
                let render=|d:&crate::document::Document|crate::render::at_time_gpu_preview_cancelable(d,time,divisor,&||false).unwrap().readback_image().unwrap();
                let original=render(&shaded);
                let capture=crate::profile_capture::begin();
                let gray=render(&layout);
                let report=capture.finish_report();
                let count=|label:&str|report.counters.iter().find(|c|c.label==label).map_or(0,|c|c.sum);
                assert!(count("3D Layout neutral geometry layers")>=4);
                assert_eq!(count("3D reflection and refraction faces"),0);
                assert_eq!(count("3D opaque shadow/AO faces"),0);
                assert_eq!(count("3D planned atlas bytes"),0,"dense mesh base textures and environment must not be loaded");
                assert_eq!(count("3D mesh source faces / visible"),57300,"actual dense geometry retained before viewport clipping");
                assert!(original.pixels.iter().zip(&gray.pixels).filter(|(a,b)|a!=b).count()>100);
                assert!(gray.pixels.iter().all(|p|p.iter().all(|v|v.is_finite())));
                assert!(gray.pixels.iter().zip(&original.pixels).all(|(a,b)|a[3]==b[3]),"opaque dense furniture backdrop keeps alpha");
                // The original backdrop is identical at the top-left where
                // no floor or furniture covers it. The visible changed
                // geometry itself must be achromatic, not a tinted reveal.
                assert_eq!(gray.pixels[0],original.pixels[0]);
                let geometry_pixels=gray.pixels.iter().zip(&original.pixels).filter(|(a,b)|a!=b).map(|(a,_)|a);
                assert!(geometry_pixels.filter(|p|(p[0]-p[1]).abs()<1e-5&&(p[1]-p[2]).abs()<1e-5).count()>100);
                assert_eq!(gray.pixels,render(&layout).pixels,"parked/warm unchanged");
                assert_eq!(original.pixels,render(&shaded).pixels,"switching back restores exact shaded preview");
            }
        }
        let time=Time::new(23,24).unwrap();
        let mut unexportable_marker=doc.clone();request_layout_viewport(&mut unexportable_marker);
        let final_render=|d:&crate::document::Document|crate::render::at_time_gpu_cancelable(d,time,&||false).unwrap().readback_image().unwrap();
        assert_eq!(final_render(&doc).pixels,final_render(&unexportable_marker).pixels,"final ignores viewport marker");
        assert_eq!(doc.serialize().unwrap(),before);
    }

    #[test]
    fn gpu_face_template_appends_once_preserving_order_and_bits() {
        use super::{gpu_face_templates_append,gpu_face_templates_store,GPU_FACE_TEMPLATES};
        GPU_FACE_TEMPLATES.with(|s|s.borrow_mut().clear());
        let mut a=crate::gpu_scene::Triangle{wire_edges:0,packet:[[0.;4];72],bounds:[0,1,2,3]};
        a.packet[11][1]=-0.;
        let mut b=a.clone();b.packet[3][1]=42.;
        let mut first=crate::gpu_scene::RasterPlan::default();
        first.push(a.clone());first.push(b.clone());
        let token=gpu_face_templates_store("mesh",vec![1],&[],None,&mut first,0).unwrap();
        let mut out=crate::gpu_scene::RasterPlan::default();out.push(b.clone());
        let r=gpu_face_templates_append("mesh",&[1],&[],None,&mut out).unwrap().unwrap();
        assert_eq!((r.start,r.count,r.token),(1,2,token));
        let original:Vec<_>=first.iter().collect();let parts:Vec<_>=out.iter().collect();
        assert!(std::ptr::eq(original[0],parts[1]) && std::ptr::eq(original[1],parts[2]),"same immutable 72-vec4 record allocation, not copied");
        assert_eq!(parts[1].packet[11][1].to_bits(),(-0.0f32).to_bits());
        assert_eq!(parts[2].packet[3][1],42.);
        assert_eq!(parts[1].bounds,a.bounds);
        assert!(gpu_face_templates_append("mesh",&[2],&[],None,&mut out).unwrap().is_none());
        assert_eq!(out.len(),3);
    }

    #[test]
    fn indexed_world_vertices_reuse_exact_source_and_transform_only() {
        use super::{WORLD_VERTICES,cached_world_vertices,invalidate_world_geometry_cache};
        WORLD_VERTICES.with(|s|s.borrow_mut().clear());
        let source=std::sync::Arc::new(((0..257).map(|i|[i as f32,2.,3.]).collect(),Vec::new()));
        let capture=crate::profile_capture::begin();
        let first=cached_world_vertices(&source,vec![1],|v|[v[0] as f64+10.,v[1] as f64,v[2] as f64]);
        let same=cached_world_vertices(&source,vec![1],|_|panic!("exact world hit must not transform again"));
        assert_eq!(first,same);
        let moved=cached_world_vertices(&source,vec![2],|v|[v[0] as f64+20.,v[1] as f64,v[2] as f64]);
        assert_ne!(moved,first);
        let other=std::sync::Arc::new((*source).clone());
        let actual=cached_world_vertices(&other,vec![1],|v|[v[0] as f64+30.,v[1] as f64,v[2] as f64]);
        assert_ne!(actual,first,"source identity matters");
        invalidate_world_geometry_cache();
        let after=cached_world_vertices(&source,vec![1],|v|[v[0] as f64+10.,v[1] as f64,v[2] as f64]);
        assert_eq!(after,first);
        let report=capture.finish_report();
        assert!(report.counters.iter().any(|c|c.label=="3D world indexed vertex cache hit"&&c.sum==1));
        assert!(report.counters.iter().any(|c|c.label=="3D world indexed vertex cache miss"&&c.sum==4));
    }

    #[test]
    fn camera_near_clip_preserves_affine_attributes_and_winding() {
        use super::{clip_attributes,clip_face_near,FACE_IDENTITY};
        let original=[[0.,0.,0.],[4.,0.,0.],[0.,4.,4.]];
        let uv=[[0.,0.],[1.,0.],[0.,1.]];
        let (tris,count)=clip_face_near(original,2.);
        assert_eq!(count,2);
        let mut area=0.;
        for weights in tris.into_iter().take(count) {
            let points=clip_attributes(original,weights);
            let tex=clip_attributes(uv,weights);
            for i in 0..3 {
                assert!(points[i][2]<=2.+1e-12);
                assert_eq!(points[i][0],tex[i][0]*4.);
                assert_eq!(points[i][1],tex[i][1]*4.);
            }
            let a=(points[1][0]-points[0][0])*(points[2][1]-points[0][1])-(points[1][1]-points[0][1])*(points[2][0]-points[0][0]);
            assert!(a>0.);area+=a*0.5;
        }
        assert_eq!(area,6.);
        assert_eq!(clip_face_near(original,4.).0[0],FACE_IDENTITY);
        assert_eq!(clip_face_near(original,-1.).1,0);
        let one=[[0.,0.,0.],[4.,0.,4.],[0.,4.,4.]];
        assert_eq!(clip_face_near(one,2.).1,1);
    }

    #[test]
    fn forced_cpu_scene_reference_scope_nests_and_restores() {
        assert!(!cpu_scene_reference_override_active());
        {
            let _outer = force_cpu_scene_reference();
            assert!(cpu_scene_reference_override_active());
            {
                let _inner = force_cpu_scene_reference();
                assert!(cpu_scene_reference_override_active());
            }
            assert!(cpu_scene_reference_override_active());
        }
        assert!(!cpu_scene_reference_override_active());
        let panic_result = std::panic::catch_unwind(|| {
            let _scope = force_cpu_scene_reference();
            panic!("verify CPU reference scope restores during unwinding");
        });
        assert!(panic_result.is_err());
        assert!(!cpu_scene_reference_override_active());
    }

    fn eval_packed_plane(packet: &[f32; 20], plane: usize, x: f64, y: f64) -> f64 {
        let start = 2 + plane * 6;
        let dx = x - f64::from(packet[0]);
        let dy = y - f64::from(packet[1]);
        f64::from(packet[start])
            + f64::from(packet[start + 1])
            + (f64::from(packet[start + 2]) + f64::from(packet[start + 3])) * dx
            + (f64::from(packet[start + 4]) + f64::from(packet[start + 5])) * dy
    }

    #[test]
    fn perspective_planes_pack_large_coordinates_and_refuse_degenerate_triangles() {
        let screen = [
            [8191.25, 17.5, 0.00125],
            [8192.0, 18.0, 0.0025],
            [8191.5, 19.0, 0.00375],
        ];
        let uvs = [[0.125, 0.25], [0.875, 0.125], [0.5, 0.9375]];
        let packed = perspective_plane_packet(screen, uvs).unwrap();
        for (i, point) in screen.iter().enumerate() {
            let expected = [point[2], uvs[i][0] * point[2], uvs[i][1] * point[2]];
            for (plane, value) in expected.into_iter().enumerate() {
                assert!(
                    (eval_packed_plane(&packed, plane, point[0], point[1]) - value).abs() < 1e-9
                );
            }
        }

        let near_degenerate = [[0.0, 0.0, 1.0], [1.0, 0.0, 1.5], [1.0, 2e-9, 2.0]];
        assert!(perspective_plane_packet(near_degenerate, [[0.; 2]; 3]).is_some());
        let degenerate = [[0.0, 0.0, 1.0], [1.0, 0.0, 1.5], [1.0, 1e-10, 2.0]];
        assert!(perspective_plane_packet(degenerate, [[0.; 2]; 3]).is_none());
    }

    #[test]
    #[ignore = "requires native GPU; checks displaced shadow geometry uses compact resident height queries"]
    fn native_displaced_smooth_shadow_caster_uses_compact_gpu_height_queries() {
        use crate::{document::Time, editor, lighting, primitives, render, scene3d};
        use std::time::{SystemTime, UNIX_EPOCH};

        let mut doc = editor::blank();
        doc.composition_mut().width = 64;
        doc.composition_mut().height = 48;
        let (mut doc, layer_id) = primitives::add(&doc, "cube").unwrap();
        doc.composition_mut()
            .layers
            .retain(|layer| layer.id == layer_id);
        doc.composition_mut().layer_order = vec![layer_id.clone()];
        {
            let layer = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            layer.size = [34.0, 34.0];
            let transform = layer.object_transform.as_mut().unwrap();
            transform.position = [32.0, 24.0, 0.0];
            transform.rotation = [18.0, -24.0, 7.0];
        }
        let mesh_source_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let path = std::env::temp_dir().join(format!(
            "aetherflow-displaced-shadow-{}-{}.png",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        image::GrayImage::from_fn(16, 16, |x, y| {
            image::Luma([((x * 19 + y * 11 + (x * y) % 31) % 256) as u8])
        })
        .save(&path)
        .unwrap();
        let mut height_asset = doc
            .assets
            .iter()
            .find(|asset| asset.id == mesh_source_id)
            .unwrap()
            .clone();
        height_asset.id = "resident-displacement-height".into();
        height_asset.name = "Resident displacement height".into();
        height_asset.kind = "image".into();
        height_asset.primitive = None;
        height_asset.size = [16.0, 16.0];
        height_asset.path = Some(path.to_string_lossy().into_owned());
        doc.assets.push(height_asset);
        editor::feature(&mut doc, "media-sources.v1");

        let mut surface = lighting::surface(&doc, &layer_id).unwrap();
        surface.model = lighting::Model::MetallicRoughness;
        surface.enabled = true;
        surface.smooth = true;
        surface.color = [0.8, 0.35, 0.16];
        surface.maps.height = Some("resident-displacement-height".into());
        surface.maps.displacement = 18.0;
        lighting::set(&mut doc, &layer_id, surface, lighting::Light::default()).unwrap();
        let (mut doc, light_id) =
            crate::scene_lights::create(&doc, crate::scene_lights::Kind::Directional).unwrap();
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == light_id)
            .unwrap()
            .light
            .as_mut()
            .unwrap()
            .shadows = true;
        doc.validate().unwrap();

        let time = Time::new(0, 1).unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut cpu_occluders = Vec::new();
        let mut cpu_transparent = Vec::new();
        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        scene3d::composite_impl(
            &doc,
            &[layer],
            time,
            &mut [],
            0,
            false,
            Some(&mut cpu_occluders),
            Some(&mut cpu_transparent),
            None,
            false,
            None,
            &|| false,
        )
        .unwrap();
        assert!(
            !cpu_occluders.is_empty(),
            "CPU reference must collect displaced casters"
        );
        assert!(
            crate::mesh_texture::cpu_texture_pixel_work() > 0,
            "CPU reference fixture must actually sample its height pixels"
        );

        let mut gpu_occluders = Vec::new();
        let mut gpu_transparent = Vec::new();
        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        scene3d::composite_impl(
            &doc,
            &[layer],
            time,
            &mut [],
            0,
            false,
            Some(&mut gpu_occluders),
            Some(&mut gpu_transparent),
            None,
            true,
            None,
            &|| false,
        )
        .unwrap();
        assert_eq!(gpu_occluders.len(), cpu_occluders.len());
        assert!(
            gpu_occluders
                .iter()
                .zip(&cpu_occluders)
                .flat_map(|(gpu, cpu)| gpu.iter().flatten().zip(cpu.iter().flatten()))
                .all(|(gpu, cpu)| (gpu - cpu).abs() <= 2.0e-5),
            "compact resident samples must preserve the CPU displaced caster geometry"
        );
        let media_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(media_work.thumbnail_pixels, 0);
        assert_eq!(media_work.channel_conversion_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        let sampled_vertex_count = crate::gpu_material_maps::take_height_query_sample_count();
        assert!(sampled_vertex_count > 0);
        assert!(sampled_vertex_count <= 65_536 * 3);

        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("displaced smooth shadow scene remains resident");
        let actual = actual.readback_image().unwrap();
        let main_height_query_count = crate::gpu_material_maps::take_height_query_sample_count();
        assert!(main_height_query_count > 0);
        assert!(main_height_query_count <= 65_536 * 3);
        let media_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(media_work.thumbnail_pixels, 0);
        assert_eq!(media_work.channel_conversion_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        let layers = doc
            .composition()
            .layers
            .iter()
            .filter(|layer| layer.scene_3d && layer.light.is_none() && layer.camera.is_none())
            .collect::<Vec<_>>();
        // Compare the scene rasterizer before the outer composition and
        // precision boundary. This separates scene geometry/lighting from
        // layer assembly and output precision behavior.
        scene3d::begin_main_triangle_trace();
        let raw_gpu_scene = scene3d::render_gpu_frame(&doc, &layers, time, 0)
            .expect("resident scene stage remains available")
            .readback_image()
            .unwrap();
        let gpu_geometry = scene3d::take_main_triangle_trace();
        let mut raw_cpu_scene = render::Image {
            role: Default::default(),
            width: 64,
            height: 48,
            time,
            pixels: vec![[0.0; 4]; 64 * 48],
        };
        scene3d::begin_main_triangle_trace();
        scene3d::composite_cpu(&doc, &layers, time, &mut raw_cpu_scene.pixels, 0).unwrap();
        let cpu_geometry = scene3d::take_main_triangle_trace();
        assert_eq!(gpu_geometry.len(), cpu_geometry.len());
        let mut geometry_delta = [0.0f64; 7];
        let mut max_screen_triangle = (0usize, 0.0f64);
        let mut max_height_delta = (0usize, 0usize, 0.0f32);
        for (triangle_index, (gpu, cpu)) in gpu_geometry.iter().zip(&cpu_geometry).enumerate() {
            assert_eq!(gpu.layer_id, cpu.layer_id);
            for index in 0..3 {
                for axis in 0..3 {
                    geometry_delta[0] = geometry_delta[0]
                        .max((gpu.world[index][axis] - cpu.world[index][axis]).abs());
                    geometry_delta[1] = geometry_delta[1]
                        .max((gpu.camera[index][axis] - cpu.camera[index][axis]).abs());
                    geometry_delta[2] = geometry_delta[2]
                        .max((gpu.screen[index][axis] - cpu.screen[index][axis]).abs());
                    let screen_delta = (gpu.screen[index][axis] - cpu.screen[index][axis]).abs();
                    if screen_delta > max_screen_triangle.1 {
                        max_screen_triangle = (triangle_index, screen_delta);
                    }
                    geometry_delta[3] = geometry_delta[3]
                        .max((gpu.normals[index][axis] - cpu.normals[index][axis]).abs());
                }
                if let (Some(gpu_samples), Some(cpu_samples)) =
                    (gpu.height_samples, cpu.height_samples)
                {
                    let delta = (gpu_samples[index] - cpu_samples[index]).abs();
                    if delta > max_height_delta.2 {
                        max_height_delta = (triangle_index, index, delta);
                    }
                }
            }
            for channel in 0..4 {
                geometry_delta[4] =
                    geometry_delta[4].max((gpu.rgba[channel] - cpu.rgba[channel]).abs() as f64);
            }
            for channel in 0..8 {
                geometry_delta[5] = geometry_delta[5]
                    .max((gpu.material[channel] - cpu.material[channel]).abs() as f64);
            }
            if let (Some(gpu_uvs), Some(cpu_uvs)) = (gpu.height_uvs, cpu.height_uvs) {
                for vertex in 0..3 {
                    for axis in 0..2 {
                        geometry_delta[6] = geometry_delta[6]
                            .max((gpu_uvs[vertex][axis] - cpu_uvs[vertex][axis]).abs());
                    }
                }
            }
        }
        eprintln!(
            "displaced main geometry triangle_count={} max_deltas world/camera/screen/normals/rgba/material/height_uv={geometry_delta:?}",
            gpu_geometry.len()
        );
        let (screen_triangle, screen_delta) = max_screen_triangle;
        eprintln!(
            "displaced geometry worst_screen triangle={screen_triangle} delta={screen_delta} gpu_uv={:?} cpu_uv={:?} gpu_height={:?} cpu_height={:?} gpu_world={:?} cpu_world={:?}",
            gpu_geometry[screen_triangle].height_uvs,
            cpu_geometry[screen_triangle].height_uvs,
            gpu_geometry[screen_triangle].height_samples,
            cpu_geometry[screen_triangle].height_samples,
            gpu_geometry[screen_triangle].world,
            cpu_geometry[screen_triangle].world,
        );
        eprintln!(
            "displaced geometry max_height_delta triangle={} vertex={} delta={} gpu={:?} cpu={:?}",
            max_height_delta.0,
            max_height_delta.1,
            max_height_delta.2,
            gpu_geometry[max_height_delta.0].height_samples,
            cpu_geometry[max_height_delta.0].height_samples,
        );
        let mut raw_scene_max_delta = 0.0f32;
        let mut raw_scene_location = (0usize, 0usize);
        for (index, (gpu, cpu)) in raw_gpu_scene
            .pixels
            .iter()
            .zip(&raw_cpu_scene.pixels)
            .enumerate()
        {
            for channel in 0..4 {
                let delta = (gpu[channel] - cpu[channel]).abs();
                if delta > raw_scene_max_delta {
                    raw_scene_max_delta = delta;
                    raw_scene_location = (index, channel);
                }
            }
        }
        eprintln!(
            "raw displaced scene GPU/CPU max_delta={raw_scene_max_delta} at {:?}, gpu={:?}, cpu={:?}",
            raw_scene_location,
            raw_gpu_scene.pixels[raw_scene_location.0],
            raw_cpu_scene.pixels[raw_scene_location.0],
        );
        let (probe_index, probe_channel) = raw_scene_location;
        let probe_x = probe_index % 64;
        let probe_y = probe_index / 64;
        if probe_y < 48 {
            eprintln!(
                "raw displaced scene neighborhood channel={probe_channel} around ({probe_x},{probe_y})"
            );
            for y in probe_y.saturating_sub(2)..=(probe_y + 2).min(47) {
                let row = (probe_x.saturating_sub(2)..=(probe_x + 2).min(63))
                    .map(|x| {
                        let index = y * 64 + x;
                        format!(
                            "{x}:G{:.4}/C{:.4}",
                            raw_gpu_scene.pixels[index][probe_channel],
                            raw_cpu_scene.pixels[index][probe_channel]
                        )
                    })
                    .collect::<Vec<_>>();
                eprintln!("y={y} {}", row.join(" "));
            }
            crate::gpu_scene::set_scene_trace_pixel(probe_x as u32, probe_y as u32);
            let _ = scene3d::render_gpu_frame(&doc, &layers, time, 0)
                .expect("test-only GPU sample capture dispatches")
                .readback_image()
                .unwrap();
            let trace = crate::gpu_scene::take_scene_trace().expect("GPU sample trace returned");
            assert!(
                trace[97] > 0,
                "trace must capture at least one committed winner"
            );
            // The selector compares legacy_z; trace[7] remains the plane z used for interpolation.
            assert_eq!(
                trace[139], trace[96],
                "captured record's legacy depth must be the final selector winner"
            );
            let f = |index: usize| f32::from_bits(trace[index]) as f64;
            let cpu_triangle = &cpu_geometry[trace[2] as usize];
            let data_texture = crate::mesh_texture::load_maps(
                &doc,
                doc.composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == cpu_triangle.layer_id)
                    .unwrap(),
                time,
            )
            .unwrap()
            .unwrap();
            let uv_corners = cpu_triangle.height_uvs.unwrap();
            let screen = cpu_triangle.screen;
            let sample_point = [probe_x as f64 + 0.5, probe_y as f64 + 0.5];
            let edge = |a: [f64; 3], b: [f64; 3], p: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            let a = edge(screen[1], screen[2], sample_point) / area;
            let b = edge(screen[2], screen[0], sample_point) / area;
            let c = 1.0 - a - b;
            let bary = [a, b, c];
            let cpu_area = area;
            let cpu_edge_numerators = [
                edge(screen[1], screen[2], sample_point),
                edge(screen[2], screen[0], sample_point),
            ];
            let cpu_z_terms = [a * screen[0][2], b * screen[1][2], c * screen[2][2]];
            let reciprocal_depth = (0..3).map(|i| bary[i] * screen[i][2]).sum::<f64>();
            let cpu_uv_terms: [[f64; 3]; 2] = std::array::from_fn(|axis| {
                std::array::from_fn(|i| bary[i] * uv_corners[i][axis] * screen[i][2])
            });
            let cpu_map_uv = std::array::from_fn(|axis| {
                (0..3)
                    .map(|i| bary[i] * uv_corners[i][axis] * screen[i][2])
                    .sum::<f64>()
                    / reciprocal_depth
            });
            let cpu_map_lod = data_texture.lod(screen, uv_corners, bary);
            let cpu_map_sample = data_texture.sample_numeric_lod(cpu_map_uv, cpu_map_lod);
            let gpu_world = [f(8), f(9), f(10)];
            let gpu_view = [f(11), f(12), f(13)];
            let gpu_normal = [f(14), f(15), f(16)];
            let gpu_color = [f(24), f(25), f(26)];
            let mut surface = crate::lighting::surface(&doc, &layer_id).unwrap();
            surface.color = gpu_color;
            surface.roughness = f(21);
            surface.metallic = f(35);
            let scene_light = crate::lighting::at_time(&doc, time).unwrap();
            let main_light = crate::lighting::shade_color(
                &surface,
                &scene_light,
                gpu_normal,
                gpu_view,
                gpu_color,
            );
            let resolved = crate::scene_lights::resolved(&doc, time).unwrap();
            let cpu_scene_direct = crate::scene_lights::contribution_with_transparent(
                &surface,
                gpu_world,
                gpu_normal,
                gpu_view,
                gpu_color,
                &resolved,
                &cpu_occluders,
                &cpu_transparent,
            );
            let barycentric = [f(4), f(5), f(6)];
            let direction = [f(17), f(18), f(19)];
            let base_rgb = [f(27), f(28), f(29)];
            let final_rgba = [f(30), f(31), f(32), f(33)];
            let scene_direction = [f(39), f(40), f(41)];
            let scene_transport = [f(43), f(44), f(45)];
            let scene_response = [f(46), f(47), f(48)];
            let maps_info = [f(52), f(53), f(54), f(55)];
            let maps_uv = [f(56), f(57)];
            let maps_sample = [f(58), f(59), f(60), f(61)];
            let gpu_map_lod = f(62);
            let irradiance = [f(63), f(64), f(65)];
            let rgb_before_environment = [f(66), f(67), f(68)];
            let sh_coefficients = (0..9)
                .map(|index| [f(69 + index * 3), f(70 + index * 3), f(71 + index * 3)])
                .collect::<Vec<_>>();
            let gpu_screen = [
                [f(98), f(99), f(100)],
                [f(101), f(102), f(103)],
                [f(104), f(105), f(106)],
            ];
            let gpu_bary = [f(112), f(113), f(114)];
            let gpu_z_terms = [f(115), f(116), f(117)];
            let gpu_uv_terms = [[f(124), f(125), f(126)], [f(127), f(128), f(129)]];
            let plane_depth = [f(131), f(132)];
            let plane_u = [f(133), f(134)];
            let plane_v = [f(135), f(136)];
            let plane_uv = [f(137), f(138)];
            eprintln!(
                "SCENE_PLANE_TRACE enabled={} depth_pair={plane_depth:?} u_pair={plane_u:?} v_pair={plane_v:?} plane_uv={plane_uv:?} legacy_z={} plane_z={} legacy_uv=[{},{}] cpu_uv={cpu_map_uv:?}",
                f(130),
                f(139),
                f(140),
                f(141),
                f(142)
            );
            eprintln!(
                "ACTUAL_GPU_SAMPLE triangle={} committed_winners={} sample={} barycentric={barycentric:?} reciprocal_depth={} world={gpu_world:?} normal={gpu_normal:?} view={gpu_view:?} direction={direction:?} ambient_after_map={} diffuse={} roughness={} exponent={} spec={} metallic={} ior={} occlusion={} maps_info={maps_info:?} maps_uv={maps_uv:?} maps_lod={gpu_map_lod} maps_sample={maps_sample:?} cpu_map_uv={cpu_map_uv:?} cpu_map_lod={cpu_map_lod} cpu_map_sample={cpu_map_sample:?} color={gpu_color:?} base_rgb={base_rgb:?} irradiance={irradiance:?} rgb_before_environment={rgb_before_environment:?} sh_coefficients={sh_coefficients:?} final_rgba={final_rgba:?} scene_light_index={} scene_direction={scene_direction:?} scene_diffuse={} scene_transport={scene_transport:?} scene_response={scene_response:?} attenuation={} radiance_intensity={} cpu_main={main_light:?} cpu_scene_direct={cpu_scene_direct:?} output_pixel={:?}",
                trace[2],
                trace[97],
                trace[3],
                f(7),
                f(51),
                f(20),
                f(21),
                f(22),
                f(23),
                f(34),
                f(36),
                f(37),
                trace[38],
                f(42),
                f(49),
                f(50),
                raw_gpu_scene.pixels[probe_index]
            );
            eprintln!(
                "PERSPECTIVE_INTERPOLATION CPU area={cpu_area:?} edges={cpu_edge_numerators:?} bary={bary:?} z_terms={cpu_z_terms:?} z_sum={reciprocal_depth:?} uv_terms={cpu_uv_terms:?} uv={cpu_map_uv:?} | GPU screen={gpu_screen:?} area={} edges=[{},{}] bary={gpu_bary:?} z_terms={gpu_z_terms:?} z_sum={} uv_terms={gpu_uv_terms:?} uv={maps_uv:?}",
                f(107),
                f(110),
                f(111),
                f(7)
            );
        }
        let mut expected = render::Image {
            role: Default::default(),
            width: 64,
            height: 48,
            time,
            pixels: vec![[0.0; 4]; 64 * 48],
        };
        scene3d::composite_cpu(&doc, &layers, time, &mut expected.pixels, 0).unwrap();
        crate::precision::image(&doc, &mut expected);
        assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
        let mut max_delta = 0.0f32;
        let mut max_location = (0usize, 0usize);
        let mut over_tolerance = 0usize;
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                let delta = (actual[channel] - expected[channel]).abs();
                if delta > max_delta {
                    max_delta = delta;
                    max_location = (index, channel);
                }
                over_tolerance += usize::from(delta > 0.012);
            }
        }
        let max_index = max_location.0;
        eprintln!(
            "displaced scene CPU-reference parity max_delta={max_delta} at {:?}, actual={:?}, expected={:?}, first_actual={:?}, first_expected={:?}, over_tolerance={over_tolerance}",
            max_location,
            actual.pixels[max_index],
            expected.pixels[max_index],
            actual.pixels[19],
            expected.pixels[19],
        );
        assert!(
            max_delta <= 0.012,
            "normalized full-scene GPU/CPU parity exceeds 0.012"
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "requires native GPU access; verifies UHD source mips against CPU scene oracle"]
    fn native_uhd_mipped_source_texture_fits_bounded_atlas_and_matches_cpu_scene() {
        use crate::document::Time;
        use crate::session::{Command, Session};
        use crate::{editor, lighting, mesh_texture, primitives, render, scene3d};
        use std::time::{SystemTime, UNIX_EPOCH};

        let source_width = 3840u32;
        let source_height = 2160u32;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "aetherflow-uhd-scene-{}-{nonce}.png",
            std::process::id()
        ));
        let image = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_fn(
            source_width,
            source_height,
            |x, y| {
                let value = if ((x / 32) + (y / 32)) % 2 == 0 {
                    [240, 48, 24, 255]
                } else {
                    [16, 96, 224, 255]
                };
                image::Rgba(value)
            },
        );
        image.save(&path).unwrap();

        let mut base = editor::blank();
        base.composition_mut().width = 64;
        base.composition_mut().height = 48;
        let (mut doc, layer_id) = primitives::add(&base, "cube").unwrap();
        doc.composition_mut()
            .layers
            .retain(|layer| layer.id == layer_id);
        doc.composition_mut().layer_order = vec![layer_id.clone()];
        {
            let layer = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            layer.size = [28.0, 28.0];
            let transform = layer.object_transform.as_mut().unwrap();
            transform.position = [32.0, 24.0, 0.0];
            transform.rotation = [0.0; 3];
        }
        let source_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let mesh = doc
            .assets
            .iter()
            .find(|asset| asset.id == source_id)
            .unwrap()
            .clone();
        let mut texture_asset = mesh;
        texture_asset.id = "uhd-scene-chart".into();
        texture_asset.name = "UHD scene chart".into();
        texture_asset.kind = "image".into();
        texture_asset.primitive = None;
        texture_asset.size = [source_width as f64, source_height as f64];
        texture_asset.path = Some(
            std::fs::canonicalize(&path)
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
        doc.assets.push(texture_asset);
        editor::feature(&mut doc, "media-sources.v1");
        let mut session = Session::new(doc).unwrap();
        session
            .apply(
                session.revision(),
                &[Command::Material {
                    layer: layer_id.clone(),
                    surface: lighting::Surface {
                        color: [1.; 3],
                        texture: Some("uhd-scene-chart".into()),
                        filter: mesh_texture::Filter::Trilinear,
                        model: lighting::Model::MetallicRoughness,
                        ..Default::default()
                    },
                    light: lighting::Light {
                        ambient: 0.15,
                        intensity: 0.8,
                        ..Default::default()
                    },
                }],
            )
            .unwrap();
        let doc = session.snapshot().document;
        doc.validate().unwrap();

        let time = Time::new(0, 1).unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        mesh_texture::reset_cpu_texture_pixel_work();
        crate::environment::reset_cpu_environment_sample_work();
        let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("UHD image mips should fit the bounded resident scene atlas");
        assert_eq!((actual.width(), actual.height()), (64, 48));
        assert_eq!(mesh_texture::cpu_texture_pixel_work(), 0);
        assert_eq!(crate::environment::cpu_environment_sample_work(), 0);
        let counters = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(counters.thumbnail_pixels, 0);
        assert_eq!(counters.channel_conversion_pixels, 0);
        let mut expected_mip_texels = 0usize;
        let (mut mip_width, mut mip_height) = (source_width, source_height);
        loop {
            expected_mip_texels += mip_width as usize * mip_height as usize;
            if mip_width == 1 && mip_height == 1 {
                break;
            }
            mip_width = (mip_width / 2).max(1);
            mip_height = (mip_height / 2).max(1);
        }
        let transfers = crate::gpu_scene::last_scene_atlas_transfer_bytes();
        assert!(
            transfers.1 >= expected_mip_texels * 16,
            "resident atlas copied {} GPU bytes, expected at least {} for {} mip texels",
            transfers.1,
            expected_mip_texels * 16,
            expected_mip_texels
        );
        assert!(
            transfers.0 <= 16,
            "only the neutral material map uses CPU atlas bytes"
        );

        let actual_image = actual.readback_image().unwrap();
        let layers: Vec<_> = doc
            .composition()
            .layers
            .iter()
            .filter(|layer| layer.scene_3d)
            .collect();
        let mut expected = vec![[0.; 4]; 64 * 48];
        scene3d::composite_cpu(&doc, &layers, time, &mut expected, 0).unwrap();
        assert!(actual_image.pixels.iter().any(|pixel| pixel[3] > 0.0));
        for (index, (actual, expected)) in actual_image.pixels.iter().zip(&expected).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.006,
                    "pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn direct_still_secondary_opacity_proof_refuses_transparent_content() {
        let temp=std::env::temp_dir().join(format!("afs-secondary-alpha-proof-{}",std::process::id()));
        std::fs::create_dir_all(&temp).unwrap();
        let complete=temp.join("opaque.png");let hole=temp.join("hole.png");
        image::RgbaImage::from_pixel(8,8,image::Rgba([150,20,210,255])).save(&complete).unwrap();
        image::RgbaImage::from_fn(8,8,|x,y|image::Rgba([150,20,210,if x==3&&y==2{0}else{255}])).save(&hole).unwrap();
        let a=crate::media::import(&complete,&temp,"opaque".into()).unwrap();
        let b=crate::media::import(&hole,&temp,"hole".into()).unwrap();
        assert!(crate::mesh_texture::opaque_direct_still_for_secondary(&a,&||false).unwrap());
        assert!(!crate::mesh_texture::opaque_direct_still_for_secondary(&b,&||false).unwrap());
        // Repeated proof is keyed by actual source bytes; this does not
        // silently promote any arbitrary alpha-bearing still to opaque.
        assert!(crate::mesh_texture::opaque_direct_still_for_secondary(&a,&||false).unwrap());
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore="native GPU actual converted still/solid and mesh through closed glass"]
    fn native_closed_glass_refracts_direct_opaque_image_solid_and_primitive_cube() {
        use crate::{document::Time,editor,session::Command,lighting::{self,Surface,Model}};
        let temp=std::env::temp_dir().join(format!("afs-secondary-planes-{}",std::process::id()));
        std::fs::create_dir_all(&temp).unwrap();
        // RGBA storage but every alpha sample opaque; not a fake matte.
        let red_path=temp.join("red.png");let cyan_path=temp.join("cyan.png");
        image::RgbaImage::from_pixel(128,96,image::Rgba([255,0,0,255])).save(&red_path).unwrap();
        image::RgbaImage::from_pixel(128,96,image::Rgba([0,255,255,255])).save(&cyan_path).unwrap();
        let mut doc=editor::blank();
        {let c=doc.composition_mut();c.width=160;c.height=120;c.layers.clear();c.layer_order.clear();}
        let source="secondary-still-source";
        doc.assets.push(crate::media::import(&red_path,&temp,source.into()).unwrap());
        editor::feature(&mut doc,"media-sources.v1");editor::feature(&mut doc,"project-items.v1");
        let (plane,Command::ReplaceDocument{document})=editor::centered_instance(&doc,source).unwrap()else{panic!()};doc=document;
        doc=crate::scene3d::toggle(&doc,std::slice::from_ref(&plane),true).unwrap();
        {
            let tr=doc.composition_mut().layers.iter_mut().find(|l|l.id==plane).unwrap().object_transform.as_mut().unwrap();
            tr.position=[80.,60.,-80.];tr.rotation=[0.;3];tr.scale=[3.,3.,1.];
        }
        let (mut doc,glass)=crate::primitives::add(&doc,"sphere").unwrap();
        {
            let tr=doc.composition_mut().layers.iter_mut().find(|l|l.id==glass).unwrap().object_transform.as_mut().unwrap();
            tr.position=[80.,60.,20.];tr.rotation=[0.;3];tr.scale=[0.17;3];
        }
        lighting::set(&mut doc,&glass,Surface{model:Model::MetallicRoughness,smooth:true,color:[1.;3],transmission:1.,ior:1.5,roughness:0.05,..Default::default()},Default::default()).unwrap();
        for mode in [true,false]{
            let s=&mut doc.composition_mut().render_engine;
            let p=if mode{&mut s.preview}else{&mut s.final_render};
            p.scene_refraction=true;p.background_transmission=false;p.scene_reflections=false;
            p.environment_reflections=false;p.environment_diffuse=false;
        }
        editor::feature(&mut doc,"render-engine-properties.v1");doc.validate().unwrap();
        let t=Time::new(0,1).unwrap();
        let gpu=|d:&crate::document::Document|crate::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
        let inside=|image:&crate::render::Image|{
            let mut sum=[0.;3];
            for y in 56..64{for x in 76..84{
                let p=image.pixels[(y*image.width+x)as usize];assert!((p[3]-1.).abs()<1e-5);
                for i in 0..3{sum[i]+=p[i]/64.;}
            }}
            sum
        };
        let assert_hit=|a:[f32;3],b:[f32;3]|{
            assert!(a[0]>a[1]+0.2 && b[1]>b[0]+0.2&&b[2]>b[0]+0.2,
                "actual secondary target colors through glass red={a:?}, cyan={b:?}");
        };
        let mut cyan=doc.clone();cyan.assets.iter_mut().find(|a|a.id==source).unwrap().path=Some(cyan_path.to_string_lossy().into());
        assert_hit(inside(&gpu(&doc)),inside(&gpu(&cyan)));
        // Explicit CPU renderer should also see the exact source. The
        // resident path uses its existing GPU source atlas (no readback).
        assert_hit(inside(&crate::render::at_time(&doc,t).unwrap()),inside(&crate::render::at_time(&cyan,t).unwrap()));
        // Without real scene tracing the same fully opaque sphere hides
        // the changed background; this excludes screen-space compositor alpha.
        let mut off_a=doc.clone();let mut off_b=cyan.clone();
        off_a.composition_mut().render_engine.final_render.scene_refraction=false;
        off_b.composition_mut().render_engine.final_render.scene_refraction=false;
        assert_eq!(inside(&gpu(&off_a)),inside(&gpu(&off_b)));

        // Replace the exact source with a genuine converted plain solid;
        // its unlit source color is returned to the ray, not environment black.
        let solid=|d:&crate::document::Document,color:[f64;4]|{
            let mut d=d.clone();let item=d.assets.iter_mut().find(|a|a.id==source).unwrap();
            item.kind="solid".into();item.path=None;item.color_linear=color;
            d.validate().unwrap();d
        };
        let red=solid(&doc,[1.,0.,0.,1.]);let blue=solid(&doc,[0.,1.,1.,1.]);
        assert_hit(inside(&gpu(&red)),inside(&gpu(&blue)));
        // Original mesh behavior is a separate control: a deliberately
        // small native cube behind (not intersecting) the glass must be hit.
        let mut no_plane=doc.clone();no_plane.composition_mut().layers.iter_mut().find(|l|l.id==plane).unwrap().visible=false;
        let (mut cube_doc,cube)=crate::primitives::add(&no_plane,"cube").unwrap();
        {
            let tr=cube_doc.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap().object_transform.as_mut().unwrap();
            tr.position=[80.,60.,-65.];tr.rotation=[0.;3];tr.scale=[0.15;3];
        }
        let color_cube=|d:&crate::document::Document,color:[f64;3]|{
            let mut d=d.clone();lighting::set(&mut d,&cube,Surface{color,emission:1.,roughness:1.,specular:0.,..Default::default()},Default::default()).unwrap();d
        };
        assert_hit(inside(&gpu(&color_cube(&cube_doc,[1.,0.,0.]))),inside(&gpu(&color_cube(&cube_doc,[0.,1.,1.]))));
        // Verify Preview's actual pass and true reduced resolution, not
        // simply an export or an off-screen test shader.
        for (d,red) in [(&doc,true),(&cyan,false)]{
            let frame=crate::render::at_time_gpu_preview_cancelable(d,t,2,&||false).unwrap().readback_image().unwrap();
            let p=frame.pixels[(30*frame.width+40)as usize];
            assert!(if red{p[0]>p[1]+0.15}else{p[1]>p[0]+0.15});
        }
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore = "requires native GPU; checks resident unlit image-plane atlas sampling"]
    fn native_unlit_image_plane_uses_resident_source_and_applies_alpha_once() {
        let _runtime_guard = crate::plugin_api::external_runtime_test_guard();
        let mut doc = crate::editor::blank();
        doc.composition_mut().width = 64;
        doc.composition_mut().height = 48;
        let (mut doc, layer_id) = crate::primitives::add(&doc, "cube").unwrap();
        doc = crate::scene3d::add_camera(&doc).unwrap().0;
        let source_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let path = std::env::temp_dir().join(format!(
            "aetherflow-resident-plane-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let plugin_source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/external-builtin-blur");
        let plugin_root = path.with_extension("plugins");
        let plugin_dir = plugin_root.join("blur");
        let empty_plugin_root = plugin_root.join("empty");
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::create_dir(&empty_plugin_root).unwrap();
        std::fs::copy(
            plugin_source.join(crate::plugin_api::MANIFEST_FILE),
            plugin_dir.join(crate::plugin_api::MANIFEST_FILE),
        )
        .unwrap();
        std::fs::copy(
            plugin_source.join("blur.wgsl"),
            plugin_dir.join("blur.wgsl"),
        )
        .unwrap();
        crate::plugin_api::configure_external_effects(
            &plugin_root,
            std::collections::BTreeSet::from(["com.aetherflow.builtin.blur".into()]),
        )
        .unwrap();
        image::RgbaImage::from_fn(2, 2, |x, y| {
            if (x + y) % 2 == 0 {
                image::Rgba([200, 100, 40, 128])
            } else {
                image::Rgba([20, 240, 180, 128])
            }
        })
        .save(&path)
        .unwrap();
        let item = doc
            .assets
            .iter_mut()
            .find(|item| item.id == source_id)
            .unwrap();
        item.kind = "image".into();
        item.primitive = None;
        item.path = Some(path.to_string_lossy().into_owned());
        item.size = [2., 2.];
        crate::editor::feature(&mut doc, "media-sources.v1");
        crate::editor::feature(&mut doc, "shape-masks.v1");
        crate::editor::feature(&mut doc, "color-effects.v1");
        crate::editor::feature(&mut doc, "image-effects.v1");
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        layer.size = [40., 40.];
        layer.opacity = 0.5;
        layer.masks.push(crate::document::Mask {
            id: None,
            name: None,
            shape: crate::document::Shape {
                kind: "rectangle".into(),
                points: vec![[0., 0.], [40., 40.]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.9,
            feather: 0.,
            feather_y: None,
            expansion: 0.,
        });
        let mut source_blur = crate::effects::default_effect("blur");
        source_blur.amount = 1.;
        layer.effects.push(source_blur);
        let object = layer.object_transform.as_mut().unwrap();
        object.position = [32., 24., 0.];
        object.rotation = [0.; 3];
        object.scale = [1.; 3];
        let mut surface = crate::lighting::surface(&doc, &layer_id).unwrap();
        surface.enabled = false;
        crate::lighting::set(&mut doc, &layer_id, surface, Default::default()).unwrap();
        let (mut doc, parent_id) = crate::primitives::add(&doc, "cube").unwrap();
        let parent = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == parent_id)
            .unwrap();
        parent.kind = "null".into();
        parent.source = None;
        crate::editor::feature(&mut doc, "null-items.v1");
        doc = crate::parenting3d::assign(
            &doc,
            &layer_id,
            Some(&parent_id),
            crate::document::Time::new(0, 1).unwrap(),
        )
        .unwrap();
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == parent_id)
            .unwrap()
            .object_transform
            .as_mut()
            .unwrap()
            .position[0] += 3.0;
        let mut environment_item = doc
            .assets
            .iter()
            .find(|item| item.id == source_id)
            .unwrap()
            .clone();
        environment_item.id = "shadow-test-environment".into();
        doc.assets.push(environment_item);
        crate::editor::feature(&mut doc, "environment-lighting.v1");
        let mut light_settings = crate::lighting::light(&doc);
        light_settings.environment = Some(crate::environment::Environment {
            source: "shadow-test-environment".into(),
            intensity: 1.,
            rotation: 0.,
            reflections: 0.,
        });
        let plane_surface = crate::lighting::surface(&doc, &layer_id).unwrap();
        crate::lighting::set(&mut doc, &layer_id, plane_surface, light_settings).unwrap();
        let (mut doc, shadow_light_id) =
            crate::scene_lights::create(&doc, crate::scene_lights::Kind::Directional).unwrap();
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == shadow_light_id)
            .unwrap()
            .light
            .as_mut()
            .unwrap()
            .shadows = true;
        doc.validate().unwrap();
        assert!(crate::gpu_scene::eligible(
            &doc,
            &[doc
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .unwrap()]
        ));

        let time = crate::document::Time::new(0, 1).unwrap();
        let plane_layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut collected_opaque = Vec::new();
        let mut collected_transparent = Vec::new();
        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        crate::environment::reset_cpu_environment_sample_work();
        super::composite_impl(
            &doc,
            &[plane_layer],
            time,
            &mut [],
            0,
            false,
            Some(&mut collected_opaque),
            Some(&mut collected_transparent),
            None,
            false,
            None,
            &|| false,
        )
        .unwrap();
        let collector_media_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(collector_media_work.thumbnail_pixels, 0);
        assert_eq!(collector_media_work.channel_conversion_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        assert_eq!(crate::environment::cpu_environment_sample_work(), 0);

        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        crate::environment::reset_cpu_environment_sample_work();
        let rendered = crate::render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("simple 3D image plane should use the resident scene path");
        let resident_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(resident_work.thumbnail_pixels, 0);
        assert_eq!(resident_work.channel_conversion_pixels, 0);
        assert_eq!(resident_work.high_depth_transfer_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        assert_eq!(crate::environment::cpu_environment_sample_work(), 0);
        assert!(crate::gpu_scene::last_scene_triangle_count() >= 2);
        assert!(crate::gpu_scene::last_scene_atlas_transfer_bytes().1 > 0);

        let actual = rendered.readback_image().unwrap();
        let mut plane_only = vec![[0.; 4]; 64 * 48];
        let plane_layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        crate::scene3d::composite_cpu(&doc, &[plane_layer], time, &mut plane_only, 0).unwrap();
        let mut no_blur_doc = doc.clone();
        no_blur_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects
            .clear();
        let no_blur_layer = no_blur_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut no_blur_plane = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(&no_blur_doc, &[no_blur_layer], time, &mut no_blur_plane, 0)
            .unwrap();
        let blur_delta = plane_only
            .iter()
            .zip(&no_blur_plane)
            .flat_map(|(with_blur, without_blur)| {
                with_blur
                    .iter()
                    .zip(without_blur)
                    .map(|(with_blur, without_blur)| (with_blur - without_blur).abs())
            })
            .fold(0.0f32, f32::max);
        assert!(
            blur_delta > 0.01,
            "CPU blur fixture is a no-op: {blur_delta}"
        );
        // Build an independent full-frame oracle from the CPU-only 2D
        // background plus the selected CPU-only 3D plane contribution.
        let mut background_doc = doc.clone();
        background_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .visible = false;
        let background = crate::render::at_time(&background_doc, time).unwrap();
        let expected: Vec<[f32; 4]> = plane_only
            .iter()
            .zip(&background.pixels)
            .map(|(plane, background)| {
                let keep = 1. - plane[3];
                [
                    plane[0] + background[0] * keep,
                    plane[1] + background[1] * keep,
                    plane[2] + background[2] * keep,
                    plane[3] + background[3] * keep,
                ]
            })
            .collect();
        let plane_gpu = crate::scene3d::render_gpu_frame_depth(&doc, &[plane_layer], time, 0)
            .expect("selected image plane should render with the same camera and parent context")
            .readback_image()
            .unwrap();
        let mut unprocessed_doc = doc.clone();
        let unprocessed_layer = unprocessed_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        unprocessed_layer.masks.clear();
        unprocessed_layer.effects.clear();
        let unprocessed_layer = unprocessed_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut unprocessed_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(
            &unprocessed_doc,
            &[unprocessed_layer],
            time,
            &mut unprocessed_cpu,
            0,
        )
        .unwrap();
        let unprocessed_peak = unprocessed_cpu
            .iter()
            .map(|pixel| pixel[3])
            .fold(0.0f32, f32::max);
        assert!(
            unprocessed_peak > 0.20 && unprocessed_peak < 0.30,
            "raw source alpha × layer opacity should be near 0.25, got {unprocessed_peak}"
        );
        let unprocessed_gpu =
            crate::scene3d::render_gpu_frame_depth(&unprocessed_doc, &[unprocessed_layer], time, 0)
                .unwrap()
                .readback_image()
                .unwrap();
        for (index, (gpu, cpu)) in unprocessed_gpu
            .pixels
            .iter()
            .zip(&unprocessed_cpu)
            .enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.006,
                    "unprocessed selected plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        let peak = plane_only
            .iter()
            .enumerate()
            .max_by(|(_, left), (_, right)| left[3].total_cmp(&right[3]))
            .unwrap();
        assert!(
            peak.1[3] > 0.01,
            "processed image plane should retain nonzero coverage: {} at pixel {}",
            peak.1[3],
            peak.0
        );
        for (index, (gpu, cpu)) in plane_gpu.pixels.iter().zip(&plane_only).enumerate() {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.006,
                    "selected plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.006,
                    "pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }

        // An enabled Surface record remains ignored for this source plane,
        // matching the established CPU source-texture branch.
        let mut surface_doc = doc.clone();
        let mut attached_surface = crate::lighting::surface(&surface_doc, &layer_id).unwrap();
        attached_surface.enabled = true;
        attached_surface.color = [0.72, 0.41, 0.18];
        attached_surface.roughness = 0.37;
        crate::lighting::set(
            &mut surface_doc,
            &layer_id,
            attached_surface,
            Default::default(),
        )
        .unwrap();
        surface_doc.validate().unwrap();
        let surface_plane = surface_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert!(crate::gpu_scene::eligible(&surface_doc, &[surface_plane]));
        let mut lit_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(&surface_doc, &[surface_plane], time, &mut lit_cpu, 0)
            .unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        let surface_gpu =
            crate::scene3d::render_gpu_frame_depth(&surface_doc, &[surface_plane], time, 0)
                .expect("image plane with attached Surface should use the resident GPU scene")
                .readback_image()
                .unwrap();
        let surface_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(surface_work.thumbnail_pixels, 0);
        assert_eq!(surface_work.channel_conversion_pixels, 0);
        assert_eq!(surface_work.high_depth_transfer_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        let mut surface_coverage = 0usize;
        let mut surface_peak = 0.0f32;
        let mut surface_delta = 0.0f32;
        for (index, (gpu, cpu)) in surface_gpu.pixels.iter().zip(&lit_cpu).enumerate() {
            if cpu[3] > 0.01 {
                surface_coverage += 1;
                surface_peak = surface_peak.max(cpu[3]);
            }
            for channel in 0..4 {
                surface_delta = surface_delta.max((gpu[channel] - cpu[channel]).abs());
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.012,
                    "selected image plane with Surface pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        assert!(
            surface_coverage > 0,
            "image plane fixture must cover pixels"
        );
        assert!(
            (surface_peak - peak.1[3]).abs() < 0.006,
            "attached Surface changed the unlit image-plane alpha: {surface_peak} vs {}",
            peak.1[3]
        );
        assert!(surface_delta < 0.012);

        let video = doc
            .assets
            .iter_mut()
            .find(|item| item.id == source_id)
            .unwrap();
        video.kind = "video".into();
        video.duration = Some(0.5);
        let out_point = doc.composition().duration;
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        layer.timing = Some(crate::document::LayerTiming {
            start: crate::document::Time::new(-1, 1).unwrap(),
            in_point: crate::document::Time::new(0, 1).unwrap(),
            out_point,
        });
        crate::editor::feature(&mut doc, "layer-timing.v1");
        doc.validate().unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        let exhausted = crate::render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("expired video source time should omit the plane");
        let exhausted_actual = exhausted.readback_image().unwrap();
        let mut no_video_doc = doc.clone();
        no_video_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .visible = false;
        let no_video_reference = crate::render::at_time(&no_video_doc, time).unwrap();
        for (index, (actual, expected)) in exhausted_actual
            .pixels
            .iter()
            .zip(&no_video_reference.pixels)
            .enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.006,
                    "expired video pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters().channel_conversion_pixels,
            0
        );

        let assert_full_composition =
            |label: &str,
             source_doc: &crate::document::Document,
             source_time: crate::document::Time| {
                // Build two distinct scene groups over a transparent canvas. The ordinary
                // hidden separator flushes the first 3D group; the renderer then source-overs
                // the second group using its existing group-compositing contract.
                let mut composition_doc = source_doc.clone();
                let source_layer = composition_doc
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == layer_id)
                    .expect("known selected source plane")
                    .clone();
                let source_layer_id = source_layer.id.clone();
                let source_opacity = source_layer.opacity * 0.5;
                let mut overlap = source_layer.clone();
                overlap.id = crate::editor::unique_layer_id(&composition_doc);
                overlap.name = format!("{label} alpha-over witness");
                overlap.opacity = source_opacity;
                overlap.matte = None;
                overlap.object_transform.as_mut().unwrap().position[0] += 4.0;
                let overlap_id = overlap.id.clone();
                {
                    let composition = composition_doc.composition_mut();
                    let source = composition
                        .layers
                        .iter_mut()
                        .find(|layer| layer.id == source_layer_id)
                        .unwrap();
                    source.opacity = source_opacity;
                    // Remove the inherited opaque demo background and any other 2D layers from
                    // this test canvas. Keep camera/light layers and the selected scene plane.
                    for layer in &mut composition.layers {
                        if layer.id != source_layer_id
                            && layer.camera.is_none()
                            && layer.light.is_none()
                        {
                            layer.visible = false;
                        }
                    }
                    composition.layers.push(overlap);
                    composition.layer_order.push(overlap_id.clone());
                }
                // A hidden ordinary layer still ends the preceding 3D group before the ordinary
                // visibility check, so it acts as a deterministic group separator without
                // contributing pixels. Reuse the fixture's ordinary layer fields to keep schema
                // construction valid, with a fresh identity and no content dependencies.
                let mut separator = composition_doc
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| {
                        !layer.scene_3d && layer.camera.is_none() && layer.light.is_none()
                    })
                    .expect("fixture ordinary layer for group separator")
                    .clone();
                separator.id = crate::editor::unique_layer_id(&composition_doc);
                separator.name = format!("{label} hidden 3D-group separator");
                separator.visible = false;
                separator.opacity = 0.0;
                separator.source = None;
                separator.effects.clear();
                separator.matte = None;
                separator.masks.clear();
                separator.tracks.clear();
                separator.shape = None;
                separator.path_style = None;
                separator.scene_3d = false;
                let separator_id = separator.id.clone();
                {
                    let composition = composition_doc.composition_mut();
                    composition.layers.push(separator);
                    let source_position = composition
                        .layer_order
                        .iter()
                        .position(|id| id == &source_layer_id)
                        .expect("source plane order");
                    composition
                        .layer_order
                        .insert(source_position + 1, separator_id.clone());
                }
                composition_doc.validate().unwrap();

                // Use the unchanged CPU oracle on each plane separately and together. The
                // witness must show actual source-over composition, not just partial alpha on
                // one plane. Reset pixel counters after all references and before GPU rendering.
                crate::scene3d::reset_cpu_scene_reference_override_calls();
                let cpu_scene_reference = crate::scene3d::force_cpu_scene_reference();
                let mut source_only = composition_doc.clone();
                source_only
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == overlap_id)
                    .unwrap()
                    .visible = false;
                let source_pixels = crate::render::at_time(&source_only, source_time).unwrap();
                let mut overlap_only = composition_doc.clone();
                overlap_only
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == source_layer_id)
                    .unwrap()
                    .visible = false;
                let overlap_pixels = crate::render::at_time(&overlap_only, source_time).unwrap();
                let expected = crate::render::at_time(&composition_doc, source_time).unwrap();
                let alpha_over_witness = source_pixels
                    .pixels
                    .iter()
                    .zip(&overlap_pixels.pixels)
                    .zip(&expected.pixels)
                    .position(|((source, overlap), composed)| {
                        let source_over_alpha = overlap[3] + source[3] * (1.0 - overlap[3]);
                        source[3] > 0.0
                            && overlap[3] > 0.0
                            && composed[3] > source[3].max(overlap[3]) + 1.0e-6
                            && (composed[3] - source_over_alpha).abs() <= 1.0e-6
                    });
                let witness_index = alpha_over_witness
                    .expect("separated scene groups over transparent canvas must source-over");

                // Control the other supported behavior explicitly: two coplanar surfaces in
                // one scene group are z-selected (first wins on equal depth), not source-overed.
                let mut same_group_doc = composition_doc.clone();
                {
                    let composition = same_group_doc.composition_mut();
                    let mut order = Vec::with_capacity(composition.layers.len());
                    order.extend(
                        composition
                            .layers
                            .iter()
                            .filter(|layer| layer.camera.is_some())
                            .map(|layer| layer.id.clone()),
                    );
                    order.extend(
                        composition
                            .layers
                            .iter()
                            .filter(|layer| {
                                !layer.scene_3d
                                    && layer.camera.is_none()
                                    && layer.light.is_none()
                                    && layer.id != separator_id
                            })
                            .map(|layer| layer.id.clone()),
                    );
                    order.extend(
                        composition
                            .layers
                            .iter()
                            .filter(|layer| layer.light.is_some() && layer.camera.is_none())
                            .map(|layer| layer.id.clone()),
                    );
                    order.push(source_layer_id.clone());
                    order.push(overlap_id.clone());
                    order.push(separator_id.clone());
                    order.extend(
                        composition
                            .layers
                            .iter()
                            .filter(|layer| {
                                layer.scene_3d
                                    && layer.camera.is_none()
                                    && layer.light.is_none()
                                    && layer.id != source_layer_id
                                    && layer.id != overlap_id
                            })
                            .map(|layer| layer.id.clone()),
                    );
                    composition.layer_order = order;
                }
                same_group_doc.validate().unwrap();
                let same_group_pixels =
                    crate::render::at_time(&same_group_doc, source_time).unwrap();
                for channel in 0..4 {
                    assert_eq!(
                        same_group_pixels.pixels[witness_index][channel],
                        source_pixels.pixels[witness_index][channel],
                        "{label} equal-depth same-group control must retain the first plane"
                    );
                }
                assert!(
                    crate::scene3d::cpu_scene_reference_override_calls() > 0,
                    "{label} CPU at_time references must exercise the forced CPU scene rasterizer"
                );
                drop(cpu_scene_reference);
                crate::render::reset_cpu_pixel_path_counters();
                let actual =
                    crate::render::at_time_gpu_cancelable(&composition_doc, source_time, &|| false)
                        .expect("full composition must remain on the resident GPU route")
                        .readback_image()
                        .unwrap();
                assert_eq!(
                    (actual.width, actual.height, actual.time),
                    (64, 48, source_time)
                );
                assert_eq!(
                    crate::render::cpu_pixel_path_counters(),
                    crate::render::CpuPixelPathCounters::default(),
                    "{label} full composition must not use a CPU pixel path"
                );

                // Diagnose the exact source-over fixture before the unchanged strict
                // full-composition assertion. The isolated renders use the same production
                // GPU route and documents as the CPU component references above.
                let gpu_source =
                    crate::render::at_time_gpu_cancelable(&source_only, source_time, &|| false)
                        .expect("isolated source plane must render on GPU")
                        .readback_image()
                        .unwrap();
                let gpu_overlap =
                    crate::render::at_time_gpu_cancelable(&overlap_only, source_time, &|| false)
                        .expect("isolated overlap plane must render on GPU")
                        .readback_image()
                        .unwrap();
                assert_eq!((gpu_source.width, gpu_source.height), (64, 48));
                assert_eq!((gpu_overlap.width, gpu_overlap.height), (64, 48));
                assert_eq!(gpu_source.pixels.len(), actual.pixels.len());
                assert_eq!(gpu_overlap.pixels.len(), actual.pixels.len());
                let mut maxima = [0.0f32; 4];
                let mut first = [None; 4];
                let mut max_at = [None; 4];
                let mut top: Vec<(f32, usize, String)> = Vec::new();
                for index in 0..actual.pixels.len() {
                    let source = gpu_source.pixels[index];
                    let overlap = gpu_overlap.pixels[index];
                    let cpu_source = source_pixels.pixels[index];
                    let cpu_overlap = overlap_pixels.pixels[index];
                    let predicted = [
                        overlap[0] + source[0] * (1.0 - overlap[3]),
                        overlap[1] + source[1] * (1.0 - overlap[3]),
                        overlap[2] + source[2] * (1.0 - overlap[3]),
                        overlap[3] + source[3] * (1.0 - overlap[3]),
                    ];
                    let gpu_full = actual.pixels[index];
                    let cpu_full = expected.pixels[index];
                    for (stage, pixel) in [
                        ("GPU source", &source),
                        ("CPU source", &cpu_source),
                        ("GPU overlap", &overlap),
                        ("CPU overlap", &cpu_overlap),
                        ("predicted GPU source-over", &predicted),
                        ("full GPU", &gpu_full),
                        ("independent CPU full", &cpu_full),
                    ] {
                        assert!(
                            pixel.iter().all(|value| value.is_finite()),
                            "{label} {stage} has non-finite channel at pixel {index}: {pixel:?}"
                        );
                    }
                    let mut deltas = [0.0f32; 4];
                    for channel in 0..4 {
                        deltas[0] = deltas[0].max((source[channel] - cpu_source[channel]).abs());
                        deltas[1] = deltas[1].max((overlap[channel] - cpu_overlap[channel]).abs());
                        deltas[2] = deltas[2].max((predicted[channel] - gpu_full[channel]).abs());
                        deltas[3] = deltas[3].max((gpu_full[channel] - cpu_full[channel]).abs());
                    }
                    for metric in 0..4 {
                        if deltas[metric] > 0.0 && first[metric].is_none() {
                            first[metric] = Some((index, index % 64, index / 64));
                        }
                        if deltas[metric] > maxima[metric] {
                            maxima[metric] = deltas[metric];
                            max_at[metric] = Some((index, index % 64, index / 64));
                        }
                    }
                    let score = deltas.iter().copied().fold(0.0f32, f32::max);
                    if score > 0.0 {
                        top.push((
                            score,
                            index,
                            format!(
                                "xy=({},{}),delta={deltas:?},gpu_source={source:?},cpu_source={cpu_source:?},gpu_overlap={overlap:?},cpu_overlap={cpu_overlap:?},predicted_source_over={predicted:?},gpu_full={gpu_full:?},cpu_full={cpu_full:?}",
                                index % 64,
                                index / 64
                            ),
                        ));
                        top.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                        top.truncate(8);
                    }
                }
                eprintln!(
                    "{label} PLANE_ALPHA_OVER_STAGE maxima={maxima:?} first={first:?} max_at={max_at:?} top8={top:?}"
                );

                let mut max_delta = 0.0f32;
                for (index, (gpu, cpu)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
                    for channel in 0..4 {
                        let delta = (gpu[channel] - cpu[channel]).abs();
                        max_delta = max_delta.max(delta);
                        assert!(
                        delta <= 0.012,
                        "{label} full composition pixel {index}, channel {channel}: GPU {} != CPU {}",
                        gpu[channel],
                        cpu[channel]
                    );
                    }
                }
                assert!(
                    max_delta <= 0.012,
                    "{label} full-composition parity max delta {max_delta}"
                );
            };

        let measure_full_route =
            |label: &str,
             source_doc: &crate::document::Document,
             source_time: crate::document::Time| {
                for [width, height] in [[1920, 1080], [3840, 2160]] {
                    let mut timed_doc = source_doc.clone();
                    let base_width = timed_doc.composition().width as f64;
                    let base_height = timed_doc.composition().height as f64;
                    let scale_x = f64::from(width) / base_width;
                    let scale_y = f64::from(height) / base_height;
                    let depth_scale = scale_x.min(scale_y);
                    timed_doc.composition_mut().width = width;
                    timed_doc.composition_mut().height = height;
                    let parented_layers = timed_doc
                        .composition()
                        .layers
                        .iter()
                        .filter(|layer| {
                            crate::parenting3d::link(&timed_doc, &layer.id)
                                .and_then(|link| link.parent)
                                .is_some()
                        })
                        .map(|layer| layer.id.clone())
                        .collect::<std::collections::BTreeSet<_>>();
                    for layer in &mut timed_doc.composition_mut().layers {
                        layer.position[0] *= scale_x;
                        layer.position[1] *= scale_y;
                        let prepared_source_plane = layer.scene_3d
                            && layer.camera.is_none()
                            && layer.light.is_none()
                            && layer.kind != "null";
                        if !prepared_source_plane {
                            layer.size[0] *= scale_x;
                            layer.size[1] *= scale_y;
                        }
                        if let Some(transform) = layer.object_transform.as_mut() {
                            let parented = parented_layers.contains(&layer.id);
                            if parented {
                                transform.position[0] *= depth_scale;
                                transform.position[1] *= depth_scale;
                            } else {
                                transform.position[0] = (transform.position[0] - base_width * 0.5)
                                    * depth_scale
                                    + f64::from(width) * 0.5;
                                transform.position[1] = (transform.position[1] - base_height * 0.5)
                                    * depth_scale
                                    + f64::from(height) * 0.5;
                            }
                            transform.position[2] *= depth_scale;
                            if prepared_source_plane {
                                // Enlarge only leaf geometry. Keep source-canvas dimensions and
                                // the authored local pivot unchanged; null-parent scales and
                                // anchors stay local while world translations/camera scale grow.
                                for scale in &mut transform.scale {
                                    *scale *= depth_scale * 4.0;
                                }
                            }
                        }
                        if let Some(camera) = layer.camera.as_mut() {
                            camera.zoom *= depth_scale;
                            camera.projection_offset[0] *= depth_scale;
                            camera.projection_offset[1] *= depth_scale;
                        }
                    }
                    // Parenting v1 stores the bind translation in a 4x4 matrix. Scale its
                    // translation components alongside the parent/child world coordinates.
                    if let Some(links) = timed_doc
                        .extensions
                        .get_mut(crate::parenting3d::EXT)
                        .and_then(serde_json::Value::as_object_mut)
                    {
                        for link in links.values_mut() {
                            let offset = link
                                .get_mut("offset")
                                .and_then(serde_json::Value::as_array_mut)
                                .expect("serialized affine parent offset");
                            assert_eq!(offset.len(), 16);
                            for index in [3, 7, 11] {
                                let value =
                                    offset[index].as_f64().expect("finite parent matrix entry");
                                offset[index] = serde_json::json!(value * depth_scale);
                            }
                        }
                    }
                    if u64::from(width) * u64::from(height) > 2_073_600
                        && !timed_doc
                            .required_features
                            .iter()
                            .any(|feature| feature == "gpu-large-canvas.v1")
                    {
                        crate::editor::feature(&mut timed_doc, "gpu-large-canvas.v1");
                    }
                    timed_doc.validate().unwrap();

                    // Measure the unchanged prepared source plane without other ordinary layers,
                    // so an opaque background cannot satisfy coverage. Keep its masks, effects,
                    // matte, opacity, native source canvas, layer order, camera, and lights intact.
                    let mut coverage_doc = timed_doc.clone();
                    for layer in &mut coverage_doc.composition_mut().layers {
                        if layer.camera.is_some() || layer.light.is_some() {
                            continue;
                        }
                        if layer.id != layer_id {
                            layer.visible = false;
                        }
                    }
                    coverage_doc.validate().unwrap();
                    crate::render::reset_cpu_pixel_path_counters();
                    let coverage_frame =
                        crate::render::at_time_gpu_cancelable(&coverage_doc, source_time, &|| {
                            false
                        })
                        .expect("isolated prepared source plane must render on GPU");
                    coverage_frame.wait_for_gpu_completion().unwrap();
                    let coverage_image = coverage_frame.readback_image().unwrap();
                    let covered_pixels = coverage_image
                        .pixels
                        .iter()
                        .filter(|pixel| pixel[3] > 0.05)
                        .count();
                    let coverage_fraction =
                        covered_pixels as f64 / (u64::from(width) * u64::from(height)) as f64;
                    assert!(
                    coverage_fraction >= 0.25,
                    "{label} isolated source plane covers only {coverage_fraction:.3} of {width}x{height}"
                );
                    assert_eq!(
                        crate::render::cpu_pixel_path_counters(),
                        crate::render::CpuPixelPathCounters::default(),
                        "{label} isolated coverage render must not use a CPU pixel path"
                    );
                    drop(coverage_image);
                    drop(coverage_frame);

                    let render_and_fence = || {
                        crate::render::reset_cpu_pixel_path_counters();
                        let started = std::time::Instant::now();
                        let frame =
                            crate::render::at_time_gpu_cancelable(&timed_doc, source_time, &|| {
                                false
                            })
                            .expect("HD/UHD full composition must remain on GPU");
                        frame.wait_for_gpu_completion().unwrap();
                        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                        assert_eq!(
                            (frame.width(), frame.height(), frame.time()),
                            (width, height, source_time)
                        );
                        assert_eq!(
                            crate::render::cpu_pixel_path_counters(),
                            crate::render::CpuPixelPathCounters::default(),
                            "{label} timed render must not use a CPU pixel path"
                        );
                        elapsed_ms
                    };
                    let first_timed_after_coverage_ms = render_and_fence();
                    for _ in 0..2 {
                        let _ = render_and_fence();
                    }
                    let samples_ms = (0..5).map(|_| render_and_fence()).collect::<Vec<_>>();
                    eprintln!(
                        "SCENE3D_PREPARED_PLANE_TIMING {}",
                        serde_json::json!({
                            "kind": label,
                            "extent": [width, height],
                            "coverage_fraction": coverage_fraction,
                            "first_timed_after_coverage_ms": first_timed_after_coverage_ms,
                            "warmup_count": 2,
                            "measured_render_to_fence_ms": samples_ms,
                            "readback_during_timing": false,
                            "cpu_pixel_path_counters": "zero_after_each_frame"
                        })
                    );
                }
            };

        let artwork_svg = path.with_file_name("resident-plane-artwork.svg");
        std::fs::write(
            &artwork_svg,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="0" y="0" width="8" height="16" fill="#ef3340"/><rect x="8" y="0" width="8" height="8" fill="#24c080"/><circle cx="12" cy="12" r="4" fill="#3855e8" fill-opacity="0.7"/></svg>"##,
        )
        .unwrap();
        for kind in ["vector", "text"] {
            let mut artwork_doc = doc.clone();
            let artwork_item = artwork_doc
                .assets
                .iter_mut()
                .find(|item| item.id == source_id)
                .unwrap();
            artwork_item.kind = kind.into();
            artwork_item.primitive = None;
            artwork_item.path = Some(artwork_svg.to_string_lossy().into_owned());
            artwork_item.size = [16., 16.];
            if kind == "text" {
                crate::editor::feature(&mut artwork_doc, "live-text.v1");
                artwork_doc.extensions.insert(
                    crate::text::EXT.into(),
                    serde_json::json!({
                        source_id.clone(): crate::text::TextSource {
                            source: Some(artwork_svg.to_string_lossy().into_owned()),
                            content: "colored fixture".into(),
                            synthesis:Default::default(),
                            font: "/System/Library/Fonts/Supplemental/Arial.ttf".into(),
                            size: 16., spacing: 0., gap_adjustments: Default::default(), baseline_offsets:Default::default(), leading: None, color: [255; 4],
                            alignment: "start".into(), family: "Arial".into(),
                            weight: 400, font_style: "normal".into(), stroke_width: 0.,
                            stroke: [0, 0, 0, 255],
                        }
                    }),
                );
            }
            crate::editor::feature(&mut artwork_doc, "layer-timing.v1");
            crate::editor::feature(&mut artwork_doc, "shape-masks.v1");
            crate::editor::feature(&mut artwork_doc, "image-effects.v1");
            let artwork_layer = artwork_doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            artwork_layer.opacity = 0.63;
            artwork_layer.masks.push(crate::document::Mask {
                id: None,
                name: None,
                shape: crate::document::Shape {
                    kind: "rectangle".into(),
                    points: vec![[0., 0.], [12., 16.]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 0.85,
                feather: 0.,
                feather_y: None,
                expansion: 0.,
            });
            let mut artwork_blur = crate::effects::default_effect("blur");
            artwork_blur.amount = 0.5;
            artwork_layer.effects.push(artwork_blur);
            artwork_layer.timing = Some(crate::document::LayerTiming {
                start: crate::document::Time::new(1, 4).unwrap(),
                in_point: crate::document::Time::new(0, 1).unwrap(),
                out_point: crate::document::Time::new(2, 1).unwrap(),
            });
            artwork_layer.object_transform.as_mut().unwrap().anchor = [3., 2., 0.];
            crate::lighting::set(
                &mut artwork_doc,
                &layer_id,
                crate::lighting::Surface {
                    enabled: true,
                    color: [0.91, 0.13, 0.72],
                    roughness: 0.23,
                    transmission: 0.35,
                    ..Default::default()
                },
                Default::default(),
            )
            .unwrap();
            artwork_doc.validate().unwrap();
            let artwork_time = crate::document::Time::new(1, 1).unwrap();
            let artwork_layer = artwork_doc
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            assert!(crate::gpu_scene::eligible(&artwork_doc, &[artwork_layer]));
            let mut cpu_plane = vec![[0.; 4]; 64 * 48];
            crate::scene3d::composite_cpu(
                &artwork_doc,
                &[artwork_layer],
                artwork_time,
                &mut cpu_plane,
                0,
            )
            .unwrap();
            assert!(cpu_plane.iter().any(|pixel| pixel[3] > 0.1));
            let colors = cpu_plane
                .iter()
                .filter(|pixel| pixel[3] > 0.05)
                .map(|pixel| {
                    [
                        (pixel[0] * 31.).round() as u8,
                        (pixel[1] * 31.).round() as u8,
                        (pixel[2] * 31.).round() as u8,
                    ]
                })
                .collect::<std::collections::BTreeSet<_>>();
            assert!(
                colors.len() > 3,
                "{kind} fixture lost its nonuniform color source"
            );
            let actual = crate::scene3d::render_gpu_frame_depth(
                &artwork_doc,
                &[artwork_layer],
                artwork_time,
                0,
            )
            .unwrap()
            .readback_image()
            .unwrap();
            for (index, (actual, expected)) in actual.pixels.iter().zip(&cpu_plane).enumerate() {
                for channel in 0..4 {
                    assert!(
                        (actual[channel] - expected[channel]).abs() < 0.012,
                        "{kind} plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                        actual[channel],
                        expected[channel]
                    );
                }
            }
            assert_full_composition(kind, &artwork_doc, artwork_time);
            measure_full_route(kind, &artwork_doc, artwork_time);
        }
        let mut shape_solid_doc = doc.clone();
        let solid_item = shape_solid_doc
            .assets
            .iter_mut()
            .find(|item| item.id == source_id)
            .unwrap();
        solid_item.kind = "solid".into();
        solid_item.primitive = None;
        solid_item.path = None;
        solid_item.size = [16., 16.];
        solid_item.color_linear = [0.72, 0.16, 0.35, 0.8];
        crate::editor::feature(&mut shape_solid_doc, "layer-timing.v1");
        let shape_layer = shape_solid_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        shape_layer.shape = Some(crate::document::Shape {
            kind: "polygon".into(),
            points: vec![[2., 2.], [38., 6.], [28., 38.], [5., 31.]],
        });
        shape_layer.opacity = 0.61;
        shape_layer.timing = Some(crate::document::LayerTiming {
            start: crate::document::Time::new(1, 4).unwrap(),
            in_point: crate::document::Time::new(0, 1).unwrap(),
            out_point: crate::document::Time::new(2, 1).unwrap(),
        });
        shape_layer.object_transform.as_mut().unwrap().anchor = [2., 4., 0.];
        let mut surface = crate::lighting::surface(&shape_solid_doc, &layer_id).unwrap_or_default();
        surface.enabled = true;
        surface.color = [0.74, 0.39, 0.22];
        surface.roughness = 0.36;
        surface.specular = 0.27;
        surface.emission = 0.03;
        crate::lighting::set(&mut shape_solid_doc, &layer_id, surface, Default::default()).unwrap();
        let (shape_solid_doc, _) =
            crate::scene_lights::create(&shape_solid_doc, crate::scene_lights::Kind::Directional)
                .unwrap();
        shape_solid_doc.validate().unwrap();
        let shape_time = crate::document::Time::new(1, 1).unwrap();
        let shape_layer = shape_solid_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert!(crate::gpu_scene::eligible(&shape_solid_doc, &[shape_layer]));
        let mut shape_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(
            &shape_solid_doc,
            &[shape_layer],
            shape_time,
            &mut shape_cpu,
            0,
        )
        .unwrap();
        let alpha_values = shape_cpu
            .iter()
            .map(|pixel| (pixel[3] * 31.).round() as u8)
            .collect::<std::collections::BTreeSet<_>>();
        assert!(
            alpha_values.len() > 2,
            "shape/solid plane must retain edge coverage"
        );
        let shape_actual =
            crate::scene3d::render_gpu_frame_depth(&shape_solid_doc, &[shape_layer], shape_time, 0)
                .unwrap()
                .readback_image()
                .unwrap();
        for (index, (actual, expected)) in shape_actual.pixels.iter().zip(&shape_cpu).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.012,
                    "shape/solid plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        let mut lit_shape_doc = shape_solid_doc.clone();
        let mut lit_shape_surface =
            crate::lighting::surface(&lit_shape_doc, &layer_id).unwrap_or_default();
        lit_shape_surface.enabled = true;
        lit_shape_surface.color = [0.28, 0.66, 0.81];
        lit_shape_surface.roughness = 0.48;
        lit_shape_surface.specular = 0.19;
        crate::lighting::set(
            &mut lit_shape_doc,
            &layer_id,
            lit_shape_surface,
            Default::default(),
        )
        .unwrap();
        let (lit_shape_doc, _) =
            crate::scene_lights::create(&lit_shape_doc, crate::scene_lights::Kind::Directional)
                .unwrap();
        lit_shape_doc.validate().unwrap();
        let lit_shape_layer = lit_shape_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert!(crate::gpu_scene::eligible(
            &lit_shape_doc,
            &[lit_shape_layer]
        ));
        let mut lit_shape_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(
            &lit_shape_doc,
            &[lit_shape_layer],
            shape_time,
            &mut lit_shape_cpu,
            0,
        )
        .unwrap();
        let lit_shape_gpu = crate::scene3d::render_gpu_frame_depth(
            &lit_shape_doc,
            &[lit_shape_layer],
            shape_time,
            0,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for (index, (gpu, cpu)) in lit_shape_gpu.pixels.iter().zip(&lit_shape_cpu).enumerate() {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.012,
                    "lit shape/solid plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        assert_full_composition("lit shape", &lit_shape_doc, shape_time);
        measure_full_route("lit shape", &lit_shape_doc, shape_time);

        let mut stacked_solid_doc = shape_solid_doc.clone();
        crate::editor::feature(&mut stacked_solid_doc, "shape-masks.v1");
        crate::editor::feature(&mut stacked_solid_doc, "image-effects.v1");
        {
            let stacked_layer = stacked_solid_doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            stacked_layer.kind = "solid".into();
            stacked_layer.shape = None;
            stacked_layer.masks.push(crate::document::Mask {
                id: None,
                name: None,
                shape: crate::document::Shape {
                    kind: "rectangle".into(),
                    points: vec![[2., 2.], [14., 14.]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 0.8,
                feather: 0.,
                feather_y: None,
                expansion: 0.,
            });
            let mut blur = crate::effects::default_effect("blur");
            blur.amount = 0.5;
            stacked_layer.effects.push(blur);
        }
        crate::lighting::set(
            &mut stacked_solid_doc,
            &layer_id,
            crate::lighting::Surface {
                enabled: true,
                transmission: 0.35,
                color: [0.9, 0.1, 0.7],
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
        stacked_solid_doc.validate().unwrap();
        let stacked_layer = stacked_solid_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert!(crate::gpu_scene::eligible(
            &stacked_solid_doc,
            &[stacked_layer]
        ));
        let mut stacked_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(
            &stacked_solid_doc,
            &[stacked_layer],
            shape_time,
            &mut stacked_cpu,
            0,
        )
        .unwrap();
        let stacked_gpu = crate::scene3d::render_gpu_frame_depth(
            &stacked_solid_doc,
            &[stacked_layer],
            shape_time,
            0,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for (index, (actual, expected)) in stacked_gpu.pixels.iter().zip(&stacked_cpu).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.012,
                    "masked/effected solid with unused transmissive Surface pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        assert_full_composition("masked/effected solid", &stacked_solid_doc, shape_time);
        measure_full_route("masked/effected solid", &stacked_solid_doc, shape_time);

        let movie_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let video = doc
            .assets
            .iter_mut()
            .find(|item| item.id == source_id)
            .unwrap();
        video.path = Some(movie_path.to_string_lossy().into_owned());
        video.size = [960., 540.];
        video.duration = Some(4.);
        let source_time = crate::document::Time::new(1, 1).unwrap();
        let decoded = crate::media::decode_gpu_video_source(&movie_path, source_time).unwrap();
        assert_eq!(
            decoded.pts.compare(source_time),
            std::cmp::Ordering::Equal,
            "decoded video PTS must equal the requested source time"
        );
        doc.validate().unwrap();
        let mut video_plane_only = vec![[0.; 4]; 64 * 48];
        let video_layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        crate::scene3d::composite_cpu(&doc, &[video_layer], time, &mut video_plane_only, 0)
            .unwrap();
        let mut video_background_doc = doc.clone();
        video_background_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .visible = false;
        let video_background = crate::render::at_time(&video_background_doc, time).unwrap();
        let video_expected: Vec<[f32; 4]> = video_plane_only
            .iter()
            .zip(&video_background.pixels)
            .map(|(plane, background)| {
                let keep = 1. - plane[3];
                [
                    plane[0] + background[0] * keep,
                    plane[1] + background[1] * keep,
                    plane[2] + background[2] * keep,
                    plane[3] + background[3] * keep,
                ]
            })
            .collect();
        let video_layer_only =
            crate::scene3d::render_gpu_frame_depth(&doc, &[video_layer], time, 0)
                .expect("active video plane should use exact source-time GPU decode")
                .readback_image()
                .unwrap();
        assert!(video_plane_only.iter().any(|pixel| pixel[3] > 0.01));
        for (index, (gpu, cpu)) in video_layer_only
            .pixels
            .iter()
            .zip(&video_plane_only)
            .enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.01,
                    "timed video selected-plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        crate::media::reset_cpu_image_raster_pixel_counters();
        let video_render = crate::render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("active video plane should render in the resident GPU scene");
        let video_actual = video_render.readback_image().unwrap();
        let video_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(video_work.thumbnail_pixels, 0);
        assert_eq!(video_work.channel_conversion_pixels, 0);
        assert_eq!(video_work.high_depth_transfer_pixels, 0);
        for (index, (actual, expected)) in
            video_actual.pixels.iter().zip(&video_expected).enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.01,
                    "timed video full-frame pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }

        let solid_source = crate::document::ProjectItem {
            primitive: None,
            path_geometry: None,
            shape: None,
            path: None,
            duration: None,
            id: "resident-unlit-solid-source".into(),
            name: "Resident unlit solid source".into(),
            kind: "solid".into(),
            size: [1., 1.],
            color_linear: [0.4, 0.2, 0.1, 0.5],
        };
        doc.assets.push(solid_source);
        let (_, crate::session::Command::ReplaceDocument { document }) =
            crate::editor::instance(&doc, "resident-unlit-solid-source").unwrap()
        else {
            unreachable!()
        };
        let mut solid_doc = crate::scene3d::toggle(
            &document,
            &[document.composition().layers.last().unwrap().id.clone()],
            true,
        )
        .unwrap();
        let solid_layer_id = solid_doc.composition().layers.last().unwrap().id.clone();
        solid_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .visible = false;
        let solid_layer = solid_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == solid_layer_id)
            .unwrap();
        solid_layer.size = [24., 24.];
        solid_layer.opacity = 0.5;
        let transform = solid_layer.object_transform.as_mut().unwrap();
        transform.position = [32., 24., 0.];
        transform.rotation = [0.; 3];
        transform.scale = [1.; 3];
        let surface = crate::lighting::Surface {
            enabled: false,
            ..Default::default()
        };
        crate::lighting::set(&mut solid_doc, &solid_layer_id, surface, Default::default()).unwrap();
        solid_doc.validate().unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        let solid_frame = crate::render::at_time_gpu_cancelable(&solid_doc, time, &|| false)
            .expect("simple unlit solid plane should use the resident scene path");
        let solid_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(solid_work.thumbnail_pixels, 0);
        assert_eq!(solid_work.channel_conversion_pixels, 0);
        assert_eq!(solid_work.high_depth_transfer_pixels, 0);
        let solid_actual = solid_frame.readback_image().unwrap();
        let mut solid_plane_only = vec![[0.; 4]; 64 * 48];
        let solid_plane = solid_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == solid_layer_id)
            .unwrap();
        crate::scene3d::composite_cpu(&solid_doc, &[solid_plane], time, &mut solid_plane_only, 0)
            .unwrap();
        let solid_plane_gpu =
            crate::scene3d::render_gpu_frame_depth(&solid_doc, &[solid_plane], time, 0)
                .unwrap()
                .readback_image()
                .unwrap();
        for (index, (gpu, cpu)) in solid_plane_gpu
            .pixels
            .iter()
            .zip(&solid_plane_only)
            .enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.006,
                    "selected solid plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        let solid_peak = solid_plane_only
            .iter()
            .enumerate()
            .max_by(|(_, left), (_, right)| left[3].total_cmp(&right[3]))
            .unwrap();
        assert!(
            solid_peak.1[3] > 0.20 && solid_peak.1[3] < 0.30,
            "expected solid source alpha × layer opacity at pixel {} to be near 0.25, got {}",
            solid_peak.0,
            solid_peak.1[3]
        );
        let mut solid_background_doc = solid_doc.clone();
        solid_background_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == solid_layer_id)
            .unwrap()
            .visible = false;
        let solid_background = crate::render::at_time(&solid_background_doc, time).unwrap();
        let solid_expected: Vec<[f32; 4]> = solid_plane_only
            .iter()
            .zip(&solid_background.pixels)
            .map(|(plane, background)| {
                let keep = 1. - plane[3];
                [
                    plane[0] + background[0] * keep,
                    plane[1] + background[1] * keep,
                    plane[2] + background[2] * keep,
                    plane[3] + background[3] * keep,
                ]
            })
            .collect();
        for (index, (actual, expected)) in
            solid_actual.pixels.iter().zip(&solid_expected).enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.006,
                    "solid pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }

        // Authored path geometry on a sourced solid must be rendered as the
        // local 2D source before projection. Compare the 3D plane against the
        // independent CPU scene path, and require both covered and transparent
        // pixels so a full rectangular solid cannot pass this fixture.
        let mut path_doc = solid_doc.clone();
        let path_item = path_doc
            .assets
            .iter_mut()
            .find(|asset| asset.id == "resident-unlit-solid-source")
            .expect("solid source asset exists");
        // PathGeometryV1 coordinates are in source-space units. Match the
        // source dimensions to the authored 24×24 path and layer so the
        // local-source transform remains identity instead of scaling these
        // coordinates by 24 from the original 1×1 color swatch.
        path_item.size = [24., 24.];
        path_item.path_geometry = Some(crate::document::PathGeometryV1 {
            version: 1,
            geometry_modifiers: vec![],
            closed: true,
            points: vec![
                [3., 3.],
                [3., 3.],
                [3., 3.],
                [21., 5.],
                [21., 5.],
                [21., 5.],
                [12., 21.],
                [12., 21.],
                [12., 21.],
            ],
        });
        {
            let path_layer = path_doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == solid_layer_id)
                .unwrap();
            path_layer.shape = None;
            path_layer.path_style = Some(crate::document::PathStyleV1 {
                instance_geometry_modifiers: None,
                version: 1,
                fill_enabled: true,
                stroke: crate::document::PathStrokeV1 {
                    enabled: true,
                    width: 1.5,
                    color_linear: Some([0.95, 0.15, 0.08, 1.]),
                    cap: "round".into(),
                    join: "round".into(),
                    miter_limit: 4.,
                },
                trim_start: 0.,
                trim_end: 100.,
                trim_offset: 0.,
                taper_start_length: 0.,
                taper_end_length: 0.,
                start_tip_width: 0.,
                end_tip_width: 0.,
            });
        }
        crate::editor::feature(&mut path_doc, "path-strokes.v1");
        path_doc.validate().unwrap();
        let mut local_path_doc = crate::editor::blank();
        local_path_doc.composition_mut().width = 24;
        local_path_doc.composition_mut().height = 24;
        local_path_doc.composition_mut().layers.clear();
        local_path_doc.composition_mut().layer_order.clear();
        local_path_doc.assets.clear();
        local_path_doc.extensions.clear();
        local_path_doc.assets.push(
            path_doc
                .assets
                .iter()
                .find(|asset| asset.id == "resident-unlit-solid-source")
                .unwrap()
                .clone(),
        );
        crate::editor::feature(&mut local_path_doc, "path-strokes.v1");
        let (
            _,
            crate::session::Command::ReplaceDocument {
                document: mut local_path_doc,
            },
        ) = crate::editor::instance(&local_path_doc, "resident-unlit-solid-source").unwrap()
        else {
            unreachable!()
        };
        let local_path_layer = local_path_doc.composition_mut().layers.first_mut().unwrap();
        local_path_layer.size = [24., 24.];
        // Render raw local source alpha here; the plane placement below applies
        // the evaluated layer opacity once, matching the GPU plane pipeline.
        local_path_layer.opacity = 1.0;
        local_path_layer.path_style = path_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == solid_layer_id)
            .unwrap()
            .path_style
            .clone();
        local_path_layer.scene_3d = false;
        local_path_layer.object_transform = None;
        local_path_layer.position = [0., 0.];
        local_path_layer.transform = Default::default();
        local_path_layer.matte = None;
        local_path_layer.blend = "normal".into();
        let local_path = crate::render::at_time(&local_path_doc, time).unwrap();
        let mut path_cpu = vec![[0.; 4]; 64 * 48];
        // This front-facing, unrotated 24×24 plane is projected to [32,56) ×
        // [24,48). The local source is rendered by the independent CPU 2D
        // path-mask/TinySkia route above, then placed using the plane UV map.
        for y in 0..24usize {
            for x in 0..24usize {
                path_cpu[(y + 24) * 64 + x + 32] =
                    local_path.pixels[y * 24 + x].map(|channel| channel * 0.5);
            }
        }
        crate::media::reset_cpu_image_raster_pixel_counters();
        let path_layer = path_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == solid_layer_id)
            .unwrap();
        let path_gpu = crate::scene3d::render_gpu_frame_depth(&path_doc, &[path_layer], time, 0)
            .expect("sourced solid path geometry uses the resident prepared plane route")
            .readback_image()
            .unwrap();
        let path_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(path_work.thumbnail_pixels, 0);
        assert_eq!(path_work.channel_conversion_pixels, 0);
        assert_eq!(path_work.high_depth_transfer_pixels, 0);
        assert!(path_cpu.iter().any(|pixel| pixel[3] > 0.05));
        assert!(path_cpu.iter().any(|pixel| pixel[3] == 0.));
        assert!(path_cpu
            .iter()
            .zip(&solid_plane_only)
            .any(|(path, rectangle)| rectangle[3] > 0.20 && path[3] == 0.));
        assert!(path_cpu
            .iter()
            .zip(&solid_plane_only)
            .any(|(path, rectangle)| {
                (0..4).any(|channel| (path[channel] - rectangle[channel]).abs() > 0.05)
            }));
        for (index, (gpu, cpu)) in path_gpu.pixels.iter().zip(&path_cpu).enumerate() {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.006,
                    "sourced solid path plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        let mut ellipse_doc = doc.clone();
        ellipse_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .masks[0]
            .shape = crate::document::Shape {
            kind: "ellipse".into(),
            points: vec![[20., 20.], [20., 20.]],
        };
        let ellipse_layer = ellipse_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut ellipse_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(&ellipse_doc, &[ellipse_layer], time, &mut ellipse_cpu, 0)
            .unwrap();
        assert!(ellipse_cpu.iter().all(|pixel| pixel[3] == 0.));
        let ellipse_gpu =
            crate::scene3d::render_gpu_frame_depth(&ellipse_doc, &[ellipse_layer], time, 0)
                .unwrap()
                .readback_image()
                .unwrap();
        assert!(
            ellipse_gpu.pixels.iter().all(|pixel| pixel[3].abs() < 1e-6),
            "CPU/GPU tiny ellipse should both produce a transparent image plane"
        );
        let _ = std::fs::remove_file(path);
        crate::plugin_api::configure_external_effects(&empty_plugin_root, Default::default())
            .unwrap();
        std::fs::remove_dir_all(plugin_root).unwrap();
    }

    #[test]
    #[ignore = "requires native GPU; compares resident transmission background sampling with the CPU scene oracle"]
    fn native_transmission_samples_resident_nonuniform_background_matches_cpu_scene(
    ) -> crate::Result<()> {
        let mut doc = crate::editor::blank();
        doc.composition_mut().width = 40;
        doc.composition_mut().height = 32;
        let (mut doc, layer_id) = crate::primitives::add(&doc, "cube")?;
        doc = crate::scene3d::add_camera(&doc)?.0;
        let mut surface = crate::lighting::surface(&doc, &layer_id)
            .ok_or_else(|| crate::error("INVALID_DOCUMENT", &layer_id, "cube has no material"))?;
        surface.enabled = true;
        surface.transmission = 0.9;
        surface.ior = 2.7;
        crate::lighting::set(&mut doc, &layer_id, surface, Default::default())?;
        crate::editor::feature(&mut doc, "screen-refraction.v1");
        doc.validate()?;

        let time = crate::document::Time::new(0, 1)?;
        let background = crate::render::Image {
            width: 40,
            height: 32,
            pixels: (0..32)
                .flat_map(|y| {
                    (0..40).map(move |x| {
                        let alpha = if (x + y) % 7 == 0 { 0.35 } else { 1.0 };
                        if (x / 4 + y / 3) % 2 == 0 {
                            [0.8 * alpha, 0.12 * alpha, 0.05 * alpha, alpha]
                        } else {
                            [0.04 * alpha, 0.25 * alpha, 0.9 * alpha, alpha]
                        }
                    })
                })
                .collect(),
            time,
            role: crate::render::ImageRole::Color,
        };
        let background_frame = crate::gpu_frame::GpuFrame::upload_image(
            &background,
            crate::precision::depth(&doc) as u8,
            crate::precision::hdr(&doc),
        )?;
        let mut legacy_doc = doc.clone();
        legacy_doc
            .required_features
            .retain(|feature| feature != "screen-refraction.v1");
        let legacy_layer = legacy_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .ok_or_else(|| crate::error("INVALID_DOCUMENT", &layer_id, "missing legacy cube"))?;
        let legacy_scene = super::render_gpu_frame_with_background_cancelable(
            &legacy_doc,
            &[legacy_layer],
            time,
            0,
            &background_frame,
            &|| false,
        )?;
        let mut legacy_canvas = crate::gpu_compositor::GpuCanvas::new(
            40,
            32,
            time,
            crate::precision::depth(&doc) as u8,
            crate::precision::hdr(&doc),
        )?;
        legacy_canvas.blend_frame(&background_frame, "normal", &|| false)?;
        legacy_canvas.blend_frame(&legacy_scene, "normal", &|| false)?;
        let legacy_gpu = legacy_canvas.finish()?.readback_image()?;
        assert!(legacy_gpu.pixels.iter().any(|pixel| pixel[3] > 0.0));
        let mut legacy_cpu = background.pixels.clone();
        super::composite_cpu(&legacy_doc, &[legacy_layer], time, &mut legacy_cpu, 0)?;
        let legacy_delta = legacy_gpu
            .pixels
            .iter()
            .zip(&legacy_cpu)
            .flat_map(|(gpu, cpu)| gpu.iter().zip(cpu).map(|(gpu, cpu)| (gpu - cpu).abs()))
            .fold(0.0f32, f32::max);
        let legacy_mean = legacy_gpu
            .pixels
            .iter()
            .zip(&legacy_cpu)
            .flat_map(|(gpu, cpu)| gpu.iter().zip(cpu).map(|(gpu, cpu)| (gpu - cpu).abs()))
            .sum::<f32>()
            / (legacy_gpu.pixels.len() * 4) as f32;
        eprintln!("transmission feature-off max_delta={legacy_delta} mean_delta={legacy_mean}");
        assert!(
            legacy_delta <= 3e-6,
            "feature-off resident scene max delta {legacy_delta}"
        );
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .ok_or_else(|| crate::error("INVALID_DOCUMENT", &layer_id, "missing cube"))?;
        let _ = super::take_cpu_transmission_background_pixels();
        crate::gpu_scene::set_scene_trace_pixel(0, 0);
        let actual_frame = super::render_gpu_frame_with_background_cancelable(
            &doc,
            &[layer],
            time,
            0,
            &background_frame,
            &|| false,
        )?;
        assert_eq!(super::take_cpu_transmission_background_pixels(), 0);
        let trace = crate::gpu_scene::take_scene_trace().expect("screen refraction trace returned");
        let scene_pixels = actual_frame.readback_image()?.pixels;
        let background_pixels = background_frame.readback_image()?.pixels;
        let mut canvas = crate::gpu_compositor::GpuCanvas::new(
            40,
            32,
            time,
            crate::precision::depth(&doc) as u8,
            crate::precision::hdr(&doc),
        )?;
        canvas.blend_frame(&background_frame, "normal", &|| false)?;
        canvas.blend_frame(&actual_frame, "normal", &|| false)?;
        let actual = canvas.finish()?.readback_image()?;
        let feature_ab_delta = actual
            .pixels
            .iter()
            .zip(&legacy_gpu.pixels)
            .flat_map(|(on, off)| on.iter().zip(off))
            .map(|(on, off)| (on - off).abs())
            .fold(0.0f32, f32::max);
        eprintln!("direct-transmission feature_ab_max_delta={feature_ab_delta}");
        assert!(
            feature_ab_delta > 1e-5,
            "screen-refraction feature had no effect on nonuniform direct background"
        );
        // A master pass switch must match the same scene with transmission
        // explicitly zeroed, without editing the original authored material.
        let mut switches=doc.clone();
        crate::editor::feature(&mut switches,"render-engine-properties.v1");
        switches.composition_mut().render_engine.final_render.background_transmission=false;
        let draw=|d:&crate::document::Document|->crate::Result<Vec<[f32;4]>> {
            let l=d.composition().layers.iter().find(|l|l.id==layer_id).unwrap();
            Ok(super::render_gpu_frame_with_background_cancelable(d,&[l],time,0,&background_frame,&||false)?.readback_image()?.pixels)
        };
        let disabled=draw(&switches)?;
        assert_eq!(crate::lighting::surface(&switches,&layer_id).unwrap().transmission,0.9);
        let mut zero=doc.clone();
        let mut s=crate::lighting::surface(&zero,&layer_id).unwrap();s.transmission=0.;
        crate::lighting::set(&mut zero,&layer_id,s,Default::default())?;
        assert_eq!(disabled,draw(&zero)?);
        assert_ne!(disabled,scene_pixels);
        assert_eq!(crate::scene_render_settings::preview(||draw(&switches))?,scene_pixels);
        let mut expected = background.pixels.clone();
        super::composite_cpu(&doc, &[layer], time, &mut expected, 0)?;
        let (max_index, max_channel, max_gpu, max_cpu, max_delta) = actual
            .pixels
            .iter()
            .zip(&expected)
            .enumerate()
            .flat_map(|(index, (gpu, cpu))| {
                gpu.iter()
                    .zip(cpu)
                    .enumerate()
                    .map(move |(channel, (gpu, cpu))| {
                        (index, channel, *gpu, *cpu, (gpu - cpu).abs())
                    })
            })
            .max_by(|left, right| left.4.total_cmp(&right.4))
            .unwrap();
        let mean_delta = actual
            .pixels
            .iter()
            .zip(&expected)
            .flat_map(|(gpu, cpu)| gpu.iter().zip(cpu).map(|(gpu, cpu)| (gpu - cpu).abs()))
            .sum::<f32>()
            / (actual.pixels.len() * 4) as f32;
        let trace_float = |index: usize| f32::from_bits(trace[index]);
        eprintln!(
            "transmission feature-on max_delta={max_delta} mean_delta={mean_delta}; trace position={:?} normal={:?} sampled_background={:?} alpha={}",
            [trace_float(8), trace_float(9), trace_float(10)],
            [trace_float(14), trace_float(15), trace_float(16)],
            [143, 144, 145].map(trace_float),
            trace_float(146),
        );
        assert!(
            max_delta <= 3e-6,
            "resident transmission CPU scene max delta {max_delta} at ({},{}), channel {max_channel}: GPU {max_gpu}, CPU {max_cpu}; GPU background {:?}, GPU scene {:?}",
            max_index % 40,
            max_index / 40,
            background_pixels[max_index],
            scene_pixels[max_index],
        );
        let changed_pixels = actual
            .pixels
            .iter()
            .zip(&background.pixels)
            .filter(|(actual, base)| {
                actual
                    .iter()
                    .zip(base.iter())
                    .any(|(actual, base)| (actual - base).abs() > 1e-4)
            })
            .count();
        assert!(
            changed_pixels > 0,
            "transmission scene produced no visible geometry"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; exercises resident refraction through interleaved Timeline scene groups"]
    fn native_timeline_transmission_survives_interleaved_groups_and_delayed_readback(
    ) -> crate::Result<()> {
        use crate::{document::Time, editor, lighting, primitives, render};

        let time = Time::new(0, 1)?;
        let mut violations = Vec::new();
        for bpc in [8, 16, 32] {
            let mut feature_outputs = Vec::new();
            for screen_refraction in [false, true] {
                let mut doc = editor::blank();
                doc.composition_mut().width = 40;
                doc.composition_mut().height = 32;

                let (doc, first_cube) = primitives::add(&doc, "cube")?;
                let middle_source = format!("transmission-middle-left-{bpc}");
                let mut with_middle = doc;
                with_middle.assets.push(crate::document::ProjectItem {
                    path_geometry: None,
                    primitive: None,
                    shape: None,
                    path: None,
                    duration: None,
                    id: middle_source.clone(),
                    name: "Fractional timeline interlude".into(),
                    kind: "solid".into(),
                    size: [40.0, 32.0],
                    color_linear: [0.08, 0.62, 0.24, 0.42],
                });
                let right_source = format!("transmission-middle-right-{bpc}");
                with_middle.assets.push(crate::document::ProjectItem {
                    path_geometry: None,
                    primitive: None,
                    shape: None,
                    path: None,
                    duration: None,
                    id: right_source.clone(),
                    name: "Second fractional interlude color".into(),
                    kind: "solid".into(),
                    size: [20.0, 32.0],
                    color_linear: [0.64, 0.06, 0.38, 0.56],
                });
                let (_, crate::session::Command::ReplaceDocument { document }) =
                    editor::instance(&with_middle, &middle_source)?
                else {
                    unreachable!()
                };
                let (_, crate::session::Command::ReplaceDocument { document }) =
                    editor::instance(&document, &right_source)?
                else {
                    unreachable!()
                };
                let mut doc = document;
                let middle_layers = doc
                    .composition()
                    .layers
                    .iter()
                    .filter(|layer| {
                        layer.source.as_deref() == Some(middle_source.as_str())
                            || layer.source.as_deref() == Some(right_source.as_str())
                    })
                    .map(|layer| layer.id.clone())
                    .collect::<Vec<_>>();
                let middle_layer = middle_layers[0].clone();
                let right_layer = middle_layers[1].clone();
                let (next, second_cube) = primitives::add(&doc, "cube")?;
                doc = next;
                doc = crate::scene3d::add_camera(&doc)?.0;

                doc.composition_mut().width = 40;
                doc.composition_mut().height = 32;
                crate::precision::set(&mut doc, bpc)?;
                let base_layer = doc
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == "solid-blue")
                    .map(|layer| layer.id.clone())
                    .unwrap();
                for (layer_id, ior, position) in [
                    (&first_cube, 1.0, [20.0, 16.0, 0.0]),
                    (&second_cube, 2.7, [22.0, 16.0, 0.0]),
                ] {
                    let mut surface = lighting::surface(&doc, layer_id).unwrap();
                    surface.enabled = true;
                    surface.transmission = 0.9;
                    surface.ior = ior;
                    lighting::set(&mut doc, layer_id, surface, Default::default())?;
                    let layer = doc
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|layer| &layer.id == layer_id)
                        .unwrap();
                    layer.object_transform.as_mut().unwrap().position = position;
                }
                if screen_refraction {
                    editor::feature(&mut doc, "screen-refraction.v1");
                } else {
                    doc.required_features
                        .retain(|feature| feature != "screen-refraction.v1");
                }
                let middle = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == middle_layer)
                    .unwrap();
                middle.position = [0.0, 0.0];
                middle.size = [20.0, 32.0];
                middle.opacity = 0.42;
                middle.blend = "normal".into();
                middle.effects.clear();
                let middle = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == right_layer)
                    .unwrap();
                middle.position = [20.0, 0.0];
                middle.size = [20.0, 32.0];
                middle.opacity = 0.56;
                middle.blend = "normal".into();
                middle.effects.clear();
                if let Some(base) = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == base_layer)
                {
                    base.size = [40.0, 32.0];
                    base.position = [0.0, 0.0];
                }
                let mut ordered = doc
                    .composition()
                    .layers
                    .iter()
                    .filter(|layer| layer.camera.is_some() || layer.light.is_some())
                    .map(|layer| layer.id.clone())
                    .collect::<Vec<_>>();
                ordered.extend([
                    base_layer,
                    first_cube.clone(),
                    middle_layer,
                    right_layer,
                    second_cube.clone(),
                ]);
                doc.composition_mut().layer_order = ordered;
                doc.validate()?;
                assert_eq!(
                    doc.required_features
                        .iter()
                        .any(|feature| feature == "screen-refraction.v1"),
                    screen_refraction
                );
                for layer_id in [&first_cube, &second_cube] {
                    let material = lighting::surface(&doc, layer_id).unwrap();
                    assert!(material.enabled && material.transmission > 0.0);
                }

                super::take_cpu_transmission_background_pixels();
                if screen_refraction {
                    crate::gpu_scene::set_scene_trace_pixel(20, 16);
                }
                let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)?;
                assert_eq!(super::take_cpu_transmission_background_pixels(), 0);
                if screen_refraction {
                    let trace = crate::gpu_scene::take_scene_trace()
                        .expect("Timeline scene should trace screen-refraction source data");
                    let channel = |index: usize| f32::from_bits(trace[index]);
                    eprintln!(
                        "timeline-transmission sample bpc={bpc} background={:?} alpha={} position={:?} normal={:?}",
                        [143, 144, 145].map(channel),
                        channel(146),
                        [8, 9, 10].map(channel),
                        [14, 15, 16].map(channel),
                    );
                }
                // Deliberately postpone readback until both scene groups and the
                // intervening 2D blend have been submitted to the shared queue.
                let actual = actual.readback_image()?;
                let expected = render::at_time(&doc, time)?;
                let (max_delta, mean_delta, max_code_delta, max_sample) = actual
                    .pixels
                    .iter()
                    .zip(&expected.pixels)
                    .enumerate()
                    .flat_map(|(index, (gpu, cpu))| {
                        gpu.iter()
                            .zip(cpu)
                            .enumerate()
                            .map(move |(channel, (a, b))| {
                                let levels = if bpc == 8 {
                                    255.0
                                } else if bpc == 16 {
                                    65535.0
                                } else {
                                    1.0
                                };
                                (
                                    (a - b).abs(),
                                    ((a * levels).round() - (b * levels).round()).abs(),
                                    (index, channel, *a, *b),
                                )
                            })
                    })
                    .fold(
                        (0.0f32, 0.0f64, 0.0f32, (0, 0, 0.0, 0.0)),
                        |(max, sum, max_code, max_sample), (delta, code_delta, sample)| {
                            (
                                max.max(delta),
                                sum + f64::from(delta),
                                max_code.max(code_delta),
                                if delta > max { sample } else { max_sample },
                            )
                        },
                    );
                let mean_delta = mean_delta / (actual.pixels.len() * 4) as f64;
                eprintln!(
                    "timeline-transmission bpc={bpc} feature={screen_refraction} max_delta={max_delta} mean_delta={mean_delta} max_code_delta={max_code_delta} max_pixel=({},{}):channel{} gpu={} cpu={} hdr={}",
                    max_sample.0 % 40,
                    max_sample.0 / 40,
                    max_sample.1,
                    max_sample.2,
                    max_sample.3,
                    crate::precision::hdr(&doc)
                );
                if bpc == 32 {
                    if max_delta > 3e-6 {
                        violations.push(format!(
                            "32-bit feature={screen_refraction} delta {max_delta}"
                        ));
                    }
                } else {
                    if max_code_delta > 1.0 {
                        violations.push(format!(
                            "{bpc}-bit feature={screen_refraction} code delta {max_code_delta}"
                        ));
                    }
                }
                assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
                assert!(actual.pixels.iter().all(|pixel| {
                    pixel.iter().all(|channel| channel.is_finite())
                        && (pixel[3] != 0.0
                            || pixel[..3].iter().all(|channel| channel.abs() <= 3e-6))
                }));
                feature_outputs.push(actual.pixels);
            }
            let feature_delta = feature_outputs[0]
                .iter()
                .zip(&feature_outputs[1])
                .flat_map(|(off, on)| off.iter().zip(on))
                .map(|(off, on)| (off - on).abs())
                .fold(0.0f32, f32::max);
            eprintln!("timeline-transmission bpc={bpc} feature_ab_max_delta={feature_delta}");
            if feature_delta <= 1e-5 {
                violations.push(format!("{bpc}-bit feature A/B delta {feature_delta}"));
            }
        }
        assert!(
            violations.is_empty(),
            "Timeline transmission acceptance violations: {violations:?}"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; checks nested 2D Roto, mask, effect, and timing on a 3D source plane"]
    fn native_nested_roto_composition_plane_matches_cpu_source_oracle() {
        let _runtime_guard = crate::plugin_api::external_runtime_test_guard();
        use crate::document::{LayerTiming, Time};
        use crate::{editor, primitives, render};
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-nested-roto-plane-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let plugin_source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/external-builtin-blur");
        let plugin_root = root.join("plugins");
        let plugin_dir = plugin_root.join("blur");
        let empty_plugin_root = root.join("empty-plugins");
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::create_dir(&empty_plugin_root).unwrap();
        std::fs::copy(
            plugin_source.join(crate::plugin_api::MANIFEST_FILE),
            plugin_dir.join(crate::plugin_api::MANIFEST_FILE),
        )
        .unwrap();
        std::fs::copy(
            plugin_source.join("blur.wgsl"),
            plugin_dir.join("blur.wgsl"),
        )
        .unwrap();
        crate::plugin_api::configure_external_effects(
            &plugin_root,
            std::collections::BTreeSet::from(["com.aetherflow.builtin.blur".into()]),
        )
        .unwrap();
        let source_path = root.join("source.png");
        let alpha_path = root.join("alpha.png");
        let segmentation_path = root.join("segmentation.png");
        image::RgbaImage::from_fn(8, 8, |x, y| {
            image::Rgba([
                40 + (x * 20) as u8,
                30 + (y * 18) as u8,
                220 - (x * 12) as u8,
                255,
            ])
        })
        .save(&source_path)
        .unwrap();
        image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_fn(8, 8, |x, _| {
            image::Luma([if x < 4 { 16_384 } else { 65_535 }])
        })
        .save(&alpha_path)
        .unwrap();
        image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_fn(8, 8, |_, y| {
            image::Luma([if y < 4 { 20_000 } else { 60_000 }])
        })
        .save(&segmentation_path)
        .unwrap();

        let mut base = editor::blank();
        base.composition_mut().width = 64;
        base.composition_mut().height = 48;
        base.composition_mut().duration = Time::new(2, 1).unwrap();
        let (mut doc, plane_id) = primitives::add(&base, "cube").unwrap();
        doc = crate::scene3d::add_camera(&doc).unwrap().0;

        let image_template = doc
            .assets
            .iter()
            .find(|asset| asset.kind == "mesh")
            .unwrap()
            .clone();
        let mut source_item = image_template.clone();
        source_item.id = "nested-roto-source-image".into();
        source_item.name = "Nested Roto source".into();
        source_item.kind = "image".into();
        source_item.primitive = None;
        source_item.path = Some(source_path.to_string_lossy().into_owned());
        source_item.size = [8., 8.];
        let mut alpha_item = source_item.clone();
        alpha_item.id = "nested-roto-alpha".into();
        alpha_item.name = "Nested Roto alpha".into();
        alpha_item.path = Some(alpha_path.to_string_lossy().into_owned());
        let mut segmentation_item = source_item.clone();
        segmentation_item.id = "nested-roto-segmentation".into();
        segmentation_item.name = "Nested Roto segmentation".into();
        segmentation_item.path = Some(segmentation_path.to_string_lossy().into_owned());
        doc.assets
            .extend([source_item.clone(), alpha_item, segmentation_item]);
        crate::editor::feature(&mut doc, "media-sources.v1");
        crate::editor::feature(&mut doc, "project-items.v1");

        let mut child = editor::blank().composition().clone();
        child.id = "nested-roto-source-comp".into();
        child.name = "Nested Roto source".into();
        child.width = 8;
        child.height = 8;
        child.duration = Time::new(2, 1).unwrap();
        child.layers[0].id = "nested-roto-child-layer".into();
        let child_layer_id = child.layers[0].id.clone();
        child.layers[0].source = Some(source_item.id.clone());
        child.layers[0].size = [8., 8.];
        child.layers[0].position = [0., 0.];
        child.layers[0].opacity = 0.7;
        child.layers[0].timing = Some(LayerTiming {
            start: Time::new(1, 8).unwrap(),
            in_point: Time::new(0, 1).unwrap(),
            out_point: Time::new(2, 1).unwrap(),
        });
        child.layers[0].masks.push(crate::document::Mask {
            id: None,
            name: None,
            shape: crate::document::Shape {
                kind: "ellipse".into(),
                points: vec![[0.5, 0.5], [7.5, 7.5]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.9,
            feather: 0.5,
            feather_y: None,
            expansion: 0.,
        });
        let mut blur = crate::effects::default_effect("blur");
        blur.amount = 0.5;
        child.layers[0].effects.push(blur);
        child.layer_order = vec![child_layer_id.clone()];
        doc.compositions.push(child);
        crate::editor::feature(&mut doc, "composition-instances.v1");

        // At parent t=7/8, the plane's 1/2s start maps to child t=3/8;
        // the nested layer's 1/8s start then selects its 1/4s source time.
        // Roto frame numbers follow the child composition clock (frame 9).
        let child_composition_time = Time::new(3, 8).unwrap();
        let child_source_time = Time::new(1, 4).unwrap();
        let mut child_context = doc.clone();
        child_context.active_composition = Some("nested-roto-source-comp".into());
        let mut roto = crate::roto::new(&child_context, &child_layer_id, 9).unwrap();
        roto.first = 9;
        roto.last = 9;
        roto.seed = 9;
        let (_, identity) = crate::media::analysis_frame(&source_item, child_source_time).unwrap();
        roto.frames.push(crate::roto::Frame {
            frame: 9,
            identity,
            alpha: "nested-roto-alpha".into(),
            segmentation: "nested-roto-segmentation".into(),
            alpha_hash: crate::roto::hash(&alpha_path).unwrap(),
            segmentation_hash: crate::roto::hash(&segmentation_path).unwrap(),
            size: [8, 8],
            revision: roto.revision,
            frozen: true,
            absent: false,
        });
        crate::roto::store(&mut doc, &[roto]).unwrap();

        let composition_id = doc.composition().id.clone();
        let camera_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.camera.is_some())
            .unwrap()
            .id
            .clone();
        doc.composition_mut()
            .layers
            .retain(|layer| layer.id == plane_id || layer.id == camera_id);
        doc.composition_mut().layer_order = vec![camera_id, plane_id.clone()];
        doc.active_composition = Some(composition_id.clone());
        crate::editor::feature(&mut doc, "layer-timing.v1");
        {
            let plane = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == plane_id)
                .unwrap();
            plane.kind = "solid".into();
            plane.source = Some("nested-roto-source-comp".into());
            plane.size = [16., 16.];
            plane.opacity = 0.6;
            plane.timing = Some(LayerTiming {
                start: Time::new(1, 2).unwrap(),
                in_point: Time::new(0, 1).unwrap(),
                out_point: Time::new(2, 1).unwrap(),
            });
            plane.masks.push(crate::document::Mask {
                id: None,
                name: None,
                shape: crate::document::Shape {
                    kind: "ellipse".into(),
                    points: vec![[1., 1.], [15., 15.]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 0.85,
                feather: 0.4,
                feather_y: None,
                expansion: 0.,
            });
            let mut plane_blur = crate::effects::default_effect("blur");
            plane_blur.amount = 1.0;
            plane.effects.push(plane_blur);
            let object = plane.object_transform.as_mut().unwrap();
            object.position = [32., 24., 0.];
            object.rotation = [0.; 3];
            object.scale = [1.; 3];
        }
        crate::editor::feature(&mut doc, "scene-3d.v1");
        crate::editor::feature(&mut doc, "object-transform-3d.v1");
        crate::editor::feature(&mut doc, "shape-masks.v1");

        // Retain a valid authored parent/child link across local source
        // preparation. The hidden child still makes the plane a live 3D
        // parent whose world transform is consumed by another authored layer.
        let (mut doc, child_3d_id) = primitives::add(&doc, "cube").unwrap();
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == child_3d_id)
            .unwrap()
            .visible = false;
        doc = crate::parenting3d::assign(
            &doc,
            &child_3d_id,
            Some(&plane_id),
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        {
            let parent_plane = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == plane_id)
                .unwrap();
            parent_plane.object_transform.as_mut().unwrap().position[0] += 2.;
        }
        let (mut doc, light_id) =
            crate::scene_lights::create(&doc, crate::scene_lights::Kind::Directional).unwrap();
        let passthrough_graph = || {
            let mut graph = crate::node_graph::Graph::default();
            let stack = crate::node_graph::new_node(&graph, "composition_stack");
            let stack_id = stack.id.clone();
            graph.nodes.push(stack);
            let mut output = crate::node_graph::new_node(&graph, "output");
            output.source = Some(stack_id);
            graph.nodes.push(output);
            graph.enabled = true;
            graph
        };
        crate::node_graph::store_for_composition(&mut doc, &composition_id, &passthrough_graph());
        crate::node_graph::store_for_composition(
            &mut doc,
            "nested-roto-source-comp",
            &passthrough_graph(),
        );
        doc.validate().unwrap();
        assert!(crate::node_graph::active(&doc));
        assert!(
            crate::node_graph::get_for_composition(&doc, "nested-roto-source-comp")
                .is_some_and(|graph| graph.enabled)
        );
        assert!(doc
            .composition()
            .layers
            .iter()
            .any(|layer| layer.camera.is_some()));
        assert!(doc
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == light_id));
        assert!(crate::parenting3d::link(&doc, &child_3d_id)
            .is_some_and(|link| link.parent.as_deref() == Some(plane_id.as_str())));

        let time = Time::new(7, 8).unwrap();
        let mut child_cpu_doc = doc.clone();
        child_cpu_doc.active_composition = Some("nested-roto-source-comp".into());
        let child_layer = child_cpu_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == child_layer_id)
            .unwrap();
        let (roto_frame, roto_finish) = crate::roto::layer_matte_frame(
            &child_cpu_doc,
            child_layer,
            child_composition_time,
            false,
        )
        .unwrap()
        .expect("nested child frame must resolve the frozen Roto matte");
        let cpu_matte = crate::roto::load(&child_cpu_doc, &roto_frame, &roto_finish).unwrap();
        assert!(cpu_matte.alpha.iter().any(|alpha| *alpha < 0.5));
        let child_cpu = render::at_time_inner(&child_cpu_doc, child_composition_time, 1).unwrap();
        let mut child_without_roto = child_cpu_doc.clone();
        child_without_roto.extensions.remove(crate::roto::EXT);
        child_without_roto
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == child_layer_id)
            .unwrap()
            .effects
            .retain(|effect| effect.kind != "roto_brush");
        let child_without_roto =
            render::at_time_inner(&child_without_roto, child_composition_time, 1).unwrap();
        let roto_delta = child_cpu
            .pixels
            .iter()
            .zip(&child_without_roto.pixels)
            .map(|(with_roto, without_roto)| (with_roto[3] - without_roto[3]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            roto_delta > 0.05,
            "CPU child source omitted its Roto matte: {roto_delta}"
        );
        let mut cpu_plane = vec![[0.; 4]; 64 * 48];
        let plane_layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == plane_id)
            .unwrap();
        crate::scene3d::composite_cpu(&doc, &[plane_layer], time, &mut cpu_plane, 0).unwrap();
        let mut plane_without_blur_doc = doc.clone();
        plane_without_blur_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == plane_id)
            .unwrap()
            .effects
            .retain(|effect| effect.kind != "blur");
        let plane_without_blur_layer = plane_without_blur_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == plane_id)
            .unwrap();
        let mut plane_without_blur = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(
            &plane_without_blur_doc,
            &[plane_without_blur_layer],
            time,
            &mut plane_without_blur,
            0,
        )
        .unwrap();
        let plane_blur_delta = cpu_plane
            .iter()
            .zip(&plane_without_blur)
            .map(|(with_blur, without_blur)| {
                (0..4)
                    .map(|channel| (with_blur[channel] - without_blur[channel]).abs())
                    .fold(0.0f32, f32::max)
            })
            .fold(0.0f32, f32::max);
        assert!(
            plane_blur_delta > 0.002,
            "consumer plane blur was a no-op: max delta {plane_blur_delta}"
        );
        let mut background_doc = doc.clone();
        background_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == plane_id)
            .unwrap()
            .visible = false;
        let cpu_background = render::at_time_inner(&background_doc, time, 0).unwrap();
        assert!(crate::roto::cpu_finish_reference_calls() > 0);
        let cpu_pixel_work = crate::media::cpu_image_raster_pixel_counters();
        assert!(cpu_pixel_work.channel_conversion_pixels > 0);
        let cpu_path_work = render::cpu_pixel_path_counters();
        assert!(cpu_path_work.reference_render_calls > 0);
        let expected: Vec<[f32; 4]> = cpu_plane
            .iter()
            .zip(&cpu_background.pixels)
            .map(|(plane, background)| {
                let keep = 1. - plane[3];
                [
                    plane[0] + background[0] * keep,
                    plane[1] + background[1] * keep,
                    plane[2] + background[2] * keep,
                    plane[3] + background[3] * keep,
                ]
            })
            .collect();
        render::reset_cpu_pixel_path_counters();
        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        crate::roto::reset_cpu_finish_reference_calls();
        let original_document = serde_json::to_vec(&doc).unwrap();
        let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("nested 2D Roto source must render on the resident plane path")
            .readback_image()
            .unwrap();
        assert_eq!(serde_json::to_vec(&doc).unwrap(), original_document);
        assert_eq!((actual.width, actual.height, actual.time), (64, 48, time));
        assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.05));
        let mut max_delta = 0.0f32;
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected).enumerate() {
            for channel in 0..4 {
                let delta = (actual[channel] - expected[channel]).abs();
                max_delta = max_delta.max(delta);
                assert!(
                    delta < 0.012,
                    "pixel {index}, channel {channel}: GPU {} != CPU {} (delta {delta})",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        assert!(max_delta < 0.012, "full-scene parity max delta {max_delta}");
        assert_eq!(
            crate::render::cpu_pixel_path_counters(),
            crate::render::CpuPixelPathCounters::default()
        );
        let pixel_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(pixel_work.thumbnail_pixels, 0);
        assert_eq!(pixel_work.channel_conversion_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        assert_eq!(crate::roto::cpu_finish_reference_calls(), 0);
        crate::plugin_api::configure_external_effects(&empty_plugin_root, Default::default())
            .unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires native GPU; exercises resident refraction through interleaved Timeline scene groups"]
    fn native_timeline_transmission_preserves_separated_groups_regression() -> crate::Result<()> {
        use crate::{document::Time, editor, lighting, primitives, render};

        let time = Time::new(0, 1)?;
        let mut violations = Vec::new();
        for bpc in [8, 16, 32] {
            let mut feature_outputs = Vec::new();
            for screen_refraction in [false, true] {
                let mut doc = editor::blank();
                doc.composition_mut().width = 40;
                doc.composition_mut().height = 32;

                let (doc, first_cube) = primitives::add(&doc, "cube")?;
                let middle_source = format!("transmission-middle-{bpc}");
                let mut with_middle = doc;
                with_middle.assets.push(crate::document::ProjectItem {
                    path_geometry: None,
                    primitive: None,
                    shape: None,
                    path: None,
                    duration: None,
                    id: middle_source.clone(),
                    name: "Fractional timeline interlude".into(),
                    kind: "solid".into(),
                    size: [40.0, 32.0],
                    color_linear: [0.08, 0.62, 0.24, 0.42],
                });
                let (_, crate::session::Command::ReplaceDocument { document }) =
                    editor::instance(&with_middle, &middle_source)?
                else {
                    unreachable!()
                };
                let mut doc = document;
                let middle_layer = doc.composition().layers.last().unwrap().id.clone();
                let (next, second_cube) = primitives::add(&doc, "cube")?;
                doc = next;
                doc = crate::scene3d::add_camera(&doc)?.0;

                doc.composition_mut().width = 40;
                doc.composition_mut().height = 32;
                crate::precision::set(&mut doc, bpc)?;

                let base_layer = doc
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == "solid-blue")
                    .map(|layer| layer.id.clone())
                    .unwrap();
                for (layer_id, ior, position) in [
                    (&first_cube, 1.0, [13.0, 16.0, 0.0]),
                    (&second_cube, 2.7, [27.0, 16.0, 0.0]),
                ] {
                    let mut surface = lighting::surface(&doc, layer_id).unwrap();
                    surface.enabled = true;
                    surface.transmission = 0.9;
                    surface.ior = ior;
                    lighting::set(&mut doc, layer_id, surface, Default::default())?;
                    let layer = doc
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|layer| &layer.id == layer_id)
                        .unwrap();
                    layer.size = [20.0, 20.0];
                    layer.object_transform.as_mut().unwrap().position = position;
                }
                if screen_refraction {
                    editor::feature(&mut doc, "screen-refraction.v1");
                } else {
                    doc.required_features
                        .retain(|feature| feature != "screen-refraction.v1");
                }
                let middle = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == middle_layer)
                    .unwrap();
                middle.position = [0.0, 0.0];
                middle.size = [40.0, 32.0];
                middle.opacity = 0.42;
                middle.blend = "normal".into();
                middle.effects.clear();
                if let Some(base) = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == base_layer)
                {
                    base.size = [40.0, 32.0];
                    base.position = [0.0, 0.0];
                }
                let mut ordered = doc
                    .composition()
                    .layers
                    .iter()
                    .filter(|layer| layer.camera.is_some() || layer.light.is_some())
                    .map(|layer| layer.id.clone())
                    .collect::<Vec<_>>();
                ordered.extend([
                    base_layer,
                    first_cube.clone(),
                    middle_layer.clone(),
                    second_cube.clone(),
                ]);
                doc.composition_mut().layer_order = ordered;
                doc.validate()?;

                super::take_cpu_transmission_background_pixels();
                if screen_refraction && bpc == 32 {
                    crate::gpu_scene::set_scene_trace_pixel(19, 11);
                }
                let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)?;
                if screen_refraction && bpc == 32 {
                    let trace = crate::gpu_scene::take_scene_trace()
                        .expect("separated Timeline scene sample trace returned");
                    for sample in 0..64 {
                        let base = sample * crate::gpu_scene::SCENE_TRACE_WORDS_PER_SAMPLE;
                        if trace[base + 151] as usize != sample || trace[base + 97] == 0 {
                            continue;
                        }
                        let value = |index: usize| f32::from_bits(trace[base + index]);
                        let sample_count = trace[base + 150] as usize;
                        let offset = match sample_count {
                            4 => [
                                0.25 + 0.5 * (sample % 2) as f32,
                                0.25 + 0.5 * (sample / 2) as f32,
                            ],
                            16 => [
                                0.125 + 0.25 * (sample % 4) as f32,
                                0.125 + 0.25 * (sample / 4) as f32,
                            ],
                            64 => [
                                0.0625 + 0.125 * (sample % 8) as f32,
                                0.0625 + 0.125 * (sample / 8) as f32,
                            ],
                            _ => [0.5, 0.5],
                        };
                        eprintln!(
                            "separated-transmission GPU sample={} triangle={} depth={} screen_point={:?} world_point={:?} lighting_normal={:?} refraction_normal={:?} ior={} sampled_background={:?}",
                            sample,
                            trace[base + 2],
                            value(7),
                            [19.0 + offset[0], 11.0 + offset[1]],
                            [8, 9, 10].map(value),
                            [14, 15, 16].map(value),
                            [147, 148, 149].map(value),
                            value(36),
                            [143, 144, 145, 146].map(value),
                        );
                    }
                }
                assert_eq!(super::take_cpu_transmission_background_pixels(), 0);
                // Deliberately postpone readback until both scene groups and the
                // intervening 2D blend have been submitted to the shared queue.
                let actual = actual.readback_image()?;
                if screen_refraction && bpc == 32 {
                    super::set_cpu_transmission_trace_pixel(19, 11);
                }
                let expected = render::at_time(&doc, time)?;
                if screen_refraction && bpc == 32 {
                    let cpu_trace = super::take_cpu_transmission_trace();
                    for record in cpu_trace
                        .iter()
                        .filter(|record| record.layer_id == second_cube)
                    {
                        eprintln!(
                            "separated-transmission CPU sample={} face={} depth={} screen={:?} normal={:?} ior={} sample_position={:?} sampled_background={:?} transmitted={:?}",
                            record.sample,
                            record.face_index,
                            record.depth,
                            record.screen_point,
                            record.normal,
                            record.ior,
                            record.sample_position,
                            record.sampled_background,
                            record.transmitted_rgb,
                        );
                    }
                    let sample_index = 11 * 40 + 19;
                    let render_stage = |label: &str, hidden: &[String]| -> crate::Result<()> {
                        let mut stage_doc = doc.clone();
                        for layer in &mut stage_doc.composition_mut().layers {
                            if hidden.iter().any(|id| id == &layer.id) {
                                layer.opacity = 0.0;
                            }
                        }
                        let _ = super::take_cpu_transmission_background_pixels();
                        crate::gpu_scene::set_scene_trace_pixel(19, 11);
                        let stage_gpu_frame =
                            render::at_time_gpu_cancelable(&stage_doc, time, &|| false)?;
                        let trace = crate::gpu_scene::take_scene_trace()
                            .expect("intermediate Timeline scene trace returned");
                        assert_eq!(super::take_cpu_transmission_background_pixels(), 0);
                        let stage_gpu = stage_gpu_frame.readback_image()?;
                        let stage_cpu = render::at_time(&stage_doc, time)?;
                        let max_delta = stage_gpu
                            .pixels
                            .iter()
                            .zip(&stage_cpu.pixels)
                            .flat_map(|(gpu, cpu)| gpu.iter().zip(cpu).map(|(a, b)| (a - b).abs()))
                            .fold(0.0f32, f32::max);
                        let channel = |index: usize| f32::from_bits(trace[index]);
                        eprintln!(
                            "separated-transmission stage={label} bpc=32 max_delta={max_delta} gpu_pixel={:?} cpu_pixel={:?} trace_background={:?} alpha={} position={:?} normal={:?}",
                            stage_gpu.pixels[sample_index],
                            stage_cpu.pixels[sample_index],
                            [143, 144, 145].map(channel),
                            channel(146),
                            [8, 9, 10].map(channel),
                            [14, 15, 16].map(channel),
                        );
                        Ok(())
                    };
                    render_stage(
                        "first-group-before-interlude",
                        &[middle_layer.clone(), second_cube.clone()],
                    )?;
                    render_stage(
                        "after-interlude-before-second-group",
                        std::slice::from_ref(&second_cube),
                    )?;
                    render_stage(
                        "second-group-without-first-group",
                        std::slice::from_ref(&first_cube),
                    )?;
                }
                let (max_delta, mean_delta, max_code_delta, max_sample) = actual
                    .pixels
                    .iter()
                    .zip(&expected.pixels)
                    .enumerate()
                    .flat_map(|(index, (gpu, cpu))| {
                        gpu.iter()
                            .zip(cpu)
                            .enumerate()
                            .map(move |(channel, (a, b))| {
                                let levels = if bpc == 8 {
                                    255.0
                                } else if bpc == 16 {
                                    65535.0
                                } else {
                                    1.0
                                };
                                (
                                    (a - b).abs(),
                                    ((a * levels).round() - (b * levels).round()).abs(),
                                    (index, channel, *a, *b),
                                )
                            })
                    })
                    .fold(
                        (0.0f32, 0.0f64, 0.0f32, (0, 0, 0.0, 0.0)),
                        |(max, sum, max_code, max_sample), (delta, code_delta, sample)| {
                            (
                                max.max(delta),
                                sum + f64::from(delta),
                                max_code.max(code_delta),
                                if delta > max { sample } else { max_sample },
                            )
                        },
                    );
                let mean_delta = mean_delta / (actual.pixels.len() * 4) as f64;
                eprintln!(
                    "timeline-transmission bpc={bpc} feature={screen_refraction} max_delta={max_delta} mean_delta={mean_delta} max_code_delta={max_code_delta} max_pixel=({},{}):channel{} gpu={} cpu={} hdr={}",
                    max_sample.0 % 40,
                    max_sample.0 / 40,
                    max_sample.1,
                    max_sample.2,
                    max_sample.3,
                    crate::precision::hdr(&doc)
                );
                if bpc == 32 {
                    if max_delta > 3e-6 {
                        violations.push(format!(
                            "32-bit feature={screen_refraction} delta {max_delta}"
                        ));
                    }
                } else {
                    if max_code_delta > 1.0 {
                        violations.push(format!(
                            "{bpc}-bit feature={screen_refraction} code delta {max_code_delta}"
                        ));
                    }
                }
                assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
                assert!(actual.pixels.iter().all(|pixel| {
                    pixel.iter().all(|channel| channel.is_finite())
                        && (pixel[3] != 0.0
                            || pixel[..3].iter().all(|channel| channel.abs() <= 3e-6))
                }));
                feature_outputs.push(actual.pixels);
            }
            let feature_delta = feature_outputs[0]
                .iter()
                .zip(&feature_outputs[1])
                .flat_map(|(off, on)| off.iter().zip(on))
                .map(|(off, on)| (off - on).abs())
                .fold(0.0f32, f32::max);
            eprintln!("timeline-transmission bpc={bpc} feature_ab_max_delta={feature_delta}");
            if feature_delta <= 1e-5 {
                violations.push(format!("{bpc}-bit feature A/B delta {feature_delta}"));
            }
        }
        assert!(
            violations.is_empty(),
            "Timeline transmission acceptance violations: {violations:?}"
        );
        Ok(())
    }

    #[test]
    fn screen_refraction_is_bounded_and_respects_surface_orientation() {
        let background = vec![
            [0., 0., 0., 1.],
            [1., 0., 0., 1.],
            [0., 1., 0., 1.],
            [0., 0., 1., 1.],
        ];
        let flat = screen_refraction(&background, 2, 2, 0., 0., [0., 0., 1.], 1.5).unwrap();
        assert_eq!(flat, [0., 0., 0.]);
        let bent = screen_refraction(&background, 2, 2, 0.5, 0., [1., 0., 0.], 1.01).unwrap();
        assert!(bent[0] > 0. && bent[0] < 1.);
        assert!(bent
            .iter()
            .all(|value| value.is_finite() && (0. ..=1.).contains(value)));
        assert!(screen_refraction(&[[0.; 4]], 1, 1, 0., 0., [1., 0., 0.], 1.5).is_none());
    }

    #[test]
    #[ignore = "requires native GPU; checks Source::None unlit solid color, alpha, and Surface controls"]
    fn native_unlit_source_none_solid_preserves_authored_color_and_alpha() -> crate::Result<()> {
        use crate::{document::Time, editor, lighting, render, scene3d};

        let time = Time::new(0, 1)?;
        let expected_rgb = [0.2f32, 0.4, 0.8];
        for source_alpha in [0.0f64, 0.4, 1.0] {
            let mut doc = editor::blank();
            doc.composition_mut().width = 40;
            doc.composition_mut().height = 32;
            let blank_background = render::at_time(&doc, time)?;
            doc.assets.push(crate::document::ProjectItem {
                path_geometry: None,
                primitive: None,
                shape: None,
                path: None,
                duration: None,
                id: "source-none-solid-color-alpha".into(),
                name: "Source-less solid color and alpha".into(),
                kind: "solid".into(),
                size: [24.0, 16.0],
                color_linear: [0.2, 0.4, 0.8, source_alpha],
            });
            let (_, crate::session::Command::ReplaceDocument { document }) =
                editor::instance(&doc, "source-none-solid-color-alpha")?
            else {
                unreachable!()
            };
            doc = document;
            let layer_id = doc.composition().layers.last().unwrap().id.clone();
            let layer = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            layer.source = None;
            layer.opacity = 0.5;
            doc.validate()?;
            let two_d = render::at_time(&doc, time)?;
            let center = 16 * two_d.width as usize + 20;
            let alpha = (source_alpha * 0.5) as f32;
            let authored = [
                expected_rgb[0] * alpha + blank_background.pixels[center][0] * (1.0 - alpha),
                expected_rgb[1] * alpha + blank_background.pixels[center][1] * (1.0 - alpha),
                expected_rgb[2] * alpha + blank_background.pixels[center][2] * (1.0 - alpha),
                alpha + blank_background.pixels[center][3] * (1.0 - alpha),
            ];
            for (channel, (&actual, expected)) in
                two_d.pixels[center].iter().zip(authored.iter()).enumerate()
            {
                assert!(
                    (actual - expected).abs() < 0.002,
                    "2D Source::None solid alpha {source_alpha}, channel {channel}: {actual} != {expected}"
                );
            }

            let (with_camera, _) = scene3d::add_camera(&doc)?;
            let scene_doc = scene3d::toggle(&with_camera, std::slice::from_ref(&layer_id), true)?;
            for attach_unused_surface in [false, true] {
                let mut controlled_doc = scene_doc.clone();
                if attach_unused_surface {
                    let surface = lighting::Surface {
                        enabled: false,
                        color: [0.95, 0.1, 0.1],
                        ..Default::default()
                    };
                    lighting::set(&mut controlled_doc, &layer_id, surface, Default::default())?;
                    controlled_doc.validate()?;
                }
                let selected_layer = controlled_doc
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == layer_id)
                    .unwrap();
                let mut cpu_pixels = vec![
                    [0.0; 4];
                    controlled_doc.composition().width as usize
                        * controlled_doc.composition().height as usize
                ];
                scene3d::composite_cpu(
                    &controlled_doc,
                    &[selected_layer],
                    time,
                    &mut cpu_pixels,
                    0,
                )?;
                let direct_gpu =
                    scene3d::render_gpu_frame_depth(&controlled_doc, &[selected_layer], time, 0)?
                        .readback_image()?;
                for (index, (gpu, cpu)) in direct_gpu.pixels.iter().zip(&cpu_pixels).enumerate() {
                    for channel in 0..4 {
                        assert!(
                            (gpu[channel] - cpu[channel]).abs() < 0.006,
                            "Source::None solid alpha {source_alpha}, unused Surface {attach_unused_surface}, pixel {index}, channel {channel}: GPU {} != CPU {}",
                            gpu[channel],
                            cpu[channel]
                        );
                    }
                }
                crate::media::reset_cpu_image_raster_pixel_counters();
                let actual = render::at_time_gpu_cancelable(&controlled_doc, time, &|| false)?
                    .readback_image()?;
                let work = crate::media::cpu_image_raster_pixel_counters();
                assert_eq!(work.thumbnail_pixels, 0);
                assert_eq!(work.channel_conversion_pixels, 0);
                assert_eq!(work.high_depth_transfer_pixels, 0);
                assert_eq!(actual.pixels.len(), two_d.pixels.len());
                for channel in 0..4 {
                    assert!(
                        (actual.pixels[center][channel] - two_d.pixels[center][channel]).abs()
                            < 0.012,
                        "default-camera Source::None solid alpha {source_alpha}, unused Surface {attach_unused_surface}, channel {channel}: GPU {} != 2D {}",
                        actual.pixels[center][channel],
                        two_d.pixels[center][channel]
                    );
                }
            }
        }

        // Enabled Surface remains on the lit path and must still agree with
        // the independent CPU scene compositor.
        let mut lit_doc = editor::blank();
        lit_doc.composition_mut().width = 40;
        lit_doc.composition_mut().height = 32;
        lit_doc.assets.push(crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: None,
            duration: None,
            id: "source-none-solid-lit-control".into(),
            name: "Source-less solid lit control".into(),
            kind: "solid".into(),
            size: [24.0, 16.0],
            color_linear: [0.2, 0.4, 0.8, 1.0],
        });
        let (_, crate::session::Command::ReplaceDocument { document }) =
            editor::instance(&lit_doc, "source-none-solid-lit-control")?
        else {
            unreachable!()
        };
        lit_doc = document;
        let layer_id = lit_doc.composition().layers.last().unwrap().id.clone();
        lit_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source = None;
        let (lit_doc, _) = scene3d::add_camera(&lit_doc)?;
        let mut lit_doc = scene3d::toggle(&lit_doc, std::slice::from_ref(&layer_id), true)?;
        let surface = lighting::Surface {
            enabled: true,
            color: [0.9, 0.15, 0.1],
            ..Default::default()
        };
        lighting::set(&mut lit_doc, &layer_id, surface, Default::default())?;
        lit_doc.validate()?;
        let layer = lit_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut cpu_pixels = vec![[0.0; 4]; 40 * 32];
        scene3d::composite_cpu(&lit_doc, &[layer], time, &mut cpu_pixels, 0)?;
        let gpu = scene3d::render_gpu_frame_depth(&lit_doc, &[layer], time, 0)?.readback_image()?;
        for (index, (actual, expected)) in gpu.pixels.iter().zip(&cpu_pixels).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.012,
                    "enabled lit Surface control pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn preview_wireframe_clip_marks_only_original_edges(){let (faces,n)=clip_face_near([[0.,0.,-1.],[1.,0.,-1.],[0.,1.,1.]],0.);assert_eq!(n,2);assert_eq!(original_edge_mask(FACE_IDENTITY),7);let masks=faces.map(original_edge_mask);assert_eq!(masks.iter().map(|m|m.count_ones()).sum::<u32>(),3,"three surviving source edges, no fan diagonal or clip edge");}

#[cfg(any(test,afs_atlas_qualification))]
#[cfg_attr(test,test)]
#[cfg_attr(test,ignore="Exclusive native optical atlas exact tint/strength resource identity and raw parity")]
pub fn actual_optical_atlas_exact_resource_reuse_keeps_roles_and_draw_mapping(){
    use crate::gpu_mesh_textures::{self,Interpretation};
    use std::sync::Arc;
    let make=|value:u8,role:Interpretation|{
        let img=image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(8,8,image::Rgba([value,value,value,255])));
        let decoded=crate::gpu_media::DecodedRaster::from_dynamic_image(&img,true).unwrap();
        Arc::new(gpu_mesh_textures::upload_decoded(&decoded,role,false).unwrap())
    };
    let tint=make(128,Interpretation::Color);
    let strength=make(128,Interpretation::NumericData);
    let other=make(64,Interpretation::NumericData);
    let mut cache=crate::gpu_material_maps::SceneMergeCache::default();
    let pack=cache.merge_optical(Some(tint.clone()),Some(strength.clone()),false,&||false).unwrap();
    let repeat=cache.merge_optical(Some(tint.clone()),Some(strength.clone()),false,&||false).unwrap();
    assert!(Arc::ptr_eq(&pack,&repeat));
    let legacy=crate::gpu_material_maps::merge_subsurface(Some(tint.clone()),Some(strength.clone()),false,&||false).unwrap();
    let raw=pack.readback_level(0).unwrap();assert_eq!(raw,legacy.readback_level(0).unwrap());
    for p in &raw{
        assert!((p[0]-0.21586052).abs()<0.00002&&(p[1]-p[0]).abs()<0.00002&&(p[2]-p[0]).abs()<0.00002);
        assert!((p[3]-0.50196081).abs()<0.00002);
    }
    let changed=cache.merge_optical(Some(tint.clone()),Some(other.clone()),false,&||false).unwrap();
    assert!(!Arc::ptr_eq(&pack,&changed));assert_ne!(raw,changed.readback_level(0).unwrap());
    assert!(cache.merge_optical(Some(strength.clone()),Some(tint.clone()),false,&||false).is_err(),"incompatible raw/color roles refused even on cache probes");
    let scalar_only=cache.merge_optical(None,Some(strength.clone()),false,&||false).unwrap();
    let numeric=cache.merge([None,None,None,Some(strength.clone())],[1.;4],false,false,&||false).unwrap();
    assert!(!Arc::ptr_eq(&scalar_only,&numeric),"equal values cannot alias optical and numeric interpretation routes");
    let mipped=cache.merge_optical(Some(tint.clone()),Some(strength.clone()),true,&||false).unwrap();
    assert!(!Arc::ptr_eq(&pack,&mipped));
    let mut a=crate::lighting::Surface::default();a.subsurface=0.3;a.scatter_radius=[15.,20.,25.];
    let mut b=a.clone();b.subsurface=0.8;b.scatter_radius=[35.,45.,55.];b.mapping.address=crate::mesh_texture::Address::Repeat;b.mapping.scale=[3.,2.];
    let mut atlas=ResidentAtlasIdentity::default();let mut len=0;let mut copies=Vec::new();
    let p=atlas.add(&pack,a.mapping.code(),256,&mut len,&mut copies,"optical").unwrap();
    let r=atlas.add(&repeat,b.mapping.code(),256,&mut len,&mut copies,"optical").unwrap();
    assert_eq!(p[..3],r[..3]);assert_ne!(p[3],r[3]);assert_eq!(copies.len(),1);
    assert_eq!(len,pack.atlas_texel_count());assert_ne!((a.subsurface,a.scatter_radius),(b.subsurface,b.scatter_radius));assert_ne!(a.mapping.scale,b.mapping.scale);
    let z=atlas.add(&changed,a.mapping.code(),256,&mut len,&mut copies,"optical").unwrap();assert_ne!(p[0],z[0]);
    // unchanged actual cap and refusal scoped independently from reused ID.
    let n=len;assert!(atlas.add(&mipped,a.mapping.code(),n,&mut len,&mut copies,"optical").is_err());assert_eq!(len,n);
    eprintln!("native exact SSS RGB linear {:.8}, raw A {:.8}, shared identity storage with independent optical mapping/scatter controls; altered role/mip/strength distinct",raw[0][0],raw[0][3]);
}

#[cfg(any(test,afs_atlas_qualification))]
pub mod pressure_background_scope_tests {
    use super::*;
    fn fixture()->(Document,String,String){
        let mut d=crate::editor::blank();let co=d.composition_mut();co.width=160;co.height=96;
        let sky=crate::creative::solid("pressure-sky".into(),"Sky".into(),[160.,96.],[0.,0.],[0.1,0.2,0.3,1.],None);
        co.layers.insert(0,sky);co.layer_order.insert(0,"pressure-sky".into());
        crate::editor::feature(&mut d,"transform-2d.v1");
        let (d,opaque)=crate::primitives::add(&d,"cube").unwrap();
        let (mut d,glass)=crate::primitives::add(&d,"cube").unwrap();
        for l in &mut d.composition_mut().layers {
            if l.id==opaque||l.id==glass{
                let tr=l.object_transform.as_mut().unwrap();tr.position=if l.id==opaque{[72.,48.,0.]}else{[108.,48.,10.]};tr.scale=[0.2;3];
                if l.id==glass{l.visible=false;}
            }
        }
        crate::lighting::set(&mut d,&glass,crate::lighting::Surface{model:crate::lighting::Model::MetallicRoughness,transmission:0.8,..Default::default()},Default::default()).unwrap();
        d.validate().unwrap();(d,opaque,glass)
    }
    #[cfg_attr(test,test)]
    pub fn staged_background_scope_ignores_hidden_marker_not_emitted_instance(){
        let (mut d,opaque,glass)=fixture();let time=Time::new(0,1).unwrap();
        let check=|d:&Document,only:&str|{
            let layers:Vec<_>=d.composition().layers.iter().filter(|l|l.id==only).collect();
            let draws=crate::mograph3d::draws(d,&layers,time,&||false).unwrap();
            staged_background_has_transmitting_draw(d,&draws,time)
        };
        assert!(d.required_features.contains(&"screen-refraction.v1".to_owned()));
        assert!(!check(&d,&opaque));assert!(!check(&d,&glass));
        d.composition_mut().layers.iter_mut().find(|l|l.id==glass).unwrap().visible=true;
        assert!(check(&d,&glass));assert!(!check(&d,&opaque));
    }
    #[cfg_attr(test,test)]
    #[cfg_attr(test,ignore="Exclusive native Metal; actual dormant screen-refraction marker with retained GPU background")]
    pub fn actual_staged_background_dormant_refraction_raw_exact_active_refuses(){
        let(mut d,_opaque,glass)=fixture();let time=Time::new(0,1).unwrap();
        let render=|d:&Document|crate::render::at_time_gpu_preview_cancelable(d,time,1,&||false).and_then(|x|x.readback_image());
        let baseline=render(&d).unwrap();
        struct Restore;impl Drop for Restore{fn drop(&mut self){crate::gpu_atlas_address::set_automatic_staged_atlas(false);}}
        crate::gpu_atlas_address::set_automatic_staged_atlas(true);let restore=Restore;
        let profile=crate::profile_capture::begin();let staged=render(&d).unwrap();let report=profile.finish_report();
        assert!(report.counters.iter().any(|x|x.label=="3D staged exact retained background admission"&&x.sum>0));
        assert!(baseline.pixels.iter().zip(&staged.pixels).all(|(x,y)|x.iter().zip(y).all(|(a,b)|a.to_bits()==b.to_bits())));
        d.composition_mut().layers.iter_mut().find(|l|l.id==glass).unwrap().visible=true;
        assert!(render(&d).is_err(),"Active transmitting background must remain unqualified for staging");
        drop(restore);assert_ne!(render(&d).unwrap().pixels,baseline.pixels,"real glass still renders normally");
    }
}

#[cfg(afs_material_prep_qualification)]
pub fn staged_collection_emission_cpu_identity_oracle(path:&std::path::Path){
    let mut d=crate::storage::open(path).unwrap();d.active_composition=Some("comp-001".into());let time=Time::new(0,1).unwrap();
    {
        let _scope=crate::workflows::begin_material_preparation_scope(&d);
        let b=crate::workflows::read_material_book(&d).unwrap();let w=b.workflows.iter().find(|w|w.id=="hero-family-collection").unwrap();
        let mut hits=0;
        for family in ["slab","step","slim"]{
            let layer=d.composition().layers.iter().find(|l|l.id==format!("family-{family}")).unwrap();
            let asset=d.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap();
            let m=w.nodes.iter().find(|n|n.id==format!("material-{family}")).unwrap();let s=crate::workflows::material_surface(&d,w,m).unwrap();
            let k=staged_emission_key(&d,&m.id,layer,asset,&s,time).expect("actual collection direct still emission tier");
            assert_eq!(k.files.len(),2);assert!(staged_emission_key(&d,&m.id,layer,asset,&s,Time::new(1,24).unwrap()).unwrap()!=k);
            let mut altered=s.clone();altered.maps.displacement=0.01;assert!(staged_emission_key(&d,&m.id,layer,asset,&altered,time).is_none());
            let mut altered=s.clone();altered.transmission=0.1;assert!(staged_emission_key(&d,&m.id,layer,asset,&altered,time).is_none());
            let mut altered=s.clone();altered.maps.workflow.insert(crate::lighting::EMISSION_MASK_ROLE.into(),"workflow:v2:invalid".into());assert!(staged_emission_key(&d,&m.id,layer,asset,&altered,time).is_none());
            let mut altered=s.clone();altered.maps.workflow.insert("Normal".into(),altered.maps.workflow[crate::lighting::EMISSION_MASK_ROLE].clone());assert!(staged_emission_key(&d,&m.id,layer,asset,&altered,time).is_none());
            hits+=1;
        }
        assert_eq!(hits,3);
    }
    // Replace a source in a disposable document, not the original media.
    let b=crate::workflows::read(&d).unwrap();let w=b.workflows.iter().find(|w|w.id=="hero-family-collection").unwrap();let n=w.nodes.iter().find(|n|n.id=="material-slab").unwrap();let s=crate::workflows::material_surface(&d,w,n).unwrap();
    let dir=std::env::temp_dir().join(format!("af-atlas-replay-witness-{}",std::process::id()));std::fs::create_dir_all(&dir).unwrap();let file=dir.join("replacement.png");image::RgbaImage::from_pixel(8,8,image::Rgba([12,15,20,255])).save(&file).unwrap();
    d.assets.iter_mut().find(|a|Some(&a.id)==s.texture.as_ref()).unwrap().path=Some(file.to_string_lossy().into_owned());
    let _scope=crate::workflows::begin_material_preparation_scope(&d);
    let layer=d.composition().layers.iter().find(|l|l.id=="family-slab").unwrap();let asset=d.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap();let key=staged_emission_key(&d,&n.id,layer,asset,&s,time).unwrap();
    image::RgbaImage::from_pixel(12,8,image::Rgba([24,30,40,255])).save(&file).unwrap();let changed=staged_emission_key(&d,&n.id,layer,asset,&s,time).unwrap();assert!(key!=changed);
    std::fs::remove_dir_all(dir).unwrap();
    println!("3 real Collection material providers certified; time, source replacement, unsafe maps/optics and invalid workflow rejected");
}
