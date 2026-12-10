//! GPU-local row-event path coverage kernel.
//!
//! Each 16x8 output workgroup scans its binned edges once per quarter-pixel
//! row, accumulates signed crossing deltas in workgroup memory, then reuses
//! those events for all 16 pixels in the row. Geometry conversion and edge
//! binning remain CPU bookkeeping; pixel coverage is produced only on GPU.

use crate::{
    error, gpu_context::GpuContext, gpu_frame::GpuFrame, vector_coverage::PreparedFill, Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const ROW_EVENTS_WGSL: &str = include_str!("shaders/vector_row_events.wgsl");
const MAX_GEOMETRY_BYTES: u64 = 128 * 1024 * 1024;
// event deltas + event presence + subrow coverage + flat preflight rows + flag
const WORKGROUP_STORAGE_BYTES: u32 = 10_628;

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error("GPU_VECTOR_ERROR", "gpu-vector.rows", &message.to_string())
}

#[derive(Clone)]
struct RowPipelines {
    generic: Arc<wgpu::ComputePipeline>,
    packed_mask: Arc<wgpu::ComputePipeline>,
}

static PIPELINES: OnceLock<Mutex<Option<Arc<RowPipelines>>>> = OnceLock::new();

fn pipelines(context: &GpuContext) -> Result<Arc<RowPipelines>> {
    let cache = PIPELINES.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("row-event pipeline cache lock poisoned"))?;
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
    if context.device.limits().max_compute_workgroup_storage_size < WORKGROUP_STORAGE_BYTES {
        return Err(fail(
            "adapter workgroup memory is below the row-event requirement",
        ));
    }
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("GPU vector row-event ABI"),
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
                    min_binding_size: wgpu::BufferSize::new(48),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("GPU vector row-event pipeline layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("GPU vector row-event scan coverage"),
        source: wgpu::ShaderSource::Wgsl(ROW_EVENTS_WGSL.into()),
    });
    let generic = Arc::new(
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU vector row-event scan coverage"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        }),
    );
    // This entry point opts out of the spec-mandated 10.4 KiB zeroing only
    // because its flat path and its eventful fallback explicitly initialize
    // every workgroup cell they read. Keep the generic RGBA pipeline defaulted.
    let packed_mask = Arc::new(
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU vector packed-mask row-event scan coverage"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("packed_mask_main"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[],
                zero_initialize_workgroup_memory: false,
            },
            cache: None,
        }),
    );
    if let Some(problem) = pollster::block_on(scope.pop()) {
        return Err(fail(problem));
    }
    let built = Arc::new(RowPipelines {
        generic,
        packed_mask,
    });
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

/// Immutable edge/range/index uploads reused for every high-resolution tile
/// of one prepared shape.
pub(crate) struct PreparedRowsBuffers {
    segments: wgpu::Buffer,
    ranges: wgpu::Buffer,
    indices: wgpu::Buffer,
    unused_packed_output: wgpu::Buffer,
    pub(crate) unused_output_texture: wgpu::Texture,
}

