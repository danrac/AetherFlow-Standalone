//! Bounded, fixed-step semi-Lagrangian smoke proof. One voxel stores velocity
//! xyz and density. The two grids never leave Metal during ordinary rendering.
use crate::{
    document::{Document, Effect},
    error,
    gpu_frame::GpuFrame,
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;
pub const KIND: &str = "density3d";
pub const SCENE_CONTROLS:&[crate::particles3d::Control]=&[("depth_clip","Opaque scene depth",0.,0.,1.)];
pub fn uses_new_controls(e:&Effect)->bool{
 e.kind==KIND&&[
   ("source_shape",3.),("depth_clip",1.)
 ].into_iter().any(|(k,v)|e.params.get(k)==Some(&v)||e.animation.get(k).is_some_and(|t|t.keys.iter().any(|key|key.value.as_f64()==Some(v))))
}

pub const CONTROLS: &[crate::particles3d::Control] = &[
    ("seed", "Seed", 37., 0., 65535.),
    ("buoyancy", "Buoyancy", 1., 0., 3.),
    ("swirl", "Turbulence", 1., 0., 4.),
    ("diffusion", "Diffusion", 0.15, 0., 1.),
    ("decay", "Dissipation", 0.022, 0., 0.3),
    ("source", "Density injection", 0.65, 0., 2.),
    ("width", "Source radius", 0.075, 0.02, 0.45),
    ("wind", "Wind", 0.04, -1., 1.),
    ("grid", "Grid resolution", 0., 0., 2.),
    ("pre_roll", "Pre-roll (s)", 2., 0., 8.),
    ("steps", "Ray steps", 64., 12., 192.),
    ("skip", "Adaptive empty skip", 1., 0., 1.),
    ("opacity", "Extinction", 8., 0., 100.),
    ("shadow", "Self shadow", 1., 0., 2.),
    ("ambient", "Ambient", 0.22, 0., 2.),
    ("fire", "Emission", 0., 0., 8.),
    ("red", "Albedo red", 0.79, 0., 1.),
    ("green", "Albedo green", 0.85, 0., 1.),
    ("blue", "Albedo blue", 0.98, 0., 1.),
    ("shafts", "Solid light blockers", 0., 0., 1.),
    ("center_x", "Center X (%)", 50., -100., 200.),
    ("center_y", "Center Y (%)", 50., -100., 200.),
    ("center_z", "Center Z", 0., -5000., 5000.),
    ("span", "Height (% comp)", 100., 5., 400.),
    ("evolution", "Evolution speed", 1., 0., 3.),
    ("pulse", "Source pulsation", 0.86, 0., 1.),
    ("wander", "Source wander", 0.55, 0., 2.),
    ("roll", "Rolling vortices", 1., 0., 3.),
    ("jet", "Updraft (box/s)", 0.48, 0., 1.4),
    ("scale", "Eddy size", 0.22, 0.06, 0.8),
    ("shear", "Shear detail", 0.7, 0., 2.),
    ("damping", "Velocity damping", 0.09, 0.02, 0.3),
    ("shadow_steps", "Light ray steps", 18., 2., 64.),
    ("scattering", "Scattering gain", 1., 0., 3.),
    ("anisotropy", "Scattering anisotropy", 0.13, -0.75, 0.75),
    ("flicker", "Flame flicker", 0.85, 0., 1.),
    ("aspect_x", "Width / height", 1., 0.25, 3.),
    ("aspect_z", "Depth / height", 1., 0.25, 3.),
    ("yaw", "Rotation Y (°)", 0., -360., 360.),
    ("time_scale", "Time scale (×)", 1., 0., 2.),
    ("pitch", "Rotation X (°)", 0., -360., 360.),
    ("bank", "Rotation Z (°)", 0., -360., 360.),
    ("source_shape", "Source shape", 0., 0., 3.),
    ("source_y", "Source Y (%)", 92., 0., 100.),
];
pub fn domain_corners(doc:&Document,e:&Effect)->[[f64;3];8]{
    let get=|id:&str| e.params.get(id).copied().unwrap_or_else(||CONTROLS.iter().find(|p|p.0==id).unwrap().2);
    let c=doc.composition();
    let height=c.height as f64*get("span")/100.;
    let origin=[c.width as f64*get("center_x")/100.,c.height as f64*get("center_y")/100.,get("center_z")];
    let extent=[height*get("aspect_x"),height,height*get("aspect_z")];
    std::array::from_fn(|i|{
        let mut p:[f64;3]=std::array::from_fn(|j| extent[j]*(if i&(1<<j)==0 {-0.5}else{0.5}));
        for (a,b,name) in [(1,2,"pitch"),(2,0,"yaw"),(0,1,"bank")] {
            let (sn,cs)=get(name).to_radians().sin_cos();
            (p[a],p[b])=(cs*p[a]-sn*p[b],sn*p[a]+cs*p[b]);
        }
        std::array::from_fn(|j|p[j]+origin[j])
    })
}
pub fn discrete(k: &str) -> bool {
    matches!(k, "depth_clip" | "source_shape" | "seed" | "grid" | "steps" | "skip" | "shafts" | "shadow_steps")
}
struct State {
    pipelines: [wgpu::ComputePipeline; 2],
    fog_pipelines: Option<[wgpu::ComputePipeline; 2]>,
    extended_pipelines:Option<[wgpu::ComputePipeline;2]>,
    fog_extended_pipelines:Option<[wgpu::ComputePipeline;2]>,
    field: Option<(Vec<u8>, u32, wgpu::Texture)>,
}
static STATE: OnceLock<Mutex<Option<State>>> = OnceLock::new();
fn fail(s: impl ToString) -> crate::Error {
    error("VOLUME_GPU", KIND, &s.to_string())
}
fn pipelines(ctx: &crate::gpu_context::GpuContext, fog:bool,extended:bool) -> Result<[wgpu::ComputePipeline;2]> {
    let _guard = ctx
        .pipeline_lock
        .lock()
        .map_err(|_| fail("pipeline lock"))?;
    let d = &ctx.device;
    let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Density 3D"),
        source: wgpu::ShaderSource::Wgsl(if extended{std::borrow::Cow::Owned(extended_shader(fog))}else if fog{std::borrow::Cow::Owned(fog_shader())}else{std::borrow::Cow::Borrowed(include_str!("shaders/density3d.wgsl"))}),
    });
    let pipelines = ["advect", "march"].map(|entry| {
        d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            module: &module,
            entry_point: Some(entry),
            layout: None,
            compilation_options: Default::default(),
            cache: None,
        })
    });
    if let Some(e) = pollster::block_on(scope.pop()) {
        return Err(fail(e));
    }
    Ok(pipelines)
}
fn init(ctx:&crate::gpu_context::GpuContext)->Result<State>{Ok(State{pipelines:pipelines(ctx,false,false)?,fog_pipelines:None,extended_pipelines:None,fog_extended_pipelines:None,field:None})}
fn fog_shader()->String{
    // Separate variant preserves the exact legacy shader text and pipeline.
    let stock=include_str!("shaders/density3d.wgsl");
    let start=stock.find("@compute @workgroup_size(4,4,4)").expect("stock advect");
    let end=stock.find("fn rot(").expect("stock march");
    [ &stock[..start], include_str!("shaders/volume_fog_field.wgsl"), &stock[end..] ].concat()
}
fn extended_shader(fog:bool)->String{
 let mut stock=if fog{fog_shader()}else{include_str!("shaders/density3d.wgsl").to_owned()};
 // The actual native density field/advection and camera extinction march
 // remain identical; only light-record stride and scattering change.
 let n=stock.find("fn nearest(").expect("stock volume nearest");
 let n_end=stock[n..].find("fn scatter(").expect("stock volume nearest end")+n;
 stock.replace_range(n..n_end,include_str!("shaders/volume_shadow_bvh.wgsl"));
 let a=stock.find("fn scatter(").expect("stock volume scatter");
 let b=stock[a..].find("@compute @workgroup_size(8,8)").expect("stock camera march")+a;
 stock.replace_range(a..b,include_str!("shaders/volume_native_lights.wgsl"));
 stock
}
pub fn render(
    doc: &Document,
    e: &Effect,
    frame: &GpuFrame,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    render_placed(doc,e,frame,cancelled,None)
}
pub(crate) fn render_placed(
    doc:&Document, e:&Effect, frame:&GpuFrame, cancelled:&dyn Fn()->bool,
    placement:Option<&crate::volume_instance::Placement>
)->Result<GpuFrame>{
    let ctx = frame.context();
    let d = &ctx.device;
    let mut params = Vec::new();
    for &(id, _, default, min, max) in CONTROLS {
        let v = e.params.get(id).copied().unwrap_or(default);
        if !(min..=max).contains(&v) || discrete(id) && v.fract() != 0. {
            return Err(fail(id));
        }
        params.push(v as f32);
    }
    let n = 32 * (1 + params[8] as u32);
    // Keep rational frame boundaries exact, including 24 fps frame 43.
    let time = placement.map_or(frame.time(), |p|p.local_time);
    let numerator = i128::from(time.num) * 24;
    let denominator = i128::from(time.den);
    let base = numerator.div_euclid(denominator);
    let remainder = numerator.rem_euclid(denominator) as f64 / denominator as f64;
    let fog=params[42]==3.;
    let tick = (((base as f64 + remainder)*params[39] as f64 + if fog{0.}else{params[9] as f64 * 24.}).floor()).max(0.) as u32;
    if tick > if fog{172800}else{480} {
        return Err(fail("Density proof supports up to 20 s including pre-roll"));
    }
    let bytes = |v: &[f32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
    let mut key = if fog{b"procedural-fog-v1".to_vec()}else{b"advect-v3".to_vec()};
    key.extend(bytes(&params[..9]));
    key.extend(bytes(&params[20..32]));
    key.extend(bytes(&params[36..]));
    // Placement and relighting leave the local simulation key unchanged.
    let clip=placement.map_or_else(||e.params.get("depth_clip").is_some_and(|v|*v==1.),|p|p.clip);
    if let Some(p)=placement {
        let c=doc.composition();
        params[20]+=(100.*p.offset[0]/c.width as f64) as f32;
        params[21]+=(100.*p.offset[1]/c.height as f64) as f32;
        params[22]+=p.offset[2] as f32;
        params[23]*=p.scale as f32;
        params[12]*=p.gain[0] as f32;
        for i in 0..3 {params[16+i]*=p.gain[i+1] as f32;}
    }
    let advanced=crate::scene_lights::resolved(doc,frame.time())?.iter().any(|l|matches!(l.source.kind,crate::scene_lights::Kind::Spot|crate::scene_lights::Kind::Area|crate::scene_lights::Kind::Ambient));
    let packet=|extended| {
        let f=if extended{crate::particles3d::volume_scene_packet}else{crate::particles3d::scene_packet};
        f(doc,frame.time(),e.amount,params[19]>0.||clip,[frame.depth()as f64,tick as f64/24.,if clip{1.}else{0.},0.],0,if clip{96}else{32},cancelled)
    };
    // Preserve every previously admitted scene (including authored fog and
    // depth clip) byte-for-byte. Only newly supported lights or the precise
    // previously refused blocker budget activate the extended path.
    let (extended,scene)=if advanced{(true,packet(true)?)}else{
        match packet(false){
            Ok(p)=>(false,p),
            Err(e) if e.code=="LIMIT_EXCEEDED"&&e.path=="atmosphere"&&e.message=="Too many opaque blocker triangles"=>(true,packet(true)?),
            Err(e)=>return Err(e),
        }
    };
    let mut data = bytes(&params);
    data.extend(scene.into_iter().flat_map(|v| (v as f32).to_le_bytes()));
    let buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Density controls"),
        contents: &data,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let mut lock = STATE
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| fail("volume lock"))?;
    if lock.is_none() {
        *lock = Some(init(&ctx)?)
    }
    let state = lock.as_mut().unwrap();
    if fog&&!extended&&state.fog_pipelines.is_none(){state.fog_pipelines=Some(pipelines(&ctx,true,false)?);}
    if !fog&&extended&&state.extended_pipelines.is_none(){state.extended_pipelines=Some(pipelines(&ctx,false,true)?);}
    if fog&&extended&&state.fog_extended_pipelines.is_none(){state.fog_extended_pipelines=Some(pipelines(&ctx,true,true)?);}
    let grid = || {
        d.create_texture(&wgpu::TextureDescriptor {
            label: Some("Velocity and density"),
            size: wgpu::Extent3d {
                width: n,
                height: n,
                depth_or_array_layers: n,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    };
    let (mut start, mut field, mut fog_miss) = match state.field.take() {
        Some((k,t,f)) if k==key&&(!fog&&t<=tick||fog&&t==tick)=>(t,f,false),
        _=>(0,grid(),fog),
    };
    let mut disk_key = b"volume".to_vec();
    disk_key.extend(&key);
    disk_key.extend(tick.to_le_bytes());
    let disk = crate::atmos_cache::Entry::new(
        "state",
        &disk_key,
        crate::atmos_cache::enabled(e, "freeze_state"),
    );
    let mut hit = false;
    if let Some(entry) = &disk {
        if crate::atmos_cache::restore(&ctx, &field, entry) {
            start = tick;
            hit = true;
            fog_miss=false;
        }
    }
    let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let output = Arc::new(crate::gpu_frame::create_frame_texture(
        &ctx,
        frame.width(),
        frame.height(),
        "Density image",
    ));
    let mut encoder = d.create_command_encoder(&Default::default());
    // Each dispatch binds its own immutable time. A queue write to one
    // shared uniform would make replay use the last tick for every step.
    let stride = d.limits().min_uniform_buffer_offset_alignment as usize;
    let passes=if fog{u32::from(fog_miss)}else{tick-start};
    let mut times = vec![0u8; stride*(1+passes) as usize];
    for (i,chunk) in times.chunks_exact_mut(stride).enumerate(){
        chunk[..4].copy_from_slice(&(if fog{tick as f32/24.}else{(start+i as u32+1)as f32/24.}).to_le_bytes());
    }
    let times=d.create_buffer_init(&wgpu::util::BufferInitDescriptor{
        label:Some("Absolute advection tick times"),contents:&times,usage:wgpu::BufferUsages::UNIFORM
    });
    let mut target = (passes>0).then(grid);
    for i in 0..=passes {
        crate::render::check_cancelled(cancelled)?;
        let final_pass=i==passes;
        let pipeline=&(match(fog,extended){(true,true)=>state.fog_extended_pipelines.as_ref().unwrap(),(true,false)=>state.fog_pipelines.as_ref().unwrap(),(false,true)=>state.extended_pipelines.as_ref().unwrap(),_=>&state.pipelines})[usize::from(final_pass)];
        let source = field.create_view(&Default::default());
        let dest = if final_pass {
            output.as_ref()
        } else {
            target.as_ref().unwrap()
        }
        .create_view(&Default::default());
        let mut entries=vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&source),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: if final_pass { 4 } else { 3 },
                    resource: wgpu::BindingResource::TextureView(&dest),
                },
            ];
        if fog&&!final_pass{entries.retain(|e|e.binding!=2);}
        if !final_pass {
            entries.push(wgpu::BindGroupEntry{binding:5,resource:wgpu::BindingResource::Buffer(wgpu::BufferBinding{
                buffer:&times,offset:u64::from(i)*stride as u64,size:wgpu::BufferSize::new(4)
            })});
        }
        let bindings = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Density resources"),
            layout: &pipeline.get_bind_group_layout(0),
            entries:&entries,
        });
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        if final_pass {
            pass.dispatch_workgroups(frame.width().div_ceil(8), frame.height().div_ceil(8), 1);
        } else {
            pass.dispatch_workgroups(n / 4, n / 4, n / 4);
        }
        drop(pass);
        if !final_pass {
            std::mem::swap(&mut field, target.as_mut().unwrap())
        }
    }
    ctx.queue.submit([encoder.finish()]);
    if let Some(entry) = disk.filter(|d| d.bake && !hit) {
        crate::atmos_cache::store_texture(&ctx, &field, &entry)?;
    }
    state.field = Some((key, tick, field));
    if std::env::var_os("AF_DENSITY_PROFILE").is_some() {
        eprintln!(
            "grid={n} tick={tick} simulated={} grid_bytes={}",
            passes,
            16 * n * n * n
        );
    }
    GpuFrame::from_texture(
        ctx,
        output,
        frame.width(),
        frame.height(),
        frame.time(),
        frame.role(),
        frame.depth(),
        frame.hdr(),
    )
}
