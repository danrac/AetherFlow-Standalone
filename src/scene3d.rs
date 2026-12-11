//! A shared perspective camera and depth buffer for contiguous 3D layer groups.
use crate::{
    document::{Document, Layer, Time},
    evaluate, render, Result,
};

#[cfg(test)]
#[derive(Clone)]
struct MainTriangleTrace {
    layer_id: String,
    world: [[f64; 3]; 3],
    camera: [[f64; 3]; 3],
    screen: [[f64; 3]; 3],
    normals: [[f64; 3]; 3],
    rgba: [f32; 4],
    material: [f32; 8],
    height_uvs: Option<[[f64; 2]; 3]>,
    height_samples: Option<[f32; 3]>,
}

#[cfg(test)]
thread_local! {
    static MAIN_TRIANGLE_TRACE: std::cell::RefCell<Option<Vec<MainTriangleTrace>>> = const { std::cell::RefCell::new(None) };
    static CPU_TRANSMISSION_BACKGROUND_PIXELS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CPU_TRANSMISSION_TRACE_TARGET: std::cell::Cell<Option<(usize, usize)>> = const { std::cell::Cell::new(None) };
    static CPU_TRANSMISSION_TRACE: std::cell::RefCell<Option<Vec<CpuTransmissionSampleTrace>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
#[derive(Clone, Debug)]
struct CpuTransmissionSampleTrace {
    layer_id: String,
    sample: usize,
    face_index: usize,
    depth: f64,
    screen_point: [f64; 2],
    normal: [f64; 3],
    ior: f64,
    sample_position: [f64; 2],
    sampled_background: [f64; 4],
    transmitted_rgb: Option<[f64; 3]>,
}

#[cfg(test)]
fn set_cpu_transmission_trace_pixel(x: usize, y: usize) {
    CPU_TRANSMISSION_TRACE_TARGET.with(|target| target.set(Some((x, y))));
    CPU_TRANSMISSION_TRACE.with(|trace| *trace.borrow_mut() = Some(Vec::new()));
}

#[cfg(test)]
fn take_cpu_transmission_trace() -> Vec<CpuTransmissionSampleTrace> {
    CPU_TRANSMISSION_TRACE_TARGET.with(|target| target.set(None));
    CPU_TRANSMISSION_TRACE.with(|trace| trace.borrow_mut().take().unwrap_or_default())
}

#[cfg(test)]
fn screen_refraction_sample_trace(
    background: &[[f32; 4]],
    width: usize,
    height: usize,
    x: f64,
    y: f64,
    normal: [f64; 3],
    ior: f64,
) -> Option<([f64; 2], [f64; 4])> {
    if width == 0 || height == 0 || background.len() != width * height {
        return None;
    }
    let length = normal.iter().map(|v| v * v).sum::<f64>().sqrt();
    if !length.is_finite() || length <= 1e-9 || !ior.is_finite() {
        return None;
    }
    let n = normal.map(|v| v / length);
    let edge = (n[0] * n[0] + n[1] * n[1]).sqrt().min(1.);
    let clamped_ior = ior.clamp(1., 3.);
    let eta = ((clamped_ior - 1.) / clamped_ior).clamp(0., 2. / 3.);
    let distance = 12. * eta * edge;
    let sx = (x + n[0] * distance).clamp(0., (width - 1) as f64);
    let sy = (y + n[1] * distance).clamp(0., (height - 1) as f64);
    let x0 = sx.floor() as usize;
    let y0 = sy.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = sx - x0 as f64;
    let fy = sy - y0 as f64;
    let pixel = |px: usize, py: usize| background[py * width + px];
    let mut value = [0.; 4];
    for (channel, result) in value.iter_mut().enumerate() {
        let top =
            f64::from(pixel(x0, y0)[channel]) * (1. - fx) + f64::from(pixel(x1, y0)[channel]) * fx;
        let bottom =
            f64::from(pixel(x0, y1)[channel]) * (1. - fx) + f64::from(pixel(x1, y1)[channel]) * fx;
        *result = top * (1. - fy) + bottom * fy;
    }
    Some(([sx, sy], value))
}

#[cfg(test)]
pub(crate) fn take_cpu_transmission_background_pixels() -> usize {
    CPU_TRANSMISSION_BACKGROUND_PIXELS.with(|pixels| pixels.replace(0))
}

#[cfg(test)]
fn begin_main_triangle_trace() {
    MAIN_TRIANGLE_TRACE.with(|trace| *trace.borrow_mut() = Some(Vec::new()));
}

#[cfg(test)]
fn take_main_triangle_trace() -> Vec<MainTriangleTrace> {
    MAIN_TRIANGLE_TRACE.with(|trace| trace.borrow_mut().take().unwrap_or_default())
}

/// Sample the already-composited image behind a transmissive 3D group.
///
/// This is intentionally a bounded screen-space approximation: it refracts
/// the background entering the scene group, not geometry from the same group,
/// and it does not produce transparent shadows. Keeping this helper separate
/// makes the CPU/GPU admission boundary and its eventual device implementation
/// explicit.
fn screen_refraction(
    background: &[[f32; 4]],
    width: usize,
    height: usize,
    x: f64,
    y: f64,
    normal: [f64; 3],
    ior: f64,
) -> Option<[f64; 3]> {
    if width == 0 || height == 0 || background.len() != width * height {
        return None;
    }
    let length = normal.iter().map(|v| v * v).sum::<f64>().sqrt();
    if !length.is_finite() || length <= 1e-9 || !ior.is_finite() {
        return None;
    }
    let n = normal.map(|v| v / length);
    let edge = (n[0] * n[0] + n[1] * n[1]).sqrt().min(1.);
    let clamped_ior = ior.clamp(1., 3.);
    let eta = ((clamped_ior - 1.) / clamped_ior).clamp(0., 2. / 3.);
    let distance = 12. * eta * edge;
    let sx = (x + n[0] * distance).clamp(0., (width - 1) as f64);
    let sy = (y + n[1] * distance).clamp(0., (height - 1) as f64);
    let x0 = sx.floor() as usize;
    let y0 = sy.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = sx - x0 as f64;
    let fy = sy - y0 as f64;
    let sample = |xx: usize, yy: usize| background[yy * width + xx];
    let mut value = [0.; 4];
    for (i, channel) in value.iter_mut().enumerate() {
        let top = sample(x0, y0)[i] as f64 * (1. - fx) + sample(x1, y0)[i] as f64 * fx;
        let bottom = sample(x0, y1)[i] as f64 * (1. - fx) + sample(x1, y1)[i] as f64 * fx;
        *channel = top * (1. - fy) + bottom * fy;
    }
    if value[3] <= 1e-6 {
        return None;
    }
    Some([
        value[0] / value[3],
        value[1] / value[3],
        value[2] / value[3],
    ])
}

/// Pack CPU-planned high/low affine planes for reciprocal depth and the two
/// perspective UV numerators. The screen points are the final projected
/// vertices after displacement, quantized to the f32 values the raster shader
/// consumes. Values are anchored at vertex zero to avoid large-coordinate
/// cancellation in the constant term. The fixed 72-vec4 triangle ABI stores
/// the origin plus eighteen coefficient words in records 64–68.
pub(crate) fn perspective_plane_packet(
    screen: [[f64; 3]; 3],
    uvs: [[f64; 2]; 3],
) -> Option<[f32; 20]> {
    if screen
        .iter()
        .flatten()
        .chain(uvs.iter().flatten())
        .any(|v| !v.is_finite())
    {
        return None;
    }
    let x1 = screen[1][0] - screen[0][0];
    let y1 = screen[1][1] - screen[0][1];
    let x2 = screen[2][0] - screen[0][0];
    let y2 = screen[2][1] - screen[0][1];
    let determinant = x1 * y2 - y1 * x2;
    if !determinant.is_finite() || determinant.abs() < 1e-9 {
        return None;
    }
    let values = [
        screen.map(|p| p[2]),
        std::array::from_fn(|i| uvs[i][0] * screen[i][2]),
        std::array::from_fn(|i| uvs[i][1] * screen[i][2]),
    ];
    let mut packet = [0.0f32; 20];
    packet[0] = screen[0][0] as f32;
    packet[1] = screen[0][1] as f32;
    if !packet[0].is_finite() || !packet[1].is_finite() {
        return None;
    }
    for (plane, at_vertices) in values.into_iter().enumerate() {
        let f1 = at_vertices[1] - at_vertices[0];
        let f2 = at_vertices[2] - at_vertices[0];
        let dx = (f1 * y2 - f2 * y1) / determinant;
        let dy = (x1 * f2 - x2 * f1) / determinant;
        let coefficients = [at_vertices[0], dx, dy];
        for (axis, value) in coefficients.into_iter().enumerate() {
            let high = value as f32;
            let low = (value - f64::from(high)) as f32;
            if !high.is_finite() || !low.is_finite() {
                return None;
            }
            let offset = 2 + plane * 6 + axis * 2;
            packet[offset] = high;
            packet[offset + 1] = low;
        }
    }
    Some(packet)
}

#[cfg(test)]
thread_local! {
    static FORCE_CPU_SCENE_COMPOSITE_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CPU_SCENE_COMPOSITE_OVERRIDE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Scoped test-only switch for independent CPU render oracles. The default
/// `composite` entry point may select the resident renderer when eligible;
/// tests that claim a CPU reference must explicitly hold this guard.
#[cfg(test)]
pub(crate) struct CpuSceneReferenceScope {
    previous_depth: usize,
    _thread_affinity: std::marker::PhantomData<std::rc::Rc<()>>,
}

#[cfg(test)]
pub(crate) fn force_cpu_scene_reference() -> CpuSceneReferenceScope {
    let previous_depth = FORCE_CPU_SCENE_COMPOSITE_DEPTH.with(|depth| {
        let previous = depth.get();
        depth.set(previous.saturating_add(1));
        previous
    });
    CpuSceneReferenceScope {
        previous_depth,
        _thread_affinity: std::marker::PhantomData,
    }
}

#[cfg(test)]
impl Drop for CpuSceneReferenceScope {
    fn drop(&mut self) {
        FORCE_CPU_SCENE_COMPOSITE_DEPTH.with(|depth| depth.set(self.previous_depth));
    }
}

#[cfg(test)]
pub(crate) fn reset_cpu_scene_reference_override_calls() {
    CPU_SCENE_COMPOSITE_OVERRIDE_CALLS.with(|calls| calls.set(0));
}

#[cfg(test)]
pub(crate) fn cpu_scene_reference_override_calls() -> usize {
    CPU_SCENE_COMPOSITE_OVERRIDE_CALLS.with(std::cell::Cell::get)
}

#[cfg(test)]
fn cpu_scene_reference_override_active() -> bool {
    let active = FORCE_CPU_SCENE_COMPOSITE_DEPTH.with(|depth| depth.get() > 0);
    if active {
        CPU_SCENE_COMPOSITE_OVERRIDE_CALLS.with(|calls| calls.set(calls.get().saturating_add(1)));
    }
    active
}

#[cfg(not(test))]
fn cpu_scene_reference_override_active() -> bool {
    false
}

pub fn composite(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    pixels: &mut [[f32; 4]],
    nesting: usize,
) -> Result<()> {
    let _ = composite_impl(
        doc,
        layers,
        time,
        pixels,
        nesting,
        !cpu_scene_reference_override_active(),
        None,
        None,
        false,
        None,
        &|| false,
    )?;
    Ok(())
}
/// Reference path: identical scene preparation, CPU rasterization and lighting.
pub fn composite_cpu(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    pixels: &mut [[f32; 4]],
    nesting: usize,
) -> Result<()> {
    let _ = composite_impl(
        doc,
        layers,
        time,
        pixels,
        nesting,
        false,
        None,
        None,
        false,
        None,
        &|| false,
    )?;
    Ok(())
}
/// Render an eligible scene group to an immutable resident frame without
/// crossing through a CPU pixel buffer. Geometry and material planning remain
/// CPU-owned; rasterization, lighting, and supersample resolve run on GPU.
#[cfg(test)]
pub(crate) fn render_gpu_frame(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
) -> Result<crate::gpu_frame::GpuFrame> {
    render_gpu_frame_cancelable(doc, layers, time, nesting, &|| false)
}
#[cfg(test)]
pub(crate) fn render_gpu_frame_cancelable(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    render_gpu_frame_depth_cancelable(doc, layers, time, nesting, cancelled)
}

/// Render a scene against a resident composited canvas snapshot. The frame is
/// consumed by the scene submission synchronously and must not be retained for
/// later work; this preserves the canvas ping-pong ordering without a CPU copy.
pub(crate) fn render_gpu_frame_with_background_cancelable(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
    background: &crate::gpu_frame::GpuFrame,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    render_gpu_frame_depth_cancelable_with_background(
        doc,
        layers,
        time,
        nesting,
        Some(background),
        cancelled,
    )
}

/// Render an isolated resident scene contribution for tests while preserving
/// the caller's composition nesting budget.
#[cfg(test)]
pub(crate) fn render_gpu_frame_depth(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
) -> Result<crate::gpu_frame::GpuFrame> {
    render_gpu_frame_depth_cancelable(doc, layers, time, nesting, &|| false)
}
pub(crate) fn render_gpu_frame_depth_cancelable(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    let needs_transparent_background = layers.iter().any(|layer| {
        crate::lighting::surface(doc, &layer.id).is_some_and(|surface| surface.transmission > 0.)
    });
    if needs_transparent_background {
        render::check_cancelled(cancelled)?;
        let composition = doc.composition();
        let transparent_background = crate::gpu_compositor::GpuCanvas::new(
            composition.width,
            composition.height,
            time,
            crate::precision::depth(doc) as u8,
            crate::precision::hdr(doc),
        )?
        .finish()?;
        render::check_cancelled(cancelled)?;
        return render_gpu_frame_depth_cancelable_with_background(
            doc,
            layers,
            time,
            nesting,
            Some(&transparent_background),
            cancelled,
        );
    }
    render_gpu_frame_depth_cancelable_with_background(doc, layers, time, nesting, None, cancelled)
}

fn render_gpu_frame_depth_cancelable_with_background(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    nesting: usize,
    gpu_background: Option<&crate::gpu_frame::GpuFrame>,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    let eligible = if gpu_background.is_some() {
        crate::gpu_scene::eligible_with_background(doc, layers)
    } else {
        crate::gpu_scene::eligible(doc, layers)
    };
    if !eligible {
        return Err(crate::error(
            "GPU_UNSUPPORTED",
            "scene3d",
            "scene contains a feature without a resident GPU stage",
        ));
    }
    let mut transparent = Vec::new();
    composite_impl(
        doc,
        layers,
        time,
        &mut transparent,
        nesting,
        true,
        None,
        None,
        true,
        gpu_background,
        cancelled,
    )?
    .ok_or_else(|| {
        crate::error(
            "GPU_UNSUPPORTED",
            "scene3d",
            "scene could not be rendered as a resident GPU frame",
        )
    })
}
#[allow(clippy::too_many_arguments)]
fn composite_impl(
    doc: &Document,
    layers: &[&Layer],
    time: Time,
    pixels: &mut [[f32; 4]],
    nesting: usize,
    accelerated: bool,
    mut collect: Option<&mut Vec<crate::scene_lights::Occluder>>,
    mut collect_transparent: Option<&mut Vec<crate::scene_lights::TransparentOccluder>>,
    resident_output: bool,
    gpu_background: Option<&crate::gpu_frame::GpuFrame>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<crate::gpu_frame::GpuFrame>> {
    let accelerated = accelerated
        && if gpu_background.is_some() {
            crate::gpu_scene::eligible_with_background(doc, layers)
        } else {
            crate::gpu_scene::eligible(doc, layers)
        };
    if resident_output && !accelerated && collect.is_none() {
        return Err(crate::error(
            "GPU_UNSUPPORTED",
            "scene3d",
            "scene is not eligible for resident GPU rasterization",
        ));
    }
    // Preserve the legacy reference cap. The resident route follows the
    // actual requested device binding limit and the scene shader's exact-f32
    // texel-index range; final packed-byte and whole-scene budgets are checked
    // again before GPU allocation.
    let atlas_texel_limit = if resident_output {
        crate::gpu_scene::max_scene_atlas_texels()?
    } else {
        4_194_304
    };
    let mut triangles = Vec::new();
    let mut atlas = Vec::new();
    let mut atlas_len = 0usize;
    let mut cpu_atlas_copies = Vec::new();
    let mut atlas_copies = Vec::new();
    let mut atlas_items = std::collections::HashMap::new();
    let c = doc.composition();
    let projection =
        render::viewport_projection(doc).unwrap_or([0., 0., 1., c.width as f64, c.height as f64]);
    let (source_width, source_height) = (projection[3], projection[4]);
    if ![1, 4, 16, 64].contains(&c.scene_samples)
        || c.width == 0
        || c.height == 0
        || if resident_output {
            c.width > crate::document::MAX_GPU_CANVAS_DIMENSION
                || c.height > crate::document::MAX_GPU_CANVAS_DIMENSION
                || c.width as u64 * c.height as u64 > crate::document::MAX_GPU_CANVAS_PIXELS
        } else {
            c.width as u64 * c.height as u64 > crate::document::MAX_PIXELS as u64
        }
        || (resident_output && !pixels.is_empty())
        || (!resident_output
            && collect.is_none()
            && pixels.len() != c.width as usize * c.height as usize)
    {
        return Err(crate::error(
            "INVALID_VALUE",
            "scene3d",
            "Bounded dimensions, matching output and 1/4/16/64 samples required",
        ));
    }
    let lights = crate::scene_lights::resolved(doc, time)?;
    let (environment, reflection, gpu_reflection, reflection_rotation) = if collect.is_some() {
        // Shadow collection needs only caster geometry and material metadata.
        // Loading an environment here decodes pixels and builds SH/reflection
        // data that cannot affect the occluder list.
        ([[0.; 3]; 9], None, None, 0.)
    } else if resident_output {
        let scene = crate::gpu_environment::load_scene(doc)?;
        (scene.coefficients, None, scene.reflection, scene.rotation)
    } else {
        let (coefficients, reflection) = crate::environment::load_scene(doc)?;
        let rotation = reflection.as_ref().map_or(0.0, |map| map.rotation);
        (coefficients, reflection, None, rotation)
    };
    let has_reflection = reflection.is_some() || gpu_reflection.is_some();
    if let Some(texture) = &gpu_reflection {
        atlas_len = texture.atlas_texel_count();
        atlas_copies.push(crate::gpu_scene::TextureAtlasCopy {
            offset: 0,
            texture: texture.clone(),
        });
    } else if let Some(map) = &reflection {
        if resident_output {
            atlas_len = map.pixels.len();
            cpu_atlas_copies.push(crate::gpu_scene::CpuTextureAtlasCopy {
                offset: 0,
                pixels: map.pixels.clone(),
            });
        } else {
            atlas.extend_from_slice(&map.pixels);
            atlas_len = atlas.len();
        }
    }
    if atlas_len > atlas_texel_limit {
        return Err(crate::error(
            "GPU_RESOURCE_BUDGET",
            "scene3d",
            "environment atlas exceeds the resident scene budget",
        ));
    }
    let mut occluders = Vec::new();
    let mut transparent_occluders = Vec::new();
    if collect.is_none() && lights.iter().any(|l| l.source.shadows) {
        composite_impl(
            doc,
            layers,
            time,
            pixels,
            nesting,
            false,
            Some(&mut occluders),
            Some(&mut transparent_occluders),
            resident_output,
            gpu_background,
            cancelled,
        )?;
    }
    let samples = c.scene_samples as usize;
    let grid = if samples == 64 {
        8
    } else if samples == 16 {
        4
    } else if samples == 4 {
        2
    } else {
        1
    };
    let offsets: Vec<[f64; 2]> = (0..samples)
        .map(|i| {
            [
                (i % grid) as f64 / grid as f64 + 0.5 / grid as f64,
                (i / grid) as f64 / grid as f64 + 0.5 / grid as f64,
            ]
        })
        .collect();
    let width = c.width as usize;
    let height = c.height as usize;
    // Keep one immutable copy for screen-space transmission. It is the
    // composited input to this contiguous 3D group, so later transmissive
    // layers cannot accidentally sample their own output.
    let needs_cpu_background = !resident_output
        && collect.is_none()
        && layers.iter().any(|layer| {
            crate::lighting::surface(doc, &layer.id)
                .is_some_and(|surface| surface.transmission > 0.)
        });
    let background = if needs_cpu_background {
        #[cfg(test)]
        CPU_TRANSMISSION_BACKGROUND_PIXELS.with(|count| {
            count.set(count.get().saturating_add(pixels.len()));
        });
        pixels.to_vec()
    } else {
        Vec::new()
    };
    let default_focal = source_width.max(source_height) * 1.5;
    let camera = c
        .layers
        .iter()
        .find(|l| l.camera.is_some() && evaluate::layer_active(l, time));
    let focal = camera
        .and_then(|l| l.camera.as_ref())
        .map_or(default_focal, |camera| camera.zoom);
    let projection_offset = camera
        .and_then(|l| l.camera.as_ref())
        .map_or([0.; 2], |camera| camera.projection_offset);
    let mut depth = if accelerated || collect.is_some() {
        Vec::new()
    } else {
        vec![f64::NEG_INFINITY; width * height * samples]
    };
    let mut front = if collect.is_some() || resident_output {
        Vec::new()
    } else {
        vec![[0f32; 4]; width * height * if accelerated { 1 } else { samples }]
    };
    let reference_catchers = !accelerated
        && collect.is_none()
        && layers
            .iter()
            .any(|layer| crate::camera_solve::is_shadow_catcher(doc, &layer.id));
    let mut catcher_samples = if reference_catchers {
        vec![(f64::NEG_INFINITY, 0.); front.len()]
    } else {
        Vec::new()
    };
    for layer in layers {
        if cancelled() {
            return Err(crate::error(
                "CANCELLED",
                "scene3d",
                "scene preparation cancelled",
            ));
        }
        let modifier_matrix = crate::modifiers::render_matrix(doc, layer);
        let parent_matrix = crate::parenting3d::correction(doc, layer, time)?;
        let modified = |p: [f64; 3]| {
            crate::parenting3d::point(parent_matrix, crate::modifiers::point3(modifier_matrix, p))
        };
        let view = camera
            .map(|l| evaluate::object_transform(l, layer.render_time.unwrap_or(time)))
            .transpose()?
            .flatten();
        let camera_point = |mut p: [f64; 3]| {
            let position = view.as_ref().map_or(
                [source_width * 0.5, source_height * 0.5, default_focal],
                |v| v.position,
            );
            for i in 0..3 {
                p[i] -= position[i];
            }
            if let Some(v) = &view {
                for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate().rev() {
                    let (s, co) = (-v.rotation[axis]).to_radians().sin_cos();
                    let x = p[a] * co - p[b] * s;
                    p[b] = p[a] * s + p[b] * co;
                    p[a] = x;
                }
            }
            [
                p[0] + source_width * 0.5,
                p[1] + source_height * 0.5,
                p[2] + focal,
            ]
        };
        if !evaluate::layer_active(layer, time) {
            continue;
        }
        if layer.camera.is_some() || layer.kind == "null" {
            continue;
        }
        let Some(object) = evaluate::object_transform(layer, time)? else {
            continue;
        };
        let (position, mut opacity) = evaluate::layer_values(layer, time)?;
        let extrusion = if layer.extrusion.is_some() {
            Some(crate::text3d::geometry(doc, layer)?)
        } else {
            None
        };
        let text_surfaces = extrusion
            .as_ref()
            .map(|_| crate::text3d::surfaces(doc, layer));
        if let Some((_, alpha)) = &text_surfaces {
            opacity *= alpha;
        }
        let transform = if layer.spatial_coordinates {
            crate::document::Transform {
                anchor: layer.spatial_anchor,
                ..Default::default()
            }
        } else {
            evaluate::transform(layer, time)?
        };
        let item = layer
            .source
            .as_ref()
            .and_then(|id| doc.assets.iter().find(|a| &a.id == id));
        let source_time = evaluate::source_time(layer, time)?;
        if item.is_some_and(|item| {
            item.kind == "video"
                && item
                    .duration
                    .is_some_and(|duration| source_time.seconds() >= duration)
        }) {
            continue;
        }
        let is_mesh = item.is_some_and(|item| item.kind == "mesh");
        let nested_composition_source = layer.source.as_ref().is_some_and(|source| {
            doc.compositions
                .iter()
                .any(|composition| &composition.id == source)
        });
        let shadow_collection = collect.is_some();
        let catcher = crate::camera_solve::is_shadow_catcher(doc, &layer.id);
        if catcher && shadow_collection {
            continue;
        }
        let has_base_texture = item
            .is_some_and(|item| matches!(item.kind.as_str(), "image" | "video"))
            || crate::lighting::surface(doc, &layer.id)
                .is_some_and(|surface| surface.texture.is_some())
            || crate::lighting::surface(doc, &layer.id)
                .is_some_and(|surface| surface.maps.workflow.contains_key("Image"));
        let has_base_texture = has_base_texture
            || crate::lighting::surface(doc, &layer.id)
                .is_some_and(|surface| surface.maps.recipes.contains_key("Image"));
        let solid_plane = layer.shape.is_none()
            && layer.kind == "solid"
            && !nested_composition_source
            && item.is_none_or(|a| a.kind == "solid" && a.path_geometry.is_none())
            && layer.masks.is_empty()
            && layer.effects.iter().all(|e| !e.enabled);
        let plane_surface = solid_plane.then(|| {
            crate::lighting::surface(doc, &layer.id).unwrap_or_else(|| {
                let rgba = evaluate::material(doc, layer).1;
                crate::lighting::Surface {
                    enabled: c.layers.iter().any(|l| l.light.is_some()),
                    color: [rgba[0], rgba[1], rgba[2]],
                    specular: 0.,
                    ..Default::default()
                }
            })
        });
        let lit_plane = plane_surface.as_ref().is_some_and(|s| s.enabled);
        if lit_plane {
            opacity *= evaluate::material(doc, layer).1[3];
        }

        let resident_image_video_plane_source = resident_output
            && !is_mesh
            && layer.matte.is_none()
            && !crate::roto::attached(doc, layer)
            && layer.masks.is_empty()
            && layer.shape.is_none()
            && layer.effects.iter().all(|effect| !effect.enabled)
            && item.is_some_and(|item| matches!(item.kind.as_str(), "image" | "video"));
        let prepared_surface = crate::lighting::surface(doc, &layer.id);
        let resident_prepared_direct_source_plane = resident_output
            && !is_mesh
            && layer.matte.is_none()
            && !crate::roto::attached(doc, layer)
            && (item.is_some_and(|item| {
                (matches!(item.kind.as_str(), "vector" | "text") && layer.extrusion.is_none())
                    || (matches!(item.kind.as_str(), "image" | "video")
                        && (layer.shape.is_some()
                            || !layer.masks.is_empty()
                            || layer.effects.iter().any(|effect| effect.enabled)))
            }) || ((layer.shape.is_some() || layer.kind == "shape")
                && item.is_none_or(|item| item.kind == "solid"))
                || (layer.kind == "solid"
                    && item.is_none_or(|item| item.kind == "solid")
                    && (layer.shape.is_some()
                        || item.is_some_and(|item| item.path_geometry.is_some())
                        || !layer.masks.is_empty()
                        || layer.effects.iter().any(|effect| effect.enabled))))
            && item.is_none_or(|item| {
                !matches!(item.kind.as_str(), "vector" | "text" | "solid")
                    || prepared_surface
                        .as_ref()
                        .is_none_or(|surface| !surface.enabled && surface.transmission == 0.)
                    || matches!(item.kind.as_str(), "vector" | "text")
                    || (item.kind == "solid"
                        && layer.kind == "solid"
                        && (!layer.masks.is_empty()
                            || layer.effects.iter().any(|effect| effect.enabled)))
                    || (matches!(item.kind.as_str(), "solid")
                        && layer.shape.is_some()
                        && layer.masks.is_empty()
                        && layer.effects.iter().all(|effect| !effect.enabled)
                        && crate::gpu_scene::prepared_flat_surface_can_be_lit(
                            prepared_surface.as_ref(),
                        ))
            });
        let resident_nested_source_plane = resident_output
            && nested_composition_source
            && layer.matte.is_none()
            && !crate::roto::attached(doc, layer);
        let resident_prepared_source_plane =
            resident_prepared_direct_source_plane || resident_nested_source_plane;
        let prepared_flat_source = (layer.shape.is_some() || layer.kind == "shape")
            && item.is_none_or(|item| item.kind == "solid")
            && layer.masks.is_empty()
            && layer.effects.iter().all(|effect| !effect.enabled);
        let prepared_lit_surface = resident_output
            && prepared_flat_source
            && crate::gpu_scene::prepared_flat_surface_can_be_lit(prepared_surface.as_ref());
        let resident_lit_prepared_source_plane =
            resident_output && resident_prepared_direct_source_plane && prepared_lit_surface;
        // The established CPU image/video plane branch composites its source
        // frame directly and does not apply the mesh Surface/PBR shader. Keep
        // that appearance even when an unused Surface record is attached.
        let resident_unlit_plane_source = resident_image_video_plane_source
            || (resident_prepared_source_plane && !resident_lit_prepared_source_plane);
        // A plain solid plane with no enabled Surface/light uses its authored
        // material color on both reference and resident paths. The resident
        // path previously applied this branch while CPU composition fell
        // through to the default shaded color, so toggling an unchanged 2D
        // solid into 3D changed its appearance even under the default camera.
        let unlit_solid = solid_plane && !lit_plane;
        if unlit_solid {
            opacity *= evaluate::material(doc, layer).1[3];
        }
        let (mut base_texture, mut gpu_base_texture) =
            if shadow_collection || resident_unlit_plane_source {
                (None, None)
            } else if resident_output {
                match crate::mesh_texture::load_gpu_base_source(doc, layer, time, cancelled)? {
                    Some((metadata, source)) => (Some(metadata), Some(source)),
                    None if resident_unlit_plane_source => (None, None),
                    // `None` means there is no enabled base image map. Authored
                    // but unsupported GPU sources fail in load_gpu_base_source;
                    // never decode or build pixels through the CPU reference here.
                    None => (None, None),
                }
            } else {
                (crate::mesh_texture::load(doc, layer, time)?, None)
            };
        if resident_image_video_plane_source && base_texture.is_none() {
            let item = item.unwrap();
            let source = crate::mesh_texture::load_gpu_source_cancelable(
                item,
                source_time,
                crate::gpu_mesh_textures::Interpretation::Color,
                false,
                cancelled,
            )?;
            let width = source.texture.width() as usize;
            let height = source.texture.height() as usize;
            let uvs = std::sync::Arc::new(vec![
                Some([[0., 1.], [1., 1.], [1., 0.]]),
                Some([[0., 1.], [1., 0.], [0., 0.]]),
            ]);
            base_texture = Some(crate::mesh_texture::Texture {
                levels: Vec::new(),
                mapping: crate::mesh_texture::Mapping::default(),
                width,
                height,
                pixels: Vec::new(),
                uvs,
            });
            gpu_base_texture = Some(source);
        }
        if resident_prepared_source_plane {
            let (size, _) = evaluate::material(doc, layer);
            let local_width = size[0].ceil().clamp(1., 4096.) as u32;
            let local_height = size[1].ceil().clamp(1., 4096.) as u32;
            // Match the CPU plane source: render the authored layer in an
            // isolated local canvas, with its own 2D transforms removed, then
            // project that complete result through the 3D plane geometry.
            // Keeping the original layer in the cloned document preserves its
            // source clock, masks, effects, and nested 2D/Roto composition.
            let mut isolated = doc.clone();
            isolated.composition_mut().width = local_width;
            isolated.composition_mut().height = local_height;
            if let Some(links) = isolated
                .extensions
                .get_mut(crate::parenting::EXT)
                .and_then(|value| value.as_object_mut())
            {
                links.remove(&layer.id);
            }
            let mut local = (*layer).clone();
            local.scene_3d = false;
            local.object_transform = None;
            local.position = [0., 0.];
            local.transform = Default::default();
            local.matte = None;
            local.blend = "normal".into();
            local.tracks.retain(|track| track.property == "opacity");
            // Pass an immutable local-layer override directly to the resident
            // source renderer. The validated document keeps its authored 3D
            // layer flags, complete order, camera/light context, and all
            // parent links; only the override is presented as a 2D source.
            // This also bypasses only the consumer composition's graph while
            // recursive nested-source rendering still evaluates source graphs.
            let frame = render::gpu_layer_frame_with_matte_depth(
                &isolated,
                &local,
                time,
                nesting + 1,
                cancelled,
            )?
            .ok_or_else(|| {
                crate::error(
                    "GPU_UNSUPPORTED",
                    &layer.id,
                    "local 3D plane source has no resident layer stage",
                )
            })?;
            let source_texture = crate::gpu_mesh_textures::copy_frame_to_mesh_texture(
                &frame,
                crate::gpu_mesh_textures::Interpretation::Color,
                false,
            )?;
            let width = source_texture.width() as usize;
            let height = source_texture.height() as usize;
            let uvs = std::sync::Arc::new(vec![
                Some([[0., 1.], [1., 1.], [1., 0.]]),
                Some([[0., 1.], [1., 0.], [0., 0.]]),
            ]);
            base_texture = Some(crate::mesh_texture::Texture {
                levels: Vec::new(),
                mapping: crate::mesh_texture::Mapping::default(),
                width,
                height,
                pixels: Vec::new(),
                uvs,
            });
            gpu_base_texture = Some(crate::mesh_texture::GpuTextureSource {
                texture: source_texture,
                decoder: "resident-composition".into(),
                pts: Some(frame.time()),
                source_size: [width as u32, height as u32],
                pixel_aspect: 1.,
            });
        }
        let mut texture_info = [0.; 4];
        if accelerated {
            if let Some(texture) = &base_texture {
                let id = crate::lighting::surface(doc, &layer.id)
                    .and_then(|surface| surface.texture)
                    .map_or_else(
                        || format!("plane-source:{}", layer.id),
                        |id| format!("{id}:{}", texture.levels.len()),
                    );
                if let Some(info) = atlas_items.get(&id) {
                    texture_info = *info;
                } else {
                    let source_texel_count = gpu_base_texture
                        .as_ref()
                        .map_or(texture.pixels.len(), |source| {
                            source.texture.atlas_texel_count()
                        });
                    if atlas_len
                        .checked_add(source_texel_count)
                        .is_none_or(|next| next > atlas_texel_limit)
                    {
                        if resident_output {
                            return Err(crate::error(
                                "GPU_UNSUPPORTED",
                                "scene3d",
                                "texture atlas exceeds the resident scene budget",
                            ));
                        }
                        return composite_impl(
                            doc, layers, time, pixels, nesting, false, None, None, false, None,
                            cancelled,
                        );
                    }
                    texture_info = [
                        atlas_len as f32,
                        texture.width as f32,
                        texture.height as f32,
                        1.,
                    ];
                    if let Some(source) = &gpu_base_texture {
                        let offset = atlas_len;
                        atlas_len += source_texel_count;
                        atlas_copies.push(crate::gpu_scene::TextureAtlasCopy {
                            offset,
                            texture: source.texture.clone(),
                        });
                    } else if resident_output {
                        let offset = atlas_len;
                        atlas_len += texture.pixels.len();
                        cpu_atlas_copies.push(crate::gpu_scene::CpuTextureAtlasCopy {
                            offset,
                            pixels: texture.pixels.clone(),
                        });
                    } else {
                        atlas.extend_from_slice(&texture.pixels);
                        atlas_len = atlas.len();
                    }
                    atlas_items.insert(id, texture_info);
                }
            }
        }
        let needs_gpu_displacement_query = resident_output
            && crate::lighting::surface(doc, &layer.id).is_some_and(|surface| {
                surface.maps.height.is_some() && surface.maps.displacement != 0.
            });
        let gpu_data_texture = if resident_output {
            crate::mesh_texture::load_gpu_maps(doc, layer, time, cancelled)?
        } else {
            None
        };
        let data_texture = if needs_gpu_displacement_query {
            let maps = gpu_data_texture.as_ref().ok_or_else(|| {
                crate::error(
                    "MISSING_TEXTURE",
                    &layer.id,
                    "displacement map did not produce a resident texture",
                )
            })?;
            Some(crate::mesh_texture::gpu_texture_metadata(
                doc,
                layer,
                maps.texture.width() as usize,
                maps.texture.height() as usize,
                maps.mapping.clone(),
                false,
            )?)
        } else if resident_output {
            None
        } else if shadow_collection
            && crate::lighting::surface(doc, &layer.id).is_some_and(|surface| {
                surface.maps.height.is_some() && surface.maps.displacement != 0.
            })
        {
            // Named CPU reference collection retains the original full CPU
            // sampler. Resident paths use only compact queried heights from
            // their GPU material texture, for both main geometry and casters.
            crate::mesh_texture::load_maps(doc, layer, time)?
        } else if shadow_collection {
            None
        } else {
            crate::mesh_texture::load_maps(doc, layer, time)?
        };
        let mut data_info = [0.; 4];
        if accelerated {
            if let Some(maps) = &gpu_data_texture {
                let texture = &maps.texture;
                let id = format!("data:{}:{}", layer.id, texture.mip_count());
                if let Some(info) = atlas_items.get(&id) {
                    data_info = *info;
                } else {
                    let source_texel_count = texture.atlas_texel_count();
                    let next_len = atlas_len.checked_add(source_texel_count).ok_or_else(|| {
                        crate::error("LIMIT_EXCEEDED", "scene3d", "data-map atlas overflow")
                    })?;
                    if next_len > atlas_texel_limit {
                        return Err(crate::error(
                            "GPU_UNSUPPORTED",
                            "scene3d",
                            "data-map atlas exceeds the resident scene budget",
                        ));
                    }
                    data_info = [
                        atlas_len as f32,
                        texture.width() as f32,
                        texture.height() as f32,
                        maps.mapping.code(),
                    ];
                    atlas_copies.push(crate::gpu_scene::TextureAtlasCopy {
                        offset: atlas_len,
                        texture: texture.clone(),
                    });
                    atlas_len = next_len;
                    atlas_items.insert(id, data_info);
                }
            } else if let Some(texture) = &data_texture {
                let id = format!("data:{}", layer.id);
                if let Some(info) = atlas_items.get(&id) {
                    data_info = *info;
                } else {
                    if atlas_len
                        .checked_add(texture.pixels.len())
                        .is_none_or(|next| next > atlas_texel_limit)
                    {
                        if resident_output {
                            return Err(crate::error(
                                "GPU_UNSUPPORTED",
                                "scene3d",
                                "data-map atlas exceeds the resident scene budget",
                            ));
                        }
                        return composite_impl(
                            doc, layers, time, pixels, nesting, false, None, None, false, None,
                            cancelled,
                        );
                    }
                    data_info = [
                        atlas_len as f32,
                        texture.width as f32,
                        texture.height as f32,
                        texture.mapping.code(),
                    ];
                    if resident_output {
                        let offset = atlas_len;
                        atlas_len += texture.pixels.len();
                        cpu_atlas_copies.push(crate::gpu_scene::CpuTextureAtlasCopy {
                            offset,
                            pixels: texture.pixels.clone(),
                        });
                    } else {
                        atlas.extend_from_slice(&texture.pixels);
                        atlas_len = atlas.len();
                    }
                    atlas_items.insert(id, data_info);
                }
            }
        }
        let (normal_texture, gpu_normal_texture) = if shadow_collection {
            (None, None)
        } else if resident_output {
            match crate::mesh_texture::load_gpu_normal_source(doc, layer, time, cancelled)? {
                Some((metadata, source)) => (Some(metadata), Some(source)),
                // An absent normal map is empty. Unsupported authored sources
                // are reported by the GPU loader instead of falling through
                // to CPU rasterization and mip generation.
                None => (None, None),
            }
        } else {
            (crate::mesh_texture::load_normal(doc, layer, time)?, None)
        };
        let mut normal_info = [0.; 4];
        if accelerated {
            if let Some(texture) = &normal_texture {
                let id = format!("normal:{}", layer.id);
                if let Some(info) = atlas_items.get(&id) {
                    normal_info = *info;
                } else {
                    let source_texel_count = gpu_normal_texture
                        .as_ref()
                        .map_or(texture.pixels.len(), |source| {
                            source.texture.atlas_texel_count()
                        });
                    if atlas_len
                        .checked_add(source_texel_count)
                        .is_none_or(|next| next > atlas_texel_limit)
                    {
                        if resident_output {
                            return Err(crate::error(
                                "GPU_UNSUPPORTED",
                                "scene3d",
                                "normal-map atlas exceeds the resident scene budget",
                            ));
                        }
                        return composite_impl(
                            doc, layers, time, pixels, nesting, false, None, None, false, None,
                            cancelled,
                        );
                    }
                    normal_info = [
                        atlas_len as f32,
                        texture.width as f32,
                        texture.height as f32,
                        texture.mapping.code(),
                    ];
                    if let Some(source) = &gpu_normal_texture {
                        let offset = atlas_len;
                        atlas_len += source_texel_count;
                        atlas_copies.push(crate::gpu_scene::TextureAtlasCopy {
                            offset,
                            texture: source.texture.clone(),
                        });
                    } else if resident_output {
                        let offset = atlas_len;
                        atlas_len += texture.pixels.len();
                        cpu_atlas_copies.push(crate::gpu_scene::CpuTextureAtlasCopy {
                            offset,
                            pixels: texture.pixels.clone(),
                        });
                    } else {
                        atlas.extend_from_slice(&texture.pixels);
                        atlas_len = atlas.len();
                    }
                    atlas_items.insert(id, normal_info);
                }
            }
        }
        let mut texture = None;
        let mut smooth_normals = None;
        let mut gpu_displacement = false;
        let mut gpu_displacement_amount = 0.;
        // Displacement may refine a mesh per face. Keep the generated UV
        // corners beside the generated triangles so base/data/normal maps
        // continue to address the refined geometry correctly.
        let mut refined_uvs: Option<std::sync::Arc<crate::media::CornerUvs>> = None;
        #[cfg(test)]
        let mut refined_height_samples: Option<std::sync::Arc<Vec<[f32; 3]>>> = None;
        let (vertices, faces) = if let Some(geometry) = &extrusion {
            let vertices = geometry
                .mesh
                .0
                .iter()
                .map(|v| {
                    let mut p = [
                        (v[0] as f64 - object.anchor[0]) * object.scale[0],
                        (v[1] as f64 - object.anchor[1]) * object.scale[1],
                        (v[2] as f64 - object.anchor[2]) * object.scale[2],
                    ];
                    for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                        let (sin, cos) = object.rotation[axis].to_radians().sin_cos();
                        let x = p[a] * cos - p[b] * sin;
                        p[b] = p[a] * sin + p[b] * cos;
                        p[a] = x;
                    }
                    modified(std::array::from_fn(|i| {
                        p[i] + object.anchor[i] + object.position[i]
                    }))
                })
                .collect();
            (vertices, geometry.mesh.1.clone())
        } else if is_mesh {
            let mesh = crate::primitives::source_geometry(item.unwrap())?;
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for v in &mesh.0 {
                for i in 0..3 {
                    lo[i] = lo[i].min(v[i] as f64);
                    hi[i] = hi[i].max(v[i] as f64);
                }
            }
            let radius = (0..3)
                .map(|i| (hi[i] - lo[i]) * 0.5)
                .fold(0., f64::max)
                .max(1e-9);
            let unit = layer.size[0].min(layer.size[1]) * 0.32;
            let source_scale = crate::primitives::source_scale(item.unwrap());
            let base_vertex = |v: &[f32; 3]| {
                let mut p = [0.; 3];
                for i in 0..3 {
                    p[i] =
                        ((v[i] as f64 - (lo[i] + hi[i]) * 0.5) / radius * source_scale[i] * unit
                            - object.anchor[i])
                            * object.scale[i];
                }
                for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                    let (s, co) = object.rotation[axis].to_radians().sin_cos();
                    let x = p[a] * co - p[b] * s;
                    p[b] = p[a] * s + p[b] * co;
                    p[a] = x;
                }
                if layer.spatial_coordinates {
                    return [
                        object.position[0] + object.anchor[0] + p[0],
                        object.position[1] - object.anchor[1] - p[1],
                        object.position[2] + object.anchor[2] + p[2],
                    ];
                }
                let local = [
                    layer.size[0] * 0.5 + p[0] + object.anchor[0] + object.position[0] * unit,
                    layer.size[1] * 0.5 - p[1] - object.anchor[1] - object.position[1] * unit,
                ];
                let world = evaluate::world(local, position, &transform);
                [
                    world[0],
                    world[1],
                    (p[2] + object.position[2] * unit)
                        * (transform.scale[0] * transform.scale[1]).sqrt(),
                ]
            };
            let map_vertex = |v: &[f32; 3]| modified(base_vertex(v));
            let mut vertices: Vec<_> = mesh.0.iter().map(map_vertex).collect();
            let mut faces = mesh.1.clone();
            // Height is a geometry input, not a color multiplier. Apply the
            // authored displacement before normal preparation so lighting and
            // shadows see the displaced surface. Refine each source triangle
            // in UV space first, then sample the height at the refined
            // corners. The bounded refinement avoids changing the source mesh
            // while giving low-resolution geometry useful displacement detail.
            if let (Some(surface), Some(height_texture)) = (
                crate::lighting::surface(doc, &layer.id),
                data_texture.as_ref(),
            ) {
                if surface.maps.height.is_some() && surface.maps.displacement != 0. {
                    let amount = surface.maps.displacement * unit * object.scale[2];
                    // GPU displacement is intentionally limited to the shared
                    // mapping, flat-normal, no-shadow case. The CPU path keeps
                    // exact smooth normals and shadow casters until those
                    // inputs have their own GPU contracts.
                    gpu_displacement = accelerated
                        && !lights.iter().any(|light| light.source.shadows)
                        && !surface.smooth
                        && base_texture
                            .as_ref()
                            .is_none_or(|texture| texture.mapping == height_texture.mapping)
                        && normal_texture
                            .as_ref()
                            .is_none_or(|texture| texture.mapping == height_texture.mapping);
                    if gpu_displacement {
                        gpu_displacement_amount = amount;
                    }
                    let levels = if height_texture.width.max(height_texture.height) >= 256
                        && mesh.1.len() <= 4096
                    {
                        2
                    } else {
                        1
                    };
                    let mut triangles = Vec::with_capacity(mesh.1.len());
                    for (face_index, face) in mesh.1.iter().enumerate() {
                        let Some(uvs) = height_texture.uvs.get(face_index).copied().flatten()
                        else {
                            continue;
                        };
                        triangles.push((
                            [
                                map_vertex(&mesh.0[face[0]]),
                                map_vertex(&mesh.0[face[1]]),
                                map_vertex(&mesh.0[face[2]]),
                            ],
                            uvs,
                        ));
                    }
                    for _ in 0..levels {
                        let mut next = Vec::with_capacity(triangles.len() * 4);
                        for (points, uvs) in triangles {
                            let midpoint = |a: [f64; 3], b: [f64; 3]| {
                                std::array::from_fn(|i| (a[i] + b[i]) * 0.5)
                            };
                            let uv_midpoint = |a: [f64; 2], b: [f64; 2]| {
                                std::array::from_fn(|i| (a[i] + b[i]) * 0.5)
                            };
                            let points_mid = [
                                midpoint(points[0], points[1]),
                                midpoint(points[1], points[2]),
                                midpoint(points[2], points[0]),
                            ];
                            let uvs_mid = [
                                uv_midpoint(uvs[0], uvs[1]),
                                uv_midpoint(uvs[1], uvs[2]),
                                uv_midpoint(uvs[2], uvs[0]),
                            ];
                            next.extend([
                                (
                                    [points[0], points_mid[0], points_mid[2]],
                                    [uvs[0], uvs_mid[0], uvs_mid[2]],
                                ),
                                (
                                    [points_mid[0], points[1], points_mid[1]],
                                    [uvs_mid[0], uvs[1], uvs_mid[1]],
                                ),
                                (
                                    [points_mid[2], points_mid[1], points[2]],
                                    [uvs_mid[2], uvs_mid[1], uvs[2]],
                                ),
                                (
                                    [points_mid[0], points_mid[1], points_mid[2]],
                                    [uvs_mid[0], uvs_mid[1], uvs_mid[2]],
                                ),
                            ]);
                        }
                        triangles = next;
                    }
                    let compact_height_samples = if needs_gpu_displacement_query {
                        let maps = gpu_data_texture.as_ref().ok_or_else(|| {
                            crate::error(
                                "MISSING_TEXTURE",
                                &layer.id,
                                "displacement map did not produce a resident texture",
                            )
                        })?;
                        let query_uvs = triangles
                            .iter()
                            .flat_map(|(_, corners)| corners.iter().copied())
                            .collect::<Vec<_>>();
                        if query_uvs.is_empty() {
                            None
                        } else {
                            Some(crate::gpu_material_maps::sample_height_vertices(
                                &maps.texture,
                                &maps.mapping,
                                &query_uvs,
                                cancelled,
                            )?)
                        }
                    } else {
                        None
                    };
                    // The resident height query returns only the compact
                    // per-vertex samples. Materialize displacement from those
                    // GPU samples before projection so subsequent packet
                    // coefficients are built from the final geometry. This
                    // keeps pixel rasterization resident while avoiding a
                    // second, approximate per-pixel height interpolation.
                    if compact_height_samples.is_some() {
                        gpu_displacement = false;
                    }
                    vertices.clear();
                    faces.clear();
                    let mut uvs = Vec::with_capacity(triangles.len());
                    #[cfg(test)]
                    let mut sampled_heights = Vec::with_capacity(triangles.len() * 3);
                    for (triangle_index, (points, corners)) in triangles.into_iter().enumerate() {
                        let start = vertices.len();
                        for (corner_index, (point, uv)) in
                            points.into_iter().zip(corners).enumerate()
                        {
                            let h = if gpu_displacement {
                                0.5
                            } else if let Some(samples) = &compact_height_samples {
                                samples[triangle_index * 3 + corner_index] as f64
                            } else {
                                height_texture.sample(uv)[3] as f64
                            };
                            #[cfg(test)]
                            sampled_heights.push(h as f32);
                            let mut displaced = point;
                            displaced[2] += (h - 0.5) * amount;
                            vertices.push(displaced);
                        }
                        faces.push([start, start + 1, start + 2]);
                        uvs.push(Some(corners));
                    }
                    #[cfg(test)]
                    {
                        refined_height_samples = Some(std::sync::Arc::new(
                            sampled_heights
                                .chunks_exact(3)
                                .map(|values| [values[0], values[1], values[2]])
                                .collect(),
                        ));
                    }
                    refined_uvs = Some(std::sync::Arc::new(uvs));
                }
            }
            // Refined triangles are intentionally emitted per face so UV seams
            // remain independent. Rebuild smooth normals by joining only
            // coincident displaced positions; this keeps seams sharp while
            // avoiding the visibly faceted result of a flat normal per tile.
            if refined_uvs.is_some()
                && crate::lighting::surface(doc, &layer.id).is_some_and(|s| s.enabled && s.smooth)
            {
                let key = |p: &[f64; 3]| {
                    [
                        (p[0] * 1_000_000.).round() as i64,
                        (p[1] * 1_000_000.).round() as i64,
                        (p[2] * 1_000_000.).round() as i64,
                    ]
                };
                let mut sums = std::collections::HashMap::<[i64; 3], [f64; 3]>::new();
                for face in &faces {
                    let p = face.map(|i| vertices[i]);
                    let a: [f64; 3] = std::array::from_fn(|i| p[1][i] - p[0][i]);
                    let b: [f64; 3] = std::array::from_fn(|i| p[2][i] - p[0][i]);
                    let n = [
                        a[1] * b[2] - a[2] * b[1],
                        a[2] * b[0] - a[0] * b[2],
                        a[0] * b[1] - a[1] * b[0],
                    ];
                    for point in p {
                        let entry = sums.entry(key(&point)).or_insert([0.; 3]);
                        for i in 0..3 {
                            entry[i] += n[i];
                        }
                    }
                }
                let normal = |mut n: [f64; 3]| {
                    let length = n.iter().map(|v| v * v).sum::<f64>().sqrt();
                    if length > 1e-12 {
                        n.iter_mut().for_each(|v| *v /= length);
                    } else {
                        n = [0., 0., 1.];
                    }
                    n
                };
                smooth_normals = Some(
                    faces
                        .iter()
                        .map(|face| {
                            face.map(|i| {
                                normal(*sums.get(&key(&vertices[i])).unwrap_or(&[0., 0., 1.]))
                            })
                        })
                        .collect(),
                );
            }
            if refined_uvs.is_none()
                && crate::lighting::surface(doc, &layer.id).is_some_and(|s| s.enabled && s.smooth)
            {
                if let Some(primitive) = &item.unwrap().primitive {
                    let origin = map_vertex(&[0.; 3]);
                    let basis = std::array::from_fn(|i| {
                        let mut unit = [0.; 3];
                        unit[i] = 1.;
                        let point = map_vertex(&unit);
                        std::array::from_fn(|j| point[j] - origin[j])
                    });
                    smooth_normals =
                        Some(crate::primitives::shading_normals(primitive, &mesh, basis));
                }
            }
            if refined_uvs.is_none()
                && crate::lighting::surface(doc, &layer.id)
                    .is_some_and(|s| s.enabled && s.imported_normals)
            {
                let source = crate::media::mesh_normals(std::path::Path::new(
                    item.unwrap().path.as_deref().ok_or_else(|| {
                        crate::error("MISSING_MEDIA", &layer.id, "Mesh path missing")
                    })?,
                ))?;
                let origin = map_vertex(&[0.; 3]);
                let basis = std::array::from_fn(|i| {
                    let mut unit = [0.; 3];
                    unit[i] = 1.;
                    let point = map_vertex(&unit);
                    std::array::from_fn(|j| point[j] - origin[j])
                });
                smooth_normals = Some(
                    mesh.1
                        .iter()
                        .zip(source.iter())
                        .map(|(face, n)| {
                            if let Some(n) = n {
                                return n.map(|n| crate::lighting::transform_normal(n, basis));
                            }
                            let p = face.map(|i| vertices[i]);
                            let a: [f64; 3] = std::array::from_fn(|i| p[1][i] - p[0][i]);
                            let b: [f64; 3] = std::array::from_fn(|i| p[2][i] - p[0][i]);
                            [[
                                a[1] * b[2] - a[2] * b[1],
                                a[2] * b[0] - a[0] * b[2],
                                a[0] * b[1] - a[1] * b[0],
                            ]; 3]
                        })
                        .collect(),
                );
            }
            (vertices, faces)
        } else {
            let (size, _) = evaluate::material(doc, layer);
            let width = size[0].ceil().clamp(1., 4096.) as u32;
            let height = size[1].ceil().clamp(1., 4096.) as u32;
            if !resident_output
                && !lit_plane
                && width as usize * height as usize > crate::document::MAX_PIXELS
            {
                return Err(crate::error(
                    "LIMIT_EXCEEDED",
                    &layer.id,
                    "3D plane texture exceeds pixel limit",
                ));
            }
            if !shadow_collection
                && !lit_plane
                && !resident_unlit_plane_source
                && !unlit_solid
                && !resident_lit_prepared_source_plane
            {
                let mut isolated = doc.clone();
                isolated.composition_mut().width = width;
                isolated.composition_mut().height = height;
                // Keep the authored order valid while isolating this local
                // source canvas. Siblings are hidden rather than leaving an
                // invalid singleton layer_order in a document that still
                // contains them. The consumer graph is bypassed, but source
                // composition graphs remain available to nested rendering.
                for candidate in &mut isolated.composition_mut().layers {
                    if candidate.id != layer.id {
                        candidate.visible = false;
                    }
                }
                let consumer_composition_id = isolated.composition().id.clone();
                if let Some(graphs) = isolated
                    .extensions
                    .get_mut(crate::node_graph::EXT)
                    .and_then(|value| value.as_object_mut())
                {
                    graphs.remove(&consumer_composition_id);
                }
                if let Some(links) = isolated
                    .extensions
                    .get_mut(crate::parenting3d::EXT)
                    .and_then(|value| value.as_object_mut())
                {
                    links.retain(|id, value| {
                        id != &layer.id
                            && value.get("parent").and_then(serde_json::Value::as_str)
                                != Some(layer.id.as_str())
                    });
                }
                let local = isolated
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|l| l.id == layer.id)
                    .unwrap();
                local.scene_3d = false;
                local.object_transform = None;
                local.position = [0., 0.];
                local.transform = Default::default();
                local.matte = None;
                local.blend = "normal".into();
                local.tracks.retain(|t| t.property == "opacity");
                texture = Some(render::at_time_inner(&isolated, time, nesting + 1)?);
            }
            let world = crate::parenting::world(doc, layer, time)?;
            let vertices = vec![[0., 0.], [size[0], 0.], size, [0., size[1]]]
                .into_iter()
                .map(|point| {
                    let mut p = [
                        (point[0] - transform.anchor[0] - object.anchor[0]) * object.scale[0],
                        (point[1] - transform.anchor[1] - object.anchor[1]) * object.scale[1],
                        -object.anchor[2] * object.scale[2],
                    ];
                    for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                        let (s, co) = object.rotation[axis].to_radians().sin_cos();
                        let x = p[a] * co - p[b] * s;
                        p[b] = p[a] * s + p[b] * co;
                        p[a] = x;
                    }
                    if layer.spatial_coordinates {
                        return [
                            p[0] + object.anchor[0] + object.position[0],
                            p[1] + object.anchor[1] + object.position[1],
                            p[2] + object.anchor[2] + object.position[2],
                        ];
                    }
                    let xy = crate::parenting::point(
                        world,
                        [
                            p[0] + transform.anchor[0] + object.anchor[0] + object.position[0],
                            p[1] + transform.anchor[1] - object.anchor[1] + object.position[1],
                        ],
                    );
                    [xy[0], xy[1], p[2] + object.position[2]]
                })
                .map(modified)
                .collect();
            (vertices, vec![[0, 1, 2], [0, 2, 3]])
        };
        if let Some(casters) = collect.as_deref_mut() {
            // Only unmasked, untextured geometry participates in this bounded
            // shadow transport path. Transmissive materials attenuate light;
            // opaque materials retain the established hard-shadow behavior.
            let shadow_surface = plane_surface
                .clone()
                .or_else(|| crate::lighting::surface(doc, &layer.id))
                .filter(|s| s.enabled);
            let can_cast = (is_mesh
                || extrusion.is_some()
                || (solid_plane && evaluate::material(doc, layer).1[3] >= 1.))
                && opacity >= 1.
                && !has_base_texture
                && layer.masks.is_empty()
                && layer.effects.iter().all(|e| !e.enabled);
            let transmissive = shadow_surface
                .as_ref()
                .filter(|s| {
                    s.transmission > 0.
                        && doc
                            .required_features
                            .iter()
                            .any(|feature| feature == "transparent-shadows.v1")
                })
                .is_some();
            if can_cast && transmissive {
                if let Some(casters) = collect_transparent.as_deref_mut() {
                    if casters.len() + faces.len() > 4096 {
                        return Err(crate::error(
                            "LIMIT_EXCEEDED",
                            "shadows",
                            "Shadow transport supports at most 4096 triangles in a 3D group",
                        ));
                    }
                    let transmission = shadow_surface.as_ref().unwrap().transmission;
                    let color = if doc
                        .required_features
                        .iter()
                        .any(|feature| feature == "colored-transparent-shadows.v1")
                    {
                        shadow_surface.as_ref().map_or([1.; 3], |surface| {
                            surface.color.map(|value| value.clamp(0., 1.))
                        })
                    } else {
                        [1.; 3]
                    };
                    if transmission < 1. {
                        casters.extend(faces.iter().map(|face| {
                            crate::scene_lights::TransparentOccluder {
                                triangle: face.map(|i| vertices[i]),
                                transmission,
                                color,
                            }
                        }));
                    }
                }
            } else if can_cast {
                if casters.len() + faces.len() > 4096 {
                    return Err(crate::error(
                        "LIMIT_EXCEEDED",
                        "shadows",
                        "Hard shadows support at most 4096 opaque triangles in a 3D group",
                    ));
                }
                casters.extend(faces.iter().map(|face| face.map(|i| vertices[i])));
            }
            continue;
        }
        // The CPU image/video plane branch samples its isolated source frame
        // directly and skips authored Surface/PBR shading. Keep that legacy
        // appearance in the resident packet even when a Surface is attached.
        let source_only_plane = !is_mesh
            && (item.is_some_and(|item| matches!(item.kind.as_str(), "image" | "video"))
                || ((matches!(item.map(|item| item.kind.as_str()), Some("vector" | "text"))
                    && layer.extrusion.is_none())
                    && !prepared_lit_surface)
                || nested_composition_source
                || (resident_prepared_source_plane
                    && (layer.shape.is_some() || layer.kind == "shape")
                    && !prepared_lit_surface)
                || (layer.kind == "solid"
                    && item.is_none_or(|item| item.kind == "solid")
                    && (!layer.masks.is_empty()
                        || layer.effects.iter().any(|effect| effect.enabled))
                    && !prepared_lit_surface));
        let authored = if source_only_plane {
            None
        } else {
            plane_surface
                .or_else(|| crate::lighting::surface(doc, &layer.id))
                .filter(|s| s.enabled)
        };
        let mut scene_light = crate::lighting::at_time(doc, time)?;
        if c.layers.iter().any(|l| l.light.is_some()) {
            scene_light.intensity = 0.;
            scene_light.fill = None;
        }
        let world_vertices = vertices;
        let vertices: Vec<_> = world_vertices.iter().copied().map(camera_point).collect();
        for (face_index, face) in faces.iter().enumerate() {
            let uv_corners = |texture: &crate::mesh_texture::Texture| {
                refined_uvs
                    .as_ref()
                    .and_then(|uvs| uvs.get(face_index).copied().flatten())
                    .or_else(|| texture.uvs.get(face_index).copied().flatten())
            };
            let authored =
                if let (Some(geometry), Some((surfaces, _))) = (&extrusion, &text_surfaces) {
                    Some(surfaces[geometry.regions[face_index].index()].clone())
                } else {
                    authored.clone()
                };
            let world = face.map(|i| vertices[i]);
            if world
                .iter()
                .any(|v| focal - v[2] < 1. + gpu_displacement_amount.abs())
            {
                continue;
            }
            let screen = world.map(|p| {
                let z = 1. / (focal - p[2]);
                [
                    source_width * 0.5 + (p[0] - source_width * 0.5) * focal * z,
                    source_height * 0.5 + (p[1] - source_height * 0.5) * focal * z,
                    z,
                ]
            });
            let screen = screen.map(|p| {
                [
                    (p[0] + projection_offset[0] - projection[0]) * projection[2],
                    (p[1] + projection_offset[1] - projection[1]) * projection[2],
                    p[2],
                ]
            });
            // CPU and GPU consume identical projected vertex precision. Otherwise
            // an f64 CPU vertex and its f32 packet can straddle an AA sample.
            let screen = screen.map(|p| p.map(|v| f64::from(v as f32)));
            let edge = |a: [f64; 3], b: [f64; 3], p: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            if area.abs() < 1e-9 {
                continue;
            }
            let mut minx = screen
                .iter()
                .map(|p| p[0])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .clamp(0., width as f64) as usize;
            let mut maxx = screen
                .iter()
                .map(|p| p[0])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .clamp(0., width as f64) as usize;
            let mut miny = screen
                .iter()
                .map(|p| p[1])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .clamp(0., height as f64) as usize;
            let mut maxy = screen
                .iter()
                .map(|p| p[1])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .clamp(0., height as f64) as usize;
            if gpu_displacement {
                // Height changes camera-space Z, which can move projected
                // edges outside the undisplaced CPU bounds. The bounded
                // full-view bin keeps those GPU samples from being clipped.
                minx = 0;
                miny = 0;
                maxx = width;
                maxy = height;
            }
            let u = [
                world[1][0] - world[0][0],
                world[1][1] - world[0][1],
                world[1][2] - world[0][2],
            ];
            let v = [
                world[2][0] - world[0][0],
                world[2][1] - world[0][1],
                world[2][2] - world[0][2],
            ];
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let len = n.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
            let light =
                (0.25 + 0.75 * ((n[0] * 0.3 - n[1] * 0.5 + n[2] * 0.8) / len).abs()).min(1.);
            let mut color = if resident_unlit_plane_source {
                [1.; 4]
            } else if unlit_solid {
                let material = evaluate::material(doc, layer).1;
                [material[0], material[1], material[2], 1.]
            } else {
                [0.4 * light, 0.28 * light, 0.8 * light, 1.]
            };
            let mut lighting_basis = None;
            if let Some(surface) = &authored {
                let points = face.map(|i| world_vertices[i]);
                let a: [f64; 3] = std::array::from_fn(|i| points[1][i] - points[0][i]);
                let b: [f64; 3] = std::array::from_fn(|i| points[2][i] - points[0][i]);
                let normal = [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ];
                let camera_position = view.as_ref().map_or(
                    [source_width * 0.5, source_height * 0.5, default_focal],
                    |v| v.position,
                );
                let to_camera = std::array::from_fn(|i| {
                    camera_position[i] - (points[0][i] + points[1][i] + points[2][i]) / 3.
                });
                let normals = smooth_normals
                    .as_ref()
                    .map_or([normal; 3], |n| n[face_index]);
                lighting_basis = Some((points, normals, camera_position));
                let rgb = crate::lighting::shade(surface, &scene_light, normal, to_camera);
                color = [rgb[0], rgb[1], rgb[2], 1.];
            }
            evaluate::effects_precision(&mut color, &layer.effects, crate::precision::hdr(doc));
            let alpha = opacity as f32;
            let rgba = [
                color[0] as f32 * alpha,
                color[1] as f32 * alpha,
                color[2] as f32 * alpha,
                alpha,
            ];
            #[cfg(test)]
            MAIN_TRIANGLE_TRACE.with(|slot| {
                if let Some(trace) = slot.borrow_mut().as_mut() {
                    let points = face.map(|index| world_vertices[index]);
                    let edge_a: [f64; 3] = std::array::from_fn(|i| points[1][i] - points[0][i]);
                    let edge_b: [f64; 3] = std::array::from_fn(|i| points[2][i] - points[0][i]);
                    let face_normal = [
                        edge_a[1] * edge_b[2] - edge_a[2] * edge_b[1],
                        edge_a[2] * edge_b[0] - edge_a[0] * edge_b[2],
                        edge_a[0] * edge_b[1] - edge_a[1] * edge_b[0],
                    ];
                    let normals = smooth_normals
                        .as_ref()
                        .map_or([face_normal; 3], |values| values[face_index]);
                    let material = authored.as_ref().map_or([0.; 8], |surface| {
                        [
                            surface.color[0] as f32,
                            surface.color[1] as f32,
                            surface.color[2] as f32,
                            surface.roughness as f32,
                            surface.metallic as f32,
                            surface.specular as f32,
                            surface.emission as f32,
                            surface.transmission as f32,
                        ]
                    });
                    trace.push(MainTriangleTrace {
                        layer_id: layer.id.clone(),
                        world: points,
                        camera: world,
                        screen,
                        normals,
                        rgba,
                        material,
                        height_uvs: data_texture.as_ref().and_then(uv_corners),
                        height_samples: refined_height_samples
                            .as_ref()
                            .and_then(|samples| samples.get(face_index).copied()),
                    });
                }
            });
            let tangent_basis = normal_texture.as_ref().and_then(|texture| {
                let uv = uv_corners(texture)?;
                let uv = uv.map(|v| {
                    std::array::from_fn(|i| {
                        v[i] * texture.mapping.scale[i] + texture.mapping.offset[i]
                    })
                });
                crate::normal_map::basis(face.map(|i| world_vertices[i]), uv)
            });
            if accelerated {
                if triangles.len() == 65536 {
                    if resident_output {
                        return Err(crate::error(
                            "GPU_UNSUPPORTED",
                            "scene3d",
                            "scene exceeds the resident triangle limit",
                        ));
                    }
                    return composite_impl(
                        doc, layers, time, pixels, nesting, false, None, None, false, None,
                        cancelled,
                    );
                }
                let mut packet = [[0f32; 4]; 72];
                // Preserve the legacy white emission tint when no authored
                // material is present. A zeroed reserved record would make
                // old projects render differently on the GPU.
                packet[69] = [1., 1., 1., 0.];
                if resident_unlit_plane_source {
                    // The source frame is premultiplied linear RGBA in the
                    // atlas. Apply its texel and alpha exactly once in the
                    // unlit path; packet[12].a carries layer/parent opacity.
                    packet[70][0] = 1.;
                }
                for i in 0..3 {
                    for j in 0..3 {
                        packet[i][j] = screen[i][j] as f32;
                    }
                }
                for (i, coefficient) in environment.iter().enumerate() {
                    packet[48 + i][..3].copy_from_slice(&coefficient.map(|v| v as f32));
                }
                if has_reflection {
                    packet[57] = [1., reflection_rotation.to_radians() as f32, 0., 0.];
                }
                packet[23][0] = lights.len() as f32;
                for (i, light) in lights.iter().enumerate() {
                    let j = 24 + 3 * i;
                    packet[j][..3].copy_from_slice(&light.vector.map(|v| v as f32));
                    packet[j][3] = if light.source.kind == crate::scene_lights::Kind::Point {
                        1.
                    } else {
                        0.
                    };
                    packet[j + 1][..3].copy_from_slice(&light.source.color.map(|v| v as f32));
                    packet[j + 1][3] = light.source.intensity as f32;
                    packet[j + 2] = [
                        light.source.distance as f32,
                        if light.source.shadows {
                            light.source.shadow_samples as f32
                        } else {
                            0.
                        },
                        light.source.bias as f32,
                        (if light.source.kind == crate::scene_lights::Kind::Directional {
                            light.source.softness.to_radians().tan()
                        } else {
                            light.source.softness
                        }) as f32,
                    ];
                }
                packet[12] = rgba;
                if catcher {
                    packet[70][1] = 1.;
                    for (index, point) in face.map(|i| world_vertices[i]).into_iter().enumerate() {
                        packet[3 + index][..3].copy_from_slice(&point.map(|v| v as f32));
                    }
                }
                if resident_prepared_source_plane {
                    // Unlike a direct decoded file, the local composition
                    // frame already contains its layer opacity and premultiplied
                    // source color. Avoid applying the outer value twice.
                    packet[12] = [1.; 4];
                }
                packet[18] = texture_info;
                packet[60] = normal_info;
                packet[61][0] = normal_texture
                    .as_ref()
                    .map_or(0., |t| t.levels.len() as f32);
                if let Some([t, b]) = tangent_basis {
                    for i in 0..3 {
                        packet[62][i] = t[i] as f32;
                        packet[63][i] = b[i] as f32;
                    }
                } else {
                    packet[60][3] = 0.;
                }
                packet[58] = data_info;
                packet[59][0] = gpu_data_texture.as_ref().map_or_else(
                    || {
                        data_texture
                            .as_ref()
                            .map_or(0., |texture| texture.levels.len() as f32)
                    },
                    |maps| maps.texture.mip_count().saturating_sub(1) as f32,
                );
                if let Some(texture) = base_texture
                    .as_ref()
                    .or(data_texture.as_ref())
                    .or(normal_texture.as_ref())
                {
                    packet[18][3] = if base_texture.is_some() {
                        texture.mapping.code()
                    } else {
                        0.
                    };
                    packet[20][0] = texture.levels.len() as f32;
                    packet[19] = [
                        texture.mapping.scale[0] as f32,
                        texture.mapping.scale[1] as f32,
                        texture.mapping.offset[0] as f32,
                        texture.mapping.offset[1] as f32,
                    ];
                    let corners = uv_corners(texture).unwrap();
                    for (i, uv) in corners.iter().enumerate() {
                        packet[15 + i][0] = uv[0] as f32;
                        packet[15 + i][1] = uv[1] as f32;
                    }
                }
                // Store high/low affine planes only after all geometry
                // displacement has been materialized and the packet's chosen
                // texture UVs are known. Dynamic legacy displacement packets
                // retain records 64–68 for their camera basis.
                if !gpu_displacement {
                    let plane_uvs = base_texture
                        .as_ref()
                        .or(data_texture.as_ref())
                        .or(normal_texture.as_ref())
                        .and_then(uv_corners)
                        .unwrap_or([[0.; 2]; 3]);
                    if let Some(planes) = perspective_plane_packet(screen, plane_uvs) {
                        for (index, value) in planes.into_iter().enumerate() {
                            packet[64 + index / 4][index % 4] = value;
                        }
                        packet[71][0] = 1.;
                    }
                }
                if let (Some(surface), Some((points, normals, camera_position))) =
                    (&authored, lighting_basis)
                {
                    for i in 0..3 {
                        for j in 0..3 {
                            packet[3 + i][j] = points[i][j] as f32;
                        }
                        packet[6][i] = normals[0][i] as f32;
                        packet[13][i] = normals[1][i] as f32;
                        packet[14][i] = normals[2][i] as f32;
                        packet[7][i] = camera_position[i] as f32;
                        packet[8][i] = surface.color[i] as f32;
                        packet[10][i] = scene_light.color[i] as f32;
                        packet[11][i] = scene_light.direction[i] as f32;
                    }
                    packet[20][1] = if surface.model == crate::lighting::Model::MetallicRoughness {
                        1.
                    } else {
                        0.
                    };
                    packet[20][2] = surface.metallic as f32;
                    packet[20][3] = surface.ior as f32;
                    packet[9] = [
                        surface.roughness as f32,
                        surface.specular as f32,
                        surface.emission as f32,
                        1.,
                    ];
                    packet[69][..3].copy_from_slice(&surface.emission_color.map(|v| v as f32));
                    packet[69][3] = surface.transmission as f32;
                    packet[10][3] = scene_light.intensity as f32;
                    packet[11][3] = scene_light.ambient as f32;
                    if let Some(fill) = &scene_light.fill {
                        packet[21][..3].copy_from_slice(&fill.color.map(|v| v as f32));
                        packet[22][..3].copy_from_slice(&fill.direction.map(|v| v as f32));
                        packet[21][3] = fill.intensity as f32;
                    }
                }
                // Keep material emission available even for geometry that does
                // not enter the full lighting-basis branch (legacy solid planes
                // still use the authored surface in the CPU reference).
                if let Some(surface) = &authored {
                    packet[9][2] = surface.emission as f32;
                    packet[69][..3].copy_from_slice(&surface.emission_color.map(|v| v as f32));
                    packet[69][3] = surface.transmission as f32;
                }
                if gpu_displacement {
                    let camera_position = view.as_ref().map_or(
                        [source_width * 0.5, source_height * 0.5, default_focal],
                        |v| v.position,
                    );
                    let center = camera_point(camera_position);
                    let mut basis = [[0.; 3]; 3];
                    for axis in 0..3 {
                        let mut point = camera_position;
                        point[axis] += 1.;
                        let transformed = camera_point(point);
                        for row in 0..3 {
                            basis[row][axis] = transformed[row] - center[row];
                        }
                    }
                    for row in 0..3 {
                        packet[64 + row][..3].copy_from_slice(&basis[row].map(|v| v as f32));
                    }
                    packet[67] = [
                        source_width as f32,
                        source_height as f32,
                        focal as f32,
                        projection[2] as f32,
                    ];
                    packet[68] = [
                        (projection[0] - projection_offset[0]) as f32,
                        (projection[1] - projection_offset[1]) as f32,
                        gpu_displacement_amount as f32,
                        1.,
                    ];
                }
                triangles.push(crate::gpu_scene::Triangle {
                    packet,
                    bounds: [minx, miny, maxx, maxy],
                });
                continue;
            }
            for y in miny..maxy {
                for x in minx..maxx {
                    for (sample, offset) in offsets.iter().enumerate() {
                        let p = [x as f64 + offset[0], y as f64 + offset[1]];
                        let a = edge(screen[1], screen[2], p) / area;
                        let b = edge(screen[2], screen[0], p) / area;
                        let cc = 1. - a - b;
                        // Include shared triangle edges despite barycentric roundoff.
                        if a >= -1e-7 && b >= -1e-7 && cc >= -1e-7 {
                            let z = a * screen[0][2] + b * screen[1][2] + cc * screen[2][2];
                            if catcher {
                                let i = (y * width + x) * samples + sample;
                                if z > catcher_samples[i].0 {
                                    let point: [f64; 3] = std::array::from_fn(|axis| {
                                        (a * world_vertices[face[0]][axis] * screen[0][2]
                                            + b * world_vertices[face[1]][axis] * screen[1][2]
                                            + cc * world_vertices[face[2]][axis] * screen[2][2])
                                            / z
                                    });
                                    let obscured = lights
                                        .iter()
                                        .filter(|light| {
                                            light.source.shadows && light.source.intensity > 0.
                                        })
                                        .map(|light| {
                                            1. - crate::scene_lights::visibility_with_transparent(
                                                light,
                                                point,
                                                &occluders,
                                                &transparent_occluders,
                                            )
                                        })
                                        .fold(0., f64::max);
                                    catcher_samples[i] = (z, obscured as f32 * alpha);
                                }
                                continue;
                            }
                            let prepared_source_texel = texture.as_ref().map(|image| {
                                let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
                                let coords = face.map(|index| uv[index]);
                                let u = (a * coords[0][0] * screen[0][2]
                                    + b * coords[1][0] * screen[1][2]
                                    + cc * coords[2][0] * screen[2][2])
                                    / z;
                                let v = (a * coords[0][1] * screen[0][2]
                                    + b * coords[1][1] * screen[1][2]
                                    + cc * coords[2][1] * screen[2][2])
                                    / z;
                                crate::effects::pixel(
                                    &image.pixels,
                                    image.width as usize,
                                    image.height as usize,
                                    u * image.width as f64 - 0.5,
                                    v * image.height as f64 - 0.5,
                                )
                            });
                            let rgba = if let Some(texel) =
                                prepared_source_texel.filter(|_| !prepared_lit_surface)
                            {
                                texel
                            } else if let (
                                Some(surface),
                                Some((points, normals, camera_position)),
                            ) = (&authored, lighting_basis)
                            {
                                let to_camera = std::array::from_fn(|i| {
                                    camera_position[i]
                                        - (a * points[0][i] * screen[0][2]
                                            + b * points[1][i] * screen[1][2]
                                            + cc * points[2][i] * screen[2][2])
                                            / z
                                });
                                let normal = std::array::from_fn(|i| {
                                    (a * normals[0][i] * screen[0][2]
                                        + b * normals[1][i] * screen[1][2]
                                        + cc * normals[2][i] * screen[2][2])
                                        / z
                                });
                                let normal = normal_texture.as_ref().map_or(normal, |texture| {
                                    let uv = uv_corners(texture).unwrap();
                                    let value = texture.sample_lod(
                                        std::array::from_fn(|i| {
                                            (a * uv[0][i] * screen[0][2]
                                                + b * uv[1][i] * screen[1][2]
                                                + cc * uv[2][i] * screen[2][2])
                                                / z
                                        }),
                                        texture.lod(screen, uv, [a, b, cc]),
                                    );
                                    crate::normal_map::apply(
                                        normal,
                                        tangent_basis,
                                        [value[0], value[1], value[2]],
                                        1.,
                                        false,
                                    )
                                });
                                let texel = prepared_source_texel.unwrap_or_else(|| {
                                    base_texture.as_ref().map_or([1.; 4], |texture| {
                                        let uv = uv_corners(texture).unwrap();
                                        let lod = texture.lod(screen, uv, [a, b, cc]);
                                        texture.sample_lod(
                                            std::array::from_fn(|i| {
                                                (a * uv[0][i] * screen[0][2]
                                                    + b * uv[1][i] * screen[1][2]
                                                    + cc * uv[2][i] * screen[2][2])
                                                    / z
                                            }),
                                            lod,
                                        )
                                    })
                                });
                                let maps = data_texture.as_ref().map(|texture| {
                                    let uv = uv_corners(texture).unwrap();
                                    texture.sample_lod(
                                        std::array::from_fn(|i| {
                                            (a * uv[0][i] * screen[0][2]
                                                + b * uv[1][i] * screen[1][2]
                                                + cc * uv[2][i] * screen[2][2])
                                                / z
                                        }),
                                        texture.lod(screen, uv, [a, b, cc]),
                                    )
                                });
                                let mapped = maps.map(|v| crate::lighting::Surface {
                                    roughness: v[0] as f64,
                                    metallic: v[1] as f64,
                                    model: surface.model,
                                    ior: surface.ior,
                                    color: surface.color,
                                    specular: surface.specular,
                                    emission: surface.emission,
                                    transmission: surface.transmission,
                                    emission_color: surface.emission_color,
                                    ..Default::default()
                                });
                                let surface = mapped.as_ref().unwrap_or(surface);
                                let occlusion = maps.map_or(1., |v| v[2] as f64);
                                let sample_light = crate::lighting::Light {
                                    ambient: scene_light.ambient * occlusion,
                                    intensity: scene_light.intensity,
                                    color: scene_light.color,
                                    direction: scene_light.direction,
                                    fill: scene_light.fill.clone(),
                                    environment: None,
                                    controller: None,
                                };
                                let color =
                                    std::array::from_fn(|i| surface.color[i] * texel[i] as f64);
                                let alpha = alpha * texel[3];
                                let mut rgb = crate::lighting::shade_color(
                                    surface,
                                    &sample_light,
                                    normal,
                                    to_camera,
                                    color,
                                );
                                let point =
                                    std::array::from_fn(|i| camera_position[i] - to_camera[i]);
                                let direct = crate::scene_lights::contribution_with_transparent(
                                    surface,
                                    point,
                                    normal,
                                    to_camera,
                                    color,
                                    &lights,
                                    &occluders,
                                    &transparent_occluders,
                                );
                                let diffuse =
                                    crate::environment::evaluate(&environment, normal, to_camera)
                                        .map(|v| v * occlusion);
                                let reflected = reflection.as_ref().map_or([0.; 3], |map| {
                                    map.evaluate(normal, to_camera, surface.roughness)
                                });
                                let indirect = crate::pbr::indirect(
                                    surface, color, normal, to_camera, diffuse, reflected,
                                );
                                for i in 0..3 {
                                    rgb[i] += direct[i]
                                        + if surface.model
                                            == crate::lighting::Model::MetallicRoughness
                                        {
                                            indirect[i]
                                        } else {
                                            color[i] * diffuse[i] + surface.specular * reflected[i]
                                        };
                                }
                                // New material edits use a deterministic
                                // background-aware refraction sample. Legacy
                                // projects without the feature retain their
                                // environment-only transmission behavior.
                                if surface.transmission > 0. {
                                    let screen = doc
                                        .required_features
                                        .iter()
                                        .any(|feature| feature == "screen-refraction.v1")
                                        .then(|| {
                                            screen_refraction(
                                                &background,
                                                width,
                                                height,
                                                x as f64 + offset[0],
                                                y as f64 + offset[1],
                                                normal,
                                                surface.ior,
                                            )
                                        })
                                        .flatten();
                                    #[cfg(test)]
                                    if CPU_TRANSMISSION_TRACE_TARGET.with(std::cell::Cell::get)
                                        == Some((x, y))
                                    {
                                        if let Some((sample_position, sampled_background)) =
                                            screen_refraction_sample_trace(
                                                &background,
                                                width,
                                                height,
                                                x as f64 + offset[0],
                                                y as f64 + offset[1],
                                                normal,
                                                surface.ior,
                                            )
                                        {
                                            CPU_TRANSMISSION_TRACE.with(|trace| {
                                                if let Some(trace) = trace.borrow_mut().as_mut() {
                                                    trace.push(CpuTransmissionSampleTrace {
                                                        layer_id: layer.id.clone(),
                                                        sample,
                                                        face_index,
                                                        depth: z,
                                                        screen_point: [
                                                            x as f64 + offset[0],
                                                            y as f64 + offset[1],
                                                        ],
                                                        normal,
                                                        ior: surface.ior,
                                                        sample_position,
                                                        sampled_background,
                                                        transmitted_rgb: screen,
                                                    });
                                                }
                                            });
                                        }
                                    }
                                    let has_screen = screen.is_some();
                                    let transmitted: [f64; 3] = screen.unwrap_or_else(|| {
                                        std::array::from_fn(|i| {
                                            color[i] * diffuse[i] + reflected[i] * 0.25
                                        })
                                    });
                                    let weight = if has_screen
                                        || environment.iter().flatten().any(|v| v.abs() > 1e-9)
                                        || has_reflection
                                    {
                                        surface.transmission
                                    } else {
                                        0.
                                    };
                                    for i in 0..3 {
                                        rgb[i] = rgb[i] * (1. - weight) + transmitted[i] * weight;
                                    }
                                }
                                let mut color = [rgb[0], rgb[1], rgb[2], 1.];
                                evaluate::effects_precision(
                                    &mut color,
                                    &layer.effects,
                                    crate::precision::hdr(doc),
                                );
                                [
                                    color[0] as f32 * alpha,
                                    color[1] as f32 * alpha,
                                    color[2] as f32 * alpha,
                                    alpha,
                                ]
                            } else {
                                rgba
                            };
                            let i = (y * width + x) * samples + sample;
                            if z > depth[i]
                                && rgba[3] > 0.
                                && (texture.is_some()
                                    || render::coverage(
                                        layer,
                                        evaluate::local(p, position, &transform),
                                    ))
                            {
                                depth[i] = z;
                                front[i] = rgba;
                            }
                        }
                    }
                }
            }
        }
    }
    if collect.is_some() {
        return Ok(None);
    }
    if accelerated {
        let cpu_background = if gpu_background.is_none()
            && layers.iter().any(|layer| {
                crate::lighting::surface(doc, &layer.id)
                    .is_some_and(|surface| surface.transmission > 0.)
            }) {
            background.as_slice()
        } else {
            &[]
        };
        if resident_output {
            return crate::gpu_scene::raster_frame(
                c.width,
                c.height,
                c.scene_samples,
                &triangles,
                atlas_len,
                &cpu_atlas_copies,
                &occluders,
                &transparent_occluders,
                cpu_background,
                time,
                crate::precision::depth(doc) as u8,
                crate::precision::hdr(doc),
                &atlas_copies,
                gpu_background,
                doc.required_features
                    .iter()
                    .any(|feature| feature == "screen-refraction.v1"),
            )
            .map(Some);
        } else {
            match crate::gpu_scene::raster(
                c.width,
                c.height,
                c.scene_samples,
                &triangles,
                &atlas,
                &occluders,
                &transparent_occluders,
                cpu_background,
            ) {
                Ok(result) => front = result,
                Err(error) => {
                    crate::gpu_scene::record_error(&error);
                    return composite_impl(
                        doc, layers, time, pixels, nesting, false, None, None, false, None,
                        cancelled,
                    );
                }
            }
        }
    }
    for ((pixel, depth), (receiver_depth, alpha)) in
        front.iter_mut().zip(depth).zip(catcher_samples)
    {
        if receiver_depth > depth && alpha > 0. {
            for channel in pixel.iter_mut() {
                *channel *= 1. - alpha;
            }
            pixel[3] += alpha;
        }
    }
    let resolve_samples = if accelerated { 1 } else { samples };
    for (dst, group) in pixels.iter_mut().zip(front.chunks_exact(resolve_samples)) {
        let mut src = [0f32; 4];
        for sample in group {
            for i in 0..4 {
                src[i] += sample[i] / resolve_samples as f32;
            }
        }
        for i in 0..4 {
            dst[i] = src[i] + dst[i] * (1. - src[3]);
        }
    }
    Ok(None)
}

