//! Ordered instanced GPU rasterization for the external particle generator.
//! Particle births, positions and appearance are prepared by the existing
//! deterministic CPU simulation; each pixel is still produced by the GPU.
use crate::{
    error,
    gpu_context::GpuContext,
    render::{Image, ImageRole},
    Result,
};
use std::{
    collections::HashMap,
    hash::Hash,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use wgpu::util::DeviceExt;

const MAX_INSTANCES: usize = 100_000;
const MAX_PIXEL_VISITS: u64 = 50_000_000;
const MAX_ATLAS_LAYERS: usize = 64;
const MAX_ATLAS_PIXELS: usize = 1_048_576;
const MAX_IMAGE_BYTES: u64 = 512 * 1024 * 1024;
const SPRITE_RESIZE_WGSL: &str = r#"
struct Params { source_size: vec2<u32>, target_size: vec2<u32> }
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn load_clamped(position: vec2<i32>) -> vec4<f32> {
    let high = vec2<i32>(params.source_size) - vec2<i32>(1);
    return textureLoad(source, clamp(position, vec2<i32>(0), high), 0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.target_size.x || gid.y >= params.target_size.y { return; }
    let source_xy = (vec2<f32>(gid.xy) + vec2<f32>(0.5)) *
        vec2<f32>(params.source_size) / vec2<f32>(params.target_size) - vec2<f32>(0.5);
    let low = vec2<i32>(floor(source_xy));
    let fraction = fract(source_xy);
    let top = mix(load_clamped(low), load_clamped(low + vec2<i32>(1, 0)), fraction.x);
    let bottom = mix(load_clamped(low + vec2<i32>(0, 1)), load_clamped(low + vec2<i32>(1, 1)), fraction.x);
    textureStore(destination, vec2<i32>(gid.xy), mix(top, bottom, fraction.y));
}
"#;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleDrawInstance {
    pub center: [f32; 2],
    pub half_size: [f32; 2],
    pub rotation_radians: f32,
    pub opacity: f32,
    pub color_multiplier: [f32; 3],
    pub uv_rect: [f32; 4],
    pub sprite_layer: u32,
    pub uses_sprite: bool,
    /// Selects the historical full-radius sprite UV operation order when
    /// `pixel_center_clip` is present.
    pub pixel_center_clip_legacy_uv: bool,
    /// Inclusive output pixel-index bounds for CPU-equivalent unrotated sprite
    /// coverage: `[min_x, max_x, min_y, max_y]`. An empty axis is encoded with
    /// `min > max`. `None` keeps the historical rasterization path.
    pub pixel_center_clip: Option<[u16; 4]>,
}

/// Derive the exact integer pixel-center interval accepted by the existing CPU
/// sprite UV test. The monotone searches evaluate the same f64 expressions as
/// that test, including the legacy base-radius branch. The GPU uses these
/// bounds only to clip a slightly expanded quad; sprite UVs still describe the
/// original unexpanded quad.
pub(crate) fn cpu_sprite_pixel_center_clip(
    center: [f64; 2],
    half_size: [f64; 2],
    rotation_degrees: f64,
    legacy_base_radius_uv: bool,
    extent: [u32; 2],
) -> Option<[u16; 4]> {
    if rotation_degrees != 0.0
        || extent[0] == 0
        || extent[1] == 0
        || extent[0] > 8192
        || extent[1] > 8192
        || center.iter().any(|v| !v.is_finite() || v.abs() > 16_384.0)
        || half_size
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.0 || *v > 8192.0)
    {
        return None;
    }

    fn axis_bounds(limit: u32, center: f64, radius: f64, legacy: bool) -> [u16; 2] {
        let uv = |pixel: u32| {
            if legacy {
                (pixel as f64 + 0.5 - (center - radius)) / (2.0 * radius)
            } else {
                let delta = pixel as f64 + 0.5 - center;
                (delta + radius) / (2.0 * radius)
            }
        };
        let first_inside = |predicate: &dyn Fn(f64) -> bool| {
            let (mut low, mut high) = (0u32, limit);
            while low < high {
                let middle = low + (high - low) / 2;
                if predicate(uv(middle)) {
                    high = middle;
                } else {
                    low = middle + 1;
                }
            }
            low
        };
        let first_nonnegative = first_inside(&|value| value >= 0.0);
        let first_above_one = first_inside(&|value| value > 1.0);
        if first_nonnegative >= first_above_one {
            [1, 0]
        } else {
            [first_nonnegative as u16, (first_above_one - 1) as u16]
        }
    }

    let x = axis_bounds(extent[0], center[0], half_size[0], legacy_base_radius_uv);
    let y = axis_bounds(extent[1], center[1], half_size[1], legacy_base_radius_uv);
    Some([x[0], x[1], y[0], y[1]])
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParticleSpriteAtlas {
    pub width: u32,
    pub height: u32,
    /// Premultiplied linear RGBA frames, all of equal dimensions.
    pub frames: Vec<Vec<[f32; 4]>>,
}

/// A resident array of premultiplied linear RGBA32F sprite frames.
///
/// The texture must be created on the same shared device as the template
/// frame, with `TEXTURE_BINDING` usage and a D2-array view. Runtime owns atlas
/// caching and source-frame preparation; this renderer never reads it back.
#[derive(Clone)]
pub struct ParticleSpriteTextureArray {
    pub texture: Arc<wgpu::Texture>,
    pub width: u32,
    pub height: u32,
    pub layers: u32,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct ParticleGpuReport {
    pub effect_id: String,
    pub effect_passes: u32,
    pub precision_passes: u32,
    pub particle_count: usize,
    pub upload_bytes: u64,
    pub readback_bytes: u64,
    pub elapsed_ms: f64,
    pub adapter: String,
}

static REPORTS: OnceLock<Mutex<Vec<ParticleGpuReport>>> = OnceLock::new();
static SPRITE_RESIZE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();

/// Build a D2-array sprite texture from already-resident premultiplied color
/// frames. Same-size inputs are copied directly; other frame sizes are
/// bilinearly resized on the GPU. This function never reads pixels to CPU.
pub fn sprite_frames_to_array(
    frames: &[crate::gpu_frame::GpuFrame],
    target_size: [u32; 2],
) -> Result<ParticleSpriteTextureArray> {
    let first = frames
        .first()
        .ok_or_else(|| fail("sprite frame array is empty"))?;
    let context = first.context();
    let device = &context.device;
    let limits = device.limits();
    let aggregate_pixels = usize::try_from(target_size[0])
        .ok()
        .and_then(|width| {
            usize::try_from(target_size[1])
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(frames.len()));
    if frames.len() > MAX_ATLAS_LAYERS
        || frames.len() as u32 > limits.max_texture_array_layers
        || target_size[0] == 0
        || target_size[1] == 0
        || target_size[0] > limits.max_texture_dimension_2d
        || target_size[1] > limits.max_texture_dimension_2d
        || aggregate_pixels.is_none_or(|pixels| pixels == 0 || pixels > MAX_ATLAS_PIXELS)
        || aggregate_pixels
            .is_some_and(|pixels| (pixels as u64).saturating_mul(16) > MAX_IMAGE_BYTES)
        || frames.iter().any(|frame| {
            frame.role() != ImageRole::Color
                || frame.width() == 0
                || frame.height() == 0
                || !Arc::ptr_eq(&context, &frame.context())
                || frame.width() > limits.max_texture_dimension_2d
                || frame.height() > limits.max_texture_dimension_2d
                || frame.texture().format() != wgpu::TextureFormat::Rgba32Float
                || !frame
                    .texture()
                    .usage()
                    .contains(wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING)
        })
    {
        return Err(fail(
            "resident sprite frames exceed atlas limits or are incompatible",
        ));
    }
    if !context.format_features.allowed_usages.contains(
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | if frames
                .iter()
                .any(|frame| [frame.width(), frame.height()] != target_size)
            {
                wgpu::TextureUsages::STORAGE_BINDING
            } else {
                wgpu::TextureUsages::empty()
            },
    ) {
        return Err(fail(
            "adapter cannot create a resident sprite texture array",
        ));
    }

    let output = Arc::new(device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Resident particle sprite texture array"),
        size: wgpu::Extent3d {
            width: target_size[0],
            height: target_size[1],
            depth_or_array_layers: frames.len() as u32,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    }));
    let has_resize = frames
        .iter()
        .any(|frame| [frame.width(), frame.height()] != target_size);
    let resize_pipeline = if has_resize {
        Some(sprite_resize_pipeline(&context)?)
    } else {
        None
    };
    let temporary = has_resize.then(|| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Resident sprite resize scratch"),
            size: wgpu::Extent3d {
                width: target_size[0],
                height: target_size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    });
    let temporary_view = temporary
        .as_ref()
        .map(|texture| texture.create_view(&Default::default()));
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Resident particle sprite array assembly"),
    });
    for (layer, frame) in frames.iter().enumerate() {
        let destination = wgpu::TexelCopyTextureInfo {
            texture: &output,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: layer as u32,
            },
            aspect: wgpu::TextureAspect::All,
        };
        if [frame.width(), frame.height()] == target_size {
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: frame.texture(),
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                destination,
                wgpu::Extent3d {
                    width: target_size[0],
                    height: target_size[1],
                    depth_or_array_layers: 1,
                },
            );
        } else {
            let pipeline = resize_pipeline.as_ref().expect("resize pipeline exists");
            let target_view = temporary_view.as_ref().expect("resize scratch exists");
            let params = [
                frame.width(),
                frame.height(),
                target_size[0],
                target_size[1],
            ];
            let params_bytes: Vec<u8> = params.into_iter().flat_map(u32::to_le_bytes).collect();
            let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Resident sprite resize parameters"),
                contents: &params_bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let source_view = frame.texture().create_view(&Default::default());
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Resident sprite resize"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&source_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(target_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: params_buffer.as_entire_binding(),
                    },
                ],
            });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Resident sprite resize"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(target_size[0].div_ceil(8), target_size[1].div_ceil(8), 1);
            }
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: temporary.as_ref().expect("resize scratch exists"),
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                destination,
                wgpu::Extent3d {
                    width: target_size[0],
                    height: target_size[1],
                    depth_or_array_layers: 1,
                },
            );
        }
    }
    context.queue.submit([encoder.finish()]);
    Ok(ParticleSpriteTextureArray {
        texture: output,
        width: target_size[0],
        height: target_size[1],
        layers: frames.len() as u32,
    })
}

