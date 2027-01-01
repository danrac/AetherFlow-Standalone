//! Device-resident assembly of authored scalar material maps.
//!
//! Each input is sampled as a clamped bilinear red-channel map. The four
//! channels remain numeric data and are never passed through sRGB conversion.

use crate::{
    error,
    gpu_context::GpuContext,
    gpu_mesh_textures::{self, GpuMeshTexture, Interpretation},
    Result,
};
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const MAX_TEXTURE_BYTES: u64 = 512 * 1024 * 1024;

/// Maximum compact geometry queries returned by one displaced-mesh build.
/// This is bounded by the existing 65,536-triangle scene admission and three
/// queried corners per triangle.
const MAX_HEIGHT_QUERIES: usize = 65_536 * 3;

const SAMPLE_HEIGHT_WGSL: &str = r#"
struct Query { x: i32, y: i32, fx: f32, fy: f32 };
struct Params { width: u32, height: u32, address: u32, count: u32 };
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> queries: array<Query>;
@group(0) @binding(2) var<storage, read_write> heights: array<f32>;
@group(0) @binding(3) var<uniform> params: Params;

fn axis_address(axis: u32) -> u32 {
    if params.address < 8u { return params.address; }
    let packed = params.address - 8u;
    return select(packed % 8u, packed / 8u, axis == 1u);
}
fn addressed(value: i32, size: i32, mode: u32) -> i32 {
    if mode == 1u { return clamp(value, 0, size - 1); }
    var period = size;
    if mode == 3u { period = size * 2; }
    let wrapped = ((value % period) + period) % period;
    if mode == 3u && wrapped >= size { return period - 1 - wrapped; }
    return wrapped;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.count { return; }
    let query = queries[gid.x];
    var alpha = 0.0;
    for (var y = 0u; y < 2u; y += 1u) {
        let iy = query.y + i32(y);
        let wy = select(1.0 - query.fy, query.fy, y == 1u);
        for (var x = 0u; x < 2u; x += 1u) {
            let ix = query.x + i32(x);
            let wx = select(1.0 - query.fx, query.fx, x == 1u);
            let mx=axis_address(0u);let my=axis_address(1u);
            if (mx==4u && (ix<0 || ix>=i32(params.width))) || (my==4u && (iy<0 || iy>=i32(params.height))) {continue;}
            let pixel = textureLoad(source, vec2<i32>(
                addressed(ix, i32(params.width), mx),
                addressed(iy, i32(params.height), my)), 0);
            alpha += pixel.a * wx * wy;
        }
    }
    heights[gid.x] = alpha;
}
"#;

struct HeightSamplePipeline {
    context: Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

static HEIGHT_SAMPLE_PIPELINE: OnceLock<Mutex<Option<Arc<HeightSamplePipeline>>>> = OnceLock::new();

#[cfg(test)]
static HEIGHT_QUERY_SAMPLES: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
pub(crate) fn take_height_query_sample_count() -> u64 {
    HEIGHT_QUERY_SAMPLES.swap(0, Ordering::AcqRel)
}

fn height_sample_pipeline(context: Arc<GpuContext>) -> Result<Arc<HeightSamplePipeline>> {
    let cache = HEIGHT_SAMPLE_PIPELINE.get_or_init(Default::default);
    let mut guard = cache.lock().map_err(|_| {
        fail(
            "GPU_MATERIAL_MAP_ERROR",
            "height sampler cache lock poisoned",
        )
    })?;
    if let Some(installed) = guard.as_ref() {
        if !Arc::ptr_eq(&installed.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "height sampler belongs to a different GPU context",
            ));
        }
        return Ok(installed.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_MATERIAL_MAP_ERROR", "pipeline lock poisoned"))?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Displaced geometry compact height query ABI"),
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
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                    count: None,
                },
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Displaced geometry compact height query layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Displaced geometry compact height query"),
            source: wgpu::ShaderSource::Wgsl(SAMPLE_HEIGHT_WGSL.into()),
        });
    let pipeline = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Displaced geometry compact height query"),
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
    let installed = Arc::new(HeightSamplePipeline {
        context,
        layout,
        pipeline,
    });
    *guard = Some(installed.clone());
    Ok(installed)
}

