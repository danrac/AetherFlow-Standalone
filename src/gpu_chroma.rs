//! GPU-resident matte passes and normal-over layer accumulation on the existing wgpu device.
use crate::{
    document::{Document, Effect, Time},
    error,
    gpu::Gpu,
    render::Image,
    Result,
};
use std::sync::{Mutex, OnceLock};
static GPU: OnceLock<Mutex<std::result::Result<Gpu, String>>> = OnceLock::new();
fn fail(e: impl std::fmt::Display) -> crate::Error {
    error("GPU_KEYER_ERROR", "chroma", &e.to_string())
}
pub struct Resources {
    width: u32,
    height: u32,
    pipeline: wgpu::ComputePipeline,
    source: wgpu::Buffer,
    a: wgpu::Buffer,
    b: wgpu::Buffer,
    accum: [wgpu::Buffer; 2],
    readback: wgpu::Buffer,
    params: Vec<wgpu::Buffer>,
}
impl Resources {
    fn new(g: &Gpu, w: u32, h: u32) -> Result<Self> {
        let bytes = w as u64 * h as u64 * 16;
        if w == 0 || h == 0 || bytes > g.device.limits().max_storage_buffer_binding_size {
            return Err(fail("GPU image exceeds device storage limit"));
        }
        let scope = g.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = g.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Chroma Key FP32"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/chroma.wgsl").into()),
        });
        let pipeline = g
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Chroma matte/refine/despill/over"),
                layout: None,
                module: &shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(fail(e));
        }
        let buffer = |label, usage| {
            g.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes,
                usage,
                mapped_at_creation: false,
            })
        };
        let usage = wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST;
        Ok(Self {
            width: w,
            height: h,
            pipeline,
            source: buffer("Key input", usage),
            a: buffer("Matte A", usage),
            b: buffer("Matte B", usage),
            accum: [buffer("Composite A", usage), buffer("Composite B", usage)],
            readback: buffer(
                "Final readback",
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            ),
            params: (0..7)
                .map(|_| {
                    g.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("Key parameters"),
                        size: 128,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                })
                .collect(),
        })
    }
    #[allow(clippy::too_many_arguments)] // Each resource binding is explicit to prevent read/write aliasing.
    fn pass(
        &self,
        g: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        stage: usize,
        source: &wgpu::Buffer,
        previous: &wgpu::Buffer,
        out: &wgpu::Buffer,
        bg: &wgpu::Buffer,
    ) {
        let group = g.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Key pass"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.params[stage].as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: source.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: previous.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: out.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: bg.as_entire_binding(),
                },
            ],
        });
        let mut p = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Chroma Key"),
            timestamp_writes: None,
        });
        p.set_pipeline(&self.pipeline);
        p.set_bind_group(0, &group, &[]);
        p.dispatch_workgroups(self.width.div_ceil(16), self.height.div_ceil(16), 1);
    }
    fn parameters(&self, g: &Gpu, e: &Effect) {
        for stage in 0..7 {
            let mut p = [0f32; 32];
            p[0] = self.width as f32;
            p[1] = self.height as f32;
            p[2] = stage as f32;
            p[3] = e.amount as f32;
            for (i, name) in [
                "screenR",
                "screenG",
                "screenB",
                "similarity",
                "softness",
                "black",
                "white",
                "gamma",
                "grow",
                "feather",
                "despill",
                "balance",
            ]
            .iter()
            .enumerate()
            {
                p[i + 4] = crate::effects::parameter(e, name) as f32;
            }
            p[16] = if e.kind == "luma_key" { 1. } else { 0. };
            p[17] = crate::effects::parameter(e, "lower") as f32;
            p[18] = crate::effects::parameter(e, "upper") as f32;
            p[19] = crate::effects::parameter(e, "invert") as f32;
            let bytes: Vec<_> = p.iter().flat_map(|v| v.to_le_bytes()).collect();
            g.queue.write_buffer(&self.params[stage], 0, &bytes);
        }
    }
}
impl Gpu {
    pub fn chroma_layers(
        &mut self,
        width: u32,
        height: u32,
        time: Time,
        layers: impl IntoIterator<Item = Result<(Image, Vec<Effect>)>>,
    ) -> Result<Image> {
        if !self
            .chroma
            .as_ref()
            .is_some_and(|r| r.width == width && r.height == height)
        {
            self.chroma = Some(Resources::new(self, width, height)?);
        }
        let r = self.chroma.as_ref().unwrap();
        let bytes = width as u64 * height as u64 * 16;
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.clear_buffer(&r.accum[0], 0, None);
        self.queue.submit([encoder.finish()]);
        let mut acc = 0;
        for item in layers {
            let (image, effects) = item?;
            if image.width != width || image.height != height {
                return Err(fail("Layer dimensions differ"));
            }
            let data: Vec<u8> = image
                .pixels
                .iter()
                .flat_map(|p| p.iter().flat_map(|v| v.to_le_bytes()))
                .collect();
            self.queue.write_buffer(&r.source, 0, &data);
            let mut has_effect = false;
            for effect in effects
                .iter()
                .map(|e| crate::effects::animated(e, time))
                .filter(|e| e.enabled && e.amount != 0.)
            {
                if has_effect {
                    let mut copy = self.device.create_command_encoder(&Default::default());
                    copy.copy_buffer_to_buffer(&r.b, 0, &r.source, 0, bytes);
                    self.queue.submit([copy.finish()]);
                }
                r.parameters(self, &effect);
                let mut encoder = self.device.create_command_encoder(&Default::default());
                r.pass(self, &mut encoder, 0, &r.source, &r.b, &r.a, &r.accum[acc]);
                for stage in 1..=5 {
                    let (prev, out) = if stage % 2 == 1 {
                        (&r.a, &r.b)
                    } else {
                        (&r.b, &r.a)
                    };
                    r.pass(
                        self,
                        &mut encoder,
                        stage,
                        &r.source,
                        prev,
                        out,
                        &r.accum[acc],
                    );
                }
                self.queue.submit([encoder.finish()]);
                has_effect = true;
            }
            r.parameters(self, &crate::effects::default_effect("chroma_key"));
            let mut encoder = self.device.create_command_encoder(&Default::default());
            r.pass(
                self,
                &mut encoder,
                6,
                &r.source,
                if has_effect { &r.b } else { &r.source },
                &r.accum[1 - acc],
                &r.accum[acc],
            );
            self.queue.submit([encoder.finish()]);
            acc = 1 - acc;
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&r.accum[acc], 0, &r.readback, 0, bytes);
        let submission = self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        r.readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(fail)?;
        rx.recv_timeout(std::time::Duration::from_secs(30))
            .map_err(fail)?
            .map_err(fail)?;
        let mapped = r.readback.slice(..).get_mapped_range().map_err(fail)?;
        let pixels = mapped
            .chunks_exact(16)
            .map(|p| {
                std::array::from_fn(|i| f32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap()))
            })
            .collect::<Vec<_>>();
        drop(mapped);
        r.readback.unmap();
        if pixels.iter().flatten().any(|v| !v.is_finite()) {
            return Err(fail("Nonfinite keyer output"));
        }
        Ok(Image {
            role: Default::default(),
            width,
            height,
            time,
            pixels,
        })
    }
}
pub fn eligible(doc: &Document) -> bool {
    let c = doc.composition();
    c.layers
        .iter()
        .filter(|l| c.layer_order.contains(&l.id))
        .any(|l| {
            l.effects.iter().any(|e| {
                matches!(e.kind.as_str(), "chroma_key" | "luma_key")
                    && e.enabled
                    && !crate::plugin_api::external_replacement_is_enabled_for_legacy_effect(
                        &e.kind,
                    )
            })
        })
        && !c
            .layers
            .iter()
            .filter(|l| c.layer_order.contains(&l.id))
            .flat_map(|l| &l.effects)
            .any(|e| {
                e.enabled
                    && matches!(e.kind.as_str(), "chroma_key" | "luma_key")
                    && crate::plugin_api::external_replacement_is_enabled_for_legacy_effect(&e.kind)
            })
        && c.layers
            .iter()
            .filter(|l| c.layer_order.contains(&l.id))
            .all(|l| {
                !l.scene_3d
                    && l.camera.is_none()
                    && l.matte.is_none()
                    && l.blend == "normal"
                    && !l
                        .source
                        .as_ref()
                        .is_some_and(|id| doc.compositions.iter().any(|c| &c.id == id))
                    && l.effects
                        .iter()
                        .skip_while(|e| !matches!(e.kind.as_str(), "chroma_key" | "luma_key"))
                        .all(|e| matches!(e.kind.as_str(), "chroma_key" | "luma_key"))
            })
}
pub fn composite(doc: &Document, time: Time, depth: usize) -> Result<Image> {
    let mut guard = GPU
        .get_or_init(|| Mutex::new(Gpu::new().map_err(|e| e.to_string())))
        .lock()
        .map_err(fail)?;
    let gpu = guard.as_mut().map_err(|e| fail(&*e))?;
    let c = doc.composition();
    let layers = c
        .layer_order
        .iter()
        .filter_map(|id| c.layers.iter().find(|l| &l.id == id && l.visible))
        .map(|l| {
            let mut input = l.clone();
            let first = input
                .effects
                .iter()
                .position(|e| matches!(e.kind.as_str(), "chroma_key" | "luma_key"))
                .unwrap_or(input.effects.len());
            let keys = input.effects.split_off(first);
            crate::render::effect_input(doc, &input, time, depth).map(|im| (im, keys))
        });
    let result = gpu.chroma_layers(c.width, c.height, time, layers);
    if result.is_ok() {
        record_backend("GPU · resident key/matte/composite passes · one final readback".into());
    }
    result
}

