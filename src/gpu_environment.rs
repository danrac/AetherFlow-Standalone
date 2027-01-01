//! Resident GPU preprocessing for environment lighting and reflections.
//!
//! File decoding remains at the media boundary. Source interpretation,
//! bilinear environment sampling, SH projection, reflection baking, and mip
//! generation run on the shared GPU. Only the 27 SH scalars and a compact
//! validation word return to the host; reflection pixels remain resident for
//! scene-atlas copies.

use crate::{
    document::Document,
    environment::{self, Coefficients},
    error,
    gpu_context::GpuContext,
    gpu_mesh_textures::{self, GpuMeshTexture, Interpretation},
    lighting, media, Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const REFLECTION_WIDTH: u32 = 256;
const REFLECTION_HEIGHT: u32 = 128;
const MAX_SOURCE_PIXELS: u64 = 16_777_216;

#[derive(Clone)]
pub struct GpuEnvironment {
    pub coefficients: Coefficients,
    pub reflection: Option<Arc<GpuMeshTexture>>,
    pub rotation: f64,
}

const ENVIRONMENT_WGSL: &str = r#"
struct Params {
    dimensions: vec4<u32>, // source width/height, output width/height
    knobs: vec4<f32>, // yaw cosine/sine, intensity, reflection strength
}
@group(0) @binding(0) var source_image: texture_2d<f32>;
@group(0) @binding(1) var reflection_image: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<storage, read_write> coefficients: array<f32>;
@group(0) @binding(3) var<uniform> params: Params;
@group(0) @binding(4) var<storage, read_write> validation: array<atomic<u32>>;

fn sample_environment(u: f32, v: f32) -> vec3<f32> {
    let width = i32(params.dimensions.x);
    let height = i32(params.dimensions.y);
    let x = u * f32(width) - 0.5;
    let y = v * f32(height) - 0.5;
    let left = i32(floor(x));
    let bottom = i32(floor(y));
    let fx = x - floor(x);
    let fy = y - floor(y);
    let x0 = ((left % width) + width) % width;
    let x1 = ((left + 1) % width + width) % width;
    let y0 = clamp(bottom, 0, height - 1);
    let y1 = clamp(bottom + 1, 0, height - 1);
    let p00 = textureLoad(source_image, vec2<i32>(x0, y0), 0).rgb;
    let p10 = textureLoad(source_image, vec2<i32>(x1, y0), 0).rgb;
    let p01 = textureLoad(source_image, vec2<i32>(x0, y1), 0).rgb;
    let p11 = textureLoad(source_image, vec2<i32>(x1, y1), 0).rgb;
    let bottom_rgb = mix(p00, p10, fx);
    let top_rgb = mix(p01, p11, fx);
    return mix(bottom_rgb, top_rgb, fy);
}

fn basis(index: u32, direction: vec3<f32>) -> f32 {
    let x = direction.x;
    let y = direction.y;
    let z = direction.z;
    switch index {
        case 0u: { return 0.28209479177387814; }
        case 1u: { return 0.4886025119029199 * y; }
        case 2u: { return 0.4886025119029199 * z; }
        case 3u: { return 0.4886025119029199 * x; }
        case 4u: { return 1.0925484305920792 * x * y; }
        case 5u: { return 1.0925484305920792 * y * z; }
        case 6u: { return 0.31539156525252005 * (3.0 * z * z - 1.0); }
        case 7u: { return 1.0925484305920792 * x * z; }
        default: { return 0.5462742152960396 * (x * x - y * y); }
    }
}

fn finite(value: f32) -> bool {
    return (bitcast<u32>(value) & 0x7f800000u) != 0x7f800000u;
}

@compute @workgroup_size(8, 1, 1)
fn project_sh(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= 27u) { return; }
    let coefficient = gid.x / 3u;
    let channel = gid.x % 3u;
    var sum = 0.0;
    let rotation_sin = params.knobs.y;
    let rotation_cos = params.knobs.x;
    for (var y = 0u; y < 32u; y += 1u) {
        let v = (f32(y) + 0.5) / 32.0;
        let theta = v * 3.141592653589793;
        let top_cos = cos(f32(y) / 32.0 * 3.141592653589793);
        let bottom_cos = cos(f32(y + 1u) / 32.0 * 3.141592653589793);
        let weight = (top_cos - bottom_cos) * 6.283185307179586 / 64.0;
        for (var x = 0u; x < 64u; x += 1u) {
            let u = (f32(x) + 0.5) / 64.0;
            let phi = (u - 0.5) * 6.283185307179586;
            let direction = vec3<f32>(
                sin(theta) * sin(phi),
                -cos(theta),
                sin(theta) * cos(phi),
            );
            let rotated = vec3<f32>(
                direction.x * rotation_cos + direction.z * rotation_sin,
                direction.y,
                direction.z * rotation_cos - direction.x * rotation_sin,
            );
            let radiance = max(sample_environment(u, v), vec3<f32>(0.0));
            let convolution = select(select(0.25, 0.6666666666666666, coefficient < 4u), 1.0, coefficient == 0u);
            sum += radiance[channel] * basis(coefficient, rotated) * weight * convolution;
        }
    }
    let result = sum * params.knobs.z;
    if (!finite(result) || abs(result) > 1.0e20) { atomicOr(&validation[0], 1u); }
    coefficients[gid.x] = result;
}

