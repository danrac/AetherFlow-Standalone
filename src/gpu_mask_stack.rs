//! Ordered layer-mask processing over the packed GPU pages in `gpu_mask_pages`.
use crate::{
    document::Shape,
    error,
    gpu_context::GpuContext,
    gpu_frame::{create_frame_texture, GpuFrame},
    gpu_mask_pages::{rasterize_shape, GpuMaskPages, MaskPageLayout, PrefixAxis},
    vector_coverage, Result,
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::Duration,
};
use wgpu::util::DeviceExt;

const MAP_WGSL: &str = include_str!("shaders/vector_mask_map.wgsl");
const COMBINE_WGSL: &str = include_str!("shaders/vector_mask_combine.wgsl");
const DOWNSAMPLE_WGSL: &str = include_str!("shaders/vector_mask_downsample.wgsl");
const COVERAGE_DOWNSAMPLE_WGSL: &str = include_str!("shaders/vector_mask_coverage_downsample.wgsl");
const APPLY_COVERAGE_WGSL: &str = include_str!("shaders/vector_mask_apply_coverage.wgsl");
static MAP_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static COMBINE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static DOWNSAMPLE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static COVERAGE_DOWNSAMPLE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static APPLY_COVERAGE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
const MASK_COVERAGE_CACHE_MAX_BYTES: u64 = 64 * 1024 * 1024;
const MASK_COVERAGE_CACHE_MAX_ENTRIES: usize = 64;
const MASK_COVERAGE_CACHE_MAX_KEY_BYTES: usize = 8 * 1024 * 1024;
const FILTERED_MASK_CACHE_MAX_BYTES: u64 = 128 * 1024 * 1024;
const FILTERED_MASK_CACHE_MAX_ENTRIES: usize = 32;
const FILTERED_MASK_CACHE_MAX_KEY_BYTES: usize = 8 * 1024 * 1024;

struct GpuMaskCoverage {
    context: Arc<GpuContext>,
    texture: Arc<wgpu::Texture>,
    _logical_texture: Arc<crate::gpu_context::LogicalTextureLease>,
    reservation: Mutex<crate::gpu_context::TransientReservation>,
    width: u32,
    height: u32,
    bytes: u64,
}

impl GpuMaskCoverage {
    fn track_submission(&self, submission: &wgpu::SubmissionIndex) -> Result<()> {
        self.reservation
            .lock()
            .map_err(|_| fail("mask coverage reservation lock poisoned"))?
            .track_submission(submission);
        // The wrapper may be evicted while submitted work still references
        // this texture. Retain the logical lease through queue completion.
        let lease = self._logical_texture.clone();
        self.context
            .queue
            .on_submitted_work_done(move || drop(lease));
        Ok(())
    }
}

#[derive(Default)]
struct MaskCoverageCache {
    entries: HashMap<Vec<u8>, MaskCoverageEntry>,
    lru: VecDeque<Vec<u8>>,
    bytes: u64,
    key_bytes: usize,
}

struct MaskCoverageEntry {
    coverage: Arc<GpuMaskCoverage>,
    key_bytes: usize,
}

#[derive(Default)]
struct FilteredMaskCache {
    entries: HashMap<Vec<u8>, FilteredMaskCacheEntry>,
    lru: VecDeque<Vec<u8>>,
    bytes: u64,
    key_bytes: usize,
}

struct FilteredMaskCacheEntry {
    mask: Arc<GpuMaskPages>,
    key_bytes: usize,
}

static MASK_COVERAGE_CACHE: OnceLock<Mutex<MaskCoverageCache>> = OnceLock::new();
static MASK_COVERAGE_CACHE_GENERATION: AtomicU64 = AtomicU64::new(0);
static FILTERED_MASK_CACHE: OnceLock<Mutex<FilteredMaskCache>> = OnceLock::new();
static FILTERED_MASK_CACHE_GENERATION: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
thread_local! {
    static MASK_COVERAGE_TEST_LIMIT: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    static FILTERED_MASK_TEST_LIMIT: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

fn mask_coverage_cache_limit() -> u64 {
    #[cfg(test)]
    if let Some(limit) = MASK_COVERAGE_TEST_LIMIT.with(std::cell::Cell::get) {
        return limit.min(MASK_COVERAGE_CACHE_MAX_BYTES);
    }
    MASK_COVERAGE_CACHE_MAX_BYTES
}

fn filtered_mask_cache_limit() -> u64 {
    #[cfg(test)]
    if let Some(limit) = FILTERED_MASK_TEST_LIMIT.with(std::cell::Cell::get) {
        return limit.min(FILTERED_MASK_CACHE_MAX_BYTES);
    }
    FILTERED_MASK_CACHE_MAX_BYTES
}

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error("GPU_VECTOR_ERROR", "gpu-mask-stack", &message.to_string())
}

fn append_key_shape(key: &mut Vec<u8>, shape: &Shape) -> Option<()> {
    let kind = shape.kind.as_bytes();
    let kind_len = u32::try_from(kind.len()).ok()?;
    let point_len = u32::try_from(shape.points.len()).ok()?;
    let append_bytes = 8usize
        .checked_add(kind.len())?
        .checked_add(shape.points.len().checked_mul(16)?)?;
    if key.len().checked_add(append_bytes)? > 1024 * 1024 {
        return None;
    }
    key.extend_from_slice(&kind_len.to_le_bytes());
    key.extend_from_slice(kind);
    key.extend_from_slice(&point_len.to_le_bytes());
    for point in &shape.points {
        key.extend_from_slice(&point[0].to_bits().to_le_bytes());
        key.extend_from_slice(&point[1].to_bits().to_le_bytes());
    }
    Some(())
}

fn mask_coverage_cache_key(
    template: &GpuFrame,
    outer_shape: Option<&Shape>,
    layer_size: [f64; 2],
    transform: [f64; 6],
    entries: &[MaskStackEntry<'_>],
) -> Option<Vec<u8>> {
    let mut key = Vec::new();
    key.extend_from_slice(b"MCC1");
    let context = template.context();
    key.extend_from_slice(&(Arc::as_ptr(&context) as usize as u64).to_le_bytes());
    key.extend_from_slice(&template.width().to_le_bytes());
    key.extend_from_slice(&template.height().to_le_bytes());
    for value in layer_size.into_iter().chain(transform) {
        key.extend_from_slice(&value.to_bits().to_le_bytes());
    }
    key.push(u8::from(outer_shape.is_some()));
    if let Some(shape) = outer_shape {
        append_key_shape(&mut key, shape)?;
    }
    key.extend_from_slice(&u32::try_from(entries.len()).ok()?.to_le_bytes());
    for entry in entries {
        append_key_shape(&mut key, entry.shape)?;
        key.push(u8::from(entry.inverted));
        key.extend_from_slice(&entry.expansion.to_bits().to_le_bytes());
        key.extend_from_slice(&entry.feather.to_bits().to_le_bytes());
        key.extend_from_slice(&entry.feather_y.unwrap_or(entry.feather).to_bits().to_le_bytes());
        key.extend_from_slice(&entry.opacity.to_bits().to_le_bytes());
        key.push(match entry.mode {
            MaskCombineMode::Intersect => 0,
            MaskCombineMode::Add => 1,
            MaskCombineMode::Subtract => 2,
            MaskCombineMode::Difference => 3,
            MaskCombineMode::Lighten => 4,
            MaskCombineMode::Darken => 5,
            MaskCombineMode::Occlusion => 6,
        });
    }
    (key.len() <= 1024 * 1024).then_some(key)
}

fn filtered_mask_page_layout(template: &GpuFrame, required_radius: u32) -> Option<MaskPageLayout> {
    let width = template.width().checked_mul(4)?;
    let height = template.height().checked_mul(4)?;
    let context = template.context();
    let limits = context.device.limits();
    MaskPageLayout::new(
        width,
        height,
        limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size),
        required_radius,
    )
}

fn filtered_mask_cache_key(
    template: &GpuFrame,
    layer_size: [f64; 2],
    transform: [f64; 6],
    entry: MaskStackEntry<'_>,
    required_radius: u32,
) -> Option<Vec<u8>> {
    let layout = filtered_mask_page_layout(template, required_radius)?;
    let context = template.context();
    let mut key = Vec::new();
    key.extend_from_slice(b"MFC1");
    key.extend_from_slice(&(Arc::as_ptr(&context) as usize as u64).to_le_bytes());
    key.extend_from_slice(&template.width().to_le_bytes());
    key.extend_from_slice(&template.height().to_le_bytes());
    for value in layer_size.into_iter().chain(transform) {
        key.extend_from_slice(&value.to_bits().to_le_bytes());
    }
    key.extend_from_slice(&required_radius.to_le_bytes());
    key.extend_from_slice(&layout.width.to_le_bytes());
    key.extend_from_slice(&layout.height.to_le_bytes());
    key.extend_from_slice(&layout.page_rows.to_le_bytes());
    key.extend_from_slice(&layout.total_bytes.to_le_bytes());
    key.extend_from_slice(&u32::try_from(layout.pages.len()).ok()?.to_le_bytes());
    for page in &layout.pages {
        key.extend_from_slice(&page.start_row.to_le_bytes());
        key.extend_from_slice(&page.rows.to_le_bytes());
        key.extend_from_slice(&page.bytes.to_le_bytes());
    }
    append_key_shape(&mut key, entry.shape)?;
    key.push(u8::from(entry.inverted));
    key.extend_from_slice(&entry.expansion.to_bits().to_le_bytes());
    key.extend_from_slice(&entry.feather.to_bits().to_le_bytes());
        key.extend_from_slice(&entry.feather_y.unwrap_or(entry.feather).to_bits().to_le_bytes());
    (key.len() <= 1024 * 1024).then_some(key)
}

fn cached_filtered_mask(
    key: &[u8],
    context: &Arc<GpuContext>,
    expected_layout: &MaskPageLayout,
    generation: u64,
) -> Option<Arc<GpuMaskPages>> {
    if filtered_mask_cache_limit() == 0
        || FILTERED_MASK_CACHE_GENERATION.load(Ordering::Acquire) != generation
    {
        return None;
    }
    let cache = FILTERED_MASK_CACHE.get_or_init(Default::default);
    let mut cache = cache.lock().ok()?;
    if filtered_mask_cache_limit() == 0
        || FILTERED_MASK_CACHE_GENERATION.load(Ordering::Acquire) != generation
    {
        return None;
    }
    let mask = cache.entries.get(key)?.mask.clone();
    if !Arc::ptr_eq(&mask.context, context) || &mask.layout != expected_layout {
        return None;
    }
    if let Some(position) = cache
        .lru
        .iter()
        .position(|candidate| candidate.as_slice() == key)
    {
        cache.lru.remove(position);
    }
    cache.lru.push_back(key.to_vec());
    Some(mask)
}

fn cache_filtered_mask(
    key: Vec<u8>,
    mask: Arc<GpuMaskPages>,
    generation: u64,
) -> Arc<GpuMaskPages> {
    let bytes = mask.layout.total_bytes;
    let Some(key_bytes) = key.capacity().checked_mul(2) else {
        return mask;
    };
    if FILTERED_MASK_CACHE_GENERATION.load(Ordering::Acquire) != generation
        || bytes > filtered_mask_cache_limit()
        || key_bytes > FILTERED_MASK_CACHE_MAX_KEY_BYTES
    {
        return mask;
    }
    let cache = FILTERED_MASK_CACHE.get_or_init(Default::default);
    let Ok(mut cache) = cache.lock() else {
        return mask;
    };
    if FILTERED_MASK_CACHE_GENERATION.load(Ordering::Acquire) != generation {
        return mask;
    }
    if let Some(existing) = cache.entries.get(&key).map(|entry| entry.mask.clone()) {
        if let Some(position) = cache.lru.iter().position(|candidate| candidate == &key) {
            cache.lru.remove(position);
        }
        cache.lru.push_back(key);
        drop(cache);
        return existing;
    }
    let mut evicted = Vec::new();
    while cache.bytes.saturating_add(bytes) > filtered_mask_cache_limit()
        || cache.key_bytes.saturating_add(key_bytes) > FILTERED_MASK_CACHE_MAX_KEY_BYTES
        || cache.entries.len() >= FILTERED_MASK_CACHE_MAX_ENTRIES
    {
        let Some(oldest) = cache.lru.pop_front() else {
            break;
        };
        if let Some(removed) = cache.entries.remove(&oldest) {
            cache.bytes = cache.bytes.saturating_sub(removed.mask.layout.total_bytes);
            cache.key_bytes = cache.key_bytes.saturating_sub(removed.key_bytes);
            evicted.push(removed.mask);
        }
    }
    let cached = cache.bytes.saturating_add(bytes) <= filtered_mask_cache_limit()
        && cache.key_bytes.saturating_add(key_bytes) <= FILTERED_MASK_CACHE_MAX_KEY_BYTES
        && cache.entries.len() < FILTERED_MASK_CACHE_MAX_ENTRIES;
    if cached {
        cache.bytes += bytes;
        cache.key_bytes += key_bytes;
        cache.lru.push_back(key.clone());
        cache.entries.insert(
            key,
            FilteredMaskCacheEntry {
                mask: mask.clone(),
                key_bytes,
            },
        );
    }
    drop(cache);
    drop(evicted);
    mask
}

fn filtered_mask_cache_bytes() -> u64 {
    FILTERED_MASK_CACHE
        .get()
        .and_then(|cache| cache.lock().ok().map(|cache| cache.bytes))
        .unwrap_or(0)
}

fn filtered_mask_cache_key_bytes() -> u64 {
    FILTERED_MASK_CACHE
        .get()
        .and_then(|cache| cache.lock().ok().map(|cache| cache.key_bytes as u64))
        .unwrap_or(0)
}

/// Drop optional filtered mask pages for the pressured context. Callers must
/// not hold GPU budget or mask cache locks while invoking this hook.
pub(crate) fn evict_filtered_mask_cache_for_context(context: &Arc<GpuContext>) -> bool {
    let Some(cache) = FILTERED_MASK_CACHE.get() else {
        return false;
    };
    let Ok(mut cache) = cache.lock() else {
        return false;
    };
    let keys = cache
        .lru
        .iter()
        .filter(|key| {
            cache
                .entries
                .get(*key)
                .is_some_and(|entry| Arc::ptr_eq(&entry.mask.context, context))
        })
        .cloned()
        .collect::<Vec<_>>();
    if keys.is_empty() {
        return false;
    }
    FILTERED_MASK_CACHE_GENERATION.fetch_add(1, Ordering::AcqRel);
    let mut evicted = Vec::with_capacity(keys.len());
    for key in keys {
        if let Some(position) = cache.lru.iter().position(|candidate| candidate == &key) {
            cache.lru.remove(position);
        }
        if let Some(removed) = cache.entries.remove(&key) {
            cache.bytes = cache.bytes.saturating_sub(removed.mask.layout.total_bytes);
            cache.key_bytes = cache.key_bytes.saturating_sub(removed.key_bytes);
            evicted.push(removed.mask);
        }
    }
    drop(cache);
    drop(evicted);
    true
}

