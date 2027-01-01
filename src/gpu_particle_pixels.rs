//! GPU compaction for one-particle-per-eligible-source-pixel emitters.
//!
//! The decoder's packed source samples stay raw. The GPU classifies alpha and
//! compacts eligible row-major pixel indices; only per-workgroup counts and
//! the final bounded index list return to the CPU.

use crate::{
    error,
    gpu_context::{self, GpuContext},
    gpu_media::{AlphaMode, DecodedRaster},
    Result,
};
use std::time::Duration;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
};
use wgpu::util::DeviceExt;

const WORKGROUP_SIZE: u32 = 256;
const MAX_PIXELS: usize = 4 * 1024 * 1024;
const MAX_BIRTHS: usize = crate::particle_core::MAX_BIRTHS_PER_QUERY;
const MAX_WEIGHTED_CACHE_BYTES: u64 = 256 * 1024 * 1024;
const SHADER: &str = include_str!("shaders/particle_eligible_pixels.wgsl");

/// Typed alpha output from the decoder's exact legacy thumbnail operation.
/// Eight-bit values remain integer bytes for exact `byte / 255` CDF weights;
/// 16/32-bit sources are stored as the legacy f32 alpha domain.
pub(crate) struct GpuThumbnailWeights {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) sample_bits: u32,
    pub(crate) buffer: wgpu::Buffer,
    context: Arc<GpuContext>,
    reservation: crate::gpu_context::TransientReservation,
}

struct CachedWeightedSource {
    source_path: String,
    key: String,
    source_width: u32,
    source_height: u32,
    thumbnail: GpuThumbnailWeights,
    prefix: crate::gpu_particle_cdf_prefix::ExactPrefix,
    bytes: u64,
}

static WEIGHTED_SOURCE_CACHE: OnceLock<Mutex<VecDeque<Arc<Mutex<CachedWeightedSource>>>>> =
    OnceLock::new();
static WEIGHTED_CACHE_HITS: AtomicU64 = AtomicU64::new(0);
static WEIGHTED_CACHE_MISSES: AtomicU64 = AtomicU64::new(0);
static WEIGHTED_CACHE_GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, PartialEq)]
pub(crate) enum WeightedSourceCacheLookup {
    Miss,
    Hit(Option<(u32, u32, Vec<usize>)>),
}

impl GpuThumbnailWeights {
    pub(crate) fn context(&self) -> &Arc<GpuContext> {
        &self.context
    }

    pub(crate) fn track_submission(&mut self, submission: &wgpu::SubmissionIndex) {
        self.reservation.track_submission(submission);
    }

    fn reserved_bytes(&self) -> u64 {
        self.reservation.bytes()
    }
}

/// Match `DynamicImage::thumbnail(1920, 1080)` output dimensions without
/// materializing its CPU-side pixels. The raw decode/header limits are checked
/// independently before this helper is called.
pub(crate) fn legacy_thumbnail_dimensions(width: u32, height: u32) -> Option<[u32; 2]> {
    if width == 0 || height == 0 {
        return None;
    }
    if width <= 1920 && height <= 1080 {
        return Some([width, height]);
    }
    let width_ratio = 1920.0f64 / f64::from(width);
    let height_ratio = 1080.0f64 / f64::from(height);
    let ratio = width_ratio.min(height_ratio);
    Some([
        (f64::from(width) * ratio).round().max(1.0) as u32,
        (f64::from(height) * ratio).round().max(1.0) as u32,
    ])
}

struct Pipelines {
    context: Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    classify: wgpu::ComputePipeline,
    scatter: wgpu::ComputePipeline,
    #[cfg(test)]
    pair_divide_probe: wgpu::ComputePipeline,
    build_thumbnail_weights: wgpu::ComputePipeline,
}

static PIPELINES: OnceLock<Mutex<Option<Arc<Pipelines>>>> = OnceLock::new();

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error(
        "PARTICLE_PIXEL_GPU_ERROR",
        "particle-pixels",
        &message.to_string(),
    )
}

fn pipelines(context: Arc<GpuContext>) -> Result<Arc<Pipelines>> {
    let cache = PIPELINES.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("pixel compaction pipeline cache is poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        if !Arc::ptr_eq(&pipeline.context, &context) {
            return Err(error(
                "GPU_CONTEXT_MISMATCH",
                "particle-pixels",
                "pixel compaction pipeline belongs to another GPU context",
            ));
        }
        return Ok(pipeline.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared GPU pipeline lock is poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        if !Arc::ptr_eq(&pipeline.context, &context) {
            return Err(error(
                "GPU_CONTEXT_MISMATCH",
                "particle-pixels",
                "pixel compaction pipeline belongs to another GPU context",
            ));
        }
        return Ok(pipeline.clone());
    }
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Particle eligible-pixel compaction ABI"),
        entries: &[
            storage_entry(0, true),
            storage_entry(1, false),
            storage_entry(2, false),
            storage_entry(3, true),
            storage_entry(4, false),
            storage_entry(6, false),
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(64),
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Particle eligible-pixel pipeline layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Particle eligible-pixel classifier and scatter"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let make = |entry_point| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Particle eligible-pixel compaction"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some(entry_point),
            compilation_options: Default::default(),
            cache: None,
        })
    };
    let result = Arc::new(Pipelines {
        context: context.clone(),
        layout,
        classify: make("classify"),
        scatter: make("scatter"),
        #[cfg(test)]
        pair_divide_probe: make("pair_divide_probe"),
        build_thumbnail_weights: make("build_thumbnail_weights"),
    });
    if let Some(problem) = pollster::block_on(scope.pop()) {
        return Err(fail(problem));
    }
    *cache = Some(result.clone());
    Ok(result)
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

