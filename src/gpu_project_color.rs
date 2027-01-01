//! Resident canonical/working conversion boundary for the narrow certified 2D pilot.
//! Never gamma-convert alpha or apply output/display tone mapping while blending.
use crate::{error,gpu_context::GpuContext,gpu_frame::{GpuFrame,create_frame_texture},project_color::{self,WorkingSpace},render::ImageRole,Result};
use std::sync::{Arc,OnceLock,Mutex};
use wgpu::util::DeviceExt;
const WGSL:&str=r#"
struct Params { width:u32,height:u32,mode:u32,depth:u32,row0:vec4<f32>,row1:vec4<f32>,row2:vec4<f32> }
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var output:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> params:Params;
fn transfer(x:f32)->f32 {
 let a=abs(x); var y=a;
 switch params.mode {
 case 1u: { if a<=0.0031308 {y=12.92*a;} else {y=1.055*pow(a,1.0/2.4)-0.055;} }
 case 2u: { if a<0.018 {y=4.5*a;} else {y=1.099*pow(a,0.45)-0.099;} }
 case 3u: { if a<0.04045 {y=a/12.92;} else {y=pow((a+0.055)/1.055,2.4);} }
 case 4u: { if a<0.081 {y=a/4.5;} else {y=pow((a+0.099)/1.099,1.0/0.45);} }
 default: {}
 }
 return sign(x)*y;
}
fn quantize(value:vec4<f32>)->vec4<f32>{
 if params.depth==32u{return value;}
 let levels=select(65535.0,255.0,params.depth==8u);
 let old_alpha=clamp(value.a,0.0,1.0);let alpha=floor(old_alpha*levels+0.5)/levels;
 var straight=vec3<f32>(0.0);if old_alpha>0.0{straight=value.rgb/old_alpha;}
 return vec4<f32>(floor(clamp(straight,vec3<f32>(0.0),vec3<f32>(1.0))*levels+0.5)/levels*alpha,alpha);
}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){
 if gid.x>=params.width||gid.y>=params.height{return;}
 let xy=vec2<i32>(gid.xy);let p=textureLoad(source,xy,0);var c=vec3<f32>(0.0);
 if p.a!=0.0 {
  if params.mode==0u{c=vec3<f32>(dot(params.row0.xyz,p.rgb),dot(params.row1.xyz,p.rgb),dot(params.row2.xyz,p.rgb));}
  else {let straight=p.rgb/p.a;c=vec3<f32>(transfer(straight.r),transfer(straight.g),transfer(straight.b))*p.a;}
 }
 textureStore(output,xy,quantize(vec4<f32>(c,p.a)));
}
"#;
fn fail(code:&str,message:&str)->crate::Error{error(code,"project-working-color-gpu",message)}
fn pipeline(context:&GpuContext)->Result<Arc<wgpu::ComputePipeline>>{
 static CACHE:OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>>=OnceLock::new();
 let mut cache=CACHE.get_or_init(Default::default).lock().map_err(|_|fail("GPU_ERROR","working color pipeline lock poisoned"))?;
 if let Some(p)=cache.as_ref(){return Ok(p.clone());}
 let _lock=context.pipeline_lock.lock().map_err(|_|fail("GPU_ERROR","shared pipeline lock poisoned"))?;
 let scope=context.device.push_error_scope(wgpu::ErrorFilter::Validation);
 let layout=context.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor{label:Some("project working color ABI"),entries:&[
  wgpu::BindGroupLayoutEntry{binding:0,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Texture{sample_type:wgpu::TextureSampleType::Float{filterable:false},view_dimension:wgpu::TextureViewDimension::D2,multisampled:false},count:None},
  wgpu::BindGroupLayoutEntry{binding:1,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::StorageTexture{access:wgpu::StorageTextureAccess::WriteOnly,format:wgpu::TextureFormat::Rgba32Float,view_dimension:wgpu::TextureViewDimension::D2},count:None},
  wgpu::BindGroupLayoutEntry{binding:2,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Buffer{ty:wgpu::BufferBindingType::Uniform,has_dynamic_offset:false,min_binding_size:std::num::NonZeroU64::new(64)},count:None},
 ]});
 let pl=context.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor{label:Some("project working color layout"),bind_group_layouts:&[Some(&layout)],immediate_size:0});
 let shader=context.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("project working color"),source:wgpu::ShaderSource::Wgsl(WGSL.into())});
 let p=context.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("project working color"),layout:Some(&pl),module:&shader,entry_point:Some("main"),compilation_options:Default::default(),cache:None});
 if let Some(e)=pollster::block_on(scope.pop()){return Err(fail("GPU_SHADER_INVALID",&e.to_string()));}
 let p=Arc::new(p);*cache=Some(p.clone());Ok(p)
}
pub(crate) fn convert(frame:&GpuFrame,space:WorkingSpace,to_working:bool,depth:u8,cancelled:&dyn Fn()->bool)->Result<GpuFrame>{
 if !frame.role().is_color()||!matches!(depth,8|16|32){return Err(fail("INVALID_VALUE","invalid color frame or precision"));}
 if cancelled(){return Err(fail("RENDER_SUPERSEDED","render canceled"));}
 let mode:u32=match (space,to_working){(WorkingSpace::SrgbEncoded,true)=>1,(WorkingSpace::Rec709Encoded,true)=>2,(WorkingSpace::SrgbEncoded,false)=>3,(WorkingSpace::Rec709Encoded,false)=>4,_=>0};
 let matrix:[[_;4];3]=std::array::from_fn(|i|std::array::from_fn(|j|{if j==3{return 0.;}let mut basis=[0.;3];basis[j]=1.; if mode!=0{return basis[i];}let v=if to_working{project_color::from_canonical_rgb(space,basis)}else{project_color::to_canonical_rgb(space,basis)};v[i]}));
 let mut uniform:Vec<u8>=[frame.width(),frame.height(),mode,depth as u32].into_iter().flat_map(u32::to_le_bytes).collect();uniform.extend(matrix.into_iter().flatten().flat_map(f32::to_le_bytes));
 let context=frame.context();let p=pipeline(&context)?;
 let destination=Arc::new(create_frame_texture(&context,frame.width(),frame.height(),"working color result"));
 let input_view=frame.texture().create_view(&Default::default());let output_view=destination.create_view(&Default::default());
 let params=context.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("working color parameters"),contents:&uniform,usage:wgpu::BufferUsages::UNIFORM});
 let bind=context.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("working color conversion"),layout:&p.get_bind_group_layout(0),entries:&[
  wgpu::BindGroupEntry{binding:0,resource:wgpu::BindingResource::TextureView(&input_view)},wgpu::BindGroupEntry{binding:1,resource:wgpu::BindingResource::TextureView(&output_view)},wgpu::BindGroupEntry{binding:2,resource:params.as_entire_binding()},
 ]});
 let mut encoder=context.device.create_command_encoder(&wgpu::CommandEncoderDescriptor{label:Some("working color conversion")});
 {let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("working color conversion"),timestamp_writes:None});pass.set_pipeline(&p);pass.set_bind_group(0,&bind,&[]);pass.dispatch_workgroups(frame.width().div_ceil(8),frame.height().div_ceil(8),1);}
 if cancelled(){return Err(fail("RENDER_SUPERSEDED","render canceled"));}
 context.queue.submit([encoder.finish()]);
 GpuFrame::from_texture(context,destination,frame.width(),frame.height(),frame.time(),ImageRole::Color,depth,depth==32)
}