fn sprite_resize_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = SPRITE_RESIZE_PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("sprite resize pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Resident sprite resize ABI"),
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
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Resident sprite resize pipeline layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Resident sprite resize"),
        source: wgpu::ShaderSource::Wgsl(SPRITE_RESIZE_WGSL.into()),
    });
    let built = Arc::new(
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Resident sprite resize"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        }),
    );
    if let Some(problem) = pollster::block_on(scope.pop()) {
        return Err(fail(problem));
    }
    *cache = Some(built.clone());
    Ok(built)
}

pub fn clear_reports() {
    if let Ok(mut reports) = REPORTS.get_or_init(Default::default).lock() {
        reports.clear();
    }
}

pub fn take_reports() -> Vec<ParticleGpuReport> {
    REPORTS
        .get_or_init(Default::default)
        .lock()
        .map(|mut reports| std::mem::take(&mut *reports))
        .unwrap_or_default()
}

#[derive(Hash, Eq, PartialEq)]
struct PipelineKey {
    source: String,
}
static PIPELINES: OnceLock<Mutex<HashMap<PipelineKey, Arc<wgpu::RenderPipeline>>>> =
    OnceLock::new();
static PRECISION_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error("GPU_PARTICLE_ERROR", "gpu-particles", &message.to_string())
}

fn pipeline(ctx: &GpuContext, source: &str) -> Result<Arc<wgpu::RenderPipeline>> {
    let key = PipelineKey {
        source: source.to_owned(),
    };
    let cache = PIPELINES.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.get(&key) {
        return Ok(pipeline.clone());
    }
    let _device_scope = ctx
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU pipeline lock poisoned"))?;
    if !ctx
        .device_features
        .contains(wgpu::Features::FLOAT32_BLENDABLE)
        || !ctx
            .format_features
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::BLENDABLE)
        || !ctx
            .format_features
            .allowed_usages
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC)
    {
        return Err(fail(
            "adapter does not support premultiplied RGBA32F blending",
        ));
    }
    let device = &ctx.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Particle render ABI"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Particle render pipeline layout"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Verified particle draw shader"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let target = wgpu::ColorTargetState {
        format: wgpu::TextureFormat::Rgba32Float,
        blend: Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        }),
        write_mask: wgpu::ColorWrites::ALL,
    };
    let built = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Ordered particle instanced quads"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(target)],
        }),
        multiview_mask: None,
        cache: None,
    });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail(validation));
    }
    let built = Arc::new(built);
    cache.insert(key, built.clone());
    Ok(built)
}

fn precision_pipeline(ctx: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = PRECISION_PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("precision pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _device_scope = ctx
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU pipeline lock poisoned"))?;
    let device = &ctx.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Particle precision boundary ABI"),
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
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Particle precision boundary pipeline layout"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Shared GPU precision boundary"),
        source: wgpu::ShaderSource::Wgsl(crate::gpu_effects::PRECISION_WGSL.into()),
    });
    let built = Arc::new(
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Shared GPU precision boundary"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        }),
    );
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail(validation));
    }
    *cache = Some(built.clone());
    Ok(built)
}