/// Sample only the compact vertex UV list used to construct displaced mesh
/// geometry. The source stays on GPU; only one scalar per requested vertex is
/// returned for f64 transform, normal, and occluder assembly.
pub(crate) fn sample_height_vertices(
    texture: &Arc<GpuMeshTexture>,
    mapping: &crate::mesh_texture::Mapping,
    uvs: &[[f64; 2]],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<f32>> {
    if cancelled() {
        return Err(fail("CANCELLED", "height query cancelled before admission"));
    }
    mapping.validate()?;
    if texture.interpretation() != Interpretation::NumericData
        || uvs.is_empty()
        || uvs.len() > MAX_HEIGHT_QUERIES
    {
        return Err(fail("LIMIT_EXCEEDED", "invalid or oversized height query"));
    }
    let width = texture.width();
    let height = texture.height();
    let mut query_bytes = Vec::with_capacity(uvs.len() * 16);
    for uv in uvs {
        if !uv.iter().all(|value| value.is_finite()) {
            return Err(fail("INVALID_VALUE", "nonfinite displacement UV"));
        }
        let transformed = mapping.transform(*uv);
        if !transformed.iter().all(|value| value.is_finite()) {
            return Err(fail("INVALID_VALUE", "nonfinite mapped displacement UV"));
        }
        let mut uv = mapping.phase(transformed);
        for axis in 0..2 {
            if mapping.edge(axis)==crate::mesh_texture::Address::Transparent && !(0. ..=1.).contains(&uv[axis]) {uv[axis]=if uv[axis]<0. {-1.}else{2.};}
        }
        let x = uv[0] * f64::from(width) - 0.5;
        let y = (1.0 - uv[1]) * f64::from(height) - 0.5;
        if !x.is_finite() || !y.is_finite() {
            return Err(fail("INVALID_VALUE", "nonfinite displacement UV"));
        }
        let ix = x.floor() as i64;
        let iy = y.floor() as i64;
        let ix = i32::try_from(ix).map_err(|_| fail("LIMIT_EXCEEDED", "UV x index overflow"))?;
        let iy = i32::try_from(iy).map_err(|_| fail("LIMIT_EXCEEDED", "UV y index overflow"))?;
        query_bytes.extend_from_slice(&ix.to_le_bytes());
        query_bytes.extend_from_slice(&iy.to_le_bytes());
        query_bytes.extend_from_slice(&((x - f64::from(ix)) as f32).to_le_bytes());
        query_bytes.extend_from_slice(&((y - f64::from(iy)) as f32).to_le_bytes());
    }
    let output_bytes = (uvs.len() as u64)
        .checked_mul(4)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "height query result size overflow"))?;
    let total_bytes = (query_bytes.len() as u64)
        .checked_add(
            output_bytes
                .checked_mul(2)
                .ok_or_else(|| fail("LIMIT_EXCEEDED", "height query staging size overflow"))?,
        )
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "height query budget overflow"))?;
    let context = texture.context();
    let mut reservation = context
        .reserve_transient(total_bytes, "compact displaced geometry heights")
        .map_err(|message| fail("GPU_RESOURCE_BUDGET", message))?;
    context
        .ensure_healthy()
        .map_err(|message| fail("GPU_DEVICE_ERROR", message))?;
    let pipelines = height_sample_pipeline(context.clone())?;
    let input = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Displaced geometry vertex UV queries"),
            contents: &query_bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Displaced geometry sampled heights"),
        size: output_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Displaced geometry compact height readback"),
        size: output_bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let address = mapping.code() as u32;
    let params = [width, height, address, uvs.len() as u32];
    let uniform = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Displaced geometry height query parameters"),
            contents: &params
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let view = texture.mip_view(0)?;
    let bindings = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Displaced geometry height query bindings"),
            layout: &pipelines.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: output.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
    if cancelled() {
        return Err(fail("CANCELLED", "height query cancelled before dispatch"));
    }
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Displaced geometry compact height query encoder"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Displaced geometry compact height query"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.dispatch_workgroups((uvs.len() as u32).div_ceil(64), 1, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, output_bytes);
    let submission = context.queue.submit([encoder.finish()]);
    texture.track_transient_submission(&submission);
    reservation.track_submission(&submission);
    context
        .ensure_healthy()
        .map_err(|message| fail("GPU_DEVICE_ERROR", message))?;
    if cancelled() {
        return Err(fail("CANCELLED", "height query cancelled after dispatch"));
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    staging
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(|message| fail("GPU_READBACK_ERROR", message))?;
    receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|message| fail("GPU_READBACK_ERROR", message))?
        .map_err(|message| fail("GPU_READBACK_ERROR", message))?;
    let bytes = staging
        .slice(..)
        .get_mapped_range()
        .map_err(|message| fail("GPU_READBACK_ERROR", message))?;
    let result = bytes
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
        .collect::<Vec<_>>();
    drop(bytes);
    staging.unmap();
    if result.len() != uvs.len() || result.iter().any(|height| !height.is_finite()) {
        return Err(fail(
            "GPU_MATERIAL_MAP_ERROR",
            "invalid sampled height result",
        ));
    }
    #[cfg(test)]
    HEIGHT_QUERY_SAMPLES.fetch_add(result.len() as u64, Ordering::AcqRel);
    Ok(result)
}

const SHADER: &str = r#"
struct InputInfo { width: u32, height: u32, enabled: u32, pad: u32 };
struct Params {
  width: u32,
  height: u32,
  pad0: vec2<u32>,
  fallback: vec4<f32>,
  inputs: array<InputInfo, 4>,
}
@group(0) @binding(0) var roughness_map: texture_2d<f32>;
@group(0) @binding(1) var metallic_map: texture_2d<f32>;
@group(0) @binding(2) var occlusion_map: texture_2d<f32>;
@group(0) @binding(3) var height_map: texture_2d<f32>;
@group(0) @binding(4) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(5) var<uniform> params: Params;

fn clamp_index(value: i32, limit: u32) -> i32 {
  return clamp(value, 0, i32(limit) - 1);
}

