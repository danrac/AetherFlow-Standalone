//! GPU finishing for stored single-channel Roto coverage assets.
//!
//! The PNG decoder supplies the authored Luma16 samples. Normalization,
//! morphology, feathering, and matte controls execute on the shared GPU.

use crate::{
    error,
    gpu_context::{self, GpuContext, TransientReservation},
    roto::{Finish, Frame},
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const MAX_MATTE_BYTES: u64 = 512 * 1024 * 1024;

const SHADER: &str = r#"
struct Params {
  width: u32,
  height: u32,
  operation: u32,
  radius: u32,
  horizontal: u32,
  invert: u32,
  raw_max: u32,
  pad0: u32,
  contrast: f32,
  gamma: f32,
  amount: f32,
  pad1: f32,
}
@group(0) @binding(0) var raw_coverage: texture_2d<u32>;
@group(0) @binding(1) var source_coverage: texture_2d<f32>;
@group(0) @binding(2) var destination: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var<uniform> params: Params;

fn clamp_index(value: i32, limit: u32) -> i32 {
  return clamp(value, 0, i32(limit) - 1);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  if gid.x >= params.width || gid.y >= params.height { return; }
  let pos = vec2<i32>(gid.xy);
  var value = 0.0;
  if params.operation == 0u {
    value = f32(textureLoad(raw_coverage, pos, 0).r) / f32(params.raw_max);
  } else if params.operation == 1u || params.operation == 2u || params.operation == 3u {
    if params.operation == 1u { value = 0.0; }
    if params.operation == 2u { value = 1.0; }
    if params.operation == 3u { value = 0.0; }
    var count = 0u;
    for (var offset = -i32(params.radius); offset <= i32(params.radius); offset += 1) {
      var sample_pos = pos;
      if params.horizontal != 0u {
        sample_pos.x = clamp_index(pos.x + offset, params.width);
      } else {
        sample_pos.y = clamp_index(pos.y + offset, params.height);
      }
      let sample = textureLoad(source_coverage, sample_pos, 0).r;
      if params.operation == 1u { value = max(value, sample); }
      if params.operation == 2u { value = min(value, sample); }
      if params.operation == 3u { value += sample; count += 1u; }
    }
    if params.operation == 3u { value /= f32(count); }
  } else {
    value = clamp((textureLoad(source_coverage, pos, 0).r - 0.5) * params.contrast + 0.5, 0.0, 1.0);
    value = pow(value, 1.0 / params.gamma);
    if params.invert != 0u { value = 1.0 - value; }
    value = 1.0 - params.amount + value * params.amount;
  }
  textureStore(destination, pos, vec4<f32>(value, 0.0, 0.0, 1.0));
}
"#;

const ALPHA16_SHADER: &str = r#"
struct Params { width: u32, height: u32, pair_count: u32, pad: u32 }
@group(0) @binding(0) var source_coverage: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> output_words: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read_write> status: array<atomic<u32>>;

fn quantize(value: f32) -> u32 {
  let exponent = bitcast<u32>(value) & 0x7f800000u;
  if exponent == 0x7f800000u || value < 0.0 || value > 1.0 {
    atomicStore(&status[0], 1u);
    return 0u;
  }
  return u32(floor(value * 65535.0 + 0.5));
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let pair = gid.x;
  if pair >= params.pair_count { return; }
  let first = pair * 2u;
  let pixel_count = params.width * params.height;
  let first_pos = vec2<i32>(i32(first % params.width), i32(first / params.width));
  let first_value = quantize(textureLoad(source_coverage, first_pos, 0).r);
  var second_value = 0u;
  if first + 1u < pixel_count {
    let second = first + 1u;
    let second_pos = vec2<i32>(i32(second % params.width), i32(second / params.width));
    second_value = quantize(textureLoad(source_coverage, second_pos, 0).r);
  }
  // The mapped bytes are PNG's required big-endian scalar stream even on
  // little-endian hosts: each u32 is laid out as [hi0, lo0, hi1, lo1].
  output_words[pair] = ((first_value >> 8u) & 255u)
    | ((first_value & 255u) << 8u)
    | (((second_value >> 8u) & 255u) << 16u)
    | ((second_value & 255u) << 24u);
}
"#;

struct Pipeline {
    context: Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    compute: wgpu::ComputePipeline,
}

static PIPELINE: OnceLock<Mutex<Option<Arc<Pipeline>>>> = OnceLock::new();

struct Alpha16Pipeline {
    context: Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    compute: wgpu::ComputePipeline,
}

static ALPHA16_PIPELINE: OnceLock<Mutex<Option<Arc<Alpha16Pipeline>>>> = OnceLock::new();

/// A finished matte kept as a device-resident scalar coverage texture.
pub struct GpuRotoMatte {
    context: Arc<GpuContext>,
    texture: Arc<wgpu::Texture>,
    width: u32,
    height: u32,
    reservation: Mutex<TransientReservation>,
}

impl GpuRotoMatte {
    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn context(&self) -> Arc<GpuContext> {
        self.context.clone()
    }

    pub fn texture(&self) -> Arc<wgpu::Texture> {
        self.texture.clone()
    }

    pub fn view(&self) -> wgpu::TextureView {
        self.texture.create_view(&Default::default())
    }

    /// Keep the resident output charged until its last consuming submission completes.
    pub fn track_transient_submission(&self, submission: &wgpu::SubmissionIndex) {
        if let Ok(mut reservation) = self.reservation.lock() {
            reservation.track_submission(submission);
        }
    }
}

fn alpha16_pipeline(context: Arc<GpuContext>) -> Result<Arc<Alpha16Pipeline>> {
    let cache = ALPHA16_PIPELINE.get_or_init(Default::default);
    let mut slot = cache.lock().map_err(|_| {
        fail(
            "GPU_ROTO_MATTE_ERROR",
            "alpha16 pipeline cache lock poisoned",
        )
    })?;
    if let Some(existing) = slot.as_ref() {
        if !Arc::ptr_eq(&existing.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "Roto export pipeline belongs to a different GPU context",
            ));
        }
        return Ok(existing.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_ROTO_MATTE_ERROR", "pipeline lock poisoned"))?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Roto alpha16 export ABI"),
            entries: &[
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
                        min_binding_size: wgpu::BufferSize::new(4),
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
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Roto alpha16 export layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Roto alpha16 export WGSL"),
            source: wgpu::ShaderSource::Wgsl(ALPHA16_SHADER.into()),
        });
    let compute = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU Roto alpha16 export"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    drop(_pipeline_guard);
    let created = Arc::new(Alpha16Pipeline {
        context,
        layout,
        compute,
    });
    *slot = Some(created.clone());
    Ok(created)
}