fn cache_mask_coverage(
    key: Vec<u8>,
    coverage: Arc<GpuMaskCoverage>,
    generation: u64,
) -> Arc<GpuMaskCoverage> {
    let Some(key_bytes) = key.capacity().checked_mul(2) else {
        return coverage;
    };
    if MASK_COVERAGE_CACHE_GENERATION.load(Ordering::Acquire) != generation
        || coverage.bytes > mask_coverage_cache_limit()
        || key_bytes > MASK_COVERAGE_CACHE_MAX_KEY_BYTES
    {
        return coverage;
    }
    let cache = MASK_COVERAGE_CACHE.get_or_init(Default::default);
    let Ok(mut cache) = cache.lock() else {
        return coverage;
    };
    if MASK_COVERAGE_CACHE_GENERATION.load(Ordering::Acquire) != generation {
        return coverage;
    }
    if let Some(existing) = cache.entries.get(&key).map(|entry| entry.coverage.clone()) {
        if let Some(position) = cache.lru.iter().position(|candidate| candidate == &key) {
            cache.lru.remove(position);
        }
        cache.lru.push_back(key);
        return existing;
    }
    while cache.bytes.saturating_add(coverage.bytes) > mask_coverage_cache_limit()
        || cache.key_bytes.saturating_add(key_bytes) > MASK_COVERAGE_CACHE_MAX_KEY_BYTES
        || cache.entries.len() >= MASK_COVERAGE_CACHE_MAX_ENTRIES
    {
        let Some(oldest) = cache.lru.pop_front() else {
            break;
        };
        if let Some(removed) = cache.entries.remove(&oldest) {
            cache.bytes = cache.bytes.saturating_sub(removed.coverage.bytes);
            cache.key_bytes = cache.key_bytes.saturating_sub(removed.key_bytes);
        }
    }
    if cache.bytes.saturating_add(coverage.bytes) <= mask_coverage_cache_limit()
        && cache.key_bytes.saturating_add(key_bytes) <= MASK_COVERAGE_CACHE_MAX_KEY_BYTES
        && cache.entries.len() < MASK_COVERAGE_CACHE_MAX_ENTRIES
    {
        cache.bytes += coverage.bytes;
        cache.key_bytes += key_bytes;
        cache.lru.push_back(key.clone());
        cache.entries.insert(
            key,
            MaskCoverageEntry {
                coverage: coverage.clone(),
                key_bytes,
            },
        );
    }
    coverage
}

fn prepare_mask_coverage_cache_slot(key_bytes: usize, coverage_bytes: u64) -> bool {
    if coverage_bytes > mask_coverage_cache_limit() || key_bytes > MASK_COVERAGE_CACHE_MAX_KEY_BYTES
    {
        return false;
    }
    let cache = MASK_COVERAGE_CACHE.get_or_init(Default::default);
    let Ok(mut cache) = cache.lock() else {
        return false;
    };
    while cache.bytes.saturating_add(coverage_bytes) > mask_coverage_cache_limit()
        || cache.key_bytes.saturating_add(key_bytes) > MASK_COVERAGE_CACHE_MAX_KEY_BYTES
        || cache.entries.len() >= MASK_COVERAGE_CACHE_MAX_ENTRIES
    {
        let Some(oldest) = cache.lru.pop_front() else {
            break;
        };
        if let Some(removed) = cache.entries.remove(&oldest) {
            cache.bytes = cache.bytes.saturating_sub(removed.coverage.bytes);
            cache.key_bytes = cache.key_bytes.saturating_sub(removed.key_bytes);
        }
    }
    cache.bytes.saturating_add(coverage_bytes) <= mask_coverage_cache_limit()
        && cache.key_bytes.saturating_add(key_bytes) <= MASK_COVERAGE_CACHE_MAX_KEY_BYTES
        && cache.entries.len() < MASK_COVERAGE_CACHE_MAX_ENTRIES
}

fn cached_mask_coverage(
    key: &[u8],
    context: &Arc<GpuContext>,
    generation: u64,
) -> Option<Arc<GpuMaskCoverage>> {
    if MASK_COVERAGE_CACHE_GENERATION.load(Ordering::Acquire) != generation {
        return None;
    }
    let cache = MASK_COVERAGE_CACHE.get_or_init(Default::default);
    let mut cache = cache.lock().ok()?;
    if MASK_COVERAGE_CACHE_GENERATION.load(Ordering::Acquire) != generation {
        return None;
    }
    let coverage = cache.entries.get(key)?.coverage.clone();
    if !Arc::ptr_eq(&coverage.context, context) {
        return None;
    }
    if let Some(position) = cache
        .lru
        .iter()
        .position(|candidate| candidate.as_slice() == key)
    {
        cache.lru.remove(position);
    }
    cache.lru.push_back(key.to_vec());
    Some(coverage)
}

fn evict_mask_coverage_for_context(context: &Arc<GpuContext>) -> bool {
    let Some(cache) = MASK_COVERAGE_CACHE.get() else {
        return false;
    };
    let Ok(mut cache) = cache.lock() else {
        return false;
    };
    let position = cache.lru.iter().position(|key| {
        cache
            .entries
            .get(key)
            .is_some_and(|entry| Arc::ptr_eq(&entry.coverage.context, context))
    });
    let Some(position) = position else {
        return false;
    };
    let Some(key) = cache.lru.remove(position) else {
        return false;
    };
    if let Some(coverage) = cache.entries.remove(&key) {
        cache.bytes = cache.bytes.saturating_sub(coverage.coverage.bytes);
        cache.key_bytes = cache.key_bytes.saturating_sub(coverage.key_bytes);
        return true;
    }
    false
}

fn mask_coverage_cache_bytes() -> u64 {
    MASK_COVERAGE_CACHE
        .get()
        .and_then(|cache| cache.lock().ok().map(|cache| cache.bytes))
        .unwrap_or(0)
}

pub(crate) fn purge_mask_coverage_cache() {
    MASK_COVERAGE_CACHE_GENERATION.fetch_add(1, Ordering::AcqRel);
    FILTERED_MASK_CACHE_GENERATION.fetch_add(1, Ordering::AcqRel);
    if let Some(cache) = MASK_COVERAGE_CACHE.get() {
        if let Ok(mut cache) = cache.lock() {
            cache.entries.clear();
            cache.lru.clear();
            cache.bytes = 0;
            cache.key_bytes = 0;
        }
    }
    if let Some(cache) = FILTERED_MASK_CACHE.get() {
        let removed = if let Ok(mut cache) = cache.lock() {
            cache.lru.clear();
            cache.bytes = 0;
            cache.key_bytes = 0;
            std::mem::take(&mut cache.entries)
                .into_values()
                .map(|entry| entry.mask)
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        drop(removed);
    }
}

fn linear_dispatch_grid(
    work_items: u32,
    workgroup_size: u32,
    max_groups_per_dimension: u32,
) -> Result<(u32, u32)> {
    if workgroup_size == 0 || max_groups_per_dimension == 0 {
        return Err(fail("mask dispatch limits are invalid"));
    }
    let groups = work_items.div_ceil(workgroup_size).max(1);
    let groups_x = groups.min(max_groups_per_dimension);
    let groups_y = groups.div_ceil(groups_x);
    if groups_y > max_groups_per_dimension {
        return Err(fail("mask page exceeds the device dispatch grid"));
    }
    Ok((groups_x, groups_y))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MaskCombineMode {
    Intersect,
    Add,
    Subtract,
    Difference,
    Lighten,
    Darken,
    Occlusion,
}
impl MaskCombineMode {
    pub(crate) fn from_mask(mask:&crate::document::Mask)->Self{
        match mask.render_mode(){
            "add"=>Self::Add,"subtract"=>Self::Subtract,"difference"=>Self::Difference,
            "lighten"=>Self::Lighten,"darken"=>Self::Darken,"occlusion"=>Self::Occlusion,_=>Self::Intersect,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct MaskStackEntry<'a> {
    pub shape: &'a Shape,
    pub inverted: bool,
    pub expansion: f64,
    pub feather: f64,
    pub feather_y: Option<f64>,
    pub opacity: f64,
    pub mode: MaskCombineMode,
}

impl MaskStackEntry<'_> {
    fn blur_radii(self)->[u32;2] {
        [self.feather,self.feather_y.unwrap_or(self.feather)].map(|v|(v*2.).round() as u32)
    }
}
fn pipeline(
    context: &GpuContext,
    cache: &'static OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>>,
    label: &'static str,
    source: &'static str,
) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = cache.get_or_init(|| Mutex::new(None));
    let mut guard = cache
        .lock()
        .map_err(|_| fail(format!("{label} pipeline cache poisoned")))?;
    if let Some(value) = guard.as_ref() {
        return Ok(value.clone());
    }
    let _lock = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU pipeline lock poisoned"))?;
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
    let value = Arc::new(context.device.create_compute_pipeline(
        &wgpu::ComputePipelineDescriptor {
            label: Some(label),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        },
    ));
    *guard = Some(value.clone());
    Ok(value)
}

fn uniform(context: &GpuContext, label: &'static str, words: &[u32]) -> Arc<wgpu::Buffer> {
    let mut data = Vec::with_capacity(words.len() * 4);
    for word in words {
        data.extend_from_slice(&word.to_le_bytes());
    }
    Arc::new(
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: &data,
                usage: wgpu::BufferUsages::UNIFORM,
            }),
    )
}

fn wait(context: &GpuContext, submission: wgpu::SubmissionIndex, label: &str) -> Result<()> {
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(30)),
        })
        .map_err(|e| fail(format!("{label} did not complete: {e}")))?;
    Ok(())
}

fn allocate_coverage(template: &GpuFrame, generation: u64) -> Option<Arc<GpuMaskCoverage>> {
    if MASK_COVERAGE_CACHE_GENERATION.load(Ordering::Acquire) != generation {
        return None;
    }
    let context = template.context();
    let width = template.width();
    let height = template.height();
    let bytes = u64::from(width)
        .checked_mul(u64::from(height))?
        .checked_mul(4)?;
    if bytes > mask_coverage_cache_limit() {
        return None;
    }
    let reservation = loop {
        match context.reserve_transient(bytes, "cached GPU mask coverage") {
            Ok(value) => break value,
            Err(_) if evict_mask_coverage_for_context(&context) => continue,
            Err(_) => return None,
        }
    };
    let texture = Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Cached single-channel mask coverage"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
    }));
    let logical_texture = match context.track_logical_texture(&texture) {
        Ok(value) => Arc::new(value),
        Err(_) => return None,
    };
    Some(Arc::new(GpuMaskCoverage {
        context,
        texture,
        _logical_texture: logical_texture,
        reservation: Mutex::new(reservation),
        width,
        height,
        bytes,
    }))
}

fn coverage_pipeline(
    context: &GpuContext,
    cache: &'static OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>>,
    label: &'static str,
    source: &'static str,
) -> Result<Arc<wgpu::ComputePipeline>> {
    pipeline(context, cache, label, source)
}

fn downsample_coverage(
    template: &GpuFrame,
    stack: Option<&GpuMaskPages>,
    shape: Option<&GpuMaskPages>,
    coverage: &GpuMaskCoverage,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let high_width = template
        .width()
        .checked_mul(4)
        .ok_or_else(|| fail("mask width overflow"))?;
    let high_height = template
        .height()
        .checked_mul(4)
        .ok_or_else(|| fail("mask height overflow"))?;
    for input in [stack, shape].into_iter().flatten() {
        if input.layout.width != high_width || input.layout.height != high_height {
            return Err(fail("downsample mask dimensions differ from the frame"));
        }
    }
    if let (Some(a), Some(b)) = (stack, shape) {
        if a.layout.pages != b.layout.pages || a.layout.page_rows != b.layout.page_rows {
            return Err(fail("shape and mask stack use different page layouts"));
        }
    }
    let layout = stack
        .or(shape)
        .ok_or_else(|| fail("mask downsample needs a shape or mask stack"))?
        .layout
        .clone();
    if coverage.width != template.width() || coverage.height != template.height() {
        return Err(fail(
            "cached mask coverage dimensions differ from the frame",
        ));
    }
    let context = template.context();
    let pipe = coverage_pipeline(
        &context,
        &COVERAGE_DOWNSAMPLE_PIPELINE,
        "Packed mask coverage downsample",
        COVERAGE_DOWNSAMPLE_WGSL,
    )?;
    let empty = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Empty optional mask buffer"),
        size: 4,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let output_view = coverage.texture.create_view(&Default::default());
    let mut last = None;
    for (page_index, span) in layout.pages.iter().enumerate() {
        if cancelled() {
            if let Some(submission) = last {
                wait(&context, submission, "canceled mask coverage downsample")?;
            }
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-mask-stack",
                "render canceled",
            ));
        }
        if span.start_row % 4 != 0 || span.rows % 4 != 0 {
            return Err(fail("mask storage pages do not align to 4x output rows"));
        }
        let params = uniform(
            &context,
            "Mask coverage downsample parameters",
            &[
                template.width(),
                span.rows / 4,
                layout.page_rows,
                u32::from(stack.is_some()),
                page_index as u32,
                span.start_row / 4,
                u32::from(shape.is_some()),
                0,
            ],
        );
        let stack_buffer = stack
            .map(|value| &value.pages[page_index])
            .map(AsRef::as_ref)
            .unwrap_or(&empty);
        let shape_buffer = shape
            .map(|value| &value.pages[page_index])
            .map(AsRef::as_ref)
            .unwrap_or(&empty);
        let group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Downsample packed pages to mask coverage"),
                layout: &pipe.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: stack_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: shape_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&output_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: params.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Downsample mask coverage page"),
            });
        let timestamp_token = context.compute_pass_timestamp_writes("mask/coverage-downsample");
        let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Downsample mask coverage page"),
                timestamp_writes,
            });
            pass.set_pipeline(&pipe);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(template.width().div_ceil(8), (span.rows / 4).div_ceil(8), 1);
        }
        last = Some(context.queue.submit([encoder.finish()]));
    }
    if let Some(submission) = last {
        coverage.track_submission(&submission)?;
        wait(&context, submission, "mask coverage downsample")?;
    }
    Ok(())
}

