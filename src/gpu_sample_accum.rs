//! Isolated exact-equation sample accumulator candidate. One storage plane,
//! no read/write texture alias, original linear premultiplied math and order.
use crate::{document::Time,error,gpu_context::{GpuContext,TransientReservation},gpu_frame::{GpuFrame,create_frame_texture},render::ImageRole,Result};
use std::sync::{Arc,Mutex,OnceLock};
use wgpu::util::DeviceExt;
const SHADER:&str=r#"
struct Params { width:u32,height:u32,stride:u32,depth:u32,weight:f32,previous:u32,lens:u32,reserved:u32 }
@group(0)@binding(0) var source:texture_2d<f32>;
@group(0)@binding(1) var<storage,read_write> accumulated:array<vec4<f32>>;
@group(0)@binding(2) var<uniform> params:Params;
fn quantize_pixel(value:vec4<f32>)->vec4<f32> {
  if params.depth==32u { return value; }
  let levels=select(65535.0,255.0,params.depth==8u);
  let old_alpha=clamp(value.a,0.0,1.0);
  let alpha=floor(old_alpha*levels+0.5)/levels;
  var result=vec4<f32>(0.0,0.0,0.0,alpha);
  for(var i=0u;i<3u;i=i+1u){
    var straight=0.0;
    if old_alpha>0.0 { straight=value[i]/old_alpha; }
    result[i]=floor(clamp(straight,0.0,1.0)*levels+0.5)/levels*alpha;
  }
  return result;
}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){
  if gid.x>=params.width||gid.y>=params.height{return;}
  let i=gid.y*params.stride+gid.x;
  let first=textureLoad(source,vec2<i32>(gid.xy),0);
  if params.lens!=0u {
    if params.previous!=0u {accumulated[i]=quantize_pixel(mix(accumulated[i],first,params.weight));}
    else {accumulated[i]=first;}
  } else {
    var value=first*params.weight;
    if params.previous!=0u {value+=accumulated[i];}
    accumulated[i]=value;
  }
}
"#;
fn fail(message:&str)->crate::Error{error("GPU_SAMPLE_ACCUM","resident samples",message)}
#[derive(Clone,Copy)]pub(crate) enum Mode{Lens,Shutter}
/// Auto-select only the qualified Metal platform and substantial optical
/// frame planes; small frames retain the cheaper established texture path.
/// Host-only diagnostic overrides are never persisted or exposed as UI.
const AUTO_MIN_BYTES:u64=4*1024*1024;
fn automatic(width:u32,height:u32,qualified_platform:bool)->bool{
 qualified_platform && layout(width,height).is_some_and(|(_,bytes)|bytes>=AUTO_MIN_BYTES)
}
pub(crate) fn requested(width:u32,height:u32)->bool{
 match std::env::var_os("AETHERFLOW_EXPERIMENTAL_STREAM_SAMPLES").as_deref(){
  Some(v) if v=="0"=>false,
  Some(v) if v=="1"=>true,
  _=>automatic(width,height,cfg!(target_os="macos")),
 }
}
fn layout(width:u32,height:u32)->Option<(u32,u64)>{
 let row=width.checked_mul(16)?.checked_add(255)?&!255;
 let bytes=u64::from(row).checked_mul(u64::from(height))?;Some((row,bytes))
}
pub(crate) struct Stream{
 context:Arc<GpuContext>,buffer:wgpu::Buffer,reservation:TransientReservation,
 width:u32,height:u32,row:u32,time:Time,depth:u8,hdr:bool,mode:Mode,expected:usize,pushed:usize,
}
impl Stream{
 pub(crate) fn new(context:Arc<GpuContext>,width:u32,height:u32,time:Time,depth:u8,hdr:bool,expected:usize,mode:Mode)->Result<Option<Self>>{
  let Some((row,bytes))=layout(width,height) else{return Ok(None)};
  let limits=context.device.limits();
  if width==0||height==0||expected==0||expected>32||!matches!(depth,8|16|32)||width>limits.max_texture_dimension_2d||height>limits.max_texture_dimension_2d||bytes>limits.max_buffer_size||bytes>limits.max_storage_buffer_binding_size||bytes>512*1024*1024{return Ok(None)}
  let time=time.validated()?;
  let reservation=context.reserve_transient(bytes.checked_add(32).ok_or_else(||fail("reservation overflow"))?,"streaming lens/shutter accumulation")?;
  let buffer=context.device.create_buffer(&wgpu::BufferDescriptor{label:Some("single optical sample accumulation plane"),size:bytes,usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_SRC,mapped_at_creation:false});
  crate::profile_capture::count("Optical sample stream buffer bytes",bytes);
  Ok(Some(Self{context,buffer,reservation,width,height,row,time,depth,hdr,mode,expected,pushed:0}))
 }
 pub(crate) fn push(&mut self,frame:&GpuFrame,cancelled:&dyn Fn()->bool)->Result<()>{
  crate::render::check_cancelled(cancelled)?;
  if self.pushed>=self.expected||[frame.width(),frame.height()]!=[self.width,self.height]||frame.role()!=ImageRole::Color||frame.depth()!=self.depth||frame.hdr()!=self.hdr||!Arc::ptr_eq(&self.context,&frame.context()){return Err(fail("incompatible sample metadata"))}
  let pipe=pipeline(&self.context)?;
  let weight=match self.mode{Mode::Lens=>1./(self.pushed+1)as f32,Mode::Shutter=>1./self.expected as f32};
  let bytes:Vec<u8>=[self.width,self.height,self.row/16,self.depth as u32,weight.to_bits(),u32::from(self.pushed>0),u32::from(matches!(self.mode,Mode::Lens)),0].into_iter().flat_map(u32::to_le_bytes).collect();
  let uniform=self.context.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("stream sample parameters"),contents:&bytes,usage:wgpu::BufferUsages::UNIFORM});
  let view=frame.texture().create_view(&Default::default());
  let bind=self.context.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("stream sample"),layout:&pipe.get_bind_group_layout(0),entries:&[
   wgpu::BindGroupEntry{binding:0,resource:wgpu::BindingResource::TextureView(&view)},wgpu::BindGroupEntry{binding:1,resource:self.buffer.as_entire_binding()},wgpu::BindGroupEntry{binding:2,resource:uniform.as_entire_binding()}]});
  let mut encoder=self.context.device.create_command_encoder(&wgpu::CommandEncoderDescriptor{label:Some("stream sample")});
  {
   let token=self.context.compute_pass_timestamp_writes("compositor/stream-optical-sample");let stamps=token.as_ref().map(|v|v.descriptor());
   let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("stream sample"),timestamp_writes:stamps});pass.set_pipeline(&pipe);pass.set_bind_group(0,&bind,&[]);pass.dispatch_workgroups(self.width.div_ceil(8),self.height.div_ceil(8),1);
  }
  crate::render::check_cancelled(cancelled)?;
  let submission=self.context.queue.submit([encoder.finish()]);self.reservation.track_submission(&submission);
  // Never let the queue retain >1 temporary contribution from this loop.
  frame.wait_for_gpu_completion()?;self.pushed+=1;crate::profile_capture::count("Optical sample stream contributions",1);
  Ok(())
 }
 pub(crate) fn finish(mut self,cancelled:&dyn Fn()->bool)->Result<GpuFrame>{
  crate::render::check_cancelled(cancelled)?;if self.pushed!=self.expected{return Err(fail("incomplete sample count"))}
  let texture=Arc::new(create_frame_texture(&self.context,self.width,self.height,"stream sample final"));
  let frame=GpuFrame::from_texture(self.context.clone(),texture.clone(),self.width,self.height,self.time,ImageRole::Color,self.depth,self.hdr)?;
  let mut encoder=self.context.device.create_command_encoder(&wgpu::CommandEncoderDescriptor{label:Some("stream sample resolve")});encoder.copy_buffer_to_texture(wgpu::TexelCopyBufferInfo{buffer:&self.buffer,layout:wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(self.row),rows_per_image:Some(self.height)}},wgpu::TexelCopyTextureInfo{texture:&texture,mip_level:0,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All},wgpu::Extent3d{width:self.width,height:self.height,depth_or_array_layers:1});
  let submission=self.context.queue.submit([encoder.finish()]);self.reservation.track_submission(&submission);frame.wait_for_gpu_completion()?;crate::render::check_cancelled(cancelled)?;Ok(frame)
 }
}
fn pipeline(context:&GpuContext)->Result<Arc<wgpu::ComputePipeline>>{
 static CACHE:OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>>=OnceLock::new();let mut cache=CACHE.get_or_init(||Mutex::new(None)).lock().map_err(|_|fail("pipeline lock poisoned"))?;if let Some(pipe)=cache.as_ref(){return Ok(pipe.clone())}let _guard=context.pipeline_lock.lock().map_err(|_|fail("device pipeline lock poisoned"))?;let scope=context.device.push_error_scope(wgpu::ErrorFilter::Validation);let module=context.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("stream samples"),source:wgpu::ShaderSource::Wgsl(SHADER.into())});let pipe=Arc::new(context.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("stream samples"),layout:None,module:&module,entry_point:Some("main"),compilation_options:Default::default(),cache:None}));if let Some(e)=pollster::block_on(scope.pop()){return Err(fail(&e.to_string()))}*cache=Some(pipe.clone());Ok(pipe)
}
/// Existing shutter wrapper remains the fallback where buffer size exceeds
/// binding limits; default path unchanged. New candidate does not change math.
pub(crate) enum Shutter{Legacy(crate::gpu_compositor::GpuFrameAverager),Streaming(Stream)}
impl Shutter{
 pub(crate) fn new(context:Arc<GpuContext>,width:u32,height:u32,time:Time,depth:u8,hdr:bool,count:usize)->Result<Self>{if requested(width,height){if let Some(s)=Stream::new(context.clone(),width,height,time,depth,hdr,count,Mode::Shutter)?{return Ok(Self::Streaming(s))}}Ok(Self::Legacy(crate::gpu_compositor::GpuFrameAverager::new(context,width,height,time,depth,hdr,count)?))}
 pub(crate) fn push(&mut self,f:&GpuFrame,c:&dyn Fn()->bool)->Result<()>{match self{Self::Legacy(s)=>s.push(f,c),Self::Streaming(s)=>s.push(f,c)}}
 pub(crate) fn finish(self,c:&dyn Fn()->bool)->Result<GpuFrame>{match self{Self::Legacy(s)=>s.finish(),Self::Streaming(s)=>s.finish(c)}}
}
#[cfg(test)]mod tests{use super::*;#[test]fn padded_stride(){assert_eq!(layout(17,3),Some((512,1536)));assert_eq!(layout(3840,2160),Some((61440,132710400)));assert!(layout(u32::MAX,1).is_none());assert!(!automatic(320,180,true));assert!(automatic(960,540,true));assert!(!automatic(3840,2160,false));}#[test]fn stream_shader_valid(){let m=wgpu::naga::front::wgsl::parse_str(SHADER).unwrap();wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(),wgpu::naga::valid::Capabilities::all()).validate(&m).unwrap();}}