pub(crate) fn upload_fill(
    context: &GpuContext,
    prepared: &PreparedFill,
) -> Result<PreparedRowsBuffers> {
    let mut segment_bytes = Vec::with_capacity(prepared.segments.len() * 32);
    for segment in &prepared.segments {
        for value in segment {
            segment_bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    let mut range_bytes = Vec::with_capacity(prepared.ranges.len() * 8);
    for range in &prepared.ranges {
        for value in range {
            range_bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    let indices = if prepared.indices.is_empty() {
        vec![0]
    } else {
        prepared.indices.clone()
    };
    let index_bytes: Vec<u8> = indices.into_iter().flat_map(u32::to_le_bytes).collect();
    let total_bytes = segment_bytes
        .len()
        .checked_add(range_bytes.len())
        .and_then(|n| n.checked_add(index_bytes.len()))
        .and_then(|n| n.checked_add(20))
        .ok_or_else(|| fail("prepared geometry byte count overflow"))?;
    let limits = context.device.limits();
    if total_bytes as u64 > MAX_GEOMETRY_BYTES
        || segment_bytes.len() as u64 > limits.max_storage_buffer_binding_size
        || range_bytes.len() as u64 > limits.max_storage_buffer_binding_size
        || index_bytes.len() as u64 > limits.max_storage_buffer_binding_size
        || total_bytes as u64 > limits.max_buffer_size
    {
        return Err(fail("prepared geometry exceeds the GPU buffer budget"));
    }
    let segments = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU row-event fill edges"),
            contents: if segment_bytes.is_empty() {
                &[0; 32]
            } else {
                &segment_bytes
            },
            usage: wgpu::BufferUsages::STORAGE,
        });
    let ranges = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU row-event tile ranges"),
            contents: &range_bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let indices = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU row-event edge references"),
            contents: &index_bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let unused_packed_output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Unused generic row-event packed output"),
        size: 4,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let unused_output_texture = crate::gpu_frame::create_frame_texture(
        context,
        1,
        1,
        "Unused generic row-event output texture",
    );
    Ok(PreparedRowsBuffers {
        segments,
        ranges,
        indices,
        unused_packed_output,
        unused_output_texture,
    })
}

/// Rasterize into a bounded scratch region. `global_origin` identifies the
/// region in the full high-resolution canvas; fixed-point edge coordinates
/// remain in `PreparedFill`'s globally rounded origin-relative frame.
pub(crate) fn render_region_into(
    template: &GpuFrame,
    prepared: &PreparedFill,
    buffers: &PreparedRowsBuffers,
    logical_size: [u32; 2],
    global_origin: [u32; 2],
    output: &wgpu::Texture,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let context = template.context();
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPU row-event coverage"),
        });
    render_region_into_encoder_with_timestamp(
        GpuVectorRegionRequest {
            template,
            prepared,
            buffers,
            logical_size,
            global_origin,
            output,
            packed_mask: None,
            timestamp_writes: None,
            suppress_default_timestamp: false,
        },
        &mut encoder,
        cancelled,
    )?;
    crate::gpu_svg::record_svg_queue_submission();
    context.queue.submit([encoder.finish()]);
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-vector.rows",
            "render canceled",
        ));
    }
    Ok(())
}

/// Immutable resources and tile parameters for one row-event coverage pass.
pub(crate) struct GpuVectorRegionRequest<'a> {
    pub(crate) template: &'a GpuFrame,
    pub(crate) prepared: &'a PreparedFill,
    pub(crate) buffers: &'a PreparedRowsBuffers,
    pub(crate) logical_size: [u32; 2],
    pub(crate) global_origin: [u32; 2],
    pub(crate) output: &'a wgpu::Texture,
    pub(crate) packed_mask: Option<PackedMaskOutput<'a>>,
    pub(crate) timestamp_writes: Option<crate::gpu_context::GpuPassTimestampWrites>,
    pub(crate) suppress_default_timestamp: bool,
}

/// Direct packed-byte destination used only by high-resolution mask raster.
pub(crate) struct PackedMaskOutput<'a> {
    pub(crate) buffer: &'a wgpu::Buffer,
    pub(crate) page_start_row: u32,
    pub(crate) page_rows: u32,
    pub(crate) words_per_row: u32,
    pub(crate) canvas_width: u32,
    pub(crate) canvas_height: u32,
}