fn sample_map(source: texture_2d<f32>, info: InputInfo, uv: vec2<f32>) -> f32 {
  if info.enabled == 0u { return 0.0; }
  let x = uv.x * f32(info.width) - 0.5;
  let y = (1.0 - uv.y) * f32(info.height) - 0.5;
  let ix = i32(floor(x));
  let iy = i32(floor(y));
  let fx = x - f32(ix);
  let fy = y - f32(iy);
  let x0 = clamp_index(ix, info.width);
  let x1 = clamp_index(ix + 1, info.width);
  let y0 = clamp_index(iy, info.height);
  let y1 = clamp_index(iy + 1, info.height);
  let p00 = textureLoad(source, vec2<i32>(x0, y0), 0);
  let p10 = textureLoad(source, vec2<i32>(x1, y0), 0);
  let p01 = textureLoad(source, vec2<i32>(x0, y1), 0);
  let p11 = textureLoad(source, vec2<i32>(x1, y1), 0);
  let top = p00.r * (1.0 - fx) * (1.0 - fy) + p10.r * fx * (1.0 - fy);
  let bottom = p01.r * (1.0 - fx) * fy + p11.r * fx * fy;
  let alpha_top = p00.a * (1.0 - fx) * (1.0 - fy) + p10.a * fx * (1.0 - fy);
  let alpha_bottom = p01.a * (1.0 - fx) * fy + p11.a * fx * fy;
  let alpha = alpha_top + alpha_bottom;
  if alpha > 1.0e-8 {
    return clamp((top + bottom) / alpha, 0.0, 1.0);
  }
  return 0.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  if gid.x >= params.width || gid.y >= params.height { return; }
  let uv = vec2<f32>(
    (f32(gid.x) + 0.5) / f32(params.width),
    1.0 - (f32(gid.y) + 0.5) / f32(params.height)
  );
  let values = vec4<f32>(
    select(params.fallback.x, sample_map(roughness_map, params.inputs[0], uv), params.inputs[0].enabled != 0u),
    select(params.fallback.y, sample_map(metallic_map, params.inputs[1], uv), params.inputs[1].enabled != 0u),
    select(params.fallback.z, sample_map(occlusion_map, params.inputs[2], uv), params.inputs[2].enabled != 0u),
    select(params.fallback.w, sample_map(height_map, params.inputs[3], uv), params.inputs[3].enabled != 0u)
  );
  textureStore(destination, vec2<i32>(gid.xy), values);
}
"#;

const OPTICAL_SHADER: &str = r#"
struct InputInfo { width: u32, height: u32, enabled: u32, pad: u32 };
struct Params {
  width: u32,
  height: u32,
  pad0: vec2<u32>,
  fallback: vec4<f32>,
  inputs: array<InputInfo, 4>,
}
@group(0) @binding(0) var roughness_map: texture_2d<f32>;
@group(0) @binding(1) var metallic_map: texture_2d<f32>;
@group(0) @binding(2) var occlusion_map: texture_2d<f32>;
@group(0) @binding(3) var height_map: texture_2d<f32>;
@group(0) @binding(4) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(5) var<uniform> params: Params;

fn clamp_index(value: i32, limit: u32) -> i32 {
  return clamp(value, 0, i32(limit) - 1);
}

fn sample_map(source: texture_2d<f32>, info: InputInfo, uv: vec2<f32>) -> f32 {
  if info.enabled == 0u { return 0.0; }
  let x = uv.x * f32(info.width) - 0.5;
  let y = (1.0 - uv.y) * f32(info.height) - 0.5;
  let ix = i32(floor(x));
  let iy = i32(floor(y));
  let fx = x - f32(ix);
  let fy = y - f32(iy);
  let x0 = clamp_index(ix, info.width);
  let x1 = clamp_index(ix + 1, info.width);
  let y0 = clamp_index(iy, info.height);
  let y1 = clamp_index(iy + 1, info.height);
  let p00 = textureLoad(source, vec2<i32>(x0, y0), 0);
  let p10 = textureLoad(source, vec2<i32>(x1, y0), 0);
  let p01 = textureLoad(source, vec2<i32>(x0, y1), 0);
  let p11 = textureLoad(source, vec2<i32>(x1, y1), 0);
  let component = min(info.pad, 2u);
  let top = p00[component] * (1.0 - fx) * (1.0 - fy) + p10[component] * fx * (1.0 - fy);
  let bottom = p01[component] * (1.0 - fx) * fy + p11[component] * fx * fy;
  let alpha_top = p00.a * (1.0 - fx) * (1.0 - fy) + p10.a * fx * (1.0 - fy);
  let alpha_bottom = p01.a * (1.0 - fx) * fy + p11.a * fx * fy;
  let alpha = alpha_top + alpha_bottom;
  if alpha > 1.0e-8 {
    return clamp((top + bottom) / alpha, 0.0, 1.0);
  }
  return 0.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  if gid.x >= params.width || gid.y >= params.height { return; }
  let uv = vec2<f32>(
    (f32(gid.x) + 0.5) / f32(params.width),
    1.0 - (f32(gid.y) + 0.5) / f32(params.height)
  );
  let values = vec4<f32>(
    select(params.fallback.x, sample_map(roughness_map, params.inputs[0], uv), params.inputs[0].enabled != 0u),
    select(params.fallback.y, sample_map(metallic_map, params.inputs[1], uv), params.inputs[1].enabled != 0u),
    select(params.fallback.z, sample_map(occlusion_map, params.inputs[2], uv), params.inputs[2].enabled != 0u),
    select(params.fallback.w, sample_map(height_map, params.inputs[3], uv), params.inputs[3].enabled != 0u)
  );
  textureStore(destination, vec2<i32>(gid.xy), values);
}
"#;

struct Pipelines {
    context: Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

static PIPELINES: OnceLock<Mutex<Option<Arc<Pipelines>>>> = OnceLock::new();
// Preserve exact legacy numeric-map shader and compiled pipeline; new RGB
// optical packing is independently lazy and never changes old channel math.
static OPTICAL_PIPELINES: OnceLock<Mutex<Option<Arc<Pipelines>>>> = OnceLock::new();

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-material-maps", &message.to_string())
}

