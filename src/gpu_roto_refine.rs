//! GPU closed-form alpha refinement for bounded Roto analysis frames.
//!
//! The source is packed straight sRGB bytes and the segmentation is an L8
//! mask. This keeps the original analysis color domain, including RGB below
//! zero alpha. The only image-sized readback is the final quantized alpha
//! required by the existing project asset encoder; solver status readbacks are
//! bounded to a small record after each eight-iteration block.

use crate::{error, gpu_context, gpu_context::GpuContext, roto_broker::WireStroke, Result};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock,
};
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;

const MAX_DIMENSION: u32 = 512;
const MAX_STROKES: usize = 256;
const MAX_POINTS_PER_STROKE: usize = 4096;
const MAX_CG_ITERATIONS: u32 = 1200;
const CHECK_BLOCK: u32 = 8;
const PIXEL_WORKGROUP: u32 = 256;
const WINDOW_WORKGROUP: u32 = 64;
const WINDOW_COEFFICIENTS: u64 = 81;
const STENCIL_COEFFICIENTS: u64 = 25;
const VECTORS: u64 = 5;
const STATE_WORDS: u64 = 12;
const PARTIALS_PER_GROUP: u64 = 5;

const REFINE_WGSL: &str = include_str!("../native/roto/gpu_refine.wgsl");

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    width: u32,
    height: u32,
    window_width: u32,
    window_height: u32,
    window_count: u32,
    stroke_count: u32,
    point_count: u32,
    group_count: u32,
    mask_plane: u32,
    selection_word_offset: u32,
    padding: [u32; 2],
}

impl Params {
    fn bytes(self) -> [u8; 48] {
        [
            self.width,
            self.height,
            self.window_width,
            self.window_height,
            self.window_count,
            self.stroke_count,
            self.point_count,
            self.group_count,
            self.mask_plane,
            self.selection_word_offset,
            self.padding[0],
            self.padding[1],
        ]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>()
        .try_into()
        .expect("Roto Params ABI has fixed size")
    }
}

struct PipelineSet {
    context: Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    prepare_windows: wgpu::ComputePipeline,
    prepare_stencil: wgpu::ComputePipeline,
    initialize_mask: wgpu::ComputePipeline,
    morph_even: wgpu::ComputePipeline,
    morph_odd: wgpu::ComputePipeline,
    build_trimap: wgpu::ComputePipeline,
    initialize_system: wgpu::ComputePipeline,
    reduce_init: wgpu::ComputePipeline,
    update_direction: wgpu::ComputePipeline,
    apply_operator: wgpu::ComputePipeline,
    reduce_alpha: wgpu::ComputePipeline,
    update_solution: wgpu::ComputePipeline,
    reduce_beta: wgpu::ComputePipeline,
    pack_alpha: wgpu::ComputePipeline,
}

static PIPELINES: OnceLock<Mutex<Option<Arc<PipelineSet>>>> = OnceLock::new();

/// GPU-computed linear coverage, packed as little-endian u16, and solver diagnostics.
#[derive(Clone, Debug, PartialEq)]
pub struct GpuRefinementOutput {
    pub alpha16_le: Vec<u8>,
    pub iterations: u32,
    pub relative_residual: f32,
    pub timings: GpuRefinementTimings,
}

/// Wall-clock phases measured at existing queue/readback fences. The initial
/// fence includes completion of input transfers; buffer enqueue time is not a
/// DMA completion measurement.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuRefinementTimings {
    pub pipeline_setup_ms: f64,
    pub buffer_allocation_and_upload_enqueue_ms: f64,
    pub setup_compute_and_first_status_fence_ms: f64,
    pub solver_and_status_fences_ms: f64,
    pub final_pack_and_alpha_readback_ms: f64,
    pub total_ms: f64,
}

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-roto-refine", &message.to_string())
}

fn pipeline_set(context: Arc<GpuContext>) -> Result<Arc<PipelineSet>> {
    let cache = PIPELINES.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("GPU_ROTO_ERROR", "pipeline cache lock poisoned"))?;
    if let Some(installed) = cache.as_ref() {
        if !Arc::ptr_eq(&installed.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "Roto refinement pipeline uses another GPU device",
            ));
        }
        return Ok(installed.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_ROTO_ERROR", "shared pipeline lock poisoned"))?;
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(4),
        },
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Roto closed-form refinement bindings"),
        entries: &[
            storage(0, false),
            storage(1, true),
            storage(2, false),
            storage(3, false),
            storage(4, false),
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Params>() as u64),
                },
                count: None,
            },
            storage(6, false),
            storage(7, false),
            storage(8, false),
        ],
    });
    let layout_ref = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Roto closed-form refinement pipeline layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Roto closed-form refinement WGSL"),
        source: wgpu::ShaderSource::Wgsl(REFINE_WGSL.into()),
    });
    let create = |entry_point| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Roto closed-form refinement"),
            layout: Some(&layout_ref),
            module: &module,
            entry_point: Some(entry_point),
            compilation_options: Default::default(),
            cache: None,
        })
    };
    let pipelines = PipelineSet {
        context: context.clone(),
        layout,
        prepare_windows: create("prepare_windows"),
        prepare_stencil: create("prepare_stencil"),
        initialize_mask: create("initialize_mask"),
        morph_even: create("morph_even"),
        morph_odd: create("morph_odd"),
        build_trimap: create("build_trimap"),
        initialize_system: create("initialize_system"),
        reduce_init: create("reduce_init"),
        update_direction: create("update_direction"),
        apply_operator: create("apply_operator"),
        reduce_alpha: create("reduce_alpha"),
        update_solution: create("update_solution"),
        reduce_beta: create("reduce_beta"),
        pack_alpha: create("pack_alpha"),
    };
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    let pipelines = Arc::new(pipelines);
    *cache = Some(pipelines.clone());
    Ok(pipelines)
}

