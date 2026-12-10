//! Device-resident vector coverage. CPU work is limited to bounded geometry
//! flattening and tile binning; pixel coverage is evaluated by WGSL.

use crate::{
    document::{PathGeometryV1, PathStyleV1, Shape},
    error,
    gpu_context::GpuContext,
    gpu_frame::{create_frame_texture, GpuFrame},
    render::ImageRole,
    vector_coverage::{self, PreparedContour, PreparedFill, PreparedStroke},
    Result,
};
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use wgpu::util::DeviceExt;

const VECTOR_STROKE_WGSL: &str = include_str!("shaders/vector_stroke.wgsl");
const VECTOR_MASK_WGSL: &str = include_str!("shaders/vector_mask.wgsl");
const VECTOR_PAINT_WGSL: &str = include_str!("shaders/vector_paint.wgsl");

/// Timing and allocation data for a shape-coverage call. Dispatch time is CPU
/// wall time for encoding/submitting tile work; it is not a GPU timestamp.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VectorCoverageReport {
    pub geometry_prepare_ms: f64,
    pub geometry_upload_ms: f64,
    pub dispatch_submit_ms: f64,
    pub completion_wait_ms: f64,
    pub tile_count: usize,
    pub geometry_upload_count: usize,
    pub geometry_upload_bytes: u64,
    pub scratch_texture_allocations: usize,
    pub scratch_bytes: u64,
    pub output_bytes: u64,
    pub peak_resident_texture_bytes: u64,
}

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error("GPU_VECTOR_ERROR", "gpu-vector", &message.to_string())
}

static STROKE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static MASK_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static PAINT_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();