fn pipeline(context: Arc<GpuContext>,optical:bool) -> Result<Arc<Pipelines>> {
    let cache = (if optical{&OPTICAL_PIPELINES}else{&PIPELINES}).get_or_init(Default::default);
    let mut guard = cache
        .lock()
        .map_err(|_| fail("GPU_MATERIAL_MAP_ERROR", "pipeline cache lock poisoned"))?;
    if let Some(installed) = guard.as_ref() {
        if !Arc::ptr_eq(&installed.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "material-map pipeline belongs to a different GPU context",
            ));
        }
        return Ok(installed.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_MATERIAL_MAP_ERROR", "pipeline lock poisoned"))?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GPU material-map merge ABI"),
            entries: &[
                texture_entry(0),
                texture_entry(1),
                texture_entry(2),
                texture_entry(3),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(96),
                    },
                    count: None,
                },
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("GPU material-map merge pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GPU material-map merge shader"),
            source: wgpu::ShaderSource::Wgsl((if optical{OPTICAL_SHADER}else{SHADER}).into()),
        });
    let compute = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU material-map merge"),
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
    let installed = Arc::new(Pipelines {
        context,
        layout,
        pipeline: compute,
    });
    *guard = Some(installed.clone());
    Ok(installed)
}

/// Merge Roughness, Metallic, Occlusion, and Height maps into numeric RGBA.
/// Inputs are sampled with clamp-to-edge bilinear filtering and the same
/// transparent-sample unpremultiplication as `mesh_texture::Texture`.
/// Exact bounded numeric merge reuse for certified closed still relief.
    // Weak source identities cannot be recycled while a key exists; a
    // replacement/redecode or map edit creates a different resource.
struct ClosedMergeEntry {
    inputs:[Option<std::sync::Weak<GpuMeshTexture>>;4],
    fallback:[u32;4],mips:bool,value:Arc<GpuMeshTexture>,bytes:usize,
}
static CLOSED_MERGES:OnceLock<Mutex<std::collections::VecDeque<ClosedMergeEntry>>>=OnceLock::new();
/// Optional cross-draw closed numeric cache must also yield idle texture
/// ownership under real transient admission pressure. Never drop entries
/// still referenced by the current scene and never release queue quota here.
pub(crate) fn evict_idle_closed_merge_cache_for_context(context:&Arc<crate::gpu_context::GpuContext>)->bool{
    let Some(cache)=CLOSED_MERGES.get()else{return false;};
    let Ok(mut entries)=cache.try_lock()else{return false;};
    let mut evicted=Vec::new();let mut i=0;
    while i<entries.len(){let e=&entries[i];
        if e.value.device_identity()==Arc::as_ptr(context)as usize&&Arc::strong_count(&e.value)==1{evicted.push(entries.remove(i).unwrap());}else{i+=1;}
    }
    if evicted.is_empty(){return false;}
    drop(entries);
    crate::profile_capture::count("3D idle closed merged map pressure eviction entries",evicted.len()as u64);
    crate::profile_capture::count("3D idle closed merged map pressure eviction bytes",evicted.iter().map(|e|e.bytes as u64).sum());
    drop(evicted);true
}
pub(crate) fn merge_closed_cached(
    inputs:[Option<Arc<GpuMeshTexture>>;4],fallback:[f32;4],mips:bool,cancelled:&dyn Fn()->bool
)->Result<Arc<GpuMeshTexture>>{
    if cancelled(){return Err(fail("CANCELLED","closed material map cancelled"))}
    const MAX_BYTES:usize=32*1024*1024;
    let keys=inputs.each_ref().map(|v|v.as_ref().map(Arc::downgrade));
    let bits=fallback.map(f32::to_bits);
    let cache=CLOSED_MERGES.get_or_init(Default::default);
    if let Ok(mut c)=cache.lock(){
        c.retain(|e|e.inputs.iter().flatten().all(|w|w.strong_count()>0));
        if let Some(i)=c.iter().position(|e|e.fallback==bits&&e.mips==mips&&e.inputs.iter().zip(&keys).all(|(a,b)|match(a,b){
            (Some(a),Some(b))=>std::sync::Weak::ptr_eq(a,b),(None,None)=>true,_=>false
        })){
            let e=c.remove(i).unwrap();let v=e.value.clone();c.push_back(e);
            crate::profile_capture::count("3D closed height numeric map cache hit",1);
            return Ok(v);
        }
    }
    crate::profile_capture::count("3D closed height numeric map cache miss",1);
    let value=merge(inputs,fallback,mips,cancelled)?;
    let bytes=value.atlas_texel_count().saturating_mul(16);
    if bytes<=MAX_BYTES&&!cancelled(){
        if let Ok(mut c)=cache.lock(){
            while !c.is_empty()&&(c.len()>=8||c.iter().map(|e|e.bytes).sum::<usize>().saturating_add(bytes)>MAX_BYTES){c.pop_front();}
            c.push_back(ClosedMergeEntry{inputs:keys,fallback:bits,mips,value:value.clone(),bytes});
            crate::profile_capture::count("3D closed height merged cache retained bytes",c.iter().map(|e|e.bytes).sum::<usize>() as u64);
        }
    }
    Ok(value)
}