fn padded_bytes(input: &[u8]) -> Vec<u8> {
    let padded_len = input.len().div_ceil(4) * 4;
    let mut bytes = Vec::with_capacity(padded_len.max(4));
    bytes.extend_from_slice(input);
    bytes.resize(padded_len.max(4), 0);
    bytes
}

fn geometry_buffer(strokes: &[WireStroke], width: u32, height: u32) -> Result<(Vec<u32>, u32)> {
    if strokes.len() > MAX_STROKES {
        return Err(fail("LIMIT_EXCEEDED", "too many Roto refinement strokes"));
    }
    let mut points = Vec::<[f32; 2]>::new();
    let mut headers = Vec::<[u32; 8]>::with_capacity(strokes.len());
    for stroke in strokes {
        if stroke.points.is_empty()
            || stroke.points.len() > MAX_POINTS_PER_STROKE
            || !stroke.radius.is_finite()
            || !(0.5..=512.0).contains(&stroke.radius)
        {
            return Err(fail("INVALID_VALUE", "invalid Roto refinement stroke"));
        }
        let start = u32::try_from(points.len())
            .map_err(|_| fail("LIMIT_EXCEEDED", "too many Roto stroke points"))?;
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for point in &stroke.points {
            let [x, y] = *point;
            if !x.is_finite()
                || !y.is_finite()
                || x < 0.0
                || y < 0.0
                || x >= f64::from(width)
                || y >= f64::from(height)
            {
                return Err(fail(
                    "INVALID_VALUE",
                    "Roto stroke point outside analysis frame",
                ));
            }
            let x = x as f32;
            let y = y as f32;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            points.push([x, y]);
        }
        let mode = match stroke.mode.as_str() {
            "unknown" => 0,
            "known_foreground" => 1,
            "known_background" => 2,
            _ => 3,
        };
        headers.push([
            mode,
            start,
            u32::try_from(stroke.points.len())
                .map_err(|_| fail("LIMIT_EXCEEDED", "Roto stroke point count overflow"))?,
            (stroke.radius as f32).to_bits(),
            min_x.to_bits(),
            min_y.to_bits(),
            max_x.to_bits(),
            max_y.to_bits(),
        ]);
    }
    let mut packed = Vec::with_capacity(strokes.len() * 8 + points.len() * 2);
    for header in headers {
        packed.extend(header);
    }
    for [x, y] in points {
        packed.push(x.to_bits());
        packed.push(y.to_bits());
    }
    if packed.is_empty() {
        packed.push(0);
    }
    let point_count = u32::try_from((packed.len().saturating_sub(strokes.len() * 8)) / 2)
        .map_err(|_| fail("LIMIT_EXCEEDED", "Roto stroke point count overflow"))?;
    Ok((packed, point_count))
}

fn check_storage_size(context: &GpuContext, bytes: u64) -> Result<()> {
    let limit = context.device.limits().max_storage_buffer_binding_size;
    if bytes == 0 || bytes > limit {
        return Err(fail(
            "LIMIT_EXCEEDED",
            format!("Roto GPU buffer ({bytes} bytes) exceeds device storage limit ({limit})"),
        ));
    }
    Ok(())
}

fn dispatch(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    group: &wgpu::BindGroup,
    workgroups: u32,
) {
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some("Roto closed-form refinement dispatch"),
        timestamp_writes: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.dispatch_workgroups(workgroups.max(1), 1, 1);
}

fn read_state(
    context: &GpuContext,
    source: &wgpu::Buffer,
    readback: &wgpu::Buffer,
    submission: wgpu::SubmissionIndex,
) -> Result<[u32; STATE_WORDS as usize]> {
    let (sender, receiver) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(30)),
        })
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    receiver
        .recv_timeout(Duration::from_secs(2))
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    let mapped = readback
        .slice(..)
        .get_mapped_range()
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    let mut words = [0u32; STATE_WORDS as usize];
    for (index, bytes) in mapped.chunks_exact(4).enumerate() {
        words[index] = u32::from_le_bytes(bytes.try_into().unwrap());
    }
    drop(mapped);
    readback.unmap();
    let _ = source;
    Ok(words)
}