/// Draw ordered particles over a resident frame without mapping pixels to the
/// CPU. The input frame supplies dimensions, time and (for legacy v0) source
/// alpha; the output is a fresh transparent replacement frame, matching the
/// generator's existing semantics. If any instance sets `pixel_center_clip`,
/// `shader_source` must implement the `particle-pixel-center-clip.v1` ABI
/// extension advertised by its GPU particle package.
pub fn draw_frame(
    template: &crate::gpu_frame::GpuFrame,
    shader_source: &str,
    instances: &[ParticleDrawInstance],
    atlas: Option<&ParticleSpriteTextureArray>,
    source_alpha_mask: bool,
    depth: u8,
    cancelled: &dyn Fn() -> bool,
) -> Result<(crate::gpu_frame::GpuFrame, ParticleGpuReport)> {
    draw_impl(template,shader_source,instances,atlas,source_alpha_mask,depth,cancelled,None)
}

pub(crate) fn draw_3d(template:&crate::gpu_frame::GpuFrame,draw:crate::particles3d::Draw,depth:u8,cancelled:&dyn Fn()->bool)->Result<(crate::gpu_frame::GpuFrame,ParticleGpuReport)>{
draw_impl(template,crate::particles3d::SHADER,&[],None,false,depth,cancelled,Some(draw))
}