@compute @workgroup_size(8, 8, 1)
fn bake_reflection(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.dimensions.z || gid.y >= params.dimensions.w) { return; }
    let u = (f32(gid.x) + 0.5) / f32(params.dimensions.z);
    let v = (f32(gid.y) + 0.5) / f32(params.dimensions.w);
    let rgb = max(sample_environment(u, v), vec3<f32>(0.0)) * params.knobs.w;
    if (!finite(rgb.r) || !finite(rgb.g) || !finite(rgb.b)
        || max(max(rgb.r, rgb.g), rgb.b) > 1.0e20) {
        atomicOr(&validation[0], 1u);
    }
    textureStore(reflection_image, vec2<i32>(gid.xy), vec4<f32>(rgb, 1.0));
}
"#;

struct Pipelines {
    context: Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    project: wgpu::ComputePipeline,
    reflection: wgpu::ComputePipeline,
}

static PIPELINES: OnceLock<Mutex<Option<Arc<Pipelines>>>> = OnceLock::new();

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-environment", &message.to_string())
}

fn pipelines(context: Arc<GpuContext>) -> Result<Arc<Pipelines>> {
    let cache = PIPELINES.get_or_init(Default::default);
    let mut guard = cache
        .lock()
        .map_err(|_| fail("GPU_ENVIRONMENT_ERROR", "pipeline cache lock poisoned"))?;
    if let Some(installed) = guard.as_ref() {
        if !Arc::ptr_eq(&installed.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "environment pipeline belongs to another GPU context",
            ));
        }
        return Ok(installed.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_ENVIRONMENT_ERROR", "shared pipeline lock poisoned"))?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GPU environment SH/reflection layout"),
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
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(27 * 4),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(32),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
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
            label: Some("GPU environment SH/reflection pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GPU environment SH/reflection kernels"),
            source: wgpu::ShaderSource::Wgsl(ENVIRONMENT_WGSL.into()),
        });
    let make = |label, entry| {
        context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
    };
    let project = make("GPU environment SH projection", "project_sh");
    let reflection = make("GPU environment reflection bake", "bake_reflection");
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    drop(_pipeline_guard);
    let installed = Arc::new(Pipelines {
        context,
        layout,
        project,
        reflection,
    });
    *guard = Some(installed.clone());
    Ok(installed)
}