/// Draw-pass-local exact reuse of already evaluated numeric inputs. Weak
/// pointer identities never recycle while this request exists; the full
/// tuple and fallback bits distinguish genuine different maps/settings.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum SceneMergeRoute { Numeric, ClosedNumeric, Optical }
#[derive(Default)]
pub(crate) struct SceneMergeCache{
    entries:std::collections::VecDeque<(SceneMergeRoute,ClosedMergeEntry)>,
    bytes:usize,
}
impl SceneMergeCache{
    pub(crate) fn merge(&mut self,inputs:[Option<Arc<GpuMeshTexture>>;4],fallback:[f32;4],mips:bool,closed:bool,cancelled:&dyn Fn()->bool)->Result<Arc<GpuMeshTexture>>{
        self.merge_route(inputs,fallback,mips,if closed{SceneMergeRoute::ClosedNumeric}else{SceneMergeRoute::Numeric},cancelled)
    }
    pub(crate) fn merge_optical(&mut self,tint:Option<Arc<GpuMeshTexture>>,strength:Option<Arc<GpuMeshTexture>>,mips:bool,cancelled:&dyn Fn()->bool)->Result<Arc<GpuMeshTexture>>{
        // A color/tint and a raw/strength source with the same path are
        // different interpretations/resources. Preserve the exact existing
        // optical predicate before any cached value can be returned.
        if tint.as_ref().is_some_and(|t|t.interpretation()!=Interpretation::Color)||strength.as_ref().is_some_and(|t|t.interpretation()!=Interpretation::NumericData){return Err(fail("INVALID_VALUE","Subsurface tint requires color and strength requires numeric input"));}
        self.merge_route([tint.clone(),tint.clone(),tint,strength],[1.;4],mips,SceneMergeRoute::Optical,cancelled)
    }
    fn merge_route(&mut self,inputs:[Option<Arc<GpuMeshTexture>>;4],fallback:[f32;4],mips:bool,route:SceneMergeRoute,cancelled:&dyn Fn()->bool)->Result<Arc<GpuMeshTexture>>{
        if cancelled(){return Err(fail("CANCELLED","scene material map cancelled"))}
        let keys=inputs.each_ref().map(|v|v.as_ref().map(Arc::downgrade));
        let bits=fallback.map(f32::to_bits);
        if let Some(i)=self.entries.iter().position(|(cached_route,e)|*cached_route==route&&e.fallback==bits&&e.mips==mips&&e.inputs.iter().zip(&keys).all(|(a,b)|match(a,b){
            (Some(a),Some(b))=>std::sync::Weak::ptr_eq(a,b),(None,None)=>true,_=>false
        })){
            let e=self.entries.remove(i).unwrap();let v=e.1.value.clone();self.entries.push_back(e);
            crate::profile_capture::count(if route==SceneMergeRoute::Optical{"3D draw exact merged optical map reuse"}else{"3D draw exact merged numeric map reuse"},1);
            return Ok(v)
        }
        // The closed path is the same numeric merge with its existing
        // additional cache. Preserve that route on a miss.
        let value=match route{
            SceneMergeRoute::ClosedNumeric=>merge_closed_cached(inputs,fallback,mips,cancelled)?,
            SceneMergeRoute::Numeric=>merge(inputs,fallback,mips,cancelled)?,
            SceneMergeRoute::Optical=>merge_subsurface(inputs[0].clone(),inputs[3].clone(),mips,cancelled)?,
        };
        let bytes=value.atlas_texel_count().saturating_mul(16);
        const MAX_BYTES:usize=128*1024*1024;
        if bytes<=MAX_BYTES&&!cancelled()&&!crate::gpu_scene::staged_atlas_active(){
            while self.entries.len()>=32||self.bytes.saturating_add(bytes)>MAX_BYTES{
                if let Some(e)=self.entries.pop_front(){self.bytes-=e.1.bytes;}else{break;}
            }
            self.entries.push_back((route,ClosedMergeEntry{inputs:keys,fallback:bits,mips,value:value.clone(),bytes}));
            self.bytes+=bytes;
        }
        Ok(value)
    }
}