pub fn toggle(doc: &Document, ids: &[String], enabled: bool) -> Result<Document> {
    let mut next = doc.clone();
    for layer in &mut next.composition_mut().layers {
        if !ids.contains(&layer.id) || layer.camera.is_some() {
            continue;
        }
        if enabled && !layer.spatial_coordinates {
            let mut object = layer.object_transform.clone().unwrap_or_default();
            object.position[0] += layer.position[0];
            object.position[1] += layer.position[1];
            object.rotation[2] += layer.transform.rotation;
            object.scale[0] *= layer.transform.scale[0];
            object.scale[1] *= layer.transform.scale[1];
            crate::channels::split(layer, "position");
            crate::channels::split(layer, "scale");
            for (source, target) in [
                ("positionX", "objectPositionX"),
                ("positionY", "objectPositionY"),
                ("scaleX", "objectScaleX"),
                ("scaleY", "objectScaleY"),
                ("rotation", "objectRotationZ"),
            ] {
                if !layer.tracks.iter().any(|t| t.property == target) {
                    if let Some(track) = layer.tracks.iter().find(|t| t.property == source) {
                        let mut track = track.clone();
                        track.property = target.into();
                        layer.tracks.push(track);
                    }
                }
            }
            layer.object_transform = Some(object);
            layer.spatial_coordinates = true;
            layer.spatial_anchor = layer.transform.anchor;
        }
        layer.scene_3d = enabled;
        // Retain the 3D values/animation when disabled so toggling back is lossless.
    }
    if next
        .composition()
        .layers
        .iter()
        .any(|l| l.scene_3d && !l.modifiers.is_empty())
    {
        crate::editor::feature(&mut next, "layer-modifiers-3d.v1");
        if enabled {
            next.composition_mut().scene_samples = 4;
            crate::editor::feature(&mut next, "scene-antialias.v1");
        }
    }
    crate::editor::feature(&mut next, "spatial-coordinates.v1");
    crate::editor::feature(&mut next, "separate-dimensions.v1");
    crate::editor::feature(&mut next, "animated-3d.v1");
    crate::editor::feature(&mut next, "scene-3d.v1");
    crate::editor::feature(&mut next, "object-transform-3d.v1");
    next.validate()?;
    Ok(next)
}
pub fn add_camera(doc: &Document) -> Result<(Document, String)> {
    if let Some(camera) = doc.composition().layers.iter().find(|l| l.camera.is_some()) {
        return Ok((doc.clone(), camera.id.clone()));
    }
    create_camera(doc)
}
/// Create an additional camera without reusing or overwriting existing animation.
pub fn create_camera(doc: &Document) -> Result<(Document, String)> {
    let mut next = doc.clone();
    let id = crate::editor::unique_layer_id(&next);
    let c = next.composition_mut();
    let focal = c.width.max(c.height) as f64 * 1.5;
    c.layers.push(Layer {
        solo: false,
        scale_unlinked: false,
        modifiers: vec![],
        light: None,
        extrusion: None,
        expressions: Default::default(),
        render_time: None,
        spatial_coordinates: false,
        spatial_anchor: [0.; 2],
        motion_blur: false,
        camera: Some(crate::document::Camera {
            zoom: focal,
            projection_offset: [0.; 2],
        }),
        matte: None,
        shape: None,
        path_style: None,
        masks: vec![],
        scene_3d: true,
        timing: None,
        object_transform: Some(crate::document::ObjectTransform {
            position: [c.width as f64 * 0.5, c.height as f64 * 0.5, focal],
            rotation: [0.; 3],
            scale: [1.; 3],
            ..Default::default()
        }),
        source: None,
        transform: Default::default(),
        effects: vec![],
        id: id.clone(),
        kind: "camera".into(),
        name: format!(
            "Camera {}",
            c.layers.iter().filter(|l| l.camera.is_some()).count() + 1
        ),
        size: [1., 1.],
        color_linear: [0.; 4],
        position: [0.; 2],
        opacity: 1.,
        visible: true,
        blend: "normal".into(),
        tracks: vec![],
    });
    c.layer_order.push(id.clone());
    if c.layers.iter().filter(|l| l.camera.is_some()).count() > 1 {
        crate::editor::feature(&mut next, "multiple-cameras.v1");
    }
    for feature in ["camera-layers.v1", "scene-3d.v1", "object-transform-3d.v1"] {
        crate::editor::feature(&mut next, feature);
    }
    next.validate()?;
    Ok((next, id))
}