/// Decode an authored environment and compute its SH/reflection inputs on GPU.
/// `environment::load_scene` remains the independent CPU/reference path.
pub fn load_scene(doc: &Document) -> Result<GpuEnvironment> {
    let passes = crate::scene_render_settings::effective(doc);
    let Some(settings) = lighting::light(doc).environment.filter(|_| passes.environment_diffuse || passes.environment_reflections) else {
        return Ok(GpuEnvironment {
            coefficients: [[0.0; 3]; 9],
            reflection: None,
            rotation: 0.0,
        });
    };
    environment::validate(doc, &settings)?;
    let item = doc
        .assets
        .iter()
        .find(|asset| asset.id == settings.source && asset.kind == "image")
        .ok_or_else(|| fail("INVALID_VALUE", "environment source image is missing"))?;
    let path = item.path.as_deref().ok_or_else(|| {
        fail(
            "GPU_SOURCE_UNAVAILABLE",
            "environment image has no file path",
        )
    })?;
    let decoded = media::decode_gpu_source(std::path::Path::new(path))?;
    let source_pixels = u64::from(decoded.width) * u64::from(decoded.height);
    if source_pixels == 0 || source_pixels > MAX_SOURCE_PIXELS {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "environment decode is bounded to 16M pixels",
        ));
    }
    let context = crate::gpu_context::shared().map_err(|e| fail("GPU_UNAVAILABLE", e))?;
    let source_bytes = source_pixels
        .checked_mul(16)
        .and_then(|bytes| bytes.checked_add(decoded.bytes.len() as u64))
        .and_then(|bytes| bytes.checked_add(8))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "environment source byte size overflow"))?;
    let mut source_reservation =
        context.reserve_transient(source_bytes, "environment decoded source texture")?;
    let source = Arc::new(gpu_mesh_textures::upload_decoded(
        &decoded,
        Interpretation::Color,
        false,
    )?);
    let device_limits = context.device.limits();
    if REFLECTION_WIDTH > device_limits.max_texture_dimension_2d
        || REFLECTION_HEIGHT > device_limits.max_texture_dimension_2d
        || 27 * 4 > device_limits.max_storage_buffer_binding_size
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "environment outputs exceed GPU device limits",
        ));
    }
    let pipeline = pipelines(context.clone())?;
    let reflection_enabled = passes.environment_reflections && settings.reflections > 0.0;
    let reflection_width = if reflection_enabled {
        REFLECTION_WIDTH
    } else {
        1
    };
    let reflection_height = if reflection_enabled {
        REFLECTION_HEIGHT
    } else {
        1
    };
    let reflection_reservation = gpu_mesh_textures::reserve_generated_texture(
        &context,
        reflection_width,
        reflection_height,
        reflection_enabled,
        "environment reflection texture",
    )?;
    let reflection_texture = Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("GPU environment reflection and mip chain"),
        size: wgpu::Extent3d {
            width: reflection_width,
            height: reflection_height,
            depth_or_array_layers: 1,
        },
        mip_level_count: if reflection_enabled { 9 } else { 1 },
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    }));
    let reflection_view = reflection_texture.create_view(&wgpu::TextureViewDescriptor {
        label: Some("GPU environment reflection base"),
        format: Some(wgpu::TextureFormat::Rgba32Float),
        dimension: Some(wgpu::TextureViewDimension::D2),
        usage: Some(wgpu::TextureUsages::STORAGE_BINDING),
        aspect: wgpu::TextureAspect::All,
        base_mip_level: 0,
        mip_level_count: Some(1),
        base_array_layer: 0,
        array_layer_count: Some(1),
    });
    let source_view = source.mip_view(0)?;
    let coefficients = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU environment SH coefficients"),
        size: 27 * 4,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let validation = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU environment validation status"),
            contents: &[0; 4],
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let dimensions = [
        decoded.width,
        decoded.height,
        REFLECTION_WIDTH,
        REFLECTION_HEIGHT,
    ];
    let (sin, cos) = settings.rotation.to_radians().sin_cos();
    let knobs = [
        cos as f32,
        sin as f32,
        settings.intensity as f32,
        (settings.intensity * settings.reflections) as f32,
    ];
    let mut uniform_bytes = dimensions
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    uniform_bytes.extend(knobs.into_iter().flat_map(f32::to_le_bytes));
    let uniform = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU environment sampling parameters"),
            contents: &uniform_bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let coeff_staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU environment SH readback"),
        size: 27 * 4,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let status_staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU environment validation readback"),
        size: 4,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GPU environment SH/reflection bindings"),
            layout: &pipeline.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&reflection_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: coefficients.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: validation.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPU environment SH/reflection preprocessing"),
        });
    if passes.environment_diffuse {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Project environment to 9-band SH"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline.project);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(4, 1, 1);
    }
    let reflection = if reflection_enabled {
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Bake environment reflection base"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline.reflection);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(
                REFLECTION_WIDTH.div_ceil(8),
                REFLECTION_HEIGHT.div_ceil(8),
                1,
            );
        }
        // The shared mesh mip kernel preserves the reflection map's historical
        // 2×2 edge-clamped box chain without reading pixels back to the CPU.
        let wrapped = gpu_mesh_textures::wrap_generated_texture_reserved(
            context.clone(),
            reflection_texture.clone(),
            REFLECTION_WIDTH,
            REFLECTION_HEIGHT,
            Interpretation::Color,
            &mut encoder,
            Some(reflection_reservation),
        )?;
        Some(Arc::new(wrapped))
    } else {
        None
    };
    encoder.copy_buffer_to_buffer(&coefficients, 0, &coeff_staging, 0, 27 * 4);
    encoder.copy_buffer_to_buffer(&validation, 0, &status_staging, 0, 4);
    let submission = context.queue.submit([encoder.finish()]);
    source_reservation.track_submission(&submission);
    if let Some(reflection) = reflection.as_ref() {
        reflection.track_transient_submission(&submission);
    }
    let coefficient_bytes = map_read(&context, &coeff_staging, Some(submission))?;
    let status_bytes = map_read(&context, &status_staging, None)?;
    if u32::from_le_bytes(status_bytes[..4].try_into().unwrap()) != 0 {
        return Err(fail(
            "INVALID_VALUE",
            "environment output contains unsupported or nonfinite radiance",
        ));
    }
    let values = coefficient_bytes
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()) as f64)
        .collect::<Vec<_>>();
    if values.len() != 27
        || values
            .iter()
            .any(|value| !value.is_finite() || value.abs() > 1e20)
    {
        return Err(fail("INVALID_VALUE", "invalid SH coefficient result"));
    }
    let coefficients =
        std::array::from_fn(|band| std::array::from_fn(|channel| values[band * 3 + channel]));
    Ok(GpuEnvironment {
        coefficients,
        reflection,
        rotation: settings.rotation,
    })
}