fn apply_cached_coverage(
    template: &GpuFrame,
    coverage: &GpuMaskCoverage,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-mask-stack",
            "render canceled",
        ));
    }
    let context = template.context();
    if !Arc::ptr_eq(&context, &coverage.context)
        || template.width() != coverage.width
        || template.height() != coverage.height
    {
        return Err(fail(
            "cached mask coverage belongs to a different frame domain",
        ));
    }
    let pipe = coverage_pipeline(
        &context,
        &APPLY_COVERAGE_PIPELINE,
        "Apply cached mask coverage",
        APPLY_COVERAGE_WGSL,
    )?;
    let texture = Arc::new(create_frame_texture(
        &context,
        template.width(),
        template.height(),
        "Masked source frame",
    ));
    let output = GpuFrame::from_texture(
        context.clone(),
        texture.clone(),
        template.width(),
        template.height(),
        template.time(),
        template.role(),
        template.depth(),
        template.hdr(),
    )?;
    let params = uniform(
        &context,
        "Mask coverage application parameters",
        &[template.width(), template.height(), 0, 0],
    );
    let source_view = template.texture().create_view(&Default::default());
    let coverage_view = coverage.texture.create_view(&Default::default());
    let output_view = texture.create_view(&Default::default());
    let group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Apply cached mask coverage"),
            layout: &pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&coverage_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: params.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Apply cached mask coverage"),
        });
    let timestamp_token = context.compute_pass_timestamp_writes("mask/coverage-apply");
    let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Apply cached mask coverage"),
            timestamp_writes,
        });
        pass.set_pipeline(&pipe);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(
            template.width().div_ceil(8),
            template.height().div_ceil(8),
            1,
        );
    }
    let submission = context.queue.submit([encoder.finish()]);
    coverage.track_submission(&submission)?;
    Ok(output)
}

fn invert_in_place(mask: &mut GpuMaskPages, cancelled: &dyn Fn() -> bool) -> Result<()> {
    let context = &mask.context;
    let pipe = pipeline(context, &MAP_PIPELINE, "Packed mask inversion", MAP_WGSL)?;
    let mut last = None;
    for (span, page) in mask.layout.pages.iter().zip(&mask.pages) {
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-mask-stack",
                "render canceled",
            ));
        }
        let words = u32::try_from(span.bytes / 4)
            .map_err(|_| fail("mask page exceeds word index range"))?;
        let limit = context.device.limits().max_compute_workgroups_per_dimension;
        let (groups_x, groups_y) = linear_dispatch_grid(words, 64, limit)?;
        let params = uniform(
            context,
            "Mask inversion parameters",
            &[words, 1, groups_x, 0],
        );
        let group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Invert packed mask page"),
                layout: &pipe.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: page.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: params.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Invert packed mask page"),
            });
        let timestamp_token = context.compute_pass_timestamp_writes("mask/invert");
        let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Invert packed mask page"),
                timestamp_writes,
            });
            pass.set_pipeline(&pipe);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(groups_x, groups_y, 1);
        }
        last = Some(context.queue.submit([encoder.finish()]));
    }
    if let Some(submission) = last {
        wait(context, submission, "mask inversion")?;
    }
    mask.support_bounds = Some([0, 0, mask.layout.width, mask.layout.height]);
    Ok(())
}

fn combine_in_place(
    accumulator: &GpuMaskPages,
    incoming: &GpuMaskPages,
    opacity: f64,
    mode: MaskCombineMode,
    first: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
        return Err(fail("mask opacity is outside the supported range"));
    }
    if accumulator.layout.width != incoming.layout.width
        || accumulator.layout.height != incoming.layout.height
        || accumulator.layout.pages != incoming.layout.pages
        || !Arc::ptr_eq(&accumulator.context, &incoming.context)
    {
        return Err(fail(
            "mask pages do not share the same layout and GPU context",
        ));
    }
    let context = &accumulator.context;
    let pipe = pipeline(
        context,
        &COMBINE_PIPELINE,
        "Ordered packed mask combine",
        COMBINE_WGSL,
    )?;
    let table_entries = if first { 256usize } else { 256 * 256 };
    let table_bytes = u64::try_from(table_entries)
        .ok()
        .and_then(|entries| entries.checked_mul(4))
        .ok_or_else(|| fail("mask combine table size overflow"))?;
    if context.device.limits().max_storage_buffer_binding_size < table_bytes {
        return Err(fail(
            "device storage binding limit is too small for exact mask composition",
        ));
    }
    let mut table_reservation =
        GpuContext::reserve_transient(context, table_bytes, "exact mask-combine lookup table")?;
    // The first mask replaces the zeroed accumulator, so its LUT depends only
    // on the incoming byte. Later masks retain the exact 256x256 scalar table.
    let mut table_values = Vec::with_capacity(table_entries);
    if first {
        for next_byte in 0..=255u32 {
            let next = f64::from(next_byte) / 255.0 * opacity;
            let value=if mode==MaskCombineMode::Occlusion{1.-next}else{next};
            table_values.push((value.clamp(0.0, 1.0) * 255.0 + 0.5) as u32);
        }
    } else {
        for current_byte in 0..=255u32 {
            for next_byte in 0..=255u32 {
                let next = f64::from(next_byte) / 255.0 * opacity;
                let current = f64::from(current_byte) / 255.0;
                let combined = match mode {
                    MaskCombineMode::Intersect => current * next,
                    MaskCombineMode::Add => current + next - current * next,
                    MaskCombineMode::Subtract|MaskCombineMode::Occlusion => current * (1.0 - next),
                    MaskCombineMode::Difference => current + next - 2.0 * current * next,
                    MaskCombineMode::Lighten => current.max(next),
                    MaskCombineMode::Darken => current.min(next),
                };
                table_values.push((combined.clamp(0.0, 1.0) * 255.0 + 0.5) as u32);
            }
        }
    }
    let mut table_bytes = Vec::with_capacity(table_values.len() * 4);
    for value in &table_values {
        table_bytes.extend_from_slice(&value.to_le_bytes());
    }
    let table = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Exact u8 mask combine table"),
            contents: &table_bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let mut last = None;
    for ((span, current), next) in accumulator
        .layout
        .pages
        .iter()
        .zip(&accumulator.pages)
        .zip(&incoming.pages)
    {
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-mask-stack",
                "render canceled",
            ));
        }
        let words = u32::try_from(span.bytes / 4)
            .map_err(|_| fail("mask page exceeds word index range"))?;
        let limit = context.device.limits().max_compute_workgroups_per_dimension;
        let (groups_x, groups_y) = linear_dispatch_grid(words, 64, limit)?;
        let params = uniform(
            context,
            "Ordered mask combine parameters",
            &[words, groups_x, u32::from(first), 0],
        );
        let group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Combine packed mask pages"),
                layout: &pipe.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: current.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: next.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: table.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: params.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Combine packed mask page"),
            });
        let timestamp_token = context.compute_pass_timestamp_writes("mask/combine");
        let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Combine packed mask page"),
                timestamp_writes,
            });
            pass.set_pipeline(&pipe);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(groups_x, groups_y, 1);
        }
        let submission = context.queue.submit([encoder.finish()]);
        table_reservation.track_submission(&submission);
        last = Some(submission);
    }
    if let Some(submission) = last {
        wait(context, submission, "ordered mask combine")?;
    }
    Ok(())
}

fn downsample(
    template: &GpuFrame,
    stack: Option<&GpuMaskPages>,
    shape: Option<&GpuMaskPages>,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let high_width = template
        .width()
        .checked_mul(4)
        .ok_or_else(|| fail("mask width overflow"))?;
    let high_height = template
        .height()
        .checked_mul(4)
        .ok_or_else(|| fail("mask height overflow"))?;
    for input in [stack, shape].into_iter().flatten() {
        if input.layout.width != high_width || input.layout.height != high_height {
            return Err(fail("downsample mask dimensions differ from the frame"));
        }
    }
    if let (Some(a), Some(b)) = (stack, shape) {
        if a.layout.pages != b.layout.pages || a.layout.page_rows != b.layout.page_rows {
            return Err(fail("shape and mask stack use different page layouts"));
        }
    }
    let layout = stack
        .or(shape)
        .ok_or_else(|| fail("mask downsample needs a shape or mask stack"))?
        .layout
        .clone();
    let context = template.context();
    let pipe = pipeline(
        &context,
        &DOWNSAMPLE_PIPELINE,
        "Packed mask downsample",
        DOWNSAMPLE_WGSL,
    )?;
    let texture = Arc::new(create_frame_texture(
        &context,
        template.width(),
        template.height(),
        "Layer source after ordered mask coverage",
    ));
    let output = GpuFrame::from_texture(
        context.clone(),
        texture.clone(),
        template.width(),
        template.height(),
        template.time(),
        template.role(),
        template.depth(),
        template.hdr(),
    )?;
    let empty = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Empty optional mask buffer"),
        size: 4,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let output_view = texture.create_view(&Default::default());
    let source_view = template.texture().create_view(&Default::default());
    let mut last = None;
    for (page_index, span) in layout.pages.iter().enumerate() {
        if cancelled() {
            if let Some(submission) = last {
                wait(&context, submission, "canceled mask downsample")?;
            }
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-mask-stack",
                "render canceled",
            ));
        }
        if span.start_row % 4 != 0 || span.rows % 4 != 0 {
            return Err(fail("mask storage pages do not align to 4x output rows"));
        }
        let page = page_index as u32;
        let params = uniform(
            &context,
            "Mask downsample parameters",
            &[
                template.width(),
                span.rows / 4,
                layout.page_rows,
                u32::from(stack.is_some()),
                page,
                span.start_row / 4,
                u32::from(shape.is_some()),
                0,
            ],
        );
        let stack_buffer = stack
            .map(|value| &value.pages[page_index])
            .map(AsRef::as_ref)
            .unwrap_or(&empty);
        let shape_buffer = shape
            .map(|value| &value.pages[page_index])
            .map(AsRef::as_ref)
            .unwrap_or(&empty);
        let group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Downsample packed mask pages"),
                layout: &pipe.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: stack_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: shape_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&output_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&source_view),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Downsample mask page"),
            });
        let timestamp_token = context.compute_pass_timestamp_writes("mask/downsample");
        let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Downsample mask page"),
                timestamp_writes,
            });
            pass.set_pipeline(&pipe);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(template.width().div_ceil(8), (span.rows / 4).div_ceil(8), 1);
        }
        last = Some(context.queue.submit([encoder.finish()]));
    }
    if let Some(submission) = last {
        wait(&context, submission, "mask downsample")?;
    }
    Ok(output)
}

/// Filter and combine masks in document order, apply the optional outer layer
/// shape, downsample the 4x byte coverage once, then multiply the resident
/// premultiplied source by that coverage.
pub(crate) fn apply_ordered_mask_stack(
    template: &GpuFrame,
    outer_shape: Option<&Shape>,
    layer_size: [f64; 2],
    transform: [f64; 6],
    entries: &[MaskStackEntry<'_>],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    apply_ordered_mask_stack_in_crop(
        template,
        outer_shape,
        layer_size,
        transform,
        entries,
        [0, 0, template.width(), template.height()],
        cancelled,
    )
}

