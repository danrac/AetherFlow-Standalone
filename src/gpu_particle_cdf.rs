//! Unlinked exact-order GPU prototype for particle alpha-weighted selection.
//!
//! The shader scans alpha samples on the GPU in the legacy row-major order
//! and software-emulates each binary64 addition. The host may read back the
//! final binary64 total to calculate numeric thresholds, then ask the shader
//! for the first cumulative value strictly greater than each sorted threshold.
//! Only the scalar total and selected indices cross back to the CPU.

use crate::{
    error,
    gpu_context::{self, GpuContext},
    Result,
};
use std::{sync::OnceLock, time::Duration};
use wgpu::util::DeviceExt;

const MAX_CDF_PIXELS: usize = 4 * 1024 * 1024;

static ALPHA8_WEIGHT_TABLE: OnceLock<Vec<u8>> = OnceLock::new();
const CDF_WGSL: &str = include_str!("shaders/particle_cdf_exact.wgsl");
struct PipelineBundle {
    bind_group_layout: std::sync::Arc<wgpu::BindGroupLayout>,
    total: std::sync::Arc<wgpu::ComputePipeline>,
    select: std::sync::Arc<wgpu::ComputePipeline>,
}

static PIPELINE: OnceLock<std::sync::Mutex<Option<std::sync::Arc<PipelineBundle>>>> =
    OnceLock::new();

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error(
        "PARTICLE_CDF_GPU_ERROR",
        "particle-cdf",
        &message.to_string(),
    )
}