/// Refine one bounded analysis-frame selection on the shared native GPU.
///
/// `rgb_srgb8` is straight packed RGB from the analysis decoder; `selection_l8`
/// is the worker's coarse segmentation. Strokes already use analysis-frame
/// coordinates. MPS/PyTorch is not called here, and no CPU image fallback is
/// admitted.
pub fn refine_alpha(
    width: u32,
    height: u32,
    rgb_srgb8: &[u8],
    selection_l8: &[u8],
    strokes: &[WireStroke],
    morphology_iterations: u32,
    cancel: &AtomicBool,
) -> Result<GpuRefinementOutput> {
    let total_started = Instant::now();
    if width < 3
        || height < 3
        || width > MAX_DIMENSION
        || height > MAX_DIMENSION
        || !(1..=32).contains(&morphology_iterations)
    {
        return Err(fail(
            "INVALID_IMAGE",
            "Roto refinement dimensions or band are invalid",
        ));
    }
    let count = u64::from(width) * u64::from(height);
    if rgb_srgb8.len() as u64 != count * 3 || selection_l8.len() as u64 != count {
        return Err(fail(
            "INVALID_IMAGE",
            "Roto RGB/mask byte lengths do not match dimensions",
        ));
    }
    if cancel.load(Ordering::Acquire) {
        return Err(fail("CANCELLED", "Roto refinement was cancelled"));
    }
    let context = gpu_context::shared().map_err(|error| fail("GPU_UNAVAILABLE", error))?;
    let pipeline_started = Instant::now();
    let pipelines = pipeline_set(context.clone())?;
    let pipeline_setup_ms = pipeline_started.elapsed().as_secs_f64() * 1000.0;
    let count_u32 =
        u32::try_from(count).map_err(|_| fail("LIMIT_EXCEEDED", "pixel count overflow"))?;
    let window_width = width - 2;
    let window_height = height - 2;
    let window_count = u64::from(window_width) * u64::from(window_height);
    let groups = count.div_ceil(u64::from(PIXEL_WORKGROUP));
    let window_bytes = window_count
        .checked_mul(WINDOW_COEFFICIENTS * 4)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto window storage size overflow"))?;
    let stencil_bytes = count
        .checked_mul(STENCIL_COEFFICIENTS * 4)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto stencil storage size overflow"))?;
    let mask_bytes = count
        .checked_mul(4 * 4)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto mask storage size overflow"))?;
    let work_bytes = count
        .checked_mul(VECTORS * 4)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto solver storage size overflow"))?;
    let partial_bytes = groups
        .checked_mul(PARTIALS_PER_GROUP * 4)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto reduction storage size overflow"))?;
    for bytes in [
        window_bytes,
        stencil_bytes,
        mask_bytes,
        work_bytes,
        partial_bytes,
    ] {
        check_storage_size(&context, bytes)?;
    }
    let (geometry, point_count) = geometry_buffer(strokes, width, height)?;
    let params = Params {
        width,
        height,
        window_width,
        window_height,
        window_count: u32::try_from(window_count)
            .map_err(|_| fail("LIMIT_EXCEEDED", "Roto window count overflow"))?,
        stroke_count: u32::try_from(strokes.len())
            .map_err(|_| fail("LIMIT_EXCEEDED", "Roto stroke count overflow"))?,
        point_count,
        group_count: u32::try_from(groups)
            .map_err(|_| fail("LIMIT_EXCEEDED", "Roto reduction count overflow"))?,
        mask_plane: morphology_iterations % 2,
        selection_word_offset: u32::try_from(rgb_srgb8.len().div_ceil(4))
            .map_err(|_| fail("LIMIT_EXCEEDED", "Roto source word offset overflow"))?,
        padding: [0; 2],
    };
    let rgb = padded_bytes(rgb_srgb8);
    let selection = padded_bytes(selection_l8);
    let coefficient_bytes = window_bytes
        .checked_add(stencil_bytes)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto coefficient storage size overflow"))?;
    let packed_bytes = count.div_ceil(2) * 4;
    let reservation_bytes = [
        (rgb.len() + selection.len()) as u64,
        (geometry.len() as u64)
            .checked_mul(4)
            .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto geometry allocation overflow"))?,
        coefficient_bytes,
        mask_bytes,
        count * 4,
        params.bytes().len() as u64,
        work_bytes,
        partial_bytes,
        48,
        STATE_WORDS * 4,
        packed_bytes,
    ]
    .into_iter()
    .try_fold(0u64, |sum, bytes| sum.checked_add(bytes))
    .ok_or_else(|| fail("LIMIT_EXCEEDED", "Roto transient byte count overflow"))?;
    let mut transient_reservation =
        context.reserve_transient(reservation_bytes, "Roto GPU refinement scratch")?;
    let device = &context.device;
    let buffer_enqueue_started = Instant::now();
    let rgb_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Roto raw sRGB RGB8 and coarse selection bytes"),
        contents: &[rgb.as_slice(), selection.as_slice()].concat(),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let geometry_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Roto bounded constraint geometry"),
        contents: &geometry
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect::<Vec<_>>(),
        usage: wgpu::BufferUsages::STORAGE,
    });
    check_storage_size(&context, coefficient_bytes)?;
    let coefficient_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Roto local window coefficients and matrix-free stencil"),
        size: coefficient_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let masks_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Roto morphology ping-pong and packed alpha"),
        size: mask_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let trimap_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Roto GPU trimap labels"),
        size: count * 4,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Roto closed-form solver parameters"),
        contents: &params.bytes(),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let work_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Roto PCG vectors"),
        size: work_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let partial_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Roto hierarchical reduction partials"),
        size: partial_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let state_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Roto solver status"),
        contents: &[0u8; 48],
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Roto closed-form refinement resources"),
        layout: &pipelines.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: rgb_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: geometry_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: coefficient_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: masks_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: trimap_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: params_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: work_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: partial_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: state_buffer.as_entire_binding(),
            },
        ],
    });
    let buffer_allocation_and_upload_enqueue_ms =
        buffer_enqueue_started.elapsed().as_secs_f64() * 1000.0;

    let setup_fence_started = Instant::now();
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Roto GPU closed-form setup"),
    });
    dispatch(
        &mut encoder,
        &pipelines.initialize_mask,
        &group,
        count_u32.div_ceil(PIXEL_WORKGROUP),
    );
    for iteration in 0..morphology_iterations {
        let pipeline = if iteration % 2 == 0 {
            &pipelines.morph_even
        } else {
            &pipelines.morph_odd
        };
        dispatch(
            &mut encoder,
            pipeline,
            &group,
            count_u32.div_ceil(PIXEL_WORKGROUP),
        );
    }
    dispatch(
        &mut encoder,
        &pipelines.prepare_windows,
        &group,
        (window_count as u32).div_ceil(WINDOW_WORKGROUP),
    );
    dispatch(
        &mut encoder,
        &pipelines.prepare_stencil,
        &group,
        count_u32.div_ceil(WINDOW_WORKGROUP),
    );
    dispatch(
        &mut encoder,
        &pipelines.build_trimap,
        &group,
        count_u32.div_ceil(PIXEL_WORKGROUP),
    );
    dispatch(
        &mut encoder,
        &pipelines.initialize_system,
        &group,
        count_u32.div_ceil(PIXEL_WORKGROUP),
    );
    dispatch(&mut encoder, &pipelines.reduce_init, &group, 1);
    let setup_submission = context.queue.submit([encoder.finish()]);
    transient_reservation.track_submission(&setup_submission);
    #[cfg(test)]
    tests::run_after_setup_submission_hook();
    let status_readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Roto small solver status readback"),
        size: STATE_WORDS * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut status_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Roto solver status transfer"),
    });
    status_encoder.copy_buffer_to_buffer(&state_buffer, 0, &status_readback, 0, STATE_WORDS * 4);
    let status_submission = context.queue.submit([status_encoder.finish()]);
    transient_reservation.track_submission(&status_submission);
    let mut status = read_state(&context, &state_buffer, &status_readback, status_submission)?;
    let _ = setup_submission;
    if status[STATE_ERROR_INDEX] == 1 {
        return Err(fail(
            "ROTO_REFINEMENT_INVALID",
            "matting trimap lacks foreground or background constraints",
        ));
    }
    if status[STATE_ERROR_INDEX] != 0 {
        return Err(fail(
            "ROTO_SOLVER_ERROR",
            format!("invalid initial CG state {}", status[STATE_ERROR_INDEX]),
        ));
    }
    let setup_compute_and_first_status_fence_ms =
        setup_fence_started.elapsed().as_secs_f64() * 1000.0;

    let mut iterations = status[8];
    let solver_started = Instant::now();
    while status[6] == 0 && iterations < MAX_CG_ITERATIONS {
        if cancel.load(Ordering::Acquire) {
            return Err(fail("CANCELLED", "Roto refinement was cancelled"));
        }
        let block = CHECK_BLOCK.min(MAX_CG_ITERATIONS - iterations);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Roto PCG iteration block"),
        });
        for _ in 0..block {
            dispatch(
                &mut encoder,
                &pipelines.update_direction,
                &group,
                count_u32.div_ceil(PIXEL_WORKGROUP),
            );
            dispatch(
                &mut encoder,
                &pipelines.apply_operator,
                &group,
                count_u32.div_ceil(PIXEL_WORKGROUP),
            );
            dispatch(&mut encoder, &pipelines.reduce_alpha, &group, 1);
            dispatch(
                &mut encoder,
                &pipelines.update_solution,
                &group,
                count_u32.div_ceil(PIXEL_WORKGROUP),
            );
            dispatch(&mut encoder, &pipelines.reduce_beta, &group, 1);
        }
        let submission = context.queue.submit([encoder.finish()]);
        transient_reservation.track_submission(&submission);
        let mut status_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Roto bounded CG convergence check"),
        });
        status_encoder.copy_buffer_to_buffer(
            &state_buffer,
            0,
            &status_readback,
            0,
            STATE_WORDS * 4,
        );
        let status_submission = context.queue.submit([status_encoder.finish()]);
        transient_reservation.track_submission(&status_submission);
        status = read_state(&context, &state_buffer, &status_readback, status_submission)?;
        let _ = submission;
        if status[7] != 0 {
            return Err(fail(
                "ROTO_SOLVER_ERROR",
                format!("invalid CG state {}", status[7]),
            ));
        }
        iterations = status[8];
    }
    let solver_and_status_fences_ms = solver_started.elapsed().as_secs_f64() * 1000.0;
    if status[6] == 0 {
        return Err(fail(
            "ROTO_SOLVER_DID_NOT_CONVERGE",
            format!(
                "closed-form matting did not converge in {iterations} iterations (relative residual {:.6e}, unknown pixels {})",
                f32::from_bits(status[5]),
                status[9],
            ),
        ));
    }
    if cancel.load(Ordering::Acquire) {
        return Err(fail("CANCELLED", "Roto refinement was cancelled"));
    }

    let final_started = Instant::now();
    let mut output_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Roto alpha quantization"),
    });
    dispatch(
        &mut output_encoder,
        &pipelines.pack_alpha,
        &group,
        count_u32.div_ceil(2 * PIXEL_WORKGROUP),
    );
    let alpha_readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Roto alpha asset transfer"),
        size: packed_bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    output_encoder.copy_buffer_to_buffer(&masks_buffer, 0, &alpha_readback, 0, packed_bytes);
    let output_submission = context.queue.submit([output_encoder.finish()]);
    transient_reservation.track_submission(&output_submission);
    let (sender, receiver) = std::sync::mpsc::channel();
    alpha_readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(output_submission),
            timeout: Some(Duration::from_secs(30)),
        })
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    receiver
        .recv_timeout(Duration::from_secs(2))
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    let mapped = alpha_readback
        .slice(..)
        .get_mapped_range()
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    let output_len = usize::try_from(count * 2)
        .map_err(|_| fail("LIMIT_EXCEEDED", "Roto alpha output size overflow"))?;
    let alpha16_le = mapped[..output_len].to_vec();
    drop(mapped);
    alpha_readback.unmap();
    let final_pack_and_alpha_readback_ms = final_started.elapsed().as_secs_f64() * 1000.0;
    let relative_residual = f32::from_bits(status[5]);
    if !relative_residual.is_finite() || relative_residual > 1.0e-6 {
        return Err(fail(
            "ROTO_SOLVER_DID_NOT_CONVERGE",
            format!("closed-form matting residual {relative_residual} exceeds tolerance"),
        ));
    }
    Ok(GpuRefinementOutput {
        alpha16_le,
        iterations,
        relative_residual,
        timings: GpuRefinementTimings {
            pipeline_setup_ms,
            buffer_allocation_and_upload_enqueue_ms,
            setup_compute_and_first_status_fence_ms,
            solver_and_status_fences_ms,
            final_pack_and_alpha_readback_ms,
            total_ms: total_started.elapsed().as_secs_f64() * 1000.0,
        },
    })
}