#[allow(clippy::too_many_arguments)]
fn draw_impl(
    template: &crate::gpu_frame::GpuFrame,
    shader_source: &str,
    instances: &[ParticleDrawInstance],
    atlas: Option<&ParticleSpriteTextureArray>,
    source_alpha_mask: bool,
    depth: u8,
    cancelled: &dyn Fn() -> bool,
draw:Option<crate::particles3d::Draw>,
) -> Result<(crate::gpu_frame::GpuFrame, ParticleGpuReport)> {

let count=draw.as_ref().map_or(instances.len(),|d|d.count);
let effect_id=if draw.is_some(){"particles3d"}else{"com.aetherflow.builtin.particles"};
    let started = Instant::now();
    let ctx = template.context();
    let device_limits = ctx.device.limits();
    let width = template.width();
    let height = template.height();
    if template.role() != ImageRole::Color
        || width == 0
        || height == 0
        || width as u64 * height as u64 * 16 > MAX_IMAGE_BYTES
        || width > device_limits.max_texture_dimension_2d
        || height > device_limits.max_texture_dimension_2d
    {
        return Err(fail("invalid or oversized resident color target"));
    }
    if count > MAX_INSTANCES {
        return Err(fail("particle instance budget exceeded"));
    }
    if !matches!(depth, 8 | 16 | 32) {
        return Err(fail("particle render precision must be 8, 16 or 32 bpc"));
    }
    if let Some(atlas) = atlas {
        let pixels = (atlas.width as usize)
            .checked_mul(atlas.height as usize)
            .and_then(|n| n.checked_mul(atlas.layers as usize));
        if atlas.width == 0
            || atlas.height == 0
            || atlas.layers == 0
            || atlas.layers as usize > MAX_ATLAS_LAYERS
            || atlas.width > device_limits.max_texture_dimension_2d
            || atlas.height > device_limits.max_texture_dimension_2d
            || pixels.is_none_or(|n| n == 0 || n > MAX_ATLAS_PIXELS)
            || atlas.texture.format() != wgpu::TextureFormat::Rgba32Float
            || atlas.texture.size().width != atlas.width
            || atlas.texture.size().height != atlas.height
            || atlas.texture.size().depth_or_array_layers != atlas.layers
            || !atlas
                .texture
                .usage()
                .contains(wgpu::TextureUsages::TEXTURE_BINDING)
        {
            return Err(fail("resident sprite atlas exceeds limits"));
        }
    }
    validate_instances(instances, width, height, atlas.map(|a| a.layers))?;
    if cancelled() {
        return Err(fail("particle draw cancelled"));
    }

    let render_pipeline = pipeline(&ctx, shader_source)?;
    let device = &ctx.device;
    let queue = &ctx.queue;
    let instance_bytes = draw.map_or_else(||encode_instances(instances), |d|d.bytes);
    if instance_bytes.len() as u64 > device.limits().max_storage_buffer_binding_size
        || instance_bytes.len() as u64 > device.limits().max_buffer_size
    {
        return Err(fail("particle instance buffer exceeds GPU limits"));
    }
    let instance_buffer = if instance_bytes.is_empty() {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Empty resident particle instance buffer"),
            size: 80,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        })
    } else {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Resident ordered particle instances"),
            contents: &instance_bytes,
            usage: wgpu::BufferUsages::STORAGE,
        })
    };

    let dummy_sprite = if atlas.is_none() {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Resident particle dummy sprite array"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[0u8; 16],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        Some(texture)
    } else {
        None
    };
    let (sprite_width, sprite_height, sprite_layers) = atlas
        .map(|a| (a.width, a.height, a.layers))
        .unwrap_or((1, 1, 1));
    let sprite_texture = atlas
        .map(|a| a.texture.as_ref())
        .or(dummy_sprite.as_ref())
        .expect("resident sprite texture is always available");
    let sprite_view = sprite_texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let header = [
        width,
        height,
        count as u32,
        sprite_width,
        sprite_height,
        sprite_layers,
        u32::from(atlas.is_some()),
        u32::from(source_alpha_mask),
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect::<Vec<_>>();
    let header_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Resident particle draw header"),
        contents: &header,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let source_view = template.texture().create_view(&Default::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Resident particle draw resources"),
        layout: &render_pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: instance_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&sprite_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: header_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&source_view),
            },
        ],
    });

    let output = Arc::new(crate::gpu_frame::create_frame_texture(
        &ctx,
        width,
        height,
        "Resident particle output RGBA32F",
    ));
    let output_view = output.create_view(&Default::default());
    let quantized = if depth != 32 {
        Some(Arc::new(crate::gpu_frame::create_frame_texture(
            &ctx,
            width,
            height,
            "Resident particle precision output",
        )))
    } else {
        None
    };
    let precision_resources = if let Some(quantized) = quantized.as_ref() {
        let pp = precision_pipeline(&ctx)?;
        let uniform = [width, height, u32::from(depth), 0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Resident particle precision parameters"),
            contents: &uniform,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let input_view = output.create_view(&Default::default());
        let output_view = quantized.create_view(&Default::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Resident particle precision resources"),
            layout: &pp.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&input_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform_buffer.as_entire_binding(),
                },
            ],
        });
        Some((pp, uniform_buffer, bind_group))
    } else {
        None
    };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Resident particle draw encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Resident ordered particle quads"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &output_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&render_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        if count>0 {
            pass.draw(0..6, 0..count as u32);
        }
    }
    if let Some((pp, _uniform, bind_group)) = precision_resources.as_ref() {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Resident particle precision boundary"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pp);
        pass.set_bind_group(0, bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    if cancelled() {
        return Err(fail("particle draw cancelled before submit"));
    }
    queue.submit([encoder.finish()]);
    let output = quantized.unwrap_or(output);
    let frame = crate::gpu_frame::GpuFrame::from_texture(
        ctx.clone(),
        output,
        width,
        height,
        template.time(),
        ImageRole::Color,
        depth,
        template.hdr(),
    )?;
    let report = ParticleGpuReport {
        effect_id: effect_id.into(),
        effect_passes: 1,
        precision_passes: u32::from(depth != 32),
        particle_count: count,
        upload_bytes: instance_bytes.len() as u64
            + header.len() as u64
            + if atlas.is_none() { 16 } else { 0 },
        readback_bytes: 0,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        adapter: format!("{:?}", ctx.adapter_info),
    };
    if let Ok(mut reports) = REPORTS.get_or_init(Default::default).lock() {
        if reports.len() < 256 {
            reports.push(report.clone());
        }
    }
    Ok((frame, report))
}

fn validate_instances(
    instances: &[ParticleDrawInstance],
    width: u32,
    height: u32,
    atlas_layers: Option<u32>,
) -> Result<()> {
    let mut visit_budget = 0u64;
    for instance in instances {
        let values = instance
            .center
            .into_iter()
            .chain(instance.half_size)
            .chain([instance.rotation_radians, instance.opacity])
            .chain(instance.color_multiplier)
            .chain(instance.uv_rect);
        if values.into_iter().any(|v| !v.is_finite())
            || instance.center.iter().any(|v| v.abs() > 1.0e9)
            || instance.half_size.iter().any(|v| *v < 0.0 || *v > 1.0e5)
            || !(-std::f32::consts::TAU..=std::f32::consts::TAU)
                .contains(&instance.rotation_radians)
            || !(0.0..=1.0).contains(&instance.opacity)
            || instance
                .color_multiplier
                .iter()
                .any(|v| !(0.0..=16.0).contains(v))
            || (instance.uses_sprite && atlas_layers.is_none())
            || (instance.uses_sprite && instance.sprite_layer >= atlas_layers.unwrap_or_default())
            || instance.uv_rect[0] < 0.0
            || instance.uv_rect[1] < 0.0
            || instance.uv_rect[2] > 1.0
            || instance.uv_rect[3] > 1.0
            || instance.uv_rect[0] > instance.uv_rect[2]
            || instance.uv_rect[1] > instance.uv_rect[3]
            || instance.pixel_center_clip.is_some_and(|bounds| {
                !instance.uses_sprite
                    || instance.rotation_radians != 0.0
                    || width > 8192
                    || height > 8192
                    || instance.half_size.iter().any(|v| *v <= 0.0 || *v > 8192.0)
                    || bounds[0] as u32 > width
                    || bounds[1] as u32 >= width
                    || bounds[2] as u32 > height
                    || bounds[3] as u32 >= height
            })
        {
            return Err(fail(
                "particle instance contains invalid geometry or appearance",
            ));
        }
        let (sin, cos) = instance.rotation_radians.sin_cos();
        let hx = cos.abs() * instance.half_size[0] + sin.abs() * instance.half_size[1];
        let hy = sin.abs() * instance.half_size[0] + cos.abs() * instance.half_size[1];
        let x0 = (instance.center[0] - hx - 0.5).floor().max(0.0) as u64;
        let y0 = (instance.center[1] - hy - 0.5).floor().max(0.0) as u64;
        let x1 = (instance.center[0] + hx + 0.5)
            .ceil()
            .min(width as f32)
            .max(0.0) as u64;
        let y1 = (instance.center[1] + hy + 0.5)
            .ceil()
            .min(height as f32)
            .max(0.0) as u64;
        visit_budget = visit_budget
            .checked_add(x1.saturating_sub(x0).saturating_mul(y1.saturating_sub(y0)))
            .ok_or_else(|| fail("particle raster budget overflow"))?;
        if visit_budget > MAX_PIXEL_VISITS {
            return Err(fail("particle raster pixel-visit budget exceeded"));
        }
    }
    Ok(())
}

fn encode_instances(instances: &[ParticleDrawInstance]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(instances.len() * 80);
    for instance in instances {
        let (sin, cos) = instance.rotation_radians.sin_cos();
        for v in [
            instance.center[0],
            instance.center[1],
            instance.half_size[0],
            instance.half_size[1],
            sin,
            cos,
            instance.opacity,
            0.0,
            instance.color_multiplier[0],
            instance.color_multiplier[1],
            instance.color_multiplier[2],
            0.0,
            instance.uv_rect[0],
            instance.uv_rect[1],
            instance.uv_rect[2],
            instance.uv_rect[3],
        ] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        // flags.y bit 0 preserves the sprite switch; bit 1 enables CPU-equivalent
        // pixel-center clipping; bit 2 selects the legacy UV operation order.
        // The packed bounds remain in the existing 80-byte instance ABI.
        let clip_flags = u32::from(instance.uses_sprite)
            | (u32::from(instance.pixel_center_clip.is_some()) << 1)
            | (u32::from(
                instance.pixel_center_clip.is_some() && instance.pixel_center_clip_legacy_uv,
            ) << 2);
        let (packed_x, packed_y) = instance.pixel_center_clip.map_or((0, 0), |bounds| {
            (
                u32::from(bounds[0]) | (u32::from(bounds[1]) << 16),
                u32::from(bounds[2]) | (u32::from(bounds[3]) << 16),
            )
        });
        for v in [instance.sprite_layer, clip_flags, packed_x, packed_y] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    bytes
}

/// Draw particles in caller-provided stable order into a fresh transparent
/// color image. `template` supplies dimensions and composition time only. If
/// any instance sets `pixel_center_clip`, `shader_source` must implement the
/// `particle-pixel-center-clip.v1` ABI extension advertised by its GPU particle
/// package.
#[expect(
    clippy::too_many_arguments,
    reason = "preserve the existing renderer call contract while this function remains public"
)]
pub fn draw(
    ctx: &GpuContext,
    shader_source: &str,
    template: &Image,
    instances: &[ParticleDrawInstance],
    atlas: Option<&ParticleSpriteAtlas>,
    source_alpha_mask: bool,
    depth: u8,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Image, ParticleGpuReport)> {
    let started = Instant::now();
    let device_limits = ctx.device.limits();
    if template.role != ImageRole::Color
        || template.width == 0
        || template.height == 0
        || template.pixels.len() != template.width as usize * template.height as usize
        || template.width as u64 * template.height as u64 * 16 > MAX_IMAGE_BYTES
        || template.width > device_limits.max_texture_dimension_2d
        || template.height > device_limits.max_texture_dimension_2d
    {
        return Err(fail("invalid or oversized color target"));
    }
    if instances.len() > MAX_INSTANCES {
        return Err(fail("particle instance budget exceeded"));
    }
    if !matches!(depth, 8 | 16 | 32) {
        return Err(fail("particle render precision must be 8, 16 or 32 bpc"));
    }
    if source_alpha_mask
        && template
            .pixels
            .iter()
            .any(|pixel| !pixel[3].is_finite() || !(0.0..=1.0).contains(&pixel[3]))
    {
        return Err(fail("source alpha mask contains invalid values"));
    }
    if let Some(atlas) = atlas {
        let pixels = (atlas.width as usize)
            .checked_mul(atlas.height as usize)
            .and_then(|n| n.checked_mul(atlas.frames.len()));
        if atlas.width == 0
            || atlas.height == 0
            || atlas.frames.is_empty()
            || atlas.frames.len() > MAX_ATLAS_LAYERS
            || atlas.width > device_limits.max_texture_dimension_2d
            || atlas.height > device_limits.max_texture_dimension_2d
            || pixels.is_none_or(|n| n == 0 || n > MAX_ATLAS_PIXELS)
            || atlas.frames.iter().any(|frame| {
                frame.len() != (atlas.width as usize * atlas.height as usize)
                    || frame.iter().flatten().any(|v| !v.is_finite())
                    || frame.iter().any(|px| !(0.0..=1.0).contains(&px[3]))
            })
        {
            return Err(fail(
                "sprite atlas exceeds limits or contains invalid pixels",
            ));
        }
        if !ctx
            .format_features
            .allowed_usages
            .contains(wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST)
        {
            return Err(fail(
                "adapter cannot bind and upload the RGBA32F sprite atlas",
            ));
        }
    }
    // Use the same bounds validation and raster-work budget in the host-image
    // and resident-frame APIs, including the optional CPU-derived clip.
    validate_instances(
        instances,
        template.width,
        template.height,
        atlas.map(|atlas| atlas.frames.len() as u32),
    )?;
    if cancelled() {
        return Err(fail("particle draw cancelled"));
    }
    let render_pipeline = pipeline(ctx, shader_source)?;
    let device = &ctx.device;
    let queue = &ctx.queue;
    let instance_bytes = encode_instances(instances);
    if instance_bytes.len() as u64 > device.limits().max_storage_buffer_binding_size
        || instance_bytes.len() as u64 > device.limits().max_buffer_size
    {
        return Err(fail("particle instance buffer exceeds GPU limits"));
    }
    let instance_buffer = if instance_bytes.is_empty() {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Empty particle instance buffer"),
            size: 80,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        })
    } else {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Ordered particle instances"),
            contents: &instance_bytes,
            usage: wgpu::BufferUsages::STORAGE,
        })
    };
    let (sprite_width, sprite_height, sprite_layers, sprite_bytes) =
        atlas.map_or((1u32, 1u32, 1u32, vec![0u8; 16]), |atlas| {
            let mut bytes = Vec::with_capacity(
                atlas.width as usize * atlas.height as usize * atlas.frames.len() * 16,
            );
            for frame in &atlas.frames {
                for pixel in frame {
                    for channel in pixel {
                        bytes.extend_from_slice(&channel.to_le_bytes());
                    }
                }
            }
            (atlas.width, atlas.height, atlas.frames.len() as u32, bytes)
        });
    let sprite_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Particle sprite frame array"),
        size: wgpu::Extent3d {
            width: sprite_width,
            height: sprite_height,
            depth_or_array_layers: sprite_layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &sprite_texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &sprite_bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(sprite_width * 16),
            rows_per_image: Some(sprite_height),
        },
        wgpu::Extent3d {
            width: sprite_width,
            height: sprite_height,
            depth_or_array_layers: sprite_layers,
        },
    );
    let sprite_view = sprite_texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let (mask_width, mask_height, mask_bytes) = if source_alpha_mask {
        let mut bytes = Vec::with_capacity(template.pixels.len() * 16);
        for pixel in &template.pixels {
            for channel in pixel {
                bytes.extend_from_slice(&channel.to_le_bytes());
            }
        }
        (template.width, template.height, bytes)
    } else {
        (1, 1, vec![0u8; 16])
    };
    let mask_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Particle source alpha mask"),
        size: wgpu::Extent3d {
            width: mask_width,
            height: mask_height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &mask_texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &mask_bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(mask_width * 16),
            rows_per_image: Some(mask_height),
        },
        wgpu::Extent3d {
            width: mask_width,
            height: mask_height,
            depth_or_array_layers: 1,
        },
    );
    let mask_view = mask_texture.create_view(&Default::default());
    let mut header = Vec::with_capacity(32);
    for v in [
        template.width,
        template.height,
        instances.len() as u32,
        sprite_width,
        sprite_height,
        sprite_layers,
        u32::from(atlas.is_some()),
        u32::from(source_alpha_mask),
    ] {
        header.extend_from_slice(&v.to_le_bytes());
    }
    let header_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle draw header"),
        contents: &header,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Particle draw resources"),
        layout: &render_pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: instance_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&sprite_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: header_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&mask_view),
            },
        ],
    });
    let output = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Particle output RGBA32F"),
        size: wgpu::Extent3d {
            width: template.width,
            height: template.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = output.create_view(&Default::default());
    let row = template
        .width
        .checked_mul(16)
        .and_then(|v| v.checked_add(255))
        .map(|v| v & !255)
        .ok_or_else(|| fail("readback row overflow"))?;
    let size = row as u64 * template.height as u64;
    if size > device.limits().max_buffer_size {
        return Err(fail("particle readback exceeds GPU buffer limit"));
    }
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Particle output readback"),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let quantized = if depth != 32 {
        Some(device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Particle precision boundary output"),
            size: wgpu::Extent3d {
                width: template.width,
                height: template.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        }))
    } else {
        None
    };
    let precision_resources = if let Some(quantized) = quantized.as_ref() {
        let pipeline = precision_pipeline(ctx)?;
        let uniform = [template.width, template.height, u32::from(depth), 0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Particle precision boundary parameters"),
            contents: &uniform,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let input_view = output.create_view(&Default::default());
        let output_view = quantized.create_view(&Default::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Particle precision boundary resources"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&input_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform_buffer.as_entire_binding(),
                },
            ],
        });
        Some((pipeline, uniform_buffer, bind_group))
    } else {
        None
    };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Particle instanced draw encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Ordered particle quads"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&render_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        if !instances.is_empty() {
            pass.draw(0..6, 0..instances.len() as u32);
        }
    }
    if let Some((pipeline, _uniform, bind_group)) = precision_resources.as_ref() {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Particle precision boundary"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.dispatch_workgroups(template.width.div_ceil(8), template.height.div_ceil(8), 1);
    }
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: quantized.as_ref().unwrap_or(&output),
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(template.height),
            },
        },
        wgpu::Extent3d {
            width: template.width,
            height: template.height,
            depth_or_array_layers: 1,
        },
    );
    let submission = queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(30)),
        })
        .map_err(fail)?;
    rx.recv_timeout(Duration::from_secs(2))
        .map_err(fail)?
        .map_err(fail)?;
    if cancelled() {
        readback.unmap();
        return Err(fail("particle draw cancelled after dispatch"));
    }
    let mapped = readback.slice(..).get_mapped_range().map_err(fail)?;
    let mut pixels = Vec::with_capacity(template.width as usize * template.height as usize);
    let mut has_nonfinite = false;
    for y in 0..template.height as usize {
        let line = &mapped[y * row as usize..y * row as usize + template.width as usize * 16];
        for px in line.chunks_exact(16) {
            let pixel = std::array::from_fn(|i| {
                f32::from_le_bytes(px[i * 4..i * 4 + 4].try_into().unwrap())
            });
            has_nonfinite |= pixel.iter().any(|v| !v.is_finite());
            pixels.push(pixel);
        }
    }
    drop(mapped);
    readback.unmap();
    if has_nonfinite {
        return Err(fail("particle GPU output is nonfinite"));
    }
    let image = Image {
        role: ImageRole::Color,
        width: template.width,
        height: template.height,
        time: template.time,
        pixels,
    };
    let report = ParticleGpuReport {
        effect_id: "com.aetherflow.builtin.particles".into(),
        effect_passes: 1,
        precision_passes: u32::from(depth != 32),
        particle_count: instances.len(),
        upload_bytes: (instance_bytes.len() + sprite_bytes.len() + mask_bytes.len() + header.len())
            as u64,
        readback_bytes: template.width as u64 * template.height as u64 * 16,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        adapter: format!("{:?}", ctx.adapter_info),
    };
    if let Ok(mut reports) = REPORTS.get_or_init(Default::default).lock() {
        if reports.len() < 256 {
            reports.push(report.clone());
        }
    }
    Ok((image, report))
}

