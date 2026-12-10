//! Bounded synchronous GPU experiment. CPU evaluates properties and coverage bounds;
//! the real GPU computes every output pixel. No CPU fallback is accepted here.
use crate::{
    document::{Document, Time},
    error, evaluate,
    render::Image,
    Result,
};
use serde::Serialize;
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Generation(AtomicU64);
impl Generation {
    pub fn next(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }
    fn check(&self, ticket: u64) -> Result<()> {
        if self.0.load(Ordering::SeqCst) == ticket {
            Ok(())
        } else {
            Err(error(
                "STALE_RENDER",
                "generation",
                "cancelled or superseded output rejected",
            ))
        }
    }
}
#[derive(Debug, Serialize)]
pub struct Timings {
    pub plan_ms: f64,
    pub resources_upload_encode_submit_ms: f64,
    pub completion_copy_map_wait_ms: f64,
    pub materialize_ms: f64,
    pub total_ms: f64,
    pub explicit_gpu_resource_bytes: u64,
    pub cpu_readback_bytes: u64,
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
fn fail(e: impl std::fmt::Display) -> crate::Error {
    error("GPU_ERROR", "gpu", &e.to_string())
}

/// Select only the native backend that is meaningful on the current target.
///
/// Keeping this platform-specific matters for diagnostics: asking a macOS
/// instance for DX12 as well as Metal can produce a misleading "no suitable
/// adapter" message when the host has no Metal device exposed to the process.
pub(crate) fn native_backends() -> wgpu::Backends {
    #[cfg(target_os = "macos")]
    {
        wgpu::Backends::METAL
    }
    #[cfg(target_os = "windows")]
    {
        wgpu::Backends::DX12
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        wgpu::Backends::METAL | wgpu::Backends::DX12
    }
}

pub(crate) fn no_adapter_message(backends: wgpu::Backends, adapters: &[wgpu::Adapter]) -> String {
    let host = if cfg!(target_os = "macos") {
        "macOS/Metal"
    } else if cfg!(target_os = "windows") {
        "Windows/DX12"
    } else {
        "the native GPU backend"
    };
    let seen = adapters
        .iter()
        .map(|adapter| format!("{:?}", adapter.get_info()))
        .collect::<Vec<_>>();
    if seen.is_empty() {
        format!(
            "no {host} adapter was exposed by the host process (requested {backends:?}); run real GPU verification on an unlocked/display-capable host with a Metal or DX12 adapter; CPU validation remains available"
        )
    } else {
        format!(
            "native GPU adapters were enumerated but none could be selected (requested {backends:?}; seen: {})",
            seen.join(", ")
        )
    }
}
// First pixel satisfying monotonic f64 predicate. Preserves the CPU oracle's
// exact subtraction order even near half-pixel boundaries and large positions.
fn lower_bound(limit: u32, predicate: impl Fn(u32) -> bool) -> u32 {
    let (mut lo, mut hi) = (0, limit);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if predicate(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}
fn plan(doc: &Document, time: Time) -> Result<Vec<u8>> {
    doc.validate()?;
    if !supports(doc) {
        return Err(error(
            "UNSUPPORTED_FEATURE",
            "gpu",
            "this document requires CPU compositing",
        ));
    }
    let solo_scope = evaluate::solo_render_scope(doc);
    let doc = solo_scope.as_ref().unwrap_or(doc);
    let time = time.validated()?;
    let c = doc.composition();
    if time.num < 0 || !time.compare(c.duration).is_lt() {
        return Err(error(
            "TIME_OUT_OF_RANGE",
            "time",
            "composition range is [0,duration)",
        ));
    }
    if !supports(doc) {
        return Err(error(
            "UNSUPPORTED_GPU_SOURCE",
            "assets",
            "raster and composition instances currently use CPU rendering",
        ));
    }
    let visible = c
        .layers
        .iter()
        .filter(|l| evaluate::layer_active(l, time))
        .count();
    let mut words = vec![c.width, c.height, visible as u32, 0];
    words.resize(4 + visible * 8, 0);
    let mut index = 0;
    for id in &c.layer_order {
        let l = c.layers.iter().find(|l| &l.id == id).unwrap();
        if !evaluate::layer_active(l, time) {
            continue;
        }
        let (p, o) = evaluate::layer_values(l, time)?;
        let tr = evaluate::transform(l, time)?;
        let (size, color) = evaluate::material(doc, l);
        let rect = if tr.is_default() {
            [
                lower_bound(c.width, |x| x as f64 + 0.5 - p[0] >= 0.),
                lower_bound(c.height, |y| y as f64 + 0.5 - p[1] >= 0.),
                lower_bound(c.width, |x| x as f64 + 0.5 - p[0] >= size[0]),
                lower_bound(c.height, |y| y as f64 + 0.5 - p[1] >= size[1]),
            ]
        } else {
            if words.len() as u64 * 4 + c.height as u64 * 8 > 16_777_216 {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "GPU plan",
                    "transformed coverage exceeds 16 MiB",
                ));
            }
            let offset = words.len() as u32;
            let (sin, cos) = tr.rotation.to_radians().sin_cos();
            let slopes = [cos / tr.scale[0], -sin / tr.scale[1]];
            for y in 0..c.height {
                let mut start = 0;
                let mut end = c.width;
                for axis in 0..2 {
                    let local =
                        |x: u32| evaluate::local([x as f64 + 0.5, y as f64 + 0.5], p, &tr)[axis];
                    let (a, b) = if slopes[axis] > 0. {
                        (
                            lower_bound(c.width, |x| local(x) >= 0.),
                            lower_bound(c.width, |x| local(x) >= size[axis]),
                        )
                    } else if slopes[axis] < 0. {
                        (
                            lower_bound(c.width, |x| local(x) < size[axis]),
                            lower_bound(c.width, |x| local(x) < 0.),
                        )
                    } else if local(0) >= 0. && local(0) < size[axis] {
                        (0, c.width)
                    } else {
                        (0, 0)
                    };
                    start = start.max(a);
                    end = end.min(b);
                }
                words.extend([start, end]);
            }
            [offset, 0, 0, u32::MAX]
        };
        let a = (color[3] * o) as f32;
        let base = 4 + index * 8;
        words[base..base + 4].copy_from_slice(&rect);
        for (j, v) in [
            color[0] as f32 * a,
            color[1] as f32 * a,
            color[2] as f32 * a,
            a,
        ]
        .iter()
        .enumerate()
        {
            words[base + 4 + j] = v.to_bits();
        }
        index += 1;
    }
    words.resize(words.len().max(12), 0);
    Ok(words.into_iter().flat_map(u32::to_le_bytes).collect())
}
pub fn unsupported_reason(doc: &Document) -> Option<&'static str> {
    if crate::modifiers::active(doc) {
        return Some("layer modifiers use the CPU compositor");
    }
    if crate::precision::explicit(doc) {
        return Some("explicit 8/16/32-bit precision is outside the solid-scene shader");
    } // Until integer/HDR stage semantics are mirrored in the solid compute path.
    if !crate::roto::read(doc).is_empty() {
        return Some("Roto Brush uses the CPU compositor");
    }
    if crate::node_graph::active(doc) {
        return Some("node graphs use the CPU compositor with eligible GPU effect stages");
    }
    if crate::parenting::active(doc) {
        return Some("parented transforms use the CPU compositor");
    }
    if crate::motion_blur::active(doc) {
        return Some("motion blur uses the CPU compositor");
    }
    if doc.composition().layers.iter().any(|l| {
        l.tracks
            .iter()
            .any(|t| crate::channels::axis(&t.property).is_some())
            || l.effects.iter().any(|e| {
                e.enabled
                    && (["tint", "curves"].contains(&e.kind.as_str())
                        || [
                            crate::plugin_api::BUILTIN_LEVELS_ID,
                            crate::plugin_api::BUILTIN_HUE_SATURATION_ID,
                        ]
                        .contains(&e.kind.as_str())
                        || crate::gpu_effects::is_gpu_effect(&e.kind)
                        || crate::render::is_gpu_particle_effect(&e.kind)
                        || crate::render::is_cpu_frame_worker_effect(e))
            })
    }) {
        return Some("image effects or separated motion require a compositor stage");
    }
    for layer in &doc.composition().layers {
        if l_track_has_separate_axis(layer) {
            return Some("separated motion requires the CPU compositor");
        }
        if layer.camera.is_some() {
            return Some("camera layers are outside the solid-scene shader");
        }
        if layer.effects.iter().any(crate::effects::spatial) {
            return Some("spatial effects are outside the solid-scene shader");
        }
        if layer.shape.is_some() || !layer.masks.is_empty() {
            return Some("shapes and masks require the CPU compositor");
        }
        if layer.scene_3d {
            return Some("3D scene layers require the scene renderer");
        }
        if layer.matte.is_some() || layer.blend != "normal" {
            return Some("mattes and non-normal blends require compositing");
        }
    }
    if doc.composition().layers.iter().any(|layer| {
        layer.source.as_ref().is_some_and(|id| {
            !doc.assets
                .iter()
                .any(|asset| &asset.id == id && asset.kind == "solid")
        })
    }) {
        return Some("raster and composition inputs use the CPU compositor");
    }
    None
}

