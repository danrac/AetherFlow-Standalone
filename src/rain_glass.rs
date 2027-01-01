//! Animated water surface, separate from free-falling particle simulation.
use crate::{
    document::{Document, Effect, Layer, Time},
    error,
    gpu_frame::GpuFrame,
    render::RenderTarget,
    Result,
};
use std::sync::{Arc, OnceLock};
use wgpu::util::DeviceExt;
pub const KIND: &str = "rain_glass";
pub const CONTROLS: &[crate::particles3d::Control] = &[
    ("left", "Left (%)", 0., 0., 100.),
    ("top", "Top (%)", 0., 0., 100.),
    ("right", "Right (%)", 100., 0., 100.),
    ("bottom", "Bottom (%)", 100., 0., 100.),
    ("seed", "Seed", 19., 0., 16777215.),
    ("density", "Surface density", 0.75, 0., 1.),
    ("opacity", "Mix", 1., 0., 1.),
    ("radius_min", "Minimum radius (px)", 2., 0.5, 96.),
    ("radius_max", "Maximum radius (px)", 12., 0.5, 96.),
    ("mobile", "Moving fraction", 0.33, 0., 1.),
    ("speed", "Maximum speed (px/s)", 74., 0., 2000.),
    ("direction", "Gravity from down (° right)", 0., -180., 180.),
    ("trail", "Trail length (px)", 174., 0., 500.),
    ("wander", "Meander (radii)", 0.38, 0., 1.),
    ("width", "Rivulet width", 0.32, 0., 1.),
    ("refraction", "Displacement (px)", 22., -200., 200.),
    ("reflection", "Reflection mix", 0.6, 0., 1.),
    ("background_blur", "Scene defocus (px)", 2., 0., 40.),
    ("glass_blur", "Glass defocus (px)", 0.2, 0., 20.),
    ("highlight", "Highlight gain", 1., 0., 4.),
    ("tint_r", "Red", 0.96, 0., 1.),
    ("tint_g", "Green", 0.99, 0., 1.),
    ("tint_b", "Blue", 1., 0., 1.),
    ("quality", "Defocus · draft / full", 0., 0., 1.),
    ("coalescence", "Cohesion", 0.85, 0., 1.),
    ("min_speed", "Minimum speed (fraction)", 0.22, 0., 1.),
    ("wetness", "Trail strength", 0.74, 0., 1.5),
    ("persistence", "Trail lifetime (s)", 2.4, 0.05, 8.),
    ("evaporation", "Evaporation (/s)", 0.26, 0., 5.),
    ("gravity", "Gravity (px/s²)", 12., 0., 500.),
    ("preroll", "Pre-roll (s)", 0.6, 0., 5.),
    ("shape_variation", "Shape variation", 0.82, 0., 1.),
    ("bead_aspect", "Bead aspect", 1.18, 0.65, 1.65),
    ("lens_power", "Internal lens strength", 1.35, 0., 3.),
    ("width_variation", "Width variation", 0.55, 0., 1.),
    ("film_width", "Wet spread (×)", 1.78, 0.5, 3.),
    ("flow_coupling", "Stream coupling", 0., 0., 1.),
    ("water_map", "Show water height", 0., 0., 1.),
];
pub fn discrete(id: &str) -> bool {
    matches!(id, "seed" | "quality" | "water_map")
}
pub const INPUTS: [(&str, &str, &str); 3] = [
    ("background", "Refract", "This layer"),
    ("reflection", "Reflection", "Refracted source"),
    ("mask", "Glass mask · alpha", "Full bounds"),
];
fn fail(s: impl ToString) -> crate::Error {
    error("RAIN_GLASS", KIND, &s.to_string())
}
pub fn eligible(layer: &Layer, owner: &str) -> bool {
    layer.id != owner
        && !layer.scene_3d
        && layer.camera.is_none()
        && layer.light.is_none()
        && layer.kind != "null"
        && layer.matte.is_none()
        && !layer.effects.iter().any(|e| e.kind == KIND)
}
pub fn validate_inputs(layers: &[Layer], owner: &str, fx: &Effect) -> Result<()> {
    for (key, id) in &fx.rain_inputs {
        if fx.kind != KIND
            || !INPUTS.iter().any(|x| x.0 == key)
            || !layers.iter().any(|l| &l.id == id && eligible(l, owner))
        {
            return Err(fail(format!("Invalid {key} source {id}. Choose a separate 2D layer without a matte or Rain on Glass.")));
        }
    }
    Ok(())
}
fn pipeline(ctx: &crate::gpu_context::GpuContext) -> Result<&'static wgpu::ComputePipeline> {
    static PIPE: OnceLock<Result<wgpu::ComputePipeline>> = OnceLock::new();
    PIPE.get_or_init(|| {
        let _guard = ctx
            .pipeline_lock
            .lock()
            .map_err(|_| fail("pipeline lock"))?;
        let d = &ctx.device;
        let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Rain on Glass"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/rain_glass.wgsl").into()),
        });
        let p = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(KIND),
            module: &module,
            entry_point: Some("glass"),
            layout: None,
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(fail(e));
        }
        Ok(p)
    })
    .as_ref()
    .map_err(Clone::clone)
}
pub(crate) fn render(
    doc: &Document,
    fx: &Effect,
    base: &GpuFrame,
    time: Time,
    target: RenderTarget,
    depth: usize,
    cancel: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    crate::render::check_cancelled(cancel)?;
    let mut p = Vec::with_capacity(32);
    for &(id, _, default, min, max) in CONTROLS {
        let value = fx.params.get(id).copied().unwrap_or(default);
        if !(min..=max).contains(&value) || discrete(id) && value.fract() != 0. {
            return Err(fail(id));
        }
        p.push(value as f32);
    }
    if p[7] > p[8] || p[0] > p[2] || p[1] > p[3] {
        return Err(fail("Check glass bounds and the droplet radius interval"));
    }
    let flow = crate::rain_flow::packet(
        &p,
        target.authored,
        target.extent,
        base.time().seconds(),
        cancel,
    )?;
    let coupling = p[36];
    let water_map=p[37];
    let optics = [p[24],p[31],p[32],p[33]];
    p.truncate(24);
    p.extend([
        base.time().seconds() as f32,
        fx.amount as f32,
        target.pixel_control_scale() as f32,
        if fx.rain_inputs.contains_key("mask") {
            1.
        } else {
            0.
        },
    ]);
    p.extend(optics);
    p.extend([coupling,water_map,0.,0.]);
    let resolve = |key: &str| -> Result<Option<GpuFrame>> {
        let Some(id) = fx.rain_inputs.get(key) else {
            return Ok(None);
        };
        let mut layer = doc
            .composition()
            .layers
            .iter()
            .find(|l| &l.id == id && eligible(l, ""))
            .ok_or_else(|| fail(format!("Missing {key} layer")))?
            .clone();
        layer.visible = true;
        crate::render::gpu_layer_frame_with_matte_target_depth(
            doc,
            &layer,
            time,
            depth + 1,
            target,
            cancel,
        )?
        .ok_or_else(|| fail(format!("{key} is unavailable at this time")))
        .map(Some)
    };
    let bg = resolve("background")?;
    let bg = bg.as_ref().unwrap_or(base);
    let refl = resolve("reflection")?;
    let refl = refl.as_ref().unwrap_or(bg);
    let mask = resolve("mask")?;
    let mask = mask.as_ref().unwrap_or(base);
    for f in [base, bg, refl, mask] {
        if [f.width(), f.height()] != target.extent {
            return Err(fail("Input domain mismatch"));
        }
    }
    let ctx = base.context();
    let d = &ctx.device;
    let pipe = pipeline(&ctx)?;
    let data = p.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
    let buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(KIND),
        contents: &data,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let bytes = flow
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect::<Vec<_>>();
    let field = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Water field"),
        contents: &bytes,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let output = Arc::new(crate::gpu_frame::create_frame_texture(
        &ctx,
        base.width(),
        base.height(),
        KIND,
    ));
    let views = [
        base.texture(),
        bg.texture(),
        refl.texture(),
        mask.texture(),
        output.as_ref(),
    ]
    .map(|tex| tex.create_view(&Default::default()));
    let mut entries = vec![wgpu::BindGroupEntry {
        binding: 0,
        resource: buffer.as_entire_binding(),
    }];
    for (i, v) in views.iter().enumerate() {
        entries.push(wgpu::BindGroupEntry {
            binding: 1 + i as u32,
            resource: wgpu::BindingResource::TextureView(v),
        })
    }
    entries.push(wgpu::BindGroupEntry {
        binding: 6,
        resource: field.as_entire_binding(),
    });
    let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(KIND),
        layout: &pipe.get_bind_group_layout(0),
        entries: &entries,
    });
    let mut encoder = d.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(base.width().div_ceil(8), base.height().div_ceil(8), 1);
    }
    crate::render::check_cancelled(cancel)?;
    ctx.queue.submit([encoder.finish()]);
    GpuFrame::from_texture(
        ctx,
        output,
        base.width(),
        base.height(),
        base.time(),
        base.role(),
        base.depth(),
        base.hdr(),
    )
}