/// Apply masks in the same pixel domain used by the CPU layer renderer.
/// The crop rectangle is in destination-frame pixels and is half-open.
pub(crate) fn apply_ordered_mask_stack_in_crop(
    template: &GpuFrame,
    outer_shape: Option<&Shape>,
    layer_size: [f64; 2],
    transform: [f64; 6],
    entries: &[MaskStackEntry<'_>],
    crop: [u32; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    apply_ordered_mask_stack_in_crop_with_edge(
        template, outer_shape, layer_size, transform, entries, crop, 0.0, cancelled,
    )
}

pub(crate) fn apply_ordered_mask_stack_in_crop_with_edge(
    template: &GpuFrame,
    outer_shape: Option<&Shape>,
    layer_size: [f64; 2],
    transform: [f64; 6],
    entries: &[MaskStackEntry<'_>],
    crop: [u32; 4],
    edge_feather: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    apply_ordered_mask_stack_in_crop_with_source_bounds(template,outer_shape,layer_size,transform,entries,crop,edge_feather,false,cancelled)
}

pub(crate) fn apply_ordered_mask_stack_in_crop_with_source_bounds(
    template: &GpuFrame,
    outer_shape: Option<&Shape>,
    layer_size: [f64; 2],
    transform: [f64; 6],
    entries: &[MaskStackEntry<'_>],
    crop: [u32; 4],
    edge_feather: f64,
    preclipped_source:bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    validate_ordered_mask_stack(outer_shape, layer_size, transform, entries)?;
    if !edge_feather.is_finite()
        || !(0.0..=crate::document::SHAPE_EDGE_FEATHER_MAX).contains(&edge_feather)
        || (edge_feather > 0.0 && outer_shape.is_none())
    {
        return Err(fail("shape edge feather outside the supported range or missing native shape"));
    }
    if crop[0] > crop[2]
        || crop[1] > crop[3]
        || crop[2] > template.width()
        || crop[3] > template.height()
    {
        return Err(fail("mask crop rectangle is outside the frame"));
    }
    if crop == [0, 0, template.width(), template.height()] {
        return apply_ordered_mask_stack_full_domain(
            template,
            outer_shape,
            layer_size,
            transform,
            entries,
            edge_feather,
            preclipped_source,
            cancelled,
        );
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-mask-stack",
            "render canceled",
        ));
    }
    if crop[0] == crop[2] || crop[1] == crop[3] {
        return blank_frame(template, cancelled);
    }
    let (cropped_template, _crop_reservation) = crop_frame(template, crop, cancelled)?;
    let mut crop_transform = transform;
    crop_transform[4] -= crop[0] as f64;
    crop_transform[5] -= crop[1] as f64;
    let cropped = apply_ordered_mask_stack_full_domain(
        &cropped_template,
        outer_shape,
        layer_size,
        crop_transform,
        entries,
        edge_feather,
        preclipped_source,
        cancelled,
    )?;
    paste_crop(template, &cropped, crop, cancelled)
}

fn feather_pages(
    mut mask: GpuMaskPages,
    radii: [u32;2],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuMaskPages> {
    for _ in 0..3 {
        for (axis,radius) in [PrefixAxis::Horizontal, PrefixAxis::Vertical].into_iter().zip(radii) {
            if radius==0 {continue;}
            mask = if mask.prefers_direct_box(axis, radius) {
                mask.direct_box_blur_stage(axis, radius, cancelled)?
            } else {
                let prefix = mask.build_prefix(axis, cancelled)?;
                mask.box_blur_stage(&prefix, radius, cancelled)?
            };
        }
    }
    Ok(mask)
}

fn apply_ordered_mask_stack_full_domain(
    template: &GpuFrame,
    outer_shape: Option<&Shape>,
    layer_size: [f64; 2],
    transform: [f64; 6],
    entries: &[MaskStackEntry<'_>],
    edge_feather: f64,
    preclipped_source:bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let blur_radius = (edge_feather * 2.0).round() as u32;
    let required_radius = validate_ordered_mask_stack(outer_shape, layer_size, transform, entries)?
        .max(blur_radius);
    if template.role() != crate::render::ImageRole::Color {
        return Err(fail("mask pages require a color frame template"));
    }
    let context = template.context();
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-mask-stack", &message))?;
    let bounds = Shape {
        kind: "rectangle".into(),
        points: vec![[0.0, 0.0], layer_size],
    };
    let cache_generation = MASK_COVERAGE_CACHE_GENERATION.load(Ordering::Acquire);
    let filtered_cache_generation = FILTERED_MASK_CACHE_GENERATION.load(Ordering::Acquire);
    let cache_key = mask_coverage_cache_key(template, outer_shape, layer_size, transform, entries)
        .map(|mut key| {
            if blur_radius > 0 { key.extend_from_slice(&blur_radius.to_le_bytes()); }
            if preclipped_source { key.extend_from_slice(b"preclipped-source"); }
            key
        });
    if let Some(key) = cache_key.as_deref() {
        if let Some(coverage) = cached_mask_coverage(key, &template.context(), cache_generation) {
            if MASK_COVERAGE_CACHE_GENERATION.load(Ordering::Acquire) == cache_generation {
                crate::gpu_mask_pages::record_mask_coverage_cache(
                    true,
                    mask_coverage_cache_bytes(),
                );
                return apply_cached_coverage(template, &coverage, cancelled);
            }
        }
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-mask-stack",
            "render canceled",
        ));
    }
    // A rendered dynamic glyph source already contains its own native
    // alpha and extent. Do not apply a second AA rectangle to glyph edges.
    let full_domain_bounds = outer_shape.is_none()
        && (preclipped_source || axis_aligned_layer_bounds_cover_output(
            [template.width(), template.height()],
            layer_size,
            transform,
        ));
    if full_domain_bounds && entries.is_empty() {
        return Ok(template.clone());
    }
    let mut shape_pages = if full_domain_bounds {
        None
    } else {
        let shape = outer_shape.unwrap_or(&bounds);
        Some(rasterize_shape(
            template,
            shape,
            transform,
            required_radius,
            cancelled,
        )?)
    };
    if outer_shape.is_some_and(|shape| {
        shape.points.iter().any(|point| {
            point[0] < 0.0 || point[1] < 0.0 || point[0] > layer_size[0] || point[1] > layer_size[1]
        })
    }) {
        let bounds_pages =
            rasterize_shape(template, &bounds, transform, required_radius, cancelled)?;
        combine_in_place(
            shape_pages
                .as_ref()
                .expect("outer shapes always have rasterized coverage"),
            &bounds_pages,
            1.0,
            MaskCombineMode::Intersect,
            false,
            cancelled,
        )?;
    }
    if blur_radius > 0 {
        let shape = shape_pages.take().expect("validated feather shape");
        shape_pages = Some(feather_pages(shape, [blur_radius;2], cancelled)?);
    }
    let accumulator = if entries.is_empty() {
        None
    } else {
        Some(GpuMaskPages::allocate(template, required_radius, 0)?)
    };
    for (index, entry) in entries.iter().enumerate() {
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-mask-stack",
                "render canceled",
            ));
        }
        let filtered_key =
            filtered_mask_cache_key(template, layer_size, transform, *entry, required_radius);
        let expected_layout = filtered_mask_page_layout(template, required_radius);
        let cached = filtered_key
            .as_deref()
            .zip(expected_layout.as_ref())
            .and_then(|(key, layout)| {
                cached_filtered_mask(key, &context, layout, filtered_cache_generation)
            });
        let mask = if let Some(mask) = cached {
            crate::gpu_mask_pages::record_filtered_mask_cache(
                true,
                filtered_mask_cache_bytes(),
                filtered_mask_cache_key_bytes(),
            );
            mask
        } else {
            crate::gpu_mask_pages::record_filtered_mask_cache(
                false,
                filtered_mask_cache_bytes(),
                filtered_mask_cache_key_bytes(),
            );
            let morph_radius = (entry.expansion.abs() * 4.0).round() as u32;
            let blur_radii = entry.blur_radii();
            let mut mask =
                rasterize_shape(template, entry.shape, transform, required_radius, cancelled)?;
            if entry.inverted {
                invert_in_place(&mut mask, cancelled)?;
            }
            if morph_radius > 0 {
                let offsets = vector_coverage::morphology_offsets(morph_radius)
                    .ok_or_else(|| fail("mask expansion exceeds bounded stages"))?;
                for offset in &offsets {
                    let next =
                        mask.morphology_stage(&[*offset], false, entry.expansion > 0.0, cancelled)?;
                    drop(mask);
                    mask = next;
                }
                for offset in offsets {
                    let next =
                        mask.morphology_stage(&[offset], true, entry.expansion > 0.0, cancelled)?;
                    drop(mask);
                    mask = next;
                }
            }
            if blur_radii.iter().any(|v|*v>0) {
                mask = feather_pages(mask, blur_radii, cancelled)?;
            }
            if cancelled() {
                return Err(error(
                    "RENDER_SUPERSEDED",
                    "gpu-mask-stack",
                    "render canceled",
                ));
            }
            let mask = Arc::new(mask);
            if let Some(key) = filtered_key {
                cache_filtered_mask(key, mask, filtered_cache_generation)
            } else {
                mask
            }
        };
        combine_in_place(
            accumulator.as_ref().unwrap(),
            &mask,
            entry.opacity,
            entry.mode,
            index == 0,
            cancelled,
        )?;
    }
    if let Some(key) = cache_key {
        let coverage_bytes = u64::from(template.width())
            .checked_mul(u64::from(template.height()))
            .and_then(|pixels| pixels.checked_mul(4));
        let key_bytes = key.capacity().checked_mul(2);
        let slot_ready = MASK_COVERAGE_CACHE_GENERATION.load(Ordering::Acquire) == cache_generation
            && coverage_bytes
                .zip(key_bytes)
                .is_some_and(|(coverage_bytes, key_bytes)| {
                    prepare_mask_coverage_cache_slot(key_bytes, coverage_bytes)
                });
        if slot_ready {
            if let Some(coverage) = allocate_coverage(template, cache_generation) {
                downsample_coverage(
                    template,
                    accumulator.as_ref(),
                    shape_pages.as_ref(),
                    &coverage,
                    cancelled,
                )?;
                let coverage = cache_mask_coverage(key, coverage, cache_generation);
                crate::gpu_mask_pages::record_mask_coverage_cache(
                    false,
                    mask_coverage_cache_bytes(),
                );
                return apply_cached_coverage(template, &coverage, cancelled);
            }
        }
        crate::gpu_mask_pages::record_mask_coverage_cache(false, mask_coverage_cache_bytes());
    }
    downsample(
        template,
        accumulator.as_ref(),
        shape_pages.as_ref(),
        cancelled,
    )
}

/// Return true only when the same f32-rounded, 4x affine geometry used by the
/// mask rasterizer proves the layer bounds cover every output sample. This
/// first fast path is intentionally limited to nondegenerate axis-aligned
/// transforms; rotated, sheared, nonfinite, or ambiguous bounds keep the
/// existing rasterized clip.
fn axis_aligned_layer_bounds_cover_output(
    output_size: [u32; 2],
    layer_size: [f64; 2],
    transform: [f64; 6],
) -> bool {
    let Some(high_width) = output_size[0].checked_mul(4) else {
        return false;
    };
    let Some(high_height) = output_size[1].checked_mul(4) else {
        return false;
    };
    let high_transform = transform.map(|value| (value * 4.0) as f32);
    let local_width = layer_size[0] as f32;
    let local_height = layer_size[1] as f32;
    if high_transform.iter().any(|value| !value.is_finite())
        || !local_width.is_finite()
        || !local_height.is_finite()
        || local_width <= 0.0
        || local_height <= 0.0
        || high_transform[1] != 0.0
        || high_transform[2] != 0.0
        || high_transform[0] == 0.0
        || high_transform[3] == 0.0
    {
        return false;
    }
    let x0 = high_transform[4];
    let x1 = high_transform[0] * local_width + high_transform[4];
    let y0 = high_transform[5];
    let y1 = high_transform[3] * local_height + high_transform[5];
    [x0, x1, y0, y1].iter().all(|value| value.is_finite())
        && x0.min(x1) <= 0.0
        && x0.max(x1) >= high_width as f32
        && y0.min(y1) <= 0.0
        && y0.max(y1) >= high_height as f32
}

fn validate_ordered_mask_stack(
    outer_shape: Option<&Shape>,
    layer_size: [f64; 2],
    transform: [f64; 6],
    entries: &[MaskStackEntry<'_>],
) -> Result<u32> {
    if outer_shape.is_none() && entries.is_empty() {
        return Err(fail("ordered mask stack has no shapes"));
    }
    if transform.iter().any(|value| !value.is_finite()) {
        return Err(fail("mask transform contains a nonfinite value"));
    }
    if layer_size
        .iter()
        .any(|value| !value.is_finite() || *value <= 0.0)
    {
        return Err(fail("layer mask bounds are invalid"));
    }
    let mut required_radius = 0u32;
    for entry in entries {
        if !entry.expansion.is_finite()
            || !(-500.0..=500.0).contains(&entry.expansion)
            || !entry.feather.is_finite()
            || !(0.0..=500.0).contains(&entry.feather)
            || entry.feather_y.is_some_and(|v|!v.is_finite()||!(0.0..=500.0).contains(&v))
            || !entry.opacity.is_finite()
            || !(0.0..=1.0).contains(&entry.opacity)
        {
            return Err(fail(
                "mask filter or opacity is outside the supported range",
            ));
        }
        required_radius = required_radius
            .max((entry.expansion.abs() * 4.0).round() as u32)
            .max(entry.blur_radii().into_iter().max().unwrap());
    }
    Ok(required_radius)
}

pub(crate) fn crop_frame(
    template: &GpuFrame,
    crop: [u32; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<(GpuFrame, crate::gpu_context::TransientReservation)> {
    if crop[0] >= crop[2]
        || crop[1] >= crop[3]
        || crop[2] > template.width()
        || crop[3] > template.height()
    {
        return Err(fail(
            "GPU crop rectangle is empty or outside the resident frame",
        ));
    }
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-crop", "crop cancelled"));
    }
    let width = crop[2] - crop[0];
    let height = crop[3] - crop[1];
    let bytes = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(16))
        .ok_or_else(|| fail("cropped mask frame size overflow"))?;
    let context = template.context();
    let mut reservation = context.reserve_transient(bytes, "cropped GPU mask source frame")?;
    let texture = Arc::new(create_frame_texture(
        &context,
        width,
        height,
        "Cropped mask source frame",
    ));
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Copy cropped mask source frame"),
        });
    encoder.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo {
            texture: template.texture(),
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: crop[0],
                y: crop[1],
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    wait(&context, submission, "GPU mask crop copy")?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-mask-stack",
            "render canceled",
        ));
    }
    let cropped = GpuFrame::from_texture(
        context,
        texture,
        width,
        height,
        template.time(),
        template.role(),
        template.depth(),
        template.hdr(),
    )?;
    Ok((cropped, reservation))
}

fn blank_frame(template: &GpuFrame, cancelled: &dyn Fn() -> bool) -> Result<GpuFrame> {
    paste_crop(template, template, [0, 0, 0, 0], cancelled)
}

