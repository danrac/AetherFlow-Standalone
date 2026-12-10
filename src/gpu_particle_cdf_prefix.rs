//! Exact resident prefix construction and parallel weighted-index lookup.
//!
//! It builds a prefix using the same sequential software-f64 addition as the
//! reference GPU CDF, then serves threshold lookups with independent GPU
//! binary searches.

use crate::{error, gpu_context::GpuContext, gpu_particle_pixels::GpuThumbnailWeights, Result};
use std::{sync::OnceLock, time::Duration};
use wgpu::util::DeviceExt;

const SHADER: &str = include_str!("shaders/particle_cdf_prefix.wgsl");
const WORKGROUP_SIZE: u32 = 64;

struct Pipelines {
    context: std::sync::Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    build: wgpu::ComputePipeline,
    select: wgpu::ComputePipeline,
}

static PIPELINES: OnceLock<std::sync::Mutex<Option<std::sync::Arc<Pipelines>>>> = OnceLock::new();

/// Cached entry data must retain this owner. Its reservation remains charged
/// until eviction and waits for the latest recorded queue submission on Drop.
pub(crate) struct ExactPrefix {
    context: std::sync::Arc<GpuContext>,
    width: u32,
    height: u32,
    sample_bits: u32,
    buffer: wgpu::Buffer,
    total: f64,
    reservation: crate::gpu_context::TransientReservation,
}

impl ExactPrefix {
    #[cfg(test)]
    pub(crate) fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    #[cfg(test)]
    pub(crate) fn total(&self) -> f64 {
        self.total
    }

    pub(crate) fn context(&self) -> &std::sync::Arc<GpuContext> {
        &self.context
    }

    pub(crate) fn reserved_bytes(&self) -> u64 {
        self.reservation.bytes()
    }
}

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error(
        "PARTICLE_CDF_GPU_ERROR",
        "particle-cdf-prefix",
        &message.to_string(),
    )
}