#[cfg(test)]mod native_tests {
 use super::*;use crate::render::Image;
 #[test]#[ignore="requires exclusive native GPU"]fn native_stream_refuses_invalid_cancelled_and_overbudget(){
  let context=crate::gpu_context::shared().unwrap();let time=Time::new(0,1).unwrap();
  assert!(Stream::new(context.clone(),0,7,time,32,true,4,Mode::Lens).unwrap().is_none());
  assert!(Stream::new(context.clone(),u32::MAX,7,time,32,true,4,Mode::Lens).unwrap().is_none());
  assert!(Stream::new(context.clone(),17,7,time,32,true,0,Mode::Shutter).unwrap().is_none());
  let frame=GpuFrame::upload_image(&Image{role:ImageRole::Color,width:17,height:7,time,pixels:vec![[0.;4];119]},32,true).unwrap();
  let mut stream=Stream::new(context.clone(),17,7,time,32,true,2,Mode::Lens).unwrap().unwrap();
  assert_eq!(stream.push(&frame,&||true).unwrap_err().code,"RENDER_SUPERSEDED");
  stream.push(&frame,&||false).unwrap();
  assert!(stream.finish(&||false).is_err(),"cannot publish incomplete sample count");
  let mut stream=Stream::new(context.clone(),17,7,time,32,true,2,Mode::Shutter).unwrap().unwrap();
  stream.push(&frame,&||false).unwrap();stream.push(&frame,&||false).unwrap();
  assert_eq!(stream.finish(&||true).err().unwrap().code,"RENDER_SUPERSEDED");
  frame.wait_for_gpu_completion().unwrap();
  let usage=context.gpu_resource_usage().unwrap().transient_reservations;
  let fill=usage.budget_limit_bytes-usage.current_bytes;
  let _lease=context.reserve_transient(fill,"test full admission").unwrap();
  assert_eq!(Stream::new(context.clone(),17,7,time,32,true,2,Mode::Lens).err().unwrap().code,"GPU_RESOURCE_BUDGET");
 }
 #[test]#[ignore="requires exclusive native GPU"]fn native_stream_exact_optical_arithmetic(){
  let context=crate::gpu_context::shared().unwrap();let time=Time::new(143,24).unwrap();
  for depth in [8,16,32]{for hdr in [false,true]{for count in [2usize,4,8,16,32]{
   let mut stream_lens=Stream::new(context.clone(),17,7,time,depth,hdr,count,Mode::Lens).unwrap().unwrap();
   let mut stream_shutter=Stream::new(context.clone(),17,7,time,depth,hdr,count,Mode::Shutter).unwrap().unwrap();
   let mut old_shutter=crate::gpu_compositor::GpuFrameAverager::new(context.clone(),17,7,time,depth,hdr,count).unwrap();let mut old_lens:Option<GpuFrame>=None;
   for i in 0..count{
    let pixels=(0..119).map(|j|{let a=((j*19+i*7)%97)as f32/96.;let max=if hdr{3.}else{1.};[a*max*((j*17+i*3)%89)as f32/88.,a*((j+i*6)%71)as f32/70.,a*((j*31+i*7)%101)as f32/100.,a]}).collect();
    let f=GpuFrame::upload_image(&Image{role:ImageRole::Color,width:17,height:7,time,pixels},depth,hdr).unwrap();
    old_shutter.push(&f,&||false).unwrap();stream_shutter.push(&f,&||false).unwrap();stream_lens.push(&f,&||false).unwrap();
    old_lens=Some(match old_lens{Some(previous)=>crate::gpu_graph_ops::mix_adjustment(&previous,&f,1./(i+1)as f32,&||false).unwrap(),None=>f});
   }
   let check=|old:GpuFrame,new:GpuFrame|{let a=old.readback_image().unwrap();let b=new.readback_image().unwrap();assert_eq!(a.pixels.iter().flatten().map(|x|x.to_bits()).collect::<Vec<_>>(),b.pixels.iter().flatten().map(|x|x.to_bits()).collect::<Vec<_>>(),"depth {depth}, hdr {hdr}, samples {count}");};
   check(old_shutter.finish().unwrap(),stream_shutter.finish(&||false).unwrap());check(old_lens.unwrap(),stream_lens.finish(&||false).unwrap());
  }}}
 }
}
