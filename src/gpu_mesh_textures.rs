//! GPU-resident mesh source textures and mip generation.
//!
//! File decoding supplies packed samples; color interpretation, premultiplying,
//! numeric-data preservation, and area-weighted mip generation stay on GPU.

use crate::{
    error,
    gpu_context::{self, GpuContext},
    gpu_media::{AlphaMode, ChannelOrder, DecodedRaster},
    Result,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, OnceLock,
};
use wgpu::util::DeviceExt;

const MAX_SOURCE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_TEXTURE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Interpretation {
    /// sRGB sources are linearized, alpha is clamped, and RGB is premultiplied.
    Color,
    /// Samples remain normalized numeric values, with opaque alpha.
    NumericData,
}

pub struct GpuMeshTexture {
    context: Arc<GpuContext>,
    texture: Arc<wgpu::Texture>,
    width: u32,
    height: u32,
    mip_count: u32,
    interpretation: Interpretation,
    transient: Option<Mutex<gpu_context::TransientReservation>>,
}

impl GpuMeshTexture {
    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn mip_count(&self) -> u32 {
        self.mip_count
    }

    pub fn interpretation(&self) -> Interpretation {
        self.interpretation
    }

    pub fn context(&self) -> Arc<GpuContext> {
        self.context.clone()
    }

    pub fn device_identity(&self) -> usize {
        Arc::as_ptr(&self.context) as usize
    }

    pub fn texture(&self) -> Arc<wgpu::Texture> {
        self.texture.clone()
    }

    pub fn atlas_texel_count(&self) -> usize {
        (0..self.mip_count)
            .map(|level| {
                (self.width >> level).max(1) as usize * (self.height >> level).max(1) as usize
            })
            .sum()
    }

    pub(crate) fn track_transient_submission(&self, submission: &wgpu::SubmissionIndex) {
        if let Some(reservation) = &self.transient {
            if let Ok(mut reservation) = reservation.lock() {
                reservation.track_submission(submission);
            }
        }
    }

    /// Pack mip levels at a vec4-aligned atlas texel offset.
    /// `atlas_texel_offset` counts vec4<f32> entries from the buffer start.
    pub fn encode_atlas_copy(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        destination: &wgpu::Buffer,
        atlas_texel_offset: usize,
    ) -> Result<()> {
        let destination_word_offset = atlas_texel_offset.checked_mul(4).ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "gpu-mesh-texture.atlas",
                "texel offset overflow",
            )
        })?;
        self.encode_atlas_copy_at_word_offset(encoder, destination, destination_word_offset)
    }

    /// Pack all mip levels to an absolute u32-word offset in a scene SSBO.
    /// This permits a four-byte-aligned prefix before the first atlas texel.
    pub fn encode_atlas_copy_at_word_offset(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        destination: &wgpu::Buffer,
        destination_word_offset: usize,
    ) -> Result<()> {
        let word_count = self.atlas_texel_count().checked_mul(4).ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "gpu-mesh-texture.atlas",
                "texture word count overflow",
            )
        })?;
        let end_word = destination_word_offset
            .checked_add(word_count)
            .ok_or_else(|| {
                error(
                    "LIMIT_EXCEEDED",
                    "gpu-mesh-texture.atlas",
                    "word offset overflow",
                )
            })?;
        let end_byte = (end_word as u64).checked_mul(4).ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "gpu-mesh-texture.atlas",
                "byte offset overflow",
            )
        })?;
        if end_byte > destination.size()
            || destination.size() > self.context.device.limits().max_storage_buffer_binding_size
        {
            return Err(error(
                "LIMIT_EXCEEDED",
                "gpu-mesh-texture.atlas",
                "atlas destination exceeds its buffer bounds",
            ));
        }
        let mut runtime_guard = runtime(self.context.clone())?;
        let runtime = runtime_guard
            .as_mut()
            .ok_or_else(|| fail("pipeline unavailable"))?;
        let mut source_width = self.width;
        let mut source_height = self.height;
        let mut base_word = u32::try_from(destination_word_offset)
            .map_err(|_| fail("atlas word offset exceeds shader addressing"))?;
        for level in 0..self.mip_count {
            let view = self.texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("Mesh texture atlas copy source"),
                format: Some(wgpu::TextureFormat::Rgba32Float),
                dimension: Some(wgpu::TextureViewDimension::D2),
                usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
                aspect: wgpu::TextureAspect::All,
                base_mip_level: level,
                mip_level_count: Some(1),
                base_array_layer: 0,
                array_layer_count: Some(1),
            });
            let params = [source_width, source_height, base_word, 0];
            let uniform =
                self.context
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Mesh texture atlas copy dimensions"),
                        contents: &params
                            .into_iter()
                            .flat_map(u32::to_le_bytes)
                            .collect::<Vec<_>>(),
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
            let bind_group = self
                .context
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Mesh texture atlas copy bindings"),
                    layout: &runtime.copy_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: destination.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: uniform.as_entire_binding(),
                        },
                    ],
                });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Pack mesh texture mip into scene atlas"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&runtime.copy_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(source_width.div_ceil(8), source_height.div_ceil(8), 1);
            let level_words = source_width
                .checked_mul(source_height)
                .and_then(|count| count.checked_mul(4))
                .ok_or_else(|| fail("mip word count overflow"))?;
            base_word = base_word
                .checked_add(level_words)
                .ok_or_else(|| fail("atlas word offset overflow"))?;
            source_width = (source_width / 2).max(1);
            source_height = (source_height / 2).max(1);
        }
        Ok(())
    }

    /// A single-level view for explicit textureLoad sampling and mip selection.
    pub fn mip_view(&self, level: u32) -> Result<wgpu::TextureView> {
        if level >= self.mip_count {
            return Err(error(
                "INVALID_VALUE",
                "gpu-mesh-texture.mip",
                "mip level is outside the texture",
            ));
        }
        Ok(self.texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("Mesh texture mip view"),
            format: Some(wgpu::TextureFormat::Rgba32Float),
            dimension: Some(wgpu::TextureViewDimension::D2),
            usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
            aspect: wgpu::TextureAspect::All,
            base_mip_level: level,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(1),
        }))
    }

    /// Explicit test/debug boundary. Production scene sampling stays device-resident.
    #[cfg(test)]
    pub(crate) fn readback_level(&self, level: u32) -> Result<Vec<[f32; 4]>> {
        if level >= self.mip_count {
            return Err(error(
                "INVALID_VALUE",
                "gpu-mesh-texture.mip",
                "invalid mip",
            ));
        }
        let width = (self.width >> level).max(1);
        let height = (self.height >> level).max(1);
        let row_bytes = width * 16;
        let stride = row_bytes.div_ceil(256) * 256;
        let buffer = self.context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Mesh texture oracle readback"),
            size: u64::from(stride) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .context
            .device
            .create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let submission = self.context.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        self.context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(|e| fail(format!("mesh texture readback failed: {e}")))?;
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .map_err(fail)?
            .map_err(fail)?;
        let data = buffer.slice(..).get_mapped_range().map_err(fail)?;
        let mut pixels = Vec::with_capacity(width as usize * height as usize);
        for y in 0..height as usize {
            for x in 0..width as usize {
                let start = y * stride as usize + x * 16;
                pixels.push(std::array::from_fn(|channel| {
                    let offset = start + channel * 4;
                    f32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
                }));
            }
        }
        drop(data);
        buffer.unmap();
        Ok(pixels)
    }
}