/// Quantize a resident finished matte and map only the packed PNG L16 scalar
/// payload. The returned byte stream is big-endian as required by PNG.
pub fn quantize_alpha16_png_bytes(
    matte: &GpuRotoMatte,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>> {
    if cancelled() {
        return Err(fail("CANCELLED", "Roto matte export was cancelled"));
    }
    let context = matte.context();
    context
        .ensure_healthy()
        .map_err(|e| fail("GPU_DEVICE_LOST", e))?;
    let sample_count = u64::from(matte.width)
        .checked_mul(u64::from(matte.height))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "matte export dimensions overflow"))?;
    let byte_count = sample_count
        .checked_mul(2)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "matte export byte count overflow"))?;
    let word_count = sample_count.div_ceil(2);
    let word_bytes = word_count
        .checked_mul(4)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "matte export buffer size overflow"))?;
    if byte_count > MAX_MATTE_BYTES || word_bytes > context.device.limits().max_buffer_size {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "matte export exceeds GPU buffer limits",
        ));
    }
    if word_count > u64::from(context.device.limits().max_compute_workgroups_per_dimension) * 64
        || word_bytes > context.device.limits().max_storage_buffer_binding_size
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "matte export exceeds GPU dispatch or storage limits",
        ));
    }
    let reservation =
        context.reserve_transient(word_bytes * 2 + 8, "Roto matte alpha16 readback")?;
    let pipeline = alpha16_pipeline(context.clone())?;
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Packed big-endian Roto alpha16"),
        size: word_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Roto alpha16 scalar readback"),
        size: word_bytes + 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let params = [matte.width, matte.height, word_count as u32, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let uniform = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Roto alpha16 export dimensions"),
            contents: &params,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let status = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Roto alpha16 validation status"),
            contents: &0u32.to_le_bytes(),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let source_view = matte.view();
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Roto alpha16 export bind group"),
            layout: &pipeline.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: status.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Roto alpha16 packed scalar readback"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Roto alpha16 quantization"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline.compute);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups((word_count as u32).div_ceil(64), 1, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, word_bytes);
    encoder.copy_buffer_to_buffer(&status, 0, &readback, word_bytes, 4);
    let submission = context.queue.submit([encoder.finish()]);
    matte.track_transient_submission(&submission);
    let mut reservation = reservation;
    reservation.track_submission(&submission);
    let slice = readback.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    receiver
        .recv()
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    context
        .ensure_healthy()
        .map_err(|e| fail("GPU_DEVICE_LOST", e))?;
    let mapped = slice
        .get_mapped_range()
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    if cancelled() {
        drop(mapped);
        readback.unmap();
        return Err(fail("CANCELLED", "Roto matte export was cancelled"));
    }
    let status = u32::from_le_bytes(
        mapped[word_bytes as usize..word_bytes as usize + 4]
            .try_into()
            .unwrap(),
    );
    if status != 0 {
        drop(mapped);
        readback.unmap();
        return Err(fail(
            "INVALID_VALUE",
            "finished Roto matte contains nonfinite or out-of-range coverage",
        ));
    }
    let bytes = mapped[..byte_count as usize].to_vec();
    drop(mapped);
    readback.unmap();
    Ok(bytes)
}

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-roto-matte", &message.to_string())
}