/// Append one row-event pass with a caller-selected timestamp policy. A mask
/// operation uses this to bracket only the first coverage and final pack pass
/// across all tiles; ordinary callers retain one sample per pass.
pub(crate) fn render_region_into_encoder_with_timestamp(
    request: GpuVectorRegionRequest<'_>,
    encoder: &mut wgpu::CommandEncoder,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let GpuVectorRegionRequest {
        template,
        prepared,
        buffers,
        logical_size,
        global_origin,
        output,
        packed_mask,
        timestamp_writes,
        suppress_default_timestamp,
    } = request;
    if logical_size[0] == 0
        || logical_size[1] == 0
        || (packed_mask.is_none()
            && (logical_size[0] > template.width()
                || logical_size[1] > template.height()
                || logical_size[0] > output.width()
                || logical_size[1] > output.height()))
        || output.format() != wgpu::TextureFormat::Rgba32Float
        || !output
            .usage()
            .contains(wgpu::TextureUsages::STORAGE_BINDING)
    {
        return Err(fail("row-event coverage target is invalid or too small"));
    }
    if let Some(target) = &packed_mask {
        let Some(output_end_y) = global_origin[1].checked_add(logical_size[1]) else {
            return Err(fail("packed mask row-event destination overflow"));
        };
        let Some(page_end_y) = target.page_start_row.checked_add(target.page_rows) else {
            return Err(fail("packed mask row-event page bounds overflow"));
        };
        let expected_bytes = u64::from(target.page_rows)
            .checked_mul(u64::from(target.words_per_row))
            .and_then(|words| words.checked_mul(4));
        if !global_origin[0].is_multiple_of(4)
            || !logical_size[0].is_multiple_of(4)
            || !target.page_start_row.is_multiple_of(4)
            || target.words_per_row == 0
            || global_origin[1] < target.page_start_row
            || output_end_y > page_end_y
            || output_end_y > target.canvas_height
            || global_origin[0]
                .checked_add(logical_size[0])
                .is_none_or(|end| end > target.canvas_width)
            || global_origin[0]
                .checked_add(logical_size[0])
                .is_none_or(|end| end.div_ceil(4) > target.words_per_row)
            || expected_bytes.is_none_or(|bytes| target.buffer.size() < bytes)
        {
            return Err(fail("packed mask row-event destination is invalid"));
        }
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-vector.rows",
            "render canceled",
        ));
    }
    let context = template.context();
    let pipelines = pipelines(&context)?;
    let pipeline = if packed_mask.is_some() {
        &pipelines.packed_mask
    } else {
        &pipelines.generic
    };
    let params: [u32; 12] = [
        logical_size[0],
        logical_size[1],
        prepared.tile_columns,
        16,
        u32::from(prepared.winding_rule),
        global_origin[0],
        global_origin[1],
        u32::from(packed_mask.is_some()),
        prepared.bin_origin[0] as u32,
        prepared.bin_origin[1] as u32,
        packed_mask
            .as_ref()
            .map_or(0, |target| target.page_start_row),
        packed_mask
            .as_ref()
            .map_or(0, |target| target.words_per_row),
    ];
    let params_bytes: Vec<u8> = params.into_iter().flat_map(u32::to_le_bytes).collect();
    let params_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU row-event coverage parameters"),
            contents: &params_bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let output_view = output.create_view(&Default::default());
    let packed_output = packed_mask
        .as_ref()
        .map_or(&buffers.unused_packed_output, |target| target.buffer);
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GPU row-event coverage resources"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffers.segments.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: buffers.ranges.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: buffers.indices.as_entire_binding(),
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
                    resource: packed_output.as_entire_binding(),
                },
            ],
        });
    let timestamp_token = if suppress_default_timestamp {
        timestamp_writes
    } else {
        timestamp_writes.or_else(|| context.compute_pass_timestamp_writes("mask/coverage-raster"))
    };
    let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU row-event coverage"),
            timestamp_writes,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(logical_size[0].div_ceil(16), logical_size[1].div_ceil(8), 1);
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-vector.rows",
            "render canceled",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ROW_EVENTS_WGSL;
    use wgpu::util::DeviceExt;

    #[test]
    fn row_event_shader_parses_and_validates() {
        let module = wgpu::naga::front::wgsl::parse_str(ROW_EVENTS_WGSL)
            .unwrap_or_else(|problem| panic!("{}", problem.emit_to_string(ROW_EVENTS_WGSL)));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("row-event WGSL is valid");
    }

    #[test]
    #[ignore = "requires native Metal or DX12 GPU; exact row-event parity against TinySkia"]
    fn flat_row_shortcut_matches_tinyskia_for_flat_curved_coincident_and_tile_cases() {
        use crate::{
            document::Time,
            gpu_frame::{create_frame_texture, GpuFrame},
            render::ImageRole,
            vector_coverage::prepare_tiny_path_fill_centered,
        };
        use resvg::tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Transform};
        use std::sync::Arc;

        fn rect(builder: &mut PathBuilder, x0: f32, y0: f32, x1: f32, y1: f32, reverse: bool) {
            let points = if reverse {
                [[x0, y0], [x0, y1], [x1, y1], [x1, y0]]
            } else {
                [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
            };
            builder.move_to(points[0][0], points[0][1]);
            for point in &points[1..] {
                builder.line_to(point[0], point[1]);
            }
            builder.close();
        }

        fn assert_pixels(
            path: &Path,
            transform: [f64; 6],
            width: u32,
            height: u32,
            winding_rule: bool,
        ) {
            let context = crate::gpu_context::shared().expect("native GPU context");
            let template_texture = Arc::new(create_frame_texture(
                &context,
                width,
                height,
                "flat-row parity template",
            ));
            let template = GpuFrame::from_texture(
                context.clone(),
                template_texture,
                width,
                height,
                Time { num: 0, den: 1 },
                ImageRole::Color,
                32,
                false,
            )
            .unwrap();
            let prepared =
                prepare_tiny_path_fill_centered(path, transform, width, height, winding_rule)
                    .expect("prepared TinySkia fill");
            let buffers = super::upload_fill(&context, &prepared).unwrap();
            let output = Arc::new(create_frame_texture(
                &context,
                width,
                height,
                "flat-row parity result",
            ));
            super::render_region_into(
                &template,
                &prepared,
                &buffers,
                [width, height],
                [0, 0],
                &output,
                &|| false,
            )
            .unwrap();
            let gpu = GpuFrame::from_texture(
                context.clone(),
                output,
                width,
                height,
                Time { num: 0, den: 1 },
                ImageRole::Color,
                32,
                false,
            )
            .unwrap()
            .readback_image()
            .unwrap();

            let tiny_transform = Transform::from_row(
                transform[0] as f32,
                transform[1] as f32,
                transform[2] as f32,
                transform[3] as f32,
                transform[4] as f32,
                transform[5] as f32,
            );
            let transformed = path.clone().transform(tiny_transform).unwrap();
            let mut pixmap = Pixmap::new(width, height).unwrap();
            let mut paint = Paint::default();
            paint.set_color_rgba8(255, 255, 255, 255);
            pixmap.fill_path(
                &transformed,
                &paint,
                if winding_rule {
                    FillRule::Winding
                } else {
                    FillRule::EvenOdd
                },
                Transform::identity(),
                None,
            );
            for (index, (actual, rgba)) in gpu
                .pixels
                .iter()
                .zip(pixmap.data().chunks_exact(4))
                .enumerate()
            {
                let expected = f32::from(rgba[3]) / 255.0;
                assert!(
                    (actual[3] - expected).abs() <= 1e-7,
                    "pixel {index}: GPU {} != TinySkia {expected} (winding={winding_rule})",
                    actual[3]
                );
            }

            // Also exercise the opt-out-of-zero-init packed entrypoint. Pad
            // only the right edge to its four-pixel word boundary; the
            // expected TinySkia image uses that same logical extent so every
            // byte, including a partial 16-pixel workgroup tail, is checked.
            let packed_width = width.div_ceil(4) * 4;
            let packed_prepared = prepare_tiny_path_fill_centered(
                path,
                transform,
                packed_width,
                height,
                winding_rule,
            )
            .expect("prepared packed TinySkia fill");
            let packed_buffers = super::upload_fill(&context, &packed_prepared).unwrap();
            let packed_size = u64::from(packed_width) * u64::from(height);
            let packed_output =
                context
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Packed row-event parity bytes"),
                        contents: &vec![0; packed_size as usize],
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                    });
            let packed_readback = context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Packed row-event parity readback"),
                size: packed_size,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let packed_template_texture = Arc::new(create_frame_texture(
                &context,
                packed_width,
                height,
                "Packed row-event parity template",
            ));
            let packed_template = GpuFrame::from_texture(
                context.clone(),
                packed_template_texture,
                packed_width,
                height,
                Time { num: 0, den: 1 },
                ImageRole::Color,
                32,
                false,
            )
            .unwrap();
            let mut encoder =
                context
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("Packed row-event parity dispatch"),
                    });
            super::render_region_into_encoder_with_timestamp(
                super::GpuVectorRegionRequest {
                    template: &packed_template,
                    prepared: &packed_prepared,
                    buffers: &packed_buffers,
                    logical_size: [packed_width, height],
                    global_origin: [0, 0],
                    output: &packed_buffers.unused_output_texture,
                    packed_mask: Some(super::PackedMaskOutput {
                        buffer: &packed_output,
                        page_start_row: 0,
                        page_rows: height,
                        words_per_row: packed_width / 4,
                        canvas_width: packed_width,
                        canvas_height: height,
                    }),
                    timestamp_writes: None,
                    suppress_default_timestamp: false,
                },
                &mut encoder,
                &|| false,
            )
            .unwrap();
            encoder.copy_buffer_to_buffer(&packed_output, 0, &packed_readback, 0, packed_size);
            let submission = context.queue.submit([encoder.finish()]);
            let (sender, receiver) = std::sync::mpsc::channel();
            packed_readback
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
                .unwrap();
            receiver
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap()
                .unwrap();
            let mapped = packed_readback.slice(..).get_mapped_range().unwrap();

            let packed_transform = Transform::from_row(
                transform[0] as f32,
                transform[1] as f32,
                transform[2] as f32,
                transform[3] as f32,
                transform[4] as f32,
                transform[5] as f32,
            );
            let packed_path = path.clone().transform(packed_transform).unwrap();
            let mut packed_pixmap = Pixmap::new(packed_width, height).unwrap();
            packed_pixmap.fill_path(
                &packed_path,
                &paint,
                if winding_rule {
                    FillRule::Winding
                } else {
                    FillRule::EvenOdd
                },
                Transform::identity(),
                None,
            );
            for (index, (actual, rgba)) in mapped
                .iter()
                .zip(packed_pixmap.data().chunks_exact(4))
                .enumerate()
            {
                assert_eq!(
                    *actual, rgba[3],
                    "packed byte {index}: GPU {} != TinySkia {} (winding={winding_rule})",
                    *actual, rgba[3]
                );
            }
            drop(mapped);
            packed_readback.unmap();
        }

        let mut builder = PathBuilder::new();
        rect(&mut builder, 2.25, 1.25, 77.25, 45.5, false);
        let wide_flat = builder.finish().unwrap();
        // Alternate fill rules and shapes across dispatches so row-local storage
        // reuse is exercised along with the non-multiple 16x8 output tails.
        assert_pixels(&wide_flat, [1., 0., 0., 1., -1.25, -0.5], 83, 51, false);
        assert_pixels(&wide_flat, [1., 0., 0., 1., -1.25, -0.5], 83, 51, true);

        let mut builder = PathBuilder::new();
        builder.move_to(8.25, 20.5);
        builder.cubic_to(10.0, 1.0, 73.0, 0.5, 82.0, 30.0);
        builder.cubic_to(90.0, 67.0, 16.0, 68.0, 8.25, 20.5);
        builder.close();
        let curved = builder.finish().unwrap();
        for winding_rule in [false, true] {
            assert_pixels(
                &curved,
                [0.93, 0.34, -0.34, 0.93, -12.25, -4.5],
                99,
                75,
                winding_rule,
            );
        }

        let mut builder = PathBuilder::new();
        rect(&mut builder, 0.25, 0.25, 63.75, 31.75, false);
        // These opposite-winding contours create coincident local edges with
        // net delta zero at x=33.25 while the outer contour keeps right_seed inside.
        rect(&mut builder, 33.25, 1.0, 50.5, 31.0, false);
        rect(&mut builder, 33.25, 1.0, 50.5, 31.0, true);
        let coincident = builder.finish().unwrap();
        assert_pixels(&coincident, [1., 0., 0., 1., 0., 0.], 67, 35, false);
        assert_pixels(&coincident, [1., 0., 0., 1., 0., 0.], 67, 35, true);

        let mut builder = PathBuilder::new();
        rect(&mut builder, 2.0, 2.0, 82.0, 49.0, false);
        rect(&mut builder, 24.0, 14.0, 62.0, 38.0, false);
        let same_direction_hole = builder.finish().unwrap();
        assert_pixels(
            &same_direction_hole,
            [1., 0., 0., 1., 0., 0.],
            83,
            51,
            false,
        );
        assert_pixels(&same_direction_hole, [1., 0., 0., 1., 0., 0.], 83, 51, true);

        let mut builder = PathBuilder::new();
        rect(&mut builder, 2.0, 2.0, 82.0, 49.0, false);
        rect(&mut builder, 24.0, 14.0, 62.0, 38.0, true);
        let reverse_direction_hole = builder.finish().unwrap();
        assert_pixels(
            &reverse_direction_hole,
            [1., 0., 0., 1., 0., 0.],
            83,
            51,
            false,
        );
        assert_pixels(
            &reverse_direction_hole,
            [1., 0., 0., 1., 0., 0.],
            83,
            51,
            true,
        );

        let mut builder = PathBuilder::new();
        rect(&mut builder, 120.0, 120.0, 130.0, 130.0, false);
        let offscreen = builder.finish().unwrap();
        assert_pixels(&offscreen, [1., 0., 0., 1., 0., 0.], 83, 51, false);
        assert_pixels(&offscreen, [1., 0., 0., 1., 0., 0.], 83, 51, true);

        let mut builder = PathBuilder::new();
        rect(&mut builder, -20.0, -20.0, 120.0, 90.0, false);
        let full = builder.finish().unwrap();
        assert_pixels(&full, [1., 0., 0., 1., 0., 0.], 83, 51, false);
        assert_pixels(&full, [1., 0., 0., 1., 0., 0.], 83, 51, true);

        let mut builder = PathBuilder::new();
        builder.move_to(120.25, 118.5);
        builder.cubic_to(124.0, 112.0, 136.5, 114.25, 140.0, 121.5);
        builder.cubic_to(143.0, 128.0, 135.75, 134.0, 126.0, 132.5);
        builder.cubic_to(119.0, 131.5, 116.0, 123.0, 120.25, 118.5);
        builder.close();
        let tile_crossing = builder.finish().unwrap();
        for winding_rule in [false, true] {
            assert_pixels(
                &tile_crossing,
                [0.96, 0.28, -0.28, 0.96, -4.25, -2.5],
                147,
                139,
                winding_rule,
            );
        }
    }
}