fn pipeline(context: &GpuContext) -> Result<std::sync::Arc<PipelineBundle>> {
    let cache = PIPELINE.get_or_init(Default::default);
    let mut guard = cache
        .lock()
        .map_err(|_| fail("particle CDF pipeline lock poisoned"))?;
    if let Some(pipeline) = guard.as_ref() {
        return Ok(pipeline.clone());
    }
    let _lock = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared GPU pipeline lock poisoned"))?;
    if let Some(pipeline) = guard.as_ref() {
        return Ok(pipeline.clone());
    }
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = std::sync::Arc::new(device.create_bind_group_layout(
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("Particle alpha CDF ABI"),
            entries: &[
                storage_entry(0, true),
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
                storage_entry(2, true),
                storage_entry(3, false),
                storage_entry(4, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(48),
                    },
                    count: None,
                },
                storage_entry(6, true),
            ],
        },
    ));
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Particle alpha CDF pipeline layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Exact-order particle alpha CDF"),
        source: wgpu::ShaderSource::Wgsl(CDF_WGSL.into()),
    });
    let build = |entry_point| {
        std::sync::Arc::new(
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Exact-order particle alpha CDF"),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            }),
        )
    };
    let built = std::sync::Arc::new(PipelineBundle {
        bind_group_layout: layout,
        total: build("total_exact"),
        select: build("select_exact"),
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

/// Select weighted source pixels without building a CPU-side CDF. `rgba`
/// carries source samples to the GPU unchanged; the GPU reads alpha in
/// row-major order and mirrors the legacy sequential f64 accumulation.
/// Returned entries map to the original random-value order.
#[cfg(test)]
pub(crate) fn select_rgba8(
    width: u32,
    height: u32,
    rgba: &[u8],
    randoms: &[f64],
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Vec<usize>>> {
    let count = validate_count(width, height)?;
    if rgba.len() != count.saturating_mul(4) {
        return Err(fail("RGBA8 source buffer does not match its dimensions"));
    }
    select_source(
        SourceSelection {
            width,
            height,
            mode: 0,
            stride: 4,
            alpha_offset: 3,
            source_bytes: rgba,
            source_frame: None,
            thumbnail_weights: None,
        },
        randoms,
        cancelled,
    )
}

/// Precomposition frames are already resident linear RGBA32F render data;
/// preserve their f32 alpha values and widen each exactly to binary64 in the
/// GPU CDF scan.
pub(crate) fn select_rgba32f(
    width: u32,
    height: u32,
    rgba: &[[f32; 4]],
    randoms: &[f64],
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Vec<usize>>> {
    let count = validate_count(width, height)?;
    if rgba.len() != count {
        return Err(fail("RGBA32F source buffer is invalid"));
    }
    let bytes = rgba
        .iter()
        .flat_map(|pixel| pixel.iter().flat_map(|component| component.to_le_bytes()))
        .collect::<Vec<_>>();
    select_source(
        SourceSelection {
            width,
            height,
            mode: 1,
            stride: 16,
            alpha_offset: 12,
            source_bytes: &bytes,
            source_frame: None,
            thumbnail_weights: None,
        },
        randoms,
        cancelled,
    )
}

/// Select weighted pixels directly from a resident linear RGBA32F frame.
/// Only the exact total and compact selected indices are read back.
pub(crate) fn select_frame(
    frame: &crate::gpu_frame::GpuFrame,
    randoms: &[f64],
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Vec<usize>>> {
    if frame.role() != crate::render::ImageRole::Color {
        return Err(fail("particle precomposition source must be a color frame"));
    }
    validate_count(frame.width(), frame.height())?;
    select_source(
        SourceSelection {
            width: frame.width(),
            height: frame.height(),
            mode: 2,
            stride: 16,
            alpha_offset: 12,
            source_bytes: &[],
            source_frame: Some(frame),
            thumbnail_weights: None,
        },
        randoms,
        cancelled,
    )
}

/// Consume an alpha buffer produced by the typed GPU thumbnail operation.
/// Returned indices address that thumbnail in row-major order.
#[cfg(test)]
pub(crate) fn select_thumbnail_weights(
    weights: &mut crate::gpu_particle_pixels::GpuThumbnailWeights,
    randoms: &[f64],
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Vec<usize>>> {
    let mode = match weights.sample_bits {
        8 => 3,
        16 | 32 => 4,
        _ => return Err(fail("typed thumbnail sample domain is invalid")),
    };
    select_source(
        SourceSelection {
            width: weights.width,
            height: weights.height,
            mode,
            stride: 4,
            alpha_offset: 0,
            source_bytes: &[],
            source_frame: None,
            thumbnail_weights: Some(weights),
        },
        randoms,
        cancelled,
    )
}

fn validate_count(width: u32, height: u32) -> Result<usize> {
    usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .filter(|count| *count > 0 && *count <= MAX_CDF_PIXELS)
        .ok_or_else(|| fail("particle CDF source exceeds its pixel limit"))
}

struct SourceSelection<'a> {
    width: u32,
    height: u32,
    mode: u32,
    stride: u32,
    alpha_offset: u32,
    source_bytes: &'a [u8],
    source_frame: Option<&'a crate::gpu_frame::GpuFrame>,
    thumbnail_weights: Option<&'a mut crate::gpu_particle_pixels::GpuThumbnailWeights>,
}

fn select_source(
    source: SourceSelection<'_>,
    randoms: &[f64],
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Vec<usize>>> {
    let SourceSelection {
        width,
        height,
        mode,
        stride,
        alpha_offset,
        source_bytes,
        source_frame,
        mut thumbnail_weights,
    } = source;
    if randoms.is_empty() {
        return Ok(Some(Vec::new()));
    }
    if randoms.len() > 131_072 {
        return Err(fail("particle CDF selection count exceeds its limit"));
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-cdf",
            "render canceled",
        ));
    }
    let count = validate_count(width, height)?;
    let expected = count
        .checked_mul(stride as usize)
        .ok_or_else(|| fail("particle CDF source size overflow"))?;
    if mode == 2 {
        if source_frame.is_none() || !source_bytes.is_empty() {
            return Err(fail("particle CDF resident source is invalid"));
        }
    } else if mode == 3 || mode == 4 {
        let Some(weights) = thumbnail_weights.as_deref() else {
            return Err(fail("particle typed thumbnail weights are missing"));
        };
        if !source_bytes.is_empty()
            || source_frame.is_some()
            || (mode == 3 && weights.sample_bits != 8)
            || (mode == 4 && !matches!(weights.sample_bits, 16 | 32))
        {
            return Err(fail("particle typed thumbnail source is invalid"));
        }
    } else if source_bytes.len() != expected || source_frame.is_some() {
        return Err(fail("particle CDF source bytes are invalid"));
    }
    let (context, pipelines) = {
        let context = gpu_context::shared()
            .map_err(|message| error("GPU_UNAVAILABLE", "particle-cdf", &message))?;
        let pipeline = pipeline(&context)?;
        (context, pipeline)
    };
    context.ensure_healthy().map_err(|message| {
        fail(format!(
            "GPU context is unhealthy before CDF admission: {message}"
        ))
    })?;
    if let Some(frame) = source_frame {
        if !std::sync::Arc::ptr_eq(&context, &frame.context()) {
            return Err(fail("particle CDF frame belongs to another GPU device"));
        }
    }
    if let Some(weights) = thumbnail_weights.as_deref() {
        if !std::sync::Arc::ptr_eq(&context, weights.context()) {
            return Err(fail(
                "particle thumbnail buffer belongs to another GPU device",
            ));
        }
    }
    let source_words = source_bytes
        .chunks(4)
        .map(|chunk| {
            let mut word = [0u8; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            u32::from_le_bytes(word)
        })
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let result_bytes = (3usize + randoms.len())
        .checked_mul(4)
        .ok_or_else(|| fail("particle CDF result size overflow"))?;
    let threshold_bytes_len = randoms
        .len()
        .checked_mul(8)
        .ok_or_else(|| fail("particle CDF threshold size overflow"))?;
    let limits = context.device.limits();
    let source_binding_bytes = source_words.len().max(4) as u64;
    if source_binding_bytes > limits.max_storage_buffer_binding_size
        || result_bytes as u64 > limits.max_storage_buffer_binding_size
        || threshold_bytes_len as u64 > limits.max_storage_buffer_binding_size
        || source_binding_bytes > limits.max_buffer_size
        || result_bytes as u64 > limits.max_buffer_size
        || threshold_bytes_len as u64 > limits.max_buffer_size
    {
        return Err(fail("particle CDF buffers exceed GPU limits"));
    }
    let bytes = (source_binding_bytes as usize)
        .checked_add(alpha8_weight_table().len())
        .and_then(|n| n.checked_add(result_bytes))
        .and_then(|n| n.checked_add(threshold_bytes_len.max(8)))
        .and_then(|n| n.checked_add(12 + randoms.len() * 4))
        .and_then(|n| n.checked_add(48 + 64 + 4))
        .ok_or_else(|| fail("particle CDF working set overflow"))? as u64;
    let mut reservation =
        GpuContext::reserve_transient(&context, bytes, "particle alpha CDF buffers")?;
    let device = &context.device;
    let source_contents = if source_words.is_empty() {
        vec![0u8; 4]
    } else {
        source_words
    };
    let source = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle CDF source samples"),
        contents: &source_contents,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let weights = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle CDF exact alpha8 weights"),
        contents: alpha8_weight_table(),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let initial_thresholds = vec![0u8; threshold_bytes_len.max(8)];
    let thresholds = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle CDF threshold words"),
        contents: &initial_thresholds,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    });
    let result_bytes = result_bytes as u64;
    let results = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle CDF compact results"),
        contents: &vec![0; result_bytes as usize],
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });
    let dummy_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Particle CDF unused texture binding"),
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
    let dummy_view = dummy_texture.create_view(&Default::default());
    let resident_view = source_frame.map(|frame| frame.texture().create_view(&Default::default()));
    let texture_view = resident_view.as_ref().unwrap_or(&dummy_view);
    let dummy_thumbnail = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle CDF unused typed-thumbnail binding"),
        contents: &[0; 4],
        usage: wgpu::BufferUsages::STORAGE,
    });
    let thumbnail_buffer = thumbnail_weights
        .as_deref()
        .map(|weights| &weights.buffer)
        .unwrap_or(&dummy_thumbnail);
    let params = [
        width,
        height,
        count as u32,
        mode,
        stride,
        alpha_offset,
        0,
        0,
        randoms.len() as u32,
        0,
        0,
        0,
    ];
    let params_bytes = params
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle CDF parameters"),
        contents: &params_bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Particle CDF resources"),
        layout: &pipelines.bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: source.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: weights.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: results.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: thresholds.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: params_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: thumbnail_buffer.as_entire_binding(),
            },
        ],
    });
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-cdf",
            "render canceled",
        ));
    }
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Particle CDF exact total scan"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Particle CDF exact total scan"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.total);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    let total_readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Particle CDF total readback"),
        size: 12,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_buffer_to_buffer(&results, 0, &total_readback, 0, 12);
    let mut submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    if let Some(weights) = thumbnail_weights.as_mut() {
        weights.track_submission(&submission);
    }
    let total_words = map_readback(&context, &total_readback, &submission, 12)?;
    context.ensure_healthy().map_err(|message| {
        fail(format!(
            "GPU context failed during CDF total scan: {message}"
        ))
    })?;
    let invalid = u32::from_le_bytes(total_words[8..12].try_into().unwrap());
    if invalid != 0 {
        return Err(fail("particle CDF source alpha is invalid"));
    }
    let total = f64::from_bits(u64::from_le_bytes(total_words[..8].try_into().unwrap()));
    if !total.is_finite() || total < 0.0 {
        return Err(fail("particle CDF total is invalid"));
    }
    if total == 0.0 {
        return Ok(None);
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-cdf",
            "render canceled",
        ));
    }
    let (threshold_bytes, mapping) = thresholds_for_randoms(total, randoms).map_err(fail)?;
    context.queue.write_buffer(&thresholds, 0, &threshold_bytes);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Particle CDF exact selection scan"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Particle CDF exact selection scan"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.select);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    let index_readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Particle CDF index readback"),
        size: randoms.len() as u64 * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_buffer_to_buffer(&results, 12, &index_readback, 0, randoms.len() as u64 * 4);
    submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    if let Some(weights) = thumbnail_weights.as_mut() {
        weights.track_submission(&submission);
    }
    let selected = map_readback(
        &context,
        &index_readback,
        &submission,
        randoms.len() as u64 * 4,
    )?;
    context.ensure_healthy().map_err(|message| {
        fail(format!(
            "GPU context failed during CDF selection scan: {message}"
        ))
    })?;
    let mut result = vec![0; mapping.len()];
    for (sorted_index, original_index) in mapping.into_iter().enumerate() {
        let selected_index = u32::from_le_bytes(
            selected[sorted_index * 4..sorted_index * 4 + 4]
                .try_into()
                .unwrap(),
        ) as usize;
        if selected_index >= count {
            return Err(fail("particle CDF returned an invalid source index"));
        }
        result[original_index] = selected_index;
    }
    Ok(Some(result))
}