/// Return row-major source pixel indices whose legacy decoded alpha is
/// strictly greater than `threshold`.
pub(crate) fn eligible_indices(
    source: &DecodedRaster,
    threshold: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<usize>> {
    eligible_indices_with_thumbnail(source, threshold, cancelled, None)
}

/// Classify an image source after reproducing the legacy thumbnail operation
/// on the GPU, including the sequential binary64 accumulator used for 32-bit
/// float samples.
pub(crate) fn eligible_thumbnail_indices(
    source: &DecodedRaster,
    threshold: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<usize>> {
    let dimensions = legacy_thumbnail_dimensions(source.width, source.height)
        .ok_or_else(|| fail("source dimensions are invalid"))?;
    if dimensions == [source.width, source.height] {
        return eligible_indices(source, threshold, cancelled);
    }
    if source.sample_bits != 32 {
        ensure_thumbnail_accumulator_fits(
            source.width,
            source.height,
            dimensions[0],
            dimensions[1],
            source.sample_bits,
        )?;
    }
    eligible_indices_with_thumbnail(source, threshold, cancelled, Some(dimensions))
}

/// Produce typed legacy-thumbnail alpha samples on the GPU, then run the exact
/// row-major GPU CDF over that resident buffer. Only selected numeric indices
/// and the scalar total cross back to the CPU.
pub(crate) fn select_weighted_thumbnail_indices(
    source: &DecodedRaster,
    source_path: &str,
    cache_key: &str,
    randoms: &[f64],
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<(u32, u32, Vec<usize>)>> {
    let cache_generation = WEIGHTED_CACHE_GENERATION.load(Ordering::Acquire);
    let mut weights = build_thumbnail_weights(source, cancelled)?;
    let dimensions = [weights.width, weights.height];
    let mut prefix = crate::gpu_particle_cdf_prefix::build_exact_prefix(&mut weights, cancelled)?;
    let selected =
        crate::gpu_particle_cdf_prefix::select_parallel(&mut prefix, randoms, cancelled)?;
    let cache_bytes = weights
        .reserved_bytes()
        .checked_add(prefix.reserved_bytes())
        .ok_or_else(|| fail("weighted cache reservation size overflow"))?;
    if cache_bytes <= MAX_WEIGHTED_CACHE_BYTES {
        insert_weighted_source_cache(
            CachedWeightedSource {
                source_path: source_path.to_owned(),
                key: cache_key.to_owned(),
                source_width: source.width,
                source_height: source.height,
                thumbnail: weights,
                prefix,
                bytes: cache_bytes,
            },
            cache_generation,
        )?;
    }
    Ok(selected.map(|indices| (dimensions[0], dimensions[1], indices)))
}

fn eligible_group_prefixes(counts: &[u32]) -> Result<(usize, Vec<u32>)> {
    let mut total = 0usize;
    let mut prefix = Vec::with_capacity(counts.len());
    for count in counts {
        prefix.push(u32::try_from(total).map_err(|_| fail("eligible index prefix overflow"))?);
        total = total
            .checked_add(*count as usize)
            .ok_or_else(|| fail("eligible pixel count overflow"))?;
    }
    if total > MAX_BIRTHS {
        return Err(fail(format!(
            "One-per-pixel emitter has {total} eligible pixels; the limit is {MAX_BIRTHS} (particle birth limit)"
        )));
    }
    Ok((total, prefix))
}

/// Try the bounded source-identity cache before decoding source pixels.
pub(crate) fn select_cached_weighted_source(
    source_path: &str,
    cache_key: &str,
    source_width: u32,
    source_height: u32,
    randoms: &[f64],
    cancelled: &dyn Fn() -> bool,
) -> Result<WeightedSourceCacheLookup> {
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-pixels",
            "render canceled",
        ));
    }
    let context = gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "particle-pixels", &message))?;
    let cache = WEIGHTED_SOURCE_CACHE.get_or_init(Default::default);
    let entry = {
        let mut entries = cache
            .lock()
            .map_err(|_| fail("weighted source cache is poisoned"))?;
        let Some(index) = entries.iter().position(|entry| {
            entry.lock().is_ok_and(|entry| {
                entry.key == cache_key
                    && entry.source_width == source_width
                    && entry.source_height == source_height
                    && Arc::ptr_eq(entry.thumbnail.context(), &context)
                    && Arc::ptr_eq(entry.prefix.context(), &context)
            })
        }) else {
            entries.retain(|entry| {
                entry
                    .lock()
                    .is_ok_and(|entry| entry.source_path != source_path)
            });
            WEIGHTED_CACHE_MISSES.fetch_add(1, Ordering::Relaxed);
            return Ok(WeightedSourceCacheLookup::Miss);
        };
        let entry = entries.remove(index).expect("located weighted cache entry");
        entries.push_back(entry.clone());
        entry
    };
    let mut entry = entry
        .lock()
        .map_err(|_| fail("weighted cache entry is poisoned"))?;
    WEIGHTED_CACHE_HITS.fetch_add(1, Ordering::Relaxed);
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-pixels",
            "render canceled",
        ));
    }
    let selected =
        crate::gpu_particle_cdf_prefix::select_parallel(&mut entry.prefix, randoms, cancelled)?;
    Ok(WeightedSourceCacheLookup::Hit(selected.map(|indices| {
        (entry.thumbnail.width, entry.thumbnail.height, indices)
    })))
}

#[cfg(test)]
pub(crate) fn weighted_source_cache_stats() -> Result<(u64, u64, u64, usize)> {
    let Some(cache) = WEIGHTED_SOURCE_CACHE.get() else {
        return Ok((
            WEIGHTED_CACHE_HITS.load(Ordering::Relaxed),
            WEIGHTED_CACHE_MISSES.load(Ordering::Relaxed),
            0,
            0,
        ));
    };
    let entries = cache
        .lock()
        .map_err(|_| fail("weighted source cache is poisoned"))?;
    let (bytes, count) = entries
        .iter()
        .filter_map(|entry| entry.lock().ok().map(|entry| entry.bytes))
        .fold((0u64, 0usize), |(bytes, count), entry_bytes| {
            (bytes.saturating_add(entry_bytes), count + 1)
        });
    Ok((
        WEIGHTED_CACHE_HITS.load(Ordering::Relaxed),
        WEIGHTED_CACHE_MISSES.load(Ordering::Relaxed),
        bytes,
        count,
    ))
}

/// Clear retained weighted image-source buffers at project/session teardown.
/// Dropped entries keep their transient reservation until GPU work completes.
pub(crate) fn clear_weighted_source_cache() -> Result<()> {
    let cache = WEIGHTED_SOURCE_CACHE.get_or_init(Default::default);
    let mut entries = cache
        .lock()
        .map_err(|_| fail("weighted source cache is poisoned"))?;
    WEIGHTED_CACHE_GENERATION.fetch_add(1, Ordering::AcqRel);
    let removed = std::mem::take(&mut *entries);
    drop(entries);
    drop(removed);
    Ok(())
}

#[cfg(test)]
pub(crate) fn purge_weighted_source_cache_for_path(source_path: &str) -> Result<()> {
    let cache = WEIGHTED_SOURCE_CACHE.get_or_init(Default::default);
    let mut entries = cache
        .lock()
        .map_err(|_| fail("weighted source cache is poisoned"))?;
    WEIGHTED_CACHE_GENERATION.fetch_add(1, Ordering::AcqRel);
    entries.retain(|entry| {
        entry
            .lock()
            .is_ok_and(|entry| entry.source_path != source_path)
    });
    Ok(())
}

fn insert_weighted_source_cache(
    entry: CachedWeightedSource,
    expected_generation: u64,
) -> Result<()> {
    let cache = WEIGHTED_SOURCE_CACHE.get_or_init(Default::default);
    let mut entries = cache
        .lock()
        .map_err(|_| fail("weighted source cache is poisoned"))?;
    // The generation check and insertion share the purge mutex. A purge is
    // therefore ordered wholly before or after publication.
    let _ = if_weighted_cache_generation_current(expected_generation, || {
        insert_weighted_source_cache_locked(&mut entries, entry)
    });
    Ok(())
}

