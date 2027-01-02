//! Stateless 3D emission. Each draw uploads only the live birth window and
//! evaluated controls. The GPU reconstructs every trajectory from its birth ID.
use crate::{
    document::{Document, Effect, Time},
    error, evaluate, Result,
};
pub const KIND: &str = "particles3d";
pub const SHADER: &str = include_str!("shaders/particles3d.wgsl");
pub type Control = (&'static str, &'static str, f64, f64, f64);
// Four consecutive parameters per vec4. Keep in sync with particles3d.wgsl.
pub const CONTROLS: &[Control] = &[
    ("seed", "Seed", 47., 0., 16777215.),
    ("rate", "Births / second", 280., 0., 10000.),
    ("life", "Lifetime (s)", 3., 0.01, 30.),
    ("pre_roll", "Pre-roll (s)", 3., 0., 60.),
    ("burst", "Burst count", 0., 0., 50000.),
    ("start", "Start (s)", 0., 0., 3600.),
    ("duration", "Continuous duration (s)", 3600., 0., 3600.),
    ("shape", "Shape · point / box / sphere / plane", 1., 0., 3.),
    ("origin_x", "Center X (% width)", 50., -200., 300.),
    ("origin_y", "Center Y (% height)", 0., -200., 300.),
    ("origin_z", "Center Z (px)", 0., -10000., 10000.),
    ("spread", "Random velocity (px/s)", 25., 0., 3000.),
    ("extent_x", "Width (% canvas)", 140., 0., 500.),
    ("extent_y", "Height (% canvas)", 15., 0., 500.),
    ("extent_z", "Depth (px)", 850., 0., 10000.),
    ("drag", "Drag (/s)", 0.1, 0., 20.),
    ("vx", "Velocity X", 15., -5000., 5000.),
    ("vy", "Velocity Y", 210., -5000., 5000.),
    ("vz", "Velocity Z", 0., -5000., 5000.),
    ("gravity", "Gravity Y", 8., -5000., 5000.),
    ("swirl", "Turbulence (px)", 22., 0., 500.),
    ("frequency", "Frequency (Hz)", 0.4, 0., 20.),
    ("spin", "Spin (°/s)", 45., -1080., 1080.),
    ("rotation", "Rotation (°)", 0., -360., 360.),
    ("radius", "Birth radius", 2.7, 0., 256.),
    ("end_radius", "Death radius", 1., 0., 256.),
    ("variation", "Size variation", 0.65, 0., 1.),
    ("aspect", "Height / width", 1., 0.05, 40.),
    ("birth_r", "Birth red", 0.85, 0., 1.),
    ("birth_g", "Birth green", 0.94, 0., 1.),
    ("birth_b", "Birth blue", 1., 0., 1.),
    ("birth_alpha", "Birth opacity", 0.95, 0., 1.),
    ("death_r", "Death red", 0.53, 0., 1.),
    ("death_g", "Death green", 0.71, 0., 1.),
    ("death_b", "Death blue", 1., 0., 1.),
    ("death_alpha", "Death opacity", 0.45, 0., 1.),
    ("fade_in", "Fade in (life fraction)", 0.06, 0., 1.),
    ("fade_out", "Fade out (life fraction)", 0.16, 0., 1.),
    ("soft", "Edge softness", 0.55, 0., 1.),
    (
        "sprite",
        "Sprite · disc / glow / star / input / cloud",
        0.,
        0.,
        4.,
    ),
    ("tilt", "Card tilt X (°)", 0., -180., 180.),
    ("tumble", "Tumble (°/s)", 0., -720., 720.),
    ("shutter", "Motion streak (ms)", 0., 0., 100.),
    ("shade", "Directional shading", 0., 0., 1.),
    ("near", "Near depth", 1., 0.1, 10000.),
    ("far", "Far depth", 50000., 1., 100000.),
    ("twinkle", "Twinkle", 0., 0., 1.),
    ("world", "World oriented", 0., 0., 1.),
    ("material", "Material · unlit / lit / emissive", 0., 0., 2.),
    ("ambient", "Ambient", 0.12, 0., 1.),
    ("gain", "Radiance", 1., 0., 16.),
    ("occlude", "Scene occlusion", 0., 0., 1.),
];
pub fn discrete(name: &str) -> bool {
    matches!(
        name,
        "seed" | "shape" | "burst" | "material" | "occlude" | "sprite" | "world"
    )
}
pub(crate) struct Draw {
    pub bytes: Vec<u8>,
    pub count: usize,
}
pub(crate) fn prepare(
    doc: &Document,
    e: &Effect,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Draw> {
    let bad = || {
        error(
            "PARTICLE_ERROR",
            KIND,
            "invalid parameters or more than 100000 live births",
        )
    };
    let mut p = Vec::new();
    for &(key, _, default, min, max) in CONTROLS {
        let v = e.params.get(key).copied().unwrap_or(default);
        if !(min..=max).contains(&v) || discrete(key) && v.fract() != 0. {
            return Err(bad());
        }
        p.push(v);
    }
    let elapsed = time.seconds() + p[3] - p[5];
    let rate = p[1];
    let first = ((elapsed - p[2]) * rate).floor().max(-1.) + 1.;
    let end = ((elapsed * rate).floor() + 1.)
        .min((p[6] * rate).ceil())
        .max(0.);
    let continuous = (end - first).max(0.);
    let burst = if (0.0..p[2]).contains(&elapsed) {
        p[4]
    } else {
        0.
    };
    let count = (continuous + burst) as usize;
    if count > 100000 || !elapsed.is_finite() || p[44] >= p[45] {
        return Err(bad());
    }
    let diameter = 2. * p[24].max(p[25]) * (1. + p[26]);
    if count as f64 * diameter * diameter * p[27] > 256_000_000. {
        return Err(error(
            "LIMIT_EXCEEDED",
            KIND,
            "Reduce particle count, size or aspect to stay within the projected sprite budget",
        ));
    }
    let window = [
        elapsed,
        if rate > 0. {
            elapsed - first / rate
        } else {
            0.
        },
        continuous,
        0.,
    ];
    p.extend(scene_packet(
        doc,
        time,
        e.amount,
        p[51] > 0.,
        window,
        count,
        512,
        cancelled,
    )?);
    let mut bytes: Vec<_> = p
        .into_iter()
        .flat_map(|v| (v as f32).to_le_bytes())
        .collect();
    bytes[268..272].copy_from_slice(&(first as u32).to_le_bytes());
    if count > 0
        && (crate::atmos_cache::enabled(e, "freeze_state")
            || crate::atmos_cache::operation().ends_with("-state"))
    {
        let mut key = b"motion".to_vec();
        key.extend(&bytes[..88]);
        key.extend(&bytes[208..216]);
        key.extend(&bytes[256..272]);
        if let Some(entry) = crate::atmos_cache::Entry::new("state", &key, true) {
            let data = if let Some(data) = entry.load(32 * count) {
                Some(data)
            } else if entry.bake {
                let data = bake(&bytes, count)?;
                crate::render::check_cancelled(cancelled)?;
                entry.save(&data)?;
                Some(data)
            } else {
                None
            };
            if let Some(data) = data {
                let offset = (bytes.len() / 16) as f32;
                bytes[280..284].copy_from_slice(&offset.to_le_bytes());
                bytes.extend(data);
            }
        }
    }
    Ok(Draw { bytes, count })
}
pub type Look = (&'static str, &'static [(&'static str, f64)]);
pub const LOOKS: &[Look] = &[
    ("snow", &[]),
    (
        "rain",
        &[
            ("rate", 2400.),
            ("life", 0.85),
            ("vy", 1140.),
            ("vx", -180.),
            ("drag", 0.),
            ("radius", 0.85),
            ("end_radius", 0.6),
            ("swirl", 0.),
            ("shutter", 19.),
            ("birth_alpha", 0.48),
            ("spin", 0.),
        ],
    ),
    (
        "sleet",
        &[
            ("rate", 1700.),
            ("life", 1.4),
            ("vx", -235.),
            ("vy", 560.),
            ("gravity", 190.),
            ("swirl", 2.),
            ("shutter", 8.),
            ("radius", 1.4),
        ],
    ),
    (
        "dust",
        &[
            ("rate", 115.),
            ("origin_y", 58.),
            ("extent_y", 110.),
            ("vy", -7.),
            ("life", 8.),
            ("pre_roll", 8.),
            ("gravity", 0.),
            ("sprite", 1.),
            ("frequency", 0.08),
            ("spread", 5.),
            ("birth_b", 0.5),
            ("birth_alpha", 0.52),
            ("radius", 4.),
            ("twinkle", 0.64),
        ],
    ),
    (
        "fairy",
        &[
            ("shape", 2.),
            ("origin_x", 27.),
            ("origin_y", 72.),
            ("extent_x", 8.),
            ("extent_z", 100.),
            ("vy", -225.),
            ("vx", 210.),
            ("gravity", 120.),
            ("sprite", 2.),
            ("spread", 43.),
            ("twinkle", 0.93),
            ("radius", 10.),
            ("end_radius", 2.),
            ("birth_g", 0.28),
            ("death_r", 0.1),
            ("material", 2.),
            ("gain", 2.),
        ],
    ),
    (
        "embers",
        &[
            ("origin_y", 105.),
            ("vy", -160.),
            ("gravity", 18.),
            ("vx", 45.),
            ("spread", 60.),
            ("sprite", 1.),
            ("radius", 6.),
            ("birth_g", 0.48),
            ("birth_b", 0.025),
            ("death_r", 1.),
            ("death_g", 0.04),
            ("death_b", 0.),
            ("twinkle", 0.7),
            ("material", 2.),
            ("gain", 3.),
            ("shutter", 15.),
        ],
    ),
    (
        "ash",
        &[
            ("origin_y", 95.),
            ("vy", -105.),
            ("gravity", 10.),
            ("vx", -40.),
            ("tumble", 250.),
            ("aspect", 1.75),
            ("shade", 0.93),
            ("birth_r", 0.22),
            ("birth_g", 0.16),
            ("birth_b", 0.13),
            ("death_alpha", 0.),
        ],
    ),
    (
        "cloud",
        &[
            ("rate", 42.),
            ("origin_y", 43.),
            ("extent_x", 102.),
            ("extent_y", 20.),
            ("vy", 0.),
            ("gravity", 0.),
            ("sprite", 4.),
            ("radius", 95.),
            ("end_radius", 145.),
            ("birth_alpha", 0.21),
            ("death_alpha", 0.08),
            ("soft", 1.),
            ("shade", 1.),
            ("spin", 0.),
            ("aspect", 0.56),
            ("frequency", 0.03),
        ],
    ),
    ("lit", &[("material", 1.)]),
    ("unlit_scene", &[("material", 1.)]),
];
fn bake(bytes: &[u8], count: usize) -> Result<Vec<u8>> {
    use wgpu::util::DeviceExt;
    let fail = |s: &str| error("PARTICLE_BAKE", KIND, s);
    let ctx = crate::gpu_context::shared().map_err(|e| fail(&e))?;
    let d = &ctx.device;
    let size = (count * 32) as u64;
    let input = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Motion inputs"),
        contents: bytes,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let output = d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Motion samples"),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let _guard = ctx.pipeline_lock.lock().map_err(|_| fail("lock"))?;
    let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Motion"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipe = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("Bake motion"),
        layout: None,
        module: &module,
        entry_point: Some("bake"),
        compilation_options: Default::default(),
        cache: None,
    });
    if let Some(e) = pollster::block_on(scope.pop()) {
        return Err(fail(&e.to_string()));
    }
    drop(_guard);
    let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipe.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: input.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: output.as_entire_binding(),
            },
        ],
    });
    let mut encoder = d.create_command_encoder(&Default::default());
    let mut pass = encoder.begin_compute_pass(&Default::default());
    pass.set_pipeline(&pipe);
    pass.set_bind_group(0, &group, &[]);
    pass.dispatch_workgroups((count as u32).div_ceil(64), 1, 1);
    drop(pass);
    ctx.queue.submit([encoder.finish()]);
    crate::atmos_cache::read_buffer(&ctx, &output, size)
}