const SOURCE_WGSL: &str = r#"
struct Params {
    source: vec4<u32>, // width, height, channels, bits per sample
    flags: vec4<u32>,  // sRGB, interpretation (0 color / 1 data), pad, pad
}

fn normalized_u8(value: u32) -> f32 {
    let numerator = f32(value);
    let quotient = numerator / 255.0;
    // Some Metal lowering paths replace division with a reciprocal multiply,
    // which is one ULP high for many byte values. Correct that approximation
    // using the exact residual before storing the canonical CPU f32 quotient.
    let residual = fma(-quotient, 255.0, numerator);
    return fma(residual, 1.0 / 255.0, quotient);
}
@group(0) @binding(0) var<storage, read> source_bytes: array<u32>;
@group(0) @binding(1) var output_image: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read_write> validation: atomic<u32>;

fn component(sample_index: u32) -> f32 {
    let bit_index = sample_index * params.source.w;
    let word = source_bytes[bit_index / 32u];
    if (params.source.w == 8u) {
        return normalized_u8((word >> (bit_index % 32u)) & 255u);
    }
    if (params.source.w == 16u) {
        return f32((word >> (bit_index % 32u)) & 65535u) / 65535.0;
    }
    let value = bitcast<f32>(word);
    if ((bitcast<u32>(value) & 0x7f800000u) == 0x7f800000u) {
        atomicOr(&validation, 1u);
        return 0.0;
    }
    return value;
}

fn linearize(value: f32) -> f32 {
    if (value <= 0.04045) { return value / 12.92; }
    return pow((value + 0.055) / 1.055, 2.4);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.source.x || gid.y >= params.source.y) { return; }
    let base = (gid.y * params.source.x + gid.x) * params.source.z;
    var r = component(base);
    var g = r;
    var b = r;
    var a = 1.0;
    if (params.source.z >= 3u) {
        if (params.flags.z != 0u) {
            b = component(base);
            g = component(base + 1u);
            r = component(base + 2u);
        } else {
            g = component(base + 1u);
            b = component(base + 2u);
        }
    }
    if (params.source.z == 2u) { a = component(base + 1u); }
    if (params.source.z == 4u) { a = component(base + 3u); }
    if (params.flags.w == 2u) { a = 1.0; }
    a = clamp(a, 0.0, 1.0);
    if (params.flags.w == 1u) {
        if (a > 0.0) {
            r /= a;
            g /= a;
            b /= a;
        } else {
            r = 0.0;
            g = 0.0;
            b = 0.0;
        }
    }
    if (params.flags.y == 0u && params.flags.x != 0u) {
        r = linearize(r);
        g = linearize(g);
        b = linearize(b);
    }
    if (params.flags.y == 0u) {
        r *= a;
        g *= a;
        b *= a;
    } else {
        a = 1.0;
    }
    textureStore(output_image, vec2<i32>(gid.xy), vec4<f32>(r, g, b, a));
}
"#;