fn stroke_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = STROKE_PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("stroke pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared GPU pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("GPU vector stroke ABI"),
        entries: &[
            storage_entry(0),
            storage_entry(1),
            storage_entry(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba32Float,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(112),
                },
                count: None,
            },
            texture_entry(5),
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("GPU vector stroke pipeline layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("GPU vector stroke"),
        source: wgpu::ShaderSource::Wgsl(VECTOR_STROKE_WGSL.into()),
    });
    let built = Arc::new(
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU vector stroke"),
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

fn mask_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = MASK_PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("mask pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared GPU pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("GPU mask composition ABI"),
        entries: &[
            texture_entry(0),
            texture_entry(1),
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba32Float,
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
                    min_binding_size: std::num::NonZeroU64::new(32),
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("GPU mask composition pipeline layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("GPU mask composition"),
        source: wgpu::ShaderSource::Wgsl(VECTOR_MASK_WGSL.into()),
    });
    let built = Arc::new(
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU mask composition"),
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

fn paint_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = PAINT_PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("paint pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared GPU pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("GPU vector paint ABI"),
        entries: &[
            texture_entry(0),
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
                    min_binding_size: std::num::NonZeroU64::new(32),
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("GPU vector paint pipeline layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("GPU vector paint"),
        source: wgpu::ShaderSource::Wgsl(VECTOR_PAINT_WGSL.into()),
    });
    let built = Arc::new(
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU vector paint"),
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

fn storage_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

const MASK_SUPERSAMPLE: u32 = 4;
const MAX_IN_FLIGHT_VECTOR_TILE_BYTES: u64 = 96 * 1024 * 1024;
const MAX_IN_FLIGHT_VECTOR_TILES: usize = 8;

fn tile_submission_batch_size(
    tile: vector_coverage::CoverageTile,
    scratch_textures: u64,
    geometry_buffer_bytes: u64,
) -> usize {
    let per_tile = tile_submission_bytes(tile, scratch_textures, geometry_buffer_bytes).max(1);
    (MAX_IN_FLIGHT_VECTOR_TILE_BYTES / per_tile).clamp(1, MAX_IN_FLIGHT_VECTOR_TILES as u64)
        as usize
}

fn tile_submission_bytes(
    tile: vector_coverage::CoverageTile,
    scratch_textures: u64,
    geometry_buffer_bytes: u64,
) -> u64 {
    let [width, height] = tile.high_size();
    u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(16)
        .saturating_mul(scratch_textures)
        .saturating_add(geometry_buffer_bytes)
}

fn prepared_fill_buffer_bytes(prepared: &PreparedFill) -> u64 {
    (prepared.segments.len() as u64)
        .saturating_mul(32)
        .saturating_add((prepared.ranges.len() as u64).saturating_mul(8))
        .saturating_add((prepared.indices.len().max(1) as u64).saturating_mul(4))
}

fn prepared_stroke_buffer_bytes(prepared: &PreparedStroke) -> u64 {
    (prepared.segments.len() as u64)
        .saturating_mul(32)
        .saturating_add((prepared.ranges.len() as u64).saturating_mul(8))
        .saturating_add((prepared.indices.len().max(1) as u64).saturating_mul(4))
}

fn scaled_transform(mut transform: [f64; 6], scale: f64) -> [f64; 6] {
    for value in &mut transform {
        *value *= scale;
    }
    transform
}

fn inverse_affine(transform: [f64; 6]) -> Option<[f64; 6]> {
    let determinant = transform[0] * transform[3] - transform[1] * transform[2];
    if !determinant.is_finite() || determinant.abs() <= 1e-12 {
        return None;
    }
    Some([
        transform[3] / determinant,
        -transform[1] / determinant,
        -transform[2] / determinant,
        transform[0] / determinant,
        (transform[2] * transform[5] - transform[3] * transform[4]) / determinant,
        (transform[1] * transform[4] - transform[0] * transform[5]) / determinant,
    ])
}

#[cfg(test)]
fn high_resolution_template(template: &GpuFrame) -> Result<GpuFrame> {
    let width = template
        .width()
        .checked_mul(MASK_SUPERSAMPLE)
        .ok_or_else(|| fail("supersampled vector width overflow"))?;
    let height = template
        .height()
        .checked_mul(MASK_SUPERSAMPLE)
        .ok_or_else(|| fail("supersampled vector height overflow"))?;
    let context = template.context();
    let texture = Arc::new(create_frame_texture(
        &context,
        width,
        height,
        "4x GPU vector coverage",
    ));
    GpuFrame::from_texture(
        context,
        texture,
        width,
        height,
        template.time(),
        ImageRole::Color,
        template.depth(),
        template.hdr(),
    )
}

fn high_resolution_tile(
    template: &GpuFrame,
    tile: vector_coverage::CoverageTile,
) -> Result<GpuFrame> {
    let [width, height] = tile.high_size();
    let context = template.context();
    let texture = Arc::new(create_frame_texture(
        &context,
        width,
        height,
        "bounded 4x GPU vector tile",
    ));
    GpuFrame::from_texture(
        context,
        texture,
        width,
        height,
        template.time(),
        ImageRole::Color,
        template.depth(),
        template.hdr(),
    )
}

fn downsample_coverage_tile(
    input: &GpuFrame,
    output: &GpuFrame,
    tile: vector_coverage::CoverageTile,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    if input.width() < tile.width * MASK_SUPERSAMPLE
        || input.height() < tile.height * MASK_SUPERSAMPLE
        || tile.x + tile.width > output.width()
        || tile.y + tile.height > output.height()
        || !Arc::ptr_eq(&input.context(), &output.context())
    {
        return Err(fail("coverage tile dimensions are inconsistent"));
    }
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
    }
    let context = input.context();
    let pipeline = mask_pipeline(&context)?;
    let device = &context.device;
    let params: [u32; 4] = [tile.width, tile.height, 6, 0];
    let values = [0.0f32, 0.0, tile.x as f32, tile.y as f32];
    let mut params_bytes = Vec::with_capacity(32);
    params_bytes.extend(params.into_iter().flat_map(u32::to_le_bytes));
    params_bytes.extend(values.into_iter().flat_map(f32::to_le_bytes));
    let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("GPU vector tile downsample parameters"),
        contents: &params_bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let input_view = input.texture().create_view(&Default::default());
    let output_view = output.texture().create_view(&Default::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("GPU vector tile downsample"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&input_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&input_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&output_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("GPU vector tile downsample"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU vector tile downsample"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(tile.width.div_ceil(8), tile.height.div_ceil(8), 1);
    }
    context.queue.submit([encoder.finish()]);
    Ok(())
}

fn render_fill_tiled(
    template: &GpuFrame,
    prepared: &PreparedFill,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    render_fill_tiled_profiled(template, prepared, cancelled).map(|(frame, _)| frame)
}

fn render_fill_tiled_profiled(
    template: &GpuFrame,
    prepared: &PreparedFill,
    cancelled: &dyn Fn() -> bool,
) -> Result<(GpuFrame, VectorCoverageReport)> {
    let context = template.context();
    let upload_start = Instant::now();
    let buffers = crate::gpu_vector_rows::upload_fill(&context, prepared)?;
    let geometry_upload_ms = upload_start.elapsed().as_secs_f64() * 1000.0;
    let output_texture = Arc::new(create_frame_texture(
        &context,
        template.width(),
        template.height(),
        "tiled GPU vector coverage",
    ));
    let output = GpuFrame::from_texture(
        context.clone(),
        output_texture,
        template.width(),
        template.height(),
        template.time(),
        ImageRole::Color,
        template.depth(),
        template.hdr(),
    )?;
    let tiles = vector_coverage::coverage_tiles(template.width(), template.height())
        .ok_or_else(|| fail("vector output dimensions exceed tile limits"))?;
    let scratch_width = template
        .width()
        .min(vector_coverage::VECTOR_COVERAGE_TILE_PIXELS)
        * MASK_SUPERSAMPLE;
    let scratch_height = template
        .height()
        .min(vector_coverage::VECTOR_COVERAGE_TILE_PIXELS)
        * MASK_SUPERSAMPLE;
    let scratch_template = coverage_scratch(template, scratch_width, scratch_height)?;
    let scratch_bytes = u64::from(scratch_width)
        .checked_mul(u64::from(scratch_height))
        .and_then(|pixels| pixels.checked_mul(16))
        .ok_or_else(|| fail("vector scratch byte count overflow"))?;
    let mut dispatch_submit = Duration::ZERO;
    let mut completion_wait = Duration::ZERO;
    let tile_count = tiles.len();
    for (index, tile) in tiles.into_iter().enumerate() {
        if cancelled() {
            return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
        }
        let dispatch_start = Instant::now();
        crate::gpu_vector_rows::render_region_into(
            &scratch_template,
            prepared,
            &buffers,
            tile.high_size(),
            tile.high_origin(),
            scratch_template.texture(),
            cancelled,
        )?;
        downsample_coverage_tile(&scratch_template, &output, tile, cancelled)?;
        dispatch_submit += dispatch_start.elapsed();
        if (index + 1).is_multiple_of(MAX_IN_FLIGHT_VECTOR_TILES) || index + 1 == tile_count {
            let wait_start = Instant::now();
            output.wait_for_gpu_completion()?;
            completion_wait += wait_start.elapsed();
        }
    }
    let output_bytes = u64::from(template.width())
        .checked_mul(u64::from(template.height()))
        .and_then(|pixels| pixels.checked_mul(16))
        .ok_or_else(|| fail("vector output byte count overflow"))?;
    Ok((
        output,
        VectorCoverageReport {
            geometry_upload_ms,
            dispatch_submit_ms: dispatch_submit.as_secs_f64() * 1000.0,
            completion_wait_ms: completion_wait.as_secs_f64() * 1000.0,
            tile_count,
            geometry_upload_count: 1,
            geometry_upload_bytes: prepared_fill_buffer_bytes(prepared),
            scratch_texture_allocations: 1,
            scratch_bytes,
            output_bytes,
            peak_resident_texture_bytes: scratch_bytes.saturating_add(output_bytes),
            ..VectorCoverageReport::default()
        },
    ))
}

fn coverage_output(template: &GpuFrame, label: &str) -> Result<GpuFrame> {
    let context = template.context();
    let texture = Arc::new(create_frame_texture(
        &context,
        template.width(),
        template.height(),
        label,
    ));
    GpuFrame::from_texture(
        context,
        texture,
        template.width(),
        template.height(),
        template.time(),
        ImageRole::Color,
        template.depth(),
        template.hdr(),
    )
}

#[cfg(test)]
fn shape_coverage_4x(
    template: &GpuFrame,
    shape: &Shape,
    transform: [f64; 6],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let hi_template = high_resolution_template(template)?;
    let transform = scaled_transform(transform, MASK_SUPERSAMPLE as f64);
    let tiny_path = vector_coverage::path(shape)
        .ok_or_else(|| fail("shape cannot be flattened within supported bounds"))?;
    let prepared = vector_coverage::prepare_tiny_path_fill_centered(
        &tiny_path,
        transform,
        hi_template.width(),
        hi_template.height(),
        false,
    )
    .ok_or_else(|| fail("shape cannot be flattened within supported bounds"))?;
    render_fill(&hi_template, prepared, cancelled)
}

#[cfg(test)]
fn render_fill(
    template: &GpuFrame,
    prepared: PreparedFill,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    render_fill_region(template, &prepared, [0, 0], cancelled)
}

fn coverage_scratch(template: &GpuFrame, width: u32, height: u32) -> Result<GpuFrame> {
    let context = template.context();
    let texture = Arc::new(create_frame_texture(
        &context,
        width,
        height,
        "reused GPU vector edge scratch",
    ));
    GpuFrame::from_texture(
        context,
        texture,
        width,
        height,
        template.time(),
        ImageRole::Color,
        template.depth(),
        template.hdr(),
    )
}

fn render_fill_region(
    template: &GpuFrame,
    prepared: &PreparedFill,
    global_origin: [u32; 2],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if !template.role().is_color() {
        return Err(fail("coverage frame must use a color image role"));
    }
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
    }
    let context = template.context();
    let buffers = crate::gpu_vector_rows::upload_fill(&context, prepared)?;
    let output = Arc::new(create_frame_texture(
        &context,
        template.width(),
        template.height(),
        "GPU vector coverage",
    ));
    crate::gpu_vector_rows::render_region_into(
        template,
        prepared,
        &buffers,
        [template.width(), template.height()],
        global_origin,
        &output,
        cancelled,
    )?;
    GpuFrame::from_texture(
        context,
        output,
        template.width(),
        template.height(),
        template.time(),
        ImageRole::Color,
        template.depth(),
        template.hdr(),
    )
}

struct StrokeRenderRequest<'a> {
    template: &'a GpuFrame,
    prepared: PreparedStroke,
    style: &'a PathStyleV1,
    radius: f32,
    inverse: [f64; 6],
    antialias: f32,
    global_origin: [u32; 2],
    cancelled: &'a dyn Fn() -> bool,
}

fn render_stroke(request: StrokeRenderRequest<'_>) -> Result<GpuFrame> {
    let StrokeRenderRequest {
        template,
        prepared,
        style,
        radius,
        inverse,
        antialias,
        global_origin,
        cancelled,
    } = request;
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
    }
    let context = template.context();
    let pipeline = stroke_pipeline(&context)?;
    let device = &context.device;
    let mut segment_bytes = Vec::with_capacity(prepared.segments.len() * 32);
    for segment in &prepared.segments {
        for value in segment {
            segment_bytes.extend_from_slice(&value.to_le_bytes());
        }
        segment_bytes.extend_from_slice(&0f32.to_le_bytes());
        segment_bytes.extend_from_slice(&0f32.to_le_bytes());
    }
    let mut range_bytes = Vec::with_capacity(prepared.ranges.len() * 8);
    for range in &prepared.ranges {
        for value in range {
            range_bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    let indices: Vec<u32> = if prepared.indices.is_empty() {
        vec![0]
    } else {
        prepared.indices
    };
    let index_bytes: Vec<u8> = indices.into_iter().flat_map(u32::to_le_bytes).collect();
    let segment_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("GPU vector stroke segments"),
        contents: &segment_bytes,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let range_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("GPU vector stroke tile ranges"),
        contents: &range_bytes,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("GPU vector stroke tile indices"),
        contents: &index_bytes,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let cap = match style.stroke.cap.as_str() {
        "round" => 1.0,
        "square" => 2.0,
        _ => 0.0,
    };
    let join = match style.stroke.join.as_str() {
        "round" => 1.0,
        "bevel" => 2.0,
        _ => 0.0,
    };
    let mut params_bytes = Vec::with_capacity(112);
    for value in [
        template.width(),
        template.height(),
        prepared.tile_columns,
        16,
    ] {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in [radius, cap, join, style.stroke.miter_limit as f32] {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    let mut taper_start = prepared.total_length * style.taper_start_length as f32 / 100.0;
    let mut taper_end = prepared.total_length * style.taper_end_length as f32 / 100.0;
    if taper_start + taper_end > prepared.total_length {
        let scale = prepared.total_length / (taper_start + taper_end);
        taper_start *= scale;
        taper_end *= scale;
    }
    for value in [
        taper_start,
        taper_end,
        style.start_tip_width as f32 / 100.0,
        style.end_tip_width as f32 / 100.0,
    ] {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in [
        prepared.total_length,
        prepared.segments.len() as f32,
        if prepared.closed { 1.0 } else { 0.0 },
        0.0,
    ] {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in [
        inverse[0] as f32,
        inverse[2] as f32,
        inverse[1] as f32,
        inverse[3] as f32,
    ] {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in [inverse[4] as f32, inverse[5] as f32, antialias, 0.0] {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in [global_origin[0], global_origin[1], 0, 0] {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("GPU vector stroke parameters"),
        contents: &params_bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let output = Arc::new(create_frame_texture(
        &context,
        template.width(),
        template.height(),
        "GPU vector stroke coverage",
    ));
    let output_view = output.create_view(&Default::default());
    let input_view = template.texture().create_view(&Default::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("GPU vector stroke"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: segment_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: range_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: index_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&output_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: params_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&input_view),
            },
        ],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("GPU vector stroke"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU vector stroke"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(
            template.width().div_ceil(8),
            template.height().div_ceil(8),
            1,
        );
    }
    context.queue.submit([encoder.finish()]);
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
    }
    GpuFrame::from_texture(
        context,
        output,
        template.width(),
        template.height(),
        template.time(),
        ImageRole::Color,
        template.depth(),
        template.hdr(),
    )
}

fn mask_step(
    input: &GpuFrame,
    mask: &GpuFrame,
    operation: u32,
    mode: u32,
    values: [f32; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    mask_step_sized(MaskStepRequest {
        input,
        mask,
        output_size: [input.width(), input.height()],
        operation,
        mode,
        values,
        cancelled,
    })
}

fn empty_coverage(template: &GpuFrame, cancelled: &dyn Fn() -> bool) -> Result<GpuFrame> {
    mask_step(template, template, 7, 0, [0.0; 4], cancelled)
}

struct MaskStepRequest<'a> {
    input: &'a GpuFrame,
    mask: &'a GpuFrame,
    output_size: [u32; 2],
    operation: u32,
    mode: u32,
    values: [f32; 4],
    cancelled: &'a dyn Fn() -> bool,
}

fn mask_step_sized(request: MaskStepRequest<'_>) -> Result<GpuFrame> {
    let MaskStepRequest {
        input,
        mask,
        output_size: [output_width, output_height],
        operation,
        mode,
        values,
        cancelled,
    } = request;
    if input.width() != mask.width()
        || input.height() != mask.height()
        || !Arc::ptr_eq(&input.context(), &mask.context())
        || output_width == 0
        || output_height == 0
        || (operation != 6 && (input.width() != output_width || input.height() != output_height))
        || (operation == 6
            && (input.width() != output_width * MASK_SUPERSAMPLE
                || input.height() != output_height * MASK_SUPERSAMPLE))
    {
        return Err(fail("mask and input dimensions differ"));
    }
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
    }
    let context = input.context();
    let pipeline = mask_pipeline(&context)?;
    let device = &context.device;
    let mut params_bytes = Vec::with_capacity(32);
    for value in [output_width, output_height, operation, mode] {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in values {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("GPU mask parameters"),
        contents: &params_bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let output = Arc::new(create_frame_texture(
        &context,
        output_width,
        output_height,
        "GPU mask pass",
    ));
    let input_view = input.texture().create_view(&Default::default());
    let mask_view = mask.texture().create_view(&Default::default());
    let output_view = output.create_view(&Default::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("GPU mask pass"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&input_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&mask_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&output_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("GPU mask pass"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU mask pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(output_width.div_ceil(8), output_height.div_ceil(8), 1);
    }
    context.queue.submit([encoder.finish()]);
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
    }
    GpuFrame::from_texture(
        context,
        output,
        output_width,
        output_height,
        input.time(),
        ImageRole::Color,
        input.depth(),
        input.hdr(),
    )
}

/// Apply straight linear paint to an alpha-coverage frame, producing a
/// premultiplied color contribution ready for `GpuCanvas::blend_frame`.
pub fn paint_coverage(
    template: &GpuFrame,
    coverage: &GpuFrame,
    color: [f32; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if template.width() != coverage.width()
        || template.height() != coverage.height()
        || !Arc::ptr_eq(&template.context(), &coverage.context())
        || color.iter().any(|value| !value.is_finite())
        || !(0.0..=1.0).contains(&color[3])
    {
        return Err(fail("paint coverage inputs are invalid"));
    }
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
    }
    let context = template.context();
    let pipeline = paint_pipeline(&context)?;
    let device = &context.device;
    let mut params_bytes = Vec::with_capacity(32);
    for value in [template.width(), template.height(), 0, 0] {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in color {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("GPU vector paint parameters"),
        contents: &params_bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let output = Arc::new(create_frame_texture(
        &context,
        template.width(),
        template.height(),
        "GPU vector paint contribution",
    ));
    let coverage_view = coverage.texture().create_view(&Default::default());
    let output_view = output.create_view(&Default::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("GPU vector paint"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&coverage_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&output_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: params.as_entire_binding(),
            },
        ],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("GPU vector paint"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU vector paint"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(
            template.width().div_ceil(8),
            template.height().div_ceil(8),
            1,
        );
    }
    context.queue.submit([encoder.finish()]);
    GpuFrame::from_texture(
        context,
        output,
        template.width(),
        template.height(),
        template.time(),
        ImageRole::Color,
        template.depth(),
        template.hdr(),
    )
}

/// Rasterize a legacy shape into a resident RGBA32F coverage frame. The alpha
/// channel contains coverage; RGB remains zero. The transform maps local shape
/// coordinates to composition-pixel coordinates.
pub fn shape_coverage(
    template: &GpuFrame,
    shape: &Shape,
    transform: [f64; 6],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    shape_coverage_profiled(template, shape, transform, cancelled).map(|(frame, _)| frame)
}

/// Rasterize a shape and return bounded pipeline timings for diagnostics and
/// benchmarks. The returned frame remains resident; this does not read it back.
pub fn shape_coverage_profiled(
    template: &GpuFrame,
    shape: &Shape,
    transform: [f64; 6],
    cancelled: &dyn Fn() -> bool,
) -> Result<(GpuFrame, VectorCoverageReport)> {
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
    }
    let prepare_start = Instant::now();
    let width = template
        .width()
        .checked_mul(MASK_SUPERSAMPLE)
        .ok_or_else(|| fail("supersampled vector width overflow"))?;
    let height = template
        .height()
        .checked_mul(MASK_SUPERSAMPLE)
        .ok_or_else(|| fail("supersampled vector height overflow"))?;
    let tiny_path = vector_coverage::path(shape)
        .ok_or_else(|| fail("shape cannot be flattened within supported bounds"))?;
    let prepared = vector_coverage::prepare_tiny_path_fill_centered(
        &tiny_path,
        scaled_transform(transform, MASK_SUPERSAMPLE as f64),
        width,
        height,
        false,
    )
    .ok_or_else(|| fail("shape cannot be flattened within supported bounds"))?;
    let geometry_prepare_ms = prepare_start.elapsed().as_secs_f64() * 1000.0;
    let (frame, mut report) = render_fill_tiled_profiled(template, &prepared, cancelled)?;
    report.geometry_prepare_ms = geometry_prepare_ms;
    Ok((frame, report))
}

/// Rasterize the closed fill of version-1 cubic path geometry. Stroke styling
/// is deliberately handled by a separate GPU operation so fill and stroke
/// remain independently compositable.
pub fn path_fill_coverage(
    template: &GpuFrame,
    geometry: &PathGeometryV1,
    transform: [f64; 6],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
    }
    let path = geometry
        .as_path()
        .map_err(|failure| fail(failure.to_string()))?;
    if !path.closed {
        return Err(fail("open paths do not have fill coverage"));
    }
    let transform = scaled_transform(transform, MASK_SUPERSAMPLE as f64);
    let width = template
        .width()
        .checked_mul(MASK_SUPERSAMPLE)
        .ok_or_else(|| fail("supersampled vector width overflow"))?;
    let height = template
        .height()
        .checked_mul(MASK_SUPERSAMPLE)
        .ok_or_else(|| fail("supersampled vector height overflow"))?;
    let tiny_path = vector_coverage::path_from_cubics(&path.cubics, path.closed)
        .ok_or_else(|| fail("path cannot be represented as a TinySkia path"))?;
    let prepared = vector_coverage::prepare_tiny_path_fill_centered(
        &tiny_path, transform, width, height, false,
    )
    .ok_or_else(|| fail("path cannot be flattened within supported bounds"))?;
    render_fill_tiled(template, &prepared, cancelled)
}

/// Diagnostic-only resident fill raster at 4x dimensions, before the normal
/// final byte-compatible downsample. Used to localize native coverage oracles.
#[doc(hidden)]
pub fn diagnostic_path_fill_highres(
    template: &GpuFrame,
    geometry: &PathGeometryV1,
    transform: [f64; 6],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
    }
    let path = geometry
        .as_path()
        .map_err(|failure| fail(failure.to_string()))?;
    if !path.closed {
        return Err(fail("open paths do not have fill coverage"));
    }
    let width = template
        .width()
        .checked_mul(MASK_SUPERSAMPLE)
        .ok_or_else(|| fail("supersampled vector width overflow"))?;
    let height = template
        .height()
        .checked_mul(MASK_SUPERSAMPLE)
        .ok_or_else(|| fail("supersampled vector height overflow"))?;
    let tiny_path = vector_coverage::path_from_cubics(&path.cubics, path.closed)
        .ok_or_else(|| fail("path cannot be represented as a TinySkia path"))?;
    let prepared = vector_coverage::prepare_tiny_path_fill_centered(
        &tiny_path,
        scaled_transform(transform, MASK_SUPERSAMPLE as f64),
        width,
        height,
        false,
    )
    .ok_or_else(|| fail("path cannot be flattened within supported bounds"))?;
    if std::env::var_os("AFS_VECTOR_TRACE_PREPARED_EDGES").is_some() {
        let high_y = 14u32 * MASK_SUPERSAMPLE;
        let group_y = high_y / 8 * 8;
        let tile_y = group_y / 16;
        let tile = (tile_y * prepared.tile_columns) as usize;
        let range = prepared.ranges.get(tile).copied().unwrap_or([0, 0]);
        let first_scan = (group_y as i32 - prepared.bin_origin[1]) * 4;
        eprintln!(
            "GPU_PREP origin={:?} tile={tile} range={range:?} first_scan={first_scan}",
            prepared.bin_origin
        );
        for offset in 0..range[1] as usize {
            let edge_index = prepared.indices[range[0] as usize + offset] as usize;
            let edge = prepared.segments[edge_index];
            let mut crossings = Vec::new();
            for row in first_scan..first_scan + 16 {
                if row >= edge[2] && row <= edge[3] {
                    let x_fixed = edge[0] + (row - edge[2]) * edge[1];
                    let whole = x_fixed >> 16;
                    let fraction = x_fixed & 65_535;
                    let crossing = whole + i32::from(fraction >= 32_768);
                    crossings.push((row - first_scan, crossing + prepared.bin_origin[0] * 4));
                }
            }
            if !crossings.is_empty() {
                eprintln!("GPU_PREP edge={edge_index} state={edge:?} crossings={crossings:?}");
            }
        }
    }
    let high_template = coverage_scratch(template, width, height)?;
    render_fill_region(&high_template, &prepared, [0, 0], cancelled)
}

/// Rasterize a version-1 path stroke with ordered cap, join, miter, trim and
/// taper geometry into an alpha-coverage frame. Samples are inverse-mapped to
/// local path space so nonuniform scale and shear preserve the authored stroke
/// width and taper geometry.
pub fn path_stroke_coverage(
    template: &GpuFrame,
    geometry: &PathGeometryV1,
    style: &PathStyleV1,
    transform: [f64; 6],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
    }
    if !style.stroke.enabled
        || !style.stroke.width.is_finite()
        || style.stroke.width <= 0.0
        || !style.stroke.miter_limit.is_finite()
        || style.stroke.miter_limit < 1.0
        || !style.trim_start.is_finite()
        || !style.trim_end.is_finite()
        || !style.trim_offset.is_finite()
        || !style.taper_start_length.is_finite()
        || !style.taper_end_length.is_finite()
        || !style.start_tip_width.is_finite()
        || !style.end_tip_width.is_finite()
    {
        return Err(fail("path stroke is disabled or has zero width"));
    }
    let path = geometry
        .as_path()
        .map_err(|failure| fail(failure.to_string()))?;
    let radius = style.stroke.width as f32 * 0.5;
    let max_scale = transform[..4]
        .iter()
        .map(|component| component * component)
        .sum::<f64>()
        .sqrt();
    if !radius.is_finite() || radius <= 0.0 || !max_scale.is_finite() || max_scale <= 1e-12 {
        return Err(fail("path stroke transform is degenerate"));
    }
    let table = crate::path_geometry::ArcLengthTable::measure(&path, 0.1).map_err(fail)?;
    let Some(trimmed) = table
        .trim(
            &path,
            crate::path_geometry::Trim {
                start_percent: style.trim_start,
                end_percent: style.trim_end,
                offset_degrees: style.trim_offset,
            },
        )
        .map_err(fail)?
    else {
        return empty_coverage(template, cancelled);
    };
    if trimmed.cubics.is_empty() {
        return empty_coverage(template, cancelled);
    }
    let trimmed_path = crate::path_geometry::Path {
        cubics: trimmed.cubics,
        closed: trimmed.closed,
    };
    let hi_transform = scaled_transform(transform, MASK_SUPERSAMPLE as f64);
    let hi_width = template
        .width()
        .checked_mul(MASK_SUPERSAMPLE)
        .ok_or_else(|| fail("supersampled vector width overflow"))?;
    let hi_height = template
        .height()
        .checked_mul(MASK_SUPERSAMPLE)
        .ok_or_else(|| fail("supersampled vector height overflow"))?;
    let inverse =
        inverse_affine(hi_transform).ok_or_else(|| fail("path stroke transform is degenerate"))?;
    let centerline =
        vector_coverage::stroke_path_from_cubics(&trimmed_path.cubics, trimmed_path.closed)
            .ok_or_else(|| fail("path stroke cannot be flattened within supported bounds"))?;
    let tiny_transform = resvg::tiny_skia::Transform::from_row(
        hi_transform[0] as f32,
        hi_transform[1] as f32,
        hi_transform[2] as f32,
        hi_transform[3] as f32,
        hi_transform[4] as f32,
        hi_transform[5] as f32,
    );
    let tiny_stroke = resvg::tiny_skia::Stroke {
        width: style.stroke.width as f32,
        miter_limit: style.stroke.miter_limit as f32,
        line_cap: match style.stroke.cap.as_str() {
            "round" => resvg::tiny_skia::LineCap::Round,
            "square" => resvg::tiny_skia::LineCap::Square,
            _ => resvg::tiny_skia::LineCap::Butt,
        },
        line_join: match style.stroke.join.as_str() {
            "round" => resvg::tiny_skia::LineJoin::Round,
            "bevel" => resvg::tiny_skia::LineJoin::Bevel,
            _ => resvg::tiny_skia::LineJoin::Miter,
        },
        ..Default::default()
    };
    let outline = centerline
        .stroke(
            &tiny_stroke,
            resvg::tiny_skia::PathStroker::compute_resolution_scale(&tiny_transform),
        )
        .ok_or_else(|| fail("TinySkia could not expand the path stroke"))?;
    let prepared_outline = vector_coverage::prepare_tiny_path_fill_centered(
        &outline,
        hi_transform,
        hi_width,
        hi_height,
        true,
    )
    .ok_or_else(|| fail("path stroke outline exceeds supported geometry bounds"))?;
    let taper_enabled =
        !trimmed_path.closed && (style.taper_start_length > 0.0 || style.taper_end_length > 0.0);
    let taper_segments = if taper_enabled {
        let measured =
            crate::path_geometry::ArcLengthTable::measure(&trimmed_path, 0.1).map_err(fail)?;
        let local_polyline = measured.polyline();
        if local_polyline.len() < 2 || local_polyline.len() > 4097 {
            return Err(fail("path taper geometry exceeds supported bounds"));
        }
        let mut points = Vec::with_capacity(local_polyline.len());
        let mut distances = Vec::with_capacity(local_polyline.len());
        for (local, distance) in local_polyline {
            points.push([
                (hi_transform[0] * local[0] + hi_transform[2] * local[1] + hi_transform[4]) as f32,
                (hi_transform[1] * local[0] + hi_transform[3] * local[1] + hi_transform[5]) as f32,
            ]);
            distances.push(distance as f32);
        }
        let taper_contour = PreparedContour {
            points,
            distances,
            total_length: measured.total_length() as f32,
            closed: trimmed_path.closed,
        };
        Some(
            vector_coverage::prepare_stroke_tiles(
                &taper_contour,
                hi_width,
                hi_height,
                radius * max_scale as f32 * MASK_SUPERSAMPLE as f32,
                inverse,
            )
            .ok_or_else(|| fail("path taper exceeds supported tile bounds"))?,
        )
    } else {
        None
    };
    let output = coverage_output(template, "tiled GPU path stroke coverage")?;
    let tiles = vector_coverage::coverage_tiles(template.width(), template.height())
        .ok_or_else(|| fail("vector output dimensions exceed tile limits"))?;
    let geometry_bytes = prepared_fill_buffer_bytes(&prepared_outline).saturating_add(
        taper_segments
            .as_ref()
            .map(prepared_stroke_buffer_bytes)
            .unwrap_or(0),
    );
    let scratch_textures = if taper_segments.is_some() { 3 } else { 2 };
    let batch_size = tile_submission_batch_size(tiles[0], scratch_textures, geometry_bytes);
    let tile_count = tiles.len();
    for (index, tile) in tiles.into_iter().enumerate() {
        if cancelled() {
            return Err(error("RENDER_SUPERSEDED", "gpu-vector", "render canceled"));
        }
        let high = high_resolution_tile(template, tile)?;
        let coverage = render_fill_region(&high, &prepared_outline, tile.high_origin(), cancelled)?;
        let coverage = if let Some(segments) = taper_segments.as_ref() {
            render_stroke(StrokeRenderRequest {
                template: &coverage,
                prepared: segments.clone(),
                style,
                radius,
                inverse,
                antialias: (0.125 / max_scale) as f32,
                global_origin: tile.high_origin(),
                cancelled,
            })?
        } else {
            coverage
        };
        downsample_coverage_tile(&coverage, &output, tile, cancelled)?;
        if (index + 1).is_multiple_of(batch_size) || index + 1 == tile_count {
            output.wait_for_gpu_completion()?;
        }
    }
    Ok(output)
}

/// Apply legacy shape clipping and an ordered vector mask stack to a resident
/// premultiplied layer frame. Mask combination and filtering remain on GPU.
pub fn apply_layer_masks(
    input: &GpuFrame,
    layer_size: [f64; 2],
    shape: Option<&Shape>,
    masks: &[crate::document::Mask],
    transform: [f64; 6],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if !input.role().is_color() {
        return Err(fail("layer masks require a color source frame"));
    }
    if layer_size
        .iter()
        .any(|value| !value.is_finite() || *value <= 0.0 || *value > 1e6)
    {
        return Err(fail("invalid layer clipping bounds"));
    }
    let entries = masks
        .iter()
        .filter(|mask| mask.enabled)
        .map(|mask| crate::gpu_mask_stack::MaskStackEntry {
            shape: &mask.shape,
            inverted: mask.inverted,
            expansion: mask.expansion,
            feather: mask.feather,
            opacity: mask.opacity,
            mode: match mask.mode.as_str() {
                "add" => crate::gpu_mask_stack::MaskCombineMode::Add,
                "subtract" => crate::gpu_mask_stack::MaskCombineMode::Subtract,
                "difference" => crate::gpu_mask_stack::MaskCombineMode::Difference,
                "lighten" => crate::gpu_mask_stack::MaskCombineMode::Lighten,
                "darken" => crate::gpu_mask_stack::MaskCombineMode::Darken,
                _ => crate::gpu_mask_stack::MaskCombineMode::Intersect,
            },
        })
        .collect::<Vec<_>>();
    if shape.is_none() && entries.is_empty() {
        return Ok(input.clone());
    }
    crate::gpu_mask_stack::apply_ordered_mask_stack(
        input, shape, layer_size, transform, &entries, cancelled,
    )
}

#[cfg(test)]
mod vector_coverage_diagnostics {
    use super::*;
    use crate::{
        document::{PathGeometryV1, PathStyleV1, Shape, Time},
        render::{Image, ImageRole},
        vector_coverage,
    };
    use resvg::tiny_skia::{FillRule, Mask, MaskType, Paint, Pixmap, Stroke, Transform};

    fn frame(width: u32, height: u32) -> GpuFrame {
        GpuFrame::upload_image(
            &Image {
                role: ImageRole::Color,
                width,
                height,
                time: Time::new(0, 24).unwrap(),
                pixels: vec![[0.0; 4]; width as usize * height as usize],
            },
            32,
            false,
        )
        .unwrap()
    }

    fn tiny_transform(transform: [f64; 6]) -> Transform {
        let scaled = scaled_transform(transform, MASK_SUPERSAMPLE as f64);
        Transform::from_row(
            scaled[0] as f32,
            scaled[1] as f32,
            scaled[2] as f32,
            scaled[3] as f32,
            scaled[4] as f32,
            scaled[5] as f32,
        )
    }

    fn pixel_cells(bytes: &[u8], width: u32, x: u32, y: u32) -> Vec<u8> {
        (0..4)
            .flat_map(|dy| {
                (0..4).map(move |dx| bytes[((y * 4 + dy) * width * 4 + x * 4 + dx) as usize])
            })
            .collect()
    }

    #[test]
    fn vector_tile_batches_bound_temporary_gpu_resources() {
        let tile = vector_coverage::coverage_tiles(4096, 2160).unwrap()[0];
        for scratch_textures in [2, 3] {
            for geometry_bytes in [0, 8 * 1024 * 1024, 32 * 1024 * 1024] {
                let per_tile = tile_submission_bytes(tile, scratch_textures, geometry_bytes);
                let batch = tile_submission_batch_size(tile, scratch_textures, geometry_bytes);
                let in_flight = per_tile * batch as u64;
                if per_tile <= MAX_IN_FLIGHT_VECTOR_TILE_BYTES {
                    assert!(in_flight <= MAX_IN_FLIGHT_VECTOR_TILE_BYTES);
                } else {
                    assert_eq!(batch, 1);
                }
                assert!(batch <= MAX_IN_FLIGHT_VECTOR_TILES);
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks exact TinySkia scanline byte rounding"]
    fn gpu_row_events_preserve_last_subrow_and_zero_sum_event_presence() {
        let template = frame(2, 2);
        let transform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let last_subrow = Shape {
            kind: "rectangle".into(),
            points: vec![[0.0, 0.9375], [2.0, 1.0]],
        };
        let last_subrow = shape_coverage_4x(&template, &last_subrow, transform, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        let byte_at = |image: &Image, x: usize, y: usize| {
            (image.pixels[y * image.width as usize + x][3] * 255.0 + 0.5) as u8
        };
        assert_eq!(byte_at(&last_subrow, 2, 3), 63);

        // The vertical segment at x=2.25 is traversed in opposite directions.
        // Its signed winding sum is zero, but TinySkia still splits the span at
        // this fixed-point event; the two alpha contributions round to 64.
        let coincident_opposites = Shape {
            kind: "polygon".into(),
            points: vec![
                [0.0, 0.9375],
                [2.0, 0.9375],
                [2.0, 1.0],
                [0.5625, 1.0],
                [0.5625, 0.9375],
                [0.5625, 1.0],
                [0.0, 1.0],
            ],
        };
        let coincident_opposites =
            shape_coverage_4x(&template, &coincident_opposites, transform, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
        assert_eq!(byte_at(&coincident_opposites, 2, 3), 64);
    }

    #[test]
    #[ignore = "native GPU byte-level geometry diagnostic"]
    fn gpu_vector_reports_high_resolution_shape_and_stroke_cells() {
        let width = 18;
        let height = 14;
        let transform = [0.9, 0.2, -0.15, 1.1, 2.25, 1.5];
        let shape = Shape {
            kind: "ellipse".into(),
            points: vec![[1.25, 1.5], [10.75, 8.5]],
        };
        let gpu_template = frame(width, height);
        let high = high_resolution_template(&gpu_template).unwrap();
        let high_transform = scaled_transform(transform, 4.0);
        let tiny_shape = vector_coverage::path(&shape).unwrap();
        let prepared = vector_coverage::prepare_tiny_path_fill(
            &tiny_shape,
            high_transform,
            high.width(),
            high.height(),
        )
        .unwrap();
        let gpu_shape = render_fill(&high, prepared, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        let mut cpu_shape_pixmap = Pixmap::new(width * 4, height * 4).unwrap();
        let mut paint = Paint::default();
        paint.set_color_rgba8(255, 255, 255, 255);
        cpu_shape_pixmap.fill_path(
            &tiny_shape,
            &paint,
            FillRule::EvenOdd,
            tiny_transform(transform),
            None,
        );
        let cpu_shape = Mask::from_pixmap(cpu_shape_pixmap.as_ref(), MaskType::Alpha);
        let pretransformed = tiny_shape
            .clone()
            .transform(tiny_transform(transform))
            .unwrap();
        let mut cpu_pretransformed_pixmap = Pixmap::new(width * 4, height * 4).unwrap();
        cpu_pretransformed_pixmap.fill_path(
            &pretransformed,
            &paint,
            FillRule::EvenOdd,
            Transform::identity(),
            None,
        );
        let cpu_pretransformed =
            Mask::from_pixmap(cpu_pretransformed_pixmap.as_ref(), MaskType::Alpha);
        let gpu_shape_bytes: Vec<_> = gpu_shape
            .pixels
            .iter()
            .map(|pixel| (pixel[3] * 255.0 + 0.5) as u8)
            .collect();
        eprintln!(
            "shape bounds={:?} segments={} CPU {:?} pretransformed {:?} GPU {:?}",
            tiny_shape.bounds(),
            tiny_shape.len(),
            pixel_cells(cpu_shape.data(), width, 4, 4),
            pixel_cells(cpu_pretransformed.data(), width, 4, 4),
            pixel_cells(&gpu_shape_bytes, width, 4, 4),
        );
        use resvg::tiny_skia::PathSegment::*;
        let transformed_points: Vec<_> = pretransformed
            .segments()
            .filter_map(|segment| match segment {
                CubicTo(a, b, p) => Some([[a.x, a.y], [b.x, b.y], [p.x, p.y]]),
                _ => None,
            })
            .collect();
        eprintln!("transformed cubic controls={transformed_points:?}");

        let geometry = PathGeometryV1 {
            version: 1,
            closed: false,
            points: vec![
                [2.25, 9.0],
                [2.25, 9.0],
                [7.0, 3.0],
                [13.0, 11.0],
                [17.0, 16.0],
                [19.0, 14.0],
            ],
        };
        let mut style = PathStyleV1::new_path_default(false);
        style.stroke.width = 2.5;
        style.stroke.cap = "square".into();
        style.stroke.join = "miter".into();
        style.stroke.miter_limit = 3.0;
        style.trim_start = 7.0;
        style.trim_end = 91.0;
        style.taper_start_length = 35.0;
        style.taper_end_length = 20.0;
        style.start_tip_width = 10.0;
        style.end_tip_width = 15.0;
        let matrix = [1.0, 0.0, 0.0, 1.0, 1.0, 0.0];
        let source_path = geometry.as_path().unwrap();
        let measured = crate::path_geometry::ArcLengthTable::measure(&source_path, 0.1).unwrap();
        let trimmed = measured
            .trim(
                &source_path,
                crate::path_geometry::Trim {
                    start_percent: style.trim_start,
                    end_percent: style.trim_end,
                    offset_degrees: style.trim_offset,
                },
            )
            .unwrap()
            .unwrap();
        let visible_geometry = crate::path_geometry::Path {
            cubics: trimmed.cubics,
            closed: trimmed.closed,
        };
        let centerline = vector_coverage::stroke_path_from_cubics(
            &visible_geometry.cubics,
            visible_geometry.closed,
        )
        .unwrap();
        let stroke = Stroke {
            width: style.stroke.width as f32,
            miter_limit: style.stroke.miter_limit as f32,
            line_cap: resvg::tiny_skia::LineCap::Square,
            line_join: resvg::tiny_skia::LineJoin::Miter,
            ..Default::default()
        };
        let transform_hi = tiny_transform(matrix);
        let outline = centerline
            .stroke(
                &stroke,
                resvg::tiny_skia::PathStroker::compute_resolution_scale(&transform_hi),
            )
            .unwrap();
        let gpu_base = render_fill(
            &high,
            vector_coverage::prepare_tiny_path_fill_with_rule(
                &outline,
                high_transform_for(matrix),
                high.width(),
                high.height(),
                true,
            )
            .unwrap(),
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        let mut cpu_stroke_pixmap = Pixmap::new(width * 4, height * 4).unwrap();
        cpu_stroke_pixmap.stroke_path(&centerline, &paint, &stroke, transform_hi, None);
        let cpu_pre = Mask::from_pixmap(cpu_stroke_pixmap.as_ref(), MaskType::Alpha);
        let mut cpu_post = cpu_pre.clone();
        vector_coverage::taper_stroke_mask(
            &mut cpu_post,
            &visible_geometry,
            &style,
            matrix,
            &|| false,
        )
        .unwrap();
        let cpu_pre_cells = pixel_cells(cpu_pre.data(), width, 4, 6);
        let cpu_post_cells = pixel_cells(cpu_post.data(), width, 4, 6);
        let gpu_base_bytes: Vec<_> = gpu_base
            .pixels
            .iter()
            .map(|pixel| (pixel[3] * 255.0 + 0.5) as u8)
            .collect();
        let taper_prepared = {
            let measured =
                crate::path_geometry::ArcLengthTable::measure(&visible_geometry, 0.1).unwrap();
            let polyline = measured.polyline();
            let mut points = Vec::new();
            let mut distances = Vec::new();
            for (local, distance) in polyline {
                points.push([local[0] as f32 * 4.0 + 4.0, local[1] as f32 * 4.0]);
                distances.push(distance as f32);
            }
            let contour = PreparedContour {
                points,
                distances,
                total_length: measured.total_length() as f32,
                closed: false,
            };
            let inverse = inverse_affine(high_transform_for(matrix)).unwrap();
            vector_coverage::prepare_stroke_tiles(&contour, width * 4, height * 4, 8.0, inverse)
                .unwrap()
        };
        let gpu_post = render_stroke(StrokeRenderRequest {
            template: &GpuFrame::upload_image(&gpu_base, 32, false).unwrap(),
            prepared: taper_prepared,
            style: &style,
            radius: 1.25,
            inverse: inverse_affine(high_transform_for(matrix)).unwrap(),
            antialias: 0.125,
            global_origin: [0, 0],
            cancelled: &|| false,
        })
        .unwrap()
        .readback_image()
        .unwrap();
        let gpu_post_bytes: Vec<_> = gpu_post
            .pixels
            .iter()
            .map(|pixel| (pixel[3] * 255.0 + 0.5) as u8)
            .collect();
        eprintln!(
            "stroke center bounds={:?} outline bounds={:?} outline_segments={} CPUpre {:?} CPUpost {:?} GPUpre {:?} GPUpost {:?}",
            centerline.bounds(),
            outline.bounds(),
            outline.len(),
            cpu_pre_cells,
            cpu_post_cells,
            pixel_cells(&gpu_base_bytes, width, 4, 6),
            pixel_cells(&gpu_post_bytes, width, 4, 6),
        );
    }

    fn high_transform_for(transform: [f64; 6]) -> [f64; 6] {
        scaled_transform(transform, 4.0)
    }
}