pub type SelectionGeometry = (Vec<[f64; 3]>, Vec<[usize; 2]>, [f64; 3]);

/// World-space selection cage and pivot; independent of viewport projection.
pub fn selection_geometry(doc: &Document, layer: &Layer, time: Time) -> Result<SelectionGeometry> {
    let (points, edges, pivot) = base_selection_geometry(doc, layer, time)?;
    if !layer.scene_3d || layer.modifiers.is_empty() {
        return Ok((points, edges, pivot));
    }
    let mut all = Vec::new();
    let mut lines = Vec::new();
    for (matrix, _) in crate::modifiers::instances3(layer, time, pivot)? {
        let offset = all.len();
        all.extend(points.iter().map(|p| crate::modifiers::point3(matrix, *p)));
        lines.extend(edges.iter().map(|e| [e[0] + offset, e[1] + offset]));
    }
    Ok((all, lines, pivot))
}
pub(crate) fn base_selection_geometry(
    doc: &Document,
    layer: &Layer,
    time: Time,
) -> Result<SelectionGeometry> {
    let object = evaluate::object_transform(layer, time)?.unwrap_or_default();
    if layer.light.is_some() {
        let mut points = Vec::new();
        for axis in 0..3 {
            for sign in [-1., 1.] {
                let mut p = object.position;
                p[axis] += sign * 18.;
                points.push(p);
            }
        }
        return Ok((points, vec![[0, 1], [2, 3], [4, 5]], object.position));
    }
    if layer.camera.is_some() || layer.kind == "null" {
        return Ok((vec![], vec![], object.position));
    }
    let mesh = layer
        .source
        .as_ref()
        .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "mesh"));
    let (position, _) = evaluate::layer_values(layer, time)?;
    let tr = evaluate::transform(layer, time)?;
    let unit = layer.size[0].min(layer.size[1]) * 0.32;
    let source_scale = layer
        .source
        .as_ref()
        .and_then(|id| doc.assets.iter().find(|a| &a.id == id))
        .map_or([1.; 3], crate::primitives::source_scale);
    let base_map = |point: [f64; 3]| {
        let anchor = if layer.spatial_coordinates {
            layer.spatial_anchor
        } else {
            tr.anchor
        };
        let mut p = if mesh {
            point
        } else {
            [point[0] - anchor[0], point[1] - anchor[1], point[2]]
        };
        for (i, p) in p.iter_mut().enumerate() {
            *p =
                (*p - object.anchor[i]) * object.scale[i] * if mesh { source_scale[i] } else { 1. };
        }
        for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
            let (s, c) = object.rotation[axis].to_radians().sin_cos();
            let x = p[a] * c - p[b] * s;
            p[b] = p[a] * s + p[b] * c;
            p[a] = x;
        }
        if layer.spatial_coordinates {
            return [
                object.position[0] + object.anchor[0] + p[0],
                object.position[1] + object.anchor[1] + if mesh { -p[1] } else { p[1] },
                object.position[2] + object.anchor[2] + p[2],
            ];
        }
        let local = if mesh {
            [
                layer.size[0] * 0.5 + p[0] + object.anchor[0] + object.position[0] * unit,
                layer.size[1] * 0.5 - p[1] - object.anchor[1] - object.position[1] * unit,
            ]
        } else {
            [
                p[0] + anchor[0] + object.anchor[0] + object.position[0],
                p[1] + anchor[1] - object.anchor[1] + object.position[1],
            ]
        };
        let xy = evaluate::world(local, position, &tr);
        [
            xy[0],
            xy[1],
            if mesh {
                (p[2] + object.anchor[2] + object.position[2] * unit)
                    * (tr.scale[0] * tr.scale[1]).sqrt()
            } else {
                p[2] + object.anchor[2] + object.position[2]
            },
        ]
    };
    let matrix = crate::modifiers::render_matrix(doc, layer);
    let map = |p| crate::modifiers::point3(matrix, base_map(p));
    if mesh || layer.extrusion.is_some() {
        let points = if let Some(extrusion) = &layer.extrusion {
            let (size, _) = evaluate::material(doc, layer);
            vec![
                [0., 0., 0.],
                [size[0], 0., 0.],
                [size[0], size[1], 0.],
                [0., size[1], 0.],
                [0., 0., -extrusion.depth],
                [size[0], 0., -extrusion.depth],
                [size[0], size[1], -extrusion.depth],
                [0., size[1], -extrusion.depth],
            ]
        } else {
            vec![
                [-unit, -unit, -unit],
                [unit, -unit, -unit],
                [unit, unit, -unit],
                [-unit, unit, -unit],
                [-unit, -unit, unit],
                [unit, -unit, unit],
                [unit, unit, unit],
                [-unit, unit, unit],
            ]
        };
        Ok((
            points.into_iter().map(map).collect(),
            vec![
                [0, 1],
                [1, 2],
                [2, 3],
                [3, 0],
                [4, 5],
                [5, 6],
                [6, 7],
                [7, 4],
                [0, 4],
                [1, 5],
                [2, 6],
                [3, 7],
            ],
            map(if mesh {
                [0.; 3]
            } else {
                [layer.spatial_anchor[0], layer.spatial_anchor[1], 0.]
            }),
        ))
    } else {
        let (size, _) = evaluate::material(doc, layer);
        let anchor = if layer.spatial_coordinates {
            layer.spatial_anchor
        } else {
            tr.anchor
        };
        Ok((
            vec![
                [0., 0., 0.],
                [size[0], 0., 0.],
                [size[0], size[1], 0.],
                [0., size[1], 0.],
            ]
            .into_iter()
            .map(map)
            .collect(),
            vec![[0, 1], [1, 2], [2, 3], [3, 0]],
            map([anchor[0], anchor[1], 0.]),
        ))
    }
}