fn map_readback(
    context: &GpuContext,
    buffer: &wgpu::Buffer,
    submission: &wgpu::SubmissionIndex,
    size: u64,
) -> Result<Vec<u8>> {
    let slice = buffer.slice(..size);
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
        .map_err(|problem| fail(format!("particle CDF GPU work did not finish: {problem}")))?;
    receiver
        .recv()
        .map_err(|_| fail("particle CDF readback channel closed"))?
        .map_err(fail)?;
    let bytes = slice
        .get_mapped_range()
        .map_err(|problem| fail(format!("particle CDF map failed: {problem}")))?
        .to_vec();
    buffer.unmap();
    Ok(bytes)
}

/// Straightforward independent oracle for tests and CPU-only reference
/// validation. Production particle routes use the GPU selectors above.
pub(crate) fn select_cpu_reference(
    weights: &[f64],
    randoms: &[f64],
) -> std::result::Result<Option<Vec<usize>>, &'static str> {
    if weights.is_empty()
        || weights
            .iter()
            .any(|weight| !weight.is_finite() || !(0.0..=1.0).contains(weight))
        || randoms
            .iter()
            .any(|random| !random.is_finite() || !(0.0..1.0).contains(random))
    {
        return Err("invalid alpha CDF input");
    }
    let mut total = 0.0f64;
    for weight in weights {
        total += *weight;
    }
    if total == 0.0 {
        return Ok(None);
    }
    let mut selected = Vec::with_capacity(randoms.len());
    for random in randoms {
        let threshold = *random * total;
        let mut cumulative = 0.0f64;
        let mut chosen = None;
        for (index, weight) in weights.iter().enumerate() {
            cumulative += *weight;
            if cumulative > threshold {
                chosen = Some(index);
                break;
            }
        }
        selected.push(chosen.unwrap_or(weights.len() - 1));
    }
    Ok(Some(selected))
}

