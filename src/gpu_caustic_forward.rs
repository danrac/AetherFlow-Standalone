//! Experimental native forward photon pass. Separate pipeline variant;
//! existing project render is unchanged unless an admitted caller supplies
//! exact authored native scene packet and receiver/light selection.
use crate::{gpu::Gpu,Result,error};
use wgpu::util::DeviceExt;
use super::{caustic_plan::Plan,caustic_shader};
fn fail(message:impl std::fmt::Display)->crate::Error{error("CAUSTIC_PROTOTYPE_REFUSED","scene3d",&message.to_string())}
pub(crate) struct Resources{
    pub scene_pipeline:wgpu::ComputePipeline,
    trace_pipeline:wgpu::ComputePipeline,trace_group:wgpu::BindGroup,
    uniform:wgpu::Buffer,flux:wgpu::Buffer,ray_count:u32,plan:Plan,
    bounded:bool,flux_size:u64,water:Option<wgpu::Buffer>,water_size:u64,
    _lease:crate::gpu_context::TransientReservation,
}
impl Resources{
    pub(crate) fn new(g:&Gpu,stock_source:&str,native_scene:&wgpu::Buffer,plan:&Plan,bounded:bool)->Result<Self>{
        let _profile=crate::profile_capture::scope("3D caustics / cold pipeline and chart allocation");
        let bytes=plan.bytes();let flux_size=plan.flux_bytes();
        if bytes.len()!=176||flux_size==0||flux_size>7*256*256*4{return Err(fail("caustic scratch outside certified bound"));}
        let water_bytes=plan.water_words.as_ref().map(|w|w.iter().flat_map(|x|x.to_le_bytes()).collect::<Vec<_>>());
        let water_size=water_bytes.as_ref().map_or(0,|w|w.len()as u64);
        let limits=g.device.limits();
        if water_size>1024*1024||water_size>limits.max_storage_buffer_binding_size as u64||water_size>limits.max_buffer_size{return Err(fail("water photon BVH exceeds certified device bound"));}
        if flux_size>limits.max_storage_buffer_binding_size as u64||flux_size>limits.max_buffer_size||bytes.len()as u64>limits.max_uniform_buffer_binding_size{return Err(fail("caustic resource device limit"));}
        let lease=g.context.reserve_transient(flux_size+bytes.len()as u64+water_size,"native bounded world-space caustic chart")?;
        let source=if plan.camera_water{caustic_shader::water_multi_camera_source(stock_source)}else if plan.multi_chart(){caustic_shader::water_multi_source(stock_source)}else if water_bytes.is_some(){caustic_shader::water_source(stock_source)}else{caustic_shader::source(stock_source)}.map_err(fail)?;
        let scope=g.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module=g.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Native selected caustic optical shader"),source:wgpu::ShaderSource::Wgsl(source.into())});
        let pipeline=|entry:&'static str,label:&'static str|g.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some(label),layout:None,module:&module,entry_point:Some(entry),compilation_options:Default::default(),cache:None});
        let trace_pipeline=pipeline("caustic_emit","Native forward refracted photon paths");
        let scene_pipeline=pipeline("main","Native primary lighting with world caustic receiver");
        let uniform=g.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("Caustic chart from actual native packet"),contents:&bytes,usage:wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST});
        let flux=g.device.create_buffer(&wgpu::BufferDescriptor{label:Some("GPU integer incident caustic flux"),size:flux_size,usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::COPY_SRC,mapped_at_creation:false});
        let water=water_bytes.as_ref().map(|bytes|g.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("Actual selected open water photon BVH"),contents:bytes,usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_DST}));
        let mut entries=vec![
            wgpu::BindGroupEntry{binding:0,resource:native_scene.as_entire_binding()},
            wgpu::BindGroupEntry{binding:8,resource:uniform.as_entire_binding()},
            wgpu::BindGroupEntry{binding:9,resource:flux.as_entire_binding()},
        ];
        if let Some(w)=water.as_ref(){entries.push(wgpu::BindGroupEntry{binding:10,resource:w.as_entire_binding()});}
        let trace_group=g.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Native secondary BVH and caustic chart"),layout:&trace_pipeline.get_bind_group_layout(0),entries:&entries});
        if let Some(e)=pollster::block_on(scope.pop()){return Err(fail(e));}
        Ok(Self{scene_pipeline,trace_pipeline,trace_group,uniform,flux,ray_count:plan.ray_count(),plan:plan.clone(),bounded,flux_size,water,water_size,_lease:lease})
    }
    pub(crate) fn matches(&self,plan:&Plan,bounded:bool)->bool{
        self.bounded==bounded&&self.plan.camera_water==plan.camera_water&&self.plan.multi_chart()==plan.multi_chart()&&self.flux_size==plan.flux_bytes()&&self.water_size==plan.water_words.as_ref().map_or(0,|w|w.len()as u64*4)
    }
    /// Reuse compiled native pipelines and bounded physical chart storage;
    /// always write the freshly evaluated scene plan and rebind current
    /// secondary BVH. The next trace clears the entire old chart.
    pub(crate) fn prepare(&mut self,g:&Gpu,native_scene:&wgpu::Buffer,plan:&Plan,bounded:bool)->Result<()>{
        if !self.matches(plan,bounded){return Err(fail("caustic resident shape or shader mismatch"));}
        let _profile=crate::profile_capture::scope("3D caustics / resident plan update and exact rebind");
        let bytes=plan.bytes();if bytes.len()!=176{return Err(fail("caustic uniform ABI changed"));}
        let scope=g.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut entries=vec![
            wgpu::BindGroupEntry{binding:0,resource:native_scene.as_entire_binding()},
            wgpu::BindGroupEntry{binding:8,resource:self.uniform.as_entire_binding()},
            wgpu::BindGroupEntry{binding:9,resource:self.flux.as_entire_binding()},
        ];
        if let Some(w)=self.water.as_ref(){entries.push(wgpu::BindGroupEntry{binding:10,resource:w.as_entire_binding()});}
        let group=g.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Current native secondary BVH and resident caustic chart"),layout:&self.trace_pipeline.get_bind_group_layout(0),entries:&entries});
        if let Some(e)=pollster::block_on(scope.pop()){return Err(fail(e));}
        g.queue.write_buffer(&self.uniform,0,&bytes);
        if let (Some(w),Some(words))=(self.water.as_ref(),plan.water_words.as_ref()){let bytes:Vec<u8>=words.iter().flat_map(|x|x.to_le_bytes()).collect();g.queue.write_buffer(w,0,&bytes);}
        self.trace_group=group;self.ray_count=plan.ray_count();self.plan=plan.clone();
        crate::profile_capture::count("3D caustics resident pipeline/chart reuses",1);
        Ok(())
    }
    /// In the same native resident frame call, dispatch after original scene
    /// packet upload, before primary shading. No CPU photon/texture readback.
    /// Partial/cancelled charts never reach the main renderer.
    pub(crate) fn trace(&self,g:&Gpu,cancelled:&dyn Fn()->bool)->Result<()>{
        let _profile=crate::profile_capture::scope("3D caustics / forward photon submissions and waits");
        const CHUNK:u32=4096;
        let mut start=0u32;
        while start<self.ray_count{
            crate::render::check_cancelled(cancelled)?;
            let count=(self.ray_count-start).min(CHUNK);
            g.queue.write_buffer(&self.uniform,28,&start.to_le_bytes());
            let mut enc=g.device.create_command_encoder(&Default::default());
            if start==0{enc.clear_buffer(&self.flux,0,None);}
            {
                let stamps=g.context.compute_pass_timestamp_writes("3d/caustics/forward");
                let mut pass=enc.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("Native actual world caustic forward paths"),timestamp_writes:stamps.as_ref().map(|t|t.descriptor())});
                pass.set_pipeline(&self.trace_pipeline);pass.set_bind_group(0,&self.trace_group,&[]);
                pass.dispatch_workgroups(count.div_ceil(64),1,1);
            }
            let submission=g.queue.submit([enc.finish()]);
            g.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(std::time::Duration::from_secs(30))}).map_err(fail)?;
            if !g.failure_messages().is_empty(){return Err(fail("native photon compute failed"));}
            start+=count;crate::profile_capture::count("3D caustics original emitted photon paths",u64::from(count));
        }
        crate::render::check_cancelled(cancelled)?;
        if crate::caustic_scope::config().is_some_and(|c|c.capture_flux){self.capture_flux(g)?;}
        Ok(())
    }
    fn capture_flux(&self,g:&Gpu)->Result<()>{
        let size=self.plan.flux_bytes();let _read_lease=g.context.reserve_transient(size,"diagnostic caustic chart readback")?;
        let b=g.device.create_buffer(&wgpu::BufferDescriptor{label:Some("Explicit caustic physics witness"),size,usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
        let mut enc=g.device.create_command_encoder(&Default::default());enc.copy_buffer_to_buffer(&self.flux,0,&b,0,size);let submission=g.queue.submit([enc.finish()]);
        let slice=b.slice(..);let(tx,rx)=std::sync::mpsc::channel();slice.map_async(wgpu::MapMode::Read,move|r|{let _=tx.send(r);});
        g.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(std::time::Duration::from_secs(30))}).map_err(fail)?;
        rx.recv_timeout(std::time::Duration::from_secs(2)).map_err(fail)?.map_err(fail)?;
        let mapped=slice.get_mapped_range().map_err(fail)?;
        let values:Vec<u32>=mapped.chunks_exact(4).map(|p|u32::from_le_bytes(p.try_into().unwrap())).collect();
        drop(mapped);b.unmap();
        if values.iter().map(|v|u64::from(*v)).sum::<u64>()>u64::from(crate::caustic_plan::QUANTUM_TOTAL){return Err(fail("Caustic photon energy witness exceeded emission"));}
        let xyz=|v:[f32;4]|[v[0],v[1],v[2]];
        crate::caustic_scope::record_flux(crate::caustic_scope::FluxProof{chart:self.plan.counts[1],values,origin:xyz(self.plan.chart_origin),u:xyz(self.plan.chart_u),v:xyz(self.plan.chart_v),emitted_quantum:crate::caustic_plan::QUANTUM_TOTAL});
        Ok(())
    }
    /// Add only to the separate caustic scene pipeline's existing native
    /// bind group. Default scene bind layouts are unchanged.
    pub(crate) fn scene_entries(&self)->Vec<wgpu::BindGroupEntry<'_>>{let mut entries=vec![
        wgpu::BindGroupEntry{binding:8,resource:self.uniform.as_entire_binding()},
        wgpu::BindGroupEntry{binding:9,resource:self.flux.as_entire_binding()},
    ];if let Some(w)=self.water.as_ref(){entries.push(wgpu::BindGroupEntry{binding:10,resource:w.as_entire_binding()});}entries}
}
