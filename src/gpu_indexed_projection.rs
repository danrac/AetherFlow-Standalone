//! Native feasibility test for the GPU-resident indexed projection/clip ABI.
//! Not active in the renderer: the next consumer is ordered GPU tile bins.
use crate::gpu::Gpu;
use std::time::{Duration,Instant};
use wgpu::util::DeviceExt;

const SOURCE:&str=include_str!("../shaders/indexed_preview_projection.wgsl");
const FRAGMENT_BYTES:u64=128;
struct IndexedProjection {
    gpu:Gpu,
    params:wgpu::Buffer,
    fragments:wgpu::Buffer,
    vertex_pipeline:wgpu::ComputePipeline,
    clip_pipeline:wgpu::ComputePipeline,
    vertex_group:wgpu::BindGroup,
    clip_group:wgpu::BindGroup,
    vertices:u32,
    faces:u32,
}
#[derive(Clone,Copy)]
struct Camera {
    rows:[[f32;4];3],
    canvas:[f32;4],
    offset_near:[f32;4],
    extent:[u32;2],
}
impl Camera {
    fn bytes(self,vertices:u32,faces:u32)->Vec<u8>{
        self.rows.into_iter().flatten().chain(self.canvas).chain(self.offset_near)
            .flat_map(f32::to_le_bytes)
            .chain([vertices,faces,self.extent[0],self.extent[1]].into_iter().flat_map(u32::to_le_bytes)).collect()
    }
    fn cpu_camera(self,p:[f32;4])->[f64;3]{
        self.rows.map(|r|r.into_iter().zip(p).map(|(a,b)|f64::from(a)*f64::from(b)).sum())
    }
    fn cpu_screen(self,p:[f64;3])->[f64;3]{
        let [w,h,focal,scale]=self.canvas.map(f64::from);
        let z=1./(focal-p[2]);
        [(w*0.5+(p[0]-w*0.5)*focal*z+f64::from(self.offset_near[0]))*scale,
         (h*0.5+(p[1]-h*0.5)*focal*z+f64::from(self.offset_near[1]))*scale,z]
    }
}
impl IndexedProjection {
    fn new(positions:&[[f32;4]],faces:&[[u32;4]])->Self{
        let gpu=Gpu::new().expect("native GPU");
        assert!(!positions.is_empty()&&!faces.is_empty()&&positions.len()<=100_000&&faces.len()<=100_000);
        assert!(faces.iter().all(|f|f[..3].iter().all(|i|(*i as usize)<positions.len())));
        let scope=gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader=gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Indexed camera projection prototype"),source:wgpu::ShaderSource::Wgsl(SOURCE.into())});
        let pipeline=|name|gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some(name),layout:None,module:&shader,entry_point:Some(name),compilation_options:Default::default(),cache:None});
        let vertex_pipeline=pipeline("project_vertices");
        let clip_pipeline=pipeline("clip_faces");
        let positions_buffer=gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{
            label:Some("Resident indexed source vertices"),
            contents:&positions.iter().flatten().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>(),
            usage:wgpu::BufferUsages::STORAGE,
        });
        let face_buffer=gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{
            label:Some("Resident source face indices"),
            contents:&faces.iter().flatten().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>(),
            usage:wgpu::BufferUsages::STORAGE,
        });
        let buffer=|label,size,usage|gpu.device.create_buffer(&wgpu::BufferDescriptor{label:Some(label),size,usage,mapped_at_creation:false});
        let params=buffer("Camera-only uniform",96,wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST);
        let camera_vertices=buffer("Resident camera vertices",positions.len()as u64*16,wgpu::BufferUsages::STORAGE);
        let fragments=buffer("Stable projected source fragments",faces.len()as u64*2*FRAGMENT_BYTES,wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_SRC);
        let vertex_group=gpu.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Indexed vertices"),layout:&vertex_pipeline.get_bind_group_layout(0),entries:&[
            wgpu::BindGroupEntry{binding:0,resource:positions_buffer.as_entire_binding()},
            wgpu::BindGroupEntry{binding:2,resource:params.as_entire_binding()},
            wgpu::BindGroupEntry{binding:3,resource:camera_vertices.as_entire_binding()},
        ]});
        let clip_group=gpu.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Indexed faces"),layout:&clip_pipeline.get_bind_group_layout(0),entries:&[
            wgpu::BindGroupEntry{binding:1,resource:face_buffer.as_entire_binding()},
            wgpu::BindGroupEntry{binding:2,resource:params.as_entire_binding()},
            wgpu::BindGroupEntry{binding:3,resource:camera_vertices.as_entire_binding()},
            wgpu::BindGroupEntry{binding:4,resource:fragments.as_entire_binding()},
        ]});
        assert!(pollster::block_on(scope.pop()).is_none());
        Self{gpu,params,fragments,vertex_pipeline,clip_pipeline,vertex_group,clip_group,vertices:positions.len()as u32,faces:faces.len()as u32}
    }
    // Updates only the 96-byte camera input; no source geometry upload or
    // readback. The fragment output stays GPU-resident until another consumer.
    fn dispatch(&self,camera:Camera)->(f64,Vec<(String,f64)>){
        let stamp=self.gpu.context.begin_gpu_pass_timestamp_scope().unwrap();
        let start=Instant::now();
        self.gpu.queue.write_buffer(&self.params,0,&camera.bytes(self.vertices,self.faces));
        let mut encoder=self.gpu.device.create_command_encoder(&Default::default());
        for (label,pipeline,group,count) in [("indexed/project vertices",&self.vertex_pipeline,&self.vertex_group,self.vertices),("indexed/near clip and bounds",&self.clip_pipeline,&self.clip_group,self.faces)]{
            let timing=self.gpu.context.compute_pass_timestamp_writes(label);
            let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some(label),timestamp_writes:timing.as_ref().map(|t|t.descriptor())});
            pass.set_pipeline(pipeline);pass.set_bind_group(0,group,&[]);pass.dispatch_workgroups(count.div_ceil(64),1,1);
        }
        let submission=self.gpu.queue.submit([encoder.finish()]);
        self.gpu.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(10))}).unwrap();
        let wall=start.elapsed().as_secs_f64()*1000.;
        let samples=stamp.and_then(|s|s.finish().ok()).map(|r|r.samples.into_iter().map(|s|(s.label,s.elapsed_ms)).collect()).unwrap_or_default();
        (wall,samples)
    }
    // Diagnostic only, deliberately excluded from dispatch timing.
    fn readback(&self)->Vec<u32>{
        let readback=self.gpu.device.create_buffer(&wgpu::BufferDescriptor{label:Some("Projection oracle diagnostic"),size:self.fragments.size(),usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
        let mut encoder=self.gpu.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.fragments,0,&readback,0,self.fragments.size());
        let submission=self.gpu.queue.submit([encoder.finish()]);
        let (tx,rx)=std::sync::mpsc::channel();
        readback.slice(..).map_async(wgpu::MapMode::Read,move|r|{let _=tx.send(r);});
        self.gpu.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(10))}).unwrap();
        rx.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
        let data=readback.slice(..).get_mapped_range().unwrap();
        let out=data.chunks_exact(4).map(|b|u32::from_le_bytes(b.try_into().unwrap())).collect();
        drop(data);readback.unmap();out
    }
}
fn check(positions:&[[f32;4]],faces:&[[u32;4]],camera:Camera,output:&[u32])->(usize,f64,f64){
    let mut accepted=0;let mut max_screen=0_f64;let mut max_weight=0_f64;
    for (i,face) in faces.iter().enumerate(){
        let corners=[0,1,2].map(|j|camera.cpu_camera(positions[face[j]as usize]));
        let (clipped,count)=crate::scene3d::clip_face_near(corners,f64::from(camera.offset_near[2]));
        for part in 0..2{
            let r=&output[(i*2+part)*32..(i*2+part+1)*32];
            assert_eq!(r[29],i as u32);assert_eq!(r[30],part as u32);
            if part>=count {assert_eq!(r[28],0);continue;}
            let weights=clipped[part];
            let projected=crate::scene3d::clip_attributes(corners,weights).map(|p|camera.cpu_screen(p));
            for j in 0..3 {for k in 0..3{
                let screen=f64::from(f32::from_bits(r[j*4+k]));
                let weight=f64::from(f32::from_bits(r[12+j*4+k]));
                max_screen=max_screen.max((projected[j][k]-screen).abs());
                max_weight=max_weight.max((weights[j][k]-weight).abs());
            }}
            let bounds=[projected.iter().map(|p|p[0]).fold(f64::INFINITY,f64::min).floor().clamp(0.,camera.extent[0]as f64)as u32,
                projected.iter().map(|p|p[1]).fold(f64::INFINITY,f64::min).floor().clamp(0.,camera.extent[1]as f64)as u32,
                projected.iter().map(|p|p[0]).fold(f64::NEG_INFINITY,f64::max).ceil().clamp(0.,camera.extent[0]as f64)as u32,
                projected.iter().map(|p|p[1]).fold(f64::NEG_INFINITY,f64::max).ceil().clamp(0.,camera.extent[1]as f64)as u32];
            let area=(projected[1][0]-projected[0][0])*(projected[2][1]-projected[0][1])-(projected[1][1]-projected[0][1])*(projected[2][0]-projected[0][0]);
            if area.abs()>1e-6&&bounds[0]<bounds[2]&&bounds[1]<bounds[3]{
                assert_eq!(r[28],1,"visible CPU fragment missing at {i}:{part}");
                assert!(r[24]<=bounds[0]&&r[25]<=bounds[1]&&r[26]>=bounds[2]&&r[27]>=bounds[3],"nonconservative bounds at {i}:{part}");
                accepted+=1;
            }
        }
    }
    (accepted,max_screen,max_weight)
}
#[test]
#[ignore="native GPU feasibility; output not yet integrated into raster path"]
fn native_indexed_projection_and_clipping_matches_cpu_oracle() {
    let rows=[[1.,0.,0.,0.],[0.,1.,0.,0.],[0.,0.,1.,0.]];
    let camera=Camera{rows,canvas:[64.,64.,10.,1.],offset_near:[0.,0.,2.,0.],extent:[64,64]};
    let points=[[20.,20.,0.,1.],[42.,20.,0.,1.],[20.,42.,0.,1.],[20.,42.,4.,1.],[42.,20.,4.,1.],[20.,20.,4.,1.]];
    let faces=[[0,1,2,0],[0,1,3,0],[0,4,3,0],[5,4,3,0]];
    let small=IndexedProjection::new(&points,&faces);
    small.dispatch(camera);
    let (_,screen,weight)=check(&points,&faces,camera,&small.readback());
    assert!(screen<0.0001&&weight<0.000001,"small clip oracle {screen}, {weight}");
    let (w,h)=(200usize,144usize);
    let points=(0..w*h).map(|i|[(i%w)as f32*5.,(i/w)as f32*4.,(i%19)as f32*0.7,1.]).collect::<Vec<_>>();
    let faces=(0..h-1).flat_map(|y|(0..w-1).flat_map(move|x|{
        let a=(y*w+x)as u32;let b=a+1;let c=a+w as u32;let d=c+1;[[a,b,c,0],[b,d,c,0]]
    })).collect::<Vec<_>>();
    let mut camera=Camera{rows,canvas:[960.,540.,1000.,0.25],offset_near:[0.,0.,999.,0.],extent:[240,135]};
    let dense=IndexedProjection::new(&points,&faces);
    dense.dispatch(camera);
    let mut times=Vec::new();
    for i in 0..5{
        camera.rows[0][3]=i as f32*3.;
        let (wall,passes)=dense.dispatch(camera);
        eprintln!("GPU indexed native camera {i}, {} verts {} faces, host {:.3}ms pass timings {passes:?}",points.len(),faces.len(),wall);
        times.push(wall);
    }
    let (visible,screen,weight)=check(&points,&faces,camera,&dense.readback());
    assert!(visible>50_000&&screen<0.0005&&weight<0.000001,"dense clip oracle {visible}, {screen}, {weight}");
    times.sort_by(f64::total_cmp);
    eprintln!("GPU indexed prototype median host {:.3}ms, visible CPU fragments {visible}, max pixel projection delta {screen}, weight delta {weight}; output readback excluded",times[2]);
}

