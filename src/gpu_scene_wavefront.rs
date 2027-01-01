//! Opt-in native wavefront GI, chunk-local reusable scratch, full native frame.
//! Independent AetherFlow implementation; no third-party source imported.
use crate::{error,gpu::Gpu,Result,gpu_scene_wavefront_batch::{Plan,Chunk}};
use wgpu::util::DeviceExt;
use std::time::Instant;
fn fail(e:impl std::fmt::Display)->crate::Error{error("WAVEFRONT_SCENE_ERROR","scene3d",&e.to_string())}
pub(crate) fn shader_source(mut s:String,deferred:bool)->Result<String>{
    fn edit(s:&mut String,old:&str,new:&str,n:usize)->Result<()>{
        if s.matches(old).count()!=n{return Err(fail(format!("capture shader anchor count: {old}")));}
        *s=s.replace(old,new);Ok(())
    }
    // Capture the actual winning directional opaque sample AFTER normal and
    // mapped material evaluation, with reference GI result from stock function.
    edit(&mut s,"    var winning_guide=vec4<u32>(0u);","    var winning_guide=vec4<u32>(0u);\n    var winning_probe=GIProbeState();",1)?;
    edit(&mut s,"        var candidate_guide=vec4<u32>(0u);","        var candidate_guide=vec4<u32>(0u);\n        var candidate_probe=GIProbeState();",1)?;
    edit(&mut s,"let gi=indirect_diffuse_directional(base,point,n,view,geometric_normal,color,model.z,model.w,bounce_count);gi_residual=gi;rgb+=gi;",
        "let gi=indirect_diffuse_directional(base,point,n,view,geometric_normal,color,model.z,model.w,bounce_count);gi_residual=gi;rgb+=gi;\n                            if triangle_vector(base,69u).w==0.0 && diffuse_depth(base)==1u && (u32(triangle_vector(base,57u).w)&2u)!=0u && bounce_count<=128u {candidate_probe=GIProbeState(vec4<u32>(base,bounce_count,1u,0u),vec4<f32>(point,model.w),vec4<f32>(n,0.0),vec4<f32>(view,0.0),vec4<f32>(geometric_normal,0.0),vec4<f32>(color,model.z),vec4<f32>(gi,1.0));}",1)?;
    edit(&mut s,"                winning_guide=vec4<u32>(0u);\n            }\n            continue;","                winning_guide=vec4<u32>(0u);\n                winning_probe=GIProbeState();\n            }\n            continue;",1)?;
    edit(&mut s,"        winning_guide=candidate_guide;","        winning_guide=candidate_guide;\n        winning_probe=candidate_probe;\n        if rgba.a!=1.0 || mask!=0u {winning_probe=GIProbeState();}",1)?;
    edit(&mut s,"        winning_guide=vec4<u32>(0u);\n    }\n    accumulated += result / f32(samples);","        winning_guide=vec4<u32>(0u);\n        winning_probe=GIProbeState();\n    }\n    gi_probe_states[(local_id.y*batch_origin.z+local_id.x)*samples+sample]=winning_probe;\n    accumulated += result / f32(samples);",1)?;
    if deferred{
        edit(&mut s,"let gi=indirect_diffuse_directional(base,point,n,view,geometric_normal,color,model.z,model.w,bounce_count);gi_residual=gi;rgb+=gi;",
        "var gi=vec3<f32>(0.0);\n                            if !(triangle_vector(base,69u).w==0.0 && diffuse_depth(base)==1u && (u32(triangle_vector(base,57u).w)&2u)!=0u && bounce_count<=128u){gi=indirect_diffuse_directional(base,point,n,view,geometric_normal,color,model.z,model.w,bounce_count);}\n                            gi_residual=gi;rgb+=gi;",1)?;
    }
    s.push_str(include_str!("../shaders/wavefront_gi_native.wgsl"));Ok(s)
}
/// Certified opaque capture only. The exact stock recompose remains the
/// author of all final color/alpha/guide pixels and verifies every queued
/// probe state. Keep original full capture for unsafe packets/partial alpha.
pub(crate) fn visibility_capture_source(mut s:String,optical_maps:bool)->Result<String>{
    const AO:&str="            let ao=triangle_vector(base,23u);";
    const COLOR:&str="            var color = triangle_vector(base,8u).xyz*object_color;";
    const END:&str="            let receiver=u32(triangle_vector(base,57u).z);";
    if s.matches(AO).count()!=1||s.matches(COLOR).count()!=1{return Err(fail("visibility-only capture anchors changed"));}
    let start=s.find(COLOR).ok_or_else(||fail("visibility-only capture albedo missing"))?;
    let end=start+s[start..].find(END).ok_or_else(||fail("visibility-only capture albedo end missing"))?;
    // Reuse the identical albedo/alpha source expression and order. Do not
    // rewrite its sampling/LOD/texture math or approximate color.
    let color=&s[start..end];
    let optical_guard=if optical_maps{" && triangle_vector(base,63u).w==0.0"}else{""};
    let early=format!(r#"
            // The native wavefront host has already refused transmissive,
            // wire, image-plane, catcher/holdout, reflection and multi-bounce
            // packets. Recheck at the sample as a defensive local guard.
            if rgba.a==1.0 && triangle_vector(base,70u).x<=0.5 && triangle_vector(base,70u).y<=0.5
                && triangle_vector(base,69u).w==0.0 && (data[base+2u]&7u)==0u
                && triangle_vector(base,23u).w==0.0 && diffuse_depth(base)<=1u{optical_guard} {{
                let capture_original_alpha=rgba.a;
{color}
                if rgba.a==1.0 {{
                    // SSS contribution affects RGB only; preserve the actual
                    // albedo weight consumed by directional GI probe state.
                    let medium_id=u32(triangle_vector(base,48u).w);
                    if medium_id>=65536u {{
                        let weight=triangle_vector(base,52u).w*(1.0-model.z);
                        color*=1.0-weight;
                    }}
                    let bounce_count=u32(triangle_vector(base,55u).w);
                    if bounce_count>0u && (u32(triangle_vector(base,57u).w)&1u)!=0u
                        && model.y>0.0 && any((1.0-model.z)*color>vec3<f32>(0.0))
                        && triangle_vector(base,70u).z>1.5 && diffuse_depth(base)==1u
                        && (u32(triangle_vector(base,57u).w)&2u)!=0u && bounce_count<=128u {{
                        candidate_probe=GIProbeState(vec4<u32>(base,bounce_count,1u,0u),
                            vec4<f32>(point,model.w),vec4<f32>(n,0.0),vec4<f32>(view,0.0),
                            vec4<f32>(geometric_normal,0.0),vec4<f32>(color,model.z),vec4<f32>(0.0,0.0,0.0,1.0));
                    }}
                    depth=legacy_z;
                    // Capture RGB/guides are not read by ray/gather and are
                    // overwritten by the exact stock recompose. Retain alpha
                    // and depth visibility exactly; do not publish this pass.
                    result=vec4<f32>(0.0,0.0,0.0,rgba.a);
                    winning_spec=vec4<f32>(0.0);
                    winning_guide=vec4<u32>(0u);
                    winning_probe=candidate_probe;
                    continue;
                }}
                // Partial/zero texture coverage must run original capture
                // path from its unchanged input alpha (same original sample).
                rgba.a=capture_original_alpha;
            }}
"#);
    s=s.replacen(AO,&format!("{early}{AO}"),1);
    Ok(s)
}

// Second complete native shading pass: only the exact matching original
// winner and source count use queued GI. Everything else retains stock.
pub(crate) fn recompose_source(mut s:String)->Result<String>{
    fn edit(s:&mut String,old:&str,new:&str,n:usize)->Result<()>{
        if s.matches(old).count()!=n{return Err(fail(format!("visibility recompose shader anchor count: {old}")));}
        *s=s.replace(old,new);Ok(())
    }
    // Only certified original final opaque state can suppress additive GI
    // on transient earlier depth winners. Color never determines coverage
    // or depth in the ordinary winning path. All other shading remains.
    edit(&mut s,"    var winning_guide=vec4<u32>(0u);","    var winning_guide=vec4<u32>(0u);\n    let probe_index=(local_id.y*batch_origin.z+local_id.x)*samples+sample;\n    let captured=gi_probe_states[probe_index];\n    var winning_queued=false;\n    var skipped_transient=0u;",1)?;
    edit(&mut s,"        var candidate_guide=vec4<u32>(0u);","        var candidate_guide=vec4<u32>(0u);\n        var candidate_queued=false;",1)?;
    edit(&mut s,"            if bounce_count>0u && triangle_vector(base,69u).w<1.0 {","            if bounce_count>0u && triangle_vector(base,69u).w<1.0 {\n                if captured.state_info.z==1u && captured.state_info.x!=base {skipped_transient+=1u;}else{",1)?;
    edit(&mut s,"let gi=indirect_diffuse_directional(base,point,n,view,geometric_normal,color,model.z,model.w,bounce_count);gi_residual=gi;rgb+=gi;",
        "var gi=vec3<f32>(0.0);\n                            if captured.state_info.z==1u && captured.state_info.x==base && captured.state_info.y==bounce_count && all(captured.point_ior==vec4<f32>(point,model.w)) && all(captured.normal.xyz==n) && all(captured.view.xyz==view) && all(captured.geometric.xyz==geometric_normal) && all(captured.color_metal==vec4<f32>(color,model.z)){gi=gi_probe_sums[probe_index*2u+1u].xyz;candidate_queued=true;}else{gi=indirect_diffuse_directional(base,point,n,view,geometric_normal,color,model.z,model.w,bounce_count);}\n                            gi_residual=gi;rgb+=gi;",1)?;
    edit(&mut s,"            let env=triangle_vector(base,57u);","                } // close transient GI visibility guard\n            let env=triangle_vector(base,57u);",1)?;
    edit(&mut s,"                winning_guide=vec4<u32>(0u);\n            }\n            continue;","                winning_guide=vec4<u32>(0u);\n                winning_queued=false;\n            }\n            continue;",1)?;
    edit(&mut s,"        winning_guide=candidate_guide;","        winning_guide=candidate_guide;\n        winning_queued=candidate_queued && rgba.a==1.0 && mask==0u;",1)?;
    edit(&mut s,"        winning_guide=vec4<u32>(0u);\n    }\n    accumulated += result / f32(samples);","        winning_guide=vec4<u32>(0u);\n        winning_queued=false;\n    }\n    gi_probe_states[probe_index].state_info.w=(min(skipped_transient,0x7fffffffu)<<1u)|select(0u,1u,winning_queued);\n    accumulated += result / f32(samples);",1)?;
    s.push_str(include_str!("../shaders/wavefront_gi_native.wgsl"));Ok(s)
}

const STATE_BYTES:u64=112;
const RAY_BYTES:u64=32;
const SCRATCH_CAP:u64=64*1024*1024;
pub(crate) fn band_plan(w:u32,h:u32,samples:u32,stride:u32)->Option<(crate::gpu_scene_wavefront_ring::Plan,u64)>{
    let mut p=Plan::new(w,h,samples,stride,SCRATCH_CAP)?;
    let ring=crate::gpu_scene_wavefront_ring::Plan::new(w,h,p.band_rows())?;
    let mut max_states=0u32;let mut max_tasks=0u32;let mut chunks=0u64;
    while let Some(c)=p.next(){max_states=max_states.max(c.state_count);max_tasks=max_tasks.max(c.ray_tasks);chunks+=1;}
    let scratch=u64::from(max_states)*(STATE_BYTES+32)+u64::from(max_tasks)*RAY_BYTES+chunks*32+16;
    if scratch>SCRATCH_CAP{return None;}Some((ring,scratch))
}
pub(crate) fn ring_stock_source(s:&str)->Result<String>{
    let decl="@group(0) @binding(3) var<uniform> batch_origin: vec4<u32>;";
    let index="let index=id.y*data[0]+id.x;";
    if s.matches(decl).count()!=1||s.matches(index).count()!=1{return Err(fail("ring stock shader anchor changed"));}
    Ok(s.replace(decl,&format!("{decl}\n@group(0) @binding(13) var<uniform> band_ring:vec4<u32>;"))
        .replace(index,"let index=(id.y%band_ring.x)*data[0]+id.x;"))
}
pub(crate) struct Resources{
    chunks:Vec<Chunk>, stride:u32,
    states:wgpu::Buffer,_rays:wgpu::Buffer,_sums:wgpu::Buffer,params:wgpu::Buffer,
    validation:wgpu::Buffer,metadata_readback:wgpu::Buffer,metadata_size:u64,
    capture_pipeline:wgpu::ComputePipeline,ray_pipeline:wgpu::ComputePipeline,
    gather_pipeline:wgpu::ComputePipeline,recompose_pipeline:wgpu::ComputePipeline,
    validate_pipeline:wgpu::ComputePipeline,
    capture_group:wgpu::BindGroup,ray_group:wgpu::BindGroup,gather_group:wgpu::BindGroup,
    recompose_group:wgpu::BindGroup,validate_group:wgpu::BindGroup,
    _lease:crate::gpu_context::TransientReservation,
}
fn binding(n:u32,buf:&wgpu::Buffer)->wgpu::BindGroupEntry<'_>{
    wgpu::BindGroupEntry{binding:n,resource:buf.as_entire_binding()}
}
impl Resources{
    /// One reusable scratch allocation + prebuilt pipelines/bind groups for
    /// every local chunk in this full native frame. Admission is optional:
    /// caller falls back to original bounded render on unsupported limits.
    pub(crate) fn new(g:&Gpu,w:u32,h:u32,samples:u32,stride:u32,stock_source:&str,optical_maps:bool,
        input:&wgpu::Buffer,atlas:&wgpu::Buffer,base_entries:&[wgpu::BindGroupEntry<'_>])->Result<Self>{
        let mut plan=Plan::new(w,h,samples,stride,SCRATCH_CAP)
            .ok_or_else(||fail("wavefront scratch admission refused"))?;
        let mut chunks=Vec::new();while let Some(c)=plan.next(){chunks.push(c);}
        let max_states=chunks.iter().map(|c|c.state_count).max().ok_or_else(||fail("empty wavefront plan"))?;
        let max_tasks=chunks.iter().map(|c|c.ray_tasks).max().unwrap();
        let states_size=u64::from(max_states)*STATE_BYTES;
        let rays_size=u64::from(max_tasks)*RAY_BYTES;
        let sums_size=u64::from(max_states)*32;
        let metadata_size=u64::try_from(chunks.len()).map_err(fail)?.checked_mul(16).ok_or_else(||fail("metadata allocation overflow"))?;
        let total=states_size+rays_size+sums_size+metadata_size*2+16;
        let limits=g.device.limits();
        if total>SCRATCH_CAP || [states_size,rays_size,sums_size,metadata_size].iter().any(|&s|s>limits.max_storage_buffer_binding_size as u64||s>limits.max_buffer_size)
            || max_tasks.div_ceil(64)>limits.max_compute_workgroups_per_dimension
            || max_states.div_ceil(64)>limits.max_compute_workgroups_per_dimension {
            return Err(fail("wavefront device scratch/dispatch limit"));
        }
        let lease=g.context.reserve_transient(total,"native wavefront reusable scratch")?;
        let make=|label,size,usage|g.device.create_buffer(&wgpu::BufferDescriptor{label:Some(label),size,usage,mapped_at_creation:false});
        let states=make("Reusable native GI local state",states_size,wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_DST);
        let rays=make("Reusable original ray contribution slots",rays_size,wgpu::BufferUsages::STORAGE);
        let sums=make("Reusable canonical GI sums",sums_size,wgpu::BufferUsages::STORAGE);
        let validation=make("Per-chunk GI visibility validation metadata",metadata_size,wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_SRC);
        let metadata_readback=make("Single final wavefront metadata readback",metadata_size,wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ);
        let params=g.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("Local GI task extent"),contents:&[0;16],usage:wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST});
        let capture_source=shader_source(stock_source.to_owned(),true)?;
        // Only the existing admitted wavefront route reaches this constructor.
        // An anchor change is a compatibility refusal, not a render failure.
        let optimized_capture=visibility_capture_source(capture_source.clone(),optical_maps).ok();
        let recompose_source=recompose_source(stock_source.to_owned())?;
        let validation_scope=g.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module=g.device.create_shader_module(wgpu::ShaderModuleDescriptor{
            label:Some("Native wavefront capture and ray stages"),source:wgpu::ShaderSource::Wgsl(capture_source.into())});
        let recompose_module=g.device.create_shader_module(wgpu::ShaderModuleDescriptor{
            label:Some("Native wavefront actual recompose"),source:wgpu::ShaderSource::Wgsl(recompose_source.into())});
        let make_pipeline=|module:&wgpu::ShaderModule,entry:&'static str,label:&'static str|g.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{
            label:Some(label),layout:None,module,entry_point:Some(entry),compilation_options:Default::default(),cache:None});
        // Ray/gather/validate and final recomposition always compile from
        // their original module, not from the optional visibility shader.
        let ray_pipeline=make_pipeline(&module,"gi_probe_ray","Native original GI ray queue");
        let gather_pipeline=make_pipeline(&module,"gi_probe_gather","Native canonical GI gather");
        let validate_pipeline=make_pipeline(&module,"gi_probe_validate","Native final state validation metadata");
        let recompose_pipeline=make_pipeline(&recompose_module,"main","Native final visible-state GI recompose");
        let mut capture_entries=base_entries.to_vec();capture_entries.push(binding(8,&states));
        let make_capture_group=|pipeline:&wgpu::ComputePipeline|g.device.create_bind_group(&wgpu::BindGroupDescriptor{
            label:Some("Native capture resident scene and local state"),layout:&pipeline.get_bind_group_layout(0),entries:&capture_entries});
        // Isolate optional pipeline/layout validation. If a backend cannot
        // admit it, retain the exact original capture and shared admission.
        // Neither attempt publishes pixels; no extra persistent scratch.
        let accelerated=optimized_capture.and_then(|source|{
            let attempt=g.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let optimized_module=g.device.create_shader_module(wgpu::ShaderModuleDescriptor{
                label:Some("Native certified visibility-only wavefront capture"),source:wgpu::ShaderSource::Wgsl(source.into())});
            let pipeline=make_pipeline(&optimized_module,"main","Native local visibility-only wavefront state capture");
            if pollster::block_on(attempt.pop()).is_some(){return None;}
            let attempt=g.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let group=make_capture_group(&pipeline);
            if pollster::block_on(attempt.pop()).is_some(){return None;}
            Some((pipeline,group))
        });
        let (capture_pipeline,capture_group)=if let Some(pair)=accelerated{
            crate::profile_capture::count("3D wavefront visibility-only capture admitted",1);pair
        }else{
            crate::profile_capture::count("3D wavefront visibility-only capture compatibility fallback",1);
            let pipeline=make_pipeline(&module,"main","Native local wavefront state capture");
            let group=make_capture_group(&pipeline);(pipeline,group)
        };
        let mut recompose_entries=capture_entries;recompose_entries.push(binding(10,&sums));
        let recompose_group=g.device.create_bind_group(&wgpu::BindGroupDescriptor{
            label:Some("Native actual recompose resident scene and queued GI"),layout:&recompose_pipeline.get_bind_group_layout(0),entries:&recompose_entries});
        let ray_group=g.device.create_bind_group(&wgpu::BindGroupDescriptor{
            label:Some("Native GI ray tasks"),layout:&ray_pipeline.get_bind_group_layout(0),entries:&[binding(0,input),binding(6,atlas),binding(8,&states),binding(9,&rays),binding(11,&params)]});
        let gather_group=g.device.create_bind_group(&wgpu::BindGroupDescriptor{
            label:Some("Native original-order GI gather"),layout:&gather_pipeline.get_bind_group_layout(0),entries:&[binding(8,&states),binding(9,&rays),binding(10,&sums),binding(11,&params)]});
        let validate_group=g.device.create_bind_group(&wgpu::BindGroupDescriptor{
            label:Some("Native final state validation"),layout:&validate_pipeline.get_bind_group_layout(0),entries:&[binding(8,&states),binding(11,&params),binding(12,&validation)]});
        if let Some(e)=pollster::block_on(validation_scope.pop()){return Err(fail(e));}
        crate::profile_capture::count("3D wavefront fixed resident scratch allocation bytes",total);
        Ok(Self{chunks,stride,states,_rays:rays,_sums:sums,params,validation,metadata_readback,metadata_size,
            capture_pipeline,ray_pipeline,gather_pipeline,recompose_pipeline,validate_pipeline,
            capture_group,ray_group,gather_group,recompose_group,validate_group,_lease:lease})
    }
    /// Existing resident scene/atlas/BVH already prepared and immutable.
    /// All local output writes target original full-frame buffers. No
    /// per-chunk CPU readback; validate metadata once before final filter.
    /// Experimental ring output: all global rays unchanged; validate and
    /// exact-stock-repair each completed band before any neighbor filter.
    /// The caller writes one full native output texture, never partial publish.
    pub(crate) fn render_banded(&self,g:&Gpu,origin:&wgpu::Buffer,stock_pipeline:&wgpu::ComputePipeline,
        stock_group:&wgpu::BindGroup,ring:&crate::gpu_scene_wavefront_ring::Plan,
        cancelled:&dyn Fn()->bool,mut filter:impl FnMut(crate::gpu_scene_wavefront_ring::Span)->Result<()>)->Result<()>{
        let bytes=|v:[u32;4]|v.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>();
        let dispatch=|pipeline:&wgpu::ComputePipeline,group:&wgpu::BindGroup,groups:[u32;2],
            label:&'static str,clear:bool|->Result<()>{
            crate::render::check_cancelled(cancelled)?;
            let start=Instant::now();let mut encoder=g.device.create_command_encoder(&Default::default());
            if clear{encoder.clear_buffer(&self.states,0,None);}
            {
                let timestamps=g.context.compute_pass_timestamp_writes(label);
                let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some(label),timestamp_writes:timestamps.as_ref().map(|t|t.descriptor())});
                pass.set_pipeline(pipeline);pass.set_bind_group(0,group,&[]);pass.dispatch_workgroups(groups[0],groups[1],1);
            }
            let submission=g.context.submit_scene_fence(encoder.finish());
            {
                let _wait=crate::profile_capture::scope("3D resident GPU / completion wait (host)");
                g.context.wait_scene_fence(&submission,std::time::Duration::from_secs(30)).map_err(fail)?;
            }
            if !g.failure_messages().is_empty(){return Err(fail("device failure"));}
            crate::profile_capture::count("3D wavefront completed stage submissions",1);
            crate::profile_capture::count("3D wavefront stage elapsed us",start.elapsed().as_micros().min(u128::from(u64::MAX)) as u64);
            Ok(())
        };

        let mut begin=0usize;
        let mut previous=None;
        while begin<self.chunks.len(){
            let first=&self.chunks[begin];let y=first.origin_pixels[1];
            let mut end=begin+1;while end<self.chunks.len()&&self.chunks[end].origin_pixels[1]==y{end+=1;}
            let band=crate::gpu_scene_wavefront_ring::Span{y,rows:first.native_extent[1]};
            if band.y%ring.band_rows!=0||band.rows>ring.band_rows||band.end()>ring.height{return Err(fail("invalid ring band plan"));}
            for c in &self.chunks[begin..end]{
            crate::render::check_cancelled(cancelled)?;
            g.queue.write_buffer(origin,0,&bytes([c.origin_pixels[0],c.origin_pixels[1],c.groups[0]*8,c.groups[1]*8]));
            g.queue.write_buffer(&self.params,0,&bytes([c.state_count,self.stride,c.chunk_index,0]));
            // Clear padded invalid edge slots; capture writes every real
            // per-sample state. No stale ray slots are admitted.
            dispatch(&self.capture_pipeline,&self.capture_group,c.groups,"3d/wavefront/capture",true)?;
            dispatch(&self.ray_pipeline,&self.ray_group,[c.ray_tasks.div_ceil(64),1],"3d/wavefront/rays",false)?;
            dispatch(&self.gather_pipeline,&self.gather_group,[c.state_count.div_ceil(64),1],"3d/wavefront/gather",false)?;
            dispatch(&self.recompose_pipeline,&self.recompose_group,c.groups,"3d/wavefront/recompose",false)?;
            dispatch(&self.validate_pipeline,&self.validate_group,[1,1],"3d/wavefront/validate",false)?;
            crate::profile_capture::count("3D wavefront completed local chunks",1);

            }
            // Read only this band's tiny validation records, while all
            // relevant source rows remain resident. No color readback.
            crate::render::check_cancelled(cancelled)?;
            let metadata_size=(end-begin)as u64*16;
            let mut encoder=g.device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(&self.validation,begin as u64*16,&self.metadata_readback,0,metadata_size);
            let submission=g.context.submit_scene_fence(encoder.finish());
            let slice=self.metadata_readback.slice(0..metadata_size);let(tx,rx)=std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read,move|r|{let _=tx.send(r);});
            g.context.wait_scene_fence(&submission,std::time::Duration::from_secs(30)).map_err(fail)?;
            rx.recv_timeout(std::time::Duration::from_secs(2)).map_err(fail)?.map_err(fail)?;
            let mapped=slice.get_mapped_range().map_err(fail)?;
            let mut fallback=Vec::new();
            for (local,r) in mapped.chunks_exact(16).enumerate(){
                let word=|j:usize|u32::from_le_bytes(r[j*4..j*4+4].try_into().unwrap());
                let (active,used,skipped,paths)=(word(0),word(1),word(2),word(3));
                crate::profile_capture::count("3D wavefront captured final states",u64::from(active));
                crate::profile_capture::count("3D wavefront actual recomposed states",u64::from(used));
                crate::profile_capture::count("3D wavefront skipped transient GI evaluations",u64::from(skipped));
                crate::profile_capture::count("3D wavefront original queued ray paths",u64::from(paths));
                if active!=used{fallback.push(begin+local);}
            }
            drop(mapped);self.metadata_readback.unmap();
            crate::profile_capture::count("3D wavefront band metadata readbacks",1);
            for i in fallback{
                let c=self.chunks[i];crate::profile_capture::count("3D wavefront exact stock fallback chunks",1);
                for gy in 0..c.groups[1]{for gx in 0..c.groups[0]{
                    crate::render::check_cancelled(cancelled)?;
                    g.queue.write_buffer(origin,0,&bytes([c.origin_pixels[0]+gx*8,c.origin_pixels[1]+gy*8,0,0]));
                    dispatch(stock_pipeline,stock_group,[1,1],"3d/wavefront/stock-fallback",false)?;
                }}
            }
            // With 2*band_rows+8 row slots, previous band and all of its
            // original radius-4 neighbors have been shaded and validated.
            if let Some(span)=previous{filter(span)?;}
            previous=Some(band);begin=end;
        }
        if let Some(span)=previous{filter(span)?;}
        crate::profile_capture::count("3D wavefront logical full-frame ring filter complete",1);
        crate::render::check_cancelled(cancelled)
    }
    pub(crate) fn render(&self,g:&Gpu,origin:&wgpu::Buffer,stock_pipeline:&wgpu::ComputePipeline,
        stock_group:&wgpu::BindGroup,cancelled:&dyn Fn()->bool)->Result<()>{
        let bytes=|v:[u32;4]|v.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>();
        let dispatch=|pipeline:&wgpu::ComputePipeline,group:&wgpu::BindGroup,groups:[u32;2],
            label:&'static str,clear:bool|->Result<()>{
            crate::render::check_cancelled(cancelled)?;
            let start=Instant::now();let mut encoder=g.device.create_command_encoder(&Default::default());
            if clear{encoder.clear_buffer(&self.states,0,None);}
            {
                let timestamps=g.context.compute_pass_timestamp_writes(label);
                let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some(label),timestamp_writes:timestamps.as_ref().map(|t|t.descriptor())});
                pass.set_pipeline(pipeline);pass.set_bind_group(0,group,&[]);pass.dispatch_workgroups(groups[0],groups[1],1);
            }
            let submission=g.context.submit_scene_fence(encoder.finish());
            {
                let _wait=crate::profile_capture::scope("3D resident GPU / completion wait (host)");
                g.context.wait_scene_fence(&submission,std::time::Duration::from_secs(30)).map_err(fail)?;
            }
            if !g.failure_messages().is_empty(){return Err(fail("device failure"));}
            crate::profile_capture::count("3D wavefront completed stage submissions",1);
            crate::profile_capture::count("3D wavefront stage elapsed us",start.elapsed().as_micros().min(u128::from(u64::MAX)) as u64);
            Ok(())
        };
        for c in &self.chunks{
            crate::render::check_cancelled(cancelled)?;
            g.queue.write_buffer(origin,0,&bytes([c.origin_pixels[0],c.origin_pixels[1],c.groups[0]*8,c.groups[1]*8]));
            g.queue.write_buffer(&self.params,0,&bytes([c.state_count,self.stride,c.chunk_index,0]));
            // Clear padded invalid edge slots; capture writes every real
            // per-sample state. No stale ray slots are admitted.
            dispatch(&self.capture_pipeline,&self.capture_group,c.groups,"3d/wavefront/capture",true)?;
            dispatch(&self.ray_pipeline,&self.ray_group,[c.ray_tasks.div_ceil(64),1],"3d/wavefront/rays",false)?;
            dispatch(&self.gather_pipeline,&self.gather_group,[c.state_count.div_ceil(64),1],"3d/wavefront/gather",false)?;
            dispatch(&self.recompose_pipeline,&self.recompose_group,c.groups,"3d/wavefront/recompose",false)?;
            dispatch(&self.validate_pipeline,&self.validate_group,[1,1],"3d/wavefront/validate",false)?;
            crate::profile_capture::count("3D wavefront completed local chunks",1);
        }
        crate::render::check_cancelled(cancelled)?;
        let mut encoder=g.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.validation,0,&self.metadata_readback,0,self.metadata_size);
        let submission=g.context.submit_scene_fence(encoder.finish());
        let slice=self.metadata_readback.slice(..);let (tx,rx)=std::sync::mpsc::channel();slice.map_async(wgpu::MapMode::Read,move|r|{let _=tx.send(r);});
        g.context.wait_scene_fence(&submission,std::time::Duration::from_secs(30)).map_err(fail)?;
        rx.recv_timeout(std::time::Duration::from_secs(2)).map_err(fail)?.map_err(fail)?;
        let mapped=slice.get_mapped_range().map_err(fail)?;
        let mut fallback=Vec::new();
        for (i,r) in mapped.chunks_exact(16).enumerate(){
            let word=|j:usize|u32::from_le_bytes(r[j*4..j*4+4].try_into().unwrap());
            let (active,used,skipped,paths)=(word(0),word(1),word(2),word(3));
            crate::profile_capture::count("3D wavefront captured final states",u64::from(active));
            crate::profile_capture::count("3D wavefront actual recomposed states",u64::from(used));
            crate::profile_capture::count("3D wavefront skipped transient GI evaluations",u64::from(skipped));
            crate::profile_capture::count("3D wavefront original queued ray paths",u64::from(paths));
            if active!=used{fallback.push(i);}
        }
        drop(mapped);self.metadata_readback.unmap();
        crate::profile_capture::count("3D wavefront final metadata readbacks",1);
        // A validation mismatch is not a valid partial frame. Re-render only
        // affected chunks with exact existing bounded shader (one 8×8 group
        // per submission). Never retry invalid/timed-out GPU work.
        for i in fallback{
            let c=self.chunks[i];crate::profile_capture::count("3D wavefront exact stock fallback chunks",1);
            for gy in 0..c.groups[1]{for gx in 0..c.groups[0]{
                crate::render::check_cancelled(cancelled)?;
                g.queue.write_buffer(origin,0,&bytes([c.origin_pixels[0]+gx*8,c.origin_pixels[1]+gy*8,0,0]));
                dispatch(stock_pipeline,stock_group,[1,1],"3d/wavefront/stock-fallback",false)?;
            }}
        }
        crate::render::check_cancelled(cancelled)
    }
}