const MIP_WGSL: &str = r#"
struct Params {
    dimensions: vec4<u32>, // src width, src height, dst width, dst height
    padding: vec4<u32>,
}
@group(0) @binding(0) var source_image: texture_2d<f32>;
@group(0) @binding(1) var output_image: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.dimensions.z || gid.y >= params.dimensions.w) { return; }
    let x0 = f32(gid.x) * f32(params.dimensions.x) / f32(params.dimensions.z);
    let x1 = f32(gid.x + 1u) * f32(params.dimensions.x) / f32(params.dimensions.z);
    let y0 = f32(gid.y) * f32(params.dimensions.y) / f32(params.dimensions.w);
    let y1 = f32(gid.y + 1u) * f32(params.dimensions.y) / f32(params.dimensions.w);
    var sum = vec4<f32>(0.0);
    for (var sy = i32(floor(y0)); sy < i32(ceil(y1)); sy += 1) {
        for (var sx = i32(floor(x0)); sx < i32(ceil(x1)); sx += 1) {
            let wx = max(0.0, min(x1, f32(sx + 1)) - max(x0, f32(sx)));
            let wy = max(0.0, min(y1, f32(sy + 1)) - max(y0, f32(sy)));
            sum += textureLoad(source_image, vec2<i32>(sx, sy), 0) * wx * wy;
        }
    }
    let area = (x1 - x0) * (y1 - y0);
    textureStore(output_image, vec2<i32>(gid.xy), sum / area);
}
"#;

const ATLAS_COPY_WGSL: &str = r#"
struct Params {
    dimensions: vec4<u32>, // width, height, base texel, pad
}
@group(0) @binding(0) var source_image: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> atlas_words: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.dimensions.x || gid.y >= params.dimensions.y) { return; }
    let word = params.dimensions.z + (gid.y * params.dimensions.x + gid.x) * 4u;
    let rgba = textureLoad(source_image, vec2<i32>(gid.xy), 0);
    atlas_words[word] = bitcast<u32>(rgba.r);
    atlas_words[word + 1u] = bitcast<u32>(rgba.g);
    atlas_words[word + 2u] = bitcast<u32>(rgba.b);
    atlas_words[word + 3u] = bitcast<u32>(rgba.a);
}
"#;

struct Runtime {
    context: Arc<GpuContext>,
    source_pipeline: wgpu::ComputePipeline,
    source_layout: wgpu::BindGroupLayout,
    mip_pipeline: wgpu::ComputePipeline,
    mip_layout: wgpu::BindGroupLayout,
    copy_pipeline: wgpu::ComputePipeline,
    copy_layout: wgpu::BindGroupLayout,
}

static RUNTIME: OnceLock<Mutex<Option<Runtime>>> = OnceLock::new();
type MeshTextureCacheEntry = (String, Arc<GpuMeshTexture>, u64);

static CACHE: OnceLock<Mutex<Vec<MeshTextureCacheEntry>>> = OnceLock::new();
static CACHE_GENERATION: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
#[derive(Clone)]
struct CachePublishBarrier {
    entered: std::sync::mpsc::SyncSender<()>,
    resume: Arc<std::sync::Barrier>,
}

#[cfg(test)]
static CACHE_PUBLISH_BARRIER_TEST: OnceLock<Mutex<Option<CachePublishBarrier>>> = OnceLock::new();

#[cfg(test)]
fn pause_before_cache_publish_for_test() {
    let barrier = CACHE_PUBLISH_BARRIER_TEST
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .clone();
    if let Some(barrier) = barrier {
        let _ = barrier.entered.send(());
        barrier.resume.wait();
    }
}

fn cache_generation_is_current(captured: u64) -> bool {
    CACHE_GENERATION.load(Ordering::SeqCst) == captured
}

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error(
        "GPU_MESH_TEXTURE_ERROR",
        "gpu-mesh-texture",
        &message.to_string(),
    )
}

fn shader_pipeline(
    context: &GpuContext,
    label: &'static str,
    source: &'static str,
    bindings: &[wgpu::BindGroupLayoutEntry],
) -> Result<(wgpu::ComputePipeline, wgpu::BindGroupLayout)> {
    let device = &context.device;
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: bindings,
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    Ok((pipeline, layout))
}

fn runtime(context: Arc<GpuContext>) -> Result<std::sync::MutexGuard<'static, Option<Runtime>>> {
    let mut guard = RUNTIME.get_or_init(Default::default).lock().map_err(fail)?;
    if guard
        .as_ref()
        .is_some_and(|runtime| !Arc::ptr_eq(&runtime.context, &context))
    {
        return Err(fail("shared GPU context changed after pipeline creation"));
    }
    if guard.is_none() {
        let _pipeline_guard = context.pipeline_lock.lock().map_err(fail)?;
        let device = &context.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let source_bindings = [
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba32Float,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(32),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(4),
                },
                count: None,
            },
        ];
        let mip_bindings = [
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba32Float,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(32),
                },
                count: None,
            },
        ];
        let (source_pipeline, source_layout) = shader_pipeline(
            &context,
            "Mesh texture interpretation",
            SOURCE_WGSL,
            &source_bindings,
        )?;
        let (mip_pipeline, mip_layout) = shader_pipeline(
            &context,
            "Mesh texture mip generation",
            MIP_WGSL,
            &mip_bindings,
        )?;
        let copy_bindings = [
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
                count: None,
            },
        ];
        let (copy_pipeline, copy_layout) = shader_pipeline(
            &context,
            "Mesh texture atlas packing",
            ATLAS_COPY_WGSL,
            &copy_bindings,
        )?;
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(fail(error));
        }
        drop(_pipeline_guard);
        *guard = Some(Runtime {
            context,
            source_pipeline,
            source_layout,
            mip_pipeline,
            mip_layout,
            copy_pipeline,
            copy_layout,
        });
    }
    Ok(guard)
}