fn insert_weighted_source_cache_locked(
    entries: &mut VecDeque<Arc<Mutex<CachedWeightedSource>>>,
    entry: CachedWeightedSource,
) {
    if entries.iter().any(|cached| {
        cached.lock().is_ok_and(|cached| {
            cached.key == entry.key
                && cached.source_width == entry.source_width
                && cached.source_height == entry.source_height
                && Arc::ptr_eq(cached.thumbnail.context(), entry.thumbnail.context())
        })
    }) {
        return;
    }
    if entry.bytes > MAX_WEIGHTED_CACHE_BYTES {
        return;
    }
    let mut resident_bytes = entries
        .iter()
        .filter_map(|cached| cached.lock().ok().map(|cached| cached.bytes))
        .sum::<u64>();
    while resident_bytes.saturating_add(entry.bytes) > MAX_WEIGHTED_CACHE_BYTES {
        let Some(evicted) = entries.pop_front() else {
            break;
        };
        let evicted_bytes = evicted.lock().map(|entry| entry.bytes).unwrap_or(0);
        resident_bytes = resident_bytes.saturating_sub(evicted_bytes);
        drop(evicted);
    }
    entries.push_back(Arc::new(Mutex::new(entry)));
}

fn if_weighted_cache_generation_current<T>(
    expected_generation: u64,
    publish: impl FnOnce() -> T,
) -> Option<T> {
    (WEIGHTED_CACHE_GENERATION.load(Ordering::Acquire) == expected_generation).then(publish)
}

/// Rasterize only the source alpha plane into a packed u32 GPU buffer. For
/// 8-bit sources each word contains the legacy thumbnail byte; high-depth
/// sources contain the exact clamped f32 alpha bits used by `media::raster`.
pub(crate) fn build_thumbnail_weights(
    source: &DecodedRaster,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuThumbnailWeights> {
    let [width, height] = legacy_thumbnail_dimensions(source.width, source.height)
        .ok_or_else(|| fail("source dimensions are invalid"))?;
    let source_count = usize::try_from(source.width)
        .ok()
        .and_then(|w| {
            usize::try_from(source.height)
                .ok()
                .and_then(|h| w.checked_mul(h))
        })
        .filter(|count| *count > 0 && *count <= MAX_PIXELS)
        .ok_or_else(|| fail("source pixel count exceeds the supported limit"))?;
    let count = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .filter(|count| *count > 0 && *count <= MAX_PIXELS)
        .ok_or_else(|| fail("thumbnail pixel count exceeds the supported limit"))?;
    if !matches!(source.channels, 1..=4)
        || !matches!(source.sample_bits, 8 | 16 | 32)
        || source.channel_order != crate::gpu_media::ChannelOrder::Native
        || (source.alpha_mode == AlphaMode::Premultiplied && !matches!(source.channels, 2 | 4))
    {
        return Err(fail("source channel or sample format is unsupported"));
    }
    let sample_bytes = (source.sample_bits / 8) as usize;
    let expected_source_bytes = source_count
        .checked_mul(source.channels as usize)
        .and_then(|n| n.checked_mul(sample_bytes))
        .ok_or_else(|| fail("source byte count overflow"))?;
    if source.bytes.len() != expected_source_bytes {
        return Err(fail("packed source bytes do not match dimensions"));
    }
    if source.sample_bits != 32 {
        ensure_thumbnail_accumulator_fits(
            source.width,
            source.height,
            width,
            height,
            source.sample_bits,
        )?;
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-pixels",
            "render canceled",
        ));
    }
    let context = gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "particle-pixels", &message))?;
    let pipelines = pipelines(context.clone())?;
    let groups = (count as u32).div_ceil(WORKGROUP_SIZE);
    let source_padded_len = source
        .bytes
        .len()
        .checked_add(3)
        .ok_or_else(|| fail("source padding overflow"))?
        & !3;
    let weight_bytes = count
        .checked_mul(4)
        .ok_or_else(|| fail("thumbnail weight buffer size overflow"))?;
    let group_bytes = (groups as usize)
        .checked_mul(4)
        .ok_or_else(|| fail("thumbnail validation buffer size overflow"))?;
    let stage_bytes = source_padded_len
        .checked_add(
            count
                .checked_mul(4)
                .ok_or_else(|| fail("thumbnail scratch overflow"))?,
        )
        .and_then(|n| n.checked_add(group_bytes))
        .and_then(|n| n.checked_add(4 + 4 + 64))
        .and_then(|n| n.checked_add(group_bytes))
        .ok_or_else(|| fail("thumbnail working-set overflow"))? as u64;
    let limits = context.device.limits();
    for bytes in [
        source_padded_len as u64,
        weight_bytes as u64,
        (count * 4) as u64,
        group_bytes as u64,
        64,
    ] {
        if bytes > limits.max_buffer_size || bytes > limits.max_storage_buffer_binding_size {
            return Err(fail("thumbnail buffer exceeds GPU limits"));
        }
    }
    let mut weight_reservation = GpuContext::reserve_transient(
        &context,
        weight_bytes as u64,
        "particle typed thumbnail alpha",
    )?;
    let mut stage_reservation = GpuContext::reserve_transient(
        &context,
        stage_bytes,
        "particle thumbnail dispatch scratch",
    )?;
    let device = &context.device;
    let mut source_upload = source.bytes.to_vec();
    source_upload.resize(source_padded_len, 0);
    let source_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Raw particle thumbnail source"),
        contents: &source_upload,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let flags = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Particle thumbnail unused classifier flags"),
        size: weight_bytes as u64,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let group_counts = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle thumbnail validation status"),
        contents: &vec![0u8; group_bytes],
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });
    let offsets = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle thumbnail unused offsets"),
        contents: &[0; 4],
        usage: wgpu::BufferUsages::STORAGE,
    });
    let output = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle thumbnail unused compact output"),
        contents: &[0; 4],
        usage: wgpu::BufferUsages::STORAGE,
    });
    let weights = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Typed legacy thumbnail alpha weights"),
        size: weight_bytes as u64,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let opaque = source.alpha_mode == AlphaMode::Opaque || !matches!(source.channels, 2 | 4);
    let params = [
        width,
        height,
        count as u32,
        match source.sample_bits {
            8 => 8,
            16 => 9,
            _ => 10,
        },
        source.channels,
        source.channels - 1,
        0,
        groups,
        0,
        0,
        0,
        0,
        source.width,
        source.height,
        source.sample_bits,
        opaque as u32,
    ];
    let params_bytes = params
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle thumbnail parameters"),
        contents: &params_bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Particle thumbnail validation readback"),
        size: group_bytes as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Particle typed thumbnail resources"),
        layout: &pipelines.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: source_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: flags.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: group_counts.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: offsets.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: output.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: params_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: weights.as_entire_binding(),
            },
        ],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Build typed particle alpha thumbnail"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Build typed particle alpha thumbnail"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.build_thumbnail_weights);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(groups, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&group_counts, 0, &readback, 0, group_bytes as u64);
    let submission = context.queue.submit([encoder.finish()]);
    weight_reservation.track_submission(&submission);
    stage_reservation.track_submission(&submission);
    let statuses = map_readback(&context, &readback, &submission, group_bytes as u64)?;
    if statuses
        .chunks_exact(4)
        .any(|word| u32::from_le_bytes(word.try_into().unwrap()) != 0)
    {
        return Err(fail("source contains invalid non-finite pixel data"));
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-pixels",
            "render canceled",
        ));
    }
    Ok(GpuThumbnailWeights {
        width,
        height,
        sample_bits: source.sample_bits,
        buffer: weights,
        context,
        reservation: weight_reservation,
    })
}