const BINS:&str=include_str!("../shaders/indexed_preview_bins.wgsl");
struct OrderedBins<'a>{
    projection:&'a IndexedProjection,
    pipeline:wgpu::ComputePipeline,
    group:wgpu::BindGroup,
    meta:wgpu::Buffer,
    refs:wgpu::Buffer,
    cols:u32,rows:u32,capacity:u32,
}
impl<'a> OrderedBins<'a>{
    fn new(projection:&'a IndexedProjection,extent:[u32;2],capacity:u32)->Self{
        let g=&projection.gpu;
        let cols=extent[0].div_ceil(16);let rows=extent[1].div_ceil(16);
        assert!(capacity>0&&cols*rows*capacity<=2_097_152);
        let validation=g.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader=g.device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("Deterministic indexed tile bins"),source:wgpu::ShaderSource::Wgsl(BINS.into())});
        let pipeline=g.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("Stable GPU tile bins"),layout:None,module:&shader,entry_point:Some("ordered_bins"),compilation_options:Default::default(),cache:None});
        let config=g.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("Indexed bin bounds"),contents:&[projection.faces*2,cols,rows,capacity].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>(),usage:wgpu::BufferUsages::UNIFORM});
        let buffer=|label,size|g.device.create_buffer(&wgpu::BufferDescriptor{label:Some(label),size,usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_SRC,mapped_at_creation:false});
        let meta=buffer("GPU tile metadata",u64::from(cols*rows)*16);
        let refs=buffer("Stable bounded GPU tile references",u64::from(cols*rows*capacity)*4);
        let group=g.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("Projected fragments input; resident ordered reference output"),layout:&pipeline.get_bind_group_layout(0),entries:&[
            wgpu::BindGroupEntry{binding:0,resource:projection.fragments.as_entire_binding()},
            wgpu::BindGroupEntry{binding:1,resource:config.as_entire_binding()},
            wgpu::BindGroupEntry{binding:2,resource:meta.as_entire_binding()},
            wgpu::BindGroupEntry{binding:3,resource:refs.as_entire_binding()},
        ]});
        assert!(pollster::block_on(validation.pop()).is_none());
        Self{projection,pipeline,group,meta,refs,cols,rows,capacity}
    }
    fn dispatch(&self)->(f64,Vec<(String,f64)>){
        let g=&self.projection.gpu;
        let stamp=g.context.begin_gpu_pass_timestamp_scope().unwrap();
        let start=Instant::now();
        let mut encoder=g.device.create_command_encoder(&Default::default());
        {
            let timing=g.context.compute_pass_timestamp_writes("indexed/ordered GPU tile bins");
            let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("Stable ordered indexed references"),timestamp_writes:timing.as_ref().map(|t|t.descriptor())});
            pass.set_pipeline(&self.pipeline);pass.set_bind_group(0,&self.group,&[]);pass.dispatch_workgroups(self.cols*self.rows,1,1);
        }
        let submission=g.queue.submit([encoder.finish()]);
        g.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(10))}).unwrap();
        let elapsed=start.elapsed().as_secs_f64()*1000.;
        let timings=stamp.and_then(|s|s.finish().ok()).map(|r|r.samples.into_iter().map(|s|(s.label,s.elapsed_ms)).collect()).unwrap_or_default();
        (elapsed,timings)
    }
    fn read(&self,buffer:&wgpu::Buffer)->Vec<u32>{
        let g=&self.projection.gpu;
        let dst=g.device.create_buffer(&wgpu::BufferDescriptor{label:Some("Bin oracle only"),size:buffer.size(),usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
        let mut enc=g.device.create_command_encoder(&Default::default());enc.copy_buffer_to_buffer(buffer,0,&dst,0,buffer.size());
        let submission=g.queue.submit([enc.finish()]);
        let(tx,rx)=std::sync::mpsc::channel();dst.slice(..).map_async(wgpu::MapMode::Read,move|r|{let _=tx.send(r);});
        g.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(10))}).unwrap();
        rx.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
        let data=dst.slice(..).get_mapped_range().unwrap();let words=data.chunks_exact(4).map(|b|u32::from_le_bytes(b.try_into().unwrap())).collect();
        drop(data);dst.unmap();words
    }
    fn verify(&self,fragments:&[u32])->(usize,usize){
        let meta=self.read(&self.meta);let refs=self.read(&self.refs);
        let mut expected=vec![Vec::new();(self.cols*self.rows)as usize];
        for (id,f) in fragments.chunks_exact(32).enumerate(){
            if f[28]==0 {continue;}
            for y in f[25]/16..f[27].div_ceil(16){for x in f[24]/16..f[26].div_ceil(16){
                expected[(y*self.cols+x)as usize].push(id as u32);
            }}
        }
        let mut count=0;let mut overflow=0;
        for (i,want) in expected.iter().enumerate(){
            let m=&meta[i*4..i*4+4];
            assert_eq!(m[0]as usize,want.len());
            assert_eq!(m[2],i as u32*self.capacity);
            if want.len()>self.capacity as usize{
                assert_eq!(m[1],1,"overflow must be explicit");overflow+=1;
            }else{
                assert_eq!(m[1],0);
                let offset=m[2]as usize;
                assert_eq!(&refs[offset..offset+want.len()],want.as_slice(),"stable ascending tile {i}");
                count+=want.len();
            }
        }
        (count,overflow)
    }
}
#[test]
#[ignore="native GPU projection + ordered tile bin feasibility"]
fn native_ordered_gpu_bins_consume_resident_projection_without_readback(){
    let(w,h)=(200usize,144usize);
    let points=(0..w*h).map(|i|[(i%w)as f32*5.,(i/w)as f32*4.,(i%19)as f32*0.7,1.]).collect::<Vec<_>>();
    let faces=(0..h-1).flat_map(|y|(0..w-1).flat_map(move|x|{
        let a=(y*w+x)as u32;let b=a+1;let c=a+w as u32;let d=c+1;[[a,b,c,0],[b,d,c,0]]
    })).collect::<Vec<_>>();
    let mut camera=Camera{rows:[[1.,0.,0.,0.],[0.,1.,0.,0.],[0.,0.,1.,0.]],canvas:[960.,540.,1000.,0.25],offset_near:[0.,0.,999.,0.],extent:[240,135]};
    let projection=IndexedProjection::new(&points,&faces);
    let bins=OrderedBins::new(&projection,camera.extent,2048);
    projection.dispatch(camera);bins.dispatch();
    let mut combined=Vec::new();
    for i in 0..5{
        camera.rows[0][3]=i as f32*3.;
        let(p,pt)=projection.dispatch(camera);let(b,bt)=bins.dispatch();
        eprintln!("GPU resident projection+bins {i}: host {:.3}+{:.3}ms; GPU {pt:?} {bt:?}",p,b);
        combined.push(p+b);
    }
    // Readbacks occur only AFTER dispatch timing, for independent CPU oracle.
    let fragments=projection.readback();let (references,overflow)=bins.verify(&fragments);
    assert!(references>50_000&&overflow==0);
    combined.sort_by(f64::total_cmp);
    eprintln!("Ordered GPU bin prototype median combined host {:.3}ms, refs {references} exact ascending IDs, overflow {overflow}",combined[2]);
    let deliberately_tiny=OrderedBins::new(&projection,camera.extent,1);
    deliberately_tiny.dispatch();
    let (_,overflow)=deliberately_tiny.verify(&fragments);
    assert!(overflow>0,"capacity guard must detect overflow");
    eprintln!("Bounded overflow fixture correctly flags {overflow} tiles; production fallback required before consumption.");
}
