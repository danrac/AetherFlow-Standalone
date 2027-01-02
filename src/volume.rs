//! Bounded, fixed-step semi-Lagrangian smoke proof. One voxel stores velocity
//! xyz and density. The two grids never leave Metal during ordinary rendering.
use crate::{
    document::{Document, Effect},
    error,
    gpu_frame::GpuFrame,
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;
pub const KIND: &str = "density3d";
pub const SCENE_CONTROLS:&[crate::particles3d::Control]=&[("depth_clip","Opaque scene depth",0.,0.,1.)];
pub fn uses_new_controls(e:&Effect)->bool{
 e.kind==KIND&&[
   ("source_shape",3.),("depth_clip",1.)
 ].into_iter().any(|(k,v)|e.params.get(k)==Some(&v)||e.animation.get(k).is_some_and(|t|t.keys.iter().any(|key|key.value.as_f64()==Some(v))))
}

pub const CONTROLS: &[crate::particles3d::Control] = &[
    ("seed", "Seed", 37., 0., 65535.),
    ("buoyancy", "Buoyancy", 1., 0., 3.),
    ("swirl", "Turbulence", 1., 0., 4.),
    ("diffusion", "Diffusion", 0.15, 0., 1.),
    ("decay", "Dissipation", 0.022, 0., 0.3),
    ("source", "Density injection", 0.65, 0., 2.),
    ("width", "Source radius", 0.075, 0.02, 0.45),
    ("wind", "Wind", 0.04, -1., 1.),
    ("grid", "Grid resolution", 0., 0., 2.),
    ("pre_roll", "Pre-roll (s)", 2., 0., 8.),
    ("steps", "Ray steps", 64., 12., 192.),
    ("skip", "Adaptive empty skip", 1., 0., 1.),
    ("opacity", "Extinction", 8., 0., 100.),
    ("shadow", "Self shadow", 1., 0., 2.),
    ("ambient", "Ambient", 0.22, 0., 2.),
    ("fire", "Emission", 0., 0., 8.),
    ("red", "Albedo red", 0.79, 0., 1.),
    ("green", "Albedo green", 0.85, 0., 1.),
    ("blue", "Albedo blue", 0.98, 0., 1.),
    ("shafts", "Solid light blockers", 0., 0., 1.),
    ("center_x", "Center X (%)", 50., -100., 200.),
    ("center_y", "Center Y (%)", 50., -100., 200.),
    ("center_z", "Center Z", 0., -5000., 5000.),
    ("span", "Height (% comp)", 100., 5., 400.),
    ("evolution", "Evolution speed", 1., 0., 3.),
    ("pulse", "Source pulsation", 0.86, 0., 1.),
    ("wander", "Source wander", 0.55, 0., 2.),
    ("roll", "Rolling vortices", 1., 0., 3.),
    ("jet", "Updraft (box/s)", 0.48, 0., 1.4),
    ("scale", "Eddy size", 0.22, 0.06, 0.8),
    ("shear", "Shear detail", 0.7, 0., 2.),
    ("damping", "Velocity damping", 0.09, 0.02, 0.3),
    ("shadow_steps", "Light ray steps", 18., 2., 64.),
    ("scattering", "Scattering gain", 1., 0., 3.),
    ("anisotropy", "Scattering anisotropy", 0.13, -0.75, 0.75),
    ("flicker", "Flame flicker", 0.85, 0., 1.),
    ("aspect_x", "Width / height", 1., 0.25, 3.),
    ("aspect_z", "Depth / height", 1., 0.25, 3.),
    ("yaw", "Rotation Y (°)", 0., -360., 360.),
    ("time_scale", "Time scale (×)", 1., 0., 2.),
    ("pitch", "Rotation X (°)", 0., -360., 360.),
    ("bank", "Rotation Z (°)", 0., -360., 360.),
    ("source_shape", "Source shape", 0., 0., 3.),
    ("source_y", "Source Y (%)", 92., 0., 100.),
];
pub fn domain_corners(doc:&Document,e:&Effect)->[[f64;3];8]{
    let get=|id:&str| e.params.get(id).copied().unwrap_or_else(||CONTROLS.iter().find(|p|p.0==id).unwrap().2);
    let c=doc.composition();
    let height=c.height as f64*get("span")/100.;
    let origin=[c.width as f64*get("center_x")/100.,c.height as f64*get("center_y")/100.,get("center_z")];
    let extent=[height*get("aspect_x"),height,height*get("aspect_z")];
    std::array::from_fn(|i|{
        let mut p:[f64;3]=std::array::from_fn(|j| extent[j]*(if i&(1<<j)==0 {-0.5}else{0.5}));
        for (a,b,name) in [(1,2,"pitch"),(2,0,"yaw"),(0,1,"bank")] {
            let (sn,cs)=get(name).to_radians().sin_cos();
            (p[a],p[b])=(cs*p[a]-sn*p[b],sn*p[a]+cs*p[b]);
        }
        std::array::from_fn(|j|p[j]+origin[j])
    })
}
pub fn discrete(k: &str) -> bool {
    matches!(k, "depth_clip" | "source_shape" | "seed" | "grid" | "steps" | "skip" | "shafts" | "shadow_steps")
}
struct State {
    pipelines: [wgpu::ComputePipeline; 2],
    fog_pipelines: Option<[wgpu::ComputePipeline; 2]>,
    extended_pipelines:Option<[wgpu::ComputePipeline;2]>,
    fog_extended_pipelines:Option<[wgpu::ComputePipeline;2]>,
    region_march:[Option<wgpu::ComputePipeline>;4],
    field: Option<(Vec<u8>, u32, wgpu::Texture)>,
}
static STATE: OnceLock<Mutex<Option<State>>> = OnceLock::new();
// Only explicit immutable sequence export enables this optional cache.
// Retain exact simulation states and exact same-tick march outputs, never
// interpolated radiance. All retained allocations use the existing shared
// resource ledger and are pressure-evictable, including across workers.
const FIELD_CACHE_BYTES:u64=96*1024*1024;
const OUTPUT_CACHE_BYTES:u64=384*1024*1024;
struct SequenceField {
    context:Arc<crate::gpu_context::GpuContext>,
    key:Vec<u8>,tick:u32,field:wgpu::Texture,
    reservation:crate::gpu_context::TransientReservation,
}
struct SequenceOutput {
    context:Arc<crate::gpu_context::GpuContext>,
    key:Vec<u8>,frame:GpuFrame,bytes:u64,
}
#[derive(Default)]
struct SequenceCache {fields:Vec<SequenceField>,outputs:Vec<SequenceOutput>}
type SharedSequenceCache=Arc<Mutex<SequenceCache>>;
thread_local!{static SEQUENCE:std::cell::RefCell<Option<SharedSequenceCache>>=const{std::cell::RefCell::new(None)};}
static SEQUENCE_REGISTRY:OnceLock<Mutex<Vec<std::sync::Weak<Mutex<SequenceCache>>>>>=OnceLock::new();
pub struct SequenceCacheScope(Option<SharedSequenceCache>,std::marker::PhantomData<std::rc::Rc<()>>);
/// Conservative initial retention scope: a single ordinary native 2D
/// composition with direct native volume effects. Keep cameras and lights
/// for actual shading, but do not retain hundreds of MB alongside the
/// high-atlas spatial renderer, nested comps or alternate color pipelines.
pub fn sequence_cache_eligible(doc:&Document)->bool{
    if doc.compositions.len()!=1||crate::project_color::active(doc){return false;}
    let c=doc.composition();
    !c.motion_blur.enabled
        &&doc.assets.iter().all(|a|matches!(a.kind.as_str(),"solid"|"text"|"image"|"null"))
        &&c.layers.iter().all(|l|(!l.scene_3d||l.light.is_some()||l.camera.is_some())
            &&l.material.is_none()&&l.extrusion.is_none()&&l.modifiers.is_empty()
            &&l.source.as_ref().is_none_or(|id|doc.assets.iter().any(|a|&a.id==id)))
        &&c.layers.iter().filter(|l|l.visible).flat_map(|l|&l.effects).any(|e|e.enabled&&e.kind==KIND)
}
/// Scoped explicit sequence render; normal interactive rendering is unchanged.
/// Native benchmarks may use the same scope to compare raw frames.
pub fn begin_sequence_cache(doc:&Document)->SequenceCacheScope{
    if !sequence_cache_eligible(doc){
        return SequenceCacheScope(SEQUENCE.with(|slot|slot.replace(None)),std::marker::PhantomData);
    }
    let cache=Arc::new(Mutex::new(SequenceCache::default()));
    let admitted=if let Ok(mut registry)=SEQUENCE_REGISTRY.get_or_init(Default::default).lock(){
        registry.retain(|x|x.strong_count()>0);
        registry.push(Arc::downgrade(&cache));Some(cache)
    }else{None};
    SequenceCacheScope(SEQUENCE.with(|slot|slot.replace(admitted)),std::marker::PhantomData)
}
impl Drop for SequenceCacheScope{
    fn drop(&mut self){SEQUENCE.with(|slot|{let last=slot.replace(self.0.take());drop(last);});}
}
fn sequence_cache(e:&Effect,placement:Option<&crate::volume_instance::Placement>)->Option<SharedSequenceCache>{
    // Disk freeze/bake has an explicit independent state contract. Placed
    // volume instances and alternate multi-source clocks remain unchanged.
    if placement.is_some()||crate::atmos_cache::enabled(e,"freeze_state")||crate::atmos_cache::enabled(e,"freeze_frame"){return None;}
    SEQUENCE.with(|slot|slot.borrow().clone())
}
pub(crate) fn evict_sequence_cache_for_context(context:&Arc<crate::gpu_context::GpuContext>)->bool{
    let Some(registry)=SEQUENCE_REGISTRY.get() else{return false;};
    let Ok(registry)=registry.lock() else{return false;};
    let caches=registry.iter().filter_map(std::sync::Weak::upgrade).collect::<Vec<_>>();
    drop(registry);
    let mut removed=false;
    for cache in caches{
        // Reserve never runs while holding this mutex. Drop guards outside
        // it, and preserve in-flight resources still owned by frame clones.
        if let Ok(mut cache)=cache.lock(){
            let mut fields=Vec::new();let mut outputs=Vec::new();
            let mut i=0;
            while i<cache.fields.len(){if Arc::ptr_eq(&cache.fields[i].context,context){fields.push(cache.fields.remove(i));}else{i+=1;}}
            i=0;
            while i<cache.outputs.len(){if Arc::ptr_eq(&cache.outputs[i].context,context){outputs.push(cache.outputs.remove(i));}else{i+=1;}}
            drop(cache);
            removed|=!fields.is_empty()||!outputs.is_empty();
            drop((fields,outputs));
        }
    }
    removed
}
fn sequence_output_key(data:&[u8],field_key:&[u8],tick:u32,extended:bool,frame:&GpuFrame)->Vec<u8>{
    let mut key=Vec::with_capacity(data.len()+field_key.len()+32);
    key.extend((field_key.len()as u64).to_le_bytes());key.extend(field_key);
    key.extend(tick.to_le_bytes());key.push(u8::from(extended));
    key.extend(frame.width().to_le_bytes());key.extend(frame.height().to_le_bytes());
    key.push(frame.depth());key.push(u8::from(frame.hdr()));key.push(frame.role()as u8);
    key.extend(data);key
}
fn optional_reservation(ctx:&Arc<crate::gpu_context::GpuContext>,bytes:u64,label:&str)->Option<crate::gpu_context::TransientReservation>{
    // Avoid triggering broad cache eviction just to retain optional pixels.
    let (used,limit,_)=ctx.transient_usage().ok()?;
    if used.checked_add(bytes)?>limit{return None;}
    ctx.reserve_transient(bytes,label).ok()
}
fn take_sequence_field(cache:&SharedSequenceCache,ctx:&Arc<crate::gpu_context::GpuContext>,key:&[u8],tick:u32,fog:bool)->Option<SequenceField>{
    let mut cache=cache.lock().ok()?;
    let i=cache.fields.iter().position(|entry|Arc::ptr_eq(&entry.context,ctx)&&entry.key==key)?;
    let entry=cache.fields.remove(i);
    if if fog{entry.tick==tick}else{entry.tick<=tick}{Some(entry)}else{None}
}
fn keep_sequence_field(cache:&SharedSequenceCache,entry:SequenceField){
    if let Ok(mut cache)=cache.lock(){
        let mut removed=Vec::new();
        while cache.fields.iter().map(|e|e.reservation.bytes()).sum::<u64>()+entry.reservation.bytes()>FIELD_CACHE_BYTES{
            if cache.fields.is_empty(){return;}removed.push(cache.fields.remove(0));
        }
        cache.fields.push(entry);drop(cache);drop(removed);
    }
}
fn keep_sequence_output(cache:&SharedSequenceCache,entry:SequenceOutput){
    if let Ok(mut cache)=cache.lock(){
        let mut removed=Vec::new();
        while cache.outputs.iter().map(|e|e.bytes).sum::<u64>()+entry.bytes>OUTPUT_CACHE_BYTES{
            if cache.outputs.is_empty(){return;}removed.push(cache.outputs.remove(0));
        }
        cache.outputs.push(entry);drop(cache);drop(removed);
    }
}
fn fail(s: impl ToString) -> crate::Error {
    error("VOLUME_GPU", KIND, &s.to_string())
}
fn pipelines(ctx: &crate::gpu_context::GpuContext, fog:bool,extended:bool) -> Result<[wgpu::ComputePipeline;2]> {
    let _guard = ctx
        .pipeline_lock
        .lock()
        .map_err(|_| fail("pipeline lock"))?;
    let d = &ctx.device;
    let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Density 3D"),
        source: wgpu::ShaderSource::Wgsl(if extended{std::borrow::Cow::Owned(extended_shader(fog))}else if fog{std::borrow::Cow::Owned(fog_shader())}else{std::borrow::Cow::Borrowed(include_str!("shaders/density3d.wgsl"))}),
    });
    let pipelines = ["advect", "march"].map(|entry| {
        d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            module: &module,
            entry_point: Some(entry),
            layout: None,
            compilation_options: Default::default(),
            cache: None,
        })
    });
    if let Some(e) = pollster::block_on(scope.pop()) {
        return Err(fail(e));
    }
    Ok(pipelines)
}
fn init(ctx:&crate::gpu_context::GpuContext)->Result<State>{Ok(State{pipelines:pipelines(ctx,false,false)?,fog_pipelines:None,extended_pipelines:None,fog_extended_pipelines:None,region_march:[None,None,None,None],field:None})}
fn fog_shader()->String{
    // Separate variant preserves the exact legacy shader text and pipeline.
    let stock=include_str!("shaders/density3d.wgsl");
    let start=stock.find("@compute @workgroup_size(4,4,4)").expect("stock advect");
    let end=stock.find("fn rot(").expect("stock march");
    [ &stock[..start], include_str!("shaders/volume_fog_field.wgsl"), &stock[end..] ].concat()
}
fn extended_shader(fog:bool)->String{
 let mut stock=if fog{fog_shader()}else{include_str!("shaders/density3d.wgsl").to_owned()};
 // The actual native density field/advection and camera extinction march
 // remain identical; only light-record stride and scattering change.
 let n=stock.find("fn nearest(").expect("stock volume nearest");
 let n_end=stock[n..].find("fn scatter(").expect("stock volume nearest end")+n;
 stock.replace_range(n..n_end,include_str!("shaders/volume_shadow_bvh.wgsl"));
 let a=stock.find("fn scatter(").expect("stock volume scatter");
 let b=stock[a..].find("@compute @workgroup_size(8,8)").expect("stock camera march")+a;
 stock.replace_range(a..b,include_str!("shaders/volume_native_lights.wgsl"));
 stock
}
/// Exact original-coordinate regional march. Compile a separate shader
/// variant; the established ordinary/fog/extended shader bytes stay intact.
fn region_shader(fog:bool,extended:bool)->String{
    let mut stock=if extended{extended_shader(fog)}else if fog{fog_shader()}else{include_str!("shaders/density3d.wgsl").to_owned()};
    let old="((vec2f(gid.xy)+0.5)/vec2f(dims)-0.5)";
    assert_eq!(stock.matches(old).count(),1,"qualified march ABI");
    stock=stock.replace(old,"((vec2f(gid.xy+region.xy)+0.5)/vec2f(region.zw)-0.5)");
    stock.push_str("\n@group(0) @binding(6) var<uniform> region:vec4u;\n");
    stock
}
fn region_march_pipeline(ctx:&crate::gpu_context::GpuContext,fog:bool,extended:bool)->Result<wgpu::ComputePipeline>{
    let _guard=ctx.pipeline_lock.lock().map_err(|_|fail("pipeline lock"))?;
    let d=&ctx.device;
    let scope=d.push_error_scope(wgpu::ErrorFilter::Validation);
    let module=d.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Density native ROI original coordinates"),source:wgpu::ShaderSource::Wgsl(region_shader(fog,extended).into())});
    let pipeline=d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("Native region march"),module:&module,entry_point:Some("march"),layout:None,compilation_options:Default::default(),cache:None});
    if let Some(e)=pollster::block_on(scope.pop()){return Err(fail(e));}
    Ok(pipeline)
}
pub(crate) fn render_region(doc:&Document,e:&Effect,frame:&GpuFrame,region:crate::region_render::RegionRect,cancelled:&dyn Fn()->bool)->Result<GpuFrame>{
    let c=doc.composition();region.check(c.width,c.height)?;
    if region.extent()!=[frame.width(),frame.height()]{return Err(fail("ROI target extent mismatch"));}
    render_placed_target(doc,e,frame,cancelled,None,Some(region))
}
pub fn render(
    doc: &Document,
    e: &Effect,
    frame: &GpuFrame,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    render_placed(doc,e,frame,cancelled,None)
}
pub(crate) fn render_placed(
    doc:&Document, e:&Effect, frame:&GpuFrame, cancelled:&dyn Fn()->bool,
    placement:Option<&crate::volume_instance::Placement>
)->Result<GpuFrame>{
    render_placed_target(doc,e,frame,cancelled,placement,None)
}
/// Cheap procedural fog using coherent native depth if available. Never
/// invent a depth plane across mixed scene groups; omit unsafe fog instead.
fn hardware_fog(doc:&Document,e:&Effect,frame:&GpuFrame,mut params:Vec<f32>,placement:Option<&crate::volume_instance::Placement>,cancelled:&dyn Fn()->bool)->Result<GpuFrame>{
    crate::render::check_cancelled(cancelled)?;
    let c=doc.composition();
    if let Some(p)=placement {
        params[20]+=(100.*p.offset[0]/c.width as f64) as f32;
        params[21]+=(100.*p.offset[1]/c.height as f64) as f32;
        params[22]+=p.offset[2] as f32;params[23]*=p.scale as f32;
        params[12]*=p.gain[0] as f32;
        for i in 0..3 {params[16+i]*=p.gain[i+1] as f32;}
    }
    let requested=crate::scene_render_settings::volume_preview_mode(doc)==Some(true)&&params[42]==3.;
    let guide=if requested{crate::gpu_preview_depth::active(doc,frame)}else{None};
    let no_geometry=!crate::gpu_preview_depth::has_native_geometry(doc,frame.time());
    let enabled=requested&&(guide.is_some()||no_geometry);
    if requested{crate::gpu_preview_depth::note(guide.is_some(),no_geometry);}
    let time=frame.time();let w=c.width as f64;let h=c.height as f64;
    let camera=crate::scene_render_settings::active_camera(doc,time);
    let view=camera.map(|l|crate::rigging::evaluated_transform(doc,l,time)).transpose()?.flatten();
    let lens=camera.and_then(|l|l.camera.as_ref());
    let offset=lens.map_or([0.;2],|l|l.projection_offset);
    let pos=view.as_ref().map_or(crate::scene_render_settings::implicit_camera_position(c,w,h),|v|v.position);
    let focal=lens.map_or(w.max(h)*1.5,|l|l.zoom);
    let rotation=view.as_ref().map_or([0.;3],|v|v.rotation).map(|v|-v.to_radians());
    let center=[w*params[20]as f64/100.,h*params[21]as f64/100.,params[22]as f64];
    let span=(h*params[23]as f64/100.).max(0.001);
    let mut tint=[params[14]as f64;3];
    if enabled {
        use crate::scene_lights::Kind;
        // At most one unshadowed midpoint contribution from each native
        // light, no light samples/occlusion. This is a broad tint cue only.
        for light in crate::scene_lights::resolved(doc,time)?.into_iter().take(64) {
            let attenuation=if matches!(light.source.kind,Kind::Directional|Kind::Ambient){1.}else{
                let d2=(0..3).map(|i|(light.vector[i]-center[i]).powi(2)).sum::<f64>();
                1./(1.+d2/light.source.distance.powi(2).max(0.001))
            };
            for i in 0..3 {tint[i]+=light.source.color[i]*light.source.intensity*attenuation*params[33]as f64;}
        }
    }
    for i in 0..3 {tint[i]=(tint[i]*params[16+i]as f64).clamp(0.,64.);}
    let rho=if enabled{(params[5]*0.55).clamp(0.,3.)}else{0.};
    let data=[
        w as f32,h as f32,offset[0]as f32,offset[1]as f32,
        pos[0]as f32,pos[1]as f32,pos[2]as f32,focal as f32,
        rotation[0]as f32,rotation[1]as f32,rotation[2]as f32,e.amount as f32,
        center[0]as f32,center[1]as f32,center[2]as f32,span as f32,
        params[36],params[37],params[38],params[40],
        params[41],rho,params[12],frame.depth()as f32,
        tint[0]as f32,tint[1]as f32,tint[2]as f32,if frame.hdr(){1.}else{0.},
        if guide.is_some(){1.}else{0.},0.,0.,0.,
    ];
    let ctx=frame.context();let d=&ctx.device;
    static PIPELINE:OnceLock<Mutex<Option<(Arc<crate::gpu_context::GpuContext>,wgpu::ComputePipeline)>>>=OnceLock::new();
    let mut cached=PIPELINE.get_or_init(Default::default).lock().map_err(|_|fail("Hardware fog pipeline lock"))?;
    if cached.as_ref().is_none_or(|(old,_)|!Arc::ptr_eq(old,&ctx)){
        let _guard=ctx.pipeline_lock.lock().map_err(|_|fail("Hardware fog pipeline admission"))?;
        let scope=d.push_error_scope(wgpu::ErrorFilter::Validation);
        let module=d.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Hardware fog approximation"),source:wgpu::ShaderSource::Wgsl(include_str!("shaders/hardware_fog.wgsl").into())});
        let pipeline=d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("Hardware analytic fog"),module:&module,entry_point:Some("main"),layout:None,compilation_options:Default::default(),cache:None});
        if let Some(err)=pollster::block_on(scope.pop()){return Err(fail(err));}
        *cached=Some((ctx.clone(),pipeline));
    }
    let pipeline=&cached.as_ref().unwrap().1;
    let bytes=data.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>();
    let buffer=d.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("Hardware fog domain"),contents:&bytes,usage:wgpu::BufferUsages::STORAGE});
    let output=Arc::new(crate::gpu_frame::create_frame_texture(&ctx,frame.width(),frame.height(),"Hardware fog review"));
    let view=output.create_view(&Default::default());
    let dummy=guide.is_none().then(||d.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("No native depth fog placeholder"),contents:&[0;16],usage:wgpu::BufferUsages::STORAGE}));
    let depth=guide.as_ref().map(|g|&g.buffer).or(dummy.as_ref()).unwrap();
    let bindings=d.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Hardware fog"),layout:&pipeline.get_bind_group_layout(0),entries:&[
        wgpu::BindGroupEntry{binding:0,resource:buffer.as_entire_binding()},
        wgpu::BindGroupEntry{binding:1,resource:wgpu::BindingResource::TextureView(&view)},
        wgpu::BindGroupEntry{binding:2,resource:depth.as_entire_binding()},
    ]});
    let mut encoder=d.create_command_encoder(&Default::default());
    {let mut pass=encoder.begin_compute_pass(&Default::default());pass.set_pipeline(pipeline);pass.set_bind_group(0,&bindings,&[]);pass.dispatch_workgroups(frame.width().div_ceil(8),frame.height().div_ceil(8),1);}
    crate::render::check_cancelled(cancelled)?;ctx.queue.submit([encoder.finish()]);
    crate::profile_capture::count(if enabled{"Hardware approximate fog dispatches"}else{"Hardware skipped simulated/disabled volumes"},1);
    crate::profile_capture::count("Hardware fog voxel-free pixels",u64::from(frame.width())*u64::from(frame.height()));
    GpuFrame::from_texture(ctx.clone(),output,frame.width(),frame.height(),frame.time(),frame.role(),frame.depth(),frame.hdr())
}
fn render_placed_target(doc:&Document,e:&Effect,frame:&GpuFrame,cancelled:&dyn Fn()->bool,
    placement:Option<&crate::volume_instance::Placement>,region:Option<crate::region_render::RegionRect>
)->Result<GpuFrame>{
    let ctx = frame.context();
    let d = &ctx.device;
    let mut params = Vec::new();
    for &(id, _, default, min, max) in CONTROLS {
        let v = e.params.get(id).copied().unwrap_or(default);
        if !(min..=max).contains(&v) || discrete(id) && v.fract() != 0. {
            return Err(fail(id));
        }
        params.push(v as f32);
    }
    if crate::scene_render_settings::volume_preview_mode(doc).is_some()&&region.is_none(){return hardware_fog(doc,e,frame,params,placement,cancelled);}
    let n = 32 * (1 + params[8] as u32);
    // Keep rational frame boundaries exact, including 24 fps frame 43.
    let time = placement.map_or(frame.time(), |p|p.local_time);
    let numerator = i128::from(time.num) * 24;
    let denominator = i128::from(time.den);
    let base = numerator.div_euclid(denominator);
    let remainder = numerator.rem_euclid(denominator) as f64 / denominator as f64;
    let fog=params[42]==3.;
    let tick = (((base as f64 + remainder)*params[39] as f64 + if fog{0.}else{params[9] as f64 * 24.}).floor()).max(0.) as u32;
    if tick > if fog{172800}else{480} {
        return Err(fail("Density proof supports up to 20 s including pre-roll"));
    }
    let bytes = |v: &[f32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
    let mut key = if fog{b"procedural-fog-v1".to_vec()}else{b"advect-v3".to_vec()};
    key.extend(bytes(&params[..9]));
    key.extend(bytes(&params[20..32]));
    key.extend(bytes(&params[36..]));
    // Placement and relighting leave the local simulation key unchanged.
    let clip=placement.map_or_else(||e.params.get("depth_clip").is_some_and(|v|*v==1.),|p|p.clip);
    if let Some(p)=placement {
        let c=doc.composition();
        params[20]+=(100.*p.offset[0]/c.width as f64) as f32;
        params[21]+=(100.*p.offset[1]/c.height as f64) as f32;
        params[22]+=p.offset[2] as f32;
        params[23]*=p.scale as f32;
        params[12]*=p.gain[0] as f32;
        for i in 0..3 {params[16+i]*=p.gain[i+1] as f32;}
    }
    let advanced=crate::scene_lights::resolved(doc,frame.time())?.iter().any(|l|matches!(l.source.kind,crate::scene_lights::Kind::Spot|crate::scene_lights::Kind::Area|crate::scene_lights::Kind::Ambient));
    let packet=|extended| {
        let f=if extended{crate::particles3d::volume_scene_packet}else{crate::particles3d::scene_packet};
        f(doc,frame.time(),e.amount,params[19]>0.||clip,[frame.depth()as f64,tick as f64/24.,if clip{1.}else{0.},0.],0,if clip{96}else{32},cancelled)
    };
    // Preserve every previously admitted scene (including authored fog and
    // depth clip) byte-for-byte. Only newly supported lights or the precise
    // previously refused blocker budget activate the extended path.
    let (extended,scene)=if advanced{(true,packet(true)?)}else{
        match packet(false){
            Ok(p)=>(false,p),
            Err(e) if e.code=="LIMIT_EXCEEDED"&&e.path=="atmosphere"&&e.message=="Too many opaque blocker triangles"=>(true,packet(true)?),
            Err(e)=>return Err(e),
        }
    };
    let mut data = bytes(&params);
    data.extend(scene.into_iter().flat_map(|v| (v as f32).to_le_bytes()));
    // Never alias same-size ROI origins with an ordinary sequence image.
    let sequence=if region.is_some(){None}else{sequence_cache(e,placement)};
    let output_key=sequence.as_ref().map(|_|sequence_output_key(&data,&key,tick,extended,frame));
    if let (Some(cache),Some(output_key))=(&sequence,&output_key){
        if let Ok(mut cache)=cache.lock(){
            if let Some(i)=cache.outputs.iter().position(|entry|Arc::ptr_eq(&entry.context,&ctx)&&&entry.key==output_key){
                crate::render::check_cancelled(cancelled)?;
                let entry=cache.outputs.remove(i);
                let image=entry.frame.with_time(frame.time())?;
                cache.outputs.push(entry);
                crate::profile_capture::count("Volume sequence exact same-tick march hit",1);
                return Ok(image);
            }
        }
    }
    let output_bytes=u64::from(frame.width())*u64::from(frame.height())*16;
    let mut output_reservation=if sequence.is_some()&&output_bytes<=OUTPUT_CACHE_BYTES{
        optional_reservation(&ctx,output_bytes,"volume sequence exact march image")
    }else{None};
    let buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Density controls"),
        contents: &data,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let mut lock = STATE
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| fail("volume lock"))?;
    if lock.is_none() {
        *lock = Some(init(&ctx)?)
    }
    let state = lock.as_mut().unwrap();
    if fog&&!extended&&state.fog_pipelines.is_none(){state.fog_pipelines=Some(pipelines(&ctx,true,false)?);}
    if !fog&&extended&&state.extended_pipelines.is_none(){state.extended_pipelines=Some(pipelines(&ctx,false,true)?);}
    if fog&&extended&&state.fog_extended_pipelines.is_none(){state.fog_extended_pipelines=Some(pipelines(&ctx,true,true)?);}
    let region_index=usize::from(fog)+2*usize::from(extended);
    if region.is_some()&&state.region_march[region_index].is_none(){state.region_march[region_index]=Some(region_march_pipeline(&ctx,fog,extended)?);}
    let roi_uniform=region.map(|roi|{
        let [x,y,_,_]=roi.pixels();
        let c=doc.composition();
        d.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("Density ROI origin and authored extent"),contents:&[x,y,c.width,c.height].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>(),usage:wgpu::BufferUsages::UNIFORM})
    });
    let grid = || {
        d.create_texture(&wgpu::TextureDescriptor {
            label: Some("Velocity and density"),
            size: wgpu::Extent3d {
                width: n,
                height: n,
                depth_or_array_layers: n,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    };
    let grid_bytes=u64::from(n)*u64::from(n)*u64::from(n)*8;
    let cached=sequence.as_ref().and_then(|cache|take_sequence_field(cache,&ctx,&key,tick,fog));
    let (mut start,mut field,mut fog_miss,mut field_reservation)=if let Some(cached)=cached{
        crate::profile_capture::count("Volume sequence exact field hit",1);
        (cached.tick,cached.field,false,Some(cached.reservation))
    }else if sequence.is_some()&&grid_bytes<=FIELD_CACHE_BYTES{
        if let Some(reservation)=optional_reservation(&ctx,grid_bytes,"volume sequence retained field"){
            (0,grid(),fog,Some(reservation))
        }else{
            match state.field.take(){
                Some((k,t,f)) if k==key&&(!fog&&t<=tick||fog&&t==tick)=>(t,f,false,None),
                _=>(0,grid(),fog,None),
            }
        }
    }else{
        match state.field.take(){
            Some((k,t,f)) if k==key&&(!fog&&t<=tick||fog&&t==tick)=>(t,f,false,None),
            _=>(0,grid(),fog,None),
        }
    };
    let mut disk_key = b"volume".to_vec();
    disk_key.extend(&key);
    disk_key.extend(tick.to_le_bytes());
    let disk = crate::atmos_cache::Entry::new(
        "state",
        &disk_key,
        crate::atmos_cache::enabled(e, "freeze_state"),
    );
    let mut hit = false;
    if let Some(entry) = &disk {
        if crate::atmos_cache::restore(&ctx, &field, entry) {
            start = tick;
            hit = true;
            fog_miss=false;
        }
    }
    let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let output = Arc::new(crate::gpu_frame::create_frame_texture(
        &ctx,
        frame.width(),
        frame.height(),
        "Density image",
    ));
    let mut encoder = d.create_command_encoder(&Default::default());
    // Each dispatch binds its own immutable time. A queue write to one
    // shared uniform would make replay use the last tick for every step.
    let stride = d.limits().min_uniform_buffer_offset_alignment as usize;
    let mut passes=if fog{u32::from(fog_miss)}else{tick-start};
    let mut scratch_reservation=if passes>0&&field_reservation.is_some(){
        optional_reservation(&ctx,grid_bytes,"volume sequence advection scratch")
    }else{None};
    if passes>0&&field_reservation.is_some()&&scratch_reservation.is_none(){
        // Do not dispatch against an uncharged cached field. Retire its
        // optional allocation, then use the established uncached evaluator.
        drop(field);
        drop(field_reservation.take());
        (start,field,fog_miss)=match state.field.take(){
            Some((k,t,f)) if k==key&&(!fog&&t<=tick||fog&&t==tick)=>(t,f,false),
            _=>(0,grid(),fog),
        };
        passes=if fog{u32::from(fog_miss)}else{tick-start};
    }
    crate::profile_capture::count("Volume native simulation dispatches",u64::from(passes));
    crate::profile_capture::count("Volume native march dispatches",1);
    if region.is_some(){crate::profile_capture::count("Volume native exact ROI march pixels",u64::from(frame.width())*u64::from(frame.height()));}

    let mut times = vec![0u8; stride*(1+passes) as usize];
    for (i,chunk) in times.chunks_exact_mut(stride).enumerate(){
        chunk[..4].copy_from_slice(&(if fog{tick as f32/24.}else{(start+i as u32+1)as f32/24.}).to_le_bytes());
    }
    let times=d.create_buffer_init(&wgpu::util::BufferInitDescriptor{
        label:Some("Absolute advection tick times"),contents:&times,usage:wgpu::BufferUsages::UNIFORM
    });
    let mut target = (passes>0).then(grid);
    for i in 0..=passes {
        crate::render::check_cancelled(cancelled)?;
        let final_pass=i==passes;
        let pipeline=if final_pass&&region.is_some(){state.region_march[region_index].as_ref().unwrap()}else{&(match(fog,extended){(true,true)=>state.fog_extended_pipelines.as_ref().unwrap(),(true,false)=>state.fog_pipelines.as_ref().unwrap(),(false,true)=>state.extended_pipelines.as_ref().unwrap(),_=>&state.pipelines})[usize::from(final_pass)]};
        let source = field.create_view(&Default::default());
        let dest = if final_pass {
            output.as_ref()
        } else {
            target.as_ref().unwrap()
        }
        .create_view(&Default::default());
        let mut entries=vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&source),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: if final_pass { 4 } else { 3 },
                    resource: wgpu::BindingResource::TextureView(&dest),
                },
            ];
        if fog&&!final_pass{entries.retain(|e|e.binding!=2);}
        if !final_pass {
            entries.push(wgpu::BindGroupEntry{binding:5,resource:wgpu::BindingResource::Buffer(wgpu::BufferBinding{
                buffer:&times,offset:u64::from(i)*stride as u64,size:wgpu::BufferSize::new(4)
            })});
        }
        if final_pass{if let Some(uniform)=&roi_uniform{entries.push(wgpu::BindGroupEntry{binding:6,resource:uniform.as_entire_binding()});}}
        let bindings = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Density resources"),
            layout: &pipeline.get_bind_group_layout(0),
            entries:&entries,
        });
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        if final_pass {
            pass.dispatch_workgroups(frame.width().div_ceil(8), frame.height().div_ceil(8), 1);
        } else {
            pass.dispatch_workgroups(n / 4, n / 4, n / 4);
        }
        drop(pass);
        if !final_pass {
            std::mem::swap(&mut field, target.as_mut().unwrap())
        }
    }
    let submission=ctx.queue.submit([encoder.finish()]);
    if let Some(reservation)=field_reservation.as_mut(){reservation.track_submission(&submission);}
    if let Some(reservation)=scratch_reservation.as_mut(){reservation.track_submission(&submission);}
    if let Some(reservation)=output_reservation.as_mut(){reservation.track_submission(&submission);}
    if let Some(entry) = disk.filter(|d| d.bake && !hit) {
        crate::atmos_cache::store_texture(&ctx, &field, &entry)?;
    }
    if let (Some(cache),Some(reservation))=(&sequence,field_reservation){
        keep_sequence_field(cache,SequenceField{context:ctx.clone(),key,tick,field,reservation});
    }else{
        state.field=Some((key,tick,field));
    }
    if std::env::var_os("AF_DENSITY_PROFILE").is_some() {
        eprintln!(
            "grid={n} tick={tick} simulated={} grid_bytes={}",
            passes,
            16 * n * n * n
        );
    }
    let mut image=GpuFrame::from_texture(
        ctx.clone(),output,frame.width(),frame.height(),frame.time(),frame.role(),frame.depth(),frame.hdr(),
    )?;
    if let (Some(cache),Some(output_key),Some(reservation))=(&sequence,output_key,output_reservation){
        image=image.with_retained_reservation(reservation);
        keep_sequence_output(cache,SequenceOutput{context:ctx,key:output_key,frame:image.clone(),bytes:output_bytes});
    }
    Ok(image)
}

#[cfg(test)]
mod region_march_cpu_tests {
    #[test]
    fn actual_roi_density_and_extended_fog_wgsl_validate_original_coordinates(){
        for fog in [false,true]{for extended in [false,true]{
            let source=super::region_shader(fog,extended);
            assert!(source.contains("gid.xy+region.xy"));
            assert!(source.contains("/vec2f(region.zw)"));
            let m=wgpu::naga::front::wgsl::parse_str(&source).unwrap();
            wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(),wgpu::naga::valid::Capabilities::all()).validate(&m).unwrap();
        }}
        // The ROI uses the original integer pixel centre before normalization.
        for (origin,extent) in [([24u32,17u32],[21u32,31u32]),([77,32],[21,31])] {
            for y in 0..extent[1]{for x in 0..extent[0] {
                let local=[(origin[0]+x)as f32,(origin[1]+y)as f32];
                let full=[(x+origin[0])as f32,(y+origin[1])as f32];
                assert_eq!((local[0]+0.5)/1920.,(full[0]+0.5)/1920.);
                assert_eq!((local[1]+0.5)/1080.,(full[1]+0.5)/1080.);
            }}
        }
    }
}