fn full_mip_count(width: u32, height: u32) -> u32 {
    u32::BITS - width.max(height).leading_zeros()
}

pub(crate) fn reserve_generated_texture(
    context: &Arc<GpuContext>,
    width: u32,
    height: u32,
    with_mips: bool,
    label: &str,
) -> Result<gpu_context::TransientReservation> {
    let mip_count = if with_mips {
        full_mip_count(width, height)
    } else {
        1
    };
    let pixels = (0..mip_count)
        .try_fold(0u64, |sum, level| {
            sum.checked_add(
                u64::from((width >> level).max(1)) * u64::from((height >> level).max(1)),
            )
        })
        .ok_or_else(|| fail("generated mip dimensions overflow"))?;
    let bytes = pixels
        .checked_mul(16)
        .ok_or_else(|| fail("generated mip allocation size overflow"))?;
    if bytes > MAX_TEXTURE_BYTES {
        return Err(fail("generated mip pyramid exceeds memory budget"));
    }
    context.reserve_transient(bytes, label)
}

pub(crate) fn wrap_generated_texture_reserved(
    context: Arc<GpuContext>,
    texture: Arc<wgpu::Texture>,
    width: u32,
    height: u32,
    interpretation: Interpretation,
    encoder: &mut wgpu::CommandEncoder,
    reservation: Option<gpu_context::TransientReservation>,
) -> Result<GpuMeshTexture> {
    let mip_count = full_mip_count(width, height);
    wrap_generated_texture_reserved_levels(GeneratedTextureRequest {
        context,
        texture,
        width,
        height,
        mip_count,
        interpretation,
        encoder,
        reservation,
    })
}

pub(crate) struct GeneratedTextureRequest<'a> {
    pub(crate) context: Arc<GpuContext>,
    pub(crate) texture: Arc<wgpu::Texture>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) mip_count: u32,
    pub(crate) interpretation: Interpretation,
    pub(crate) encoder: &'a mut wgpu::CommandEncoder,
    pub(crate) reservation: Option<gpu_context::TransientReservation>,
}

pub(crate) fn wrap_generated_texture_reserved_levels(
    request: GeneratedTextureRequest<'_>,
) -> Result<GpuMeshTexture> {
    let GeneratedTextureRequest {
        context,
        texture,
        width,
        height,
        mip_count,
        interpretation,
        encoder,
        reservation,
    } = request;
    if width == 0
        || height == 0
        || width > context.device.limits().max_texture_dimension_2d
        || height > context.device.limits().max_texture_dimension_2d
    {
        return Err(fail(
            "generated mesh texture dimensions exceed device limits",
        ));
    }
    if mip_count == 0 || mip_count > full_mip_count(width, height) {
        return Err(fail("invalid generated texture mip count"));
    }
    let pixels = (0..mip_count)
        .try_fold(0u64, |sum, level| {
            sum.checked_add(
                u64::from((width >> level).max(1)) * u64::from((height >> level).max(1)),
            )
        })
        .ok_or_else(|| fail("generated mip dimensions overflow"))?;
    if pixels
        .checked_mul(16)
        .is_none_or(|bytes| bytes > MAX_TEXTURE_BYTES)
    {
        return Err(fail("generated mip pyramid exceeds memory budget"));
    }
    let mut runtime_guard = runtime(context.clone())?;
    let runtime = runtime_guard
        .as_mut()
        .ok_or_else(|| fail("pipeline unavailable"))?;
    let (mut source_width, mut source_height) = (width, height);
    for level in 1..mip_count {
        let target_width = (source_width / 2).max(1);
        let target_height = (source_height / 2).max(1);
        let source_view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("Generated mesh mip source"),
            format: Some(wgpu::TextureFormat::Rgba32Float),
            dimension: Some(wgpu::TextureViewDimension::D2),
            usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
            aspect: wgpu::TextureAspect::All,
            base_mip_level: level - 1,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(1),
        });
        let target_view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("Generated mesh mip target"),
            format: Some(wgpu::TextureFormat::Rgba32Float),
            dimension: Some(wgpu::TextureViewDimension::D2),
            usage: Some(wgpu::TextureUsages::STORAGE_BINDING),
            aspect: wgpu::TextureAspect::All,
            base_mip_level: level,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(1),
        });
        let dimensions = [
            source_width,
            source_height,
            target_width,
            target_height,
            0,
            0,
            0,
            0,
        ];
        let uniform = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Generated mesh mip dimensions"),
                contents: &dimensions
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect::<Vec<_>>(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Generated mesh mip bindings"),
                layout: &runtime.mip_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&source_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&target_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Area-weighted generated mesh mip"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&runtime.mip_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(target_width.div_ceil(8), target_height.div_ceil(8), 1);
        source_width = target_width;
        source_height = target_height;
    }
    drop(runtime_guard);
    Ok(GpuMeshTexture {
        context,
        texture,
        width,
        height,
        mip_count,
        interpretation,
        transient: reservation.map(Mutex::new),
    })
}