fn pipeline(context: &std::sync::Arc<GpuContext>) -> Result<std::sync::Arc<Pipelines>> {
    let cache = PIPELINES.get_or_init(Default::default);
    let mut guard = cache
        .lock()
        .map_err(|_| fail("prefix pipeline cache is poisoned"))?;
    if let Some(pipelines) = guard.as_ref() {
        if !std::sync::Arc::ptr_eq(&pipelines.context, context) {
            return Err(fail("prefix pipeline belongs to another GPU context"));
        }
        return Ok(pipelines.clone());
    }
    let _pipeline_lock = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared GPU pipeline lock is poisoned"))?;
    if let Some(pipelines) = guard.as_ref() {
        if !std::sync::Arc::ptr_eq(&pipelines.context, context) {
            return Err(fail("prefix pipeline belongs to another GPU context"));
        }
        return Ok(pipelines.clone());
    }
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Exact particle CDF prefix ABI"),
        entries: &[
            storage_entry(0, true),
            storage_entry(1, true),
            storage_entry(2, false),
            storage_entry(3, false),
            storage_entry(4, true),
            storage_entry(5, false),
            wgpu::BindGroupLayoutEntry {
                binding: 6,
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
        label: Some("Exact particle CDF prefix layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Exact particle CDF prefix shader"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let build_pipeline = |entry_point| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Exact particle CDF prefix pipeline"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some(entry_point),
            compilation_options: Default::default(),
            cache: None,
        })
    };
    let built = std::sync::Arc::new(Pipelines {
        context: context.clone(),
        layout,
        build: build_pipeline("build_exact_prefix"),
        select: build_pipeline("select_parallel"),
    });
    if let Some(problem) = pollster::block_on(scope.pop()) {
        return Err(fail(problem));
    }
    *guard = Some(built.clone());
    Ok(built)
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// Construct one immutable row-major prefix from validated typed alpha.
/// Call once for each cache miss, then keep the result resident for queries.
pub(crate) fn build_exact_prefix(
    weights: &mut GpuThumbnailWeights,
    cancelled: &dyn Fn() -> bool,
) -> Result<ExactPrefix> {
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-cdf-prefix",
            "render canceled",
        ));
    }
    if weights.width == 0 || weights.height == 0 || !matches!(weights.sample_bits, 8 | 16 | 32) {
        return Err(fail("typed particle thumbnail metadata is invalid"));
    }
    let count = usize::try_from(weights.width)
        .ok()
        .and_then(|w| {
            usize::try_from(weights.height)
                .ok()
                .and_then(|h| w.checked_mul(h))
        })
        .filter(|count| *count > 0 && *count <= 4 * 1024 * 1024)
        .ok_or_else(|| fail("typed particle thumbnail exceeds its pixel limit"))?;
    let prefix_bytes = count
        .checked_mul(8)
        .ok_or_else(|| fail("exact prefix buffer size overflow"))? as u64;
    let context = weights.context().clone();
    context
        .ensure_healthy()
        .map_err(|message| fail(format!("GPU context is unhealthy: {message}")))?;
    let pipelines = pipeline(&context)?;
    let device = &context.device;
    for size in [
        prefix_bytes,
        8,
        16,
        crate::gpu_particle_cdf::alpha8_weight_table().len() as u64,
    ] {
        if size > device.limits().max_buffer_size
            || size > device.limits().max_storage_buffer_binding_size
        {
            return Err(fail("exact prefix buffer exceeds GPU limits"));
        }
    }
    let mut reservation =
        GpuContext::reserve_transient(&context, prefix_bytes, "exact particle CDF prefix")?;
    let mut scratch_reservation = GpuContext::reserve_transient(
        &context,
        8 + 8 + 2048 + 8 + 4 + 16,
        "exact particle CDF prefix build scratch",
    )?;
    let prefix = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Exact row-major particle alpha prefix"),
        size: prefix_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let total = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Exact particle alpha total"),
        size: 8,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let total_readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Exact particle alpha total readback"),
        size: 8,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let alpha8 = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Exact particle alpha8 binary64 table"),
        contents: crate::gpu_particle_cdf::alpha8_weight_table(),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let empty_thresholds = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Unused prefix build thresholds"),
        contents: &[0; 8],
        usage: wgpu::BufferUsages::STORAGE,
    });
    let empty_selected = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Unused prefix build selection"),
        contents: &[0; 4],
        usage: wgpu::BufferUsages::STORAGE,
    });
    let params = [count as u32, 0, weights.sample_bits, 0];
    let params_bytes = params
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Exact particle prefix parameters"),
        contents: &params_bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Exact particle CDF prefix resources"),
        layout: &pipelines.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: weights.buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: alpha8.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: prefix.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: total.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: empty_thresholds.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: empty_selected.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    });
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-cdf-prefix",
            "render canceled",
        ));
    }
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Build exact particle CDF prefix"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Build exact particle CDF prefix"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.build);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&total, 0, &total_readback, 0, 8);
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    scratch_reservation.track_submission(&submission);
    weights.track_submission(&submission);
    let bytes = map_readback(&context, &total_readback, &submission)?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-cdf-prefix",
            "render canceled",
        ));
    }
    context
        .ensure_healthy()
        .map_err(|message| fail(format!("GPU context failed during prefix build: {message}")))?;
    let total = f64::from_bits(u64::from_le_bytes(bytes.try_into().unwrap()));
    if !total.is_finite() || total < 0.0 {
        return Err(fail("exact prefix total is invalid"));
    }
    Ok(ExactPrefix {
        context,
        width: weights.width,
        height: weights.height,
        sample_bits: weights.sample_bits,
        buffer: prefix,
        total,
        reservation,
    })
}