/// The integer thumbnail shader accumulates raw samples in u32. Check a
/// conservative bound for every destination pixel before dispatch, including
/// the rounding term used by the integer area-average branch.
pub(crate) fn ensure_thumbnail_accumulator_fits(
    source_width: u32,
    source_height: u32,
    output_width: u32,
    output_height: u32,
    sample_bits: u32,
) -> Result<()> {
    if !matches!(sample_bits, 8 | 16)
        || source_width == 0
        || source_height == 0
        || output_width == 0
        || output_height == 0
    {
        return Err(fail(
            "thumbnail accumulator dimensions or format are invalid",
        ));
    }
    let max_span = |source: u32, output: u32| -> u64 {
        let ceil_ratio = u64::from(source).div_ceil(u64::from(output));
        ceil_ratio.saturating_add(1).min(u64::from(source))
    };
    let samples_per_pixel = max_span(source_width, output_width)
        .checked_mul(max_span(source_height, output_height))
        .ok_or_else(|| fail("thumbnail sample footprint overflow"))?;
    let max_sample = if sample_bits == 8 { 255u64 } else { 65_535u64 };
    let bound = samples_per_pixel
        .checked_mul(max_sample)
        .and_then(|sum| sum.checked_add(samples_per_pixel / 2))
        .ok_or_else(|| fail("thumbnail sample accumulator overflow"))?;
    if bound > u64::from(u32::MAX) {
        return Err(fail("thumbnail sample accumulator exceeds GPU u32 range"));
    }
    Ok(())
}

fn eligible_indices_with_thumbnail(
    source: &DecodedRaster,
    threshold: f64,
    cancelled: &dyn Fn() -> bool,
    thumbnail: Option<[u32; 2]>,
) -> Result<Vec<usize>> {
    if !threshold.is_finite() || !(0.0..=1.0).contains(&threshold) {
        return Err(fail("alpha threshold is outside [0,1]"));
    }
    let source_count = usize::try_from(source.width)
        .ok()
        .and_then(|width| {
            usize::try_from(source.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|count| *count > 0 && *count <= MAX_PIXELS)
        .ok_or_else(|| fail("source pixel count exceeds the supported limit"))?;
    let [width, height] = thumbnail.unwrap_or([source.width, source.height]);
    let count = usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|count| *count > 0 && *count <= MAX_PIXELS)
        .ok_or_else(|| fail("thumbnail pixel count exceeds the supported limit"))?;
    if !matches!(source.channels, 1..=4)
        || !matches!(source.sample_bits, 8 | 16 | 32)
        || (source.alpha_mode == AlphaMode::Premultiplied && !matches!(source.channels, 2 | 4))
    {
        return Err(fail("source channel or sample format is unsupported"));
    }
    let bytes_per_sample = (source.sample_bits / 8) as usize;
    let expected_bytes = source_count
        .checked_mul(source.channels as usize)
        .and_then(|samples| samples.checked_mul(bytes_per_sample))
        .ok_or_else(|| fail("source byte count overflow"))?;
    if source.bytes.len() != expected_bytes {
        return Err(fail("packed source bytes do not match dimensions"));
    }
    let opaque = source.alpha_mode == AlphaMode::Opaque || !matches!(source.channels, 2 | 4);
    let alpha_channel = source.channels - 1;
    // `media::raster` compares 8-bit alpha after RGBA8 conversion, but every
    // high-depth input is promoted to clamped f32 first. Preserve those two
    // legacy domains explicitly instead of quantizing 16-bit alpha to bytes.
    let format = if thumbnail.is_some() {
        match source.sample_bits {
            8 => 8,
            16 => 9,
            32 => 10,
            _ => return Err(fail("raw thumbnail sample format is unsupported")),
        }
    } else if opaque {
        if source.sample_bits == 32 {
            4
        } else {
            3
        }
    } else {
        match source.sample_bits {
            8 => 0,
            16 => 5,
            32 => 2,
            _ => unreachable!(),
        }
    };
    let cutoff = if matches!(format, 0 | 8) {
        (0u32..=256)
            .find(|alpha| (*alpha as f64 / 255.0) > threshold)
            .unwrap_or(256)
    } else {
        0
    };
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-pixels",
            "render canceled",
        ));
    }
    let context = gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "particle-pixels", &message))?;
    let pipelines = pipelines(context.clone())?;
    let groups = (count as u32).div_ceil(WORKGROUP_SIZE);
    let output_capacity = MAX_BIRTHS;
    let source_padded_len = source
        .bytes
        .len()
        .checked_add(3)
        .ok_or_else(|| fail("source padding overflow"))?
        & !3;
    let group_bytes = usize::try_from(groups)
        .ok()
        .and_then(|n| n.checked_add(1))
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| fail("group buffer size overflow"))?;
    let output_bytes = output_capacity
        .checked_mul(4)
        .ok_or_else(|| fail("output buffer size overflow"))?;
    let readback_bytes = group_bytes.max(output_bytes);
    let limits = context.device.limits();
    for bytes in [
        source_padded_len,
        count * 4,
        group_bytes,
        groups as usize * 4,
        output_bytes,
        readback_bytes,
        64,
    ] {
        if bytes as u64 > limits.max_buffer_size
            || bytes as u64 > limits.max_storage_buffer_binding_size
        {
            return Err(fail("pixel compaction buffer exceeds GPU limits"));
        }
    }
    let working_bytes = source_padded_len
        .checked_add(count * 4)
        .and_then(|n| n.checked_add(group_bytes))
        .and_then(|n| n.checked_add(groups as usize * 4))
        .and_then(|n| n.checked_add(output_bytes))
        .and_then(|n| n.checked_add(readback_bytes))
        .and_then(|n| n.checked_add(64))
        .and_then(|n| n.checked_add(4))
        .ok_or_else(|| fail("pixel compaction working-set overflow"))?
        as u64;
    let mut reservation = GpuContext::reserve_transient(
        &context,
        working_bytes,
        "particle eligible-pixel compaction",
    )?;

    let device = &context.device;
    let mut source_upload = source.bytes.to_vec();
    source_upload.resize(source_padded_len, 0);
    let source_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Raw particle emitter pixels"),
        contents: &source_upload,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let flags = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Particle emitter eligibility flags"),
        size: (count * 4) as u64,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let initial_group_counts = vec![0u8; group_bytes];
    let group_counts = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle emitter compact group counts"),
        contents: &initial_group_counts,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });
    let offsets = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Particle emitter group output offsets"),
        size: (groups as usize * 4).max(4) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let output = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Particle emitter row-major eligible indices"),
        size: output_bytes as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Particle emitter compact metadata readback"),
        size: readback_bytes as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let threshold_bits = if threshold == 0.0 {
        0.0f64.to_bits()
    } else {
        threshold.to_bits()
    };
    let params = [
        width,
        height,
        count as u32,
        format,
        source.channels,
        if opaque { 0 } else { alpha_channel },
        cutoff,
        groups,
        threshold_bits as u32,
        (threshold_bits >> 32) as u32,
        0,
        0,
        source.width,
        source.height,
        source.sample_bits,
        opaque as u32,
    ];
    let params_bytes = params
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Particle emitter eligibility parameters"),
        contents: &params_bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let thumbnail_dummy = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Unused particle thumbnail weights"),
        contents: &[0; 4],
        usage: wgpu::BufferUsages::STORAGE,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Particle emitter eligibility resources"),
        layout: &pipelines.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: source_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: flags.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: group_counts.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: offsets.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: output.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: params_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: thumbnail_dummy.as_entire_binding(),
            },
        ],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Classify particle emitter pixels"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Classify particle emitter pixels"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.classify);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(groups, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&group_counts, 0, &readback, 0, group_bytes as u64);
    let first_submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&first_submission);
    let compact = map_readback(&context, &readback, &first_submission, group_bytes as u64)?;
    let words = compact
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
        .collect::<Vec<_>>();
    if words[groups as usize] != 0 {
        return Err(fail("source contains invalid non-finite pixel data"));
    }
    let (total, prefix) = eligible_group_prefixes(&words[..groups as usize])?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "particle-pixels",
            "render canceled",
        ));
    }
    if total == 0 {
        return Ok(Vec::new());
    }
    let offset_bytes = prefix
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect::<Vec<_>>();
    context.queue.write_buffer(&offsets, 0, &offset_bytes);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Scatter particle emitter pixel indices"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Scatter particle emitter pixel indices"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.scatter);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(groups, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, (total * 4) as u64);
    let second_submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&second_submission);
    let bytes = map_readback(&context, &readback, &second_submission, (total * 4) as u64)?;
    bytes
        .chunks_exact(4)
        .map(|word| Ok(u32::from_le_bytes(word.try_into().unwrap()) as usize))
        .collect()
}