/// Copy a resident GPU frame into an atlas-compatible numeric texture and
/// generate its established area-weighted mip chain without reading pixels
/// back to the host.
pub(crate) fn copy_frame_to_mesh_texture(
    frame: &crate::gpu_frame::GpuFrame,
    interpretation: Interpretation,
    with_mips: bool,
) -> Result<Arc<GpuMeshTexture>> {
    let context = frame.context();
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-mesh-texture", &message))?;
    let width = frame.width();
    let height = frame.height();
    let mip_count = if with_mips {
        full_mip_count(width, height)
    } else {
        1
    };
    let reservation = reserve_generated_texture(
        &context,
        width,
        height,
        with_mips,
        "resident material-map texture",
    )?;
    let texture = Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Resident workflow material map and mip chain"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: mip_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    }));
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Copy resident material map and build mips"),
        });
    encoder.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo {
            texture: frame.texture(),
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let wrapped = wrap_generated_texture_reserved_levels(GeneratedTextureRequest {
        context: context.clone(),
        texture,
        width,
        height,
        mip_count,
        interpretation,
        encoder: &mut encoder,
        reservation: Some(reservation),
    })?;
    let submission = context.queue.submit([encoder.finish()]);
    wrapped.track_transient_submission(&submission);
    Ok(Arc::new(wrapped))
}