#[cfg(test)]
mod pixel_center_clip_tests {
    use super::{
        cpu_sprite_pixel_center_clip, draw, draw_frame, encode_instances, sprite_frames_to_array,
        validate_instances, ParticleDrawInstance, ParticleSpriteAtlas,
    };

    fn instance(pixel_center_clip: Option<[u16; 4]>) -> ParticleDrawInstance {
        ParticleDrawInstance {
            center: [4.5, 5.5],
            half_size: [2.0, 1.0],
            rotation_radians: 0.0,
            opacity: 1.0,
            color_multiplier: [1.0; 3],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            sprite_layer: 0,
            uses_sprite: true,
            pixel_center_clip_legacy_uv: false,
            pixel_center_clip,
        }
    }

    #[test]
    fn clipped_and_unclipped_instances_keep_the_80_byte_abi() {
        let mut original_instance = instance(None);
        original_instance.sprite_layer = 3;
        let original = encode_instances(&[original_instance]);
        assert_eq!(original.len(), 80);
        assert_eq!(
            &original[64..80],
            &[3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );

        let mut clipped_instance = instance(Some([4, 9, 2, 7]));
        clipped_instance.sprite_layer = 3;
        clipped_instance.pixel_center_clip_legacy_uv = true;
        let clipped = encode_instances(&[clipped_instance]);
        assert_eq!(clipped.len(), 80);
        let word =
            |offset: usize| u32::from_le_bytes(clipped[offset..offset + 4].try_into().unwrap());
        assert_eq!(word(64), 3);
        assert_eq!(word(68), 7, "sprite, clip-bounds and legacy-UV bits");
        assert_eq!(word(72), (9 << 16) | 4);
        assert_eq!(word(76), (7 << 16) | 2);
    }

    fn scan_axis(limit: u32, center: f64, radius: f64, legacy: bool) -> [u16; 2] {
        let accepted: Vec<u32> = (0..limit)
            .filter(|pixel| {
                let uv = if legacy {
                    (*pixel as f64 + 0.5 - (center - radius)) / (2.0 * radius)
                } else {
                    let delta = *pixel as f64 + 0.5 - center;
                    (delta + radius) / (2.0 * radius)
                };
                (0.0..=1.0).contains(&uv)
            })
            .collect();
        match (accepted.first(), accepted.last()) {
            (Some(first), Some(last)) => [*first as u16, *last as u16],
            _ => [1, 0],
        }
    }

    #[test]
    fn cpu_clip_matches_independent_f64_scan_for_wide_tall_and_square_sprites() {
        let cases = [
            // Wide source in a wide target, including a center exactly on
            // half-pixels and the existing aspect-adjusted legacy radius.
            ([18.0, 18.0], [3.0, 1.5], [64, 32], true),
            // Tall source in a tall target, with subpixel placement.
            ([7.25, 20.75], [1.5, 4.0], [24, 64], true),
            // Square source with a transformed (size-scaled) radius branch.
            ([8.5, 9.25], [2.25, 2.25], [32, 32], false),
            // Reproduce the observed CPU-vs-f32 top-edge distinction without
            // depending on any fixture identifier or pixel-specific rule.
            ([18.0, 18.000000000000004], [1.5, 1.5], [32, 32], true),
            ([18.0, 17.999999999999996], [1.5, 1.5], [32, 32], true),
            // Entirely outside one axis has an explicit empty interval.
            ([-10.0, 4.0], [1.0, 1.0], [16, 16], false),
        ];
        for (center, radius, extent, legacy) in cases {
            let actual = cpu_sprite_pixel_center_clip(center, radius, 0.0, legacy, extent)
                .expect("bounded unrotated sprite inputs are admitted");
            assert_eq!(
                actual,
                [
                    scan_axis(extent[0], center[0], radius[0], legacy)[0],
                    scan_axis(extent[0], center[0], radius[0], legacy)[1],
                    scan_axis(extent[1], center[1], radius[1], legacy)[0],
                    scan_axis(extent[1], center[1], radius[1], legacy)[1],
                ],
                "center={center:?} radius={radius:?} extent={extent:?} legacy={legacy}"
            );
        }
        assert_eq!(
            cpu_sprite_pixel_center_clip(
                [18.0, 18.000000000000004],
                [1.5, 1.5],
                0.0,
                true,
                [32, 32]
            ),
            Some([16, 19, 17, 19])
        );
    }

    #[test]
    fn shared_validation_rejects_invalid_clips_and_accepts_empty_intervals() {
        let baseline = instance(None);
        assert!(validate_instances(&[baseline], 32, 32, Some(1)).is_ok());

        let mut invalid = baseline;
        invalid.pixel_center_clip = Some([0, 32, 0, 1]);
        assert!(validate_instances(&[invalid], 32, 32, Some(1)).is_err());

        invalid = baseline;
        invalid.pixel_center_clip = Some([0, 1, 0, 1]);
        invalid.uses_sprite = false;
        assert!(validate_instances(&[invalid], 32, 32, Some(1)).is_err());

        invalid = baseline;
        invalid.pixel_center_clip = Some([0, 1, 0, 1]);
        invalid.rotation_radians = 0.25;
        assert!(validate_instances(&[invalid], 32, 32, Some(1)).is_err());

        invalid = baseline;
        invalid.pixel_center_clip = Some([1, 0, 1, 0]);
        assert!(validate_instances(&[invalid], 32, 32, Some(1)).is_ok());
    }

    #[test]
    fn cpu_clip_declines_rotated_or_out_of_bound_extents() {
        assert_eq!(
            cpu_sprite_pixel_center_clip([8.0, 8.0], [2.0, 2.0], 0.25, false, [32, 32]),
            None
        );
        assert_eq!(
            cpu_sprite_pixel_center_clip([8.0, 8.0], [2.0, 2.0], 0.0, false, [8193, 32]),
            None
        );
    }

    fn reference_sample(pixels: &[[f32; 4]], width: u32, height: u32, uv: [f64; 2]) -> [f32; 4] {
        let x = (uv[0] * f64::from(width) - 0.5).clamp(0.0, f64::from(width - 1));
        let y = (uv[1] * f64::from(height) - 0.5).clamp(0.0, f64::from(height - 1));
        let x0 = x.floor() as usize;
        let y0 = y.floor() as usize;
        let x1 = (x0 + 1).min(width as usize - 1);
        let y1 = (y0 + 1).min(height as usize - 1);
        let tx = (x - x0 as f64) as f32;
        let ty = (y - y0 as f64) as f32;
        let p00 = pixels[y0 * width as usize + x0];
        let p10 = pixels[y0 * width as usize + x1];
        let p01 = pixels[y1 * width as usize + x0];
        let p11 = pixels[y1 * width as usize + x1];
        std::array::from_fn(|channel| {
            let top = p00[channel] * (1.0 - tx) + p10[channel] * tx;
            let bottom = p01[channel] * (1.0 - tx) + p11[channel] * tx;
            top * (1.0 - ty) + bottom * ty
        })
    }

    fn expected_pixel(
        x: u32,
        y: u32,
        pixels: &[[f32; 4]],
        sprite_extent: [u32; 2],
        center: [f64; 2],
        half_size: [f64; 2],
        legacy: bool,
    ) -> [f32; 4] {
        let uv = if legacy {
            [
                (f64::from(x) + 0.5 - (center[0] - half_size[0])) / (2.0 * half_size[0]),
                (f64::from(y) + 0.5 - (center[1] - half_size[1])) / (2.0 * half_size[1]),
            ]
        } else {
            let delta = [
                f64::from(x) + 0.5 - center[0],
                f64::from(y) + 0.5 - center[1],
            ];
            [
                (delta[0] + half_size[0]) / (2.0 * half_size[0]),
                (delta[1] + half_size[1]) / (2.0 * half_size[1]),
            ]
        };
        if !(0.0..=1.0).contains(&uv[0]) || !(0.0..=1.0).contains(&uv[1]) {
            [0.0; 4]
        } else {
            reference_sample(pixels, sprite_extent[0], sprite_extent[1], uv)
        }
    }

    fn assert_matches_reference(
        actual: &crate::render::Image,
        case: &([u32; 2], [u32; 2], [f64; 2], [f64; 2], bool),
        sprite_pixels: &[[f32; 4]],
    ) {
        let (extent, sprite_extent, center, half_size, legacy) = *case;
        assert_eq!((actual.width, actual.height), (extent[0], extent[1]));
        for y in 0..extent[1] {
            for x in 0..extent[0] {
                let expected = expected_pixel(
                    x,
                    y,
                    sprite_pixels,
                    sprite_extent,
                    center,
                    half_size,
                    legacy,
                );
                let observed = actual.pixels[(y * extent[0] + x) as usize];
                for channel in 0..4 {
                    assert!(
                        (observed[channel] - expected[channel]).abs() <= 3.0e-5,
                        "extent={extent:?} center={center:?} half_size={half_size:?} pixel=({x},{y}) channel={channel}: GPU={} CPU={}",
                        observed[channel],
                        expected[channel],
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; verifies exact pixel-center sprite clipping through host and resident APIs"]
    fn native_unrotated_sprite_pixel_center_clips_match_host_and_resident_draws() {
        use crate::{
            document::Time,
            gpu_frame::GpuFrame,
            render::{Image, ImageRole},
        };

        const SHADER: &str =
            include_str!("../examples/plugins/external-builtin-particles/particles.wgsl");
        let cases = [
            (
                [64, 32],
                [8, 4],
                [20.0, 18.000000000000004],
                [3.0, 1.5],
                true,
            ),
            ([32, 64], [4, 8], [8.25, 20.75], [1.5, 3.0], true),
            ([32, 32], [4, 4], [16.25, 15.75], [2.25, 2.25], false),
            ([32, 32], [4, 4], [18.0, 18.0], [1.5, 1.5], true),
            (
                [32, 32],
                [4, 4],
                [18.0, 17.999999999999996],
                [1.5, 1.5],
                true,
            ),
        ];
        let context = crate::gpu_context::shared().expect("native GPU context");
        let time = Time::new(0, 1).expect("valid fixed time");

        for (extent, sprite_extent, center, half_size, legacy) in cases {
            let pixels: Vec<[f32; 4]> = (0..sprite_extent[1])
                .flat_map(|y| {
                    (0..sprite_extent[0]).map(move |x| {
                        let alpha = 0.35
                            + 0.65 * (x + y) as f32
                                / (sprite_extent[0] + sprite_extent[1] - 2).max(1) as f32;
                        [
                            alpha * (0.15 + 0.8 * x as f32 / sprite_extent[0].max(1) as f32),
                            alpha * (0.1 + 0.7 * y as f32 / sprite_extent[1].max(1) as f32),
                            alpha * 0.6,
                            alpha,
                        ]
                    })
                })
                .collect();
            let host_atlas = ParticleSpriteAtlas {
                width: sprite_extent[0],
                height: sprite_extent[1],
                frames: vec![pixels.clone()],
            };
            let clip = cpu_sprite_pixel_center_clip(center, half_size, 0.0, legacy, extent)
                .expect("bounded unrotated sprite fixture");
            let instance = ParticleDrawInstance {
                center: [center[0] as f32, center[1] as f32],
                half_size: [half_size[0] as f32, half_size[1] as f32],
                rotation_radians: 0.0,
                opacity: 1.0,
                color_multiplier: [1.0; 3],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                sprite_layer: 0,
                uses_sprite: true,
                pixel_center_clip_legacy_uv: legacy,
                pixel_center_clip: Some(clip),
            };
            let blank = Image {
                role: ImageRole::Color,
                width: extent[0],
                height: extent[1],
                time,
                pixels: vec![[0.0; 4]; (extent[0] * extent[1]) as usize],
            };
            let (host_output, host_report) = draw(
                &context,
                SHADER,
                &blank,
                &[instance],
                Some(&host_atlas),
                false,
                32,
                &|| false,
            )
            .expect("host-image GPU particle draw");
            assert_eq!(
                host_report.readback_bytes,
                extent[0] as u64 * extent[1] as u64 * 16
            );
            assert_matches_reference(
                &host_output,
                &(extent, sprite_extent, center, half_size, legacy),
                &pixels,
            );

            let source = GpuFrame::upload_image(&blank, 32, false).expect("resident blank frame");
            let sprite_image = Image {
                role: ImageRole::Color,
                width: sprite_extent[0],
                height: sprite_extent[1],
                time,
                pixels: pixels.clone(),
            };
            let sprite_frame =
                GpuFrame::upload_image(&sprite_image, 32, false).expect("resident sprite frame");
            let resident_atlas = sprite_frames_to_array(&[sprite_frame], sprite_extent)
                .expect("resident sprite texture array");
            let (resident_output, _) = draw_frame(
                &source,
                SHADER,
                &[instance],
                Some(&resident_atlas),
                false,
                32,
                &|| false,
            )
            .expect("resident GPU particle draw");
            let resident_output = resident_output
                .readback_image()
                .expect("bounded test readback");
            assert_matches_reference(
                &resident_output,
                &(extent, sprite_extent, center, half_size, legacy),
                &pixels,
            );
        }

        let control_extent = [32, 32];
        let control_sprite_extent = [4, 4];
        let control_pixels: Vec<[f32; 4]> = (0..16)
            .map(|index| {
                let alpha = 0.25 + index as f32 / 20.0;
                [alpha * 0.8, alpha * 0.4, alpha * 0.2, alpha]
            })
            .collect();
        let control_image = Image {
            role: ImageRole::Color,
            width: control_extent[0],
            height: control_extent[1],
            time,
            pixels: vec![[0.0; 4]; (control_extent[0] * control_extent[1]) as usize],
        };
        let control_atlas = ParticleSpriteAtlas {
            width: control_sprite_extent[0],
            height: control_sprite_extent[1],
            frames: vec![control_pixels.clone()],
        };
        let mut empty = instance(Some([1, 0, 1, 0]));
        empty.center = [80.0, 80.0];
        let (empty_host, _) = draw(
            &context,
            SHADER,
            &control_image,
            &[empty],
            Some(&control_atlas),
            false,
            32,
            &|| false,
        )
        .expect("empty clip remains a valid no-op draw");
        assert!(empty_host.pixels.iter().all(|pixel| *pixel == [0.0; 4]));

        let control_source =
            GpuFrame::upload_image(&control_image, 32, false).expect("resident control frame");
        let control_sprite = Image {
            role: ImageRole::Color,
            width: control_sprite_extent[0],
            height: control_sprite_extent[1],
            time,
            pixels: control_pixels.clone(),
        };
        let control_sprite =
            GpuFrame::upload_image(&control_sprite, 32, false).expect("resident control sprite");
        let control_resident_atlas =
            sprite_frames_to_array(&[control_sprite], control_sprite_extent).unwrap();
        let (empty_resident, _) = draw_frame(
            &control_source,
            SHADER,
            &[empty],
            Some(&control_resident_atlas),
            false,
            32,
            &|| false,
        )
        .expect("empty resident clip remains a valid no-op draw");
        let empty_resident = empty_resident
            .readback_image()
            .expect("empty bounded readback");
        assert!(empty_resident.pixels.iter().all(|pixel| *pixel == [0.0; 4]));

        let mut invalid = instance(Some([0, control_extent[0] as u16, 0, 1]));
        assert!(
            draw(
                &context,
                SHADER,
                &control_image,
                &[invalid],
                Some(&control_atlas),
                false,
                32,
                &|| false,
            )
            .is_err(),
            "host-image API rejects clip bounds outside the target"
        );
        assert!(
            draw_frame(
                &control_source,
                SHADER,
                &[invalid],
                Some(&control_resident_atlas),
                false,
                32,
                &|| false,
            )
            .is_err(),
            "resident API rejects the same invalid clip before dispatch"
        );

        // Rotated sprites keep the historical unclipped path. Both APIs still
        // render them, and bit 1 remains clear in the instance flags.
        invalid = instance(None);
        invalid.center = [16.0, 16.0];
        invalid.rotation_radians = 0.25;
        assert_eq!(
            cpu_sprite_pixel_center_clip([16.0, 16.0], [2.0, 1.0], 0.25, false, control_extent),
            None
        );
        assert_eq!(
            u32::from_le_bytes(encode_instances(&[invalid])[68..72].try_into().unwrap()),
            1
        );
        let (rotated_host, _) = draw(
            &context,
            SHADER,
            &control_image,
            &[invalid],
            Some(&control_atlas),
            false,
            32,
            &|| false,
        )
        .expect("rotated host sprite uses historical path");
        let (rotated_resident, _) = draw_frame(
            &control_source,
            SHADER,
            &[invalid],
            Some(&control_resident_atlas),
            false,
            32,
            &|| false,
        )
        .expect("rotated resident sprite uses historical path");
        let rotated_resident = rotated_resident
            .readback_image()
            .expect("rotated bounded readback");
        assert!(rotated_host.pixels.iter().any(|pixel| pixel[3] > 0.0));
        assert_eq!(rotated_host.pixels, rotated_resident.pixels);
    }
}