fn pipeline(context: Arc<GpuContext>) -> Result<Arc<Pipeline>> {
    let cache = PIPELINE.get_or_init(Default::default);
    let mut slot = cache
        .lock()
        .map_err(|_| fail("GPU_ROTO_MATTE_ERROR", "pipeline cache lock poisoned"))?;
    if let Some(existing) = slot.as_ref() {
        if !Arc::ptr_eq(&existing.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "Roto matte pipeline belongs to a different GPU context",
            ));
        }
        return Ok(existing.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_ROTO_MATTE_ERROR", "pipeline lock poisoned"))?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GPU Roto matte finish ABI"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::R32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(48),
                    },
                    count: None,
                },
            ],
        });
    let layout_pipeline = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("GPU Roto matte finish pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GPU Roto matte finish WGSL"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
    let compute = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU Roto matte finish"),
            layout: Some(&layout_pipeline),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    drop(_pipeline_guard);
    let created = Arc::new(Pipeline {
        context,
        layout,
        compute,
    });
    *slot = Some(created.clone());
    Ok(created)
}

/// Decode the stored, project-owned Luma16 matte and finish it on the GPU.
pub fn load(
    doc: &crate::document::Document,
    frame: &Frame,
    finish: &Finish,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuRotoMatte> {
    let path = doc
        .assets
        .iter()
        .find(|asset| asset.id == frame.alpha)
        .and_then(|asset| asset.path.as_deref())
        .ok_or_else(|| fail("MISSING_MEDIA", "project-owned Roto matte is missing"))?;
    let path = std::path::Path::new(path);
    if crate::roto::hash(path)? != frame.alpha_hash {
        return Err(fail("INVALID_VALUE", "Roto matte asset hash changed"));
    }
    let decoded = image::open(path).map_err(|e| fail("IMAGE_DECODE_ERROR", e))?;
    let image::DynamicImage::ImageLuma16(image) = decoded else {
        return Err(fail(
            "UNSUPPORTED_FORMAT",
            "Roto matte asset must use the stored Luma16 format",
        ));
    };
    let (width, height) = image.dimensions();
    if [width, height] != frame.size {
        return Err(fail("INVALID_VALUE", "Roto matte dimensions changed"));
    }
    let bytes = image
        .into_raw()
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    finish_luma16(width, height, &bytes, finish, cancelled)
}

/// Decode the stored segmentation image and upload its scalar values without
/// CPU pixel expansion or matte finishing. Luma8 and Luma16 are supported.
pub fn load_segmentation(
    doc: &crate::document::Document,
    frame: &Frame,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuRotoMatte> {
    let path = doc
        .assets
        .iter()
        .find(|asset| asset.id == frame.segmentation)
        .and_then(|asset| asset.path.as_deref())
        .ok_or_else(|| {
            fail(
                "MISSING_MEDIA",
                "project-owned Roto segmentation is missing",
            )
        })?;
    let path = std::path::Path::new(path);
    if crate::roto::hash(path)? != frame.segmentation_hash {
        return Err(fail(
            "INVALID_VALUE",
            "Roto segmentation asset hash changed",
        ));
    }
    let decoded = image::open(path).map_err(|e| fail("IMAGE_DECODE_ERROR", e))?;
    match decoded {
        image::DynamicImage::ImageLuma8(image) => {
            let (width, height) = image.dimensions();
            if [width, height] != frame.size {
                return Err(fail(
                    "INVALID_VALUE",
                    "Roto segmentation dimensions changed",
                ));
            }
            upload_samples(
                width,
                height,
                &image.into_raw(),
                8,
                &Finish::default(),
                cancelled,
                false,
            )
        }
        image::DynamicImage::ImageLuma16(image) => {
            let (width, height) = image.dimensions();
            if [width, height] != frame.size {
                return Err(fail(
                    "INVALID_VALUE",
                    "Roto segmentation dimensions changed",
                ));
            }
            let bytes = image
                .into_raw()
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            upload_samples(
                width,
                height,
                &bytes,
                16,
                &Finish::default(),
                cancelled,
                false,
            )
        }
        _ => Err(fail(
            "UNSUPPORTED_FORMAT",
            "Roto segmentation must use a single-channel Luma8 or Luma16 image",
        )),
    }
}

/// Finish tightly packed little-endian Luma16 samples on the shared GPU.
pub fn finish_luma16(
    width: u32,
    height: u32,
    luma16_le: &[u8],
    finish: &Finish,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuRotoMatte> {
    upload_samples(width, height, luma16_le, 16, finish, cancelled, true)
}

fn upload_samples(
    width: u32,
    height: u32,
    samples: &[u8],
    bit_depth: u32,
    finish: &Finish,
    cancelled: &dyn Fn() -> bool,
    apply_finish: bool,
) -> Result<GpuRotoMatte> {
    let context = gpu_context::shared().map_err(|e| fail("GPU_UNAVAILABLE", e))?;
    let device_limits = context.device.limits();
    let sample_count = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto matte dimensions overflow"))?;
    let bytes_per_sample = u64::from(bit_depth / 8);
    let input_bytes = sample_count
        .checked_mul(bytes_per_sample)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto matte input size overflow"))?;
    let texture_bytes = sample_count
        .checked_mul(4)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto matte output size overflow"))?;
    let pass_count = 1 + if apply_finish {
        1 + 2 * u64::from(finish.shift != 0) + 2 * u64::from(finish.feather > 0)
    } else {
        0
    };
    let uniform_bytes = pass_count * 48;
    let scratch_bytes = input_bytes
        .checked_add(
            texture_bytes
                .checked_mul(2)
                .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto matte scratch size overflow"))?,
        )
        .and_then(|bytes| bytes.checked_add(uniform_bytes))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto matte allocation size overflow"))?;
    let gamma = finish.gamma as f32;
    let contrast = finish.contrast as f32;
    let amount = finish.amount as f32;
    if width == 0
        || height == 0
        || width > device_limits.max_texture_dimension_2d
        || height > device_limits.max_texture_dimension_2d
        || !matches!(bit_depth, 8 | 16)
        || input_bytes as usize != samples.len()
        || texture_bytes > MAX_MATTE_BYTES
        || input_bytes > device_limits.max_buffer_size
        || !gamma.is_finite()
        || !(0.1..=5.0).contains(&gamma)
        || !contrast.is_finite()
        || !(0.1..=5.0).contains(&contrast)
        || !amount.is_finite()
        || !(0.0..=1.0).contains(&amount)
        || finish.shift.unsigned_abs() > 16
        || finish.feather > 16
    {
        return Err(fail(
            "INVALID_VALUE",
            "Roto matte dimensions, sample depth, or controls are invalid",
        ));
    }
    if cancelled() {
        return Err(fail("CANCELLED", "Roto matte finishing was cancelled"));
    }
    let mut output_reservation = context.reserve_transient(texture_bytes, "finished Roto matte")?;
    let scratch_reservation =
        context.reserve_transient(scratch_bytes, "Roto matte source and scratch textures")?;
    let pipeline = pipeline(context.clone())?;
    let raw = context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Raw Roto Luma16 source"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if bit_depth == 8 {
            wgpu::TextureFormat::R8Uint
        } else {
            wgpu::TextureFormat::R16Uint
        },
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    context.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &raw,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        samples,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * bit_depth / 8),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let make_texture = |label: &'static str| {
        Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        }))
    };
    let texture_a = make_texture("Roto matte finish scratch A");
    let texture_b = make_texture("Roto matte finish scratch B");
    let output = make_texture("GPU-finished Roto matte coverage");
    let raw_view = raw.create_view(&Default::default());
    let views = [
        texture_a.create_view(&Default::default()),
        texture_b.create_view(&Default::default()),
        output.create_view(&Default::default()),
    ];
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPU Roto matte finishing passes"),
        });
    let mut passes = vec![(0, 0, true, !apply_finish)];
    if apply_finish && finish.shift != 0 {
        let operation = if finish.shift > 0 { 1 } else { 2 };
        let radius = finish.shift.unsigned_abs();
        passes.push((operation, radius, true, false));
        passes.push((operation, radius, false, false));
    }
    if apply_finish && finish.feather > 0 {
        passes.push((3, finish.feather, true, false));
        passes.push((3, finish.feather, false, false));
    }
    if apply_finish {
        passes.push((4, 0, true, true));
    }
    let mut current = 0usize;
    let mut target = 1usize;
    for (operation, radius, horizontal, final_pass) in passes {
        let destination_index = if final_pass { 2 } else { target };
        let params = encode_params(
            width,
            height,
            operation,
            radius,
            horizontal,
            finish,
            if bit_depth == 8 { 255 } else { 65535 },
        );
        let uniform = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Roto matte pass parameters"),
                contents: &params,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("GPU Roto matte pass"),
                layout: &pipeline.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&raw_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&views[current]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&views[destination_index]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Roto matte GPU pixel pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline.compute);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
        drop(pass);
        if !final_pass {
            current = destination_index;
            target = 1 - destination_index;
        }
    }
    let submission = context.queue.submit([encoder.finish()]);
    output_reservation.track_submission(&submission);
    let matte = GpuRotoMatte {
        context,
        texture: output,
        width,
        height,
        reservation: Mutex::new(output_reservation),
    };
    let mut scratch_reservation = scratch_reservation;
    scratch_reservation.track_submission(&submission);
    drop(scratch_reservation);
    Ok(matte)
}

