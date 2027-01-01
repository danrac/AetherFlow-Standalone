//! Compact, sampled composition-output video scopes. The source is the
//! resident linear-sRGB composition texture, before display/output transforms.
//! Only integer density bins (never source pixels) cross back to the host.
use crate::{error, gpu_context::GpuContext, gpu_frame::GpuFrame, render::ImageRole, Result};
use std::{sync::{Arc,Mutex,OnceLock,atomic::{AtomicBool,Ordering}},time::Duration};
use wgpu::util::DeviceExt;

pub const SCOPE_GRID: usize=128;
pub const HISTOGRAM_GRID: usize=256;
const MAX_SAMPLE_WIDTH:u32=384;
const MAX_SAMPLE_HEIGHT:u32=216;
const STATUS_WORDS:usize=12;

#[derive(Clone,Copy,Debug,PartialEq,Eq,Default)]
pub enum Mode { #[default] Waveform, Parade, Vector, Histogram }
impl Mode {
    pub const ALL:[Self;4]=[Self::Waveform,Self::Parade,Self::Vector,Self::Histogram];
    pub fn label(self)->&'static str {match self {Self::Waveform=>"Luma waveform",Self::Parade=>"RGB parade",Self::Vector=>"Vectorscope",Self::Histogram=>"Histogram"}}
    fn id(self)->u32 {match self {Self::Waveform=>0,Self::Parade=>1,Self::Vector=>2,Self::Histogram=>3}}
    pub fn words(self)->usize {match self {Self::Waveform|Self::Vector=>SCOPE_GRID*SCOPE_GRID,Self::Parade=>3*SCOPE_GRID*SCOPE_GRID,Self::Histogram=>4*HISTOGRAM_GRID}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Default)]
pub struct Settings {pub mode:Mode,pub extended:bool,pub black_background:bool}
impl Settings {
    pub fn range(self)->[f32;2] {
        if self.mode==Mode::Vector {if self.extended {[-1.,1.]}else{[-0.5,0.5]}}
        else if self.extended {[-0.25,2.]}else{[0.,1.]}
    }
}
#[derive(Clone,Debug)]
pub struct Data {
    pub settings:Settings,
    pub source_extent:[u32;2],
    pub sample_extent:[u32;2],
    pub bins:Vec<u32>,
    pub valid:u32,
    pub transparent:u32,
    pub invalid:u32,
    pub below:[u32;4],
    pub above:[u32;4],
}
fn fail(code:&'static str,msg:impl std::fmt::Display)->crate::Error {error(code,"composition scopes",&msg.to_string())}

const WGSL:&str=r#"
struct Params { dimensions:vec4<u32>, flags:vec4<u32>, limits:vec4<f32> }
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var<storage,read_write> counts:array<atomic<u32>>;
@group(0) @binding(2) var<uniform> params:Params;
fn finite(v:f32)->bool {return (bitcast<u32>(v)&0x7f800000u)!=0x7f800000u;}
fn signal(v:f32)->f32 {
    let m=abs(v);
    let value=select(4.5*m,1.099*pow(m,0.45)-0.099,m>=0.018);
    return select(value,-value,v<0.0);
}
fn bin(v:f32,side:u32,channel:u32)->u32 {
    let status=params.flags.z;
    if v<params.limits.x {atomicAdd(&counts[status+4u+channel],1u);return side;}
    if v>params.limits.y {atomicAdd(&counts[status+8u+channel],1u);return side;}
    let scaled=(v-params.limits.x)/(params.limits.y-params.limits.x);
    return min(side-1u,u32(floor(scaled*f32(side))));
}
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) gid:vec3<u32>) {
    if gid.x>=params.dimensions.z || gid.y>=params.dimensions.w {return;}
    let x=(2u*gid.x+1u)*params.dimensions.x/(2u*params.dimensions.z);
    let y=(2u*gid.y+1u)*params.dimensions.y/(2u*params.dimensions.w);
    let p=textureLoad(source,vec2<i32>(i32(x),i32(y)),0);
    let status=params.flags.z;
    if !finite(p.r)||!finite(p.g)||!finite(p.b)||!finite(p.a)||p.a<0.0||p.a>1.0 {
        atomicAdd(&counts[status+2u],1u);return;
    }
    if p.a==0.0 {
        atomicAdd(&counts[status+1u],1u);
        if params.flags.y==0u {return;}
    }
    var rgb=vec3<f32>(0.0);
    if p.a>0.0 {
        rgb=p.rgb;
        if params.flags.y==0u {rgb=p.rgb/p.a;}
    }
    if !finite(rgb.r)||!finite(rgb.g)||!finite(rgb.b) {atomicAdd(&counts[status+2u],1u);return;}
    let q=vec3<f32>(signal(rgb.r),signal(rgb.g),signal(rgb.b));
    let luma=dot(q,vec3<f32>(0.2126,0.7152,0.0722));
    if !finite(q.r)||!finite(q.g)||!finite(q.b)||!finite(luma) {atomicAdd(&counts[status+2u],1u);return;}
    atomicAdd(&counts[status],1u);
    let col=min(127u,x*128u/params.dimensions.x);
    let mode=params.flags.x;
    if mode==0u {
        let row=bin(luma,128u,0u);
        if row<128u {atomicAdd(&counts[row*128u+col],1u);}
    } else if mode==1u {
        for(var c=0u;c<3u;c+=1u) {
            let row=bin(q[c],128u,c);
            if row<128u {atomicAdd(&counts[c*16384u+row*128u+col],1u);}
        }
    } else if mode==2u {
        let u=(q.b-luma)/(2.0*(1.0-0.0722));
        let v=(q.r-luma)/(2.0*(1.0-0.2126));
        if !finite(u)||!finite(v){atomicAdd(&counts[status+2u],1u);return;}
        let ux=bin(u,128u,0u);
        let vy=bin(v,128u,1u);
        if ux<128u && vy<128u {atomicAdd(&counts[vy*128u+ux],1u);}
    } else {
        for(var c=0u;c<4u;c+=1u) {
            var value=luma;
            if c<3u {value=q[c];}
            let h=bin(value,256u,c);
            if h<256u {atomicAdd(&counts[c*256u+h],1u);}
        }
    }
}
"#;
struct Pipeline {context:Arc<GpuContext>, pipeline:wgpu::ComputePipeline}
static PIPELINE:OnceLock<Mutex<Option<Arc<Pipeline>>>>=OnceLock::new();
fn pipeline(context:Arc<GpuContext>)->Result<Arc<Pipeline>> {
    let mut cache=PIPELINE.get_or_init(Default::default).lock().map_err(|_|fail("GPU_SCOPE_ERROR","scope cache poisoned"))?;
    if let Some(p)=cache.as_ref() {
        if !Arc::ptr_eq(&p.context,&context) {return Err(fail("GPU_CONTEXT_MISMATCH","scope pipeline belongs to a different device"));}
        return Ok(p.clone());
    }
    let guard=context.pipeline_lock.lock().map_err(|_|fail("GPU_SCOPE_ERROR","pipeline lock poisoned"))?;
    let scope=context.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let shader=context.device.create_shader_module(wgpu::ShaderModuleDescriptor {label:Some("Composition scopes"),source:wgpu::ShaderSource::Wgsl(WGSL.into())});
    let layout=context.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {label:Some("Scopes layout"),entries:&[
        wgpu::BindGroupLayoutEntry {binding:0,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Texture{sample_type:wgpu::TextureSampleType::Float{filterable:false},view_dimension:wgpu::TextureViewDimension::D2,multisampled:false},count:None},
        wgpu::BindGroupLayoutEntry {binding:1,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Buffer{ty:wgpu::BufferBindingType::Storage{read_only:false},has_dynamic_offset:false,min_binding_size:wgpu::BufferSize::new(4)},count:None},
        wgpu::BindGroupLayoutEntry {binding:2,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Buffer{ty:wgpu::BufferBindingType::Uniform,has_dynamic_offset:false,min_binding_size:wgpu::BufferSize::new(48)},count:None}
    ]});
    let pipeline_layout=context.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {label:Some("Scopes pipeline layout"),bind_group_layouts:&[Some(&layout)],immediate_size:0});
    let compiled=context.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {label:Some("Composition scopes accumulation"),layout:Some(&pipeline_layout),module:&shader,entry_point:Some("main"),compilation_options:Default::default(),cache:None});
    if let Some(e)=pollster::block_on(scope.pop()){return Err(fail("GPU_SHADER_INVALID",e));}
    drop(guard);
    let p=Arc::new(Pipeline{context,pipeline:compiled});
    *cache=Some(p.clone());
    Ok(p)
}
// Worker caller may cancel before dispatch or after compact readback. A
// dispatched command retains the texture lease until GPU completion.
pub fn compute(frame:&GpuFrame,settings:Settings,cancelled:&AtomicBool)->Result<Data> {
    if frame.role()!=ImageRole::Color || frame.width()==0 || frame.height()==0 {
        return Err(fail("INVALID_IMAGE","scopes require a color frame"));
    }
    if cancelled.load(Ordering::Acquire){return Err(fail("CANCELLED","scope capture cancelled"));}
    let context=frame.context();
    context.ensure_healthy().map_err(|e|fail("GPU_UNAVAILABLE",e))?;
    let pipeline=pipeline(context.clone())?;
    let source_extent=[frame.width(),frame.height()];
    let sample_extent=[frame.width().min(MAX_SAMPLE_WIDTH),frame.height().min(MAX_SAMPLE_HEIGHT)];
    let bins=settings.mode.words();
    let range=settings.range();
    let size=((bins+STATUS_WORDS)*4) as u64;
    let params=[source_extent[0],source_extent[1],sample_extent[0],sample_extent[1],settings.mode.id(),u32::from(settings.black_background),bins as u32,0,range[0].to_bits(),range[1].to_bits(),0,0];
    let bytes=params.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>();
    let params=context.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("Scope params"),contents:&bytes,usage:wgpu::BufferUsages::UNIFORM});
    let output=context.device.create_buffer(&wgpu::BufferDescriptor{label:Some("Scope density bins"),size,usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_SRC|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false});
    let readback=context.device.create_buffer(&wgpu::BufferDescriptor{label:Some("Compact scope readback"),size,usage:wgpu::BufferUsages::MAP_READ|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false});
    let view=frame.texture().create_view(&Default::default());
    let group=context.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Scope source and bins"),layout:&pipeline.pipeline.get_bind_group_layout(0),entries:&[
        wgpu::BindGroupEntry{binding:0,resource:wgpu::BindingResource::TextureView(&view)},
        wgpu::BindGroupEntry{binding:1,resource:output.as_entire_binding()},
        wgpu::BindGroupEntry{binding:2,resource:params.as_entire_binding()}
    ]});
    let mut encoder=context.device.create_command_encoder(&wgpu::CommandEncoderDescriptor{label:Some("Scope reduction")});
    encoder.clear_buffer(&output,0,None);
    {let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("Scope sample grid"),timestamp_writes:None});
        pass.set_pipeline(&pipeline.pipeline);pass.set_bind_group(0,&group,&[]);
        pass.dispatch_workgroups(sample_extent[0].div_ceil(8),sample_extent[1].div_ceil(8),1);}
    encoder.copy_buffer_to_buffer(&output,0,&readback,0,size);
    if cancelled.load(Ordering::Acquire){return Err(fail("CANCELLED","scope capture cancelled"));}
    let submission=context.queue.submit([encoder.finish()]);
    let (tx,rx)=std::sync::mpsc::channel();
    readback.slice(..).map_async(wgpu::MapMode::Read,move|result|{let _=tx.send(result);});
    context.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(30))}).map_err(|e|fail("GPU_READBACK_ERROR",e))?;
    rx.recv_timeout(Duration::from_secs(2)).map_err(|e|fail("GPU_READBACK_ERROR",e))?.map_err(|e|fail("GPU_READBACK_ERROR",e))?;
    let mapped=readback.slice(..).get_mapped_range().map_err(|e|fail("GPU_READBACK_ERROR",e))?;
    let words=mapped.chunks_exact(4).map(|v|u32::from_le_bytes(v.try_into().unwrap())).collect::<Vec<_>>();
    drop(mapped);readback.unmap();
    if cancelled.load(Ordering::Acquire){return Err(fail("CANCELLED","scope capture cancelled"));}
    crate::profile_capture::count("composition scope compact readback bytes",size);
    Ok(Data{settings,source_extent,sample_extent,bins:words[..bins].to_vec(),valid:words[bins],transparent:words[bins+1],invalid:words[bins+2],below:words[bins+4..bins+8].try_into().unwrap(),above:words[bins+8..bins+12].try_into().unwrap()})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_wgsl_validates() {
        let module=wgpu::naga::front::wgsl::parse_str(WGSL).unwrap();
        wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(),wgpu::naga::valid::Capabilities::all()).validate(&module).unwrap();
    }
    #[test]
    #[ignore = "requires native GPU: scope bin and alpha/HDR oracles"]
    fn composition_scope_known_ramp_primaries_alpha_and_hdr() {
        use crate::{document::Time,render::Image};
        let time=Time::new(0,1).unwrap();
        let image=Image{role:ImageRole::Color,width:6,height:1,time,pixels:vec![
            [1.,0.,0.,1.],[0.,1.,0.,1.],[0.,0.,1.,1.],[0.09,0.09,0.09,0.5],
            [0.;4],[4.,-0.1,0.1,1.]
        ]};
        let source=GpuFrame::upload_image(&image,32,true).unwrap();
        let cancel=AtomicBool::new(false);
        let measure=|mode,extended,black_background|compute(&source,Settings{mode,extended,black_background},&cancel).unwrap();
        let wave=measure(Mode::Waveform,false,false);
        let col=|x:usize|x*128/6;
        for (x,row) in [(0,27),(1,91),(2,9),(3,52)] {
            assert_eq!(wave.bins[row*128+col(x)],1,"wave x={x} row={row}");
        }
        assert_eq!(wave.valid,5);assert_eq!(wave.transparent,1);assert_eq!(wave.invalid,0);
        let parade=measure(Mode::Parade,false,false);
        assert_eq!(parade.bins[127*128+col(0)],1);
        assert_eq!(parade.bins[16384+127*128+col(1)],1);
        assert_eq!(parade.bins[32768+127*128+col(2)],1);
        assert_eq!(parade.above[0],1);assert_eq!(parade.below[1],1);
        let hist=measure(Mode::Histogram,false,false);
        assert_eq!(hist.bins[255],1);
        assert_eq!(hist.bins[256+255],1);
        assert_eq!(hist.bins[512+255],1);
        assert_eq!(hist.above[0],1);assert_eq!(hist.below[1],1);
        let vector=measure(Mode::Vector,false,false);
        // Rec.709 red: Cb=-0.11457, Cr=+0.5. Neutral gray at Cb=Cr=0.
        assert_eq!(vector.bins[127*128+49],1);
        assert_eq!(vector.bins[63*128+63]+vector.bins[63*128+64]+vector.bins[64*128+63]+vector.bins[64*128+64],1);
        let black=measure(Mode::Waveform,false,true);
        assert_eq!(black.valid,6);assert_eq!(black.bins[col(4)],1);
        let wide=measure(Mode::Parade,true,false);
        assert_eq!(wide.below[1],1); // signed OETF of -0.1 is < -0.25
        assert_eq!(wide.above[0],0); // OETF of 4 = 1.952, visible in extended range
        let cancelled=AtomicBool::new(true);
        assert!(compute(&source,Settings::default(),&cancelled).is_err());
    }

    #[test]
    #[ignore = "requires native GPU: actual editable composition bars and waveform"]
    fn composition_scope_native_color_bars_fixture() {
        use crate::{document::Time,editor,render};
        let mut doc=editor::blank();
        let comp=doc.composition_mut();
        comp.width=640;comp.height=320;
        let base=comp.layers[0].clone();
        comp.layers.clear();comp.layer_order.clear();
        for (i,color) in [[0.,0.,0.,1.],[1.,0.,0.,1.],[0.,1.,0.,1.],[0.,0.,1.,1.],[1.,1.,1.,1.]].into_iter().enumerate(){
            let mut layer=base.clone();
            layer.id=format!("scope-bar-{i}");layer.name=["Black","Red","Green","Blue","White"][i].into();
            layer.position=[(i*128) as f64,0.];layer.size=[128.,320.];layer.color_linear=color;layer.source=None;
            comp.layer_order.push(layer.id.clone());comp.layers.push(layer);
        }
        editor::materialize_sources(&mut doc).unwrap();
        doc.validate().unwrap();
        let source=render::at_time_gpu_cancelable(&doc,Time::new(0,1).unwrap(),&||false).unwrap();
        let cancel=AtomicBool::new(false);
        let wave=compute(&source,Settings::default(),&cancel).unwrap();
        assert_eq!(wave.source_extent,[640,320]);assert_eq!(wave.sample_extent,[384,216]);
        for (x,row) in [(12,0),(38,27),(64,91),(89,9),(115,127)] {
            assert!(wave.bins[row*128+x]>0,"bar {x} expected waveform row {row}");
        }
        assert_eq!(wave.valid,384*216);assert_eq!(wave.transparent,0);
        let parade=compute(&source,Settings{mode:Mode::Parade,..Default::default()},&cancel).unwrap();
        assert!(parade.bins[127*128+38]>0);
        assert!(parade.bins[16384+127*128+64]>0);
        assert!(parade.bins[32768+127*128+89]>0);
        if let Some(path)=std::env::var_os("AF_SCOPE_FIXTURE"){
            std::fs::write(path,doc.serialize().unwrap()).unwrap();
        }
    }

}