/// Search a retained exact prefix in parallel. Return only numeric indices.
pub(crate) fn select_parallel(
    prefix: &mut ExactPrefix,
    randoms: &[f64],
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Vec<usize>>> {
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-cdf-prefix",
            "render canceled",
        ));
    }
    if randoms.is_empty() {
        return Ok(Some(Vec::new()));
    }
    if randoms.len() > 131_072 {
        return Err(fail("particle CDF selection count exceeds its limit"));
    }
    if !prefix.total.is_finite() || prefix.total < 0.0 {
        return Err(fail("cached exact prefix total is invalid"));
    }
    if prefix.total == 0.0 {
        return Ok(None);
    }
    let (thresholds_bytes, mapping) =
        crate::gpu_particle_cdf::thresholds_for_randoms(prefix.total, randoms).map_err(fail)?;
    let count = prefix.width as usize * prefix.height as usize;
    let context = prefix.context.clone();
    context
        .ensure_healthy()
        .map_err(|message| fail(format!("GPU context is unhealthy: {message}")))?;
    let pipelines = pipeline(&context)?;
    let device = &context.device;
    let selected_bytes = mapping
        .len()
        .checked_mul(4)
        .ok_or_else(|| fail("index output overflow"))?;
    let threshold_bytes = thresholds_bytes.len();
    for size in [selected_bytes as u64, threshold_bytes as u64] {
        if size > device.limits().max_buffer_size
            || size > device.limits().max_storage_buffer_binding_size
        {
            return Err(fail("parallel CDF query buffers exceed GPU limits"));
        }
    }
    let scratch_bytes = (threshold_bytes + selected_bytes * 2 + 8 + 4 + 2048 + 16) as u64;
    let mut query_reservation =
        GpuContext::reserve_transient(&context, scratch_bytes, "parallel particle CDF query")?;
    let thresholds = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Parallel exact CDF thresholds"),
        contents: &thresholds_bytes,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let selected = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Parallel exact CDF selected indices"),
        size: selected_bytes as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Parallel exact CDF index readback"),
        size: selected_bytes as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let weights = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Unused parallel query alpha"),
        contents: &[0; 4],
        usage: wgpu::BufferUsages::STORAGE,
    });
    let alpha8 = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Unused parallel query alpha8 table"),
        contents: crate::gpu_particle_cdf::alpha8_weight_table(),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let total = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Unused parallel query total"),
        contents: &[0; 8],
        usage: wgpu::BufferUsages::STORAGE,
    });
    let params = [count as u32, mapping.len() as u32, prefix.sample_bits, 0];
    let params_bytes = params
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Parallel exact CDF parameters"),
        contents: &params_bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Parallel exact CDF resources"),
        layout: &pipelines.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: weights.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: alpha8.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: prefix.buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: total.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: thresholds.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: selected.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    });
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-cdf-prefix",
            "render canceled",
        ));
    }
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Parallel exact CDF selection"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Parallel exact CDF selection"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.select);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups((mapping.len() as u32).div_ceil(WORKGROUP_SIZE), 1, 1);
    }
    encoder.copy_buffer_to_buffer(&selected, 0, &readback, 0, selected_bytes as u64);
    let submission = context.queue.submit([encoder.finish()]);
    query_reservation.track_submission(&submission);
    prefix.reservation.track_submission(&submission);
    let bytes = map_readback(&context, &readback, &submission)?;
    context
        .ensure_healthy()
        .map_err(|message| fail(format!("GPU context failed during selection: {message}")))?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-cdf-prefix",
            "render canceled",
        ));
    }
    let mut result = vec![0; mapping.len()];
    for (sorted, original) in mapping.into_iter().enumerate() {
        let index =
            u32::from_le_bytes(bytes[sorted * 4..sorted * 4 + 4].try_into().unwrap()) as usize;
        if index >= count {
            return Err(fail("parallel CDF returned an invalid index"));
        }
        result[original] = index;
    }
    Ok(Some(result))
}

fn map_readback(
    context: &GpuContext,
    buffer: &wgpu::Buffer,
    submission: &wgpu::SubmissionIndex,
) -> Result<Vec<u8>> {
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission.clone()),
            timeout: Some(Duration::from_secs(30)),
        })
        .map_err(|problem| fail(format!("prefix GPU work did not finish: {problem}")))?;
    receiver
        .recv()
        .map_err(|_| fail("prefix readback channel closed"))?
        .map_err(fail)?;
    let bytes = slice
        .get_mapped_range()
        .map_err(|problem| fail(format!("prefix readback map failed: {problem}")))?
        .to_vec();
    buffer.unmap();
    Ok(bytes)
}