fn encode_params(
    width: u32,
    height: u32,
    operation: u32,
    radius: u32,
    horizontal: bool,
    finish: &Finish,
    raw_max: u32,
) -> [u8; 48] {
    let mut result = [0u8; 48];
    for (index, value) in [width, height, operation, radius].into_iter().enumerate() {
        result[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    result[16..20].copy_from_slice(&u32::from(horizontal).to_le_bytes());
    result[20..24].copy_from_slice(&u32::from(finish.invert).to_le_bytes());
    result[24..28].copy_from_slice(&raw_max.to_le_bytes());
    result[32..36].copy_from_slice(&(finish.contrast as f32).to_le_bytes());
    result[36..40].copy_from_slice(&(finish.gamma as f32).to_le_bytes());
    result[40..44].copy_from_slice(&(finish.amount as f32).to_le_bytes());
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cpu_finish(width: u32, height: u32, samples: &[u16], finish: &Finish) -> Vec<f32> {
        let mut alpha = samples
            .iter()
            .map(|sample| *sample as f32 / 65535.0)
            .collect::<Vec<_>>();
        if finish.shift != 0 {
            let radius = finish.shift.unsigned_abs() as i32;
            for horizontal in [true, false] {
                let source = alpha.clone();
                for y in 0..height as i32 {
                    for x in 0..width as i32 {
                        let mut value = if finish.shift > 0 { 0.0f32 } else { 1.0f32 };
                        for offset in -radius..=radius {
                            let (sample_x, sample_y) = if horizontal {
                                ((x + offset).clamp(0, width as i32 - 1), y)
                            } else {
                                (x, (y + offset).clamp(0, height as i32 - 1))
                            };
                            let sample =
                                source[(sample_y as u32 * width + sample_x as u32) as usize];
                            value = if finish.shift > 0 {
                                value.max(sample)
                            } else {
                                value.min(sample)
                            };
                        }
                        alpha[(y as u32 * width + x as u32) as usize] = value;
                    }
                }
            }
        }
        if finish.feather > 0 {
            let radius = finish.feather as i32;
            for horizontal in [true, false] {
                let source = alpha.clone();
                for y in 0..height as i32 {
                    for x in 0..width as i32 {
                        let mut value = 0.0f32;
                        for offset in -radius..=radius {
                            let (sample_x, sample_y) = if horizontal {
                                ((x + offset).clamp(0, width as i32 - 1), y)
                            } else {
                                (x, (y + offset).clamp(0, height as i32 - 1))
                            };
                            value += source[(sample_y as u32 * width + sample_x as u32) as usize];
                        }
                        alpha[(y as u32 * width + x as u32) as usize] =
                            value / (2 * radius + 1) as f32;
                    }
                }
            }
        }
        for value in &mut alpha {
            *value = (((*value as f64 - 0.5) * finish.contrast + 0.5)
                .clamp(0.0, 1.0)
                .powf(1.0 / finish.gamma)) as f32;
            if finish.invert {
                *value = 1.0 - *value;
            }
            *value = 1.0 - finish.amount as f32 + *value * finish.amount as f32;
        }
        alpha
    }

    fn readback(mask: &GpuRotoMatte) -> Vec<f32> {
        let context = mask.context();
        let row_bytes = mask.width * 4;
        let stride = row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Roto matte oracle readback"),
            size: u64::from(stride) * u64::from(mask.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Roto matte oracle readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &mask.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(mask.height),
                },
            },
            wgpu::Extent3d {
                width: mask.width,
                height: mask.height,
                depth_or_array_layers: 1,
            },
        );
        let submission = context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(20)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let mapped = buffer.slice(..).get_mapped_range().unwrap();
        let mut values = Vec::with_capacity((mask.width * mask.height) as usize);
        for row in 0..mask.height as usize {
            let bytes = &mapped[row * stride as usize..][..row_bytes as usize];
            values.extend(
                bytes
                    .chunks_exact(4)
                    .map(|value| f32::from_le_bytes(value.try_into().unwrap())),
            );
        }
        drop(mapped);
        buffer.unmap();
        values
    }

    #[test]
    fn roto_matte_shader_is_valid_wgsl() {
        let module = wgpu::naga::front::wgsl::parse_str(SHADER).unwrap();
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }

    #[test]
    fn alpha16_export_shader_is_valid_wgsl() {
        let module = wgpu::naga::front::wgsl::parse_str(ALPHA16_SHADER).unwrap();
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }

    #[test]
    fn segmentation_normalization_accepts_luma8_and_luma16() {
        assert_eq!(
            encode_params(1, 1, 0, 0, true, &Finish::default(), 255)[24..28],
            255u32.to_le_bytes()
        );
        assert_eq!(
            encode_params(1, 1, 0, 0, true, &Finish::default(), 65535)[24..28],
            65535u32.to_le_bytes()
        );
    }

    #[test]
    #[ignore = "requires native GPU; run from GPU validation"]
    fn native_roto_segmentation_upload_preserves_luma8_and_luma16_values() {
        let width = 7;
        let height = 3;
        let finish = Finish::default();
        let luma8 = (0..width * height)
            .map(|index| ((index * 37 + 11) % 256) as u8)
            .collect::<Vec<_>>();
        let output8 = upload_samples(width, height, &luma8, 8, &finish, &|| false, false).unwrap();
        let actual8 = readback(&output8);
        let expected8 = luma8
            .iter()
            .map(|value| *value as f32 / 255.0)
            .collect::<Vec<_>>();
        for (actual, expected) in actual8.iter().zip(&expected8) {
            assert!(
                (actual - expected).abs() <= 2e-7,
                "Luma8 normalization {actual} != {expected}"
            );
        }

        let luma16 = (0..width * height)
            .map(|index| ((index * 7919 + 203) % 65536) as u16)
            .collect::<Vec<_>>();
        let bytes16 = luma16
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>();
        let output16 =
            upload_samples(width, height, &bytes16, 16, &finish, &|| false, false).unwrap();
        let actual16 = readback(&output16);
        let expected16 = luma16
            .iter()
            .map(|value| *value as f32 / 65535.0)
            .collect::<Vec<_>>();
        for (actual, expected) in actual16.iter().zip(&expected16) {
            assert!(
                (actual - expected).abs() <= 2e-7,
                "Luma16 normalization {actual} != {expected}"
            );
        }
    }

    #[test]
    #[ignore = "requires native GPU; run from GPU validation"]
    fn native_roto_matte_finish_matches_cpu_edge_and_control_oracle() {
        let width = 9;
        let height = 7;
        let samples = (0..width * height)
            .map(|index| match index % 9 {
                0 => 0,
                1 => u16::MAX,
                _ => ((index * 7919 + 203) % 65536) as u16,
            })
            .collect::<Vec<_>>();
        let bytes = samples
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect::<Vec<_>>();
        let finish = Finish {
            shift: 2,
            feather: 1,
            gamma: 1.4,
            contrast: 1.3,
            invert: true,
            amount: 0.83,
        };
        let expected = cpu_finish(width, height, &samples, &finish);
        let actual = finish_luma16(width, height, &bytes, &finish, &|| false).unwrap();
        assert_eq!((actual.width(), actual.height()), (width, height));
        let actual = readback(&actual);
        let max_error = actual
            .iter()
            .zip(&expected)
            .map(|(actual, expected)| (actual - expected).abs())
            .fold(0.0f32, f32::max);
        let first_difference = actual
            .iter()
            .zip(&expected)
            .enumerate()
            .find(|(_, (actual, expected))| (**actual - **expected).abs() > 2e-6)
            .map(|(index, (actual, expected))| {
                (
                    index % width as usize,
                    index / width as usize,
                    *actual,
                    *expected,
                )
            });
        assert!(
            max_error <= 2e-6,
            "Roto matte max error {max_error}; first difference {first_difference:?}"
        );
    }

    #[test]
    #[ignore = "requires native GPU; run from GPU validation"]
    fn native_alpha16_packed_bytes_and_grayscale_png_match_scalar_oracle() {
        let width = 5;
        let height = 3;
        let samples = [
            0u16, 1, 128, 256, 257, 32767, 32768, 48192, 65278, 65534, 65535, 8192, 49152, 42,
            60000,
        ];
        let source = samples
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>();
        let matte = finish_luma16(width, height, &source, &Finish::default(), &|| false).unwrap();
        let packed = quantize_alpha16_png_bytes(&matte, &|| false).unwrap();
        let expected = samples
            .iter()
            .flat_map(|value| value.to_be_bytes())
            .collect::<Vec<_>>();
        assert_eq!(
            packed, expected,
            "GPU alpha16 byte order or quantization changed"
        );

        let mut encoded = Vec::new();
        let mut encoder = png::Encoder::new(&mut encoded, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Sixteen);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&packed)
            .unwrap();
        let decoded = image::load_from_memory(&encoded).unwrap().to_luma16();
        assert_eq!(decoded.as_raw(), &samples);
    }

    #[test]
    #[ignore = "requires native GPU; run from GPU validation"]
    fn native_alpha16_quantization_rounds_half_up_and_rejects_invalid_values() {
        let context = gpu_context::shared().unwrap();
        let tie = 32767.5f32 / 65535.0f32;
        assert_eq!(tie * 65535.0, 32767.5);
        let values = [
            0.0,
            f32::from_bits(tie.to_bits() - 1),
            tie,
            f32::from_bits(tie.to_bits() + 1),
            1.0,
            0.5,
            0.75,
        ];
        let texture = Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Roto alpha16 quantization test source"),
            size: wgpu::Extent3d {
                width: values.len() as u32,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        }));
        let source = values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>();
        context.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &source,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(values.len() as u32 * 4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: values.len() as u32,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let matte = GpuRotoMatte {
            context: context.clone(),
            texture,
            width: values.len() as u32,
            height: 1,
            reservation: Mutex::new(
                context
                    .reserve_transient(values.len() as u64 * 4, "test matte")
                    .unwrap(),
            ),
        };
        let packed = quantize_alpha16_png_bytes(&matte, &|| false).unwrap();
        let expected = values
            .iter()
            .map(|value| (value * 65535.0).round() as u16)
            .collect::<Vec<_>>();
        assert_eq!(
            u16::from_be_bytes([packed[4], packed[5]]),
            32768,
            "positive half tie must round up"
        );
        assert_eq!(
            packed,
            expected
                .iter()
                .flat_map(|value| value.to_be_bytes())
                .collect::<Vec<_>>()
        );

        let invalid_values = [0.0f32, f32::NAN];
        let invalid_texture = Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Invalid matte test source"),
            size: wgpu::Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        }));
        let invalid_source = invalid_values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>();
        context.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &invalid_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &invalid_source,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let invalid = GpuRotoMatte {
            context: context.clone(),
            texture: invalid_texture,
            width: 2,
            height: 1,
            reservation: Mutex::new(context.reserve_transient(8, "invalid test matte").unwrap()),
        };
        let error = quantize_alpha16_png_bytes(&invalid, &|| false).unwrap_err();
        assert_eq!(error.code, "INVALID_VALUE");
    }
}