pub fn upload_decoded(
    decoded: &DecodedRaster,
    interpretation: Interpretation,
    with_mips: bool,
) -> Result<GpuMeshTexture> {
    let expected = u64::from(decoded.width)
        .checked_mul(u64::from(decoded.height))
        .and_then(|pixels| pixels.checked_mul(u64::from(decoded.channels)))
        .and_then(|samples| samples.checked_mul(u64::from(decoded.sample_bits / 8)))
        .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-mesh-texture", "source size overflow"))?;
    if decoded.width == 0
        || decoded.height == 0
        || decoded.width > i32::MAX as u32
        || decoded.height > i32::MAX as u32
        || !matches!(decoded.channels, 1..=4)
        || !matches!(decoded.sample_bits, 8 | 16 | 32)
        || (decoded.channel_order == ChannelOrder::Bgra && decoded.channels != 4)
        || (decoded.channel_order == ChannelOrder::Bgr && decoded.channels != 3)
        || (decoded.alpha_mode == AlphaMode::Premultiplied && !matches!(decoded.channels, 2 | 4))
        || expected != decoded.bytes.len() as u64
        || expected > MAX_SOURCE_BYTES
    {
        return Err(error(
            "UNSUPPORTED_MEDIA_FORMAT",
            "gpu-mesh-texture",
            "source layout is invalid or exceeds upload bounds",
        ));
    }
    let context =
        gpu_context::shared().map_err(|e| error("GPU_UNAVAILABLE", "gpu-mesh-texture", &e))?;
    let limits = context.device.limits();
    if expected > limits.max_storage_buffer_binding_size
        || expected > limits.max_buffer_size
        || decoded.width > limits.max_texture_dimension_2d
        || decoded.height > limits.max_texture_dimension_2d
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-mesh-texture",
            "source exceeds GPU device limits",
        ));
    }
    let mip_count = if with_mips {
        full_mip_count(decoded.width, decoded.height)
    } else {
        1
    };
    let all_pixels = (0..mip_count)
        .try_fold(0u64, |sum, level| {
            sum.checked_add(
                (u64::from(decoded.width >> level).max(1))
                    * (u64::from(decoded.height >> level).max(1)),
            )
        })
        .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-mesh-texture", "mip size overflow"))?;
    let texture_bytes = all_pixels
        .checked_mul(16)
        .filter(|bytes| *bytes <= MAX_TEXTURE_BYTES)
        .ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "gpu-mesh-texture",
                "mip pyramid exceeds memory budget",
            )
        })?;
    let padded = decoded
        .bytes
        .len()
        .checked_add(3)
        .ok_or_else(|| fail("source padding overflow"))?
        & !3;
    if padded as u64 > limits.max_storage_buffer_binding_size
        || padded as u64 > limits.max_buffer_size
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-mesh-texture",
            "aligned source exceeds GPU storage limit",
        ));
    }
    let mut source_bytes = decoded.bytes.to_vec();
    source_bytes.resize(padded, 0);
    let mut runtime_guard = runtime(context.clone())?;
    let runtime = runtime_guard
        .as_mut()
        .ok_or_else(|| fail("pipeline unavailable"))?;
    let source = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Packed mesh source samples"),
            contents: &source_bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let texture = Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("GPU mesh texture and mip pyramid"),
        size: wgpu::Extent3d {
            width: decoded.width,
            height: decoded.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: mip_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    }));
    let first_view = texture.create_view(&wgpu::TextureViewDescriptor {
        label: Some("GPU mesh texture base mip"),
        format: Some(wgpu::TextureFormat::Rgba32Float),
        dimension: Some(wgpu::TextureViewDimension::D2),
        usage: Some(wgpu::TextureUsages::STORAGE_BINDING),
        aspect: wgpu::TextureAspect::All,
        base_mip_level: 0,
        mip_level_count: Some(1),
        base_array_layer: 0,
        array_layer_count: Some(1),
    });
    let params = [
        decoded.width,
        decoded.height,
        decoded.channels,
        decoded.sample_bits,
        decoded.transfer_srgb as u32,
        (interpretation == Interpretation::NumericData) as u32,
        (decoded.channel_order == ChannelOrder::Bgra) as u32,
        match decoded.alpha_mode {
            AlphaMode::Straight => 0,
            AlphaMode::Premultiplied => 1,
            AlphaMode::Opaque => 2,
        },
    ];
    let params = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Mesh source interpretation metadata"),
            contents: &params
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let validation = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Mesh texture sample validation status"),
            contents: &[0; 4],
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let validation_readback = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Mesh texture validation status readback"),
        size: 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let source_bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Mesh texture source bindings"),
            layout: &runtime.source_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: source.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&first_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: validation.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Interpret and mip mesh texture"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Interpret mesh texture samples"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&runtime.source_pipeline);
        pass.set_bind_group(0, &source_bind_group, &[]);
        pass.dispatch_workgroups(decoded.width.div_ceil(8), decoded.height.div_ceil(8), 1);
    }
    let mut source_width = decoded.width;
    let mut source_height = decoded.height;
    for level in 1..mip_count {
        let target_width = (source_width / 2).max(1);
        let target_height = (source_height / 2).max(1);
        let source_view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("Mesh texture mip source"),
            format: Some(wgpu::TextureFormat::Rgba32Float),
            dimension: Some(wgpu::TextureViewDimension::D2),
            usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
            aspect: wgpu::TextureAspect::All,
            base_mip_level: level - 1,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(1),
        });
        let target_view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("Mesh texture mip target"),
            format: Some(wgpu::TextureFormat::Rgba32Float),
            dimension: Some(wgpu::TextureViewDimension::D2),
            usage: Some(wgpu::TextureUsages::STORAGE_BINDING),
            aspect: wgpu::TextureAspect::All,
            base_mip_level: level,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(1),
        });
        let dimensions = [
            source_width,
            source_height,
            target_width,
            target_height,
            0,
            0,
            0,
            0,
        ];
        let uniform = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Mesh mip dimensions"),
                contents: &dimensions
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect::<Vec<_>>(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Mesh mip bindings"),
                layout: &runtime.mip_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&source_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&target_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Area-weighted mesh mip"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&runtime.mip_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(target_width.div_ceil(8), target_height.div_ceil(8), 1);
        source_width = target_width;
        source_height = target_height;
    }
    encoder.copy_buffer_to_buffer(&validation, 0, &validation_readback, 0, 4);
    let submission = context.queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    validation_readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(|e| fail(format!("mesh texture conversion did not finish: {e}")))?;
    rx.recv_timeout(std::time::Duration::from_secs(2))
        .map_err(fail)?
        .map_err(fail)?;
    let status = validation_readback
        .slice(..)
        .get_mapped_range()
        .map_err(fail)?;
    let invalid = u32::from_le_bytes(status[..4].try_into().unwrap()) != 0;
    drop(status);
    validation_readback.unmap();
    drop(runtime_guard);
    if invalid {
        return Err(error(
            "INVALID_MEDIA_SAMPLE",
            "gpu-mesh-texture",
            "source contains nonfinite floating-point samples",
        ));
    }
    let _ = texture_bytes;
    Ok(GpuMeshTexture {
        context,
        texture,
        width: decoded.width,
        height: decoded.height,
        mip_count,
        interpretation,
        transient: None,
    })
}

pub fn upload_decoded_cached(
    cache_key: &str,
    decoded: &DecodedRaster,
    interpretation: Interpretation,
    with_mips: bool,
) -> Result<Arc<GpuMeshTexture>> {
    if cache_key.is_empty() || cache_key.len() > 2048 {
        return Err(error(
            "INVALID_VALUE",
            "gpu-mesh-texture.cache",
            "invalid cache key",
        ));
    }
    let context =
        gpu_context::shared().map_err(|e| error("GPU_UNAVAILABLE", "gpu-mesh-texture", &e))?;
    let cache_generation = CACHE_GENERATION.load(Ordering::SeqCst);
    let device_identity = Arc::as_ptr(&context) as usize;
    let key = format!(
        "{cache_key}:{}x{}:channels={}:bits={}:srgb={}:order={}:alpha={}:interpretation={}:mips={}:device={device_identity:x}",
        decoded.width,
        decoded.height,
        decoded.channels,
        decoded.sample_bits,
        decoded.transfer_srgb as u8,
        decoded.channel_order as u8,
        decoded.alpha_mode as u8,
        interpretation as u8,
        with_mips as u8
    );
    let cache = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    {
        let mut cache = cache.lock().map_err(fail)?;
        if let Some(index) = cache.iter().position(|(cached, _, _)| cached == &key) {
            let entry = cache.remove(index);
            let texture = entry.1.clone();
            cache.push(entry);
            return Ok(texture);
        }
    }
    let texture = Arc::new(upload_decoded(decoded, interpretation, with_mips)?);
    #[cfg(test)]
    pause_before_cache_publish_for_test();
    let bytes = texture.atlas_texel_count() as u64 * 16;
    if bytes <= MAX_TEXTURE_BYTES {
        let mut cache = cache.lock().map_err(fail)?;
        // A purge may race an upload after its initial lookup. The returned
        // texture is still valid for this caller, but an upload from the old
        // generation must not repopulate the freshly purged cache.
        if !cache_generation_is_current(cache_generation) {
            return Ok(texture);
        }
        let mut total = cache.iter().map(|(_, _, bytes)| *bytes).sum::<u64>();
        while total.saturating_add(bytes) > MAX_TEXTURE_BYTES && !cache.is_empty() {
            total = total.saturating_sub(cache.remove(0).2);
        }
        cache.push((key, texture.clone(), bytes));
    }
    Ok(texture)
}