pub fn merge(
    inputs: [Option<Arc<GpuMeshTexture>>; 4],
    fallback: [f32; 4],
    with_mips: bool,
    cancelled: &dyn Fn() -> bool,
 ) -> Result<Arc<GpuMeshTexture>> {
    merge_channels(inputs,fallback,[0;4],false,with_mips,cancelled)
}
/// Separate optical map pack, never modifies the existing data atlas semantics.
/// RGB are linear scatter-albedo multipliers; A is a grayscale weight multiplier.
pub(crate) fn merge_subsurface(
    tint:Option<Arc<GpuMeshTexture>>,strength:Option<Arc<GpuMeshTexture>>,
    with_mips:bool,cancelled:&dyn Fn()->bool,
)->Result<Arc<GpuMeshTexture>>{
    if tint.as_ref().is_some_and(|t|t.interpretation()!=Interpretation::Color)||strength.as_ref().is_some_and(|t|t.interpretation()!=Interpretation::NumericData){return Err(fail("INVALID_VALUE","Subsurface tint requires color and strength requires numeric input"));}
    merge_channels([tint.clone(),tint.clone(),tint,strength],[1.;4],[0,1,2,0],true,with_mips,cancelled)
}
fn merge_channels(
    inputs:[Option<Arc<GpuMeshTexture>>;4],fallback:[f32;4],components:[u32;4],allow_color:bool,
    with_mips:bool,cancelled:&dyn Fn()->bool,
)->Result<Arc<GpuMeshTexture>>{
    if fallback.iter().any(|value| !value.is_finite()) {
        return Err(fail(
            "INVALID_VALUE",
            "fallback contains a non-finite value",
        ));
    }
    let active: Vec<_> = inputs.iter().flatten().collect();
    if active.is_empty() {
        return Err(fail("INVALID_VALUE", "at least one data map is required"));
    }
    if !allow_color && active
        .iter()
        .any(|texture| texture.interpretation() != Interpretation::NumericData)
    {
        return Err(fail(
            "INVALID_VALUE",
            "material-map merge requires numeric-data textures",
        ));
    }
    let context = active[0].context();
    if active
        .iter()
        .any(|texture| !Arc::ptr_eq(&texture.context(), &context))
    {
        return Err(fail(
            "GPU_CONTEXT_MISMATCH",
            "material-map inputs belong to different GPU contexts",
        ));
    }
    let width = active
        .iter()
        .map(|texture| texture.width())
        .max()
        .unwrap_or(1);
    let height = active
        .iter()
        .map(|texture| texture.height())
        .max()
        .unwrap_or(1);
    let output_bytes = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|count| count.checked_mul(16))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "material-map output size overflow"))?;
    if width > context.device.limits().max_texture_dimension_2d
        || height > context.device.limits().max_texture_dimension_2d
        || output_bytes > MAX_TEXTURE_BYTES
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "material-map output exceeds the texture budget",
        ));
    }
    if cancelled() {
        return Err(fail("CANCELLED", "material-map merge was cancelled"));
    }
    let pipelines = pipeline(context.clone(),allow_color)?;
    let reservation = gpu_mesh_textures::reserve_generated_texture(
        &context,
        width,
        height,
        with_mips,
        "merged material-map texture",
    )?;
    let texture = Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("GPU merged material map and mip chain"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: if with_mips {
            u32::BITS - width.max(height).leading_zeros()
        } else {
            1
        },
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    }));
    let mut uniform_bytes = Vec::with_capacity(96);
    uniform_bytes.extend(width.to_le_bytes());
    uniform_bytes.extend(height.to_le_bytes());
    uniform_bytes.extend([0u8; 8]);
    uniform_bytes.extend(fallback.into_iter().flat_map(f32::to_le_bytes));
    let mut infos = [[0u32; 4]; 4];
    for (index, input) in inputs.iter().enumerate() {
        if let Some(input) = input {
            infos[index] = [input.width(), input.height(), 1, components[index]];
        }
        uniform_bytes.extend(infos[index].into_iter().flat_map(u32::to_le_bytes));
    }
    let params = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU material-map merge parameters"),
            contents: &uniform_bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let output_view = texture.create_view(&wgpu::TextureViewDescriptor {
        label: Some("GPU material-map merge output"),
        format: Some(wgpu::TextureFormat::Rgba32Float),
        dimension: Some(wgpu::TextureViewDimension::D2),
        usage: Some(wgpu::TextureUsages::STORAGE_BINDING),
        aspect: wgpu::TextureAspect::All,
        base_mip_level: 0,
        mip_level_count: Some(1),
        base_array_layer: 0,
        array_layer_count: Some(1),
    });
    let mut source_views = Vec::with_capacity(4);
    for input in &inputs {
        let input = input.as_ref().or(inputs.iter().flatten().next()).unwrap();
        source_views.push(input.mip_view(0)?);
    }
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GPU material-map merge bindings"),
            layout: &pipelines.layout,
            entries: &[
                (0, &source_views[0]),
                (1, &source_views[1]),
                (2, &source_views[2]),
                (3, &source_views[3]),
            ]
            .into_iter()
            .map(|(binding, view)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            })
            .chain([
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: params.as_entire_binding(),
                },
            ])
            .collect::<Vec<_>>(),
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Merge material maps and generate mips"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU material-map channel merge"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    let output = gpu_mesh_textures::wrap_generated_texture_reserved_levels(
        gpu_mesh_textures::GeneratedTextureRequest {
            context: context.clone(),
            texture,
            width,
            height,
            mip_count: if with_mips {
                u32::BITS - width.max(height).leading_zeros()
            } else {
                1
            },
            interpretation: Interpretation::NumericData,
            encoder: &mut encoder,
            reservation: Some(reservation),
        },
    )?;
    if cancelled() {
        return Err(fail("CANCELLED", "material-map merge was cancelled"));
    }
    let submission = context.queue.submit([encoder.finish()]);
    output.track_transient_submission(&submission);
    if crate::gpu_scene::staged_atlas_active()&&inputs.iter().flatten().all(|t|t.stable_atlas_identity().is_some()){
        let identities=inputs.each_ref().map(|t|t.as_ref().and_then(|t|t.stable_atlas_identity()));
        let key=serde_json::to_vec(&(identities,fallback.map(f32::to_bits),components,allow_color,with_mips)).expect("bounded native merge identity");
        output.note_stable_atlas_identity("native-f32-channel-merge",&key);
    }
    Ok(Arc::new(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::Time,
        gpu_frame::GpuFrame,
        render::{Image, ImageRole},
    };

    fn source_texture(width: u32, height: u32, pixels: Vec<[f32; 4]>) -> Arc<GpuMeshTexture> {
        let image = Image {
            role: ImageRole::Color,
            width,
            height,
            time: Time { num: 3, den: 24 },
            pixels,
        };
        let frame = GpuFrame::upload_image(&image, 32, true).unwrap();
        gpu_mesh_textures::copy_frame_to_mesh_texture(
            &frame,
            gpu_mesh_textures::Interpretation::NumericData,
            false,
        )
        .unwrap()
    }

    fn cpu_sample(pixels: &[[f32; 4]], width: usize, height: usize, uv: [f64; 2]) -> f32 {
        let x = uv[0].clamp(0.0, 1.0) * width as f64 - 0.5;
        let y = (1.0 - uv[1].clamp(0.0, 1.0)) * height as f64 - 0.5;
        let ix = x.floor() as i64;
        let iy = y.floor() as i64;
        let fx = (x - ix as f64) as f32;
        let fy = (y - iy as f64) as f32;
        let mut color = 0.0f32;
        let mut alpha = 0.0f32;
        for (j, wy) in [(iy, 1.0 - fy), (iy + 1, fy)] {
            for (i, wx) in [(ix, 1.0 - fx), (ix + 1, fx)] {
                let i = i.clamp(0, width as i64 - 1) as usize;
                let j = j.clamp(0, height as i64 - 1) as usize;
                let pixel = pixels[j * width + i];
                color += pixel[0] * wx * wy;
                alpha += pixel[3] * wx * wy;
            }
        }
        if alpha > 1e-8 {
            (color / alpha).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn cpu_sample_alpha(
        pixels: &[[f32; 4]],
        width: usize,
        height: usize,
        uv: [f64; 2],
        mapping: &crate::mesh_texture::Mapping,
    ) -> f32 {
        if !mapping.covered(uv) {return 0.;}
        let uv = mapping.phase(mapping.transform(uv));
        let x = uv[0] * width as f64 - 0.5;
        let y = (1.0 - uv[1]) * height as f64 - 0.5;
        let ix = x.floor() as i64;
        let iy = y.floor() as i64;
        let fx = (x - ix as f64) as f32;
        let fy = (y - iy as f64) as f32;
        let index = |value: i64, size: usize, axis: usize| match mapping.edge(axis) {
            crate::mesh_texture::Address::Clamp => Some(value.clamp(0, size as i64 - 1) as usize),
            crate::mesh_texture::Address::Repeat => Some(value.rem_euclid(size as i64) as usize),
            crate::mesh_texture::Address::Transparent => (0..size as i64).contains(&value).then_some(value as usize),
            crate::mesh_texture::Address::Mirror => {
                let period = size as i64 * 2;
                let value = value.rem_euclid(period);
                Some(if value < size as i64 {
                    value as usize
                } else {
                    (period - 1 - value) as usize
                })
            }
        };
        let mut alpha = 0.0f32;
        for (j, wy) in [(iy, 1.0 - fy), (iy + 1, fy)] {
            for (i, wx) in [(ix, 1.0 - fx), (ix + 1, fx)] {
                let (Some(y),Some(x))=(index(j,height,1),index(i,width,0)) else{continue;};
                alpha += pixels[y * width + x][3] * wx * wy;
            }
        }
        alpha
    }

    fn cpu_area_mip(
        pixels: &[[f32; 4]],
        width: usize,
        height: usize,
    ) -> (usize, usize, Vec<[f32; 4]>) {
        let target_width = (width / 2).max(1);
        let target_height = (height / 2).max(1);
        let mut output = vec![[0.0; 4]; target_width * target_height];
        for y in 0..target_height {
            let y0 = y as f32 * height as f32 / target_height as f32;
            let y1 = (y + 1) as f32 * height as f32 / target_height as f32;
            for x in 0..target_width {
                let x0 = x as f32 * width as f32 / target_width as f32;
                let x1 = (x + 1) as f32 * width as f32 / target_width as f32;
                let mut sum = [0.0; 4];
                for sy in y0.floor() as usize..y1.ceil() as usize {
                    for sx in x0.floor() as usize..x1.ceil() as usize {
                        let wx = x1.min((sx + 1) as f32) - x0.max(sx as f32);
                        let wy = y1.min((sy + 1) as f32) - y0.max(sy as f32);
                        let weight = wx * wy;
                        for channel in 0..4 {
                            sum[channel] += pixels[sy * width + sx][channel] * weight;
                        }
                    }
                }
                let area = (x1 - x0) * (y1 - y0);
                output[y * target_width + x] = sum.map(|value| value / area);
            }
        }
        (target_width, target_height, output)
    }

    #[test]
    fn material_merge_shader_is_valid_wgsl() {
        let module = wgpu::naga::front::wgsl::parse_str(SHADER).unwrap();
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }

    #[test]
    fn compact_height_query_shader_is_valid_wgsl() {
        let module = wgpu::naga::front::wgsl::parse_str(SAMPLE_HEIGHT_WGSL).unwrap();
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }

    #[test]
    #[ignore = "requires native GPU; checks compact displaced-vertex sampling against the CPU bilinear reference"]
    fn native_compact_height_queries_match_cpu_bilinear_address_modes() {
        let pixels = (0..12)
            .map(|index| [0.0, 0.0, 0.0, (index as f32 + 1.0) / 13.0])
            .collect::<Vec<_>>();
        let source = source_texture(4, 3, pixels.clone());
        let uvs = [
            [0.0, 0.0],
            [1.0, 1.0],
            [0.25, 0.75],
            [-0.2, 1.2],
            [1.4, -0.3],
            [0.61, 0.18],
        ];
        for address in [
            crate::mesh_texture::Address::Clamp,
            crate::mesh_texture::Address::Repeat,
            crate::mesh_texture::Address::Mirror,
        ] {
            let mapping = crate::mesh_texture::Mapping {
            projection: Default::default(),
                address,
                axis_address: Some([address,crate::mesh_texture::Address::Repeat]),
                scale: [1.7, -0.8],
                offset: [0.23, 0.31],
                rotation_degrees: 37.,
            };
            let actual = sample_height_vertices(&source, &mapping, &uvs, &|| false).unwrap();
            assert_eq!(take_height_query_sample_count(), uvs.len() as u64);
            assert_eq!(actual.len(), uvs.len());
            for (index, (actual, uv)) in actual.iter().zip(uvs).enumerate() {
                let expected = cpu_sample_alpha(&pixels, 4, 3, uv, &mapping);
                assert!(
                    (actual - expected).abs() <= 2.0e-6,
                    "address {address:?}, sample {index}: {actual} != {expected}"
                );
            }
        }
        assert!(sample_height_vertices(&source, &Default::default(), &uvs, &|| true).is_err());
        assert!(
            sample_height_vertices(&source, &Default::default(), &[[f64::NAN, 0.5]], &|| false,)
                .is_err()
        );
        assert!(sample_height_vertices(
            &source,
            &Default::default(),
            &[[f64::INFINITY, 0.5]],
            &|| false,
        )
        .is_err());
        let oversized = vec![[0.5, 0.5]; MAX_HEIGHT_QUERIES + 1];
        assert!(
            sample_height_vertices(&source, &Default::default(), &oversized, &|| false).is_err()
        );
    }

    #[test]
    #[ignore = "requires native GPU"]
    fn native_material_map_merge_matches_bilinear_numeric_oracle_and_mips() {
        let roughness_pixels = vec![
            [0.1, 0.0, 0.0, 1.0],
            [0.3, 0.0, 0.0, 0.0],
            [0.5, 0.0, 0.0, 1.0],
            [0.7, 0.0, 0.0, 1.0],
            [0.9, 0.0, 0.0, 1.0],
            [0.2, 0.0, 0.0, 1.0],
        ];
        let metallic_pixels = vec![
            [0.05, 0.0, 0.0, 1.0],
            [0.25, 0.0, 0.0, 1.0],
            [0.45, 0.0, 0.0, 1.0],
            [0.65, 0.0, 0.0, 1.0],
            [0.85, 0.0, 0.0, 1.0],
            [0.15, 0.0, 0.0, 1.0],
            [0.35, 0.0, 0.0, 1.0],
            [0.55, 0.0, 0.0, 1.0],
        ];
        let height_pixels = vec![
            [0.12, 0.0, 0.0, 1.0],
            [0.28, 0.0, 0.0, 1.0],
            [0.44, 0.0, 0.0, 1.0],
            [0.60, 0.0, 0.0, 1.0],
            [0.76, 0.0, 0.0, 1.0],
            [0.92, 0.0, 0.0, 1.0],
            [0.18, 0.0, 0.0, 1.0],
            [0.34, 0.0, 0.0, 1.0],
            [0.50, 0.0, 0.0, 1.0],
            [0.66, 0.0, 0.0, 1.0],
            [0.82, 0.0, 0.0, 1.0],
            [0.98, 0.0, 0.0, 1.0],
        ];
        let inputs = [
            Some(source_texture(3, 2, roughness_pixels.clone())),
            Some(source_texture(2, 4, metallic_pixels.clone())),
            None,
            Some(source_texture(4, 3, height_pixels.clone())),
        ];
        let fallback = [0.4, 0.7, 1.0, 1.0];
        let output = merge(inputs, fallback, true, &|| false).unwrap();
        assert_eq!(
            (output.width(), output.height(), output.mip_count()),
            (4, 4, 3)
        );
        // The material-map result intentionally owns a full mip chain. Read
        // its base level through the texture's mip-aware test utility instead
        // of wrapping it in GpuFrame, whose production contract requires one
        // mip per frame.
        let base_level = output.readback_level(0).unwrap();
        let mut expected_base = Vec::with_capacity(16);
        for y in 0..4usize {
            for x in 0..4usize {
                let uv = [(x as f64 + 0.5) / 4.0, 1.0 - (y as f64 + 0.5) / 4.0];
                let expected = [
                    cpu_sample(&roughness_pixels, 3, 2, uv),
                    cpu_sample(&metallic_pixels, 2, 4, uv),
                    fallback[2],
                    cpu_sample(&height_pixels, 4, 3, uv),
                ];
                let actual = base_level[y * 4 + x];
                expected_base.push(expected);
                for channel in 0..4 {
                    assert!(
                        (actual[channel] - expected[channel]).abs() <= 2.0e-6,
                        "pixel ({x},{y}) channel {channel}: {} != {}",
                        actual[channel],
                        expected[channel]
                    );
                }
            }
        }
        let (width_1, height_1, expected_level_1) = cpu_area_mip(&expected_base, 4, 4);
        assert_eq!((width_1, height_1), (2, 2));
        let actual_level_1 = output.readback_level(1).unwrap();
        assert_eq!(actual_level_1.len(), expected_level_1.len());
        for (index, (actual, expected)) in actual_level_1.iter().zip(&expected_level_1).enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() <= 2.0e-6,
                    "mip 1 texel {index} channel {channel}: {} != {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        let (width_2, height_2, expected_level_2) = cpu_area_mip(&expected_level_1, 2, 2);
        assert_eq!((width_2, height_2), (1, 1));
        let actual_level_2 = output.readback_level(2).unwrap();
        assert_eq!(actual_level_2.len(), 1);
        for channel in 0..4 {
            assert!(
                (actual_level_2[0][channel] - expected_level_2[0][channel]).abs() <= 2.0e-6,
                "last mip channel {channel}: {} != {}",
                actual_level_2[0][channel],
                expected_level_2[0][channel]
            );
        }
    }
}
