//! Scoped, disposable native scene depth for analytic fog review.
//! No frame cache, document mutation, second geometry pass, or CPU readback.
use crate::{document::{Document,Layer,Time},gpu_context::{GpuContext,TransientReservation},gpu_frame::GpuFrame,Result};
use std::{cell::{Cell,RefCell},sync::Arc};
use wgpu::util::DeviceExt;
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,serde::Serialize)]
#[serde(rename_all="camelCase")]
pub struct FogReviewStats {pub clipped:u64,pub no_geometry:u64,pub omitted_no_coherent_depth:u64}
thread_local!{
    static CAPTURE:RefCell<Option<(Key,Option<Arc<Guide>>)>>=const{RefCell::new(None)};
    static ACTIVE:RefCell<Option<(Key,Arc<Guide>)>>=const{RefCell::new(None)};
    static STATS:Cell<Option<FogReviewStats>>=const{Cell::new(None)};
    static VALIDITY_PIPELINE:RefCell<Option<(Arc<GpuContext>,Arc<wgpu::ComputePipeline>)>>=const{RefCell::new(None)};
}
#[derive(Clone,Copy,PartialEq,Eq)]
struct Key{document:usize,time:Time,extent:[u32;2]}
impl Key{fn new(doc:&Document,time:Time,extent:[u32;2])->Self{Self{document:doc as *const Document as usize,time,extent}}}
pub(crate) struct Guide {context:Arc<GpuContext>,pub buffer:wgpu::Buffer,_reservation:TransientReservation}
impl Guide {pub fn matches(&self,frame:&GpuFrame)->bool{Arc::ptr_eq(&self.context,&frame.context())}}
pub(crate) fn measure<T>(draw:impl FnOnce()->T)->(T,FogReviewStats){
    struct Restore(Option<FogReviewStats>);
    impl Drop for Restore{fn drop(&mut self){STATS.with(|slot|{
        let inner=slot.get().unwrap_or_default();let mut previous=self.0;
        if let Some(p)=previous.as_mut(){p.clipped+=inner.clipped;p.no_geometry+=inner.no_geometry;p.omitted_no_coherent_depth+=inner.omitted_no_coherent_depth;}
        slot.set(previous);
    })}}
    let _restore=Restore(STATS.with(|slot|slot.replace(Some(FogReviewStats::default()))));
    let out=draw();let stats=STATS.with(|slot|slot.get().unwrap_or_default());(out,stats)
}
pub(crate) fn note(clipped:bool,no_geometry:bool){
    STATS.with(|s|if let Some(mut v)=s.get(){if clipped{v.clipped+=1}else if no_geometry{v.no_geometry+=1}else{v.omitted_no_coherent_depth+=1};s.set(Some(v))});
    crate::profile_capture::count(if clipped{"Hardware fog native depth-clipped dispatches"}else if no_geometry{"Hardware fog no native geometry dispatches"}else{"Hardware fog omitted missing coherent scene depth"},1);
}
pub(crate) fn capture_requested(doc:&Document,time:Time,extent:[u32;2])->bool{
    CAPTURE.with(|slot|slot.borrow().as_ref().is_some_and(|(key,_)|*key==Key::new(doc,time,extent)))
}
fn validity_pipeline(context:&Arc<GpuContext>)->Result<Arc<wgpu::ComputePipeline>>{
    VALIDITY_PIPELINE.with(|cache|{
        if let Some((owner,pipe))=cache.borrow().as_ref(){if Arc::ptr_eq(owner,context){return Ok(pipe.clone());}}
        let _lock=context.pipeline_lock.lock().map_err(|_|crate::error("GPU_PREVIEW_FOG","depth","Fog validity pipeline admission failed"))?;
        let scope=context.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module=context.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Native fog depth validity"),source:wgpu::ShaderSource::Wgsl(include_str!("shaders/preview_fog_depth_validity.wgsl").into())});
        let pipe=Arc::new(context.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("Native fog depth validity"),module:&module,entry_point:Some("main"),layout:None,compilation_options:Default::default(),cache:None}));
        if let Some(e)=pollster::block_on(scope.pop()){return Err(crate::error("GPU_PREVIEW_FOG","depth",&e.to_string()));}
        *cache.borrow_mut()=Some((context.clone(),pipe.clone()));Ok(pipe)
    })
}
/// Validate the already written scene guide against the raw premultiplied
/// native raster alpha, before precision resolve or canvas compositing. One
/// resident compute copy, no independent raster/readback/full color copy.
/// Unknown partial coverage is marked to omit fog only at those pixels.
pub(crate) fn publish(context:&Arc<GpuContext>,color:&wgpu::Buffer,source:&wgpu::Buffer,offset:u32,extent:[u32;2],cancelled:&dyn Fn()->bool)->Result<()> {
    let bytes=u64::from(extent[0])*u64::from(extent[1])*16;
    if bytes==0||source.size()<u64::from(offset)*16+bytes||color.size()<bytes{return Ok(());}
    CAPTURE.with(|slot|{
        let mut slot=slot.borrow_mut();let Some((key,guide))=slot.as_mut()else{return Ok(())};
        if key.extent!=extent{return Ok(());}
        crate::render::check_cancelled(cancelled)?;
        let Ok(mut reservation)=context.reserve_transient(bytes+16,"Fast Preview validated native depth guide")else{return Ok(())};
        let pipe=validity_pipeline(context)?;
        let buffer=context.device.create_buffer(&wgpu::BufferDescriptor{label:Some("Fast Preview owned validated depth guide"),size:bytes,usage:wgpu::BufferUsages::STORAGE,mapped_at_creation:false});
        let data=[extent[0],extent[1],offset,0].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>();
        let uniform=context.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("Fast Preview depth validity extent"),contents:&data,usage:wgpu::BufferUsages::UNIFORM});
        let group=context.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Fast Preview depth validity inputs"),layout:&pipe.get_bind_group_layout(0),entries:&[
            wgpu::BindGroupEntry{binding:0,resource:color.as_entire_binding()},
            wgpu::BindGroupEntry{binding:1,resource:source.as_entire_binding()},
            wgpu::BindGroupEntry{binding:2,resource:uniform.as_entire_binding()},
            wgpu::BindGroupEntry{binding:3,resource:buffer.as_entire_binding()},
        ]});
        let mut encoder=context.device.create_command_encoder(&Default::default());
        {let mut pass=encoder.begin_compute_pass(&Default::default());pass.set_pipeline(&pipe);pass.set_bind_group(0,&group,&[]);pass.dispatch_workgroups(extent[0].div_ceil(8),extent[1].div_ceil(8),1);}
        crate::render::check_cancelled(cancelled)?;
        let submission=context.queue.submit([encoder.finish()]);reservation.track_submission(&submission);
        *guide=Some(Arc::new(Guide{context:context.clone(),buffer,_reservation:reservation}));
        crate::profile_capture::count("Hardware fog retained native depth bytes",bytes);
        crate::profile_capture::count("Hardware fog raw alpha validity pixels",bytes/16);
        Ok(())
    })
}
pub(crate) fn active(doc:&Document,frame:&GpuFrame)->Option<Arc<Guide>>{
    ACTIVE.with(|s|s.borrow().as_ref().filter(|(key,g)|*key==Key::new(doc,frame.time(),[frame.width(),frame.height()])&&g.matches(frame)).map(|(_,g)|g.clone()))
}
pub(crate) fn has_native_geometry(doc:&Document,time:Time)->bool{
    doc.composition().layers.iter().any(|l|l.scene_3d&&l.camera.is_none()&&l.light.is_none()&&(l.kind!="null"||crate::mograph3d::generator(l))&&(crate::evaluate::layer_active(l,time)||crate::mograph3d::generator(l)&&crate::evaluate::layer_enabled(l,time)))
}
pub(crate) fn fog_layer(layer:&Layer)->bool{
    !layer.scene_3d&&layer.blend=="normal"&&layer.matte.is_none()&&layer.masks.is_empty()&&layer.kind!="adjustment"&&
        layer.effects.iter().filter(|e|e.enabled).count()==1&&layer.effects.iter().any(|e|e.enabled&&matches!(e.kind.as_str(),"density3d"|"density_instance"))
}
#[derive(Default)]
pub(crate) struct Ordered{groups:usize,guide:Option<Arc<Guide>>}
impl Ordered{
    pub fn group(&mut self,doc:&Document,time:Time,extent:[u32;2],next_fog:bool,mut draw:impl FnMut()->Result<GpuFrame>)->Result<GpuFrame>{
        self.groups+=1;self.guide=None;
        // Only one contiguous native group preceding a volume is coherent.
        // Other composition stages have no shared world depth plane.
        if self.groups!=1||!next_fog||crate::scene_render_settings::volume_preview_mode(doc)!=Some(true)||crate::render::viewport_projection(doc).is_some(){return draw();}
        struct Restore(Option<(Key,Option<Arc<Guide>>)>);
        impl Drop for Restore{fn drop(&mut self){CAPTURE.with(|s|{s.replace(self.0.take());});}}
        let scope=Restore(CAPTURE.with(|s|s.replace(Some((Key::new(doc,time,extent),None)))));
        let result=draw();
        self.guide=CAPTURE.with(|s|s.borrow_mut().as_mut().and_then(|(_,g)|g.take()));
        drop(scope);
        // Only an explicit preflight resource refusal may retry without
        // optional fog; never mask an actual GPU/device/cancellation error.
        if result.as_ref().is_err_and(|e|e.code=="PREVIEW_FOG_DEPTH_UNAVAILABLE"){self.guide=None;return draw();}
        result
    }
    pub fn layer(&mut self,doc:&Document,layer:&Layer,time:Time,extent:[u32;2])->LayerScope{
        if !fog_layer(layer){self.guide=None;}
        LayerScope(ACTIVE.with(|s|s.replace(self.guide.as_ref().filter(|_|fog_layer(layer)).map(|g|(Key::new(doc,time,extent),g.clone())))))
    }
}
pub(crate) struct LayerScope(Option<(Key,Arc<Guide>)>);
impl Drop for LayerScope{fn drop(&mut self){ACTIVE.with(|s|{s.replace(self.0.take());});}}