pub fn purge() {
    CACHE_GENERATION.fetch_add(1, Ordering::SeqCst);
    if let Some(cache) = CACHE.get() {
        if let Ok(mut cache) = cache.lock() {
            cache.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_mesh_texture_shaders_pass_naga_parse_and_validation() {
        for (name, source) in [
            ("source", SOURCE_WGSL),
            ("mip", MIP_WGSL),
            ("atlas-copy", ATLAS_COPY_WGSL),
        ] {
            let module = wgpu::naga::front::wgsl::parse_str(source).unwrap_or_else(|error| {
                panic!(
                    "{name} shader parse error: {}",
                    error.emit_to_string(source)
                )
            });
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|error| panic!("{name} shader validation error: {error:?}"));
        }
    }

    #[test]
    fn mip_count_is_bounded_and_includes_odd_dimension_chain() {
        assert_eq!(full_mip_count(1, 1), 1);
        assert_eq!(full_mip_count(7, 3), 3);
    }

    #[test]
    fn purge_generation_rejects_in_flight_cache_publication() {
        let captured = CACHE_GENERATION.load(Ordering::SeqCst);
        CACHE_GENERATION.fetch_add(1, Ordering::SeqCst);
        assert!(!cache_generation_is_current(captured));
        let current = CACHE_GENERATION.load(Ordering::SeqCst);
        assert!(cache_generation_is_current(current));
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn native_purge_during_upload_does_not_repopulate_mesh_texture_cache() {
        let decoded = DecodedRaster::from_dynamic_image(
            &image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                1,
                1,
                image::Rgba([32, 64, 128, 255]),
            )),
            true,
        )
        .unwrap();
        let key = format!("purge-race-mesh-{}", std::process::id());
        let (entered, reached) = std::sync::mpsc::sync_channel(1);
        let barrier = CachePublishBarrier {
            entered,
            resume: Arc::new(std::sync::Barrier::new(2)),
        };
        *CACHE_PUBLISH_BARRIER_TEST
            .get_or_init(Default::default)
            .lock()
            .unwrap() = Some(barrier.clone());
        let worker_key = key.clone();
        let worker_source = decoded.clone();
        let worker = std::thread::spawn(move || {
            upload_decoded_cached(&worker_key, &worker_source, Interpretation::Color, false)
        });
        reached
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("upload did not reach the cache publication barrier");
        purge();
        barrier.resume.wait();
        let first = worker.join().unwrap().unwrap();
        *CACHE_PUBLISH_BARRIER_TEST
            .get_or_init(Default::default)
            .lock()
            .unwrap() = None;
        let cache_contains = || {
            CACHE.get().is_some_and(|cache| {
                cache
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(cached, _, _)| cached.starts_with(&key))
            })
        };
        assert!(
            !cache_contains(),
            "old in-flight upload repopulated a purged cache"
        );
        let second = upload_decoded_cached(&key, &decoded, Interpretation::Color, false).unwrap();
        assert!(
            !Arc::ptr_eq(&first, &second),
            "post-purge request must upload again"
        );
        assert!(
            cache_contains(),
            "fresh upload should populate the current generation"
        );
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn native_gpu_mesh_texture_color_data_and_odd_mips_match_oracles() {
        let color = image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(3, 1, vec![128, 0, 0, 128, 255, 0, 0, 0, 255, 0, 0, 255])
                .unwrap(),
        );
        let decoded = DecodedRaster::from_dynamic_image(&color, true).unwrap();
        let color = upload_decoded(&decoded, Interpretation::Color, true).unwrap();
        let base = color.readback_level(0).unwrap();
        let alpha = 128.0f32 / 255.0;
        let expected = ((128.0f32 / 255.0 + 0.055) / 1.055).powf(2.4) * alpha;
        assert!((base[0][0] - expected).abs() < 0.002);
        assert!((base[0][3] - alpha).abs() < 0.002);
        assert_eq!(base[1], [0.0; 4]);
        let last = ((255.0f32 / 255.0 + 0.055) / 1.055).powf(2.4);
        let mip = color.readback_level(1).unwrap();
        assert!((mip[0][0] - ((expected + last) / 3.0)).abs() < 0.003);
        assert!((mip[0][3] - ((alpha + 0.0 + 1.0) / 3.0)).abs() < 0.003);
        assert_eq!(color.atlas_texel_count(), 4);
        let prefix_sentinel = 0x3f12_3456u32;
        let suffix_sentinel = 0x4012_3456u32;
        let atlas_words = [prefix_sentinel]
            .into_iter()
            .chain([0xdead_beefu32; 16])
            .chain([suffix_sentinel])
            .collect::<Vec<_>>();
        let atlas_bytes = atlas_words
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect::<Vec<_>>();
        let atlas_buffer =
            color
                .context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Mesh atlas copy oracle"),
                    contents: &atlas_bytes,
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::COPY_DST,
                });
        let mut encoder = color
            .context
            .device
            .create_command_encoder(&Default::default());
        color
            .encode_atlas_copy_at_word_offset(&mut encoder, &atlas_buffer, 1)
            .unwrap();
        let readback = color.context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Mesh atlas copy readback oracle"),
            size: atlas_bytes.len() as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&atlas_buffer, 0, &readback, 0, atlas_bytes.len() as u64);
        let submission = color.context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        color
            .context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let packed = readback.slice(..).get_mapped_range().unwrap();
        let actual_words: Vec<u32> = packed
            .chunks_exact(4)
            .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
            .collect();
        let expected: Vec<f32> = base
            .iter()
            .chain(mip.iter())
            .flat_map(|pixel| pixel.iter().copied())
            .collect();
        assert_eq!(
            actual_words[0], prefix_sentinel,
            "unaligned prefix was overwritten"
        );
        assert_eq!(actual_words.last().copied(), Some(suffix_sentinel));
        let actual = actual_words[1..17]
            .iter()
            .map(|word| f32::from_bits(*word))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
        drop(packed);
        readback.unmap();

        let data = image::DynamicImage::ImageRgb8(
            image::RgbImage::from_raw(2, 1, vec![128, 64, 32, 255, 1, 2]).unwrap(),
        );
        let decoded = DecodedRaster::from_dynamic_image(&data, true).unwrap();
        let data = upload_decoded(&decoded, Interpretation::NumericData, false).unwrap();
        assert_eq!(
            data.readback_level(0).unwrap(),
            vec![
                [128.0 / 255.0, 64.0 / 255.0, 32.0 / 255.0, 1.0],
                [1.0, 1.0 / 255.0, 2.0 / 255.0, 1.0],
            ]
        );

        let bgra = DecodedRaster::from_packed(
            1,
            1,
            4,
            8,
            true,
            ChannelOrder::Bgra,
            AlphaMode::Premultiplied,
            vec![16, 32, 64, 128],
        )
        .unwrap();
        let numeric = upload_decoded(&bgra, Interpretation::NumericData, false).unwrap();
        let output = numeric.readback_level(0).unwrap()[0];
        assert!((output[0] - 128.0 / 255.0).abs() < 0.003);
        assert!((output[1] - 64.0 / 255.0).abs() < 0.003);
        assert!((output[2] - 32.0 / 255.0).abs() < 0.003);
        assert_eq!(output[3], 1.0);
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU; checks exact u8 numeric normalization before material sampling"]
    fn native_numeric_u8_normalization_matches_cpu_f32_division_for_all_bytes() {
        let decoded = DecodedRaster::from_packed(
            256,
            1,
            1,
            8,
            false,
            ChannelOrder::Native,
            AlphaMode::Opaque,
            (0u8..=255).collect(),
        )
        .unwrap();
        let texture = upload_decoded(&decoded, Interpretation::NumericData, false).unwrap();
        let actual = texture.readback_level(0).unwrap();
        assert_eq!(actual.len(), 256);
        let mut mismatches = Vec::new();
        for (byte, pixel) in actual.iter().enumerate() {
            let expected = byte as f32 / 255.0;
            if [pixel[0], pixel[1], pixel[2]]
                .iter()
                .any(|channel| channel.to_bits() != expected.to_bits())
            {
                mismatches.push((
                    byte,
                    pixel[0],
                    expected,
                    pixel[0].to_bits(),
                    expected.to_bits(),
                ));
            }
            assert_eq!(pixel[3], 1.0);
        }
        let mismatch_bytes = mismatches
            .iter()
            .map(|(byte, _, _, _, _)| *byte)
            .collect::<Vec<_>>();
        assert!(
            mismatches.is_empty(),
            "u8 normalization mismatch count={} bytes={mismatch_bytes:?} first={:?}",
            mismatches.len(),
            mismatches.first()
        );
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn native_gpu_rejects_nonfinite_numeric_data_before_caching() {
        let source = image::DynamicImage::ImageRgb32F(
            image::ImageBuffer::from_raw(1, 1, vec![f32::INFINITY, 0.0, 0.0]).unwrap(),
        );
        let decoded = DecodedRaster::from_dynamic_image(&source, false).unwrap();
        assert!(upload_decoded_cached(
            "mesh-invalid-float",
            &decoded,
            Interpretation::NumericData,
            true
        )
        .is_err());
        assert!(CACHE.get().is_none_or(|cache| {
            cache
                .lock()
                .unwrap()
                .iter()
                .all(|(key, _, _)| !key.starts_with("mesh-invalid-float:"))
        }));
    }
}
