//! Isolated screen-depth preview of the existing physical finite lens.
//! Activated only by the explicit owning camera Hardware Depth Blur method.
use std::{cell::RefCell,sync::Arc,time::Duration};
use wgpu::util::DeviceExt;
use crate::{document::Time,gpu_context::GpuContext,gpu_frame::GpuFrame,Result};
pub const MAX_COC:u32=24;
pub const HALO:u32=MAX_COC+1;
thread_local!{
    static PIPELINES:RefCell<Option<(Arc<GpuContext>,Arc<wgpu::ComputePipeline>,Arc<wgpu::ComputePipeline>)>>=const{RefCell::new(None)};
}
pub(crate) fn unsupported(message:&str)->crate::Error{crate::error("DEPTH_DOF_PREVIEW_UNSUPPORTED","depthOfField",message)}
fn fail(e:impl std::fmt::Display)->crate::Error{crate::error("GPU_DEPTH_DOF_PREVIEW","depthOfField",&e.to_string())}
#[derive(Clone,Copy,Debug)]
pub(crate) struct Params{pub crop:[u32;2],pub recip_focus:f32,pub aperture_projection:f32}
impl Params{
    pub(crate) fn valid(self,w:u32,h:u32)->bool{
        self.crop[0].checked_add(2*HALO)==Some(w)&&self.crop[1].checked_add(2*HALO)==Some(h)
        &&self.recip_focus.is_finite()&&self.recip_focus>0.&&self.aperture_projection.is_finite()&&self.aperture_projection>0.
    }
}
fn pipelines(context:&Arc<GpuContext>)->Result<(Arc<wgpu::ComputePipeline>,Arc<wgpu::ComputePipeline>)>{
    PIPELINES.with(|cache|{
        if let Some((owner,c,g))=cache.borrow().as_ref(){if Arc::ptr_eq(owner,context){return Ok((c.clone(),g.clone()));}}
        let scope=context.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module=context.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Depth-map aperture preview"),source:wgpu::ShaderSource::Wgsl(include_str!("../shaders/depth_dof_preview.wgsl").into())});
        let make=|entry|Arc::new(context.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("Depth-map aperture preview"),layout:None,module:&module,entry_point:Some(entry),compilation_options:Default::default(),cache:None}));
        let classify=make("classify");let gather=make("gather");
        if let Some(e)=pollster::block_on(scope.pop()){return Err(fail(e));}
        *cache.borrow_mut()=Some((context.clone(),classify.clone(),gather.clone()));Ok((classify,gather))
    })
}
pub(crate) fn filter(context:&Arc<GpuContext>,source:&wgpu::Texture,depth_guide:&wgpu::Buffer,depth_guide_offset:u32,params:Params,time:Time,precision:u8,hdr:bool,cancelled:&dyn Fn()->bool)->Result<GpuFrame>{
    crate::render::check_cancelled(cancelled)?;
    let [w,h]=[source.size().width,source.size().height];
    if !params.valid(w,h){return Err(fail("invalid depth preview projection or halo"));}
    let required=(u64::from(depth_guide_offset)+u64::from(w)*u64::from(h)).checked_mul(16).ok_or_else(||fail("depth guide extent overflow"))?;
    if depth_guide.size()<required{return Err(fail("missing independent depth/coverage guide plane"));}
    let [cw,ch]=params.crop;
    let [tw,th]=[w.div_ceil(16),h.div_ceil(16)];
    let tile_bytes=u64::from(tw)*u64::from(th)*4;
    let output_bytes=u64::from(cw)*u64::from(ch)*16;
    let mut reservation=context.reserve_transient(tile_bytes+output_bytes+48,"Depth-map aperture preview output and tiles")?;
    let(classify,gather)=pipelines(context)?;
    let scope=context.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let tile=context.device.create_buffer(&wgpu::BufferDescriptor{label:Some("Depth-map CoC tile maximum"),size:tile_bytes,usage:wgpu::BufferUsages::STORAGE,mapped_at_creation:false});
    let bytes=|start:u32|[w,h,cw,ch,HALO,tw,th,MAX_COC,params.recip_focus.to_bits(),params.aperture_projection.to_bits(),start,depth_guide_offset].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>();
    let uniform=context.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("Depth-map aperture preview dimensions and lens"),contents:&bytes(0),usage:wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST});
    let texture=crate::gpu_frame::create_frame_texture(context,cw,ch,"Depth-map aperture preview cropped output");
    let src_view=source.create_view(&Default::default());let out_view=texture.create_view(&Default::default());
    let common=||[
        wgpu::BindGroupEntry{binding:1,resource:depth_guide.as_entire_binding()},
        wgpu::BindGroupEntry{binding:2,resource:tile.as_entire_binding()},
        wgpu::BindGroupEntry{binding:3,resource:uniform.as_entire_binding()},
    ];
    let cgroup=context.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Depth-map classify"),layout:&classify.get_bind_group_layout(0),entries:&common()});
    let mut entries=common().into_iter().collect::<Vec<_>>();
    entries.push(wgpu::BindGroupEntry{binding:0,resource:wgpu::BindingResource::TextureView(&src_view)});
    entries.push(wgpu::BindGroupEntry{binding:4,resource:wgpu::BindingResource::TextureView(&out_view)});
    let ggroup=context.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Depth-map near/far circle gather"),layout:&gather.get_bind_group_layout(0),entries:&entries});
    if let Some(e)=pollster::block_on(scope.pop()){return Err(fail(e));}
    let mut run=|pipe:&wgpu::ComputePipeline,group:&wgpu::BindGroup,extent:[u32;2],label:&str|->Result<()>{
        crate::render::check_cancelled(cancelled)?;
        let mut enc=context.device.create_command_encoder(&Default::default());
        {let stamps=context.compute_pass_timestamp_writes(label);
        let mut pass=enc.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some(label),timestamp_writes:stamps.as_ref().map(|s|s.descriptor())});pass.set_pipeline(pipe);pass.set_bind_group(0,group,&[]);pass.dispatch_workgroups(extent[0],extent[1],1);}
        let idx=context.queue.submit([enc.finish()]);
        reservation.track_submission(&idx);
        context.device.poll(wgpu::PollType::Wait{submission_index:Some(idx),timeout:Some(Duration::from_secs(30))}).map_err(fail)?;
        context.ensure_healthy().map_err(fail)?;Ok(())
    };
    {let _p=crate::profile_capture::scope("3D depth-map preview / classify");
      run(&classify,&cgroup,[tw,th],"3d/depth-dof/classify")?;}
    {let _p=crate::profile_capture::scope("3D depth-map preview / near-far disk gather");
      for start in (0..ch).step_by(64){
        context.queue.write_buffer(&uniform,0,&bytes(start));
        run(&gather,&ggroup,[cw.div_ceil(8),(ch-start).min(64).div_ceil(8)],"3d/depth-dof/near-far-gather")?;
      }}
    // All submissions fenced; output and tiles can be retired normally.
    crate::profile_capture::count("3D depth-map preview native group",1);
    crate::profile_capture::count("3D depth-map preview halo pixels",u64::from(w)*u64::from(h)-u64::from(cw)*u64::from(ch));
    drop(reservation);
    GpuFrame::from_texture(context.clone(),Arc::new(texture),cw,ch,time,crate::render::ImageRole::Color,precision,hdr)
}
