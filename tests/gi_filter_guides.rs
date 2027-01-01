//! Independent, exact expected-value GPU test for the production GI-only
//! residual exchange. Real scene integration is covered separately.
use wgpu::util::DeviceExt;
use aetherflow_headless::gpu_context;
#[test]
#[ignore="actual Metal/D3D12 production storage-copy filter and guide rejection"]
fn gi_residual_kernel_keeps_hard_shadow_material_depth_instance_and_silhouette_separate(){
    let (w,h)=(16u32,8u32);let n=(w*h)as usize;
    let mut source=vec![[0f32;4];n];let mut residual=vec![[0f32;4];n];let mut guides=vec![[0u32;4];n];
    let (cy,cx)=(3usize,7usize);
    for y in 0..h as usize {for x in 0..w as usize{
        let i=y*w as usize+x;let base=if x<8{0.02}else{0.40};
        let gi=if (x,y)==(cx,cy){[1.5,0.75,0.3]}else{[0.;3]};
        let instance=if x<=2{2}else if y==7{0}else{1};
        let material=if y<=1{8}else{7};
        let depth=if y==6{0.006f32}else{0.005f32};
        guides[i]=[depth.to_bits(),0,material,instance|(32768<<16)];
        source[i]=[base+gi[0],base+gi[1],base+gi[2],if y==7{0.5}else{1.0}];
        residual[i]=[gi[0],gi[1],gi[2],-1.0];
    }}
    let gpu=gpu_context::shared().unwrap();let dev=&gpu.device;
    let make_f32=|v:&[[f32;4]]|v.iter().flat_map(|p|p.iter().flat_map(|v|v.to_le_bytes())).collect::<Vec<_>>();
    let make_u32=|v:&[[u32;4]]|v.iter().flat_map(|p|p.iter().flat_map(|v|v.to_le_bytes())).collect::<Vec<_>>();
    let buffer=|label,contents:&[u8],usage|dev.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some(label),contents,usage});
    let src=buffer("independent synthetic finished color",&make_f32(&source),wgpu::BufferUsages::STORAGE);
    let res=buffer("independent synthetic GI residual",&make_f32(&residual),wgpu::BufferUsages::STORAGE);
    let guide=buffer("independent actual guide words",&make_u32(&guides),wgpu::BufferUsages::STORAGE);
    let dims=buffer("dimensions",&[w,h,1,0].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>(),wgpu::BufferUsages::UNIFORM);
    let bytes=(n*16)as u64;
    let output=dev.create_buffer(&wgpu::BufferDescriptor{label:Some("actual production kernel output"),size:bytes,usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_SRC,mapped_at_creation:false});
    let read=dev.create_buffer(&wgpu::BufferDescriptor{label:None,size:bytes,usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
    let shader=dev.create_shader_module(wgpu::ShaderModuleDescriptor{label:None,source:wgpu::ShaderSource::Wgsl(format!("{}\n{}",include_str!("../shaders/reflection_denoise.wgsl"),include_str!("../shaders/scene_filter_storage.wgsl")).into())});
    let pipeline=dev.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:None,layout:None,module:&shader,entry_point:Some("main"),compilation_options:Default::default(),cache:None});
    let group=dev.create_bind_group(&wgpu::BindGroupDescriptor{label:None,layout:&pipeline.get_bind_group_layout(0),entries:&[
        wgpu::BindGroupEntry{binding:0,resource:src.as_entire_binding()},wgpu::BindGroupEntry{binding:1,resource:output.as_entire_binding()},wgpu::BindGroupEntry{binding:2,resource:dims.as_entire_binding()},wgpu::BindGroupEntry{binding:3,resource:res.as_entire_binding()},wgpu::BindGroupEntry{binding:4,resource:guide.as_entire_binding()}]});
    let mut enc=dev.create_command_encoder(&Default::default());
    {let mut pass=enc.begin_compute_pass(&Default::default());pass.set_pipeline(&pipeline);pass.set_bind_group(0,&group,&[]);pass.dispatch_workgroups(w.div_ceil(8),h.div_ceil(8),1);}
    enc.copy_buffer_to_buffer(&output,0,&read,0,bytes);
    let submission=gpu.queue.submit([enc.finish()]);
    let (tx,rx)=std::sync::mpsc::channel();read.slice(..).map_async(wgpu::MapMode::Read,move|r|{let _=tx.send(r);});
    dev.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(std::time::Duration::from_secs(10))}).unwrap();rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap().unwrap();
    let map=read.slice(..).get_mapped_range().unwrap();
    let actual:Vec<[f32;4]>=map.chunks_exact(16).map(|p|std::array::from_fn(|i|f32::from_le_bytes(p[i*4..i*4+4].try_into().unwrap()))).collect();
    let mut count=0;
    for y in 0..h as usize {for x in 0..w as usize{
        let i=y*w as usize+x;
        assert_eq!(source[i][3],actual[i][3]);
        if x>=8 || x<=2 || y<=1 || y>=6 {
            assert_eq!(actual[i],source[i],"hard shadow, material, instance, depth or silhouette guide leak at {x},{y}");
        }else if actual[i]!=source[i]{count+=1;}
    }}
    assert!(count>5,"actual in-patch energy exchange");
    let center=cy*w as usize+cx;
    assert!(actual[center][0]<source[center][0]);
    for c in 0..3{
        let before=source.iter().map(|a|a[c]as f64).sum::<f64>();
        let after=actual.iter().map(|a|a[c]as f64).sum::<f64>();
        eprintln!("channel {c} conserved total {before:.9} vs {after:.9}, difference {:.9}",after-before);
        assert!((after-before).abs()<2e-6);
    }
}