/// Little-endian `{lo, hi}` binary64 words for all `f64(byte) / 255.0` values.
/// This is constant-sized numeric metadata; no source pixel is examined here.
pub(crate) fn alpha8_weight_table() -> &'static [u8] {
    ALPHA8_WEIGHT_TABLE.get_or_init(|| {
        let mut bytes = Vec::with_capacity(256 * 8);
        for alpha in 0..=255u8 {
            bytes.extend_from_slice(&(f64::from(alpha) / 255.0).to_bits().to_le_bytes());
        }
        bytes
    })
}

/// Build sorted threshold words after reading back the exact GPU total. The
/// returned order maps back to caller particle order; particle IDs and random
/// generation remain CPU numeric bookkeeping as in the existing emitter.
pub(crate) fn thresholds_for_randoms(
    total: f64,
    randoms: &[f64],
) -> std::result::Result<(Vec<u8>, Vec<usize>), &'static str> {
    if !total.is_finite()
        || total <= 0.0
        || randoms
            .iter()
            .any(|r| !r.is_finite() || !(0.0..1.0).contains(r))
    {
        return Err("particle CDF total or threshold is invalid");
    }
    let mut ordered = randoms
        .iter()
        .enumerate()
        .map(|(index, random)| (random * total, index))
        .collect::<Vec<_>>();
    if ordered.iter().any(|(threshold, _)| !threshold.is_finite()) {
        return Err("particle CDF threshold overflowed");
    }
    ordered.sort_by(|left, right| left.0.total_cmp(&right.0).then(left.1.cmp(&right.1)));
    let mut words = Vec::with_capacity(ordered.len() * 8);
    let mut original_indices = Vec::with_capacity(ordered.len());
    for (threshold, index) in ordered {
        words.extend_from_slice(&threshold.to_bits().to_le_bytes());
        original_indices.push(index);
    }
    Ok((words, original_indices))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(test)]
