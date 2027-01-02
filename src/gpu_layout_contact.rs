//! Explicit viewport-only depth contact overlay. Native group coverage and
//! reciprocal depth come from the existing depth-preview guide capture.
use std::{cell::RefCell,sync::Arc,time::Duration};
use wgpu::util::DeviceExt;
use crate::{document::Time,gpu_context::GpuContext,gpu_frame::GpuFrame,Result};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct Params{pub strength:u8,pub radius:u8}
impl Params{pub(crate) fn valid(self)->bool{(1..=100).contains(&self.strength)&&(1..=24).contains(&self.radius)}}
thread_local!{static PIPELINE:RefCell<Option<(Arc<GpuContext>,Arc<wgpu::ComputePipeline>)>>=const{RefCell::new(None)};}
fn fail(e:impl std::fmt::Display)->crate::Error{crate::error("GPU_LAYOUT_CONTACT","layoutContact",&e.to_string())}
fn pipeline(context:&Arc<GpuContext>)->Result<Arc<wgpu::ComputePipeline>>{
 PIPELINE.with(|cache|{
  if let Some((owner,p))=cache.borrow().as_ref(){if Arc::ptr_eq(owner,context){return Ok(p.clone());}}
  let scope=context.device.push_error_scope(wgpu::ErrorFilter::Validation);
  let module=context.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Layout contact depth"),source:wgpu::ShaderSource::Wgsl(include_str!("../shaders/layout_contact_ao.wgsl").into())});
  let p=Arc::new(context.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("Layout contact depth"),layout:None,module:&module,entry_point:Some("main"),compilation_options:Default::default(),cache:None}));
  if let Some(e)=pollster::block_on(scope.pop()){return Err(fail(e));}
  *cache.borrow_mut()=Some((context.clone(),p.clone()));Ok(p)
 })
}
pub(crate) fn filter(context:&Arc<GpuContext>,source:&wgpu::Texture,guide:&wgpu::Buffer,offset:u32,params:Params,time:Time,precision:u8,hdr:bool,cancelled:&dyn Fn()->bool)->Result<GpuFrame>{
 crate::render::check_cancelled(cancelled)?;
 let [w,h]=[source.size().width,source.size().height];
 let pixels=u64::from(w)*u64::from(h);let bytes=pixels.checked_mul(16).ok_or_else(||fail("contact extent overflow"))?;
 if !params.valid()||guide.size()<(u64::from(offset)*16+bytes){return Err(fail("invalid contact depth capture"));}
 let mut reservation=context.reserve_transient(bytes+32,"Layout contact output")?;
 let pipe=pipeline(context)?;
 let scope=context.device.push_error_scope(wgpu::ErrorFilter::Validation);
 let data=[w,h,offset,u32::from(params.radius),(0.98*f32::from(params.strength)/100.).to_bits(),0,0,0].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>();
 let uniform=context.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("Layout contact uniform"),contents:&data,usage:wgpu::BufferUsages::UNIFORM});
 let output=crate::gpu_frame::create_frame_texture(context,w,h,"Layout contact output");
 let iv=source.create_view(&Default::default());let ov=output.create_view(&Default::default());
 let group=context.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Layout contact group"),layout:&pipe.get_bind_group_layout(0),entries:&[
  wgpu::BindGroupEntry{binding:0,resource:wgpu::BindingResource::TextureView(&iv)},
  wgpu::BindGroupEntry{binding:1,resource:guide.as_entire_binding()},
  wgpu::BindGroupEntry{binding:2,resource:uniform.as_entire_binding()},
  wgpu::BindGroupEntry{binding:3,resource:wgpu::BindingResource::TextureView(&ov)}
 ]});
 let mut enc=context.device.create_command_encoder(&Default::default());
 {let stamps=context.compute_pass_timestamp_writes("3d/layout depth contact");let mut pass=enc.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("Layout depth contact"),timestamp_writes:stamps.as_ref().map(|s|s.descriptor())});pass.set_pipeline(&pipe);pass.set_bind_group(0,&group,&[]);pass.dispatch_workgroups(w.div_ceil(8),h.div_ceil(8),1);}
 let idx=context.queue.submit([enc.finish()]);reservation.track_submission(&idx);
 context.device.poll(wgpu::PollType::Wait{submission_index:Some(idx),timeout:Some(Duration::from_secs(30))}).map_err(fail)?;
 if let Some(e)=pollster::block_on(scope.pop()){return Err(fail(e));}
 context.ensure_healthy().map_err(fail)?;crate::render::check_cancelled(cancelled)?;
 crate::profile_capture::count("Layout contact AO native groups",1);
 crate::profile_capture::count("Layout contact AO pixels",pixels);
 drop(reservation);
 GpuFrame::from_texture(context.clone(),Arc::new(output),w,h,time,crate::render::ImageRole::Color,precision,hdr)
}