fn paste_crop(
    template: &GpuFrame,
    cropped: &GpuFrame,
    crop: [u32; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-mask-stack",
            "render canceled",
        ));
    }
    let context = template.context();
    let output_bytes = u64::from(template.width())
        .checked_mul(u64::from(template.height()))
        .and_then(|pixels| pixels.checked_mul(16))
        .ok_or_else(|| fail("masked output frame size overflow"))?;
    let mut reservation =
        context.reserve_transient(output_bytes, "masked full-size output frame")?;
    let texture = Arc::new(create_frame_texture(
        &context,
        template.width(),
        template.height(),
        "Masked full-size layer frame",
    ));
    let view = texture.create_view(&Default::default());
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Reinsert cropped masked layer frame"),
        });
    {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Clear masked layer frame outside crop"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }
    if crop[0] < crop[2] && crop[1] < crop[3] {
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: cropped.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: crop[0],
                    y: crop[1],
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: crop[2] - crop[0],
                height: crop[3] - crop[1],
                depth_or_array_layers: 1,
            },
        );
    }
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    wait(&context, submission, "GPU mask crop reinsertion")?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-mask-stack",
            "render canceled",
        ));
    }
    drop(reservation);
    GpuFrame::from_texture(
        context,
        texture,
        template.width(),
        template.height(),
        template.time(),
        template.role(),
        template.depth(),
        template.hdr(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Mask, Time},
        editor,
        render::{Image, ImageRole},
    };

    #[test]
    fn layer_bounds_fast_path_requires_proven_axis_aligned_full_coverage() {
        assert!(axis_aligned_layer_bounds_cover_output(
            [32, 24],
            [32.0, 24.0],
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        ));
        assert!(axis_aligned_layer_bounds_cover_output(
            [32, 24],
            [34.0, 26.0],
            [1.0, 0.0, 0.0, 1.0, -1.0, -1.0],
        ));
        assert!(axis_aligned_layer_bounds_cover_output(
            [32, 24],
            [40.0, 30.0],
            [-1.0, 0.0, 0.0, 1.0, 32.0, -3.0],
        ));
        assert!(!axis_aligned_layer_bounds_cover_output(
            [32, 24],
            [24.0, 18.0],
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        ));
        assert!(!axis_aligned_layer_bounds_cover_output(
            [32, 24],
            [40.0, 40.0],
            [
                std::f64::consts::FRAC_1_SQRT_2,
                std::f64::consts::FRAC_1_SQRT_2,
                -std::f64::consts::FRAC_1_SQRT_2,
                std::f64::consts::FRAC_1_SQRT_2,
                0.0,
                0.0
            ],
        ));
        assert!(!axis_aligned_layer_bounds_cover_output(
            [32, 24],
            [40.0, 40.0],
            [1.0, 0.25, 0.0, 1.0, -2.0, -2.0],
        ));
        assert!(!axis_aligned_layer_bounds_cover_output(
            [32, 24],
            [40.0, 40.0],
            [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ));
        assert!(!axis_aligned_layer_bounds_cover_output(
            [32, 24],
            [f64::NAN, 40.0],
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        ));
    }

    #[test]
    #[ignore = "requires native GPU context for filtered-mask cache key identity"]
    fn filtered_mask_key_excludes_only_combine_controls_and_uses_page_layout() {
        let source = frame(8, 6);
        let other_source = frame_with_pixels(
            8,
            6,
            vec![[0.25; 4]; 8 * 6],
            Time::new(7, 24).unwrap(),
            true,
        );
        let shape = Shape {
            kind: "rectangle".into(),
            points: vec![[1.0, 1.0], [6.0, 5.0]],
        };
        let entry = MaskStackEntry {
            shape: &shape,
            inverted: false,
            expansion: 0.5,
            feather: 0.75,
            feather_y: None,
            opacity: 0.4,
            mode: MaskCombineMode::Intersect,
        };
        let transform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let key = filtered_mask_cache_key(&source, [8.0, 6.0], transform, entry, 3).unwrap();
        assert_eq!(
            key,
            filtered_mask_cache_key(
                &other_source,
                [8.0, 6.0],
                transform,
                MaskStackEntry {
                    opacity: 0.9,
                    mode: MaskCombineMode::Subtract,
                    ..entry
                },
                3,
            )
            .unwrap(),
            "opacity and combine mode are applied after filtered mask coverage"
        );
        assert_eq!(
            key,
            filtered_mask_cache_key(&source, [8.0, 6.0], transform, entry, 3,).unwrap(),
            "source pixels and time are outside the filtered-mask key"
        );
        for changed in [
            MaskStackEntry {
                inverted: true,
                ..entry
            },
            MaskStackEntry {
                expansion: -entry.expansion,
                ..entry
            },
            MaskStackEntry {
                feather: entry.feather + 0.25,
                feather_y: None,
                ..entry
            },
        ] {
            assert_ne!(
                key,
                filtered_mask_cache_key(&source, [8.0, 6.0], transform, changed, 3).unwrap()
            );
        }
        let changed_shape = Shape {
            points: vec![[1.0, 1.0], [6.0, 4.5]],
            ..shape.clone()
        };
        assert_ne!(
            key,
            filtered_mask_cache_key(
                &source,
                [8.0, 6.0],
                transform,
                MaskStackEntry {
                    shape: &changed_shape,
                    ..entry
                },
                3,
            )
            .unwrap()
        );
        assert_ne!(
            key,
            filtered_mask_cache_key(
                &source,
                [8.0, 6.0],
                [1.0, 0.0, 0.0, 1.0, 0.25, 0.0],
                entry,
                3,
            )
            .unwrap()
        );
        assert_ne!(
            key,
            filtered_mask_cache_key(&source, [8.0, 6.0], transform, entry, 4).unwrap()
        );
        assert_ne!(
            key,
            filtered_mask_cache_key(&source, [8.0, 6.0], transform, entry, 11).unwrap(),
            "required radius and derived page layout are key fields"
        );
    }

    #[test]
    #[ignore = "requires native GPU; exact packed-byte oracle for horizontal sliding box blur"]
    fn horizontal_rolling_box_blur_matches_cpu_at_edges_and_page_seams() {
        use crate::gpu_mask_pages::{GpuMaskPages, PrefixAxis};
        use std::time::Duration;

        fn reference(
            input: &[u8],
            width: usize,
            height: usize,
            radius: usize,
            horizontal: bool,
        ) -> Vec<u8> {
            let mut output = vec![0; input.len()];
            for y in 0..height {
                for x in 0..width {
                    let (length, center) = if horizontal { (width, x) } else { (height, y) };
                    let start = center.saturating_sub(radius);
                    let end = center.saturating_add(radius + 1).min(length);
                    let sum = (start..end)
                        .map(|position| {
                            let index = if horizontal {
                                y * width + position
                            } else {
                                position * width + x
                            };
                            u64::from(input[index])
                        })
                        .sum::<u64>();
                    output[y * width + x] =
                        ((sum + (end - start) as u64 / 2) / (end - start) as u64) as u8;
                }
            }
            output
        }

        fn read_pages(mask: &GpuMaskPages) -> Vec<u8> {
            let context = &mask.context;
            let mut bytes = Vec::with_capacity(mask.layout.total_bytes as usize);
            for (page, span) in mask.pages.iter().zip(&mask.layout.pages) {
                let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Horizontal rolling blur oracle readback"),
                    size: span.bytes,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Copy horizontal rolling blur output"),
                        });
                encoder.copy_buffer_to_buffer(page, 0, &readback, 0, span.bytes);
                let submission = context.queue.submit([encoder.finish()]);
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
                    .unwrap();
                receiver
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap()
                    .unwrap();
                bytes.extend_from_slice(&readback.slice(..).get_mapped_range().unwrap());
            }
            bytes
        }

        for (logical_width, logical_height) in [(3, 3), (5, 3), (3, 1025)] {
            let template = frame(logical_width, logical_height);
            let source = GpuMaskPages::allocate(&template, 1_000, 0).unwrap();
            let width = source.layout.width as usize;
            let height = source.layout.height as usize;
            let input = (0..height)
                .flat_map(|y| {
                    (0..width).map(move |x| ((x * 29 + y * 47 + x * y % 251 + 13) % 256) as u8)
                })
                .collect::<Vec<_>>();
            for (page, span) in source.pages.iter().zip(&source.layout.pages) {
                let start = span.start_row as usize * width;
                let end = start + span.rows as usize * width;
                source
                    .context
                    .queue
                    .write_buffer(page, 0, &input[start..end]);
            }
            assert!(source.layout.pages.len() >= 2 || logical_height != 1025);
            for radius in [1, 2, 31, 1_000] {
                for axis in [PrefixAxis::Horizontal, PrefixAxis::Vertical] {
                    let horizontal = axis == PrefixAxis::Horizontal;
                    let prefix = source.build_prefix(axis, &|| false).unwrap();
                    let blurred = source.box_blur_stage(&prefix, radius, &|| false).unwrap();
                    assert_eq!(
                        read_pages(&blurred),
                        reference(&input, width, height, radius as usize, horizontal),
                        "logical {logical_width}x{logical_height}, axis {axis:?}, radius {radius}"
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; verifies partial, rotated, and sheared bounds keep exact clipping"]
    fn partial_rotated_and_sheared_bounds_match_cpu_oracle() -> crate::Result<()> {
        let (width, height) = (32, 24);
        let source = frame(width, height);
        let rotation = std::f64::consts::FRAC_1_SQRT_2;
        for (label, size, transform) in [
            ("partial", [24.0, 18.0], [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            (
                "rotated",
                [40.0, 40.0],
                [rotation, rotation, -rotation, rotation, 0.0, 0.0],
            ),
            ("sheared", [40.0, 32.0], [1.0, 0.25, -0.2, 1.0, -2.0, -2.0]),
        ] {
            let mut doc = editor::blank();
            let layer = &mut doc.composition_mut().layers[0];
            layer.size = size;
            layer.masks = vec![Mask {
                id: None,
                name: None,
                shape: Shape {
                    kind: "rectangle".into(),
                    points: vec![[3.0, 4.0], [20.0, 16.0]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 1.0,
                feather: 0.0,
                feather_y: None,
                expansion: 0.0,
            }];
            let expected = vector_coverage::mask(layer, size, transform, width, height)
                .ok_or_else(|| fail(format!("{label} CPU mask oracle returned no coverage")))?;
            let mask = &layer.masks[0];
            let entry = MaskStackEntry {
                shape: &mask.shape,
                inverted: mask.inverted,
                expansion: mask.expansion,
                feather: mask.feather,
                feather_y: mask.feather_y,
                opacity: mask.opacity,
                mode: MaskCombineMode::Intersect,
            };
            crate::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
            let actual =
                apply_ordered_mask_stack(&source, None, size, transform, &[entry], &|| false)?
                    .readback_image()?;
            for (index, pixel) in actual.pixels.iter().enumerate() {
                let coverage = expected.data()[index] as f32 / 255.0;
                for (channel, value) in pixel.iter().enumerate() {
                    assert!(
                        (*value - coverage).abs() <= 1.0e-6,
                        "{label} pixel {index} channel {channel}: GPU={value} CPU={coverage}"
                    );
                }
            }
            let telemetry = crate::gpu_mask_pages::take_mask_rasterization_telemetry();
            assert_eq!(
                telemetry.shape_count, 2,
                "{label} bounds must retain their rasterized clip"
            );
        }
        Ok(())
    }

    #[test]
    fn linear_dispatch_grid_wraps_columns_without_losing_tail_invocations() {
        let max = 65_535;
        let work_items = max * 64 + 17;
        let (groups_x, groups_y) = linear_dispatch_grid(work_items, 64, max).unwrap();
        assert_eq!(groups_x, max);
        assert_eq!(groups_y, 2);
        let capacity = u64::from(groups_x) * u64::from(groups_y) * 64;
        assert!(capacity >= u64::from(work_items));
        assert!(capacity - u64::from(work_items) < u64::from(groups_x) * 64);
    }

    #[test]
    fn coverage_cache_wgsl_shaders_validate() {
        for (label, source) in [
            ("coverage downsample", COVERAGE_DOWNSAMPLE_WGSL),
            ("coverage apply", APPLY_COVERAGE_WGSL),
        ] {
            let module = wgpu::naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|problem| panic!("{label} WGSL parse failed: {problem}"));
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|problem| panic!("{label} WGSL validation failed: {problem:?}"));
        }
    }

    fn frame(width: u32, height: u32) -> GpuFrame {
        frame_with_pixels(
            width,
            height,
            vec![[1.0; 4]; (width * height) as usize],
            Time::new(0, 24).unwrap(),
            false,
        )
    }

    fn frame_with_pixels(
        width: u32,
        height: u32,
        pixels: Vec<[f32; 4]>,
        time: Time,
        hdr: bool,
    ) -> GpuFrame {
        GpuFrame::upload_image(
            &Image {
                role: ImageRole::Color,
                width,
                height,
                time,
                pixels,
            },
            32,
            hdr,
        )
        .unwrap()
    }

    fn write_mask_bytes(mask: &GpuMaskPages, bytes: &[u8]) {
        assert_eq!(bytes.len() as u64, mask.layout.total_bytes);
        let width = mask.layout.width as usize;
        for (page, span) in mask.pages.iter().zip(&mask.layout.pages) {
            let start = span.start_row as usize * width;
            let end = start + span.rows as usize * width;
            mask.context.queue.write_buffer(page, 0, &bytes[start..end]);
        }
    }

    fn read_mask_bytes(mask: &GpuMaskPages) -> Vec<u8> {
        let context = &mask.context;
        let mut output = Vec::with_capacity(mask.layout.total_bytes as usize);
        for (page, span) in mask.pages.iter().zip(&mask.layout.pages) {
            let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Mask combine exact byte oracle readback"),
                size: span.bytes,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder =
                context
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("Copy mask combine exact byte output"),
                    });
            encoder.copy_buffer_to_buffer(page, 0, &readback, 0, span.bytes);
            let submission = context.queue.submit([encoder.finish()]);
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
                .unwrap();
            receiver
                .recv_timeout(Duration::from_secs(2))
                .unwrap()
                .unwrap();
            output.extend_from_slice(&readback.slice(..).get_mapped_range().unwrap());
        }
        output
    }

    fn combine_reference_byte(
        current: u8,
        next: u8,
        opacity: f64,
        mode: MaskCombineMode,
        first: bool,
    ) -> u8 {
        let next = f64::from(next) / 255.0 * opacity;
        if first {
            let value=if mode==MaskCombineMode::Occlusion{1.-next}else{next};
            return (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
        let current = f64::from(current) / 255.0;
        let combined = match mode {
            MaskCombineMode::Intersect => current * next,
            MaskCombineMode::Add => current + next - current * next,
            MaskCombineMode::Subtract|MaskCombineMode::Occlusion => current * (1.0 - next),
            MaskCombineMode::Difference => current + next - 2.0 * current * next,
            MaskCombineMode::Lighten => current.max(next),
            MaskCombineMode::Darken => current.min(next),
        };
        (combined.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
    }

    #[test]
    fn first_mask_lut_rows_are_identical_for_every_byte_and_opacity() {
        for opacity in [0.0, 0.2, 0.73, 1.0] {
            let one_dimensional = (0..=255u8)
                .map(|next| {
                    combine_reference_byte(0, next, opacity, MaskCombineMode::Intersect, true)
                })
                .collect::<Vec<_>>();
            assert_eq!(one_dimensional.len(), 256);
            for current in 0..=255u8 {
                for next in 0..=255u8 {
                    assert_eq!(
                        one_dimensional[next as usize],
                        combine_reference_byte(
                            current,
                            next,
                            opacity,
                            MaskCombineMode::Difference,
                            true,
                        ),
                        "first-mask LUT row {current}, column {next}, opacity {opacity}"
                    );
                }
            }
        }
        assert_eq!(256usize * 4, 1_024);
        assert_eq!(256usize * 256 * 4, 262_144);
    }

    #[test]
    #[ignore = "requires native GPU; exhaustively checks first-mask 1D lookup and legacy mode behavior"]
    fn first_mask_1d_lut_matches_every_byte_at_all_modes_and_opacities() -> crate::Result<()> {
        let template = frame(64, 64);
        let accumulator = GpuMaskPages::allocate(&template, 0, 0)?;
        let incoming = GpuMaskPages::allocate(&template, 0, 0)?;
        let byte_count = accumulator.layout.total_bytes as usize;
        let current = (0..byte_count)
            .map(|index| (index / 256) as u8)
            .collect::<Vec<_>>();
        let next = (0..byte_count)
            .map(|index| (index % 256) as u8)
            .collect::<Vec<_>>();
        write_mask_bytes(&incoming, &next);

        for opacity in [0.0, 0.2, 0.73, 1.0] {
            for mode in [
                MaskCombineMode::Intersect,
                MaskCombineMode::Add,
                MaskCombineMode::Subtract,
                MaskCombineMode::Difference,
                MaskCombineMode::Lighten,
                MaskCombineMode::Darken,
            ] {
                write_mask_bytes(&accumulator, &current);
                combine_in_place(&accumulator, &incoming, opacity, mode, true, &|| false)?;
                let actual = read_mask_bytes(&accumulator);
                for index in 0..byte_count {
                    let expected =
                        combine_reference_byte(current[index], next[index], opacity, mode, true);
                    assert_eq!(
                        actual[index], expected,
                        "first-mask output byte {index}, opacity {opacity}, mode {mode:?}"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; exhaustively checks the unchanged 256x256 later-mask LUT for every mode"]
    fn later_mask_2d_lut_matches_every_byte_pair_for_all_modes() -> crate::Result<()> {
        let template = frame(64, 64);
        let accumulator = GpuMaskPages::allocate(&template, 0, 0)?;
        let incoming = GpuMaskPages::allocate(&template, 0, 0)?;
        let byte_count = accumulator.layout.total_bytes as usize;
        let current = (0..byte_count)
            .map(|index| (index / 256) as u8)
            .collect::<Vec<_>>();
        let next = (0..byte_count)
            .map(|index| (index % 256) as u8)
            .collect::<Vec<_>>();
        write_mask_bytes(&incoming, &next);
        for opacity in [0.0, 0.73, 1.0] {
            for mode in [
                MaskCombineMode::Intersect,
                MaskCombineMode::Add,
                MaskCombineMode::Subtract,
                MaskCombineMode::Difference,
                MaskCombineMode::Lighten,
                MaskCombineMode::Darken,
            ] {
                write_mask_bytes(&accumulator, &current);
                combine_in_place(&accumulator, &incoming, opacity, mode, false, &|| false)?;
                let actual = read_mask_bytes(&accumulator);
                for index in 0..byte_count {
                    let expected =
                        combine_reference_byte(current[index], next[index], opacity, mode, false);
                    assert_eq!(
                        actual[index], expected,
                        "later-mask output byte {index}, opacity {opacity}, mode {mode:?}"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; verifies crop-local truncated blur windows against the CPU layer mask"]
    fn cropped_mask_domain_matches_cpu_layer_crop_edges() -> crate::Result<()> {
        let (width, height) = (18, 14);
        let crop = [2, 1, 14, 11];
        let source = frame(width, height);
        let mask_shape = Shape {
            kind: "ellipse".into(),
            points: vec![[1.0, 1.0], [11.0, 9.0]],
        };
        let entry = MaskStackEntry {
            shape: &mask_shape,
            inverted: false,
            expansion: 0.5,
            feather: 0.5,
            feather_y: None,
            opacity: 0.75,
            mode: MaskCombineMode::Intersect,
        };
        assert!(apply_ordered_mask_stack_in_crop(
            &source,
            None,
            [0.0, 10.0],
            [1.0, 0.0, 0.0, 1.0, 2.0, 1.0],
            &[entry],
            [0, 0, 0, 0],
            &|| false,
        )
        .is_err());
        assert!(apply_ordered_mask_stack_in_crop(
            &source,
            None,
            [12.0, 10.0],
            [1.0, 0.0, 0.0, 1.0, 2.0, 1.0],
            &[entry],
            [0, 0, 19, 14],
            &|| false,
        )
        .is_err());
        assert!(apply_ordered_mask_stack_in_crop(
            &source,
            None,
            [12.0, 10.0],
            [1.0, 0.0, 0.0, 1.0, 2.0, 1.0],
            &[entry],
            [0, 0, 0, 0],
            &|| true,
        )
        .is_err());
        crate::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        let actual = apply_ordered_mask_stack_in_crop(
            &source,
            None,
            [12.0, 10.0],
            [1.0, 0.0, 0.0, 1.0, 2.0, 1.0],
            &[entry],
            crop,
            &|| false,
        )?
        .readback_image()?;

        let mut document = editor::blank();
        let layer = &mut document.composition_mut().layers[0];
        layer.size = [12.0, 10.0];
        layer.masks = vec![Mask {
            id: None,
            name: None,
            shape: mask_shape,
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.75,
            feather: 0.5,
            feather_y: None,
            expansion: 0.5,
        }];
        let expected = vector_coverage::mask(
            layer,
            [12.0, 10.0],
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            crop[2] - crop[0],
            crop[3] - crop[1],
        )
        .ok_or_else(|| fail("CPU crop-domain mask oracle returned no coverage"))?;
        let mismatch = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .find(|&(x, y)| {
                let expected_alpha = if x >= crop[0] && x < crop[2] && y >= crop[1] && y < crop[3] {
                    let local = ((y - crop[1]) * (crop[2] - crop[0]) + (x - crop[0])) as usize;
                    expected.data()[local] as f32 / 255.0
                } else {
                    0.0
                };
                (actual.pixels[(y * width + x) as usize][3] - expected_alpha).abs() > 1e-6
            });
        assert_eq!(mismatch, None, "cropped GPU mask differs from CPU domain");
        assert_eq!(actual.pixels[(width + 5) as usize][3], 47.0 / 255.0);
        let telemetry = crate::gpu_mask_pages::take_mask_rasterization_telemetry();
        assert_eq!(
            telemetry.shape_count, 1,
            "crop-local identity bounds are covered by the output domain"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; proves filtered page reuse across opacity and mode edits"]
    fn filtered_mask_cache_reuses_across_opacity_and_mode_changes() -> crate::Result<()> {
        purge_mask_coverage_cache();
        let (width, height) = (7, 5);
        let first_pixels = (0..width * height)
            .map(|index| {
                [
                    0.12 + index as f32 * 0.003,
                    0.08,
                    0.04,
                    0.35 + index as f32 * 0.005,
                ]
            })
            .collect::<Vec<_>>();
        let second_pixels = (0..width * height)
            .map(|index| [0.55 + index as f32 * 0.002, 0.2, 0.11, 0.7])
            .collect::<Vec<_>>();
        let first_source = frame_with_pixels(
            width,
            height,
            first_pixels.clone(),
            Time::new(0, 24).unwrap(),
            true,
        );
        let second_source = frame_with_pixels(
            width,
            height,
            second_pixels.clone(),
            Time::new(17, 24).unwrap(),
            true,
        );
        first_source
            .context()
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        let baseline = first_source.context().transient_usage().unwrap().0;
        let shape_a = Shape {
            kind: "ellipse".into(),
            points: vec![[0.25, 0.3], [6.7, 4.8]],
        };
        let shape_b = Shape {
            kind: "rectangle".into(),
            points: vec![[1.1, 0.7], [5.8, 4.4]],
        };
        let transform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let mut doc = editor::blank();
        doc.composition_mut().width = width;
        doc.composition_mut().height = height;
        let layer = &mut doc.composition_mut().layers[0];
        layer.size = [f64::from(width), f64::from(height)];
        layer.masks = vec![
            Mask {
                id: Some("mask-a".into()),
                name: Some("First".into()),
                shape: shape_a.clone(),
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 0.78,
                feather: 0.75,
                feather_y: None,
                expansion: 0.5,
            },
            Mask {
                id: Some("mask-b".into()),
                name: Some("Second".into()),
                shape: shape_b.clone(),
                inverted: true,
                enabled: true,
                mode: "subtract".into(),
                opacity: 0.62,
                feather: 0.5,
                feather_y: None,
                expansion: -0.25,
            },
        ];
        let first_entries = [
            MaskStackEntry {
                shape: &shape_a,
                inverted: false,
                expansion: 0.5,
                feather: 0.75,
                feather_y: None,
                opacity: 0.78,
                mode: MaskCombineMode::Intersect,
            },
            MaskStackEntry {
                shape: &shape_b,
                inverted: true,
                expansion: -0.25,
                feather: 0.5,
                feather_y: None,
                opacity: 0.62,
                mode: MaskCombineMode::Subtract,
            },
        ];
        let first_expected = vector_coverage::mask(
            &doc.composition().layers[0],
            [f64::from(width), f64::from(height)],
            transform,
            width,
            height,
        )
        .unwrap();
        crate::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        crate::render::reset_cpu_pixel_path_counters();
        let first_frame = apply_ordered_mask_stack(
            &first_source,
            None,
            [f64::from(width), f64::from(height)],
            transform,
            &first_entries,
            &|| false,
        )?;
        let first_output = first_frame.readback_image()?;
        for (index, pixel) in first_output.pixels.iter().enumerate() {
            let coverage = f32::from(first_expected.data()[index]) / 255.0;
            for channel in 0..4 {
                assert!(
                    (pixel[channel] - first_pixels[index][channel] * coverage).abs() <= 1e-6,
                    "first filtered-cache pixel {index}, channel {channel}"
                );
            }
        }
        drop(first_frame);

        let second_layer = &mut doc.composition_mut().layers[0];
        second_layer.masks[0].id = Some("renamed-a".into());
        second_layer.masks[0].name = Some("Renamed first".into());
        second_layer.masks[0].opacity = 0.41;
        second_layer.masks[1].id = Some("renamed-b".into());
        second_layer.masks[1].name = Some("Renamed second".into());
        second_layer.masks[1].opacity = 0.87;
        second_layer.masks[1].mode = "add".into();
        let second_entries = [
            MaskStackEntry {
                opacity: 0.41,
                ..first_entries[0]
            },
            MaskStackEntry {
                opacity: 0.87,
                mode: MaskCombineMode::Add,
                ..first_entries[1]
            },
        ];
        let second_expected = vector_coverage::mask(
            &doc.composition().layers[0],
            [f64::from(width), f64::from(height)],
            transform,
            width,
            height,
        )
        .unwrap();
        let second_frame = apply_ordered_mask_stack(
            &second_source,
            None,
            [f64::from(width), f64::from(height)],
            transform,
            &second_entries,
            &|| false,
        )?;
        let second_output = second_frame.readback_image()?;
        for (index, pixel) in second_output.pixels.iter().enumerate() {
            let coverage = f32::from(second_expected.data()[index]) / 255.0;
            for channel in 0..4 {
                assert!(
                    (pixel[channel] - second_pixels[index][channel] * coverage).abs() <= 1e-6,
                    "second filtered-cache pixel {index}, channel {channel}"
                );
            }
        }
        assert_eq!(
            crate::render::cpu_pixel_path_counters(),
            crate::render::CpuPixelPathCounters::default()
        );
        drop(second_frame);
        let telemetry = crate::gpu_mask_pages::take_mask_rasterization_telemetry();
        assert_eq!(telemetry.filtered_mask_cache_misses, 2);
        assert_eq!(telemetry.filtered_mask_cache_hits, 2);
        assert!(telemetry.filtered_mask_cache_bytes > 0);
        assert_eq!(telemetry.coverage_cache_misses, 2);
        assert_eq!(telemetry.coverage_cache_hits, 0);

        let non_color = GpuFrame::upload_image(
            &Image {
                role: ImageRole::Normal,
                width,
                height,
                time: Time::new(17, 24).unwrap(),
                pixels: second_pixels,
            },
            32,
            true,
        )?;
        let refused = match apply_ordered_mask_stack(
            &non_color,
            None,
            [f64::from(width), f64::from(height)],
            transform,
            &second_entries,
            &|| false,
        ) {
            Ok(_) => panic!("non-color source was accepted through a mask cache hit"),
            Err(error) => error,
        };
        assert_eq!(refused.code, "GPU_VECTOR_ERROR");

        let context = first_source.context();
        let required_radius = 2;
        let key = filtered_mask_cache_key(
            &first_source,
            [f64::from(width), f64::from(height)],
            transform,
            first_entries[0],
            required_radius,
        )
        .unwrap();
        let layout = filtered_mask_page_layout(&first_source, required_radius).unwrap();
        let retained_mask = cached_filtered_mask(
            &key,
            &context,
            &layout,
            FILTERED_MASK_CACHE_GENERATION.load(Ordering::Acquire),
        )
        .expect("filtered mask should remain cached until purge");
        let stale_generation = FILTERED_MASK_CACHE_GENERATION.load(Ordering::Acquire);
        purge_mask_coverage_cache();
        assert_eq!(filtered_mask_cache_bytes(), 0);
        let stale_publication = cache_filtered_mask(key, retained_mask.clone(), stale_generation);
        assert!(Arc::ptr_eq(&stale_publication, &retained_mask));
        assert_eq!(filtered_mask_cache_bytes(), 0);
        drop(stale_publication);
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        assert_eq!(
            context.transient_usage().unwrap().0,
            baseline + layout.total_bytes,
            "local Arc keeps filtered pages and their reservation alive across purge"
        );
        drop(retained_mask);
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        assert_eq!(context.transient_usage().unwrap().0, baseline);

        assert_eq!(filtered_mask_cache_bytes(), 0);
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; verifies filtered-page cache admission eviction before mask allocation"]
    fn filtered_mask_cache_is_evicted_on_transient_pressure() -> crate::Result<()> {
        purge_mask_coverage_cache();
        let (width, height) = (9, 7);
        let source = frame(width, height);
        let context = source.context();
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        let baseline = context.transient_usage()?.0;
        let shape = Shape {
            kind: "ellipse".into(),
            points: vec![[0.5, 0.5], [8.4, 6.5]],
        };
        let entry = MaskStackEntry {
            shape: &shape,
            inverted: false,
            expansion: 0.5,
            feather: 0.75,
            feather_y: None,
            opacity: 0.6,
            mode: MaskCombineMode::Intersect,
        };
        let rendered = apply_ordered_mask_stack(
            &source,
            None,
            [f64::from(width), f64::from(height)],
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            &[entry],
            &|| false,
        )?;
        rendered.readback_image()?;
        drop(rendered);
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        let retained = filtered_mask_cache_bytes();
        assert!(retained > 0);
        let (used, limit, _) = context.transient_usage()?;
        assert!(used >= retained);
        assert!(used < limit);

        let impossible = context.reserve_transient(limit + 1, "oversized test request");
        assert!(impossible.is_err());
        assert_eq!(filtered_mask_cache_bytes(), retained);

        // This request fails against current usage but fits after releasing
        // the cached page reservation through its queue completion callback.
        let request = limit - used + 1;
        assert!(request <= limit);
        let reservation = context.reserve_transient(request, "cache pressure test")?;
        assert_eq!(reservation.bytes(), request);
        assert_eq!(filtered_mask_cache_bytes(), 0);
        drop(reservation);
        purge_mask_coverage_cache();
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        assert_eq!(context.transient_usage()?.0, baseline);
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; verifies zero filtered-cache capacity preserves GPU output"]
    fn filtered_mask_cache_zero_capacity_uses_exact_gpu_fallback() -> crate::Result<()> {
        purge_mask_coverage_cache();
        let (width, height) = (11, 9);
        let source = frame(width, height);
        let shape = Shape {
            kind: "rectangle".into(),
            points: vec![[1.2, 1.1], [9.6, 7.8]],
        };
        let entry = MaskStackEntry {
            shape: &shape,
            inverted: true,
            expansion: -0.5,
            feather: 0.5,
            feather_y: None,
            opacity: 0.7,
            mode: MaskCombineMode::Intersect,
        };
        let mut doc = editor::blank();
        doc.composition_mut().width = width;
        doc.composition_mut().height = height;
        let layer = &mut doc.composition_mut().layers[0];
        layer.size = [f64::from(width), f64::from(height)];
        layer.masks = vec![Mask {
            id: Some("zero-cap".into()),
            name: Some("Zero cap".into()),
            shape: shape.clone(),
            inverted: entry.inverted,
            enabled: true,
            mode: "intersect".into(),
            opacity: entry.opacity,
            feather: entry.feather,
            feather_y: entry.feather_y,
            expansion: entry.expansion,
        }];
        let expected = vector_coverage::mask(
            layer,
            [f64::from(width), f64::from(height)],
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            width,
            height,
        )
        .unwrap();
        FILTERED_MASK_TEST_LIMIT.with(|limit| limit.set(Some(0)));
        crate::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        let result = apply_ordered_mask_stack(
            &source,
            None,
            [f64::from(width), f64::from(height)],
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            &[entry],
            &|| false,
        );
        FILTERED_MASK_TEST_LIMIT.with(|limit| limit.set(None));
        let actual = result?.readback_image()?;
        for (index, pixel) in actual.pixels.iter().enumerate() {
            let coverage = f32::from(expected.data()[index]) / 255.0;
            assert!((pixel[3] - coverage).abs() <= 1.0e-6);
        }
        let telemetry = crate::gpu_mask_pages::take_mask_rasterization_telemetry();
        assert_eq!(telemetry.filtered_mask_cache_hits, 0);
        assert_eq!(telemetry.filtered_mask_cache_misses, 1);
        assert_eq!(telemetry.filtered_mask_cache_bytes, 0);
        purge_mask_coverage_cache();
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; confirms cancellation before cache publication"]
    fn canceled_filtered_mask_is_not_published() -> crate::Result<()> {
        purge_mask_coverage_cache();
        let source = frame(8, 6);
        let shape = Shape {
            kind: "rectangle".into(),
            points: vec![[50.0, 50.0], [55.0, 55.0]],
        };
        let entry = MaskStackEntry {
            shape: &shape,
            inverted: false,
            expansion: 0.0,
            feather: 0.0,
            feather_y: None,
            opacity: 1.0,
            mode: MaskCombineMode::Intersect,
        };
        let checks = std::sync::atomic::AtomicUsize::new(0);
        let result = apply_ordered_mask_stack(
            &source,
            None,
            [8.0, 6.0],
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            &[entry],
            &|| checks.fetch_add(1, Ordering::SeqCst) >= 3,
        );
        let error = match result {
            Ok(_) => panic!("canceled mask render was accepted"),
            Err(error) => error,
        };
        assert_eq!(error.code, "RENDER_SUPERSEDED");
        assert_eq!(filtered_mask_cache_bytes(), 0);
        purge_mask_coverage_cache();
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; checks source-independent cached R32Float coverage, HDR/alpha output, key invalidation, and purge"]
    fn cached_mask_coverage_reuses_across_sources_and_invalidates_exactly() {
        purge_mask_coverage_cache();
        let (width, height) = (9, 7);
        let first_source = frame_with_pixels(
            width,
            height,
            (0..width * height)
                .map(|index| {
                    if index == 0 {
                        [0.0, 0.0, 0.0, 0.0]
                    } else {
                        [0.13 + index as f32 * 0.001, 0.07, 0.03, 0.5]
                    }
                })
                .collect(),
            Time::new(0, 24).unwrap(),
            true,
        );
        let second_source = frame_with_pixels(
            width,
            height,
            (0..width * height)
                .map(|index| [1.1 + index as f32 * 0.002, 0.42, 0.18, 1.25])
                .collect(),
            Time::new(19, 24).unwrap(),
            true,
        );
        let resource_baseline = first_source.context().gpu_resource_usage().unwrap();
        let shape = Shape {
            kind: "ellipse".into(),
            points: vec![[0.4, 0.25], [8.7, 6.8]],
        };
        let entry = MaskStackEntry {
            shape: &shape,
            inverted: false,
            expansion: 0.0,
            feather: 0.0,
            feather_y: None,
            opacity: 0.73,
            mode: MaskCombineMode::Intersect,
        };
        let transform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let mut document = editor::blank();
        document.composition_mut().width = width;
        document.composition_mut().height = height;
        let layer = &mut document.composition_mut().layers[0];
        layer.size = [f64::from(width), f64::from(height)];
        layer.masks = vec![Mask {
            id: None,
            name: None,
            shape: shape.clone(),
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.73,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        }];
        let expected = vector_coverage::mask(
            layer,
            [f64::from(width), f64::from(height)],
            transform,
            width,
            height,
        )
        .unwrap();

        let key = mask_coverage_cache_key(
            &first_source,
            None,
            [f64::from(width), f64::from(height)],
            transform,
            &[entry],
        )
        .unwrap();
        assert_eq!(
            key,
            mask_coverage_cache_key(
                &second_source,
                None,
                [f64::from(width), f64::from(height)],
                transform,
                &[entry],
            )
            .unwrap(),
            "source pixels and frame time are deliberately outside the coverage key"
        );
        let changed_entry = MaskStackEntry {
            opacity: 0.72,
            ..entry
        };
        assert_ne!(
            key,
            mask_coverage_cache_key(
                &first_source,
                None,
                [f64::from(width), f64::from(height)],
                transform,
                &[changed_entry],
            )
            .unwrap()
        );
        let other_shape = Shape {
            kind: "ellipse".into(),
            points: vec![[0.5, 0.25], [8.7, 6.8]],
        };
        let other_entry = MaskStackEntry {
            shape: &other_shape,
            ..entry
        };
        assert_ne!(
            key,
            mask_coverage_cache_key(
                &first_source,
                None,
                [f64::from(width), f64::from(height)],
                transform,
                &[other_entry],
            )
            .unwrap()
        );
        let shape2 = Shape {
            kind: "rectangle".into(),
            points: vec![[1.0, 1.0], [8.0, 6.0]],
        };
        let entry2 = MaskStackEntry {
            shape: &shape2,
            inverted: true,
            expansion: 0.25,
            feather: 0.5,
            feather_y: None,
            opacity: 0.8,
            mode: MaskCombineMode::Add,
        };
        assert_ne!(
            mask_coverage_cache_key(
                &first_source,
                None,
                [f64::from(width), f64::from(height)],
                transform,
                &[entry, entry2],
            )
            .unwrap(),
            mask_coverage_cache_key(
                &first_source,
                None,
                [f64::from(width), f64::from(height)],
                transform,
                &[entry2, entry],
            )
            .unwrap(),
            "mask stack order affects cached coverage"
        );
        assert_ne!(
            key,
            mask_coverage_cache_key(
                &first_source,
                None,
                [f64::from(width), f64::from(height)],
                [1.0, 0.0, 0.0, 1.0, 0.25, 0.0],
                &[entry],
            )
            .unwrap()
        );
        assert_ne!(
            key,
            mask_coverage_cache_key(
                &first_source,
                None,
                [f64::from(width) + 1.0, f64::from(height)],
                transform,
                &[entry],
            )
            .unwrap()
        );

        crate::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        let first_frame = apply_ordered_mask_stack(
            &first_source,
            None,
            [f64::from(width), f64::from(height)],
            transform,
            &[entry],
            &|| false,
        )
        .unwrap();
        assert_eq!(first_frame.role(), ImageRole::Color);
        assert_eq!(first_frame.depth(), 32);
        assert!(first_frame.hdr());
        assert_eq!(first_frame.time(), Time::new(0, 24).unwrap());
        let first = first_frame.readback_image().unwrap();
        assert!(first_source.hdr());
        for (index, pixel) in first.pixels.iter().enumerate() {
            let coverage = expected.data()[index] as f32 / 255.0;
            let source = if index == 0 {
                [0.0, 0.0, 0.0, 0.0]
            } else {
                [0.13 + index as f32 * 0.001, 0.07, 0.03, 0.5]
            };
            for channel in 0..4 {
                assert!(
                    (pixel[channel] - source[channel] * coverage).abs() <= 2e-6,
                    "first cached mask source pixel {index} channel {channel}: {} != {}",
                    pixel[channel],
                    source[channel] * coverage
                );
            }
        }
        drop(first_frame);
        let second_frame = apply_ordered_mask_stack(
            &second_source,
            None,
            [f64::from(width), f64::from(height)],
            transform,
            &[entry],
            &|| false,
        )
        .unwrap();
        assert_eq!(second_frame.time(), Time::new(19, 24).unwrap());
        assert_eq!(second_frame.role(), ImageRole::Color);
        assert_eq!(second_frame.depth(), 32);
        assert!(second_frame.hdr());
        let second = second_frame.readback_image().unwrap();
        for (index, pixel) in second.pixels.iter().enumerate() {
            let coverage = expected.data()[index] as f32 / 255.0;
            let source = [1.1 + index as f32 * 0.002, 0.42, 0.18, 1.25];
            for channel in 0..4 {
                assert!(
                    (pixel[channel] - source[channel] * coverage).abs() <= 2e-6,
                    "second cached mask source pixel {index} channel {channel}: {} != {}",
                    pixel[channel],
                    source[channel] * coverage
                );
            }
        }
        drop(second_frame);
        let telemetry = crate::gpu_mask_pages::take_mask_rasterization_telemetry();
        assert_eq!(telemetry.coverage_cache_misses, 1);
        assert_eq!(telemetry.coverage_cache_hits, 1);
        assert_eq!(
            telemetry.coverage_cache_bytes,
            u64::from(width * height) * 4
        );

        let stale_generation = MASK_COVERAGE_CACHE_GENERATION.load(Ordering::Acquire);
        let stale_coverage = cached_mask_coverage(&key, &first_source.context(), stale_generation)
            .expect("first render should publish coverage");
        purge_mask_coverage_cache();
        let _ = cache_mask_coverage(key.clone(), stale_coverage, stale_generation);
        assert_eq!(
            mask_coverage_cache_bytes(),
            0,
            "purged work cannot republish stale coverage"
        );
        first_source
            .context()
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        let after_purge = first_source.context().gpu_resource_usage().unwrap();
        assert_eq!(
            after_purge.tracked_textures.current_bytes,
            resource_baseline.tracked_textures.current_bytes
        );
        assert_eq!(
            after_purge.transient_reservations.current_bytes,
            resource_baseline.transient_reservations.current_bytes
        );

        crate::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        let inflight = apply_ordered_mask_stack(
            &second_source,
            None,
            [f64::from(width), f64::from(height)],
            transform,
            &[entry],
            &|| false,
        )
        .unwrap();
        let telemetry = crate::gpu_mask_pages::take_mask_rasterization_telemetry();
        assert_eq!(telemetry.coverage_cache_hits, 0);
        assert_eq!(telemetry.coverage_cache_misses, 1);
        // Purging drops the cache owner immediately, while the returned frame
        // and submitted apply retain resources until their owners/work finish.
        purge_mask_coverage_cache();
        first_source
            .context()
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        drop(inflight);
        first_source
            .context()
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        let after_inflight_release = first_source.context().gpu_resource_usage().unwrap();
        assert_eq!(
            after_inflight_release.tracked_textures.current_bytes,
            resource_baseline.tracked_textures.current_bytes
        );
        assert_eq!(
            after_inflight_release.transient_reservations.current_bytes,
            resource_baseline.transient_reservations.current_bytes
        );

        // A deliberately tiny cache allowance exercises the supported GPU
        // direct-downsample fallback under cache pressure without disabling
        // the mask or changing its coverage math.
        MASK_COVERAGE_TEST_LIMIT.with(|limit| limit.set(Some(0)));
        crate::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        let fallback_result = apply_ordered_mask_stack(
            &second_source,
            None,
            [f64::from(width), f64::from(height)],
            transform,
            &[entry],
            &|| false,
        );
        MASK_COVERAGE_TEST_LIMIT.with(|limit| limit.set(None));
        let fallback = fallback_result.unwrap().readback_image().unwrap();
        for (index, pixel) in fallback.pixels.iter().enumerate() {
            let expected_coverage = expected.data()[index] as f32 / 255.0;
            let source = [1.1 + index as f32 * 0.002, 0.42, 0.18, 1.25];
            for channel in 0..4 {
                assert!(
                    (pixel[channel] - source[channel] * expected_coverage).abs() <= 2e-6,
                    "GPU fallback under cache pressure pixel {index} channel {channel}"
                );
            }
        }
        let telemetry = crate::gpu_mask_pages::take_mask_rasterization_telemetry();
        assert_eq!(telemetry.coverage_cache_hits, 0);
        assert_eq!(telemetry.coverage_cache_misses, 1);
        assert_eq!(telemetry.coverage_cache_bytes, 0);
        purge_mask_coverage_cache();
    }

    #[test]
    #[ignore = "requires native GPU; checks one ordered mask-shape submission and exact tiled coverage"]
    fn tiled_mask_shape_uses_one_submission_and_matches_every_pixel() {
        let (width, height) = (129, 131);
        let source = frame(width, height);
        let mut document = editor::blank();
        document.composition_mut().width = width;
        document.composition_mut().height = height;
        let layer = &mut document.composition_mut().layers[0];
        layer.size = [f64::from(width), f64::from(height)];
        layer.masks = vec![Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "rectangle".into(),
                points: vec![[0.25, 0.5], [128.5, 130.25]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.73,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        }];
        let expected = vector_coverage::mask(
            layer,
            layer.size,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            width,
            height,
        )
        .unwrap();
        let entry = MaskStackEntry {
            shape: &layer.masks[0].shape,
            inverted: false,
            expansion: 0.0,
            feather: 0.0,
            feather_y: None,
            opacity: 0.73,
            mode: MaskCombineMode::Intersect,
        };

        crate::gpu_mask_pages::reset_mask_rasterize_submissions();
        crate::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        let actual = apply_ordered_mask_stack(
            &source,
            None,
            layer.size,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            &[entry],
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        // The full-domain layer bounds are implicit, so only the explicit mask
        // is rasterized. Its page-clear and batched coverage/pack submissions
        // stay constant across four coverage tiles, plus the accumulator clear.
        assert_eq!(crate::gpu_mask_pages::mask_rasterize_submissions(), 3);
        let telemetry = crate::gpu_mask_pages::take_mask_rasterization_telemetry();
        assert_eq!(telemetry.shape_count, 1);
        assert_eq!(telemetry.tile_count, 4);
        assert_eq!(telemetry.candidate_tile_count, 4);
        assert_eq!(telemetry.skipped_tile_count, 0);
        assert_eq!(telemetry.page_clear_submit_count, 2);
        assert_eq!(telemetry.batched_shape_submit_count, 1);
        assert_eq!(telemetry.empty_submit_count, 0);
        for (index, pixel) in actual.pixels.iter().enumerate() {
            let coverage = expected.data()[index] as f32 / 255.0;
            for (channel, actual_channel) in pixel.iter().enumerate() {
                let expected_channel = coverage;
                assert!(
                    (actual_channel - expected_channel).abs() <= 1e-6,
                    "tiled mask pixel {index}, channel {channel}: GPU={} CPU={expected_channel}, coverage={}",
                    actual_channel,
                    expected.data()[index]
                );
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks conservative ROI tile omission across clipping, shear, seams, and inversion"]
    fn roi_mask_tile_skip_preserves_clipped_sheared_and_inverted_pixels() {
        let (width, height) = (257, 129);
        let source = frame(width, height);
        let mut document = editor::blank();
        document.composition_mut().width = width;
        document.composition_mut().height = height;
        let layer = &mut document.composition_mut().layers[0];
        layer.size = [f64::from(width), f64::from(height)];
        layer.shape = Some(Shape {
            kind: "rectangle".into(),
            points: vec![[-15.0, -8.0], [45.0, 30.0]],
        });
        // After this affine shear/translation the mask crosses the first
        // 128-composition-pixel tile seam while remaining mostly offscreen.
        layer.masks = vec![Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "rectangle".into(),
                points: vec![[124.0, 14.0], [132.0, 19.0]],
            },
            inverted: true,
            enabled: true,
            mode: "subtract".into(),
            opacity: 0.73,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        }];
        let transform = [1.0, 0.15, 0.25, 1.0, -3.0, 7.0];
        let expected = vector_coverage::mask(layer, layer.size, transform, width, height).unwrap();
        let entry = MaskStackEntry {
            shape: &layer.masks[0].shape,
            inverted: true,
            expansion: 0.0,
            feather: 0.0,
            feather_y: None,
            opacity: 0.73,
            mode: MaskCombineMode::Subtract,
        };
        crate::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        let actual = apply_ordered_mask_stack(
            &source,
            layer.shape.as_ref(),
            layer.size,
            transform,
            &[entry],
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for (index, pixel) in actual.pixels.iter().enumerate() {
            let expected_coverage = expected.data()[index] as f32 / 255.0;
            for (channel, actual_channel) in pixel.iter().enumerate() {
                assert!(
                    (actual_channel - expected_coverage).abs() <= 1e-6,
                    "ROI clipped/sheared mask pixel {index}, channel {channel}: GPU={} CPU={expected_coverage} coverage={}",
                    actual_channel,
                    expected.data()[index]
                );
            }
        }
        let telemetry = crate::gpu_mask_pages::take_mask_rasterization_telemetry();
        assert!(telemetry.shape_count >= 3);
        assert!(telemetry.skipped_tile_count > 0);
        assert!(telemetry.candidate_tile_count > telemetry.tile_count);
        assert_eq!(
            telemetry.candidate_tile_count,
            telemetry.tile_count + telemetry.skipped_tile_count
        );

        // Full-canvas layer bounds are implicit. The entirely offscreen
        // inverted mask is skipped in every candidate tile and contributes no
        // mask raster submission before inversion and combination.
        let mut offscreen_document = editor::blank();
        offscreen_document.composition_mut().width = width;
        offscreen_document.composition_mut().height = height;
        let offscreen_layer = &mut offscreen_document.composition_mut().layers[0];
        offscreen_layer.size = [f64::from(width), f64::from(height)];
        offscreen_layer.masks = vec![Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "rectangle".into(),
                points: vec![[-200.0, -180.0], [-100.0, -90.0]],
            },
            inverted: true,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        }];
        let offscreen_expected = vector_coverage::mask(
            offscreen_layer,
            offscreen_layer.size,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            width,
            height,
        )
        .unwrap();
        let offscreen_entry = MaskStackEntry {
            shape: &offscreen_layer.masks[0].shape,
            inverted: true,
            expansion: 0.0,
            feather: 0.0,
            feather_y: None,
            opacity: 1.0,
            mode: MaskCombineMode::Intersect,
        };
        crate::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        let offscreen_actual = apply_ordered_mask_stack(
            &source,
            None,
            offscreen_layer.size,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            &[offscreen_entry],
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for (index, pixel) in offscreen_actual.pixels.iter().enumerate() {
            let expected_coverage = offscreen_expected.data()[index] as f32 / 255.0;
            for (channel, actual_channel) in pixel.iter().enumerate() {
                assert!(
                    (actual_channel - expected_coverage).abs() <= 1e-6,
                    "ROI offscreen inverted pixel {index}, channel {channel}: GPU={} CPU={expected_coverage}",
                    actual_channel
                );
            }
        }
        let telemetry = crate::gpu_mask_pages::take_mask_rasterization_telemetry();
        assert_eq!(telemetry.shape_count, 1);
        assert_eq!(telemetry.candidate_tile_count, 6);
        assert_eq!(telemetry.tile_count, 0);
        assert_eq!(telemetry.skipped_tile_count, 6);
        assert_eq!(telemetry.batched_shape_submit_count, 0);
        assert_eq!(telemetry.empty_submit_count, 0);
    }

    #[test]
    #[ignore = "requires native GPU; verifies cancellation drops an unsubmitted multi-tile encoder and reservations"]
    fn tiled_mask_cancellation_before_final_submit_releases_reservations() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let (width, height) = (129, 131);
        let source = frame(width, height);
        let context = source.context();
        let baseline = context.gpu_resource_usage().unwrap();
        let shape = Shape {
            kind: "rectangle".into(),
            points: vec![[0.0, 0.0], [f64::from(width), f64::from(height)]],
        };
        let checks = AtomicUsize::new(0);
        crate::gpu_mask_pages::reset_mask_rasterize_submissions();
        crate::gpu_mask_pages::reset_mask_rasterization_telemetry(true);
        let result = rasterize_shape(&source, &shape, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0, &|| {
            checks.fetch_add(1, Ordering::SeqCst) >= 6
        });
        assert!(result.is_err(), "cancellation should stop before tile two");
        assert_eq!(checks.load(Ordering::SeqCst), 7);
        // Page initialization was submitted, but the partially encoded tile
        // batch was dropped before queue submission.
        assert_eq!(crate::gpu_mask_pages::mask_rasterize_submissions(), 1);
        let telemetry = crate::gpu_mask_pages::take_mask_rasterization_telemetry();
        assert_eq!(telemetry.shape_count, 1);
        assert_eq!(telemetry.tile_count, 4);
        assert_eq!(telemetry.page_clear_submit_count, 1);
        assert_eq!(telemetry.batched_shape_submit_count, 0);
        assert_eq!(telemetry.empty_submit_count, 0);
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        let after = context.gpu_resource_usage().unwrap();
        assert_eq!(
            after.tracked_textures.current_bytes,
            baseline.tracked_textures.current_bytes
        );
        assert_eq!(
            after.transient_reservations.current_bytes,
            baseline.transient_reservations.current_bytes
        );
        assert_eq!(
            after.transient_reservations.reservation_count,
            baseline.transient_reservations.reservation_count
        );
    }

    #[test]
    #[ignore = "requires native GPU; verifies ordered mask page composition"]
    fn ordered_stack_matches_cpu_across_page_seam_and_odd_canvas_size() {
        let (width, height) = (7, 1_030);
        let mut document = editor::blank();
        document.composition_mut().width = width;
        document.composition_mut().height = height;
        let layer = &mut document.composition_mut().layers[0];
        layer.size = [f64::from(width), f64::from(height)];
        layer.shape = Some(Shape {
            kind: "ellipse".into(),
            points: vec![[0.35, 2.4], [6.8, 1_027.5]],
        });
        layer.masks = vec![
            Mask {
                id: None,
                name: None,
                shape: Shape {
                    kind: "rectangle".into(),
                    points: vec![[0.0, 1_012.0], [7.0, 1_030.0]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 0.5,
                feather: 0.25,
                feather_y: None,
                expansion: 0.0,
            },
            Mask {
                id: None,
                name: None,
                shape: Shape {
                    kind: "rectangle".into(),
                    points: vec![[1.0, 1_018.0], [5.5, 1_030.0]],
                },
                inverted: true,
                enabled: true,
                mode: "add".into(),
                opacity: 0.5,
                feather: 0.0,
                feather_y: None,
                expansion: -0.25,
            },
        ];
        let expected = vector_coverage::mask(
            layer,
            layer.size,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            width,
            height,
        )
        .unwrap();
        let entries = layer
            .masks
            .iter()
            .map(|mask| MaskStackEntry {
                shape: &mask.shape,
                inverted: mask.inverted,
                expansion: mask.expansion,
                feather: mask.feather,
                feather_y: mask.feather_y,
                opacity: mask.opacity,
                mode: match mask.mode.as_str() {
                    "add" => MaskCombineMode::Add,
                    "subtract" => MaskCombineMode::Subtract,
                    "difference" => MaskCombineMode::Difference,
                    "lighten" => MaskCombineMode::Lighten,
                    "darken" => MaskCombineMode::Darken,
                    _ => MaskCombineMode::Intersect,
                },
            })
            .collect::<Vec<_>>();
        let source_pixels = (0..width * height)
            .map(|index| {
                let red = 0.2 + (index % 7) as f32 * 0.03;
                [red * 0.5, 0.15, 0.04, 0.5]
            })
            .collect::<Vec<_>>();
        let source = GpuFrame::upload_image(
            &Image {
                role: ImageRole::Color,
                width,
                height,
                time: Time::new(0, 24).unwrap(),
                pixels: source_pixels.clone(),
            },
            32,
            false,
        )
        .unwrap();
        let actual = apply_ordered_mask_stack(
            &source,
            layer.shape.as_ref(),
            layer.size,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            &entries,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for (index, pixel) in actual.pixels.iter().enumerate() {
            let coverage = expected.data()[index] as f32 / 255.0;
            for (channel, source_channel) in source_pixels[index].iter().enumerate() {
                let expected_channel = *source_channel * coverage;
                assert!(
                    (pixel[channel] - expected_channel).abs() < 1e-6,
                    "masked color differs at pixel {index}, channel {channel}: GPU={} CPU={expected_channel}",
                    pixel[channel]
                );
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks maximum legal mask expansion and feather"]
    fn maximum_mask_controls_match_clipped_cpu_windows_on_tiny_canvas() {
        let (width, height) = (2, 1);
        let mut document = editor::blank();
        document.composition_mut().width = width;
        document.composition_mut().height = height;
        let layer = &mut document.composition_mut().layers[0];
        layer.size = [2.0, 1.0];
        layer.masks = vec![Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "rectangle".into(),
                points: vec![[0.0, 0.0], [2.0, 1.0]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.5,
            feather: 500.0,
            feather_y: None,
            expansion: 500.0,
        }];
        let expected = vector_coverage::mask(
            layer,
            layer.size,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            width,
            height,
        )
        .unwrap();
        let entries = [MaskStackEntry {
            shape: &layer.masks[0].shape,
            inverted: false,
            expansion: 500.0,
            feather: 500.0,
            feather_y: None,
            opacity: 0.5,
            mode: MaskCombineMode::Intersect,
        }];
        let actual = apply_ordered_mask_stack(
            &frame(width, height),
            None,
            layer.size,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            &entries,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for (index, pixel) in actual.pixels.iter().enumerate() {
            let actual_byte = (pixel[3] * 255.0 + 0.5).floor() as u8;
            assert_eq!(actual_byte, expected.data()[index]);
        }
    }

    #[test]
    #[ignore = "requires native GPU; verifies large odd mask-page dispatch across the device X bound"]
    fn large_odd_mask_pages_wrap_dispatch_and_match_cpu_samples() {
        let (width, height) = (1_921, 1_081);
        let source_pixels = vec![[0.25, 0.5, 0.75, 1.0]; (width * height) as usize];
        let source = GpuFrame::upload_image(
            &Image {
                role: ImageRole::Color,
                width,
                height,
                time: Time::new(0, 24).unwrap(),
                pixels: source_pixels.clone(),
            },
            32,
            false,
        )
        .unwrap();
        let mut document = editor::blank();
        document.composition_mut().width = width;
        document.composition_mut().height = height;
        let layer = &mut document.composition_mut().layers[0];
        layer.size = [f64::from(width), f64::from(height)];
        layer.masks = vec![
            Mask {
                id: None,
                name: None,
                shape: Shape {
                    kind: "rectangle".into(),
                    points: vec![[0.0, 0.0], [f64::from(width), f64::from(height)]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 1.0,
                feather: 0.0,
                feather_y: None,
                expansion: 0.0,
            },
            Mask {
                id: None,
                name: None,
                shape: Shape {
                    kind: "rectangle".into(),
                    points: vec![[0.0, 0.0], [f64::from(width - 2), f64::from(height - 2)]],
                },
                inverted: true,
                enabled: true,
                mode: "subtract".into(),
                opacity: 0.75,
                feather: 0.0,
                feather_y: None,
                expansion: 0.0,
            },
        ];
        let expected = vector_coverage::mask(
            layer,
            layer.size,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            width,
            height,
        )
        .unwrap();
        let entries = layer
            .masks
            .iter()
            .map(|mask| MaskStackEntry {
                shape: &mask.shape,
                inverted: mask.inverted,
                expansion: mask.expansion,
                feather: mask.feather,
                feather_y: mask.feather_y,
                opacity: mask.opacity,
                mode: match mask.mode.as_str() {
                    "subtract" => MaskCombineMode::Subtract,
                    _ => MaskCombineMode::Intersect,
                },
            })
            .collect::<Vec<_>>();
        let actual = apply_ordered_mask_stack(
            &source,
            None,
            layer.size,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            &entries,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for (x, y) in [
            (0, 0),
            (width - 1, 0),
            (0, height - 1),
            (width - 1, height - 1),
            // For this page, the first row of the second X-dispatch batch
            // begins within output row 546; these positions straddle it.
            (0, 545),
            (0, 546),
            (width / 2, height / 2),
        ] {
            let index = (y * width + x) as usize;
            let coverage = expected.data()[index] as f32 / 255.0;
            for (channel, source_channel) in source_pixels[index].iter().enumerate() {
                let expected_channel = *source_channel * coverage;
                assert!(
                    (actual.pixels[index][channel] - expected_channel).abs() < 1e-6,
                    "large odd mask pixel ({x},{y}) channel {channel}: {} != {expected_channel}; coverage={}",
                    actual.pixels[index][channel],
                    expected.data()[index]
                );
            }
        }
    }
    #[test]
    #[ignore = "requires native GPU; exact-copy vision detail boundary qualification"]
    fn vision_detail_crop_is_exact_gpu_copy_and_refuses_invalid_regions() -> crate::Result<()> {
        let source = frame(18, 14);
        let expected = source.readback_image()?;
        assert!(crop_frame(&source, [3, 2, 3, 5], &|| false).is_err());
        assert!(crop_frame(&source, [0, 0, 19, 14], &|| false).is_err());
        assert!(crop_frame(&source, [0, 0, 4, 4], &|| true).is_err());
        let started = std::time::Instant::now();
        let (crop, _reservation) = crop_frame(&source, [3, 2, 15, 11], &|| false)?;
        let cold = started.elapsed();
        let actual = crop.readback_image()?;
        assert_eq!((actual.width, actual.height), (12, 9));
        for y in 0..9 {
            for x in 0..12 {
                assert_eq!(
                    actual.pixels[(y * 12 + x) as usize],
                    expected.pixels[((y + 2) * 18 + x + 3) as usize]
                );
            }
        }
        let warm = std::time::Instant::now();
        let (again, _) = crop_frame(&source, [3, 2, 15, 11], &|| false)?;
        again.wait_for_gpu_completion()?;
        eprintln!(
            "native exact-copy crop cold={cold:?} warm={:?}",
            warm.elapsed()
        );
        Ok(())
    }
}