struct Pair64 {
    lo: u32,
    hi: u32,
}

#[cfg(test)]
impl Pair64 {
    fn from_bits(bits: u64) -> Self {
        Self {
            lo: bits as u32,
            hi: (bits >> 32) as u32,
        }
    }

    fn to_bits(self) -> u64 {
        u64::from(self.lo) | (u64::from(self.hi) << 32)
    }

    fn exponent(self) -> u32 {
        (self.hi >> 20) & 2047
    }

    fn significand(self) -> Self {
        Self {
            lo: self.lo,
            hi: (self.hi & 1_048_575) | 1_048_576,
        }
    }

    fn is_zero(self) -> bool {
        self.lo | self.hi == 0
    }

    fn shift_right_jam(self, shift: u32) -> Self {
        if shift == 0 {
            return self;
        }
        let (mut result, lost) = if shift < 32 {
            let mask = (1u32 << shift) - 1;
            (
                Self {
                    lo: (self.lo >> shift) | (self.hi << (32 - shift)),
                    hi: self.hi >> shift,
                },
                self.lo & mask != 0,
            )
        } else if shift == 32 {
            (Self { lo: self.hi, hi: 0 }, self.lo != 0)
        } else if shift < 64 {
            let high_shift = shift - 32;
            let mask = (1u32 << high_shift) - 1;
            (
                Self {
                    lo: self.hi >> high_shift,
                    hi: 0,
                },
                self.lo != 0 || self.hi & mask != 0,
            )
        } else {
            (Self { lo: 0, hi: 0 }, !self.is_zero())
        };
        if lost {
            result.lo |= 1;
        }
        result
    }

    fn add_positive(self, rhs: Self) -> Self {
        if self.is_zero() {
            return rhs;
        }
        if rhs.is_zero() {
            return self;
        }
        let (mut a, mut b) = (self, rhs);
        if (a.exponent(), a.hi, a.lo) < (b.exponent(), b.hi, b.lo) {
            std::mem::swap(&mut a, &mut b);
        }
        let exp_a = a.exponent();
        let exp_b = b.exponent();
        let sig_a = a.significand();
        let sig_b = b.significand();
        let ext_a = Self {
            lo: sig_a.lo << 3,
            hi: (sig_a.hi << 3) | (sig_a.lo >> 29),
        };
        let ext_b = Self {
            lo: sig_b.lo << 3,
            hi: (sig_b.hi << 3) | (sig_b.lo >> 29),
        }
        .shift_right_jam(exp_a - exp_b);
        let low = ext_a.lo.wrapping_add(ext_b.lo);
        let carry = u32::from(low < ext_a.lo);
        let mut sum = Self {
            lo: low,
            hi: ext_a.hi.wrapping_add(ext_b.hi).wrapping_add(carry),
        };
        let mut exponent = exp_a;
        if sum.hi & 16_777_216 != 0 {
            sum = sum.shift_right_jam(1);
            exponent += 1;
        }
        let mut significand = Self {
            lo: (sum.lo >> 3) | (sum.hi << 29),
            hi: sum.hi >> 3,
        };
        let round_bits = sum.lo & 7;
        if round_bits > 4 || (round_bits == 4 && significand.lo & 1 != 0) {
            let low = significand.lo.wrapping_add(1);
            let carry = u32::from(low == 0);
            significand.lo = low;
            significand.hi = significand.hi.wrapping_add(carry);
        }
        if significand.hi >= 2_097_152 {
            significand = significand.shift_right_jam(1);
            exponent += 1;
        }
        Self {
            lo: significand.lo,
            hi: (exponent << 20) | (significand.hi & 1_048_575),
        }
    }