/// Classify a legacy thumbnail raster without scanning its pixels on the CPU.
/// High-depth thumbnails preserve the f32 alpha values produced by the
/// existing media boundary; byte thumbnails preserve their original alpha
/// bytes so strict threshold decisions remain identical.
#[cfg(test)]
pub(crate) fn eligible_raster(
    raster: &crate::media::Raster,
    threshold: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<usize>> {
    let count = usize::try_from(raster.width)
        .ok()
        .and_then(|width| {
            usize::try_from(raster.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|count| *count > 0 && *count <= MAX_PIXELS)
        .ok_or_else(|| fail("thumbnail pixel count exceeds the supported limit"))?;
    if raster.rgba.len()
        != count
            .checked_mul(4)
            .ok_or_else(|| fail("thumbnail size overflow"))?
    {
        return Err(fail("thumbnail byte pixels do not match dimensions"));
    }
    let (sample_bits, bytes): (u32, Arc<[u8]>) = if let Some(linear) = raster.linear.as_ref() {
        if linear.len() != count {
            return Err(fail("thumbnail linear pixels do not match dimensions"));
        }
        let byte_count = count
            .checked_mul(16)
            .ok_or_else(|| fail("thumbnail linear byte count overflow"))?;
        let mut bytes = Vec::with_capacity(byte_count);
        for pixel in linear {
            for channel in pixel {
                bytes.extend_from_slice(&channel.to_le_bytes());
            }
        }
        (32, Arc::from(bytes))
    } else {
        (8, Arc::from(raster.rgba.as_slice()))
    };
    let source = DecodedRaster {
        source_color: None,
        width: raster.width,
        height: raster.height,
        channels: 4,
        sample_bits,
        transfer_srgb: false,
        source_transfer: 0,
        source_primaries: 0,
        channel_order: crate::gpu_media::ChannelOrder::Native,
        alpha_mode: AlphaMode::Straight,
        bytes,
    };
    eligible_indices(&source, threshold, cancelled)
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
        .map_err(|problem| fail(format!("GPU compaction did not finish: {problem}")))?;
    receiver
        .recv()
        .map_err(|_| fail("GPU compaction map channel closed"))?
        .map_err(fail)?;
    let bytes = slice
        .get_mapped_range()
        .map_err(|problem| fail(format!("GPU compaction map failed: {problem}")))?
        .to_vec();
    buffer.unmap();
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    type Rgb16Image = image::ImageBuffer<image::Rgb<u16>, Vec<u16>>;
    type Rgba16Image = image::ImageBuffer<image::Rgba<u16>, Vec<u16>>;
    type LumaAlpha16Image = image::ImageBuffer<image::LumaA<u16>, Vec<u16>>;

    fn legacy_byte_cutoff(threshold: f64) -> u32 {
        (0u32..=256)
            .find(|alpha| (*alpha as f64 / 255.0) > threshold)
            .unwrap_or(256)
    }

    #[test]
    fn one_per_pixel_sums_all_groups_before_reporting_exact_overage() {
        let per_group = u32::try_from(MAX_BIRTHS / 2 + 1).unwrap();
        assert!(per_group as usize <= MAX_BIRTHS);
        let error = eligible_group_prefixes(&[per_group, per_group, 7]).unwrap_err();
        let expected_total = usize::try_from(per_group).unwrap() * 2 + 7;
        assert_eq!(expected_total, MAX_BIRTHS + 9);
        assert_eq!(error.code, "PARTICLE_PIXEL_GPU_ERROR");
        assert!(error
            .message
            .contains(&format!("{expected_total} eligible pixels")));
        assert!(error.message.contains(&format!("limit is {MAX_BIRTHS}")));
    }

    #[test]
    fn weighted_cache_purge_generation_blocks_in_flight_publication() {
        use std::sync::mpsc;

        clear_weighted_source_cache().unwrap();
        let captured_generation = WEIGHTED_CACHE_GENERATION.load(Ordering::Acquire);
        let (started_tx, started_rx) = mpsc::channel();
        let (resume_tx, resume_rx) = mpsc::channel();
        let builder = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            resume_rx.recv().unwrap();
            let cache = WEIGHTED_SOURCE_CACHE.get_or_init(Default::default);
            let _entries = cache.lock().unwrap();
            let published = std::sync::atomic::AtomicBool::new(false);
            let accepted = if_weighted_cache_generation_current(captured_generation, || {
                published.store(true, Ordering::Release);
            });
            accepted.is_some() && published.load(Ordering::Acquire)
        });

        started_rx.recv().unwrap();
        purge_weighted_source_cache_for_path("/test/in-flight-source").unwrap();
        resume_tx.send(()).unwrap();
        assert!(!builder.join().unwrap());
    }

    #[test]
    fn byte_cutoff_matches_strict_legacy_float_comparison() {
        let mut values = vec![-0.0, 0.0, 0.001, 0.5, 1.0];
        for alpha in 0..=255u32 {
            let boundary = f64::from(alpha) / 255.0;
            values.push(boundary);
            if boundary > 0.0 {
                values.push(f64::from_bits(boundary.to_bits() - 1));
            }
            if boundary < 1.0 {
                values.push(f64::from_bits(boundary.to_bits() + 1));
            }
        }
        for threshold in values {
            let cutoff = legacy_byte_cutoff(threshold);
            for alpha in 0..=255u32 {
                assert_eq!(
                    alpha >= cutoff,
                    alpha as f64 / 255.0 > threshold,
                    "alpha={alpha}, threshold={threshold}"
                );
            }
        }
    }

    #[test]
    fn thumbnail_dimensions_match_pinned_dynamic_image_admission() {
        for (width, height) in [(1920, 1080), (1921, 1080), (2500, 1500), (1200, 1600)] {
            let dynamic = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                width,
                height,
                image::Rgba([0, 0, 0, 0]),
            ));
            assert_eq!(
                legacy_thumbnail_dimensions(width, height),
                Some({
                    let thumb = dynamic.thumbnail(1920, 1080);
                    [thumb.width(), thumb.height()]
                })
            );
        }
        assert_eq!(legacy_thumbnail_dimensions(0, 5), None);
    }

    #[test]
    fn thumbnail_integer_accumulator_bound_covers_admitted_extreme_aspects() {
        assert!(ensure_thumbnail_accumulator_fits(4_000_000, 1, 1920, 1, 16).is_ok());
        assert!(ensure_thumbnail_accumulator_fits(1, 4_000_000, 1, 1080, 16).is_ok());
        assert!(ensure_thumbnail_accumulator_fits(1921, 1081, 1920, 1080, 16).is_ok());
        assert!(ensure_thumbnail_accumulator_fits(0, 1, 1, 1, 16).is_err());
        assert!(ensure_thumbnail_accumulator_fits(1, 1, 1, 1, 32).is_err());
    }

    #[test]
    fn u16_legacy_f32_alpha_conversion_matches_image_crate() {
        let alpha = [0u16, 1, 128, 256, 257, 32767, 32768, 65278, 65534, 65535];
        let image = Rgba16Image::from_raw(
            alpha.len() as u32,
            1,
            alpha
                .iter()
                .flat_map(|value| [u16::MAX, u16::MAX, u16::MAX, *value])
                .collect(),
        )
        .unwrap();
        let decoded = image::DynamicImage::ImageRgba16(image).to_rgba32f();
        for (index, value) in alpha.into_iter().enumerate() {
            let gpu_formula = (value as f32 / u16::MAX as f32).clamp(0.0, 1.0);
            assert_eq!(gpu_formula, decoded.get_pixel(index as u32, 0).0[3]);
        }
    }

    #[test]
    #[ignore = "requires the host GPU adapter; run in the serialized native GPU gate"]
    fn gpu_compaction_reads_rgba16_and_luma_alpha16_alpha_byte_offsets() {
        let alphas = [0u16, 1, 32767, 32768, 65534, 65535];
        let rgba16 = Rgba16Image::from_raw(
            alphas.len() as u32,
            1,
            alphas
                .iter()
                .enumerate()
                .flat_map(|(index, alpha)| [u16::MAX - index as u16, 12_345, 49_152, *alpha])
                .collect(),
        )
        .unwrap();
        let rgba_dynamic = image::DynamicImage::ImageRgba16(rgba16);
        let rgba_decoded = DecodedRaster::from_dynamic_image(&rgba_dynamic, true).unwrap();
        let rgba_expected = rgba_dynamic
            .to_rgba32f()
            .pixels()
            .enumerate()
            .filter_map(|(index, pixel)| (f64::from(pixel.0[3]) > 0.5).then_some(index))
            .collect::<Vec<_>>();
        assert_eq!(
            eligible_indices(&rgba_decoded, 0.5, &|| false).unwrap(),
            rgba_expected,
            "RGBA16 alpha lives at a byte offset twice its sample index"
        );

        let la16 = LumaAlpha16Image::from_raw(
            alphas.len() as u32,
            1,
            alphas
                .iter()
                .enumerate()
                .flat_map(|(index, alpha)| [u16::MAX - index as u16, *alpha])
                .collect(),
        )
        .unwrap();
        let la_dynamic = image::DynamicImage::ImageLumaA16(la16);
        let la_decoded = DecodedRaster::from_dynamic_image(&la_dynamic, true).unwrap();
        let la_expected = la_dynamic
            .to_rgba32f()
            .pixels()
            .enumerate()
            .filter_map(|(index, pixel)| (f64::from(pixel.0[3]) > 0.5).then_some(index))
            .collect::<Vec<_>>();
        assert_eq!(
            eligible_indices(&la_decoded, 0.5, &|| false).unwrap(),
            la_expected,
            "LumaAlpha16 uses the same byte-based u16 alpha lookup"
        );
    }

    #[test]
    #[ignore = "requires the host GPU adapter; run in the serialized native GPU gate"]
    fn gpu_compaction_matches_legacy_rgba8_and_float_alpha_selection() {
        let rgba8 = image::RgbaImage::from_raw(
            9,
            1,
            vec![
                0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 63, 0, 0, 0, 127, 0, 0, 0, 128, 0, 0, 0, 200, 0,
                0, 0, 254, 0, 0, 0, 255, 0, 0, 0, 42,
            ],
        )
        .unwrap();
        let dynamic = image::DynamicImage::ImageRgba8(rgba8);
        let decoded = DecodedRaster::from_dynamic_image(&dynamic, true).unwrap();
        let threshold = 0.5;
        let legacy = dynamic.to_rgba8();
        let expected = legacy
            .pixels()
            .enumerate()
            .filter_map(|(index, pixel)| (pixel.0[3] as f64 / 255.0 > threshold).then_some(index))
            .collect::<Vec<_>>();
        let actual = eligible_indices(&decoded, threshold, &|| false).unwrap();
        assert_eq!(actual, expected);

        let rgba16 = Rgba16Image::from_raw(
            6,
            1,
            vec![
                0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 32767, 0, 0, 0, 32768, 0, 0, 0, 65534, 0, 0, 0,
                65535,
            ],
        )
        .unwrap();
        let dynamic16 = image::DynamicImage::ImageRgba16(rgba16);
        let decoded16 = DecodedRaster::from_dynamic_image(&dynamic16, true).unwrap();
        let legacy16 = dynamic16.to_rgba32f();
        let expected16 = legacy16
            .pixels()
            .enumerate()
            .filter_map(|(index, pixel)| (f64::from(pixel.0[3]) > threshold).then_some(index))
            .collect::<Vec<_>>();
        let actual16 = eligible_indices(&decoded16, threshold, &|| false).unwrap();
        assert_eq!(actual16, expected16);

        let alpha = [0.0f32, 0.01, 0.5, 0.50001, 1.0, -0.1, 1.1];
        let rgba32 = image::Rgba32FImage::from_raw(
            alpha.len() as u32,
            1,
            alpha.into_iter().flat_map(|a| [0.2, 0.3, 0.4, a]).collect(),
        )
        .unwrap();
        let float_dynamic = image::DynamicImage::ImageRgba32F(rgba32);
        let float_decoded = DecodedRaster::from_dynamic_image(&float_dynamic, false).unwrap();
        let expected = alpha
            .iter()
            .enumerate()
            .filter_map(|(index, value)| {
                value
                    .is_finite()
                    .then_some(value.clamp(0.0, 1.0))
                    .filter(|value| *value as f64 > threshold)
                    .map(|_| index)
            })
            .collect::<Vec<_>>();
        let actual = eligible_indices(&float_decoded, threshold, &|| false).unwrap();
        assert_eq!(actual, expected);
    }

    #[test]
    #[ignore = "requires a native GPU adapter; run through the host GPU verifier"]
    fn native_thumbnail_raster_compaction_matches_legacy_alpha_domains() {
        let byte_raster = crate::media::Raster {
            width: 5,
            height: 1,
            rgba: [0u8, 1, 127, 128, 255]
                .into_iter()
                .flat_map(|alpha| [17, 29, 43, alpha])
                .collect(),
            linear: None,
        };
        for threshold in [0.0, 1.0 / 255.0, 0.5, 128.0 / 255.0, 1.0] {
            let expected = [0u8, 1, 127, 128, 255]
                .into_iter()
                .enumerate()
                .filter_map(|(index, alpha)| {
                    (f64::from(alpha) / 255.0 > threshold).then_some(index)
                })
                .collect::<Vec<_>>();
            assert_eq!(
                eligible_raster(&byte_raster, threshold, &|| false).unwrap(),
                expected
            );
        }

        let float_alpha = [0.0f32, f32::from_bits(0x3e00_0001), 0.5, 1.0];
        let float_raster = crate::media::Raster {
            width: 4,
            height: 1,
            rgba: vec![0; 16],
            linear: Some(
                float_alpha
                    .into_iter()
                    .map(|alpha| [0.25, -0.5, 3.0, alpha])
                    .collect(),
            ),
        };
        for threshold in [0.0, 0.5, f64::from(float_alpha[1]), 1.0] {
            let expected = float_alpha
                .iter()
                .enumerate()
                .filter_map(|(index, alpha)| {
                    (f64::from(alpha.clamp(0.0, 1.0)) > threshold).then_some(index)
                })
                .collect::<Vec<_>>();
            assert_eq!(
                eligible_raster(&float_raster, threshold, &|| false).unwrap(),
                expected
            );
        }
    }

    #[test]
    #[ignore = "requires a native GPU adapter; run through the host GPU verifier"]
    fn native_raw_integer_thumbnail_matches_pinned_image_thumbnail() {
        let mut rgba8 = image::RgbaImage::new(1921, 1);
        for x in 0..1921 {
            let alpha = if x % 317 == 0 { 255 } else { (x % 3) as u8 };
            rgba8.put_pixel(x, 0, image::Rgba([13, 29, 47, alpha]));
        }
        let decoded8 = image::DynamicImage::ImageRgba8(rgba8.clone());
        let raw8 = DecodedRaster::from_dynamic_image(&decoded8, false).unwrap();
        let expected8 = decoded8
            .thumbnail(1920, 1080)
            .to_rgba8()
            .pixels()
            .enumerate()
            .filter_map(|(index, pixel)| (f64::from(pixel.0[3]) / 255.0 > 0.5).then_some(index))
            .collect::<Vec<_>>();
        assert_eq!(
            eligible_thumbnail_indices(&raw8, 0.5, &|| false).unwrap(),
            expected8
        );

        let mut rgba16 = Rgba16Image::new(1921, 1);
        for x in 0..1921 {
            let alpha = if x % 317 == 0 {
                u16::MAX
            } else {
                (x % 3) as u16
            };
            rgba16.put_pixel(x, 0, image::Rgba([13, 29, 47, alpha]));
        }
        let decoded16 = image::DynamicImage::ImageRgba16(rgba16);
        let raw16 = DecodedRaster::from_dynamic_image(&decoded16, false).unwrap();
        let expected16 = decoded16
            .thumbnail(1920, 1080)
            .to_rgba32f()
            .pixels()
            .enumerate()
            .filter_map(|(index, pixel)| (f64::from(pixel.0[3]) > 0.5).then_some(index))
            .collect::<Vec<_>>();
        assert_eq!(
            eligible_thumbnail_indices(&raw16, 0.5, &|| false).unwrap(),
            expected16
        );

        let width = 1921;
        let height = 1081;
        let mut rgba = image::RgbaImage::new(width, height);
        for y in 0..height {
            for x in 0..width {
                let alpha = if (x + y * width) % 997 == 0 { 255 } else { 0 };
                rgba.put_pixel(x, y, image::Rgba([0, 0, 0, alpha]));
            }
        }
        let dynamic = image::DynamicImage::ImageRgba8(rgba);
        let decoded = DecodedRaster::from_dynamic_image(&dynamic, false).unwrap();
        let expected = dynamic
            .thumbnail(1920, 1080)
            .to_rgba8()
            .pixels()
            .enumerate()
            .filter_map(|(index, pixel)| (f64::from(pixel.0[3]) / 255.0 > 0.0).then_some(index))
            .collect::<Vec<_>>();
        assert_eq!(
            eligible_thumbnail_indices(&decoded, 0.0, &|| false).unwrap(),
            expected
        );

        let hdr = image::Rgba32FImage::from_fn(31, 17, |x, y| {
            let alpha = if (x + 3 * y) % 11 == 0 { 0.75 } else { 0.125 };
            image::Rgba([1.4, -0.25, 3.0, alpha])
        });
        let dynamic = image::DynamicImage::ImageRgba32F(hdr);
        let decoded = DecodedRaster::from_dynamic_image(&dynamic, false).unwrap();
        let expected = dynamic
            .to_rgba32f()
            .pixels()
            .enumerate()
            .filter_map(|(index, pixel)| (f64::from(pixel.0[3]) > 0.5).then_some(index))
            .collect::<Vec<_>>();
        assert_eq!(
            eligible_thumbnail_indices(&decoded, 0.5, &|| false).unwrap(),
            expected
        );
    }

    #[test]
    #[ignore = "requires a native GPU adapter; run through the host GPU verifier"]
    fn native_opaque_alpha_obeys_strict_threshold_at_one() {
        let byte = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(3, 1, |x, _| {
            image::Rgb([x as u8, 50, 200])
        }));
        let u16 = image::DynamicImage::ImageRgb16(Rgb16Image::from_fn(3, 1, |x, _| {
            image::Rgb([x as u16, 500, 60_000])
        }));
        let float = image::DynamicImage::ImageRgb32F(image::Rgb32FImage::from_fn(3, 1, |x, _| {
            image::Rgb([x as f32, 0.25, -0.5])
        }));
        for image in [byte, u16, float] {
            let decoded = DecodedRaster::from_dynamic_image(&image, false).unwrap();
            assert_eq!(
                eligible_indices(&decoded, 1.0, &|| false).unwrap(),
                Vec::<usize>::new()
            );
            assert_eq!(
                eligible_indices(&decoded, f64::from_bits(1.0f64.to_bits() - 1), &|| false,)
                    .unwrap(),
                vec![0, 1, 2]
            );
        }
    }

    #[test]
    #[ignore = "requires a native GPU adapter; run through the host GPU verifier"]
    fn native_pair_division_matches_f64_and_handles_subnormal_bounds() {
        let context = gpu_context::shared().expect("native GPU context");
        let pipelines = pipelines(context.clone()).unwrap();
        let cases = [
            (1.0f32, 1u32),
            (3.0, 2),
            (1.0, 3),
            (-3.0, 2),
            (f32::MIN_POSITIVE, 3),
            (f32::from_bits(1), 1),
            (f32::from_bits(1), 2),
            (f32::from_bits(3), 2),
            (f32::from_bits(5), 2),
            (f32::MAX, 4_194_304),
            (0.0, 0),
        ];
        let mut source_bytes = Vec::with_capacity(cases.len() * 8);
        for (numerator, divisor) in cases {
            source_bytes.extend_from_slice(&numerator.to_bits().to_le_bytes());
            source_bytes.extend_from_slice(&divisor.to_le_bytes());
        }
        let result_bytes = cases.len() * 4;
        let mut reservation = GpuContext::reserve_transient(
            &context,
            (source_bytes.len() + result_bytes * 2 + 80) as u64,
            "particle Pair64 native arithmetic oracle",
        )
        .unwrap();
        let device = &context.device;
        let source = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Pair64 scalar inputs"),
            contents: &source_bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });
        let results = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Pair64 scalar outputs"),
            size: result_bytes as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let counts = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Pair64 scalar status"),
            contents: &[0; 4],
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
        let offsets = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Pair64 unused offsets"),
            contents: &[0; 4],
            usage: wgpu::BufferUsages::STORAGE,
        });
        let output = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Pair64 unused compact output"),
            contents: &[0; 4],
            usage: wgpu::BufferUsages::STORAGE,
        });
        // The shared explicit pipeline layout includes the thumbnail-weight
        // storage binding used by another entry point in this shader module.
        // Pair64 does not read it, but every bind group must still satisfy the
        // complete layout.
        let thumbnail_dummy = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Pair64 unused thumbnail binding"),
            contents: &[0; 4],
            usage: wgpu::BufferUsages::STORAGE,
        });
        let params = [
            1,
            1,
            cases.len() as u32,
            10,
            1,
            0,
            0,
            1,
            0,
            0,
            0,
            0,
            1,
            1,
            32,
            0,
        ];
        let params_bytes = params
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Pair64 scalar parameters"),
            contents: &params_bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Pair64 scalar oracle resources"),
            layout: &pipelines.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: source.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: results.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: counts.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: offsets.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: output.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: thumbnail_dummy.as_entire_binding(),
                },
            ],
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Pair64 scalar oracle readback"),
            size: (result_bytes + 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Pair64 scalar oracle"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Pair64 scalar oracle"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipelines.pair_divide_probe);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups((cases.len() as u32).div_ceil(WORKGROUP_SIZE), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&results, 0, &readback, 0, result_bytes as u64);
        encoder.copy_buffer_to_buffer(&counts, 0, &readback, result_bytes as u64, 4);
        let submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        let bytes =
            map_readback(&context, &readback, &submission, (result_bytes + 4) as u64).unwrap();
        for (index, (numerator, divisor)) in cases.into_iter().enumerate() {
            let actual = f32::from_bits(u32::from_le_bytes(
                bytes[index * 4..index * 4 + 4].try_into().unwrap(),
            ));
            let expected = if divisor == 0 {
                0.0
            } else {
                (f64::from(numerator) / f64::from(divisor)) as f32
            };
            assert_eq!(actual.to_bits(), expected.to_bits(), "case {index}");
        }
        let status = u32::from_le_bytes(bytes[result_bytes..result_bytes + 4].try_into().unwrap());
        assert_eq!(status, 1, "zero divisor must set the invalid-input status");
    }

    #[test]
    #[ignore = "requires a native GPU adapter; run through the host GPU verifier"]
    fn native_raw_float_thumbnail_matches_pinned_image_thumbnail() {
        let over_cap =
            image::Rgba32FImage::from_pixel(1921, 1081, image::Rgba([0.0, 0.0, 0.0, 1.0]));
        let over_cap = image::DynamicImage::ImageRgba32F(over_cap);
        let over_cap = DecodedRaster::from_dynamic_image(&over_cap, false).unwrap();
        let refusal = eligible_thumbnail_indices(&over_cap, 0.0, &|| false).unwrap_err();
        assert_eq!(refusal.code, "PARTICLE_PIXEL_GPU_ERROR");
        assert!(refusal.message.contains("birth limit"));

        let width = 1921;
        let height = 1081;
        let source = image::Rgba32FImage::from_fn(width, height, |x, y| {
            let alpha = match (x * 7 + y * 13) % 997 {
                0 => 1.25,
                1 => -1.25,
                2 => f32::from_bits(0x0000_0001),
                3 => 0.5,
                4 => -10.0,
                _ => -0.75,
            };
            image::Rgba([1.5, -0.75, x as f32 / width as f32, alpha])
        });
        let dynamic = image::DynamicImage::ImageRgba32F(source);
        let decoded = DecodedRaster::from_dynamic_image(&dynamic, false).unwrap();
        for threshold in [0.0, 0.2, 0.5, f64::from_bits(1.0f64.to_bits() - 1)] {
            let expected = dynamic
                .thumbnail(1920, 1080)
                .to_rgba32f()
                .pixels()
                .enumerate()
                .filter_map(|(index, pixel)| {
                    let alpha = f64::from(pixel.0[3].clamp(0.0, 1.0));
                    (alpha > threshold).then_some(index)
                })
                .collect::<Vec<_>>();
            assert!(
                expected.len() <= MAX_BIRTHS,
                "fixture exceeded the admitted birth count: threshold={threshold}, count={}",
                expected.len()
            );
            assert_eq!(
                eligible_thumbnail_indices(&decoded, threshold, &|| false).unwrap(),
                expected,
                "threshold={threshold}"
            );
        }
    }

    #[test]
    #[ignore = "requires a native GPU adapter; run through the host GPU verifier"]
    fn native_float_thumbnail_preserves_sequential_f64_cancellation_and_threshold_ties() {
        let mut source =
            image::Rgba32FImage::from_fn(5000, 1, |_, _| image::Rgba([0.0, 0.0, 0.0, 0.0]));
        source.put_pixel(0, 0, image::Rgba([0.0, 0.0, 0.0, 1.0e30]));
        source.put_pixel(1, 0, image::Rgba([0.0, 0.0, 0.0, 1.0]));
        source.put_pixel(2, 0, image::Rgba([0.0, 0.0, 0.0, -1.0e30]));
        let dynamic = image::DynamicImage::ImageRgba32F(source);
        let decoded = DecodedRaster::from_dynamic_image(&dynamic, false).unwrap();
        let thumbnail = dynamic.thumbnail(1920, 1080).to_rgba32f();
        let first_alpha = f64::from(thumbnail.get_pixel(0, 0).0[3].clamp(0.0, 1.0));
        let thresholds = [
            f64::from_bits(first_alpha.to_bits().saturating_sub(1)),
            first_alpha,
            f64::from_bits(first_alpha.to_bits().saturating_add(1)),
            0.5,
        ];
        for threshold in thresholds {
            let expected = thumbnail
                .pixels()
                .enumerate()
                .filter_map(|(index, pixel)| {
                    (f64::from(pixel.0[3].clamp(0.0, 1.0)) > threshold).then_some(index)
                })
                .collect::<Vec<_>>();
            assert_eq!(
                eligible_thumbnail_indices(&decoded, threshold, &|| false).unwrap(),
                expected,
                "threshold={threshold}"
            );
        }
    }
}