fn l_track_has_separate_axis(layer: &crate::document::Layer) -> bool {
    layer
        .tracks
        .iter()
        .any(|track| crate::channels::axis(&track.property).is_some())
}

pub fn supports(doc: &Document) -> bool {
    unsupported_reason(doc).is_none()
}

pub struct Gpu {
    pub(crate) context: Arc<crate::gpu_context::GpuContext>,
    pub(crate) chroma: Option<crate::gpu_chroma::Resources>,
    pub(crate) device: Arc<wgpu::Device>,
    pub(crate) queue: Arc<crate::gpu_context::GpuQueue>,
    pipeline: wgpu::ComputePipeline,
    failures: Arc<Mutex<Vec<String>>>,
    pub info: serde_json::Value,
}
impl Gpu {
    pub fn new() -> Result<Self> {
        let start = Instant::now();
        let context = crate::gpu_context::shared().map_err(fail)?;
        Self::from_context(context, start)
    }

    /// Create a diagnostic renderer with an independently owned native device.
    /// This does not replace or recover the process-wide Studio GPU context.
    pub fn new_standalone() -> Result<Self> {
        let start = Instant::now();
        let context = crate::gpu_context::GpuContext::standalone().map_err(fail)?;
        Self::from_context(context, start)
    }

    fn from_context(context: Arc<crate::gpu_context::GpuContext>, start: Instant) -> Result<Self> {
        let _pipeline_guard = context
            .pipeline_lock
            .lock()
            .map_err(|_| fail("GPU pipeline lock poisoned"))?;
        let device = context.device.clone();
        let queue = context.queue.clone();
        let failures = context.failures.clone();
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("FP32 normal over"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/solids.wgsl").into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("solids"),
            layout: None,
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(fail(e));
        }
        let info = serde_json::json!({"adapter":format!("{:?}",context.adapter_info),"adapter_limits":format!("{:?}",context.adapter_limits),"requested_limits":format!("{:?}",device.limits()),"features_available":format!("{:?}",context.adapter_features),"features_requested":format!("{:?}",context.device_features),"rgba32float":format!("{:?}",context.format_features),"initialization_pipeline_ms":ms(start),"wgpu":"30.0.1","precision":"FP32","gpu_timestamps":{"status":context.queue_timestamp_status(),"capture":"opt-in worker queue interval; not per-kernel timing"}});
        drop(_pipeline_guard);
        Ok(Self {
            context,
            chroma: None,
            device,
            queue,
            pipeline,
            failures,
            info,
        })
    }
    pub fn destroy(&self) {
        self.failures
            .lock()
            .unwrap()
            .push("explicit device destroy requested".into());
        self.device.destroy();
    }
    pub fn failure_messages(&self) -> Vec<String> {
        self.failures.lock().unwrap().clone()
    }
    pub fn render(
        &self,
        doc: &Document,
        time: Time,
        gate: &Generation,
        ticket: u64,
        on_submitted: impl FnOnce(),
    ) -> Result<(Image, Timings)> {
        let total = Instant::now();
        gate.check(ticket)?;
        if !self.failure_messages().is_empty() {
            return Err(fail("device unavailable; recreate renderer"));
        }
        let bytes = plan(doc, time)?;
        let plan_ms = ms(total);
        let c = doc.composition();
        if c.width > self.device.limits().max_texture_dimension_2d
            || c.height > self.device.limits().max_texture_dimension_2d
        {
            return Err(fail("texture dimensions exceed device limits"));
        }
        let start = Instant::now();
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let input = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("evaluated solids"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&input, 0, &bytes);
        let size = wgpu::Extent3d {
            width: c.width,
            height: c.height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("GPU output"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let stride = (c.width * 16).div_ceil(256) * 256;
        let readback_bytes = stride as u64 * c.height as u64;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: readback_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let view = texture.create_view(&Default::default());
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(c.width.div_ceil(8), c.height.div_ceil(8), 1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(c.height),
                },
            },
            size,
        );
        let submission = self.queue.submit([encoder.finish()]);
        let resources_upload_encode_submit_ms = ms(start);
        on_submitted();
        let start = Instant::now();
        let (tx, rx) = std::sync::mpsc::channel();
        readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            })
            .map_err(fail)?;
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(fail)?
            .map_err(fail)?;
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(fail(e));
        }
        if !self.failure_messages().is_empty() {
            return Err(fail("device failure during rendering"));
        }
        let completion_copy_map_wait_ms = ms(start);
        gate.check(ticket)?;
        let start = Instant::now();
        let mapped = readback.slice(..).get_mapped_range().map_err(fail)?;
        let mut pixels = Vec::with_capacity(c.width as usize * c.height as usize);
        for row in mapped.chunks_exact(stride as usize) {
            for pixel in row[..c.width as usize * 16].chunks_exact(16) {
                let mut rgba = [0.; 4];
                for (n, v) in rgba.iter_mut().enumerate() {
                    *v = f32::from_le_bytes(pixel[n * 4..n * 4 + 4].try_into().unwrap());
                }
                if rgba.iter().any(|v| !v.is_finite()) {
                    return Err(fail("nonfinite GPU pixel"));
                }
                pixels.push(rgba);
            }
        }
        drop(mapped);
        readback.unmap();
        gate.check(ticket)?;
        let timings = Timings {
            plan_ms,
            resources_upload_encode_submit_ms,
            completion_copy_map_wait_ms,
            materialize_ms: ms(start),
            total_ms: ms(total),
            explicit_gpu_resource_bytes: bytes.len() as u64
                + readback_bytes
                + c.width as u64 * c.height as u64 * 16,
            cpu_readback_bytes: c.width as u64 * c.height as u64 * 16,
        };
        Ok((
            Image {
                role: Default::default(),
                width: c.width,
                height: c.height,
                time: time.validated()?,
                pixels,
            },
            timings,
        ))
    }
}

#[cfg(test)]
mod effect_support_tests {
    use super::supports;
    use crate::{document::Effect, editor};

    #[test]
    fn solid_scene_gpu_shortcut_refuses_unhandled_color_gpu_effects() {
        for kind in [
            crate::plugin_api::BUILTIN_LEVELS_ID,
            crate::plugin_api::BUILTIN_HUE_SATURATION_ID,
        ] {
            let mut document = editor::blank();
            document.composition_mut().layers[0]
                .effects
                .push(crate::effects::default_effect(kind));
            assert!(!supports(&document), "{kind} must not be skipped on GPU");

            let effect = document.composition_mut().layers[0]
                .effects
                .last_mut()
                .unwrap();
            effect.enabled = false;
            assert!(supports(&document), "disabled {kind} has no GPU work");
        }

        let mut document = editor::blank();
        document.composition_mut().layers[0].effects.push(Effect {
            id: None,
            animation: Default::default(),
            expressions: Default::default(),
            simulation_bake: None,
            sprite_source: None,
            curve_emitter: None,
            emitter_source: None,
            particle_appearance: None,
            particle_over_life: None,
            params: Default::default(),
            kind: "invert".into(),
            enabled: false,
            amount: 1.0,
        });
        assert!(supports(&document));
    }
}