    fn from_f32(value: f32) -> Self {
        let bits = value.to_bits();
        let sign = bits >> 31;
        let exponent = (bits >> 23) & 255;
        let mut fraction = bits & 8_388_607;
        if exponent == 0 && fraction == 0 {
            return Self { lo: 0, hi: 0 };
        }
        let double_exponent = if exponent != 0 {
            exponent + 896
        } else {
            let highest = 31 - fraction.leading_zeros();
            fraction <<= 23 - highest;
            highest + 874
        };
        // The normalized bit at position 23 is implicit in an IEEE binary64
        // significand. Keep only the 23 payload bits before shifting them
        // into the 52-bit fraction; otherwise the hidden bit leaks into the
        // exponent for subnormal f32 inputs.
        fraction &= 8_388_607;
        Self {
            lo: fraction << 29,
            hi: (sign << 31) | (double_exponent << 20) | (fraction >> 3),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        gpu_frame::GpuFrame,
        render::{Image, ImageRole},
    };
    use std::sync::Arc;

    #[test]
    fn software_binary64_add_matches_sequential_ieee_for_byte_alpha() {
        let patterns: [&[u8]; 3] = [
            &[255, 0, 1, 127, 128, 254, 2, 17, 231],
            &[1; 4096],
            &[255, 1, 255, 2, 254, 3, 253, 4, 252, 5, 251, 6, 250],
        ];
        for values in patterns {
            let mut expected = 0.0f64;
            let mut actual = Pair64 { lo: 0, hi: 0 };
            for alpha in values {
                let weight = f64::from(*alpha) / 255.0;
                expected += weight;
                let bits = weight.to_bits();
                actual = actual.add_positive(Pair64::from_bits(bits));
                assert_eq!(actual.to_bits(), expected.to_bits());
            }
        }
    }

    #[test]
    fn f32_widening_matches_ieee_binary64_for_normal_and_subnormal_values() {
        for value in [
            0.0,
            f32::from_bits(1),
            f32::from_bits(0x007f_ffff),
            0.1,
            0.5,
            1.0,
        ] {
            assert_eq!(
                Pair64::from_f32(value).to_bits(),
                f64::from(value).to_bits()
            );
        }
    }

    #[test]
    fn thresholds_preserve_legacy_multiply_and_strict_sorted_mapping() {
        let randoms = [0.75, 0.0, 0.25, f64::from_bits(0x3fe0_0000_0000_0001)];
        let (bytes, mapping) = thresholds_for_randoms(31.0, &randoms).unwrap();
        assert_eq!(mapping, [1, 2, 3, 0]);
        let decoded = bytes
            .chunks_exact(8)
            .map(|pair| f64::from_bits(u64::from_le_bytes(pair.try_into().unwrap())))
            .collect::<Vec<_>>();
        assert_eq!(decoded, [0.0, 31.0 * 0.25, 31.0 * randoms[3], 31.0 * 0.75]);
    }

    #[test]
    fn cpu_oracle_keeps_strict_boundary_semantics_and_zero_total() {
        let weights = [64.0 / 255.0, 128.0 / 255.0, 63.0 / 255.0, 0.0];
        let randoms = [
            0.0,
            (64.0 / 255.0) - f64::EPSILON,
            64.0 / 255.0,
            192.0 / 255.0,
        ];
        assert_eq!(
            select_cpu_reference(&weights, &randoms).unwrap(),
            Some(vec![0, 0, 1, 2])
        );
        assert_eq!(select_cpu_reference(&[0.0, 0.0], &[0.5]).unwrap(), None);
    }

    #[test]
    fn alpha8_table_is_exact_constant_sized_metadata() {
        let table = alpha8_weight_table();
        assert_eq!(table.len(), 256 * 8);
        for alpha in 0..=255usize {
            let bits = u64::from_le_bytes(table[alpha * 8..alpha * 8 + 8].try_into().unwrap());
            assert_eq!(bits, (alpha as f64 / 255.0).to_bits());
        }
        assert_eq!(MAX_CDF_PIXELS, 4 * 1024 * 1024);
    }

    #[test]
    #[ignore = "requires the native Metal/D3D12 GPU validation runner"]
    fn native_cdf_matches_exact_order_for_byte_float_and_resident_sources() {
        let cancelled = || false;
        let rgba8 = [0, 0, 0, 64, 0, 0, 0, 128, 0, 0, 0, 63, 0, 0, 0, 0];
        let randoms = [
            0.0,
            (64.0 / 255.0) - f64::EPSILON,
            64.0 / 255.0,
            192.0 / 255.0,
        ];
        let byte_selected = select_rgba8(4, 1, &rgba8, &randoms, &cancelled)
            .unwrap()
            .unwrap();
        assert_eq!(byte_selected, [0, 0, 1, 2]);

        let rgba32f = [
            [0.0, 0.0, 0.0, 0.25],
            [0.0, 0.0, 0.0, 0.5],
            [0.0, 0.0, 0.0, 0.25],
            [0.0, 0.0, 0.0, 0.0],
        ];
        assert_eq!(
            select_rgba32f(4, 1, &rgba32f, &[0.0, 0.25, 0.75], &cancelled)
                .unwrap()
                .unwrap(),
            [0, 1, 2]
        );

        let image = Image {
            role: ImageRole::Color,
            width: 4,
            height: 1,
            time: crate::document::Time::new(0, 1).unwrap(),
            pixels: rgba32f.to_vec(),
        };
        let frame = GpuFrame::upload_image(&image, 32, true).unwrap();
        assert_eq!(
            select_frame(&frame, &[0.0, 0.25, 0.75], &cancelled)
                .unwrap()
                .unwrap(),
            [0, 1, 2]
        );
        let context = frame.context();
        for invalid_alpha in [f32::NAN, 1.01] {
            let texture = crate::gpu_frame::create_frame_texture(
                &context,
                1,
                1,
                "Invalid particle CDF alpha test",
            );
            let rgba = [0.0f32, 0.0, 0.0, invalid_alpha]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>();
            context.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba,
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
            let invalid_frame = GpuFrame::from_texture(
                context.clone(),
                Arc::new(texture),
                1,
                1,
                crate::document::Time::new(0, 1).unwrap(),
                ImageRole::Color,
                32,
                true,
            )
            .unwrap();
            assert!(select_frame(&invalid_frame, &[0.5], &cancelled).is_err());
        }
        assert_eq!(
            select_rgba8(2, 1, &[0, 0, 0, 0, 0, 0, 0, 0], &[0.5], &cancelled).unwrap(),
            None
        );
        assert!(select_rgba32f(1, 1, &[[0.0, 0.0, 0.0, f32::NAN]], &[0.5], &cancelled,).is_err());
        assert!(select_rgba32f(1, 1, &[[0.0, 0.0, 0.0, 1.01]], &[0.5], &cancelled,).is_err());
        assert!(Arc::ptr_eq(
            &frame.context(),
            &gpu_context::shared().unwrap()
        ));
    }

    #[test]
    #[ignore = "requires the native Metal/D3D12 GPU validation runner"]
    fn native_exact_prefix_parallel_lookup_matches_serial_selector() {
        let cancelled = || false;
        let byte_source = crate::gpu_media::DecodedRaster {
            source_color: None,
            width: 7,
            height: 1,
            channels: 4,
            sample_bits: 8,
            transfer_srgb: false,
            source_transfer: 0,
            source_primaries: 0,
            channel_order: crate::gpu_media::ChannelOrder::Native,
            alpha_mode: crate::gpu_media::AlphaMode::Straight,
            bytes: Arc::from(
                [64u8, 128, 63, 0, 255, 1, 128]
                    .into_iter()
                    .flat_map(|alpha| [7, 19, 31, alpha])
                    .collect::<Vec<_>>(),
            ),
        };
        let mut byte_weights =
            crate::gpu_particle_pixels::build_thumbnail_weights(&byte_source, &cancelled).unwrap();
        let byte_randoms = [
            0.0,
            (64.0 / 255.0) - f64::EPSILON,
            64.0 / 255.0,
            64.0 / 255.0,
            0.5,
            0.875,
            f64::from_bits(0x3fef_ffff_ffff_ffff),
        ];
        let byte_reference = select_cpu_reference(
            &[
                64.0 / 255.0,
                128.0 / 255.0,
                63.0 / 255.0,
                0.0,
                1.0,
                1.0 / 255.0,
                128.0 / 255.0,
            ],
            &byte_randoms,
        )
        .unwrap()
        .unwrap();
        let serial = select_thumbnail_weights(&mut byte_weights, &byte_randoms, &cancelled)
            .unwrap()
            .unwrap();
        assert_eq!(serial, byte_reference);
        let mut prefix =
            crate::gpu_particle_cdf_prefix::build_exact_prefix(&mut byte_weights, &cancelled)
                .unwrap();
        assert_eq!(prefix.dimensions(), (7, 1));
        assert!(prefix.total() > 0.0);
        assert_eq!(
            crate::gpu_particle_cdf_prefix::select_parallel(
                &mut prefix,
                &byte_randoms,
                &cancelled,
            )
            .unwrap()
            .unwrap(),
            serial
        );

        let float_alpha = [0.0f32, f32::from_bits(1), 0.25, 0.5, 0.25, 0.0, 1.0];
        let float_source = crate::gpu_media::DecodedRaster {
            source_color: None,
            width: float_alpha.len() as u32,
            height: 1,
            channels: 4,
            sample_bits: 32,
            transfer_srgb: false,
            source_transfer: 0,
            source_primaries: 0,
            channel_order: crate::gpu_media::ChannelOrder::Native,
            alpha_mode: crate::gpu_media::AlphaMode::Straight,
            bytes: Arc::from(
                float_alpha
                    .into_iter()
                    .flat_map(|alpha| [0.0f32, 0.0, 0.0, alpha])
                    .flat_map(f32::to_le_bytes)
                    .collect::<Vec<_>>(),
            ),
        };
        let mut float_weights =
            crate::gpu_particle_pixels::build_thumbnail_weights(&float_source, &cancelled).unwrap();
        let float_randoms = [0.0, 0.1, 0.25, 0.5, 0.75, 0.9999999999999999];
        let float_reference = select_cpu_reference(
            &float_alpha
                .iter()
                .map(|alpha| f64::from(alpha.clamp(0.0, 1.0)))
                .collect::<Vec<_>>(),
            &float_randoms,
        )
        .unwrap()
        .unwrap();
        let serial = select_thumbnail_weights(&mut float_weights, &float_randoms, &cancelled)
            .unwrap()
            .unwrap();
        assert_eq!(serial, float_reference);
        let mut prefix =
            crate::gpu_particle_cdf_prefix::build_exact_prefix(&mut float_weights, &cancelled)
                .unwrap();
        assert_eq!(
            crate::gpu_particle_cdf_prefix::select_parallel(
                &mut prefix,
                &float_randoms,
                &cancelled,
            )
            .unwrap()
            .unwrap(),
            serial
        );

        let zero_source = crate::gpu_media::DecodedRaster {
            source_color: None,
            width: 2,
            height: 1,
            channels: 4,
            sample_bits: 8,
            transfer_srgb: false,
            source_transfer: 0,
            source_primaries: 0,
            channel_order: crate::gpu_media::ChannelOrder::Native,
            alpha_mode: crate::gpu_media::AlphaMode::Straight,
            bytes: Arc::from([3u8, 5, 7, 0, 11, 13, 17, 0]),
        };
        let mut zero_weights =
            crate::gpu_particle_pixels::build_thumbnail_weights(&zero_source, &cancelled).unwrap();
        let mut zero_prefix =
            crate::gpu_particle_cdf_prefix::build_exact_prefix(&mut zero_weights, &cancelled)
                .unwrap();
        assert_eq!(zero_prefix.total(), 0.0);
        assert_eq!(
            crate::gpu_particle_cdf_prefix::select_parallel(
                &mut zero_prefix,
                &[0.0, 0.5],
                &cancelled,
            )
            .unwrap(),
            None
        );
    }
}