pub fn project_point(doc: &Document, mut p: [f64; 3], time: Time) -> Result<Option<[f64; 2]>> {
    let c = doc.composition();
    let default = c.width.max(c.height) as f64 * 1.5;
    let camera = c
        .layers
        .iter()
        .find(|l| l.camera.is_some() && evaluate::layer_active(l, time));
    let object = camera
        .map(|l| evaluate::object_transform(l, time))
        .transpose()?
        .flatten();
    let position = object.as_ref().map_or(
        [c.width as f64 * 0.5, c.height as f64 * 0.5, default],
        |o| o.position,
    );
    let focal = camera
        .and_then(|l| l.camera.as_ref())
        .map_or(default, |c| c.zoom);
    let projection_offset = camera
        .and_then(|l| l.camera.as_ref())
        .map_or([0.; 2], |camera| camera.projection_offset);
    for i in 0..3 {
        p[i] -= position[i];
    }
    if let Some(object) = object {
        for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate().rev() {
            let (s, c) = (-object.rotation[axis]).to_radians().sin_cos();
            let x = p[a] * c - p[b] * s;
            p[b] = p[a] * s + p[b] * c;
            p[a] = x;
        }
    }
    if p[2] > -1. {
        return Ok(None);
    }
    Ok(Some([
        c.width as f64 * 0.5 + projection_offset[0] + p[0] * focal / -p[2],
        c.height as f64 * 0.5 + projection_offset[1] + p[1] * focal / -p[2],
    ]))
}