const STATE_ERROR_INDEX: usize = 7;

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static AFTER_SETUP_SUBMISSION_HOOK: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None);
    }

    pub(super) fn run_after_setup_submission_hook() {
        AFTER_SETUP_SUBMISSION_HOOK.with(|slot| {
            if let Some(hook) = slot.borrow_mut().take() {
                hook();
            }
        });
    }

    #[test]
    fn builtin_refinement_shader_is_valid_wgsl() {
        let module = wgpu::naga::front::wgsl::parse_str(REFINE_WGSL)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(REFINE_WGSL)));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("Roto refinement WGSL must pass Naga validation");
        for name in [
            "prepare_windows",
            "prepare_stencil",
            "initialize_mask",
            "morph_even",
            "morph_odd",
            "build_trimap",
            "initialize_system",
            "reduce_init",
            "update_direction",
            "apply_operator",
            "reduce_alpha",
            "update_solution",
            "reduce_beta",
            "pack_alpha",
        ] {
            assert!(
                module.entry_points.iter().any(|entry| {
                    entry.stage == wgpu::naga::ShaderStage::Compute && entry.name == name
                }),
                "missing compute entry point {name}"
            );
        }
    }

    #[test]
    #[ignore = "requires a native GPU; cancels after a tracked setup submission and verifies reservation cleanup"]
    fn native_post_submit_cancellation_releases_refinement_reservation() {
        let context = gpu_context::shared().expect("native GPU context");
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .expect("drain prior GPU work before recording the baseline");
        let baseline = context.transient_usage().expect("transient baseline").0;

        let width = 40;
        let height = 36;
        let mut rgb = vec![80u8; (width * height * 3) as usize];
        let mut selection = vec![0u8; (width * height) as usize];
        for y in 4..32 {
            for x in 4..18 {
                selection[(y * width + x) as usize] = 255;
                let offset = ((y * width + x) * 3) as usize;
                rgb[offset..offset + 3].copy_from_slice(&[160, 120, 90]);
            }
        }

        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_after_submit = Arc::clone(&cancelled);
        AFTER_SETUP_SUBMISSION_HOOK.with(|slot| {
            let old = slot.replace(Some(Box::new(move || {
                cancel_after_submit.store(true, Ordering::Release);
            })));
            assert!(
                old.is_none(),
                "post-submit test hook unexpectedly already set"
            );
        });
        let result = refine_alpha(width, height, &rgb, &selection, &[], 3, cancelled.as_ref());
        AFTER_SETUP_SUBMISSION_HOOK.with(|slot| {
            slot.borrow_mut().take();
        });
        let error = match result {
            Ok(_) => panic!("cancellation after setup submission must not return alpha"),
            Err(error) => error,
        };
        assert_eq!(
            error.code, "CANCELLED",
            "unexpected cancellation result: {error}"
        );

        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .expect("drain the cancelled operation's submitted GPU work");
        assert_eq!(
            context
                .transient_usage()
                .expect("transient usage after cancellation")
                .0,
            baseline
        );
    }

    fn gpu_window_coefficients_for_test(
        rgb: &[u8],
        width: u32,
        height: u32,
        window_index: u32,
    ) -> Vec<f32> {
        use wgpu::util::DeviceExt;

        let context = gpu_context::shared().expect("native GPU context");
        let pipelines = pipeline_set(context.clone()).expect("Roto refinement pipelines");
        let window_width = width - 2;
        let window_count = window_index + 1;
        let coefficient_bytes = u64::from(window_count) * WINDOW_COEFFICIENTS * 4;
        check_storage_size(&context, coefficient_bytes)
            .expect("coefficient readback allocation is supported");
        let params = Params {
            width,
            height,
            window_width,
            window_height: height - 2,
            window_count,
            stroke_count: 0,
            point_count: 0,
            group_count: 1,
            mask_plane: 0,
            selection_word_offset: u32::try_from(rgb.len().div_ceil(4)).unwrap(),
            padding: [0; 2],
        };
        let source_buffer = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Roto test RGB source for one window"),
                contents: &padded_bytes(rgb),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let params_buffer = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Roto test Params"),
                contents: &params.bytes(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let coefficients_buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Roto test coefficient buffer"),
            size: coefficient_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let make_dummy = |label, size| {
            context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            })
        };
        let pixel_count = u64::from(width) * u64::from(height);
        let geometry_buffer = make_dummy("Roto test unused geometry", 4);
        let masks_buffer = make_dummy("Roto test unused masks", pixel_count * 16);
        let trimap_buffer = make_dummy("Roto test unused trimap", pixel_count * 4);
        let work_buffer = make_dummy("Roto test unused work vectors", pixel_count * 5 * 4);
        let partial_buffer = make_dummy("Roto test unused reduction partials", 5 * 4);
        let state_buffer = make_dummy("Roto test unused solver status", 48);
        let validation_scope = context
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let bind_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Roto test window coefficient resources"),
                layout: &pipelines.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: source_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: geometry_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: coefficients_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: masks_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: trimap_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: params_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: work_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: partial_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: state_buffer.as_entire_binding(),
                    },
                ],
            });
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Roto 9x9 test coefficient readback"),
            size: WINDOW_COEFFICIENTS * 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Roto test coefficient dispatch"),
            });
        dispatch(
            &mut encoder,
            &pipelines.prepare_windows,
            &bind_group,
            window_count.div_ceil(WINDOW_WORKGROUP),
        );
        encoder.copy_buffer_to_buffer(
            &coefficients_buffer,
            u64::from(window_index) * WINDOW_COEFFICIENTS * 4,
            &readback,
            0,
            WINDOW_COEFFICIENTS * 4,
        );
        let submission = context.queue.submit([encoder.finish()]);
        if let Some(validation_error) = pollster::block_on(validation_scope.pop()) {
            panic!("Roto coefficient test bind/dispatch validation failed: {validation_error}");
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            })
            .expect("bounded Roto coefficient readback wait");
        receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("coefficient map callback")
            .expect("coefficient map succeeded");
        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .expect("coefficient mapped range");
        let values = mapped
            .chunks_exact(4)
            .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
            .collect();
        drop(mapped);
        readback.unmap();
        values
    }

    fn f64_window_coefficients(
        rgb: &[u8],
        width: usize,
        window_x: usize,
        window_y: usize,
    ) -> [f64; 81] {
        let mut samples = [[0.0f64; 3]; 9];
        for dy in 0..3 {
            for dx in 0..3 {
                let pixel = (window_y + dy) * width + window_x + dx;
                for channel in 0..3 {
                    samples[dy * 3 + dx][channel] = f64::from(rgb[pixel * 3 + channel]) / 255.0;
                }
            }
        }
        let mut mean = [0.0; 3];
        for sample in samples {
            for channel in 0..3 {
                mean[channel] += sample[channel] / 9.0;
            }
        }
        let centered = samples.map(|sample| {
            [
                sample[0] - mean[0],
                sample[1] - mean[1],
                sample[2] - mean[2],
            ]
        });
        let mut covariance = [[0.0f64; 3]; 3];
        for row in 0..3 {
            for col in 0..3 {
                covariance[row][col] = centered
                    .iter()
                    .map(|sample| sample[row] * sample[col])
                    .sum::<f64>()
                    / 9.0;
                if row == col {
                    covariance[row][col] += 1.0e-7 / 9.0;
                }
            }
        }
        let l00 = covariance[0][0].sqrt();
        let l10 = covariance[1][0] / l00;
        let l20 = covariance[2][0] / l00;
        let l11 = (covariance[1][1] - l10 * l10).sqrt();
        let l21 = (covariance[2][1] - l20 * l10) / l11;
        let l22 = (covariance[2][2] - l20 * l20 - l21 * l21).sqrt();
        let mut projected = [[0.0f64; 3]; 9];
        for index in 0..9 {
            let v = centered[index];
            let y0 = v[0] / l00;
            let y1 = (v[1] - l10 * y0) / l11;
            let y2 = (v[2] - l20 * y0 - l21 * y1) / l22;
            let x2 = y2 / l22;
            let x1 = (y1 - l21 * x2) / l11;
            let x0 = (y0 - l10 * x1 - l20 * x2) / l00;
            projected[index] = [x0, x1, x2];
        }
        let mut coefficients = [0.0; 81];
        for row in 0..9 {
            for col in 0..9 {
                let affinity = (0..3)
                    .map(|channel| centered[row][channel] * projected[col][channel])
                    .sum::<f64>();
                coefficients[row * 9 + col] =
                    (if row == col { 1.0 } else { 0.0 }) - (1.0 + affinity) / 9.0;
            }
        }
        coefficients
    }

    fn reduce_init_status_for_test(rhs_sq: f32, rz: f32) -> [u32; STATE_WORDS as usize] {
        use wgpu::util::DeviceExt;

        let context = gpu_context::shared().expect("native GPU context");
        let pipelines = pipeline_set(context.clone()).expect("Roto refinement pipelines");
        let params = Params {
            width: 3,
            height: 3,
            window_width: 1,
            window_height: 1,
            window_count: 1,
            stroke_count: 0,
            point_count: 0,
            group_count: 1,
            mask_plane: 0,
            selection_word_offset: 0,
            padding: [0; 2],
        };
        let make_storage = |label, bytes: &[u8]| {
            context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytes,
                    usage: wgpu::BufferUsages::STORAGE,
                })
        };
        let small0 = make_storage("Roto initial-state unused source", &[0; 4]);
        let small1 = make_storage("Roto initial-state unused geometry", &[0; 4]);
        let small2 = make_storage("Roto initial-state unused coefficients", &[0; 4]);
        let small3 = make_storage("Roto initial-state unused masks", &[0; 4]);
        let small4 = make_storage("Roto initial-state unused trimap", &[0; 4]);
        let small6 = make_storage("Roto initial-state unused work", &[0; 4]);
        let params_buffer = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Roto initial-state test Params"),
                contents: &params.bytes(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let partials = [rhs_sq, rz, 16.0f32, 8.0f32, 8.0f32]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>();
        let partial_buffer = make_storage("Roto initial-state controlled partials", &partials);
        let state_buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Roto initial-state test status"),
            size: STATE_WORDS * 4,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let validation_scope = context
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Roto initial-state test resources"),
                layout: &pipelines.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: small0.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: small1.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: small2.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: small3.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: small4.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: params_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: small6.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: partial_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: state_buffer.as_entire_binding(),
                    },
                ],
            });
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Roto initial-state test readback"),
            size: STATE_WORDS * 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Roto initial-state controlled reduction"),
            });
        dispatch(&mut encoder, &pipelines.reduce_init, &group, 1);
        encoder.copy_buffer_to_buffer(&state_buffer, 0, &readback, 0, STATE_WORDS * 4);
        let submission = context.queue.submit([encoder.finish()]);
        if let Some(validation_error) = pollster::block_on(validation_scope.pop()) {
            panic!("Roto initial-state test bind/dispatch validation failed: {validation_error}");
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            })
            .expect("bounded initial-state status wait");
        receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("initial-state map callback")
            .expect("initial-state status map succeeded");
        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .expect("initial-state mapped range");
        let status = mapped
            .chunks_exact(4)
            .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
            .collect::<Vec<_>>();
        drop(mapped);
        readback.unmap();
        status.try_into().expect("fixed-size Roto solver state")
    }

    #[test]
    #[ignore = "requires a native GPU; validates invalid initial reductions fail closed while zero RHS converges"]
    fn native_initial_solver_state_rejects_nonfinite_and_negative_reductions() {
        let invalid = [
            (f32::INFINITY, 1.0, "positive-infinite rhs"),
            (f32::NEG_INFINITY, 1.0, "negative-infinite rhs"),
            (f32::NAN, 1.0, "NaN rhs"),
            (-1.0, 1.0, "negative rhs"),
            (1.0, f32::INFINITY, "positive-infinite rz"),
            (1.0, f32::NEG_INFINITY, "negative-infinite rz"),
            (1.0, f32::NAN, "NaN rz"),
            (1.0, -1.0, "negative rz"),
        ];
        for (rhs_sq, rz, label) in invalid {
            let status = reduce_init_status_for_test(rhs_sq, rz);
            assert_eq!(
                status[STATE_ERROR_INDEX], 6,
                "{label} must be a solver error"
            );
            assert_eq!(status[6], 0, "{label} must not claim convergence");
        }

        let zero = reduce_init_status_for_test(0.0, 0.0);
        assert_eq!(zero[STATE_ERROR_INDEX], 0, "a true zero RHS remains valid");
        assert_eq!(zero[6], 1, "a true zero RHS remains converged");
        let finite = reduce_init_status_for_test(4.0, 1.0);
        assert_eq!(
            finite[STATE_ERROR_INDEX], 0,
            "valid finite reductions remain accepted"
        );
        assert_eq!(
            finite[6], 0,
            "nonzero finite RHS is not initially converged"
        );
    }

    #[test]
    #[ignore = "requires a native GPU; compares captured and degenerate windows to an independent f64 oracle"]
    fn native_qr_window_coefficients_match_f64_for_captured_and_degenerate_windows() {
        fn check_case(name: &str, rgb: &[u8], require_order_one_coefficients: bool) {
            assert_eq!(rgb.len(), 27, "{name} must be exactly one RGB8 3x3 window");
            let actual = gpu_window_coefficients_for_test(rgb, 3, 3, 0);
            let expected = f64_window_coefficients(rgb, 3, 0, 0);
            assert!(
                actual.iter().all(|value| value.is_finite()),
                "{name}: nonfinite GPU coefficient"
            );
            assert!(
                expected.iter().all(|value| value.is_finite()),
                "{name}: nonfinite f64 oracle coefficient"
            );
            let mut max_error = 0.0f64;
            let mut max_index = 0usize;
            for index in 0..81 {
                let error = (f64::from(actual[index]) - expected[index]).abs();
                if error > max_error {
                    max_error = error;
                    max_index = index;
                }
            }
            let max_coefficient = actual
                .iter()
                .map(|value| value.abs())
                .fold(0.0f32, f32::max);
            eprintln!("ROTO_QR_WINDOW name={name} max_coefficient_error={max_error:.9e} max_index={max_index} max_abs_coefficient={max_coefficient:.9e}");
            assert!(
                max_error <= 1.0e-4,
                "{name}: window coefficient error {max_error} at coefficient {max_index}"
            );
            if require_order_one_coefficients {
                assert!(max_coefficient <= 1.0, "captured failure window coefficient magnitude {max_coefficient} is not order one");
            }
        }

        let captured = include_bytes!("../tests/fixtures/roto_cg_window_49725_rgb_srgb8.bin");
        check_case("captured-global-window-49725-origin-255-97", captured, true);

        let constant = [64u8, 128, 192].repeat(9);
        check_case("constant", &constant, false);

        let mut collinear = Vec::with_capacity(27);
        for i in 0..9u8 {
            collinear.extend_from_slice(&[20 + 20 * i, 40 + 15 * i, 220 - 12 * i]);
        }
        check_case("collinear", &collinear, false);
    }

    #[test]
    #[ignore = "requires a native GPU; sample values are independent PyMatting CPU goldens"]
    fn native_gpu_refinement_matches_cpu_goldens_at_40_256_and_512() {
        let fixtures: &[(u32, u32, &[u8])] = &[
            (
                40,
                36,
                include_bytes!("../tests/fixtures/roto_refine_40x36_pymatting_1_1_13_f32le.bin"),
            ),
            (
                256,
                230,
                include_bytes!("../tests/fixtures/roto_refine_256x230_pymatting_1_1_13_f32le.bin"),
            ),
            (
                512,
                460,
                include_bytes!("../tests/fixtures/roto_refine_512x460_pymatting_1_1_13_f32le.bin"),
            ),
        ];
        let cancelled = AtomicBool::new(false);

        for &(width, height, reference_bytes) in fixtures {
            let pixel_count = (width * height) as usize;
            assert_eq!(reference_bytes.len(), pixel_count * 4);
            let mut rgb = Vec::with_capacity((width * height * 3) as usize);
            let mut selection = Vec::with_capacity((width * height) as usize);
            let cx = f64::from(width) / 2.0;
            let cy = f64::from(height) / 2.0;
            let rx = f64::from(width) * 0.275;
            let ry = f64::from(height) * 0.25;
            for y in 0..height {
                for x in 0..width {
                    let nx = (f64::from(x) + 0.5 - cx) / rx;
                    let ny = (f64::from(y) + 0.5 - cy) / ry;
                    let distance = (nx * nx + ny * ny).sqrt();
                    let alpha = (0.5 - (distance - 1.0) * 4.0).clamp(0.0, 1.0);
                    for (foreground, background) in [(220.0, 20.0), (150.0, 35.0), (70.0, 100.0)] {
                        rgb.push(
                            (alpha * foreground + (1.0 - alpha) * background).round_ties_even()
                                as u8,
                        );
                    }
                    selection.push(if distance <= 1.0 { 255 } else { 0 });
                }
            }

            let result = refine_alpha(width, height, &rgb, &selection, &[], 3, &cancelled)
                .unwrap_or_else(|error| panic!("{width}x{height} refinement failed: {error}"));
            assert!(result.iterations > 0 && result.iterations <= MAX_CG_ITERATIONS);
            assert!(result.relative_residual.is_finite() && result.relative_residual <= 1.0e-6);

            let mut max_alpha_error = 0.0f32;
            let mut sum_alpha_error = 0.0f64;
            for index in 0..pixel_count {
                let actual_index = index * 2;
                let actual = u16::from_le_bytes([
                    result.alpha16_le[actual_index],
                    result.alpha16_le[actual_index + 1],
                ]) as f32
                    / 65535.0;
                let reference_index = index * 4;
                let expected = f32::from_le_bytes(
                    reference_bytes[reference_index..reference_index + 4]
                        .try_into()
                        .unwrap(),
                );
                let error = (actual - expected).abs();
                max_alpha_error = max_alpha_error.max(error);
                sum_alpha_error += f64::from(error);
            }
            let mean_alpha_error = sum_alpha_error / pixel_count as f64;
            // Float32 stencil/PCG arithmetic plus final u16 quantization is
            // allowed at most one percent absolute alpha error over the full map.
            assert!(
                max_alpha_error <= 0.01,
                "{width}x{height} maximum alpha error {max_alpha_error}"
            );
            eprintln!(
                "ROTO_GPU_REFINE width={width} height={height} total_ms={:.3} pipeline_setup_ms={:.3} buffer_enqueue_ms={:.3} setup_first_fence_ms={:.3} solver_fences_ms={:.3} final_readback_ms={:.3} iterations={} relative_residual={:.3e} max_alpha_error={max_alpha_error:.6} mean_alpha_error={mean_alpha_error:.6}",
                result.timings.total_ms,
                result.timings.pipeline_setup_ms,
                result.timings.buffer_allocation_and_upload_enqueue_ms,
                result.timings.setup_compute_and_first_status_fence_ms,
                result.timings.solver_and_status_fences_ms,
                result.timings.final_pack_and_alpha_readback_ms,
                result.iterations,
                result.relative_residual,
            );
            if width == 40 {
                let repeated = refine_alpha(width, height, &rgb, &selection, &[], 3, &cancelled)
                    .expect("repeat Roto refinement should converge");
                assert_eq!(result.alpha16_le, repeated.alpha16_le);
                eprintln!(
                    "ROTO_GPU_REFINE_REPEAT width={width} height={height} total_ms={:.3} pipeline_setup_ms={:.3} buffer_enqueue_ms={:.3} setup_first_fence_ms={:.3} solver_fences_ms={:.3} final_readback_ms={:.3} byte_identical=true",
                    repeated.timings.total_ms,
                    repeated.timings.pipeline_setup_ms,
                    repeated.timings.buffer_allocation_and_upload_enqueue_ms,
                    repeated.timings.setup_compute_and_first_status_fence_ms,
                    repeated.timings.solver_and_status_fences_ms,
                    repeated.timings.final_pack_and_alpha_readback_ms,
                );
            }
        }
    }

    #[test]
    #[ignore = "requires a native GPU; reference is an independent PyMatting flat-color oracle"]
    fn native_gpu_refinement_handles_flat_color_border_and_brush_constraints() {
        let width = 40;
        let height = 36;
        let pixel_count = (width * height) as usize;
        let reference = include_bytes!(
            "../tests/fixtures/roto_refine_40x36_flat_border_strokes_pymatting_1_1_13_f32le.bin"
        );
        assert_eq!(reference.len(), pixel_count * 4);
        let rgb = vec![80u8; pixel_count * 3];
        let mut selection = vec![0u8; pixel_count];
        for y in 5..31 {
            for x in 0..20 {
                selection[(y * width + x) as usize] = 255;
            }
        }
        let strokes = [
            WireStroke {
                ordinal: 0,
                mode: "known_foreground".into(),
                radius: 2.0,
                points: vec![[10.0, 18.0]],
            },
            WireStroke {
                ordinal: 0,
                mode: "known_background".into(),
                radius: 2.0,
                points: vec![[30.0, 18.0]],
            },
        ];
        let cancelled = AtomicBool::new(false);
        let result = refine_alpha(width, height, &rgb, &selection, &strokes, 3, &cancelled)
            .expect("flat-color border case should converge");
        assert!(result.iterations > 0 && result.iterations <= MAX_CG_ITERATIONS);
        assert!(result.relative_residual.is_finite() && result.relative_residual <= 1.0e-6);
        let fg_index = ((18 * width + 10) * 2) as usize;
        let bg_index = ((18 * width + 30) * 2) as usize;
        assert_eq!(
            u16::from_le_bytes([result.alpha16_le[fg_index], result.alpha16_le[fg_index + 1]]),
            65535
        );
        assert_eq!(
            u16::from_le_bytes([result.alpha16_le[bg_index], result.alpha16_le[bg_index + 1]]),
            0
        );

        let mut max_alpha_error = 0.0f32;
        let mut sum_alpha_error = 0.0f64;
        for index in 0..pixel_count {
            let actual_index = index * 2;
            let actual = u16::from_le_bytes([
                result.alpha16_le[actual_index],
                result.alpha16_le[actual_index + 1],
            ]) as f32
                / 65535.0;
            let reference_index = index * 4;
            let expected = f32::from_le_bytes(
                reference[reference_index..reference_index + 4]
                    .try_into()
                    .unwrap(),
            );
            let error = (actual - expected).abs();
            max_alpha_error = max_alpha_error.max(error);
            sum_alpha_error += f64::from(error);
        }
        let mean_alpha_error = sum_alpha_error / pixel_count as f64;
        assert!(
            max_alpha_error <= 0.01,
            "flat-border maximum alpha error {max_alpha_error}"
        );
        eprintln!(
            "ROTO_GPU_REFINE_FLAT_BORDER width={width} height={height} total_ms={:.3} pipeline_setup_ms={:.3} buffer_enqueue_ms={:.3} setup_first_fence_ms={:.3} solver_fences_ms={:.3} final_readback_ms={:.3} iterations={} relative_residual={:.3e} max_alpha_error={max_alpha_error:.6} mean_alpha_error={mean_alpha_error:.6}",
            result.timings.total_ms,
            result.timings.pipeline_setup_ms,
            result.timings.buffer_allocation_and_upload_enqueue_ms,
            result.timings.setup_compute_and_first_status_fence_ms,
            result.timings.solver_and_status_fences_ms,
            result.timings.final_pack_and_alpha_readback_ms,
            result.iterations,
            result.relative_residual,
        );
    }
}