/// Shared read-only scene packet. Both shaders use the same perspective
/// camera, inverse Euler angles, light records and world-space blockers.
#[allow(clippy::too_many_arguments)]
pub(crate) fn scene_packet(
    doc: &Document,
    time: Time,
    amount: f64,
    occlude: bool,
    window: [f64; 4],
    count: usize,
    limit: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<f64>> {
    scene_packet_impl(doc,time,amount,occlude,window,count,limit,cancelled,false)
}
/// Volume-only extended light transport. Particle legacy remains the exact
/// original two-vec4 light packet and explicitly refuses unsupported kinds.
pub(crate) fn volume_scene_packet(doc:&Document,time:Time,amount:f64,occlude:bool,window:[f64;4],count:usize,limit:usize,cancelled:&dyn Fn()->bool)->Result<Vec<f64>>{
    scene_packet_impl(doc,time,amount,occlude,window,count,limit.max(crate::volume_shadow_bvh::MAX_TRIANGLES),cancelled,true)
}
#[allow(clippy::too_many_arguments)]
fn scene_packet_impl(doc:&Document,time:Time,amount:f64,occlude:bool,window:[f64;4],count:usize,limit:usize,cancelled:&dyn Fn()->bool,extended:bool)->Result<Vec<f64>>{
    let c = doc.composition();
    let mut p = Vec::new();
    let w = c.width as f64;
    let h = c.height as f64;
    let focal = w.max(h) * 1.5;
    let camera = c
        .layers
        .iter()
        .find(|l| l.camera.is_some() && evaluate::layer_active(l, time));
    let view = camera
        .map(|l| crate::rigging::evaluated_transform(doc,l,time))
        .transpose()?
        .flatten();
    let lens = camera.and_then(|l| l.camera.as_ref());
    let offset = lens.map_or([0.; 2], |l| l.projection_offset);
    let pos = view
        .as_ref()
        .map_or(crate::scene_render_settings::implicit_camera_position(c,w,h), |v| v.position);
    let rot = view.as_ref().map_or([0.; 3], |v| v.rotation);
    p.extend([w, h, offset[0], offset[1]]);
    p.extend(pos);
    p.push(lens.map_or(focal, |l| l.zoom));
    p.extend(rot.map(|v| -v.to_radians()));
    p.push(amount);
    p.extend(window);
    if crate::scene_render_settings::effective_lens(doc,time)?.radius>0. {
        return Err(error("GPU_UNSUPPORTED","atmosphere","Particle and volume rendering do not support finite camera apertures"));
    }
    let lights = crate::scene_lights::resolved(doc, time)?;
    if !extended&&lights.iter().any(|l| matches!(l.source.kind,crate::scene_lights::Kind::Spot|crate::scene_lights::Kind::Area|crate::scene_lights::Kind::Ambient)) {
        return Err(error("GPU_UNSUPPORTED", "atmosphere",
            "Particle and volume lighting do not support active Spotlights, Area or Ambient lights"));
    }
    let triangles = if occlude {
        crate::scene3d::particle_occluders(doc, time, cancelled)?
    } else {
        Vec::new()
    };
    if triangles.len() > limit || count * triangles.len() > 4000000 {
        return Err(error(
            "LIMIT_EXCEEDED",
            "atmosphere",
            "Too many opaque blocker triangles",
        ));
    }
    p.extend([lights.len() as f64, triangles.len() as f64, 0., 0.]);
    if extended{
        use crate::scene_lights::{Kind,AreaShape};
        let work=lights.iter().map(|l|l.area.map_or(1,|a|a.samples)).sum::<u32>();
        if work>32{return Err(error("LIMIT_EXCEEDED","volume","Native volume lighting supports at most 32 authored light samples; reduce the composition transport quality explicitly"));}
        for l in lights{
            let kind=match l.source.kind{Kind::Directional=>0.,Kind::Point=>1.,Kind::Spot=>2.,Kind::Area=>3.,Kind::Ambient=>4.};
            p.extend(l.vector);p.push(l.source.distance);
            p.extend(l.source.color);p.push(l.source.intensity);
            p.extend(l.emission);p.push(kind);
            let [outer,inner]=l.source.cone_cosines();p.extend([outer,inner,if l.source.shadows{1.}else{0.},0.]);
            // Kind-specific payload: area native physical basis+count+shape,
            // or actual spot barn door frame/mask/angular planes.
            if let Some(a)=l.area{
                if a.samples==0||a.samples.isqrt().pow(2)!=a.samples{return Err(error("INVALID_VALUE","volume","Invalid native area light quadrature"));}
                p.extend(a.u);p.push(a.samples as f64);
                p.extend(a.v);p.push(if a.shape==AreaShape::Disk{1.}else{0.});
                p.extend([0.;8]);
            }else if let Some(b)=l.barn_doors{
                p.extend(b.u);p.push(b.mask as f64);p.extend(b.v);p.push(0.);p.extend(b.outer);p.extend(b.inner);
            }else{p.extend([0.;16]);}
        }
    }else{for l in lights {
        p.extend(l.vector);
        p.push(if l.source.kind == crate::scene_lights::Kind::Point {
            l.source.distance
        } else {
            0.
        });
        p.extend(l.source.color);
        p.push(l.source.intensity);
    }}
    if extended{
        // Dedicated exact native world-space blocker BVH: preserve actual
        // triangle predicate in shader, only reject conservative bounds.
        let packed=crate::volume_shadow_bvh::pack(&triangles).map_err(|e|error("VOLUME_BVH","volume",e))?;
        let start=p.len()/4; // 16 vec4 including 44 controls later
        p[18]=packed.nodes as f64;
        p[19]=(11+start+packed.nodes*3)as f64; // actual absolute triangle vec4 offset after density controls
        p.extend(packed.values);
    }else{for tri in triangles {
        for v in tri {
            p.extend(v);
            p.push(0.);
        }
    }}
    Ok(p)
}

#[test]
fn atmospheric_packet_refuses_spot_instead_of_substituting_point_or_directional() {
    let (doc, _) =
        crate::scene_lights::create(&crate::editor::blank(), crate::scene_lights::Kind::Spot)
            .unwrap();
    let err = scene_packet(
        &doc,
        Time::new(0, 1).unwrap(),
        1.,
        false,
        [0.; 4],
        1,
        512,
        &|| false,
    )
    .unwrap_err();
    assert_eq!(err.code, "GPU_UNSUPPORTED");
    assert!(err.message.contains("Spotlights"));
}

#[cfg(test)]
#[test]
fn volume_extended_packet_keeps_native_spot_area_ambient_and_legacy_refusal(){
 use crate::scene_lights::{Kind,AreaShape};
 let d=crate::editor::blank();let(mut d,spot)=crate::scene_lights::create(&d,Kind::Spot).unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap();let t=l.object_transform.as_mut().unwrap();t.position=[70.,80.,90.];t.rotation=[0.,12.,0.];
 let s=l.light.as_mut().unwrap();s.cone_angle=44.;s.cone_feather=30.;s.barn_doors.enabled=true;s.barn_doors.left=25.;s.shadows=true;
 let(mut d,area)=crate::scene_lights::create(&d,Kind::Area).unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==area).unwrap();let s=l.light.as_mut().unwrap();s.area_width=80.;s.area_shape=AreaShape::Disk;
 let(d,_)=crate::scene_lights::create(&d,Kind::Ambient).unwrap();let time=Time::new(0,1).unwrap();
 let lights=crate::scene_lights::resolved(&d,time).unwrap();assert_eq!(lights.len(),3);
 let p=volume_scene_packet(&d,time,1.,false,[32.,0.,0.,0.],0,96,&||false).unwrap();
 assert_eq!(p.len(),20+3*32);assert_eq!(p[16],3.);let mut seen=Vec::new();
 for(i,l)in lights.iter().enumerate(){let a=20+i*32;let kind=p[a+11];seen.push(kind as u32);
  assert_eq!(&p[a..a+3],&l.vector);assert_eq!(&p[a+4..a+7],&l.source.color);
  if l.source.kind==Kind::Spot{assert_eq!(&p[a+12..a+14],&l.source.cone_cosines());assert_eq!(&p[a+16..a+19],&l.barn_doors.unwrap().u);assert_eq!(p[a+19],l.barn_doors.unwrap().mask as f64);}
  if l.source.kind==Kind::Area{let b=l.area.unwrap();assert_eq!(&p[a+16..a+19],&b.u);assert_eq!(p[a+19],b.samples as f64);assert_eq!(&p[a+20..a+23],&b.v);assert_eq!(p[a+23],1.);}
 }
 seen.sort_unstable();assert_eq!(seen,vec![2,3,4]);
 assert!(scene_packet(&d,time,1.,false,[32.,0.,0.,0.],0,96,&||false).is_err());
}