/// Activate by the established visibility convention. Trims/animation remain intact.
pub fn activate_camera(doc: &Document, id: Option<&str>) -> Result<Document> {
    if id.is_some_and(|id| {
        !doc.composition()
            .layers
            .iter()
            .any(|l| l.id == id && l.camera.is_some())
    }) {
        return Err(crate::error(
            "MISSING_CAMERA",
            "layer",
            "Camera must belong to the active composition",
        ));
    }
    let mut next = doc.clone();
    for layer in &mut next.composition_mut().layers {
        if layer.camera.is_some() || layer.kind == "null" {
            layer.visible = id == Some(layer.id.as_str());
        }
    }
    next.validate()?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::{
        cpu_scene_reference_override_active, force_cpu_scene_reference, perspective_plane_packet,
        screen_refraction,
    };

    #[test]
    fn forced_cpu_scene_reference_scope_nests_and_restores() {
        assert!(!cpu_scene_reference_override_active());
        {
            let _outer = force_cpu_scene_reference();
            assert!(cpu_scene_reference_override_active());
            {
                let _inner = force_cpu_scene_reference();
                assert!(cpu_scene_reference_override_active());
            }
            assert!(cpu_scene_reference_override_active());
        }
        assert!(!cpu_scene_reference_override_active());
        let panic_result = std::panic::catch_unwind(|| {
            let _scope = force_cpu_scene_reference();
            panic!("verify CPU reference scope restores during unwinding");
        });
        assert!(panic_result.is_err());
        assert!(!cpu_scene_reference_override_active());
    }

    fn eval_packed_plane(packet: &[f32; 20], plane: usize, x: f64, y: f64) -> f64 {
        let start = 2 + plane * 6;
        let dx = x - f64::from(packet[0]);
        let dy = y - f64::from(packet[1]);
        f64::from(packet[start])
            + f64::from(packet[start + 1])
            + (f64::from(packet[start + 2]) + f64::from(packet[start + 3])) * dx
            + (f64::from(packet[start + 4]) + f64::from(packet[start + 5])) * dy
    }

    #[test]
    fn perspective_planes_pack_large_coordinates_and_refuse_degenerate_triangles() {
        let screen = [
            [8191.25, 17.5, 0.00125],
            [8192.0, 18.0, 0.0025],
            [8191.5, 19.0, 0.00375],
        ];
        let uvs = [[0.125, 0.25], [0.875, 0.125], [0.5, 0.9375]];
        let packed = perspective_plane_packet(screen, uvs).unwrap();
        for (i, point) in screen.iter().enumerate() {
            let expected = [point[2], uvs[i][0] * point[2], uvs[i][1] * point[2]];
            for (plane, value) in expected.into_iter().enumerate() {
                assert!(
                    (eval_packed_plane(&packed, plane, point[0], point[1]) - value).abs() < 1e-9
                );
            }
        }

        let near_degenerate = [[0.0, 0.0, 1.0], [1.0, 0.0, 1.5], [1.0, 2e-9, 2.0]];
        assert!(perspective_plane_packet(near_degenerate, [[0.; 2]; 3]).is_some());
        let degenerate = [[0.0, 0.0, 1.0], [1.0, 0.0, 1.5], [1.0, 1e-10, 2.0]];
        assert!(perspective_plane_packet(degenerate, [[0.; 2]; 3]).is_none());
    }

    #[test]
    #[ignore = "requires native GPU; checks displaced shadow geometry uses compact resident height queries"]
    fn native_displaced_smooth_shadow_caster_uses_compact_gpu_height_queries() {
        use crate::{document::Time, editor, lighting, primitives, render, scene3d};
        use std::time::{SystemTime, UNIX_EPOCH};

        let mut doc = editor::blank();
        doc.composition_mut().width = 64;
        doc.composition_mut().height = 48;
        let (mut doc, layer_id) = primitives::add(&doc, "cube").unwrap();
        doc.composition_mut()
            .layers
            .retain(|layer| layer.id == layer_id);
        doc.composition_mut().layer_order = vec![layer_id.clone()];
        {
            let layer = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            layer.size = [34.0, 34.0];
            let transform = layer.object_transform.as_mut().unwrap();
            transform.position = [32.0, 24.0, 0.0];
            transform.rotation = [18.0, -24.0, 7.0];
        }
        let mesh_source_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let path = std::env::temp_dir().join(format!(
            "aetherflow-displaced-shadow-{}-{}.png",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        image::GrayImage::from_fn(16, 16, |x, y| {
            image::Luma([((x * 19 + y * 11 + (x * y) % 31) % 256) as u8])
        })
        .save(&path)
        .unwrap();
        let mut height_asset = doc
            .assets
            .iter()
            .find(|asset| asset.id == mesh_source_id)
            .unwrap()
            .clone();
        height_asset.id = "resident-displacement-height".into();
        height_asset.name = "Resident displacement height".into();
        height_asset.kind = "image".into();
        height_asset.primitive = None;
        height_asset.size = [16.0, 16.0];
        height_asset.path = Some(path.to_string_lossy().into_owned());
        doc.assets.push(height_asset);
        editor::feature(&mut doc, "media-sources.v1");

        let mut surface = lighting::surface(&doc, &layer_id).unwrap();
        surface.model = lighting::Model::MetallicRoughness;
        surface.enabled = true;
        surface.smooth = true;
        surface.color = [0.8, 0.35, 0.16];
        surface.maps.height = Some("resident-displacement-height".into());
        surface.maps.displacement = 18.0;
        lighting::set(&mut doc, &layer_id, surface, lighting::Light::default()).unwrap();
        let (mut doc, light_id) =
            crate::scene_lights::create(&doc, crate::scene_lights::Kind::Directional).unwrap();
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == light_id)
            .unwrap()
            .light
            .as_mut()
            .unwrap()
            .shadows = true;
        doc.validate().unwrap();

        let time = Time::new(0, 1).unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut cpu_occluders = Vec::new();
        let mut cpu_transparent = Vec::new();
        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        scene3d::composite_impl(
            &doc,
            &[layer],
            time,
            &mut [],
            0,
            false,
            Some(&mut cpu_occluders),
            Some(&mut cpu_transparent),
            false,
            None,
            &|| false,
        )
        .unwrap();
        assert!(
            !cpu_occluders.is_empty(),
            "CPU reference must collect displaced casters"
        );
        assert!(
            crate::mesh_texture::cpu_texture_pixel_work() > 0,
            "CPU reference fixture must actually sample its height pixels"
        );

        let mut gpu_occluders = Vec::new();
        let mut gpu_transparent = Vec::new();
        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        scene3d::composite_impl(
            &doc,
            &[layer],
            time,
            &mut [],
            0,
            false,
            Some(&mut gpu_occluders),
            Some(&mut gpu_transparent),
            true,
            None,
            &|| false,
        )
        .unwrap();
        assert_eq!(gpu_occluders.len(), cpu_occluders.len());
        assert!(
            gpu_occluders
                .iter()
                .zip(&cpu_occluders)
                .flat_map(|(gpu, cpu)| gpu.iter().flatten().zip(cpu.iter().flatten()))
                .all(|(gpu, cpu)| (gpu - cpu).abs() <= 2.0e-5),
            "compact resident samples must preserve the CPU displaced caster geometry"
        );
        let media_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(media_work.thumbnail_pixels, 0);
        assert_eq!(media_work.channel_conversion_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        let sampled_vertex_count = crate::gpu_material_maps::take_height_query_sample_count();
        assert!(sampled_vertex_count > 0);
        assert!(sampled_vertex_count <= 65_536 * 3);

        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("displaced smooth shadow scene remains resident");
        let actual = actual.readback_image().unwrap();
        let main_height_query_count = crate::gpu_material_maps::take_height_query_sample_count();
        assert!(main_height_query_count > 0);
        assert!(main_height_query_count <= 65_536 * 3);
        let media_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(media_work.thumbnail_pixels, 0);
        assert_eq!(media_work.channel_conversion_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        let layers = doc
            .composition()
            .layers
            .iter()
            .filter(|layer| layer.scene_3d && layer.light.is_none() && layer.camera.is_none())
            .collect::<Vec<_>>();
        // Compare the scene rasterizer before the outer composition and
        // precision boundary. This separates scene geometry/lighting from
        // layer assembly and output precision behavior.
        scene3d::begin_main_triangle_trace();
        let raw_gpu_scene = scene3d::render_gpu_frame(&doc, &layers, time, 0)
            .expect("resident scene stage remains available")
            .readback_image()
            .unwrap();
        let gpu_geometry = scene3d::take_main_triangle_trace();
        let mut raw_cpu_scene = render::Image {
            role: Default::default(),
            width: 64,
            height: 48,
            time,
            pixels: vec![[0.0; 4]; 64 * 48],
        };
        scene3d::begin_main_triangle_trace();
        scene3d::composite_cpu(&doc, &layers, time, &mut raw_cpu_scene.pixels, 0).unwrap();
        let cpu_geometry = scene3d::take_main_triangle_trace();
        assert_eq!(gpu_geometry.len(), cpu_geometry.len());
        let mut geometry_delta = [0.0f64; 7];
        let mut max_screen_triangle = (0usize, 0.0f64);
        let mut max_height_delta = (0usize, 0usize, 0.0f32);
        for (triangle_index, (gpu, cpu)) in gpu_geometry.iter().zip(&cpu_geometry).enumerate() {
            assert_eq!(gpu.layer_id, cpu.layer_id);
            for index in 0..3 {
                for axis in 0..3 {
                    geometry_delta[0] = geometry_delta[0]
                        .max((gpu.world[index][axis] - cpu.world[index][axis]).abs());
                    geometry_delta[1] = geometry_delta[1]
                        .max((gpu.camera[index][axis] - cpu.camera[index][axis]).abs());
                    geometry_delta[2] = geometry_delta[2]
                        .max((gpu.screen[index][axis] - cpu.screen[index][axis]).abs());
                    let screen_delta = (gpu.screen[index][axis] - cpu.screen[index][axis]).abs();
                    if screen_delta > max_screen_triangle.1 {
                        max_screen_triangle = (triangle_index, screen_delta);
                    }
                    geometry_delta[3] = geometry_delta[3]
                        .max((gpu.normals[index][axis] - cpu.normals[index][axis]).abs());
                }
                if let (Some(gpu_samples), Some(cpu_samples)) =
                    (gpu.height_samples, cpu.height_samples)
                {
                    let delta = (gpu_samples[index] - cpu_samples[index]).abs();
                    if delta > max_height_delta.2 {
                        max_height_delta = (triangle_index, index, delta);
                    }
                }
            }
            for channel in 0..4 {
                geometry_delta[4] =
                    geometry_delta[4].max((gpu.rgba[channel] - cpu.rgba[channel]).abs() as f64);
            }
            for channel in 0..8 {
                geometry_delta[5] = geometry_delta[5]
                    .max((gpu.material[channel] - cpu.material[channel]).abs() as f64);
            }
            if let (Some(gpu_uvs), Some(cpu_uvs)) = (gpu.height_uvs, cpu.height_uvs) {
                for vertex in 0..3 {
                    for axis in 0..2 {
                        geometry_delta[6] = geometry_delta[6]
                            .max((gpu_uvs[vertex][axis] - cpu_uvs[vertex][axis]).abs());
                    }
                }
            }
        }
        eprintln!(
            "displaced main geometry triangle_count={} max_deltas world/camera/screen/normals/rgba/material/height_uv={geometry_delta:?}",
            gpu_geometry.len()
        );
        let (screen_triangle, screen_delta) = max_screen_triangle;
        eprintln!(
            "displaced geometry worst_screen triangle={screen_triangle} delta={screen_delta} gpu_uv={:?} cpu_uv={:?} gpu_height={:?} cpu_height={:?} gpu_world={:?} cpu_world={:?}",
            gpu_geometry[screen_triangle].height_uvs,
            cpu_geometry[screen_triangle].height_uvs,
            gpu_geometry[screen_triangle].height_samples,
            cpu_geometry[screen_triangle].height_samples,
            gpu_geometry[screen_triangle].world,
            cpu_geometry[screen_triangle].world,
        );
        eprintln!(
            "displaced geometry max_height_delta triangle={} vertex={} delta={} gpu={:?} cpu={:?}",
            max_height_delta.0,
            max_height_delta.1,
            max_height_delta.2,
            gpu_geometry[max_height_delta.0].height_samples,
            cpu_geometry[max_height_delta.0].height_samples,
        );
        let mut raw_scene_max_delta = 0.0f32;
        let mut raw_scene_location = (0usize, 0usize);
        for (index, (gpu, cpu)) in raw_gpu_scene
            .pixels
            .iter()
            .zip(&raw_cpu_scene.pixels)
            .enumerate()
        {
            for channel in 0..4 {
                let delta = (gpu[channel] - cpu[channel]).abs();
                if delta > raw_scene_max_delta {
                    raw_scene_max_delta = delta;
                    raw_scene_location = (index, channel);
                }
            }
        }
        eprintln!(
            "raw displaced scene GPU/CPU max_delta={raw_scene_max_delta} at {:?}, gpu={:?}, cpu={:?}",
            raw_scene_location,
            raw_gpu_scene.pixels[raw_scene_location.0],
            raw_cpu_scene.pixels[raw_scene_location.0],
        );
        let (probe_index, probe_channel) = raw_scene_location;
        let probe_x = probe_index % 64;
        let probe_y = probe_index / 64;
        if probe_y < 48 {
            eprintln!(
                "raw displaced scene neighborhood channel={probe_channel} around ({probe_x},{probe_y})"
            );
            for y in probe_y.saturating_sub(2)..=(probe_y + 2).min(47) {
                let row = (probe_x.saturating_sub(2)..=(probe_x + 2).min(63))
                    .map(|x| {
                        let index = y * 64 + x;
                        format!(
                            "{x}:G{:.4}/C{:.4}",
                            raw_gpu_scene.pixels[index][probe_channel],
                            raw_cpu_scene.pixels[index][probe_channel]
                        )
                    })
                    .collect::<Vec<_>>();
                eprintln!("y={y} {}", row.join(" "));
            }
            crate::gpu_scene::set_scene_trace_pixel(probe_x as u32, probe_y as u32);
            let _ = scene3d::render_gpu_frame(&doc, &layers, time, 0)
                .expect("test-only GPU sample capture dispatches")
                .readback_image()
                .unwrap();
            let trace = crate::gpu_scene::take_scene_trace().expect("GPU sample trace returned");
            assert!(
                trace[97] > 0,
                "trace must capture at least one committed winner"
            );
            // The selector compares legacy_z; trace[7] remains the plane z used for interpolation.
            assert_eq!(
                trace[139], trace[96],
                "captured record's legacy depth must be the final selector winner"
            );
            let f = |index: usize| f32::from_bits(trace[index]) as f64;
            let cpu_triangle = &cpu_geometry[trace[2] as usize];
            let data_texture = crate::mesh_texture::load_maps(
                &doc,
                doc.composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == cpu_triangle.layer_id)
                    .unwrap(),
                time,
            )
            .unwrap()
            .unwrap();
            let uv_corners = cpu_triangle.height_uvs.unwrap();
            let screen = cpu_triangle.screen;
            let sample_point = [probe_x as f64 + 0.5, probe_y as f64 + 0.5];
            let edge = |a: [f64; 3], b: [f64; 3], p: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            let a = edge(screen[1], screen[2], sample_point) / area;
            let b = edge(screen[2], screen[0], sample_point) / area;
            let c = 1.0 - a - b;
            let bary = [a, b, c];
            let cpu_area = area;
            let cpu_edge_numerators = [
                edge(screen[1], screen[2], sample_point),
                edge(screen[2], screen[0], sample_point),
            ];
            let cpu_z_terms = [a * screen[0][2], b * screen[1][2], c * screen[2][2]];
            let reciprocal_depth = (0..3).map(|i| bary[i] * screen[i][2]).sum::<f64>();
            let cpu_uv_terms: [[f64; 3]; 2] = std::array::from_fn(|axis| {
                std::array::from_fn(|i| bary[i] * uv_corners[i][axis] * screen[i][2])
            });
            let cpu_map_uv = std::array::from_fn(|axis| {
                (0..3)
                    .map(|i| bary[i] * uv_corners[i][axis] * screen[i][2])
                    .sum::<f64>()
                    / reciprocal_depth
            });
            let cpu_map_lod = data_texture.lod(screen, uv_corners, bary);
            let cpu_map_sample = data_texture.sample_lod(cpu_map_uv, cpu_map_lod);
            let gpu_world = [f(8), f(9), f(10)];
            let gpu_view = [f(11), f(12), f(13)];
            let gpu_normal = [f(14), f(15), f(16)];
            let gpu_color = [f(24), f(25), f(26)];
            let mut surface = crate::lighting::surface(&doc, &layer_id).unwrap();
            surface.color = gpu_color;
            surface.roughness = f(21);
            surface.metallic = f(35);
            let scene_light = crate::lighting::at_time(&doc, time).unwrap();
            let main_light = crate::lighting::shade_color(
                &surface,
                &scene_light,
                gpu_normal,
                gpu_view,
                gpu_color,
            );
            let resolved = crate::scene_lights::resolved(&doc, time).unwrap();
            let cpu_scene_direct = crate::scene_lights::contribution_with_transparent(
                &surface,
                gpu_world,
                gpu_normal,
                gpu_view,
                gpu_color,
                &resolved,
                &cpu_occluders,
                &cpu_transparent,
            );
            let barycentric = [f(4), f(5), f(6)];
            let direction = [f(17), f(18), f(19)];
            let base_rgb = [f(27), f(28), f(29)];
            let final_rgba = [f(30), f(31), f(32), f(33)];
            let scene_direction = [f(39), f(40), f(41)];
            let scene_transport = [f(43), f(44), f(45)];
            let scene_response = [f(46), f(47), f(48)];
            let maps_info = [f(52), f(53), f(54), f(55)];
            let maps_uv = [f(56), f(57)];
            let maps_sample = [f(58), f(59), f(60), f(61)];
            let gpu_map_lod = f(62);
            let irradiance = [f(63), f(64), f(65)];
            let rgb_before_environment = [f(66), f(67), f(68)];
            let sh_coefficients = (0..9)
                .map(|index| [f(69 + index * 3), f(70 + index * 3), f(71 + index * 3)])
                .collect::<Vec<_>>();
            let gpu_screen = [
                [f(98), f(99), f(100)],
                [f(101), f(102), f(103)],
                [f(104), f(105), f(106)],
            ];
            let gpu_bary = [f(112), f(113), f(114)];
            let gpu_z_terms = [f(115), f(116), f(117)];
            let gpu_uv_terms = [[f(124), f(125), f(126)], [f(127), f(128), f(129)]];
            let plane_depth = [f(131), f(132)];
            let plane_u = [f(133), f(134)];
            let plane_v = [f(135), f(136)];
            let plane_uv = [f(137), f(138)];
            eprintln!(
                "SCENE_PLANE_TRACE enabled={} depth_pair={plane_depth:?} u_pair={plane_u:?} v_pair={plane_v:?} plane_uv={plane_uv:?} legacy_z={} plane_z={} legacy_uv=[{},{}] cpu_uv={cpu_map_uv:?}",
                f(130),
                f(139),
                f(140),
                f(141),
                f(142)
            );
            eprintln!(
                "ACTUAL_GPU_SAMPLE triangle={} committed_winners={} sample={} barycentric={barycentric:?} reciprocal_depth={} world={gpu_world:?} normal={gpu_normal:?} view={gpu_view:?} direction={direction:?} ambient_after_map={} diffuse={} roughness={} exponent={} spec={} metallic={} ior={} occlusion={} maps_info={maps_info:?} maps_uv={maps_uv:?} maps_lod={gpu_map_lod} maps_sample={maps_sample:?} cpu_map_uv={cpu_map_uv:?} cpu_map_lod={cpu_map_lod} cpu_map_sample={cpu_map_sample:?} color={gpu_color:?} base_rgb={base_rgb:?} irradiance={irradiance:?} rgb_before_environment={rgb_before_environment:?} sh_coefficients={sh_coefficients:?} final_rgba={final_rgba:?} scene_light_index={} scene_direction={scene_direction:?} scene_diffuse={} scene_transport={scene_transport:?} scene_response={scene_response:?} attenuation={} radiance_intensity={} cpu_main={main_light:?} cpu_scene_direct={cpu_scene_direct:?} output_pixel={:?}",
                trace[2],
                trace[97],
                trace[3],
                f(7),
                f(51),
                f(20),
                f(21),
                f(22),
                f(23),
                f(34),
                f(36),
                f(37),
                trace[38],
                f(42),
                f(49),
                f(50),
                raw_gpu_scene.pixels[probe_index]
            );
            eprintln!(
                "PERSPECTIVE_INTERPOLATION CPU area={cpu_area:?} edges={cpu_edge_numerators:?} bary={bary:?} z_terms={cpu_z_terms:?} z_sum={reciprocal_depth:?} uv_terms={cpu_uv_terms:?} uv={cpu_map_uv:?} | GPU screen={gpu_screen:?} area={} edges=[{},{}] bary={gpu_bary:?} z_terms={gpu_z_terms:?} z_sum={} uv_terms={gpu_uv_terms:?} uv={maps_uv:?}",
                f(107),
                f(110),
                f(111),
                f(7)
            );
        }
        let mut expected = render::Image {
            role: Default::default(),
            width: 64,
            height: 48,
            time,
            pixels: vec![[0.0; 4]; 64 * 48],
        };
        scene3d::composite_cpu(&doc, &layers, time, &mut expected.pixels, 0).unwrap();
        crate::precision::image(&doc, &mut expected);
        assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
        let mut max_delta = 0.0f32;
        let mut max_location = (0usize, 0usize);
        let mut over_tolerance = 0usize;
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                let delta = (actual[channel] - expected[channel]).abs();
                if delta > max_delta {
                    max_delta = delta;
                    max_location = (index, channel);
                }
                over_tolerance += usize::from(delta > 0.012);
            }
        }
        let max_index = max_location.0;
        eprintln!(
            "displaced scene CPU-reference parity max_delta={max_delta} at {:?}, actual={:?}, expected={:?}, first_actual={:?}, first_expected={:?}, over_tolerance={over_tolerance}",
            max_location,
            actual.pixels[max_index],
            expected.pixels[max_index],
            actual.pixels[19],
            expected.pixels[19],
        );
        assert!(
            max_delta <= 0.012,
            "normalized full-scene GPU/CPU parity exceeds 0.012"
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "requires native GPU access; verifies UHD source mips against CPU scene oracle"]
    fn native_uhd_mipped_source_texture_fits_bounded_atlas_and_matches_cpu_scene() {
        use crate::document::Time;
        use crate::session::{Command, Session};
        use crate::{editor, lighting, mesh_texture, primitives, render, scene3d};
        use std::time::{SystemTime, UNIX_EPOCH};

        let source_width = 3840u32;
        let source_height = 2160u32;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "aetherflow-uhd-scene-{}-{nonce}.png",
            std::process::id()
        ));
        let image = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_fn(
            source_width,
            source_height,
            |x, y| {
                let value = if ((x / 32) + (y / 32)) % 2 == 0 {
                    [240, 48, 24, 255]
                } else {
                    [16, 96, 224, 255]
                };
                image::Rgba(value)
            },
        );
        image.save(&path).unwrap();

        let mut base = editor::blank();
        base.composition_mut().width = 64;
        base.composition_mut().height = 48;
        let (mut doc, layer_id) = primitives::add(&base, "cube").unwrap();
        doc.composition_mut()
            .layers
            .retain(|layer| layer.id == layer_id);
        doc.composition_mut().layer_order = vec![layer_id.clone()];
        {
            let layer = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            layer.size = [28.0, 28.0];
            let transform = layer.object_transform.as_mut().unwrap();
            transform.position = [32.0, 24.0, 0.0];
            transform.rotation = [0.0; 3];
        }
        let source_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let mesh = doc
            .assets
            .iter()
            .find(|asset| asset.id == source_id)
            .unwrap()
            .clone();
        let mut texture_asset = mesh;
        texture_asset.id = "uhd-scene-chart".into();
        texture_asset.name = "UHD scene chart".into();
        texture_asset.kind = "image".into();
        texture_asset.primitive = None;
        texture_asset.size = [source_width as f64, source_height as f64];
        texture_asset.path = Some(
            std::fs::canonicalize(&path)
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
        doc.assets.push(texture_asset);
        editor::feature(&mut doc, "media-sources.v1");
        let mut session = Session::new(doc).unwrap();
        session
            .apply(
                session.revision(),
                &[Command::Material {
                    layer: layer_id.clone(),
                    surface: lighting::Surface {
                        color: [1.; 3],
                        texture: Some("uhd-scene-chart".into()),
                        filter: mesh_texture::Filter::Trilinear,
                        model: lighting::Model::MetallicRoughness,
                        ..Default::default()
                    },
                    light: lighting::Light {
                        ambient: 0.15,
                        intensity: 0.8,
                        ..Default::default()
                    },
                }],
            )
            .unwrap();
        let doc = session.snapshot().document;
        doc.validate().unwrap();

        let time = Time::new(0, 1).unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        mesh_texture::reset_cpu_texture_pixel_work();
        crate::environment::reset_cpu_environment_sample_work();
        let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("UHD image mips should fit the bounded resident scene atlas");
        assert_eq!((actual.width(), actual.height()), (64, 48));
        assert_eq!(mesh_texture::cpu_texture_pixel_work(), 0);
        assert_eq!(crate::environment::cpu_environment_sample_work(), 0);
        let counters = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(counters.thumbnail_pixels, 0);
        assert_eq!(counters.channel_conversion_pixels, 0);
        let mut expected_mip_texels = 0usize;
        let (mut mip_width, mut mip_height) = (source_width, source_height);
        loop {
            expected_mip_texels += mip_width as usize * mip_height as usize;
            if mip_width == 1 && mip_height == 1 {
                break;
            }
            mip_width = (mip_width / 2).max(1);
            mip_height = (mip_height / 2).max(1);
        }
        let transfers = crate::gpu_scene::last_scene_atlas_transfer_bytes();
        assert!(
            transfers.1 >= expected_mip_texels * 16,
            "resident atlas copied {} GPU bytes, expected at least {} for {} mip texels",
            transfers.1,
            expected_mip_texels * 16,
            expected_mip_texels
        );
        assert!(
            transfers.0 <= 16,
            "only the neutral material map uses CPU atlas bytes"
        );

        let actual_image = actual.readback_image().unwrap();
        let layers: Vec<_> = doc
            .composition()
            .layers
            .iter()
            .filter(|layer| layer.scene_3d)
            .collect();
        let mut expected = vec![[0.; 4]; 64 * 48];
        scene3d::composite_cpu(&doc, &layers, time, &mut expected, 0).unwrap();
        assert!(actual_image.pixels.iter().any(|pixel| pixel[3] > 0.0));
        for (index, (actual, expected)) in actual_image.pixels.iter().zip(&expected).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.006,
                    "pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "requires native GPU; checks resident unlit image-plane atlas sampling"]
    fn native_unlit_image_plane_uses_resident_source_and_applies_alpha_once() {
        let _runtime_guard = crate::plugin_api::external_runtime_test_guard();
        let mut doc = crate::editor::blank();
        doc.composition_mut().width = 64;
        doc.composition_mut().height = 48;
        let (mut doc, layer_id) = crate::primitives::add(&doc, "cube").unwrap();
        doc = crate::scene3d::add_camera(&doc).unwrap().0;
        let source_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let path = std::env::temp_dir().join(format!(
            "aetherflow-resident-plane-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let plugin_source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/external-builtin-blur");
        let plugin_root = path.with_extension("plugins");
        let plugin_dir = plugin_root.join("blur");
        let empty_plugin_root = plugin_root.join("empty");
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::create_dir(&empty_plugin_root).unwrap();
        std::fs::copy(
            plugin_source.join(crate::plugin_api::MANIFEST_FILE),
            plugin_dir.join(crate::plugin_api::MANIFEST_FILE),
        )
        .unwrap();
        std::fs::copy(
            plugin_source.join("blur.wgsl"),
            plugin_dir.join("blur.wgsl"),
        )
        .unwrap();
        crate::plugin_api::configure_external_effects(
            &plugin_root,
            std::collections::BTreeSet::from(["com.aetherflow.builtin.blur".into()]),
        )
        .unwrap();
        image::RgbaImage::from_fn(2, 2, |x, y| {
            if (x + y) % 2 == 0 {
                image::Rgba([200, 100, 40, 128])
            } else {
                image::Rgba([20, 240, 180, 128])
            }
        })
        .save(&path)
        .unwrap();
        let item = doc
            .assets
            .iter_mut()
            .find(|item| item.id == source_id)
            .unwrap();
        item.kind = "image".into();
        item.primitive = None;
        item.path = Some(path.to_string_lossy().into_owned());
        item.size = [2., 2.];
        crate::editor::feature(&mut doc, "media-sources.v1");
        crate::editor::feature(&mut doc, "shape-masks.v1");
        crate::editor::feature(&mut doc, "color-effects.v1");
        crate::editor::feature(&mut doc, "image-effects.v1");
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        layer.size = [40., 40.];
        layer.opacity = 0.5;
        layer.masks.push(crate::document::Mask {
            id: None,
            name: None,
            shape: crate::document::Shape {
                kind: "rectangle".into(),
                points: vec![[0., 0.], [40., 40.]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.9,
            feather: 0.,
            expansion: 0.,
        });
        let mut source_blur = crate::effects::default_effect("blur");
        source_blur.amount = 1.;
        layer.effects.push(source_blur);
        let object = layer.object_transform.as_mut().unwrap();
        object.position = [32., 24., 0.];
        object.rotation = [0.; 3];
        object.scale = [1.; 3];
        let mut surface = crate::lighting::surface(&doc, &layer_id).unwrap();
        surface.enabled = false;
        crate::lighting::set(&mut doc, &layer_id, surface, Default::default()).unwrap();
        let (mut doc, parent_id) = crate::primitives::add(&doc, "cube").unwrap();
        let parent = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == parent_id)
            .unwrap();
        parent.kind = "null".into();
        parent.source = None;
        crate::editor::feature(&mut doc, "null-items.v1");
        doc = crate::parenting3d::assign(
            &doc,
            &layer_id,
            Some(&parent_id),
            crate::document::Time::new(0, 1).unwrap(),
        )
        .unwrap();
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == parent_id)
            .unwrap()
            .object_transform
            .as_mut()
            .unwrap()
            .position[0] += 3.0;
        let mut environment_item = doc
            .assets
            .iter()
            .find(|item| item.id == source_id)
            .unwrap()
            .clone();
        environment_item.id = "shadow-test-environment".into();
        doc.assets.push(environment_item);
        crate::editor::feature(&mut doc, "environment-lighting.v1");
        let mut light_settings = crate::lighting::light(&doc);
        light_settings.environment = Some(crate::environment::Environment {
            source: "shadow-test-environment".into(),
            intensity: 1.,
            rotation: 0.,
            reflections: 0.,
        });
        let plane_surface = crate::lighting::surface(&doc, &layer_id).unwrap();
        crate::lighting::set(&mut doc, &layer_id, plane_surface, light_settings).unwrap();
        let (mut doc, shadow_light_id) =
            crate::scene_lights::create(&doc, crate::scene_lights::Kind::Directional).unwrap();
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == shadow_light_id)
            .unwrap()
            .light
            .as_mut()
            .unwrap()
            .shadows = true;
        doc.validate().unwrap();
        assert!(crate::gpu_scene::eligible(
            &doc,
            &[doc
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .unwrap()]
        ));

        let time = crate::document::Time::new(0, 1).unwrap();
        let plane_layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut collected_opaque = Vec::new();
        let mut collected_transparent = Vec::new();
        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        crate::environment::reset_cpu_environment_sample_work();
        super::composite_impl(
            &doc,
            &[plane_layer],
            time,
            &mut [],
            0,
            false,
            Some(&mut collected_opaque),
            Some(&mut collected_transparent),
            false,
            None,
            &|| false,
        )
        .unwrap();
        let collector_media_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(collector_media_work.thumbnail_pixels, 0);
        assert_eq!(collector_media_work.channel_conversion_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        assert_eq!(crate::environment::cpu_environment_sample_work(), 0);

        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        crate::environment::reset_cpu_environment_sample_work();
        let rendered = crate::render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("simple 3D image plane should use the resident scene path");
        let resident_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(resident_work.thumbnail_pixels, 0);
        assert_eq!(resident_work.channel_conversion_pixels, 0);
        assert_eq!(resident_work.high_depth_transfer_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        assert_eq!(crate::environment::cpu_environment_sample_work(), 0);
        assert!(crate::gpu_scene::last_scene_triangle_count() >= 2);
        assert!(crate::gpu_scene::last_scene_atlas_transfer_bytes().1 > 0);

        let actual = rendered.readback_image().unwrap();
        let mut plane_only = vec![[0.; 4]; 64 * 48];
        let plane_layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        crate::scene3d::composite_cpu(&doc, &[plane_layer], time, &mut plane_only, 0).unwrap();
        let mut no_blur_doc = doc.clone();
        no_blur_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects
            .clear();
        let no_blur_layer = no_blur_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut no_blur_plane = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(&no_blur_doc, &[no_blur_layer], time, &mut no_blur_plane, 0)
            .unwrap();
        let blur_delta = plane_only
            .iter()
            .zip(&no_blur_plane)
            .flat_map(|(with_blur, without_blur)| {
                with_blur
                    .iter()
                    .zip(without_blur)
                    .map(|(with_blur, without_blur)| (with_blur - without_blur).abs())
            })
            .fold(0.0f32, f32::max);
        assert!(
            blur_delta > 0.01,
            "CPU blur fixture is a no-op: {blur_delta}"
        );
        // Build an independent full-frame oracle from the CPU-only 2D
        // background plus the selected CPU-only 3D plane contribution.
        let mut background_doc = doc.clone();
        background_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .visible = false;
        let background = crate::render::at_time(&background_doc, time).unwrap();
        let expected: Vec<[f32; 4]> = plane_only
            .iter()
            .zip(&background.pixels)
            .map(|(plane, background)| {
                let keep = 1. - plane[3];
                [
                    plane[0] + background[0] * keep,
                    plane[1] + background[1] * keep,
                    plane[2] + background[2] * keep,
                    plane[3] + background[3] * keep,
                ]
            })
            .collect();
        let plane_gpu = crate::scene3d::render_gpu_frame_depth(&doc, &[plane_layer], time, 0)
            .expect("selected image plane should render with the same camera and parent context")
            .readback_image()
            .unwrap();
        let mut unprocessed_doc = doc.clone();
        let unprocessed_layer = unprocessed_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        unprocessed_layer.masks.clear();
        unprocessed_layer.effects.clear();
        let unprocessed_layer = unprocessed_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut unprocessed_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(
            &unprocessed_doc,
            &[unprocessed_layer],
            time,
            &mut unprocessed_cpu,
            0,
        )
        .unwrap();
        let unprocessed_peak = unprocessed_cpu
            .iter()
            .map(|pixel| pixel[3])
            .fold(0.0f32, f32::max);
        assert!(
            unprocessed_peak > 0.20 && unprocessed_peak < 0.30,
            "raw source alpha × layer opacity should be near 0.25, got {unprocessed_peak}"
        );
        let unprocessed_gpu =
            crate::scene3d::render_gpu_frame_depth(&unprocessed_doc, &[unprocessed_layer], time, 0)
                .unwrap()
                .readback_image()
                .unwrap();
        for (index, (gpu, cpu)) in unprocessed_gpu
            .pixels
            .iter()
            .zip(&unprocessed_cpu)
            .enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.006,
                    "unprocessed selected plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        let peak = plane_only
            .iter()
            .enumerate()
            .max_by(|(_, left), (_, right)| left[3].total_cmp(&right[3]))
            .unwrap();
        assert!(
            peak.1[3] > 0.01,
            "processed image plane should retain nonzero coverage: {} at pixel {}",
            peak.1[3],
            peak.0
        );
        for (index, (gpu, cpu)) in plane_gpu.pixels.iter().zip(&plane_only).enumerate() {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.006,
                    "selected plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.006,
                    "pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }

        // An enabled Surface record remains ignored for this source plane,
        // matching the established CPU source-texture branch.
        let mut surface_doc = doc.clone();
        let mut attached_surface = crate::lighting::surface(&surface_doc, &layer_id).unwrap();
        attached_surface.enabled = true;
        attached_surface.color = [0.72, 0.41, 0.18];
        attached_surface.roughness = 0.37;
        crate::lighting::set(
            &mut surface_doc,
            &layer_id,
            attached_surface,
            Default::default(),
        )
        .unwrap();
        surface_doc.validate().unwrap();
        let surface_plane = surface_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert!(crate::gpu_scene::eligible(&surface_doc, &[surface_plane]));
        let mut lit_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(&surface_doc, &[surface_plane], time, &mut lit_cpu, 0)
            .unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        let surface_gpu =
            crate::scene3d::render_gpu_frame_depth(&surface_doc, &[surface_plane], time, 0)
                .expect("image plane with attached Surface should use the resident GPU scene")
                .readback_image()
                .unwrap();
        let surface_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(surface_work.thumbnail_pixels, 0);
        assert_eq!(surface_work.channel_conversion_pixels, 0);
        assert_eq!(surface_work.high_depth_transfer_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        let mut surface_coverage = 0usize;
        let mut surface_peak = 0.0f32;
        let mut surface_delta = 0.0f32;
        for (index, (gpu, cpu)) in surface_gpu.pixels.iter().zip(&lit_cpu).enumerate() {
            if cpu[3] > 0.01 {
                surface_coverage += 1;
                surface_peak = surface_peak.max(cpu[3]);
            }
            for channel in 0..4 {
                surface_delta = surface_delta.max((gpu[channel] - cpu[channel]).abs());
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.012,
                    "selected image plane with Surface pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        assert!(
            surface_coverage > 0,
            "image plane fixture must cover pixels"
        );
        assert!(
            (surface_peak - peak.1[3]).abs() < 0.006,
            "attached Surface changed the unlit image-plane alpha: {surface_peak} vs {}",
            peak.1[3]
        );
        assert!(surface_delta < 0.012);

        let video = doc
            .assets
            .iter_mut()
            .find(|item| item.id == source_id)
            .unwrap();
        video.kind = "video".into();
        video.duration = Some(0.5);
        let out_point = doc.composition().duration;
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        layer.timing = Some(crate::document::LayerTiming {
            start: crate::document::Time::new(-1, 1).unwrap(),
            in_point: crate::document::Time::new(0, 1).unwrap(),
            out_point,
        });
        crate::editor::feature(&mut doc, "layer-timing.v1");
        doc.validate().unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        let exhausted = crate::render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("expired video source time should omit the plane");
        let exhausted_actual = exhausted.readback_image().unwrap();
        let mut no_video_doc = doc.clone();
        no_video_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .visible = false;
        let no_video_reference = crate::render::at_time(&no_video_doc, time).unwrap();
        for (index, (actual, expected)) in exhausted_actual
            .pixels
            .iter()
            .zip(&no_video_reference.pixels)
            .enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.006,
                    "expired video pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters().channel_conversion_pixels,
            0
        );

        let assert_full_composition =
            |label: &str,
             source_doc: &crate::document::Document,
             source_time: crate::document::Time| {
                // Build two distinct scene groups over a transparent canvas. The ordinary
                // hidden separator flushes the first 3D group; the renderer then source-overs
                // the second group using its existing group-compositing contract.
                let mut composition_doc = source_doc.clone();
                let source_layer = composition_doc
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == layer_id)
                    .expect("known selected source plane")
                    .clone();
                let source_layer_id = source_layer.id.clone();
                let source_opacity = source_layer.opacity * 0.5;
                let mut overlap = source_layer.clone();
                overlap.id = crate::editor::unique_layer_id(&composition_doc);
                overlap.name = format!("{label} alpha-over witness");
                overlap.opacity = source_opacity;
                overlap.matte = None;
                overlap.object_transform.as_mut().unwrap().position[0] += 4.0;
                let overlap_id = overlap.id.clone();
                {
                    let composition = composition_doc.composition_mut();
                    let source = composition
                        .layers
                        .iter_mut()
                        .find(|layer| layer.id == source_layer_id)
                        .unwrap();
                    source.opacity = source_opacity;
                    // Remove the inherited opaque demo background and any other 2D layers from
                    // this test canvas. Keep camera/light layers and the selected scene plane.
                    for layer in &mut composition.layers {
                        if layer.id != source_layer_id
                            && layer.camera.is_none()
                            && layer.light.is_none()
                        {
                            layer.visible = false;
                        }
                    }
                    composition.layers.push(overlap);
                    composition.layer_order.push(overlap_id.clone());
                }
                // A hidden ordinary layer still ends the preceding 3D group before the ordinary
                // visibility check, so it acts as a deterministic group separator without
                // contributing pixels. Reuse the fixture's ordinary layer fields to keep schema
                // construction valid, with a fresh identity and no content dependencies.
                let mut separator = composition_doc
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| {
                        !layer.scene_3d && layer.camera.is_none() && layer.light.is_none()
                    })
                    .expect("fixture ordinary layer for group separator")
                    .clone();
                separator.id = crate::editor::unique_layer_id(&composition_doc);
                separator.name = format!("{label} hidden 3D-group separator");
                separator.visible = false;
                separator.opacity = 0.0;
                separator.source = None;
                separator.effects.clear();
                separator.matte = None;
                separator.masks.clear();
                separator.tracks.clear();
                separator.shape = None;
                separator.path_style = None;
                separator.scene_3d = false;
                let separator_id = separator.id.clone();
                {
                    let composition = composition_doc.composition_mut();
                    composition.layers.push(separator);
                    let source_position = composition
                        .layer_order
                        .iter()
                        .position(|id| id == &source_layer_id)
                        .expect("source plane order");
                    composition
                        .layer_order
                        .insert(source_position + 1, separator_id.clone());
                }
                composition_doc.validate().unwrap();

                // Use the unchanged CPU oracle on each plane separately and together. The
                // witness must show actual source-over composition, not just partial alpha on
                // one plane. Reset pixel counters after all references and before GPU rendering.
                crate::scene3d::reset_cpu_scene_reference_override_calls();
                let cpu_scene_reference = crate::scene3d::force_cpu_scene_reference();
                let mut source_only = composition_doc.clone();
                source_only
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == overlap_id)
                    .unwrap()
                    .visible = false;
                let source_pixels = crate::render::at_time(&source_only, source_time).unwrap();
                let mut overlap_only = composition_doc.clone();
                overlap_only
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == source_layer_id)
                    .unwrap()
                    .visible = false;
                let overlap_pixels = crate::render::at_time(&overlap_only, source_time).unwrap();
                let expected = crate::render::at_time(&composition_doc, source_time).unwrap();
                let alpha_over_witness = source_pixels
                    .pixels
                    .iter()
                    .zip(&overlap_pixels.pixels)
                    .zip(&expected.pixels)
                    .position(|((source, overlap), composed)| {
                        let source_over_alpha = overlap[3] + source[3] * (1.0 - overlap[3]);
                        source[3] > 0.0
                            && overlap[3] > 0.0
                            && composed[3] > source[3].max(overlap[3]) + 1.0e-6
                            && (composed[3] - source_over_alpha).abs() <= 1.0e-6
                    });
                let witness_index = alpha_over_witness
                    .expect("separated scene groups over transparent canvas must source-over");

                // Control the other supported behavior explicitly: two coplanar surfaces in
                // one scene group are z-selected (first wins on equal depth), not source-overed.
                let mut same_group_doc = composition_doc.clone();
                {
                    let composition = same_group_doc.composition_mut();
                    let mut order = Vec::with_capacity(composition.layers.len());
                    order.extend(
                        composition
                            .layers
                            .iter()
                            .filter(|layer| layer.camera.is_some())
                            .map(|layer| layer.id.clone()),
                    );
                    order.extend(
                        composition
                            .layers
                            .iter()
                            .filter(|layer| {
                                !layer.scene_3d
                                    && layer.camera.is_none()
                                    && layer.light.is_none()
                                    && layer.id != separator_id
                            })
                            .map(|layer| layer.id.clone()),
                    );
                    order.extend(
                        composition
                            .layers
                            .iter()
                            .filter(|layer| layer.light.is_some() && layer.camera.is_none())
                            .map(|layer| layer.id.clone()),
                    );
                    order.push(source_layer_id.clone());
                    order.push(overlap_id.clone());
                    order.push(separator_id.clone());
                    order.extend(
                        composition
                            .layers
                            .iter()
                            .filter(|layer| {
                                layer.scene_3d
                                    && layer.camera.is_none()
                                    && layer.light.is_none()
                                    && layer.id != source_layer_id
                                    && layer.id != overlap_id
                            })
                            .map(|layer| layer.id.clone()),
                    );
                    composition.layer_order = order;
                }
                same_group_doc.validate().unwrap();
                let same_group_pixels =
                    crate::render::at_time(&same_group_doc, source_time).unwrap();
                for channel in 0..4 {
                    assert_eq!(
                        same_group_pixels.pixels[witness_index][channel],
                        source_pixels.pixels[witness_index][channel],
                        "{label} equal-depth same-group control must retain the first plane"
                    );
                }
                assert!(
                    crate::scene3d::cpu_scene_reference_override_calls() > 0,
                    "{label} CPU at_time references must exercise the forced CPU scene rasterizer"
                );
                drop(cpu_scene_reference);
                crate::render::reset_cpu_pixel_path_counters();
                let actual =
                    crate::render::at_time_gpu_cancelable(&composition_doc, source_time, &|| false)
                        .expect("full composition must remain on the resident GPU route")
                        .readback_image()
                        .unwrap();
                assert_eq!(
                    (actual.width, actual.height, actual.time),
                    (64, 48, source_time)
                );
                assert_eq!(
                    crate::render::cpu_pixel_path_counters(),
                    crate::render::CpuPixelPathCounters::default(),
                    "{label} full composition must not use a CPU pixel path"
                );

                // Diagnose the exact source-over fixture before the unchanged strict
                // full-composition assertion. The isolated renders use the same production
                // GPU route and documents as the CPU component references above.
                let gpu_source =
                    crate::render::at_time_gpu_cancelable(&source_only, source_time, &|| false)
                        .expect("isolated source plane must render on GPU")
                        .readback_image()
                        .unwrap();
                let gpu_overlap =
                    crate::render::at_time_gpu_cancelable(&overlap_only, source_time, &|| false)
                        .expect("isolated overlap plane must render on GPU")
                        .readback_image()
                        .unwrap();
                assert_eq!((gpu_source.width, gpu_source.height), (64, 48));
                assert_eq!((gpu_overlap.width, gpu_overlap.height), (64, 48));
                assert_eq!(gpu_source.pixels.len(), actual.pixels.len());
                assert_eq!(gpu_overlap.pixels.len(), actual.pixels.len());
                let mut maxima = [0.0f32; 4];
                let mut first = [None; 4];
                let mut max_at = [None; 4];
                let mut top: Vec<(f32, usize, String)> = Vec::new();
                for index in 0..actual.pixels.len() {
                    let source = gpu_source.pixels[index];
                    let overlap = gpu_overlap.pixels[index];
                    let cpu_source = source_pixels.pixels[index];
                    let cpu_overlap = overlap_pixels.pixels[index];
                    let predicted = [
                        overlap[0] + source[0] * (1.0 - overlap[3]),
                        overlap[1] + source[1] * (1.0 - overlap[3]),
                        overlap[2] + source[2] * (1.0 - overlap[3]),
                        overlap[3] + source[3] * (1.0 - overlap[3]),
                    ];
                    let gpu_full = actual.pixels[index];
                    let cpu_full = expected.pixels[index];
                    for (stage, pixel) in [
                        ("GPU source", &source),
                        ("CPU source", &cpu_source),
                        ("GPU overlap", &overlap),
                        ("CPU overlap", &cpu_overlap),
                        ("predicted GPU source-over", &predicted),
                        ("full GPU", &gpu_full),
                        ("independent CPU full", &cpu_full),
                    ] {
                        assert!(
                            pixel.iter().all(|value| value.is_finite()),
                            "{label} {stage} has non-finite channel at pixel {index}: {pixel:?}"
                        );
                    }
                    let mut deltas = [0.0f32; 4];
                    for channel in 0..4 {
                        deltas[0] = deltas[0].max((source[channel] - cpu_source[channel]).abs());
                        deltas[1] = deltas[1].max((overlap[channel] - cpu_overlap[channel]).abs());
                        deltas[2] = deltas[2].max((predicted[channel] - gpu_full[channel]).abs());
                        deltas[3] = deltas[3].max((gpu_full[channel] - cpu_full[channel]).abs());
                    }
                    for metric in 0..4 {
                        if deltas[metric] > 0.0 && first[metric].is_none() {
                            first[metric] = Some((index, index % 64, index / 64));
                        }
                        if deltas[metric] > maxima[metric] {
                            maxima[metric] = deltas[metric];
                            max_at[metric] = Some((index, index % 64, index / 64));
                        }
                    }
                    let score = deltas.iter().copied().fold(0.0f32, f32::max);
                    if score > 0.0 {
                        top.push((
                            score,
                            index,
                            format!(
                                "xy=({},{}),delta={deltas:?},gpu_source={source:?},cpu_source={cpu_source:?},gpu_overlap={overlap:?},cpu_overlap={cpu_overlap:?},predicted_source_over={predicted:?},gpu_full={gpu_full:?},cpu_full={cpu_full:?}",
                                index % 64,
                                index / 64
                            ),
                        ));
                        top.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                        top.truncate(8);
                    }
                }
                eprintln!(
                    "{label} PLANE_ALPHA_OVER_STAGE maxima={maxima:?} first={first:?} max_at={max_at:?} top8={top:?}"
                );

                let mut max_delta = 0.0f32;
                for (index, (gpu, cpu)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
                    for channel in 0..4 {
                        let delta = (gpu[channel] - cpu[channel]).abs();
                        max_delta = max_delta.max(delta);
                        assert!(
                        delta <= 0.012,
                        "{label} full composition pixel {index}, channel {channel}: GPU {} != CPU {}",
                        gpu[channel],
                        cpu[channel]
                    );
                    }
                }
                assert!(
                    max_delta <= 0.012,
                    "{label} full-composition parity max delta {max_delta}"
                );
            };

        let measure_full_route =
            |label: &str,
             source_doc: &crate::document::Document,
             source_time: crate::document::Time| {
                for [width, height] in [[1920, 1080], [3840, 2160]] {
                    let mut timed_doc = source_doc.clone();
                    let base_width = timed_doc.composition().width as f64;
                    let base_height = timed_doc.composition().height as f64;
                    let scale_x = f64::from(width) / base_width;
                    let scale_y = f64::from(height) / base_height;
                    let depth_scale = scale_x.min(scale_y);
                    timed_doc.composition_mut().width = width;
                    timed_doc.composition_mut().height = height;
                    let parented_layers = timed_doc
                        .composition()
                        .layers
                        .iter()
                        .filter(|layer| {
                            crate::parenting3d::link(&timed_doc, &layer.id)
                                .and_then(|link| link.parent)
                                .is_some()
                        })
                        .map(|layer| layer.id.clone())
                        .collect::<std::collections::BTreeSet<_>>();
                    for layer in &mut timed_doc.composition_mut().layers {
                        layer.position[0] *= scale_x;
                        layer.position[1] *= scale_y;
                        let prepared_source_plane = layer.scene_3d
                            && layer.camera.is_none()
                            && layer.light.is_none()
                            && layer.kind != "null";
                        if !prepared_source_plane {
                            layer.size[0] *= scale_x;
                            layer.size[1] *= scale_y;
                        }
                        if let Some(transform) = layer.object_transform.as_mut() {
                            let parented = parented_layers.contains(&layer.id);
                            if parented {
                                transform.position[0] *= depth_scale;
                                transform.position[1] *= depth_scale;
                            } else {
                                transform.position[0] = (transform.position[0] - base_width * 0.5)
                                    * depth_scale
                                    + f64::from(width) * 0.5;
                                transform.position[1] = (transform.position[1] - base_height * 0.5)
                                    * depth_scale
                                    + f64::from(height) * 0.5;
                            }
                            transform.position[2] *= depth_scale;
                            if prepared_source_plane {
                                // Enlarge only leaf geometry. Keep source-canvas dimensions and
                                // the authored local pivot unchanged; null-parent scales and
                                // anchors stay local while world translations/camera scale grow.
                                for scale in &mut transform.scale {
                                    *scale *= depth_scale * 4.0;
                                }
                            }
                        }
                        if let Some(camera) = layer.camera.as_mut() {
                            camera.zoom *= depth_scale;
                            camera.projection_offset[0] *= depth_scale;
                            camera.projection_offset[1] *= depth_scale;
                        }
                    }
                    // Parenting v1 stores the bind translation in a 4x4 matrix. Scale its
                    // translation components alongside the parent/child world coordinates.
                    if let Some(links) = timed_doc
                        .extensions
                        .get_mut(crate::parenting3d::EXT)
                        .and_then(serde_json::Value::as_object_mut)
                    {
                        for link in links.values_mut() {
                            let offset = link
                                .get_mut("offset")
                                .and_then(serde_json::Value::as_array_mut)
                                .expect("serialized affine parent offset");
                            assert_eq!(offset.len(), 16);
                            for index in [3, 7, 11] {
                                let value =
                                    offset[index].as_f64().expect("finite parent matrix entry");
                                offset[index] = serde_json::json!(value * depth_scale);
                            }
                        }
                    }
                    if u64::from(width) * u64::from(height) > 2_073_600
                        && !timed_doc
                            .required_features
                            .iter()
                            .any(|feature| feature == "gpu-large-canvas.v1")
                    {
                        crate::editor::feature(&mut timed_doc, "gpu-large-canvas.v1");
                    }
                    timed_doc.validate().unwrap();

                    // Measure the unchanged prepared source plane without other ordinary layers,
                    // so an opaque background cannot satisfy coverage. Keep its masks, effects,
                    // matte, opacity, native source canvas, layer order, camera, and lights intact.
                    let mut coverage_doc = timed_doc.clone();
                    for layer in &mut coverage_doc.composition_mut().layers {
                        if layer.camera.is_some() || layer.light.is_some() {
                            continue;
                        }
                        if layer.id != layer_id {
                            layer.visible = false;
                        }
                    }
                    coverage_doc.validate().unwrap();
                    crate::render::reset_cpu_pixel_path_counters();
                    let coverage_frame =
                        crate::render::at_time_gpu_cancelable(&coverage_doc, source_time, &|| {
                            false
                        })
                        .expect("isolated prepared source plane must render on GPU");
                    coverage_frame.wait_for_gpu_completion().unwrap();
                    let coverage_image = coverage_frame.readback_image().unwrap();
                    let covered_pixels = coverage_image
                        .pixels
                        .iter()
                        .filter(|pixel| pixel[3] > 0.05)
                        .count();
                    let coverage_fraction =
                        covered_pixels as f64 / (u64::from(width) * u64::from(height)) as f64;
                    assert!(
                    coverage_fraction >= 0.25,
                    "{label} isolated source plane covers only {coverage_fraction:.3} of {width}x{height}"
                );
                    assert_eq!(
                        crate::render::cpu_pixel_path_counters(),
                        crate::render::CpuPixelPathCounters::default(),
                        "{label} isolated coverage render must not use a CPU pixel path"
                    );
                    drop(coverage_image);
                    drop(coverage_frame);

                    let render_and_fence = || {
                        crate::render::reset_cpu_pixel_path_counters();
                        let started = std::time::Instant::now();
                        let frame =
                            crate::render::at_time_gpu_cancelable(&timed_doc, source_time, &|| {
                                false
                            })
                            .expect("HD/UHD full composition must remain on GPU");
                        frame.wait_for_gpu_completion().unwrap();
                        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                        assert_eq!(
                            (frame.width(), frame.height(), frame.time()),
                            (width, height, source_time)
                        );
                        assert_eq!(
                            crate::render::cpu_pixel_path_counters(),
                            crate::render::CpuPixelPathCounters::default(),
                            "{label} timed render must not use a CPU pixel path"
                        );
                        elapsed_ms
                    };
                    let first_timed_after_coverage_ms = render_and_fence();
                    for _ in 0..2 {
                        let _ = render_and_fence();
                    }
                    let samples_ms = (0..5).map(|_| render_and_fence()).collect::<Vec<_>>();
                    eprintln!(
                        "SCENE3D_PREPARED_PLANE_TIMING {}",
                        serde_json::json!({
                            "kind": label,
                            "extent": [width, height],
                            "coverage_fraction": coverage_fraction,
                            "first_timed_after_coverage_ms": first_timed_after_coverage_ms,
                            "warmup_count": 2,
                            "measured_render_to_fence_ms": samples_ms,
                            "readback_during_timing": false,
                            "cpu_pixel_path_counters": "zero_after_each_frame"
                        })
                    );
                }
            };

        let artwork_svg = path.with_file_name("resident-plane-artwork.svg");
        std::fs::write(
            &artwork_svg,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="0" y="0" width="8" height="16" fill="#ef3340"/><rect x="8" y="0" width="8" height="8" fill="#24c080"/><circle cx="12" cy="12" r="4" fill="#3855e8" fill-opacity="0.7"/></svg>"##,
        )
        .unwrap();
        for kind in ["vector", "text"] {
            let mut artwork_doc = doc.clone();
            let artwork_item = artwork_doc
                .assets
                .iter_mut()
                .find(|item| item.id == source_id)
                .unwrap();
            artwork_item.kind = kind.into();
            artwork_item.primitive = None;
            artwork_item.path = Some(artwork_svg.to_string_lossy().into_owned());
            artwork_item.size = [16., 16.];
            if kind == "text" {
                crate::editor::feature(&mut artwork_doc, "live-text.v1");
                artwork_doc.extensions.insert(
                    crate::text::EXT.into(),
                    serde_json::json!({
                        source_id.clone(): crate::text::TextSource {
                            source: Some(artwork_svg.to_string_lossy().into_owned()),
                            content: "colored fixture".into(),
                            font: "/System/Library/Fonts/Supplemental/Arial.ttf".into(),
                            size: 16., spacing: 0., color: [255; 4],
                            alignment: "start".into(), family: "Arial".into(),
                            weight: 400, font_style: "normal".into(), stroke_width: 0.,
                            stroke: [0, 0, 0, 255],
                        }
                    }),
                );
            }
            crate::editor::feature(&mut artwork_doc, "layer-timing.v1");
            crate::editor::feature(&mut artwork_doc, "shape-masks.v1");
            crate::editor::feature(&mut artwork_doc, "image-effects.v1");
            let artwork_layer = artwork_doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            artwork_layer.opacity = 0.63;
            artwork_layer.masks.push(crate::document::Mask {
                id: None,
                name: None,
                shape: crate::document::Shape {
                    kind: "rectangle".into(),
                    points: vec![[0., 0.], [12., 16.]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 0.85,
                feather: 0.,
                expansion: 0.,
            });
            let mut artwork_blur = crate::effects::default_effect("blur");
            artwork_blur.amount = 0.5;
            artwork_layer.effects.push(artwork_blur);
            artwork_layer.timing = Some(crate::document::LayerTiming {
                start: crate::document::Time::new(1, 4).unwrap(),
                in_point: crate::document::Time::new(0, 1).unwrap(),
                out_point: crate::document::Time::new(2, 1).unwrap(),
            });
            artwork_layer.object_transform.as_mut().unwrap().anchor = [3., 2., 0.];
            crate::lighting::set(
                &mut artwork_doc,
                &layer_id,
                crate::lighting::Surface {
                    enabled: true,
                    color: [0.91, 0.13, 0.72],
                    roughness: 0.23,
                    transmission: 0.35,
                    ..Default::default()
                },
                Default::default(),
            )
            .unwrap();
            artwork_doc.validate().unwrap();
            let artwork_time = crate::document::Time::new(1, 1).unwrap();
            let artwork_layer = artwork_doc
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            assert!(crate::gpu_scene::eligible(&artwork_doc, &[artwork_layer]));
            let mut cpu_plane = vec![[0.; 4]; 64 * 48];
            crate::scene3d::composite_cpu(
                &artwork_doc,
                &[artwork_layer],
                artwork_time,
                &mut cpu_plane,
                0,
            )
            .unwrap();
            assert!(cpu_plane.iter().any(|pixel| pixel[3] > 0.1));
            let colors = cpu_plane
                .iter()
                .filter(|pixel| pixel[3] > 0.05)
                .map(|pixel| {
                    [
                        (pixel[0] * 31.).round() as u8,
                        (pixel[1] * 31.).round() as u8,
                        (pixel[2] * 31.).round() as u8,
                    ]
                })
                .collect::<std::collections::BTreeSet<_>>();
            assert!(
                colors.len() > 3,
                "{kind} fixture lost its nonuniform color source"
            );
            let actual = crate::scene3d::render_gpu_frame_depth(
                &artwork_doc,
                &[artwork_layer],
                artwork_time,
                0,
            )
            .unwrap()
            .readback_image()
            .unwrap();
            for (index, (actual, expected)) in actual.pixels.iter().zip(&cpu_plane).enumerate() {
                for channel in 0..4 {
                    assert!(
                        (actual[channel] - expected[channel]).abs() < 0.012,
                        "{kind} plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                        actual[channel],
                        expected[channel]
                    );
                }
            }
            assert_full_composition(kind, &artwork_doc, artwork_time);
            measure_full_route(kind, &artwork_doc, artwork_time);
        }
        let mut shape_solid_doc = doc.clone();
        let solid_item = shape_solid_doc
            .assets
            .iter_mut()
            .find(|item| item.id == source_id)
            .unwrap();
        solid_item.kind = "solid".into();
        solid_item.primitive = None;
        solid_item.path = None;
        solid_item.size = [16., 16.];
        solid_item.color_linear = [0.72, 0.16, 0.35, 0.8];
        crate::editor::feature(&mut shape_solid_doc, "layer-timing.v1");
        let shape_layer = shape_solid_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        shape_layer.shape = Some(crate::document::Shape {
            kind: "polygon".into(),
            points: vec![[2., 2.], [38., 6.], [28., 38.], [5., 31.]],
        });
        shape_layer.opacity = 0.61;
        shape_layer.timing = Some(crate::document::LayerTiming {
            start: crate::document::Time::new(1, 4).unwrap(),
            in_point: crate::document::Time::new(0, 1).unwrap(),
            out_point: crate::document::Time::new(2, 1).unwrap(),
        });
        shape_layer.object_transform.as_mut().unwrap().anchor = [2., 4., 0.];
        let mut surface = crate::lighting::surface(&shape_solid_doc, &layer_id).unwrap_or_default();
        surface.enabled = true;
        surface.color = [0.74, 0.39, 0.22];
        surface.roughness = 0.36;
        surface.specular = 0.27;
        surface.emission = 0.03;
        crate::lighting::set(&mut shape_solid_doc, &layer_id, surface, Default::default()).unwrap();
        let (shape_solid_doc, _) =
            crate::scene_lights::create(&shape_solid_doc, crate::scene_lights::Kind::Directional)
                .unwrap();
        shape_solid_doc.validate().unwrap();
        let shape_time = crate::document::Time::new(1, 1).unwrap();
        let shape_layer = shape_solid_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert!(crate::gpu_scene::eligible(&shape_solid_doc, &[shape_layer]));
        let mut shape_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(
            &shape_solid_doc,
            &[shape_layer],
            shape_time,
            &mut shape_cpu,
            0,
        )
        .unwrap();
        let alpha_values = shape_cpu
            .iter()
            .map(|pixel| (pixel[3] * 31.).round() as u8)
            .collect::<std::collections::BTreeSet<_>>();
        assert!(
            alpha_values.len() > 2,
            "shape/solid plane must retain edge coverage"
        );
        let shape_actual =
            crate::scene3d::render_gpu_frame_depth(&shape_solid_doc, &[shape_layer], shape_time, 0)
                .unwrap()
                .readback_image()
                .unwrap();
        for (index, (actual, expected)) in shape_actual.pixels.iter().zip(&shape_cpu).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.012,
                    "shape/solid plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        let mut lit_shape_doc = shape_solid_doc.clone();
        let mut lit_shape_surface =
            crate::lighting::surface(&lit_shape_doc, &layer_id).unwrap_or_default();
        lit_shape_surface.enabled = true;
        lit_shape_surface.color = [0.28, 0.66, 0.81];
        lit_shape_surface.roughness = 0.48;
        lit_shape_surface.specular = 0.19;
        crate::lighting::set(
            &mut lit_shape_doc,
            &layer_id,
            lit_shape_surface,
            Default::default(),
        )
        .unwrap();
        let (lit_shape_doc, _) =
            crate::scene_lights::create(&lit_shape_doc, crate::scene_lights::Kind::Directional)
                .unwrap();
        lit_shape_doc.validate().unwrap();
        let lit_shape_layer = lit_shape_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert!(crate::gpu_scene::eligible(
            &lit_shape_doc,
            &[lit_shape_layer]
        ));
        let mut lit_shape_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(
            &lit_shape_doc,
            &[lit_shape_layer],
            shape_time,
            &mut lit_shape_cpu,
            0,
        )
        .unwrap();
        let lit_shape_gpu = crate::scene3d::render_gpu_frame_depth(
            &lit_shape_doc,
            &[lit_shape_layer],
            shape_time,
            0,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for (index, (gpu, cpu)) in lit_shape_gpu.pixels.iter().zip(&lit_shape_cpu).enumerate() {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.012,
                    "lit shape/solid plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        assert_full_composition("lit shape", &lit_shape_doc, shape_time);
        measure_full_route("lit shape", &lit_shape_doc, shape_time);

        let mut stacked_solid_doc = shape_solid_doc.clone();
        crate::editor::feature(&mut stacked_solid_doc, "shape-masks.v1");
        crate::editor::feature(&mut stacked_solid_doc, "image-effects.v1");
        {
            let stacked_layer = stacked_solid_doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            stacked_layer.kind = "solid".into();
            stacked_layer.shape = None;
            stacked_layer.masks.push(crate::document::Mask {
                id: None,
                name: None,
                shape: crate::document::Shape {
                    kind: "rectangle".into(),
                    points: vec![[2., 2.], [14., 14.]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 0.8,
                feather: 0.,
                expansion: 0.,
            });
            let mut blur = crate::effects::default_effect("blur");
            blur.amount = 0.5;
            stacked_layer.effects.push(blur);
        }
        crate::lighting::set(
            &mut stacked_solid_doc,
            &layer_id,
            crate::lighting::Surface {
                enabled: true,
                transmission: 0.35,
                color: [0.9, 0.1, 0.7],
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
        stacked_solid_doc.validate().unwrap();
        let stacked_layer = stacked_solid_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert!(crate::gpu_scene::eligible(
            &stacked_solid_doc,
            &[stacked_layer]
        ));
        let mut stacked_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(
            &stacked_solid_doc,
            &[stacked_layer],
            shape_time,
            &mut stacked_cpu,
            0,
        )
        .unwrap();
        let stacked_gpu = crate::scene3d::render_gpu_frame_depth(
            &stacked_solid_doc,
            &[stacked_layer],
            shape_time,
            0,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for (index, (actual, expected)) in stacked_gpu.pixels.iter().zip(&stacked_cpu).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.012,
                    "masked/effected solid with unused transmissive Surface pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        assert_full_composition("masked/effected solid", &stacked_solid_doc, shape_time);
        measure_full_route("masked/effected solid", &stacked_solid_doc, shape_time);

        let movie_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let video = doc
            .assets
            .iter_mut()
            .find(|item| item.id == source_id)
            .unwrap();
        video.path = Some(movie_path.to_string_lossy().into_owned());
        video.size = [960., 540.];
        video.duration = Some(4.);
        let source_time = crate::document::Time::new(1, 1).unwrap();
        let decoded = crate::media::decode_gpu_video_source(&movie_path, source_time).unwrap();
        assert_eq!(
            decoded.pts.compare(source_time),
            std::cmp::Ordering::Equal,
            "decoded video PTS must equal the requested source time"
        );
        doc.validate().unwrap();
        let mut video_plane_only = vec![[0.; 4]; 64 * 48];
        let video_layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        crate::scene3d::composite_cpu(&doc, &[video_layer], time, &mut video_plane_only, 0)
            .unwrap();
        let mut video_background_doc = doc.clone();
        video_background_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .visible = false;
        let video_background = crate::render::at_time(&video_background_doc, time).unwrap();
        let video_expected: Vec<[f32; 4]> = video_plane_only
            .iter()
            .zip(&video_background.pixels)
            .map(|(plane, background)| {
                let keep = 1. - plane[3];
                [
                    plane[0] + background[0] * keep,
                    plane[1] + background[1] * keep,
                    plane[2] + background[2] * keep,
                    plane[3] + background[3] * keep,
                ]
            })
            .collect();
        let video_layer_only =
            crate::scene3d::render_gpu_frame_depth(&doc, &[video_layer], time, 0)
                .expect("active video plane should use exact source-time GPU decode")
                .readback_image()
                .unwrap();
        assert!(video_plane_only.iter().any(|pixel| pixel[3] > 0.01));
        for (index, (gpu, cpu)) in video_layer_only
            .pixels
            .iter()
            .zip(&video_plane_only)
            .enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.01,
                    "timed video selected-plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        crate::media::reset_cpu_image_raster_pixel_counters();
        let video_render = crate::render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("active video plane should render in the resident GPU scene");
        let video_actual = video_render.readback_image().unwrap();
        let video_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(video_work.thumbnail_pixels, 0);
        assert_eq!(video_work.channel_conversion_pixels, 0);
        assert_eq!(video_work.high_depth_transfer_pixels, 0);
        for (index, (actual, expected)) in
            video_actual.pixels.iter().zip(&video_expected).enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.01,
                    "timed video full-frame pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }

        let solid_source = crate::document::ProjectItem {
            primitive: None,
            path_geometry: None,
            shape: None,
            path: None,
            duration: None,
            id: "resident-unlit-solid-source".into(),
            name: "Resident unlit solid source".into(),
            kind: "solid".into(),
            size: [1., 1.],
            color_linear: [0.4, 0.2, 0.1, 0.5],
        };
        doc.assets.push(solid_source);
        let (_, crate::session::Command::ReplaceDocument { document }) =
            crate::editor::instance(&doc, "resident-unlit-solid-source").unwrap()
        else {
            unreachable!()
        };
        let mut solid_doc = crate::scene3d::toggle(
            &document,
            &[document.composition().layers.last().unwrap().id.clone()],
            true,
        )
        .unwrap();
        let solid_layer_id = solid_doc.composition().layers.last().unwrap().id.clone();
        solid_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .visible = false;
        let solid_layer = solid_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == solid_layer_id)
            .unwrap();
        solid_layer.size = [24., 24.];
        solid_layer.opacity = 0.5;
        let transform = solid_layer.object_transform.as_mut().unwrap();
        transform.position = [32., 24., 0.];
        transform.rotation = [0.; 3];
        transform.scale = [1.; 3];
        let surface = crate::lighting::Surface {
            enabled: false,
            ..Default::default()
        };
        crate::lighting::set(&mut solid_doc, &solid_layer_id, surface, Default::default()).unwrap();
        solid_doc.validate().unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        let solid_frame = crate::render::at_time_gpu_cancelable(&solid_doc, time, &|| false)
            .expect("simple unlit solid plane should use the resident scene path");
        let solid_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(solid_work.thumbnail_pixels, 0);
        assert_eq!(solid_work.channel_conversion_pixels, 0);
        assert_eq!(solid_work.high_depth_transfer_pixels, 0);
        let solid_actual = solid_frame.readback_image().unwrap();
        let mut solid_plane_only = vec![[0.; 4]; 64 * 48];
        let solid_plane = solid_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == solid_layer_id)
            .unwrap();
        crate::scene3d::composite_cpu(&solid_doc, &[solid_plane], time, &mut solid_plane_only, 0)
            .unwrap();
        let solid_plane_gpu =
            crate::scene3d::render_gpu_frame_depth(&solid_doc, &[solid_plane], time, 0)
                .unwrap()
                .readback_image()
                .unwrap();
        for (index, (gpu, cpu)) in solid_plane_gpu
            .pixels
            .iter()
            .zip(&solid_plane_only)
            .enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.006,
                    "selected solid plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        let solid_peak = solid_plane_only
            .iter()
            .enumerate()
            .max_by(|(_, left), (_, right)| left[3].total_cmp(&right[3]))
            .unwrap();
        assert!(
            solid_peak.1[3] > 0.20 && solid_peak.1[3] < 0.30,
            "expected solid source alpha × layer opacity at pixel {} to be near 0.25, got {}",
            solid_peak.0,
            solid_peak.1[3]
        );
        let mut solid_background_doc = solid_doc.clone();
        solid_background_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == solid_layer_id)
            .unwrap()
            .visible = false;
        let solid_background = crate::render::at_time(&solid_background_doc, time).unwrap();
        let solid_expected: Vec<[f32; 4]> = solid_plane_only
            .iter()
            .zip(&solid_background.pixels)
            .map(|(plane, background)| {
                let keep = 1. - plane[3];
                [
                    plane[0] + background[0] * keep,
                    plane[1] + background[1] * keep,
                    plane[2] + background[2] * keep,
                    plane[3] + background[3] * keep,
                ]
            })
            .collect();
        for (index, (actual, expected)) in
            solid_actual.pixels.iter().zip(&solid_expected).enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.006,
                    "solid pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }

        // Authored path geometry on a sourced solid must be rendered as the
        // local 2D source before projection. Compare the 3D plane against the
        // independent CPU scene path, and require both covered and transparent
        // pixels so a full rectangular solid cannot pass this fixture.
        let mut path_doc = solid_doc.clone();
        let path_item = path_doc
            .assets
            .iter_mut()
            .find(|asset| asset.id == "resident-unlit-solid-source")
            .expect("solid source asset exists");
        // PathGeometryV1 coordinates are in source-space units. Match the
        // source dimensions to the authored 24×24 path and layer so the
        // local-source transform remains identity instead of scaling these
        // coordinates by 24 from the original 1×1 color swatch.
        path_item.size = [24., 24.];
        path_item.path_geometry = Some(crate::document::PathGeometryV1 {
            version: 1,
            closed: true,
            points: vec![
                [3., 3.],
                [3., 3.],
                [3., 3.],
                [21., 5.],
                [21., 5.],
                [21., 5.],
                [12., 21.],
                [12., 21.],
                [12., 21.],
            ],
        });
        {
            let path_layer = path_doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == solid_layer_id)
                .unwrap();
            path_layer.shape = None;
            path_layer.path_style = Some(crate::document::PathStyleV1 {
                version: 1,
                fill_enabled: true,
                stroke: crate::document::PathStrokeV1 {
                    enabled: true,
                    width: 1.5,
                    color_linear: Some([0.95, 0.15, 0.08, 1.]),
                    cap: "round".into(),
                    join: "round".into(),
                    miter_limit: 4.,
                },
                trim_start: 0.,
                trim_end: 100.,
                trim_offset: 0.,
                taper_start_length: 0.,
                taper_end_length: 0.,
                start_tip_width: 0.,
                end_tip_width: 0.,
            });
        }
        crate::editor::feature(&mut path_doc, "path-strokes.v1");
        path_doc.validate().unwrap();
        let mut local_path_doc = crate::editor::blank();
        local_path_doc.composition_mut().width = 24;
        local_path_doc.composition_mut().height = 24;
        local_path_doc.composition_mut().layers.clear();
        local_path_doc.composition_mut().layer_order.clear();
        local_path_doc.assets.clear();
        local_path_doc.extensions.clear();
        local_path_doc.assets.push(
            path_doc
                .assets
                .iter()
                .find(|asset| asset.id == "resident-unlit-solid-source")
                .unwrap()
                .clone(),
        );
        crate::editor::feature(&mut local_path_doc, "path-strokes.v1");
        let (
            _,
            crate::session::Command::ReplaceDocument {
                document: mut local_path_doc,
            },
        ) = crate::editor::instance(&local_path_doc, "resident-unlit-solid-source").unwrap()
        else {
            unreachable!()
        };
        let local_path_layer = local_path_doc.composition_mut().layers.first_mut().unwrap();
        local_path_layer.size = [24., 24.];
        // Render raw local source alpha here; the plane placement below applies
        // the evaluated layer opacity once, matching the GPU plane pipeline.
        local_path_layer.opacity = 1.0;
        local_path_layer.path_style = path_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == solid_layer_id)
            .unwrap()
            .path_style
            .clone();
        local_path_layer.scene_3d = false;
        local_path_layer.object_transform = None;
        local_path_layer.position = [0., 0.];
        local_path_layer.transform = Default::default();
        local_path_layer.matte = None;
        local_path_layer.blend = "normal".into();
        let local_path = crate::render::at_time(&local_path_doc, time).unwrap();
        let mut path_cpu = vec![[0.; 4]; 64 * 48];
        // This front-facing, unrotated 24×24 plane is projected to [32,56) ×
        // [24,48). The local source is rendered by the independent CPU 2D
        // path-mask/TinySkia route above, then placed using the plane UV map.
        for y in 0..24usize {
            for x in 0..24usize {
                path_cpu[(y + 24) * 64 + x + 32] =
                    local_path.pixels[y * 24 + x].map(|channel| channel * 0.5);
            }
        }
        crate::media::reset_cpu_image_raster_pixel_counters();
        let path_layer = path_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == solid_layer_id)
            .unwrap();
        let path_gpu = crate::scene3d::render_gpu_frame_depth(&path_doc, &[path_layer], time, 0)
            .expect("sourced solid path geometry uses the resident prepared plane route")
            .readback_image()
            .unwrap();
        let path_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(path_work.thumbnail_pixels, 0);
        assert_eq!(path_work.channel_conversion_pixels, 0);
        assert_eq!(path_work.high_depth_transfer_pixels, 0);
        assert!(path_cpu.iter().any(|pixel| pixel[3] > 0.05));
        assert!(path_cpu.iter().any(|pixel| pixel[3] == 0.));
        assert!(path_cpu
            .iter()
            .zip(&solid_plane_only)
            .any(|(path, rectangle)| rectangle[3] > 0.20 && path[3] == 0.));
        assert!(path_cpu
            .iter()
            .zip(&solid_plane_only)
            .any(|(path, rectangle)| {
                (0..4).any(|channel| (path[channel] - rectangle[channel]).abs() > 0.05)
            }));
        for (index, (gpu, cpu)) in path_gpu.pixels.iter().zip(&path_cpu).enumerate() {
            for channel in 0..4 {
                assert!(
                    (gpu[channel] - cpu[channel]).abs() < 0.006,
                    "sourced solid path plane pixel {index}, channel {channel}: GPU {} != CPU {}",
                    gpu[channel],
                    cpu[channel]
                );
            }
        }
        let mut ellipse_doc = doc.clone();
        ellipse_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .masks[0]
            .shape = crate::document::Shape {
            kind: "ellipse".into(),
            points: vec![[20., 20.], [20., 20.]],
        };
        let ellipse_layer = ellipse_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut ellipse_cpu = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(&ellipse_doc, &[ellipse_layer], time, &mut ellipse_cpu, 0)
            .unwrap();
        assert!(ellipse_cpu.iter().all(|pixel| pixel[3] == 0.));
        let ellipse_gpu =
            crate::scene3d::render_gpu_frame_depth(&ellipse_doc, &[ellipse_layer], time, 0)
                .unwrap()
                .readback_image()
                .unwrap();
        assert!(
            ellipse_gpu.pixels.iter().all(|pixel| pixel[3].abs() < 1e-6),
            "CPU/GPU tiny ellipse should both produce a transparent image plane"
        );
        let _ = std::fs::remove_file(path);
        crate::plugin_api::configure_external_effects(&empty_plugin_root, Default::default())
            .unwrap();
        std::fs::remove_dir_all(plugin_root).unwrap();
    }

    #[test]
    #[ignore = "requires native GPU; compares resident transmission background sampling with the CPU scene oracle"]
    fn native_transmission_samples_resident_nonuniform_background_matches_cpu_scene(
    ) -> crate::Result<()> {
        let mut doc = crate::editor::blank();
        doc.composition_mut().width = 40;
        doc.composition_mut().height = 32;
        let (mut doc, layer_id) = crate::primitives::add(&doc, "cube")?;
        doc = crate::scene3d::add_camera(&doc)?.0;
        let mut surface = crate::lighting::surface(&doc, &layer_id)
            .ok_or_else(|| crate::error("INVALID_DOCUMENT", &layer_id, "cube has no material"))?;
        surface.enabled = true;
        surface.transmission = 0.9;
        surface.ior = 2.7;
        crate::lighting::set(&mut doc, &layer_id, surface, Default::default())?;
        crate::editor::feature(&mut doc, "screen-refraction.v1");
        doc.validate()?;

        let time = crate::document::Time::new(0, 1)?;
        let background = crate::render::Image {
            width: 40,
            height: 32,
            pixels: (0..32)
                .flat_map(|y| {
                    (0..40).map(move |x| {
                        let alpha = if (x + y) % 7 == 0 { 0.35 } else { 1.0 };
                        if (x / 4 + y / 3) % 2 == 0 {
                            [0.8 * alpha, 0.12 * alpha, 0.05 * alpha, alpha]
                        } else {
                            [0.04 * alpha, 0.25 * alpha, 0.9 * alpha, alpha]
                        }
                    })
                })
                .collect(),
            time,
            role: crate::render::ImageRole::Color,
        };
        let background_frame = crate::gpu_frame::GpuFrame::upload_image(
            &background,
            crate::precision::depth(&doc) as u8,
            crate::precision::hdr(&doc),
        )?;
        let mut legacy_doc = doc.clone();
        legacy_doc
            .required_features
            .retain(|feature| feature != "screen-refraction.v1");
        let legacy_layer = legacy_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .ok_or_else(|| crate::error("INVALID_DOCUMENT", &layer_id, "missing legacy cube"))?;
        let legacy_scene = super::render_gpu_frame_with_background_cancelable(
            &legacy_doc,
            &[legacy_layer],
            time,
            0,
            &background_frame,
            &|| false,
        )?;
        let mut legacy_canvas = crate::gpu_compositor::GpuCanvas::new(
            40,
            32,
            time,
            crate::precision::depth(&doc) as u8,
            crate::precision::hdr(&doc),
        )?;
        legacy_canvas.blend_frame(&background_frame, "normal", &|| false)?;
        legacy_canvas.blend_frame(&legacy_scene, "normal", &|| false)?;
        let legacy_gpu = legacy_canvas.finish()?.readback_image()?;
        assert!(legacy_gpu.pixels.iter().any(|pixel| pixel[3] > 0.0));
        let mut legacy_cpu = background.pixels.clone();
        super::composite_cpu(&legacy_doc, &[legacy_layer], time, &mut legacy_cpu, 0)?;
        let legacy_delta = legacy_gpu
            .pixels
            .iter()
            .zip(&legacy_cpu)
            .flat_map(|(gpu, cpu)| gpu.iter().zip(cpu).map(|(gpu, cpu)| (gpu - cpu).abs()))
            .fold(0.0f32, f32::max);
        let legacy_mean = legacy_gpu
            .pixels
            .iter()
            .zip(&legacy_cpu)
            .flat_map(|(gpu, cpu)| gpu.iter().zip(cpu).map(|(gpu, cpu)| (gpu - cpu).abs()))
            .sum::<f32>()
            / (legacy_gpu.pixels.len() * 4) as f32;
        eprintln!("transmission feature-off max_delta={legacy_delta} mean_delta={legacy_mean}");
        assert!(
            legacy_delta <= 3e-6,
            "feature-off resident scene max delta {legacy_delta}"
        );
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .ok_or_else(|| crate::error("INVALID_DOCUMENT", &layer_id, "missing cube"))?;
        let _ = super::take_cpu_transmission_background_pixels();
        crate::gpu_scene::set_scene_trace_pixel(0, 0);
        let actual_frame = super::render_gpu_frame_with_background_cancelable(
            &doc,
            &[layer],
            time,
            0,
            &background_frame,
            &|| false,
        )?;
        assert_eq!(super::take_cpu_transmission_background_pixels(), 0);
        let trace = crate::gpu_scene::take_scene_trace().expect("screen refraction trace returned");
        let scene_pixels = actual_frame.readback_image()?.pixels;
        let background_pixels = background_frame.readback_image()?.pixels;
        let mut canvas = crate::gpu_compositor::GpuCanvas::new(
            40,
            32,
            time,
            crate::precision::depth(&doc) as u8,
            crate::precision::hdr(&doc),
        )?;
        canvas.blend_frame(&background_frame, "normal", &|| false)?;
        canvas.blend_frame(&actual_frame, "normal", &|| false)?;
        let actual = canvas.finish()?.readback_image()?;
        let feature_ab_delta = actual
            .pixels
            .iter()
            .zip(&legacy_gpu.pixels)
            .flat_map(|(on, off)| on.iter().zip(off))
            .map(|(on, off)| (on - off).abs())
            .fold(0.0f32, f32::max);
        eprintln!("direct-transmission feature_ab_max_delta={feature_ab_delta}");
        assert!(
            feature_ab_delta > 1e-5,
            "screen-refraction feature had no effect on nonuniform direct background"
        );
        let mut expected = background.pixels.clone();
        super::composite_cpu(&doc, &[layer], time, &mut expected, 0)?;
        let (max_index, max_channel, max_gpu, max_cpu, max_delta) = actual
            .pixels
            .iter()
            .zip(&expected)
            .enumerate()
            .flat_map(|(index, (gpu, cpu))| {
                gpu.iter()
                    .zip(cpu)
                    .enumerate()
                    .map(move |(channel, (gpu, cpu))| {
                        (index, channel, *gpu, *cpu, (gpu - cpu).abs())
                    })
            })
            .max_by(|left, right| left.4.total_cmp(&right.4))
            .unwrap();
        let mean_delta = actual
            .pixels
            .iter()
            .zip(&expected)
            .flat_map(|(gpu, cpu)| gpu.iter().zip(cpu).map(|(gpu, cpu)| (gpu - cpu).abs()))
            .sum::<f32>()
            / (actual.pixels.len() * 4) as f32;
        let trace_float = |index: usize| f32::from_bits(trace[index]);
        eprintln!(
            "transmission feature-on max_delta={max_delta} mean_delta={mean_delta}; trace position={:?} normal={:?} sampled_background={:?} alpha={}",
            [trace_float(8), trace_float(9), trace_float(10)],
            [trace_float(14), trace_float(15), trace_float(16)],
            [143, 144, 145].map(trace_float),
            trace_float(146),
        );
        assert!(
            max_delta <= 3e-6,
            "resident transmission CPU scene max delta {max_delta} at ({},{}), channel {max_channel}: GPU {max_gpu}, CPU {max_cpu}; GPU background {:?}, GPU scene {:?}",
            max_index % 40,
            max_index / 40,
            background_pixels[max_index],
            scene_pixels[max_index],
        );
        let changed_pixels = actual
            .pixels
            .iter()
            .zip(&background.pixels)
            .filter(|(actual, base)| {
                actual
                    .iter()
                    .zip(base.iter())
                    .any(|(actual, base)| (actual - base).abs() > 1e-4)
            })
            .count();
        assert!(
            changed_pixels > 0,
            "transmission scene produced no visible geometry"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; exercises resident refraction through interleaved Timeline scene groups"]
    fn native_timeline_transmission_survives_interleaved_groups_and_delayed_readback(
    ) -> crate::Result<()> {
        use crate::{document::Time, editor, lighting, primitives, render};

        let time = Time::new(0, 1)?;
        let mut violations = Vec::new();
        for bpc in [8, 16, 32] {
            let mut feature_outputs = Vec::new();
            for screen_refraction in [false, true] {
                let mut doc = editor::blank();
                doc.composition_mut().width = 40;
                doc.composition_mut().height = 32;

                let (doc, first_cube) = primitives::add(&doc, "cube")?;
                let middle_source = format!("transmission-middle-left-{bpc}");
                let mut with_middle = doc;
                with_middle.assets.push(crate::document::ProjectItem {
                    path_geometry: None,
                    primitive: None,
                    shape: None,
                    path: None,
                    duration: None,
                    id: middle_source.clone(),
                    name: "Fractional timeline interlude".into(),
                    kind: "solid".into(),
                    size: [40.0, 32.0],
                    color_linear: [0.08, 0.62, 0.24, 0.42],
                });
                let right_source = format!("transmission-middle-right-{bpc}");
                with_middle.assets.push(crate::document::ProjectItem {
                    path_geometry: None,
                    primitive: None,
                    shape: None,
                    path: None,
                    duration: None,
                    id: right_source.clone(),
                    name: "Second fractional interlude color".into(),
                    kind: "solid".into(),
                    size: [20.0, 32.0],
                    color_linear: [0.64, 0.06, 0.38, 0.56],
                });
                let (_, crate::session::Command::ReplaceDocument { document }) =
                    editor::instance(&with_middle, &middle_source)?
                else {
                    unreachable!()
                };
                let (_, crate::session::Command::ReplaceDocument { document }) =
                    editor::instance(&document, &right_source)?
                else {
                    unreachable!()
                };
                let mut doc = document;
                let middle_layers = doc
                    .composition()
                    .layers
                    .iter()
                    .filter(|layer| {
                        layer.source.as_deref() == Some(middle_source.as_str())
                            || layer.source.as_deref() == Some(right_source.as_str())
                    })
                    .map(|layer| layer.id.clone())
                    .collect::<Vec<_>>();
                let middle_layer = middle_layers[0].clone();
                let right_layer = middle_layers[1].clone();
                let (next, second_cube) = primitives::add(&doc, "cube")?;
                doc = next;
                doc = crate::scene3d::add_camera(&doc)?.0;

                doc.composition_mut().width = 40;
                doc.composition_mut().height = 32;
                crate::precision::set(&mut doc, bpc)?;
                let base_layer = doc
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == "solid-blue")
                    .map(|layer| layer.id.clone())
                    .unwrap();
                for (layer_id, ior, position) in [
                    (&first_cube, 1.0, [20.0, 16.0, 0.0]),
                    (&second_cube, 2.7, [22.0, 16.0, 0.0]),
                ] {
                    let mut surface = lighting::surface(&doc, layer_id).unwrap();
                    surface.enabled = true;
                    surface.transmission = 0.9;
                    surface.ior = ior;
                    lighting::set(&mut doc, layer_id, surface, Default::default())?;
                    let layer = doc
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|layer| &layer.id == layer_id)
                        .unwrap();
                    layer.object_transform.as_mut().unwrap().position = position;
                }
                if screen_refraction {
                    editor::feature(&mut doc, "screen-refraction.v1");
                } else {
                    doc.required_features
                        .retain(|feature| feature != "screen-refraction.v1");
                }
                let middle = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == middle_layer)
                    .unwrap();
                middle.position = [0.0, 0.0];
                middle.size = [20.0, 32.0];
                middle.opacity = 0.42;
                middle.blend = "normal".into();
                middle.effects.clear();
                let middle = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == right_layer)
                    .unwrap();
                middle.position = [20.0, 0.0];
                middle.size = [20.0, 32.0];
                middle.opacity = 0.56;
                middle.blend = "normal".into();
                middle.effects.clear();
                if let Some(base) = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == base_layer)
                {
                    base.size = [40.0, 32.0];
                    base.position = [0.0, 0.0];
                }
                let mut ordered = doc
                    .composition()
                    .layers
                    .iter()
                    .filter(|layer| layer.camera.is_some() || layer.light.is_some())
                    .map(|layer| layer.id.clone())
                    .collect::<Vec<_>>();
                ordered.extend([
                    base_layer,
                    first_cube.clone(),
                    middle_layer,
                    right_layer,
                    second_cube.clone(),
                ]);
                doc.composition_mut().layer_order = ordered;
                doc.validate()?;
                assert_eq!(
                    doc.required_features
                        .iter()
                        .any(|feature| feature == "screen-refraction.v1"),
                    screen_refraction
                );
                for layer_id in [&first_cube, &second_cube] {
                    let material = lighting::surface(&doc, layer_id).unwrap();
                    assert!(material.enabled && material.transmission > 0.0);
                }

                super::take_cpu_transmission_background_pixels();
                if screen_refraction {
                    crate::gpu_scene::set_scene_trace_pixel(20, 16);
                }
                let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)?;
                assert_eq!(super::take_cpu_transmission_background_pixels(), 0);
                if screen_refraction {
                    let trace = crate::gpu_scene::take_scene_trace()
                        .expect("Timeline scene should trace screen-refraction source data");
                    let channel = |index: usize| f32::from_bits(trace[index]);
                    eprintln!(
                        "timeline-transmission sample bpc={bpc} background={:?} alpha={} position={:?} normal={:?}",
                        [143, 144, 145].map(channel),
                        channel(146),
                        [8, 9, 10].map(channel),
                        [14, 15, 16].map(channel),
                    );
                }
                // Deliberately postpone readback until both scene groups and the
                // intervening 2D blend have been submitted to the shared queue.
                let actual = actual.readback_image()?;
                let expected = render::at_time(&doc, time)?;
                let (max_delta, mean_delta, max_code_delta, max_sample) = actual
                    .pixels
                    .iter()
                    .zip(&expected.pixels)
                    .enumerate()
                    .flat_map(|(index, (gpu, cpu))| {
                        gpu.iter()
                            .zip(cpu)
                            .enumerate()
                            .map(move |(channel, (a, b))| {
                                let levels = if bpc == 8 {
                                    255.0
                                } else if bpc == 16 {
                                    65535.0
                                } else {
                                    1.0
                                };
                                (
                                    (a - b).abs(),
                                    ((a * levels).round() - (b * levels).round()).abs(),
                                    (index, channel, *a, *b),
                                )
                            })
                    })
                    .fold(
                        (0.0f32, 0.0f64, 0.0f32, (0, 0, 0.0, 0.0)),
                        |(max, sum, max_code, max_sample), (delta, code_delta, sample)| {
                            (
                                max.max(delta),
                                sum + f64::from(delta),
                                max_code.max(code_delta),
                                if delta > max { sample } else { max_sample },
                            )
                        },
                    );
                let mean_delta = mean_delta / (actual.pixels.len() * 4) as f64;
                eprintln!(
                    "timeline-transmission bpc={bpc} feature={screen_refraction} max_delta={max_delta} mean_delta={mean_delta} max_code_delta={max_code_delta} max_pixel=({},{}):channel{} gpu={} cpu={} hdr={}",
                    max_sample.0 % 40,
                    max_sample.0 / 40,
                    max_sample.1,
                    max_sample.2,
                    max_sample.3,
                    crate::precision::hdr(&doc)
                );
                if bpc == 32 {
                    if max_delta > 3e-6 {
                        violations.push(format!(
                            "32-bit feature={screen_refraction} delta {max_delta}"
                        ));
                    }
                } else {
                    if max_code_delta > 1.0 {
                        violations.push(format!(
                            "{bpc}-bit feature={screen_refraction} code delta {max_code_delta}"
                        ));
                    }
                }
                assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
                assert!(actual.pixels.iter().all(|pixel| {
                    pixel.iter().all(|channel| channel.is_finite())
                        && (pixel[3] != 0.0
                            || pixel[..3].iter().all(|channel| channel.abs() <= 3e-6))
                }));
                feature_outputs.push(actual.pixels);
            }
            let feature_delta = feature_outputs[0]
                .iter()
                .zip(&feature_outputs[1])
                .flat_map(|(off, on)| off.iter().zip(on))
                .map(|(off, on)| (off - on).abs())
                .fold(0.0f32, f32::max);
            eprintln!("timeline-transmission bpc={bpc} feature_ab_max_delta={feature_delta}");
            if feature_delta <= 1e-5 {
                violations.push(format!("{bpc}-bit feature A/B delta {feature_delta}"));
            }
        }
        assert!(
            violations.is_empty(),
            "Timeline transmission acceptance violations: {violations:?}"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; checks nested 2D Roto, mask, effect, and timing on a 3D source plane"]
    fn native_nested_roto_composition_plane_matches_cpu_source_oracle() {
        let _runtime_guard = crate::plugin_api::external_runtime_test_guard();
        use crate::document::{LayerTiming, Time};
        use crate::{editor, primitives, render};
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-nested-roto-plane-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let plugin_source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/external-builtin-blur");
        let plugin_root = root.join("plugins");
        let plugin_dir = plugin_root.join("blur");
        let empty_plugin_root = root.join("empty-plugins");
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::create_dir(&empty_plugin_root).unwrap();
        std::fs::copy(
            plugin_source.join(crate::plugin_api::MANIFEST_FILE),
            plugin_dir.join(crate::plugin_api::MANIFEST_FILE),
        )
        .unwrap();
        std::fs::copy(
            plugin_source.join("blur.wgsl"),
            plugin_dir.join("blur.wgsl"),
        )
        .unwrap();
        crate::plugin_api::configure_external_effects(
            &plugin_root,
            std::collections::BTreeSet::from(["com.aetherflow.builtin.blur".into()]),
        )
        .unwrap();
        let source_path = root.join("source.png");
        let alpha_path = root.join("alpha.png");
        let segmentation_path = root.join("segmentation.png");
        image::RgbaImage::from_fn(8, 8, |x, y| {
            image::Rgba([
                40 + (x * 20) as u8,
                30 + (y * 18) as u8,
                220 - (x * 12) as u8,
                255,
            ])
        })
        .save(&source_path)
        .unwrap();
        image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_fn(8, 8, |x, _| {
            image::Luma([if x < 4 { 16_384 } else { 65_535 }])
        })
        .save(&alpha_path)
        .unwrap();
        image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_fn(8, 8, |_, y| {
            image::Luma([if y < 4 { 20_000 } else { 60_000 }])
        })
        .save(&segmentation_path)
        .unwrap();

        let mut base = editor::blank();
        base.composition_mut().width = 64;
        base.composition_mut().height = 48;
        base.composition_mut().duration = Time::new(2, 1).unwrap();
        let (mut doc, plane_id) = primitives::add(&base, "cube").unwrap();
        doc = crate::scene3d::add_camera(&doc).unwrap().0;

        let image_template = doc
            .assets
            .iter()
            .find(|asset| asset.kind == "mesh")
            .unwrap()
            .clone();
        let mut source_item = image_template.clone();
        source_item.id = "nested-roto-source-image".into();
        source_item.name = "Nested Roto source".into();
        source_item.kind = "image".into();
        source_item.primitive = None;
        source_item.path = Some(source_path.to_string_lossy().into_owned());
        source_item.size = [8., 8.];
        let mut alpha_item = source_item.clone();
        alpha_item.id = "nested-roto-alpha".into();
        alpha_item.name = "Nested Roto alpha".into();
        alpha_item.path = Some(alpha_path.to_string_lossy().into_owned());
        let mut segmentation_item = source_item.clone();
        segmentation_item.id = "nested-roto-segmentation".into();
        segmentation_item.name = "Nested Roto segmentation".into();
        segmentation_item.path = Some(segmentation_path.to_string_lossy().into_owned());
        doc.assets
            .extend([source_item.clone(), alpha_item, segmentation_item]);
        crate::editor::feature(&mut doc, "media-sources.v1");
        crate::editor::feature(&mut doc, "project-items.v1");

        let mut child = editor::blank().composition().clone();
        child.id = "nested-roto-source-comp".into();
        child.name = "Nested Roto source".into();
        child.width = 8;
        child.height = 8;
        child.duration = Time::new(2, 1).unwrap();
        child.layers[0].id = "nested-roto-child-layer".into();
        let child_layer_id = child.layers[0].id.clone();
        child.layers[0].source = Some(source_item.id.clone());
        child.layers[0].size = [8., 8.];
        child.layers[0].position = [0., 0.];
        child.layers[0].opacity = 0.7;
        child.layers[0].timing = Some(LayerTiming {
            start: Time::new(1, 8).unwrap(),
            in_point: Time::new(0, 1).unwrap(),
            out_point: Time::new(2, 1).unwrap(),
        });
        child.layers[0].masks.push(crate::document::Mask {
            id: None,
            name: None,
            shape: crate::document::Shape {
                kind: "ellipse".into(),
                points: vec![[0.5, 0.5], [7.5, 7.5]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.9,
            feather: 0.5,
            expansion: 0.,
        });
        let mut blur = crate::effects::default_effect("blur");
        blur.amount = 0.5;
        child.layers[0].effects.push(blur);
        child.layer_order = vec![child_layer_id.clone()];
        doc.compositions.push(child);
        crate::editor::feature(&mut doc, "composition-instances.v1");

        // At parent t=7/8, the plane's 1/2s start maps to child t=3/8;
        // the nested layer's 1/8s start then selects its 1/4s source time.
        // Roto frame numbers follow the child composition clock (frame 9).
        let child_composition_time = Time::new(3, 8).unwrap();
        let child_source_time = Time::new(1, 4).unwrap();
        let mut child_context = doc.clone();
        child_context.active_composition = Some("nested-roto-source-comp".into());
        let mut roto = crate::roto::new(&child_context, &child_layer_id, 9).unwrap();
        roto.first = 9;
        roto.last = 9;
        roto.seed = 9;
        let (_, identity) = crate::media::analysis_frame(&source_item, child_source_time).unwrap();
        roto.frames.push(crate::roto::Frame {
            frame: 9,
            identity,
            alpha: "nested-roto-alpha".into(),
            segmentation: "nested-roto-segmentation".into(),
            alpha_hash: crate::roto::hash(&alpha_path).unwrap(),
            segmentation_hash: crate::roto::hash(&segmentation_path).unwrap(),
            size: [8, 8],
            revision: roto.revision,
            frozen: true,
            absent: false,
        });
        crate::roto::store(&mut doc, &[roto]).unwrap();

        let composition_id = doc.composition().id.clone();
        let camera_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.camera.is_some())
            .unwrap()
            .id
            .clone();
        doc.composition_mut()
            .layers
            .retain(|layer| layer.id == plane_id || layer.id == camera_id);
        doc.composition_mut().layer_order = vec![camera_id, plane_id.clone()];
        doc.active_composition = Some(composition_id.clone());
        crate::editor::feature(&mut doc, "layer-timing.v1");
        {
            let plane = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == plane_id)
                .unwrap();
            plane.kind = "solid".into();
            plane.source = Some("nested-roto-source-comp".into());
            plane.size = [16., 16.];
            plane.opacity = 0.6;
            plane.timing = Some(LayerTiming {
                start: Time::new(1, 2).unwrap(),
                in_point: Time::new(0, 1).unwrap(),
                out_point: Time::new(2, 1).unwrap(),
            });
            plane.masks.push(crate::document::Mask {
                id: None,
                name: None,
                shape: crate::document::Shape {
                    kind: "ellipse".into(),
                    points: vec![[1., 1.], [15., 15.]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 0.85,
                feather: 0.4,
                expansion: 0.,
            });
            let mut plane_blur = crate::effects::default_effect("blur");
            plane_blur.amount = 1.0;
            plane.effects.push(plane_blur);
            let object = plane.object_transform.as_mut().unwrap();
            object.position = [32., 24., 0.];
            object.rotation = [0.; 3];
            object.scale = [1.; 3];
        }
        crate::editor::feature(&mut doc, "scene-3d.v1");
        crate::editor::feature(&mut doc, "object-transform-3d.v1");
        crate::editor::feature(&mut doc, "shape-masks.v1");

        // Retain a valid authored parent/child link across local source
        // preparation. The hidden child still makes the plane a live 3D
        // parent whose world transform is consumed by another authored layer.
        let (mut doc, child_3d_id) = primitives::add(&doc, "cube").unwrap();
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == child_3d_id)
            .unwrap()
            .visible = false;
        doc = crate::parenting3d::assign(
            &doc,
            &child_3d_id,
            Some(&plane_id),
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        {
            let parent_plane = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == plane_id)
                .unwrap();
            parent_plane.object_transform.as_mut().unwrap().position[0] += 2.;
        }
        let (mut doc, light_id) =
            crate::scene_lights::create(&doc, crate::scene_lights::Kind::Directional).unwrap();
        let passthrough_graph = || {
            let mut graph = crate::node_graph::Graph::default();
            let stack = crate::node_graph::new_node(&graph, "composition_stack");
            let stack_id = stack.id.clone();
            graph.nodes.push(stack);
            let mut output = crate::node_graph::new_node(&graph, "output");
            output.source = Some(stack_id);
            graph.nodes.push(output);
            graph.enabled = true;
            graph
        };
        crate::node_graph::store_for_composition(&mut doc, &composition_id, &passthrough_graph());
        crate::node_graph::store_for_composition(
            &mut doc,
            "nested-roto-source-comp",
            &passthrough_graph(),
        );
        doc.validate().unwrap();
        assert!(crate::node_graph::active(&doc));
        assert!(
            crate::node_graph::get_for_composition(&doc, "nested-roto-source-comp")
                .is_some_and(|graph| graph.enabled)
        );
        assert!(doc
            .composition()
            .layers
            .iter()
            .any(|layer| layer.camera.is_some()));
        assert!(doc
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == light_id));
        assert!(crate::parenting3d::link(&doc, &child_3d_id)
            .is_some_and(|link| link.parent.as_deref() == Some(plane_id.as_str())));

        let time = Time::new(7, 8).unwrap();
        let mut child_cpu_doc = doc.clone();
        child_cpu_doc.active_composition = Some("nested-roto-source-comp".into());
        let child_layer = child_cpu_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == child_layer_id)
            .unwrap();
        let (roto_frame, roto_finish) = crate::roto::layer_matte_frame(
            &child_cpu_doc,
            child_layer,
            child_composition_time,
            false,
        )
        .unwrap()
        .expect("nested child frame must resolve the frozen Roto matte");
        let cpu_matte = crate::roto::load(&child_cpu_doc, &roto_frame, &roto_finish).unwrap();
        assert!(cpu_matte.alpha.iter().any(|alpha| *alpha < 0.5));
        let child_cpu = render::at_time_inner(&child_cpu_doc, child_composition_time, 1).unwrap();
        let mut child_without_roto = child_cpu_doc.clone();
        child_without_roto.extensions.remove(crate::roto::EXT);
        child_without_roto
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == child_layer_id)
            .unwrap()
            .effects
            .retain(|effect| effect.kind != "roto_brush");
        let child_without_roto =
            render::at_time_inner(&child_without_roto, child_composition_time, 1).unwrap();
        let roto_delta = child_cpu
            .pixels
            .iter()
            .zip(&child_without_roto.pixels)
            .map(|(with_roto, without_roto)| (with_roto[3] - without_roto[3]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            roto_delta > 0.05,
            "CPU child source omitted its Roto matte: {roto_delta}"
        );
        let mut cpu_plane = vec![[0.; 4]; 64 * 48];
        let plane_layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == plane_id)
            .unwrap();
        crate::scene3d::composite_cpu(&doc, &[plane_layer], time, &mut cpu_plane, 0).unwrap();
        let mut plane_without_blur_doc = doc.clone();
        plane_without_blur_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == plane_id)
            .unwrap()
            .effects
            .retain(|effect| effect.kind != "blur");
        let plane_without_blur_layer = plane_without_blur_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == plane_id)
            .unwrap();
        let mut plane_without_blur = vec![[0.; 4]; 64 * 48];
        crate::scene3d::composite_cpu(
            &plane_without_blur_doc,
            &[plane_without_blur_layer],
            time,
            &mut plane_without_blur,
            0,
        )
        .unwrap();
        let plane_blur_delta = cpu_plane
            .iter()
            .zip(&plane_without_blur)
            .map(|(with_blur, without_blur)| {
                (0..4)
                    .map(|channel| (with_blur[channel] - without_blur[channel]).abs())
                    .fold(0.0f32, f32::max)
            })
            .fold(0.0f32, f32::max);
        assert!(
            plane_blur_delta > 0.002,
            "consumer plane blur was a no-op: max delta {plane_blur_delta}"
        );
        let mut background_doc = doc.clone();
        background_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == plane_id)
            .unwrap()
            .visible = false;
        let cpu_background = render::at_time_inner(&background_doc, time, 0).unwrap();
        assert!(crate::roto::cpu_finish_reference_calls() > 0);
        let cpu_pixel_work = crate::media::cpu_image_raster_pixel_counters();
        assert!(cpu_pixel_work.channel_conversion_pixels > 0);
        let cpu_path_work = render::cpu_pixel_path_counters();
        assert!(cpu_path_work.reference_render_calls > 0);
        let expected: Vec<[f32; 4]> = cpu_plane
            .iter()
            .zip(&cpu_background.pixels)
            .map(|(plane, background)| {
                let keep = 1. - plane[3];
                [
                    plane[0] + background[0] * keep,
                    plane[1] + background[1] * keep,
                    plane[2] + background[2] * keep,
                    plane[3] + background[3] * keep,
                ]
            })
            .collect();
        render::reset_cpu_pixel_path_counters();
        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::mesh_texture::reset_cpu_texture_pixel_work();
        crate::roto::reset_cpu_finish_reference_calls();
        let original_document = serde_json::to_vec(&doc).unwrap();
        let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
            .expect("nested 2D Roto source must render on the resident plane path")
            .readback_image()
            .unwrap();
        assert_eq!(serde_json::to_vec(&doc).unwrap(), original_document);
        assert_eq!((actual.width, actual.height, actual.time), (64, 48, time));
        assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.05));
        let mut max_delta = 0.0f32;
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected).enumerate() {
            for channel in 0..4 {
                let delta = (actual[channel] - expected[channel]).abs();
                max_delta = max_delta.max(delta);
                assert!(
                    delta < 0.012,
                    "pixel {index}, channel {channel}: GPU {} != CPU {} (delta {delta})",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        assert!(max_delta < 0.012, "full-scene parity max delta {max_delta}");
        assert_eq!(
            crate::render::cpu_pixel_path_counters(),
            crate::render::CpuPixelPathCounters::default()
        );
        let pixel_work = crate::media::cpu_image_raster_pixel_counters();
        assert_eq!(pixel_work.thumbnail_pixels, 0);
        assert_eq!(pixel_work.channel_conversion_pixels, 0);
        assert_eq!(crate::mesh_texture::cpu_texture_pixel_work(), 0);
        assert_eq!(crate::roto::cpu_finish_reference_calls(), 0);
        crate::plugin_api::configure_external_effects(&empty_plugin_root, Default::default())
            .unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires native GPU; exercises resident refraction through interleaved Timeline scene groups"]
    fn native_timeline_transmission_preserves_separated_groups_regression() -> crate::Result<()> {
        use crate::{document::Time, editor, lighting, primitives, render};

        let time = Time::new(0, 1)?;
        let mut violations = Vec::new();
        for bpc in [8, 16, 32] {
            let mut feature_outputs = Vec::new();
            for screen_refraction in [false, true] {
                let mut doc = editor::blank();
                doc.composition_mut().width = 40;
                doc.composition_mut().height = 32;

                let (doc, first_cube) = primitives::add(&doc, "cube")?;
                let middle_source = format!("transmission-middle-{bpc}");
                let mut with_middle = doc;
                with_middle.assets.push(crate::document::ProjectItem {
                    path_geometry: None,
                    primitive: None,
                    shape: None,
                    path: None,
                    duration: None,
                    id: middle_source.clone(),
                    name: "Fractional timeline interlude".into(),
                    kind: "solid".into(),
                    size: [40.0, 32.0],
                    color_linear: [0.08, 0.62, 0.24, 0.42],
                });
                let (_, crate::session::Command::ReplaceDocument { document }) =
                    editor::instance(&with_middle, &middle_source)?
                else {
                    unreachable!()
                };
                let mut doc = document;
                let middle_layer = doc.composition().layers.last().unwrap().id.clone();
                let (next, second_cube) = primitives::add(&doc, "cube")?;
                doc = next;
                doc = crate::scene3d::add_camera(&doc)?.0;

                doc.composition_mut().width = 40;
                doc.composition_mut().height = 32;
                crate::precision::set(&mut doc, bpc)?;

                let base_layer = doc
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == "solid-blue")
                    .map(|layer| layer.id.clone())
                    .unwrap();
                for (layer_id, ior, position) in [
                    (&first_cube, 1.0, [13.0, 16.0, 0.0]),
                    (&second_cube, 2.7, [27.0, 16.0, 0.0]),
                ] {
                    let mut surface = lighting::surface(&doc, layer_id).unwrap();
                    surface.enabled = true;
                    surface.transmission = 0.9;
                    surface.ior = ior;
                    lighting::set(&mut doc, layer_id, surface, Default::default())?;
                    let layer = doc
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|layer| &layer.id == layer_id)
                        .unwrap();
                    layer.size = [20.0, 20.0];
                    layer.object_transform.as_mut().unwrap().position = position;
                }
                if screen_refraction {
                    editor::feature(&mut doc, "screen-refraction.v1");
                } else {
                    doc.required_features
                        .retain(|feature| feature != "screen-refraction.v1");
                }
                let middle = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == middle_layer)
                    .unwrap();
                middle.position = [0.0, 0.0];
                middle.size = [40.0, 32.0];
                middle.opacity = 0.42;
                middle.blend = "normal".into();
                middle.effects.clear();
                if let Some(base) = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == base_layer)
                {
                    base.size = [40.0, 32.0];
                    base.position = [0.0, 0.0];
                }
                let mut ordered = doc
                    .composition()
                    .layers
                    .iter()
                    .filter(|layer| layer.camera.is_some() || layer.light.is_some())
                    .map(|layer| layer.id.clone())
                    .collect::<Vec<_>>();
                ordered.extend([
                    base_layer,
                    first_cube.clone(),
                    middle_layer.clone(),
                    second_cube.clone(),
                ]);
                doc.composition_mut().layer_order = ordered;
                doc.validate()?;

                super::take_cpu_transmission_background_pixels();
                if screen_refraction && bpc == 32 {
                    crate::gpu_scene::set_scene_trace_pixel(19, 11);
                }
                let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)?;
                if screen_refraction && bpc == 32 {
                    let trace = crate::gpu_scene::take_scene_trace()
                        .expect("separated Timeline scene sample trace returned");
                    for sample in 0..64 {
                        let base = sample * crate::gpu_scene::SCENE_TRACE_WORDS_PER_SAMPLE;
                        if trace[base + 151] as usize != sample || trace[base + 97] == 0 {
                            continue;
                        }
                        let value = |index: usize| f32::from_bits(trace[base + index]);
                        let sample_count = trace[base + 150] as usize;
                        let offset = match sample_count {
                            4 => [
                                0.25 + 0.5 * (sample % 2) as f32,
                                0.25 + 0.5 * (sample / 2) as f32,
                            ],
                            16 => [
                                0.125 + 0.25 * (sample % 4) as f32,
                                0.125 + 0.25 * (sample / 4) as f32,
                            ],
                            64 => [
                                0.0625 + 0.125 * (sample % 8) as f32,
                                0.0625 + 0.125 * (sample / 8) as f32,
                            ],
                            _ => [0.5, 0.5],
                        };
                        eprintln!(
                            "separated-transmission GPU sample={} triangle={} depth={} screen_point={:?} world_point={:?} lighting_normal={:?} refraction_normal={:?} ior={} sampled_background={:?}",
                            sample,
                            trace[base + 2],
                            value(7),
                            [19.0 + offset[0], 11.0 + offset[1]],
                            [8, 9, 10].map(value),
                            [14, 15, 16].map(value),
                            [147, 148, 149].map(value),
                            value(36),
                            [143, 144, 145, 146].map(value),
                        );
                    }
                }
                assert_eq!(super::take_cpu_transmission_background_pixels(), 0);
                // Deliberately postpone readback until both scene groups and the
                // intervening 2D blend have been submitted to the shared queue.
                let actual = actual.readback_image()?;
                if screen_refraction && bpc == 32 {
                    super::set_cpu_transmission_trace_pixel(19, 11);
                }
                let expected = render::at_time(&doc, time)?;
                if screen_refraction && bpc == 32 {
                    let cpu_trace = super::take_cpu_transmission_trace();
                    for record in cpu_trace
                        .iter()
                        .filter(|record| record.layer_id == second_cube)
                    {
                        eprintln!(
                            "separated-transmission CPU sample={} face={} depth={} screen={:?} normal={:?} ior={} sample_position={:?} sampled_background={:?} transmitted={:?}",
                            record.sample,
                            record.face_index,
                            record.depth,
                            record.screen_point,
                            record.normal,
                            record.ior,
                            record.sample_position,
                            record.sampled_background,
                            record.transmitted_rgb,
                        );
                    }
                    let sample_index = 11 * 40 + 19;
                    let render_stage = |label: &str, hidden: &[String]| -> crate::Result<()> {
                        let mut stage_doc = doc.clone();
                        for layer in &mut stage_doc.composition_mut().layers {
                            if hidden.iter().any(|id| id == &layer.id) {
                                layer.opacity = 0.0;
                            }
                        }
                        let _ = super::take_cpu_transmission_background_pixels();
                        crate::gpu_scene::set_scene_trace_pixel(19, 11);
                        let stage_gpu_frame =
                            render::at_time_gpu_cancelable(&stage_doc, time, &|| false)?;
                        let trace = crate::gpu_scene::take_scene_trace()
                            .expect("intermediate Timeline scene trace returned");
                        assert_eq!(super::take_cpu_transmission_background_pixels(), 0);
                        let stage_gpu = stage_gpu_frame.readback_image()?;
                        let stage_cpu = render::at_time(&stage_doc, time)?;
                        let max_delta = stage_gpu
                            .pixels
                            .iter()
                            .zip(&stage_cpu.pixels)
                            .flat_map(|(gpu, cpu)| gpu.iter().zip(cpu).map(|(a, b)| (a - b).abs()))
                            .fold(0.0f32, f32::max);
                        let channel = |index: usize| f32::from_bits(trace[index]);
                        eprintln!(
                            "separated-transmission stage={label} bpc=32 max_delta={max_delta} gpu_pixel={:?} cpu_pixel={:?} trace_background={:?} alpha={} position={:?} normal={:?}",
                            stage_gpu.pixels[sample_index],
                            stage_cpu.pixels[sample_index],
                            [143, 144, 145].map(channel),
                            channel(146),
                            [8, 9, 10].map(channel),
                            [14, 15, 16].map(channel),
                        );
                        Ok(())
                    };
                    render_stage(
                        "first-group-before-interlude",
                        &[middle_layer.clone(), second_cube.clone()],
                    )?;
                    render_stage(
                        "after-interlude-before-second-group",
                        std::slice::from_ref(&second_cube),
                    )?;
                    render_stage(
                        "second-group-without-first-group",
                        std::slice::from_ref(&first_cube),
                    )?;
                }
                let (max_delta, mean_delta, max_code_delta, max_sample) = actual
                    .pixels
                    .iter()
                    .zip(&expected.pixels)
                    .enumerate()
                    .flat_map(|(index, (gpu, cpu))| {
                        gpu.iter()
                            .zip(cpu)
                            .enumerate()
                            .map(move |(channel, (a, b))| {
                                let levels = if bpc == 8 {
                                    255.0
                                } else if bpc == 16 {
                                    65535.0
                                } else {
                                    1.0
                                };
                                (
                                    (a - b).abs(),
                                    ((a * levels).round() - (b * levels).round()).abs(),
                                    (index, channel, *a, *b),
                                )
                            })
                    })
                    .fold(
                        (0.0f32, 0.0f64, 0.0f32, (0, 0, 0.0, 0.0)),
                        |(max, sum, max_code, max_sample), (delta, code_delta, sample)| {
                            (
                                max.max(delta),
                                sum + f64::from(delta),
                                max_code.max(code_delta),
                                if delta > max { sample } else { max_sample },
                            )
                        },
                    );
                let mean_delta = mean_delta / (actual.pixels.len() * 4) as f64;
                eprintln!(
                    "timeline-transmission bpc={bpc} feature={screen_refraction} max_delta={max_delta} mean_delta={mean_delta} max_code_delta={max_code_delta} max_pixel=({},{}):channel{} gpu={} cpu={} hdr={}",
                    max_sample.0 % 40,
                    max_sample.0 / 40,
                    max_sample.1,
                    max_sample.2,
                    max_sample.3,
                    crate::precision::hdr(&doc)
                );
                if bpc == 32 {
                    if max_delta > 3e-6 {
                        violations.push(format!(
                            "32-bit feature={screen_refraction} delta {max_delta}"
                        ));
                    }
                } else {
                    if max_code_delta > 1.0 {
                        violations.push(format!(
                            "{bpc}-bit feature={screen_refraction} code delta {max_code_delta}"
                        ));
                    }
                }
                assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
                assert!(actual.pixels.iter().all(|pixel| {
                    pixel.iter().all(|channel| channel.is_finite())
                        && (pixel[3] != 0.0
                            || pixel[..3].iter().all(|channel| channel.abs() <= 3e-6))
                }));
                feature_outputs.push(actual.pixels);
            }
            let feature_delta = feature_outputs[0]
                .iter()
                .zip(&feature_outputs[1])
                .flat_map(|(off, on)| off.iter().zip(on))
                .map(|(off, on)| (off - on).abs())
                .fold(0.0f32, f32::max);
            eprintln!("timeline-transmission bpc={bpc} feature_ab_max_delta={feature_delta}");
            if feature_delta <= 1e-5 {
                violations.push(format!("{bpc}-bit feature A/B delta {feature_delta}"));
            }
        }
        assert!(
            violations.is_empty(),
            "Timeline transmission acceptance violations: {violations:?}"
        );
        Ok(())
    }

    #[test]
    fn screen_refraction_is_bounded_and_respects_surface_orientation() {
        let background = vec![
            [0., 0., 0., 1.],
            [1., 0., 0., 1.],
            [0., 1., 0., 1.],
            [0., 0., 1., 1.],
        ];
        let flat = screen_refraction(&background, 2, 2, 0., 0., [0., 0., 1.], 1.5).unwrap();
        assert_eq!(flat, [0., 0., 0.]);
        let bent = screen_refraction(&background, 2, 2, 0.5, 0., [1., 0., 0.], 1.01).unwrap();
        assert!(bent[0] > 0. && bent[0] < 1.);
        assert!(bent
            .iter()
            .all(|value| value.is_finite() && (0. ..=1.).contains(value)));
        assert!(screen_refraction(&[[0.; 4]], 1, 1, 0., 0., [1., 0., 0.], 1.5).is_none());
    }

    #[test]
    #[ignore = "requires native GPU; checks Source::None unlit solid color, alpha, and Surface controls"]
    fn native_unlit_source_none_solid_preserves_authored_color_and_alpha() -> crate::Result<()> {
        use crate::{document::Time, editor, lighting, render, scene3d};

        let time = Time::new(0, 1)?;
        let expected_rgb = [0.2f32, 0.4, 0.8];
        for source_alpha in [0.0f64, 0.4, 1.0] {
            let mut doc = editor::blank();
            doc.composition_mut().width = 40;
            doc.composition_mut().height = 32;
            let blank_background = render::at_time(&doc, time)?;
            doc.assets.push(crate::document::ProjectItem {
                path_geometry: None,
                primitive: None,
                shape: None,
                path: None,
                duration: None,
                id: "source-none-solid-color-alpha".into(),
                name: "Source-less solid color and alpha".into(),
                kind: "solid".into(),
                size: [24.0, 16.0],
                color_linear: [0.2, 0.4, 0.8, source_alpha],
            });
            let (_, crate::session::Command::ReplaceDocument { document }) =
                editor::instance(&doc, "source-none-solid-color-alpha")?
            else {
                unreachable!()
            };
            doc = document;
            let layer_id = doc.composition().layers.last().unwrap().id.clone();
            let layer = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            layer.source = None;
            layer.opacity = 0.5;
            doc.validate()?;
            let two_d = render::at_time(&doc, time)?;
            let center = 16 * two_d.width as usize + 20;
            let alpha = (source_alpha * 0.5) as f32;
            let authored = [
                expected_rgb[0] * alpha + blank_background.pixels[center][0] * (1.0 - alpha),
                expected_rgb[1] * alpha + blank_background.pixels[center][1] * (1.0 - alpha),
                expected_rgb[2] * alpha + blank_background.pixels[center][2] * (1.0 - alpha),
                alpha + blank_background.pixels[center][3] * (1.0 - alpha),
            ];
            for (channel, (&actual, expected)) in
                two_d.pixels[center].iter().zip(authored.iter()).enumerate()
            {
                assert!(
                    (actual - expected).abs() < 0.002,
                    "2D Source::None solid alpha {source_alpha}, channel {channel}: {actual} != {expected}"
                );
            }

            let (with_camera, _) = scene3d::add_camera(&doc)?;
            let scene_doc = scene3d::toggle(&with_camera, std::slice::from_ref(&layer_id), true)?;
            for attach_unused_surface in [false, true] {
                let mut controlled_doc = scene_doc.clone();
                if attach_unused_surface {
                    let surface = lighting::Surface {
                        enabled: false,
                        color: [0.95, 0.1, 0.1],
                        ..Default::default()
                    };
                    lighting::set(&mut controlled_doc, &layer_id, surface, Default::default())?;
                    controlled_doc.validate()?;
                }
                let selected_layer = controlled_doc
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == layer_id)
                    .unwrap();
                let mut cpu_pixels = vec![
                    [0.0; 4];
                    controlled_doc.composition().width as usize
                        * controlled_doc.composition().height as usize
                ];
                scene3d::composite_cpu(
                    &controlled_doc,
                    &[selected_layer],
                    time,
                    &mut cpu_pixels,
                    0,
                )?;
                let direct_gpu =
                    scene3d::render_gpu_frame_depth(&controlled_doc, &[selected_layer], time, 0)?
                        .readback_image()?;
                for (index, (gpu, cpu)) in direct_gpu.pixels.iter().zip(&cpu_pixels).enumerate() {
                    for channel in 0..4 {
                        assert!(
                            (gpu[channel] - cpu[channel]).abs() < 0.006,
                            "Source::None solid alpha {source_alpha}, unused Surface {attach_unused_surface}, pixel {index}, channel {channel}: GPU {} != CPU {}",
                            gpu[channel],
                            cpu[channel]
                        );
                    }
                }
                crate::media::reset_cpu_image_raster_pixel_counters();
                let actual = render::at_time_gpu_cancelable(&controlled_doc, time, &|| false)?
                    .readback_image()?;
                let work = crate::media::cpu_image_raster_pixel_counters();
                assert_eq!(work.thumbnail_pixels, 0);
                assert_eq!(work.channel_conversion_pixels, 0);
                assert_eq!(work.high_depth_transfer_pixels, 0);
                assert_eq!(actual.pixels.len(), two_d.pixels.len());
                for channel in 0..4 {
                    assert!(
                        (actual.pixels[center][channel] - two_d.pixels[center][channel]).abs()
                            < 0.012,
                        "default-camera Source::None solid alpha {source_alpha}, unused Surface {attach_unused_surface}, channel {channel}: GPU {} != 2D {}",
                        actual.pixels[center][channel],
                        two_d.pixels[center][channel]
                    );
                }
            }
        }

        // Enabled Surface remains on the lit path and must still agree with
        // the independent CPU scene compositor.
        let mut lit_doc = editor::blank();
        lit_doc.composition_mut().width = 40;
        lit_doc.composition_mut().height = 32;
        lit_doc.assets.push(crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: None,
            duration: None,
            id: "source-none-solid-lit-control".into(),
            name: "Source-less solid lit control".into(),
            kind: "solid".into(),
            size: [24.0, 16.0],
            color_linear: [0.2, 0.4, 0.8, 1.0],
        });
        let (_, crate::session::Command::ReplaceDocument { document }) =
            editor::instance(&lit_doc, "source-none-solid-lit-control")?
        else {
            unreachable!()
        };
        lit_doc = document;
        let layer_id = lit_doc.composition().layers.last().unwrap().id.clone();
        lit_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source = None;
        let (lit_doc, _) = scene3d::add_camera(&lit_doc)?;
        let mut lit_doc = scene3d::toggle(&lit_doc, std::slice::from_ref(&layer_id), true)?;
        let surface = lighting::Surface {
            enabled: true,
            color: [0.9, 0.15, 0.1],
            ..Default::default()
        };
        lighting::set(&mut lit_doc, &layer_id, surface, Default::default())?;
        lit_doc.validate()?;
        let layer = lit_doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut cpu_pixels = vec![[0.0; 4]; 40 * 32];
        scene3d::composite_cpu(&lit_doc, &[layer], time, &mut cpu_pixels, 0)?;
        let gpu = scene3d::render_gpu_frame_depth(&lit_doc, &[layer], time, 0)?.readback_image()?;
        for (index, (actual, expected)) in gpu.pixels.iter().zip(&cpu_pixels).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 0.012,
                    "enabled lit Surface control pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        Ok(())
    }
}