static LAST_BACKEND: OnceLock<Mutex<String>> = OnceLock::new();
fn record_backend(value: String) {
    if let Ok(mut last) = LAST_BACKEND
        .get_or_init(|| Mutex::new("Not evaluated yet".into()))
        .lock()
    {
        *last = value;
    }
}
pub fn backend() -> String {
    LAST_BACKEND
        .get_or_init(|| Mutex::new("Not evaluated yet".into()))
        .lock()
        .map(|s| s.clone())
        .unwrap_or_else(|_| "Backend status unavailable".into())
}
pub fn single(image: &mut Image, e: &Effect) {
    if !e.enabled || e.amount == 0. {
        return;
    }
    let result = (|| {
        let mut guard = GPU
            .get_or_init(|| Mutex::new(Gpu::new().map_err(|e| e.to_string())))
            .lock()
            .map_err(fail)?;
        let gpu = guard.as_mut().map_err(|e| fail(&*e))?;
        gpu.chroma_layers(
            image.width,
            image.height,
            image.time,
            [Ok((image.clone(), vec![e.clone()]))],
        )
    })();
    match result {
        Ok(result) => {
            *image = result;
            record_backend("GPU · keyer passes; CPU boundary for this effect stack".into());
        }
        Err(error) => {
            crate::chroma::apply_cpu(image, e);
            record_backend(format!("CPU fallback · {error}"));
        }
    }
}
pub fn purge() {
    if let Some(gpu) = GPU.get() {
        if let Ok(mut guard) = gpu.try_lock() {
            if let Ok(gpu) = guard.as_mut() {
                gpu.chroma = None;
            }
        }
    }
}