fn map_read(
    context: &GpuContext,
    buffer: &wgpu::Buffer,
    submission: Option<wgpu::SubmissionIndex>,
) -> Result<Vec<u8>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: submission,
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    let mapped = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    let bytes = mapped.to_vec();
    drop(mapped);
    buffer.unmap();
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn environment_fixture(path: &std::path::Path) -> Document {
        let (mut doc, layer_id) =
            crate::primitives::add(&crate::editor::blank(), "sphere").unwrap();
        let mut source = doc.assets[0].clone();
        source.id = "environment-fixture".into();
        source.kind = "image".into();
        source.primitive = None;
        source.path = Some(path.display().to_string());
        source.size = [8.0, 4.0];
        doc.assets.push(source);
        crate::editor::feature(&mut doc, "media-sources.v1");
        let mut light = lighting::light(&doc);
        light.environment = Some(environment::Environment {
            source: "environment-fixture".into(),
            intensity: 1.7,
            rotation: 37.0,
            reflections: 0.8,
        });
        lighting::set(&mut doc, &layer_id, lighting::Surface::default(), light).unwrap();
        doc
    }

    fn read_texture_level(
        context: &GpuContext,
        texture: &wgpu::Texture,
        level: u32,
        width: u32,
        height: u32,
    ) -> Vec<[f32; 4]> {
        let unpadded_stride = width * 16;
        let stride = unpadded_stride.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GPU environment test readback"),
            size: u64::from(stride) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("GPU environment test readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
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
        let submission = context.queue.submit([encoder.finish()]);
        let bytes = map_read(context, &buffer, Some(submission)).unwrap();
        let mut pixels = Vec::with_capacity((width * height) as usize);
        for y in 0..height as usize {
            let row = &bytes[y * stride as usize..][..unpadded_stride as usize];
            pixels.extend(row.chunks_exact(16).map(|pixel| {
                std::array::from_fn(|channel| {
                    f32::from_le_bytes(pixel[channel * 4..channel * 4 + 4].try_into().unwrap())
                })
            }));
        }
        pixels
    }

    #[test]
    fn environment_kernels_are_valid_wgsl() {
        let module =
            wgpu::naga::front::wgsl::parse_str(ENVIRONMENT_WGSL).expect("parse environment WGSL");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("validate environment WGSL");
    }

    #[test]
    #[ignore = "requires native Metal/DX12 device"]
    fn native_gpu_environment_sh_and_reflection_match_cpu_reference() {
        let path = std::env::temp_dir().join(format!(
            "aetherflow-gpu-environment-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let source = image::RgbaImage::from_fn(8, 4, |x, y| {
            image::Rgba([
                ((x * 37 + y * 11) % 256) as u8,
                ((x * 19 + y * 53) % 256) as u8,
                ((x * 71 + y * 7) % 256) as u8,
                if (x + y) % 5 == 0 {
                    0
                } else {
                    96 + ((x * 17) % 160) as u8
                },
            ])
        });
        source.save(&path).unwrap();
        let doc = environment_fixture(&path);
        let mut switches = doc.clone();
        crate::editor::feature(&mut switches, "render-engine-properties.v1");
        switches.composition_mut().render_engine.final_render.environment_diffuse = false;
        let reflection_only = load_scene(&switches).unwrap();
        assert_eq!(reflection_only.coefficients, [[0.;3];9]);
        assert!(reflection_only.reflection.is_some());
        switches.composition_mut().render_engine.final_render.environment_reflections = false;
        let both_off = load_scene(&switches).unwrap();
        assert_eq!(both_off.coefficients, [[0.;3];9]);
        assert!(both_off.reflection.is_none());
        switches.composition_mut().render_engine.final_render.environment_diffuse = true;
        let diffuse_only = load_scene(&switches).unwrap();
        assert!(diffuse_only.coefficients.iter().flatten().any(|v|v.abs()>0.001));
        assert!(diffuse_only.reflection.is_none());
        let legacy_preview = crate::scene_render_settings::preview(|| load_scene(&switches)).unwrap();
        assert!(legacy_preview.reflection.is_some());
        assert_eq!(diffuse_only.coefficients, legacy_preview.coefficients);
        let actual = load_scene(&doc).unwrap();
        let (expected_coefficients, expected_reflection) = environment::load_scene(&doc).unwrap();
        let coefficient_error = actual
            .coefficients
            .iter()
            .flatten()
            .zip(expected_coefficients.iter().flatten())
            .map(|(actual, expected)| (actual - expected).abs())
            .fold(0.0f64, f64::max);
        assert!(coefficient_error < 0.02, "SH max error {coefficient_error}");
        let actual_reflection = actual.reflection.as_ref().unwrap();
        let expected_reflection = expected_reflection.unwrap();
        assert_eq!(actual_reflection.width(), REFLECTION_WIDTH);
        assert_eq!(actual_reflection.height(), REFLECTION_HEIGHT);
        assert_eq!(actual_reflection.mip_count(), 9);
        let context = actual_reflection.context();
        let actual_base = read_texture_level(
            &context,
            &actual_reflection.texture(),
            0,
            REFLECTION_WIDTH,
            REFLECTION_HEIGHT,
        );
        let base_error = actual_base
            .iter()
            .flatten()
            .zip(expected_reflection.pixels.iter().flatten())
            .map(|(actual, expected)| (actual - expected).abs())
            .fold(0.0f32, f32::max);
        assert!(base_error < 0.001, "reflection base max error {base_error}");
        let actual_mip = read_texture_level(
            &context,
            &actual_reflection.texture(),
            1,
            REFLECTION_WIDTH / 2,
            REFLECTION_HEIGHT / 2,
        );
        let mip_offset = REFLECTION_WIDTH as usize * REFLECTION_HEIGHT as usize;
        let mip_count = (REFLECTION_WIDTH as usize / 2) * (REFLECTION_HEIGHT as usize / 2);
        let mip_error = actual_mip
            .iter()
            .flatten()
            .zip(
                expected_reflection.pixels[mip_offset..mip_offset + mip_count]
                    .iter()
                    .flatten(),
            )
            .map(|(actual, expected)| (actual - expected).abs())
            .fold(0.0f32, f32::max);
        assert!(mip_error < 0.001, "reflection mip max error {mip_error}");
        let last_level = actual_reflection.mip_count() - 1;
        let actual_last =
            read_texture_level(&context, &actual_reflection.texture(), last_level, 1, 1);
        let expected_last = expected_reflection.pixels.last().unwrap();
        let last_error = actual_last[0]
            .iter()
            .zip(expected_last)
            .map(|(actual, expected)| (actual - expected).abs())
            .fold(0.0f32, f32::max);
        assert!(
            last_error < 0.001,
            "reflection last mip max error {last_error}"
        );
        std::fs::remove_file(path).unwrap();
    }
}
