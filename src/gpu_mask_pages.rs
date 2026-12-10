//! Bounded packed-byte storage for supersampled vector masks.
//!
//! Coverage remains at the legacy 4x resolution and is quantized to the same
//! u8 values as TinySkia before mask filtering. Pages are row-aligned and
//! sized from the granted storage-buffer binding limit, so large canvases do
//! not require a full-resolution RGBA texture.

#[path = "gpu_mask_box_direct.rs"]
mod direct_box;
use crate::{
    document::Shape,
    error,
    gpu_context::{GpuContext, TransientReservation},
    gpu_frame::GpuFrame,
    render::ImageRole,
    vector_coverage, Result,
};
use serde::Serialize;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, OnceLock},
};
use wgpu::util::DeviceExt;

const MORPH_WGSL: &str = include_str!("shaders/vector_mask_morph.wgsl");
const PREFIX_WGSL: &str = include_str!("shaders/vector_mask_prefix.wgsl");
const SCAN_BLOCKS_WGSL: &str = include_str!("shaders/vector_mask_scan_blocks.wgsl");
const BOX_WGSL: &str = include_str!("shaders/vector_mask_box.wgsl");
const MAX_PAGE_BYTES: u64 = 64 * 1024 * 1024;
const PAGE_ROW_ALIGNMENT: u32 = 512;
const PREFIX_BLOCK_PIXELS: usize = 256;
const TILE_SCRATCH_SIDE: u32 = vector_coverage::VECTOR_COVERAGE_TILE_PIXELS * 4;
const PREPARED_MASK_CACHE_MAX_ENTRIES: usize = 128;
const PREPARED_MASK_CACHE_MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize)]
pub struct MaskRasterizationTelemetry {
    pub shape_count: u64,
    pub candidate_tile_count: u64,
    pub tile_count: u64,
    pub skipped_tile_count: u64,
    pub page_clear_submit_count: u64,
    pub batched_shape_submit_count: u64,
    pub empty_submit_count: u64,
    pub cpu_page_clear_submit_us: u64,
    pub cpu_geometry_prepare_us: u64,
    pub cpu_geometry_upload_us: u64,
    pub cpu_tile_encode_us: u64,
    pub cpu_shape_submit_us: u64,
    pub prepared_geometry_cache_hits: u64,
    pub prepared_geometry_cache_misses: u64,
    pub prepared_geometry_cache_bytes: u64,
    pub coverage_cache_hits: u64,
    pub coverage_cache_misses: u64,
    pub coverage_cache_bytes: u64,
    pub filtered_mask_cache_hits: u64,
    pub filtered_mask_cache_misses: u64,
    pub filtered_mask_cache_bytes: u64,
    pub filtered_mask_cache_key_bytes: u64,
    pub filtered_mask_cache_peak_retained_bytes: u64,
}

#[derive(Default)]
struct PreparedMaskGeometryCache {
    entries: HashMap<Vec<u8>, (Arc<vector_coverage::PreparedFill>, usize)>,
    lru: VecDeque<Vec<u8>>,
    bytes: usize,
}

static PREPARED_MASK_GEOMETRY_CACHE: OnceLock<Mutex<PreparedMaskGeometryCache>> = OnceLock::new();

fn prepared_mask_geometry_key(
    shape: &Shape,
    transform: [f64; 6],
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    let kind = shape.kind.as_bytes();
    let point_count = u32::try_from(shape.points.len()).ok()?;
    let key_bytes = 4usize
        .checked_add(8)?
        .checked_add(kind.len())?
        .checked_add(4)?
        .checked_add(shape.points.len().checked_mul(16)?)?
        .checked_add(54)?;
    if key_bytes > 16 * 1024 * 1024 {
        return None;
    }
    let mut key = Vec::with_capacity(key_bytes);
    key.extend_from_slice(b"VMG1");
    key.extend_from_slice(&width.to_le_bytes());
    key.extend_from_slice(&height.to_le_bytes());
    key.extend_from_slice(&u32::try_from(kind.len()).ok()?.to_le_bytes());
    key.extend_from_slice(kind);
    key.extend_from_slice(&point_count.to_le_bytes());
    for point in &shape.points {
        key.extend_from_slice(&point[0].to_bits().to_le_bytes());
        key.extend_from_slice(&point[1].to_bits().to_le_bytes());
    }
    for value in transform {
        key.extend_from_slice(&value.to_bits().to_le_bytes());
    }
    // The cached representation is the centered, even-odd TinySkia fill.
    key.extend_from_slice(&[0, 0]);
    Some(key)
}

fn prepared_fill_bytes(fill: &vector_coverage::PreparedFill) -> Option<usize> {
    fill.segments
        .capacity()
        .checked_mul(std::mem::size_of::<[i32; 8]>())
        .and_then(|bytes| {
            fill.ranges
                .capacity()
                .checked_mul(std::mem::size_of::<[u32; 2]>())?
                .checked_add(bytes)
        })
        .and_then(|bytes| {
            fill.indices
                .capacity()
                .checked_mul(std::mem::size_of::<u32>())?
                .checked_add(bytes)
        })
}

fn cached_prepared_mask_fill(
    shape: &Shape,
    transform: [f64; 6],
    width: u32,
    height: u32,
) -> Option<Arc<vector_coverage::PreparedFill>> {
    let key = prepared_mask_geometry_key(shape, transform, width, height)?;
    let cache = PREPARED_MASK_GEOMETRY_CACHE.get_or_init(Default::default);
    let mut cache = cache.lock().ok()?;
    let value = cache.entries.get(&key)?.0.clone();
    if let Some(position) = cache.lru.iter().position(|candidate| candidate == &key) {
        cache.lru.remove(position);
    }
    cache.lru.push_back(key);
    Some(value)
}

fn cache_prepared_mask_fill(
    shape: &Shape,
    transform: [f64; 6],
    width: u32,
    height: u32,
    fill: Arc<vector_coverage::PreparedFill>,
) {
    let Some(key) = prepared_mask_geometry_key(shape, transform, width, height) else {
        return;
    };
    let Some(bytes) =
        prepared_fill_bytes(&fill).and_then(|bytes| bytes.checked_add(key.capacity()))
    else {
        return;
    };
    if bytes > PREPARED_MASK_CACHE_MAX_BYTES {
        return;
    }
    let Some(cache) = PREPARED_MASK_GEOMETRY_CACHE.get() else {
        return;
    };
    let Ok(mut cache) = cache.lock() else {
        return;
    };
    if let Some((_, old_bytes)) = cache.entries.remove(&key) {
        cache.bytes = cache.bytes.saturating_sub(old_bytes);
        if let Some(position) = cache.lru.iter().position(|candidate| candidate == &key) {
            cache.lru.remove(position);
        }
    }
    while cache.entries.len() >= PREPARED_MASK_CACHE_MAX_ENTRIES
        || cache.bytes.saturating_add(bytes) > PREPARED_MASK_CACHE_MAX_BYTES
    {
        let Some(oldest) = cache.lru.pop_front() else {
            break;
        };
        if let Some((_, old_bytes)) = cache.entries.remove(&oldest) {
            cache.bytes = cache.bytes.saturating_sub(old_bytes);
        }
    }
    if cache.entries.len() < PREPARED_MASK_CACHE_MAX_ENTRIES
        && cache.bytes.saturating_add(bytes) <= PREPARED_MASK_CACHE_MAX_BYTES
    {
        cache.bytes += bytes;
        cache.lru.push_back(key.clone());
        cache.entries.insert(key, (fill, bytes));
    }
}

pub(crate) fn purge_prepared_mask_geometry_cache() {
    if let Some(cache) = PREPARED_MASK_GEOMETRY_CACHE.get() {
        if let Ok(mut cache) = cache.lock() {
            cache.entries.clear();
            cache.lru.clear();
            cache.bytes = 0;
        }
    }
}

#[derive(Default)]
struct MaskTelemetryState {
    enabled: bool,
    stats: MaskRasterizationTelemetry,
}

thread_local! {
    static MASK_RASTERIZATION_TELEMETRY: std::cell::RefCell<MaskTelemetryState> = std::cell::RefCell::new(MaskTelemetryState::default());
}

pub fn reset_mask_rasterization_telemetry(enabled: bool) {
    MASK_RASTERIZATION_TELEMETRY.with(|state| {
        *state.borrow_mut() = MaskTelemetryState {
            enabled,
            stats: MaskRasterizationTelemetry::default(),
        };
    });
}

pub fn take_mask_rasterization_telemetry() -> MaskRasterizationTelemetry {
    MASK_RASTERIZATION_TELEMETRY.with(|state| {
        let mut state = state.borrow_mut();
        state.enabled = false;
        std::mem::take(&mut state.stats)
    })
}

fn update_mask_telemetry(update: impl FnOnce(&mut MaskRasterizationTelemetry)) {
    MASK_RASTERIZATION_TELEMETRY.with(|state| {
        let mut state = state.borrow_mut();
        if state.enabled {
            update(&mut state.stats);
        }
    });
}

pub(crate) fn record_mask_coverage_cache(hit: bool, bytes: u64) {
    update_mask_telemetry(|stats| {
        if hit {
            stats.coverage_cache_hits = stats.coverage_cache_hits.saturating_add(1);
        } else {
            stats.coverage_cache_misses = stats.coverage_cache_misses.saturating_add(1);
        }
        stats.coverage_cache_bytes = bytes;
    });
}

pub(crate) fn record_filtered_mask_cache(hit: bool, bytes: u64, key_bytes: u64) {
    update_mask_telemetry(|stats| {
        if hit {
            stats.filtered_mask_cache_hits = stats.filtered_mask_cache_hits.saturating_add(1);
        } else {
            stats.filtered_mask_cache_misses = stats.filtered_mask_cache_misses.saturating_add(1);
        }
        stats.filtered_mask_cache_bytes = bytes;
        stats.filtered_mask_cache_key_bytes = key_bytes;
        stats.filtered_mask_cache_peak_retained_bytes = stats
            .filtered_mask_cache_peak_retained_bytes
            .max(bytes.saturating_add(key_bytes));
    });
}

fn elapsed_us(start: Instant) -> u64 {
    start.elapsed().as_micros().min(u128::from(u64::MAX)) as u64
}

#[cfg(test)]
static MASK_RASTERIZE_SUBMISSIONS: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
pub(crate) fn reset_mask_rasterize_submissions() {
    MASK_RASTERIZE_SUBMISSIONS.store(0, Ordering::SeqCst);
}

#[cfg(test)]
pub(crate) fn mask_rasterize_submissions() -> usize {
    MASK_RASTERIZE_SUBMISSIONS.load(Ordering::SeqCst)
}

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error("GPU_VECTOR_ERROR", "gpu-mask-pages", &message.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MaskPageSpan {
    pub start_row: u32,
    pub rows: u32,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MaskPageLayout {
    pub width: u32,
    pub height: u32,
    pub page_rows: u32,
    pub pages: Vec<MaskPageSpan>,
    pub total_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PrefixLayout {
    pub axis: PrefixAxis,
    pub lines: u32,
    pub line_length: u32,
    pub words_per_line: u32,
    pub blocks_per_line: u32,
    pub max_page_prefix_bytes: u64,
    pub total_prefix_bytes: u64,
    pub block_table_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrefixAxis {
    Horizontal,
    Vertical,
}

impl PrefixLayout {
    pub(crate) fn new(width: u32, height: u32, page_rows: u32, axis: PrefixAxis) -> Option<Self> {
        if width == 0
            || height == 0
            || page_rows == 0
            || !width.is_multiple_of(4)
            || !height.is_multiple_of(4)
        {
            return None;
        }
        let (lines, line_length) = match axis {
            PrefixAxis::Horizontal => (height, width),
            PrefixAxis::Vertical => (width, height),
        };
        let words_per_line = line_length.div_ceil(4);
        let packed_words_per_line = words_per_line.div_ceil(2);
        let blocks_per_line = line_length.div_ceil(PREFIX_BLOCK_PIXELS as u32);
        let effective_page_rows = page_rows.min(height);
        let total_prefix_bytes = match axis {
            PrefixAxis::Horizontal => u64::from(lines)
                .checked_mul(u64::from(packed_words_per_line))?
                .checked_mul(4)?,
            PrefixAxis::Vertical => {
                let complete_pages = height / page_rows;
                let final_rows = height % page_rows;
                let rows_of_words = u64::from(complete_pages)
                    .checked_mul(u64::from(page_rows.div_ceil(8)))?
                    .checked_add(u64::from(final_rows.div_ceil(8)))?;
                u64::from(lines)
                    .checked_mul(rows_of_words)?
                    .checked_mul(4)?
            }
        };
        let max_page_prefix_bytes = match axis {
            PrefixAxis::Horizontal => u64::from(page_rows.min(height))
                .checked_mul(u64::from(packed_words_per_line))?
                .checked_mul(4)?,
            PrefixAxis::Vertical => u64::from(width)
                .checked_mul(u64::from(effective_page_rows.div_ceil(4).div_ceil(2)))?
                .checked_mul(4)?,
        };
        let block_table_bytes = u64::from(lines)
            .checked_mul(u64::from(blocks_per_line))?
            .checked_mul(8)?;
        Some(Self {
            axis,
            lines,
            line_length,
            words_per_line,
            blocks_per_line,
            max_page_prefix_bytes,
            total_prefix_bytes,
            block_table_bytes,
        })
    }

    #[cfg(test)]
    pub(crate) fn prefix_word_index(
        self,
        line: u32,
        position: u32,
        page_start_row: u32,
        page_rows: u32,
    ) -> Option<u64> {
        if position >= self.line_length || page_rows == 0 {
            return None;
        }
        let (local_line, local_word, packed_words_per_line) = match self.axis {
            PrefixAxis::Horizontal => {
                if line < page_start_row || line >= page_start_row + page_rows {
                    return None;
                }
                (
                    line - page_start_row,
                    position / 4,
                    self.words_per_line.div_ceil(2),
                )
            }
            PrefixAxis::Vertical => {
                if position < page_start_row || position >= page_start_row + page_rows {
                    return None;
                }
                (
                    line,
                    (position - page_start_row) / 4,
                    page_rows.div_ceil(4).div_ceil(2),
                )
            }
        };
        if line >= self.lines {
            return None;
        }
        Some(u64::from(local_line) * u64::from(packed_words_per_line) + u64::from(local_word / 2))
    }

    #[cfg(test)]
    pub(crate) fn block_index(self, line: u32, position: u32) -> Option<u64> {
        if line >= self.lines || position >= self.line_length {
            return None;
        }
        Some(
            u64::from(line) * u64::from(self.blocks_per_line)
                + u64::from(position / PREFIX_BLOCK_PIXELS as u32),
        )
    }

    fn page_bytes(self, width: u32, rows: u32) -> Option<u64> {
        let packed_words = match self.axis {
            PrefixAxis::Horizontal => self.words_per_line.div_ceil(2),
            PrefixAxis::Vertical => rows.div_ceil(8),
        };
        let lines = match self.axis {
            PrefixAxis::Horizontal => rows,
            PrefixAxis::Vertical => width,
        };
        u64::from(lines)
            .checked_mul(u64::from(packed_words))?
            .checked_mul(4)
    }
}

impl MaskPageLayout {
    pub(crate) fn new(
        width: u32,
        height: u32,
        max_binding_bytes: u64,
        required_radius: u32,
    ) -> Option<Self> {
        if width == 0 || height == 0 || !width.is_multiple_of(4) {
            return None;
        }
        let row_bytes = u64::from(width);
        let binding_cap = max_binding_bytes.min(MAX_PAGE_BYTES);
        let max_rows = u32::try_from(binding_cap / row_bytes).ok()?;
        let required_rows = required_radius.checked_add(1)?.max(PAGE_ROW_ALIGNMENT);
        let min_page_rows = required_rows.checked_add(PAGE_ROW_ALIGNMENT - 1)? / PAGE_ROW_ALIGNMENT
            * PAGE_ROW_ALIGNMENT;
        let page_rows = (max_rows / PAGE_ROW_ALIGNMENT * PAGE_ROW_ALIGNMENT)
            .min(4096)
            .max(min_page_rows);
        let page_bytes = row_bytes.checked_mul(u64::from(page_rows))?;
        if page_rows == 0 || page_bytes > binding_cap {
            return None;
        }
        let mut pages = Vec::new();
        let mut start_row = 0;
        let mut total_bytes = 0u64;
        while start_row < height {
            let rows = page_rows.min(height - start_row);
            let bytes = row_bytes.checked_mul(u64::from(rows))?;
            if bytes > binding_cap || bytes % 4 != 0 {
                return None;
            }
            total_bytes = total_bytes.checked_add(bytes)?;
            pages.push(MaskPageSpan {
                start_row,
                rows,
                bytes,
            });
            start_row = start_row.checked_add(rows)?;
        }
        Some(Self {
            width,
            height,
            page_rows,
            pages,
            total_bytes,
        })
    }

    pub(crate) fn working_set_bytes(
        &self,
        stores: u32,
        prefix_stores: u32,
        scratch_bytes: u64,
        geometry_bytes: u64,
    ) -> Option<u64> {
        // Each packed four-pixel word keeps one u16 prefix; odd words require
        // a padded u32. Up to three endpoint bytes are read from the immutable
        // source word when a window boundary falls inside a packed word.
        let horizontal_prefix_bytes = u64::from(self.height)
            .checked_mul(u64::from(self.width.div_ceil(8)))?
            .checked_mul(4)?;
        let complete_pages = self.height / self.page_rows;
        let final_rows = self.height % self.page_rows;
        let vertical_rows_of_words = u64::from(complete_pages)
            .checked_mul(u64::from(self.page_rows.div_ceil(8)))?
            .checked_add(u64::from(final_rows.div_ceil(8)))?;
        let vertical_prefix_bytes = u64::from(self.width)
            .checked_mul(vertical_rows_of_words)?
            .checked_mul(4)?;
        let prefix_bytes = horizontal_prefix_bytes.max(vertical_prefix_bytes);
        let horizontal_blocks =
            u64::from(self.width.div_ceil(256)).checked_mul(u64::from(self.height))?;
        let vertical_blocks =
            u64::from(self.height.div_ceil(256)).checked_mul(u64::from(self.width))?;
        let block_tables = horizontal_blocks
            .checked_add(vertical_blocks)?
            .checked_mul(8)?;
        self.total_bytes
            .checked_mul(u64::from(stores))?
            .checked_add(prefix_bytes.checked_mul(u64::from(prefix_stores))?)?
            .checked_add(block_tables)?
            .checked_add(scratch_bytes)?
            .checked_add(geometry_bytes)
    }
}

pub(crate) struct GpuMaskPages {
    pub layout: MaskPageLayout,
    pub context: Arc<GpuContext>,
    pub time: crate::document::Time,
    pub depth: u8,
    pub hdr: bool,
    pub pages: Vec<Arc<wgpu::Buffer>>,
    /// Conservative half-open `[x0, y0, x1, y1]` support in supersampled pixels.
    /// `None` means unknown and therefore requires full-page processing.
    pub(crate) support_bounds: Option<[u32; 4]>,
    _reservation: TransientReservation,
}

pub(crate) struct GpuMaskPrefix {
    pub layout: PrefixLayout,
    pub axis: PrefixAxis,
    pub local_pages: Vec<Arc<wgpu::Buffer>>,
    pub block_offsets: Arc<wgpu::Buffer>,
    _reservation: TransientReservation,
}

impl GpuMaskPages {
    pub(crate) fn allocate(
        template: &GpuFrame,
        required_radius: u32,
        geometry_bytes: u64,
    ) -> Result<Self> {
        if template.role() != ImageRole::Color {
            return Err(fail("mask pages require a color frame template"));
        }
        let width = template
            .width()
            .checked_mul(4)
            .ok_or_else(|| fail("high-resolution mask width overflow"))?;
        let height = template
            .height()
            .checked_mul(4)
            .ok_or_else(|| fail("high-resolution mask height overflow"))?;
        let context = template.context();
        let limits = context.device.limits();
        let layout = MaskPageLayout::new(
            width,
            height,
            limits
                .max_storage_buffer_binding_size
                .min(limits.max_buffer_size),
            required_radius,
        )
        .ok_or_else(|| fail("mask page dimensions exceed the granted GPU buffer limits"))?;
        layout
            .working_set_bytes(
                3,
                1,
                u64::from(TILE_SCRATCH_SIDE).pow(2) * 16,
                geometry_bytes,
            )
            .ok_or_else(|| fail("mask working-set estimate overflow"))?;
        let mut reservation = GpuContext::reserve_transient(
            &context,
            layout.total_bytes,
            "packed vector mask pages",
        )?;
        let pages: Vec<_> = layout
            .pages
            .iter()
            .map(|span| {
                Arc::new(context.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Paged u8 vector mask"),
                    size: span.bytes,
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_DST
                        | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                }))
            })
            .collect();
        let page_clear_started =
            MASK_RASTERIZATION_TELEMETRY.with(|state| state.borrow().enabled.then(Instant::now));
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Clear paged vector mask"),
            });
        for page in &pages {
            encoder.clear_buffer(page, 0, None);
        }
        let submission = context.queue.submit([encoder.finish()]);
        #[cfg(test)]
        MASK_RASTERIZE_SUBMISSIONS.fetch_add(1, Ordering::SeqCst);
        if let Some(started) = page_clear_started {
            update_mask_telemetry(|stats| {
                stats.page_clear_submit_count = stats.page_clear_submit_count.saturating_add(1);
                stats.cpu_page_clear_submit_us = stats
                    .cpu_page_clear_submit_us
                    .saturating_add(elapsed_us(started));
            });
        }
        reservation.track_submission(&submission);
        Ok(Self {
            layout,
            context,
            time: template.time(),
            depth: template.depth(),
            hdr: template.hdr(),
            pages,
            support_bounds: None,
            _reservation: reservation,
        })
    }

    pub(crate) fn page_for_row(&self, row: u32) -> Option<usize> {
        (row < self.layout.height)
            .then_some((row / self.layout.page_rows) as usize)
            .filter(|index| *index < self.pages.len())
    }

    #[cfg(test)]
    pub(crate) fn has_cropped_support(&self) -> bool {
        self.support_requires_crop(self.support_bounds)
    }

    pub(crate) fn support_requires_crop(&self, bounds: Option<[u32; 4]>) -> bool {
        self.support_requires_crop_with_row_quantum(bounds, 1)
    }

    pub(crate) fn support_requires_crop_with_row_quantum(
        &self,
        bounds: Option<[u32; 4]>,
        output_rows_per_invocation: u32,
    ) -> bool {
        let Some([x0, y0, x1, y1]) = bounds else {
            return false;
        };
        let x0 = (x0.min(self.layout.width) / 4) * 4;
        let x1 = x1
            .min(self.layout.width)
            .div_ceil(4)
            .saturating_mul(4)
            .min(self.layout.width);
        let quantum = output_rows_per_invocation.max(1);
        let y0 = (y0.min(self.layout.height) / quantum) * quantum;
        let y1 = y1
            .min(self.layout.height)
            .div_ceil(quantum)
            .saturating_mul(quantum)
            .min(self.layout.height);
        let support_area = u64::from(x1.saturating_sub(x0)) * u64::from(y1.saturating_sub(y0));
        let full_area = u64::from(self.layout.width) * u64::from(self.layout.height);
        let maximum_cropped_area = (full_area / 4) * 3 + ((full_area % 4) * 3) / 4;
        support_area <= maximum_cropped_area
    }

    /// ROI uniform lanes: first packed u32 word, page-local first row,
    /// packed-word count, and actual output-row count. Word and row origins
    /// are rounded outward/downward; shaders must guard each output store.
    #[cfg(test)]
    pub(crate) fn roi_for_page(
        &self,
        page_index: usize,
        output_rows_per_invocation: u32,
    ) -> [u32; 4] {
        self.roi_for_support(page_index, output_rows_per_invocation, self.support_bounds)
    }

    pub(crate) fn roi_for_support(
        &self,
        page_index: usize,
        output_rows_per_invocation: u32,
        bounds: Option<[u32; 4]>,
    ) -> [u32; 4] {
        let Some(span) = self.layout.pages.get(page_index) else {
            return [0; 4];
        };
        let words_per_row = self.layout.width / 4;
        let full = [0, 0, words_per_row, span.rows];
        let Some([x0, y0, x1, y1]) = bounds else {
            return full;
        };
        if !self.support_requires_crop_with_row_quantum(bounds, output_rows_per_invocation) {
            return full;
        }
        let x0 = x0.min(self.layout.width);
        let x1 = x1.min(self.layout.width);
        let y0 = y0.min(self.layout.height);
        let y1 = y1.min(self.layout.height);
        if x1 <= x0 || y1 <= y0 {
            return [0; 4];
        }
        let first_word = x0 / 4;
        let end_word = x1.div_ceil(4).min(words_per_row);
        let page_end = span
            .start_row
            .saturating_add(span.rows)
            .min(self.layout.height);
        let first_global_row = y0.max(span.start_row);
        let end_global_row = y1.min(page_end);
        if end_global_row <= first_global_row || end_word <= first_word {
            return [0; 4];
        }
        let quantum = output_rows_per_invocation.max(1);
        let local_start = first_global_row - span.start_row;
        let rounded_local_start = local_start / quantum * quantum;
        let local_end = end_global_row - span.start_row;
        [
            first_word,
            rounded_local_start,
            end_word - first_word,
            local_end.saturating_sub(rounded_local_start),
        ]
    }

    /// Expand known support by the exact output-axis kernel radius.
    /// Unknown support remains unknown and an empty mask remains empty.
    pub(crate) fn expand_support_bounds(&self, dx: u32, dy: u32) -> Option<[u32; 4]> {
        let [mut x0, mut y0, mut x1, mut y1] = self.support_bounds?;
        x0 = x0.min(self.layout.width);
        y0 = y0.min(self.layout.height);
        x1 = x1.min(self.layout.width);
        y1 = y1.min(self.layout.height);
        if x1 <= x0 || y1 <= y0 {
            return Some([x0, y0, x1, y1]);
        }
        Some([
            x0.saturating_sub(dx),
            y0.saturating_sub(dy),
            x1.saturating_add(dx).min(self.layout.width),
            y1.saturating_add(dy).min(self.layout.height),
        ])
    }

    pub(crate) fn build_prefix(
        &self,
        axis: PrefixAxis,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<GpuMaskPrefix> {
        let layout = PrefixLayout::new(
            self.layout.width,
            self.layout.height,
            self.layout.page_rows,
            axis,
        )
        .ok_or_else(|| fail("mask prefix dimensions overflow"))?;
        if layout.words_per_line * 4 < layout.line_length {
            return Err(fail("mask prefix word layout does not cover each line"));
        }
        let mut reservation = GpuContext::reserve_transient(
            &self.context,
            layout
                .total_prefix_bytes
                .checked_add(layout.block_table_bytes)
                .ok_or_else(|| fail("mask prefix reservation size overflow"))?,
            "packed mask prefix tables",
        )?;
        let local_pages = self
            .layout
            .pages
            .iter()
            .map(|span| {
                let size = layout
                    .page_bytes(self.layout.width, span.rows)
                    .ok_or_else(|| fail("mask prefix page size overflow"))?;
                if size > layout.max_page_prefix_bytes {
                    return Err(fail("mask prefix page exceeds its bounded allocation"));
                }
                Ok(Arc::new(self.context.device.create_buffer(
                    &wgpu::BufferDescriptor {
                        label: Some("Paged packed-word mask prefix"),
                        size,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                        mapped_at_creation: false,
                    },
                )))
            })
            .collect::<Result<Vec<_>>>()?;
        let table_bytes = layout
            .block_table_bytes
            .checked_div(2)
            .ok_or_else(|| fail("mask prefix block table size overflow"))?;
        let block_sums = Arc::new(self.context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Mask prefix block sums"),
            size: table_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        }));
        let block_offsets = Arc::new(self.context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Mask prefix block offsets"),
            size: table_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        }));
        let empty = empty_storage_buffer(&self.context, "Empty neighboring mask page");
        let prefix_pipeline = prefix_pipeline(&self.context)?;
        // Page builds write disjoint local-prefix buffers and block-sum ranges.
        // Keep their passes and the global scan in one ordered command buffer.
        let mut encoder =
            self.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Build and scan paged mask prefix"),
                });
        for (page_index, output) in local_pages.iter().enumerate() {
            if cancelled() {
                return Err(error(
                    "RENDER_SUPERSEDED",
                    "gpu-mask-pages",
                    "render canceled",
                ));
            }
            let span = self.layout.pages[page_index];
            let previous = page_index
                .checked_sub(1)
                .and_then(|index| self.pages.get(index))
                .unwrap_or(&empty);
            let next = self.pages.get(page_index + 1).unwrap_or(&empty);
            let page_blocks = match axis {
                PrefixAxis::Horizontal => layout.blocks_per_line,
                PrefixAxis::Vertical => span.rows.div_ceil(PREFIX_BLOCK_PIXELS as u32),
            };
            let page_lines = match axis {
                PrefixAxis::Horizontal => span.rows,
                PrefixAxis::Vertical => self.layout.width,
            };
            let params = uniform_buffer(
                &self.context,
                "Paged mask prefix parameters",
                &[
                    self.layout.width,
                    self.layout.height,
                    PREFIX_BLOCK_PIXELS as u32,
                    u32::from(axis == PrefixAxis::Vertical),
                    layout.blocks_per_line,
                    layout.lines,
                    layout.words_per_line,
                    page_blocks,
                    page_index as u32,
                    span.start_row,
                    self.layout.page_rows,
                    span.rows,
                ],
            );
            let bind_group = self
                .context
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Paged mask prefix stage"),
                    layout: &prefix_pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: previous.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: self.pages[page_index].as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: next.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: output.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: block_sums.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: params.as_entire_binding(),
                        },
                    ],
                });
            let timestamp_token = self
                .context
                .compute_pass_timestamp_writes("mask/prefix-build");
            let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Build local packed mask prefix"),
                timestamp_writes,
            });
            pass.set_pipeline(&prefix_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups((page_blocks * page_lines).div_ceil(64), 1, 1);
            drop(pass);
        }
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-mask-pages",
                "render canceled",
            ));
        }
        let scan_pipeline = scan_blocks_pipeline(&self.context)?;
        let scan_params = uniform_buffer(
            &self.context,
            "Scan mask prefix blocks parameters",
            &[layout.blocks_per_line, layout.lines, 0, 0],
        );
        let scan_group = self
            .context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Scan global mask prefix blocks"),
                layout: &scan_pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: block_sums.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: block_offsets.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: scan_params.as_entire_binding(),
                    },
                ],
            });
        let timestamp_token = self
            .context
            .compute_pass_timestamp_writes("mask/prefix-scan");
        let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Scan global mask prefix blocks"),
            timestamp_writes,
        });
        pass.set_pipeline(&scan_pipeline);
        pass.set_bind_group(0, &scan_group, &[]);
        pass.dispatch_workgroups(layout.lines.div_ceil(64), 1, 1);
        drop(pass);
        let submission = self.context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        self.context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            })
            .map_err(|problem| fail(format!("mask prefix scan did not complete: {problem}")))?;
        Ok(GpuMaskPrefix {
            layout,
            axis,
            local_pages,
            block_offsets,
            _reservation: reservation,
        })
    }

    fn blank_like(&self, label: &'static str) -> Result<Vec<Arc<wgpu::Buffer>>> {
        self.layout
            .pages
            .iter()
            .map(|span| {
                Ok(Arc::new(self.context.device.create_buffer(
                    &wgpu::BufferDescriptor {
                        label: Some(label),
                        size: span.bytes,
                        usage: wgpu::BufferUsages::STORAGE
                            | wgpu::BufferUsages::COPY_DST
                            | wgpu::BufferUsages::COPY_SRC,
                        mapped_at_creation: false,
                    },
                )))
            })
            .collect()
    }

    fn reserve_pages(&self, label: &'static str) -> Result<TransientReservation> {
        GpuContext::reserve_transient(&self.context, self.layout.total_bytes, label)
    }

    /// Apply one exact three-tap morphology stage into a distinct page set.
    /// The source pages remain immutable for every destination page, including
    /// vertical windows which cross a page boundary.
    pub(crate) fn morphology_stage(
        &self,
        offsets: &[u32],
        vertical: bool,
        dilate: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self> {
        if offsets.len() != 1 || offsets[0] >= self.layout.page_rows {
            return Err(fail("morphology offsets exceed the immutable page halo"));
        }
        let offset = offsets[0];
        let mut reservation = self.reserve_pages("mask morphology destination pages")?;
        let pipeline = morph_pipeline(&self.context)?;
        let zero = self.context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Empty neighboring mask page"),
            size: 4,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let destination = self.blank_like("Vector mask morphology destination")?;
        let output_support = if dilate {
            self.expand_support_bounds(
                if vertical { 0 } else { offset },
                if vertical { offset } else { 0 },
            )
        } else {
            self.support_bounds
        };
        let cropped = self.support_requires_crop(output_support);
        let mut encoder =
            self.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Immutable paged mask morphology"),
                });
        for (page_index, output) in destination.iter().enumerate() {
            if cropped {
                encoder.clear_buffer(output, 0, None);
            }
            if cancelled() {
                return Err(error(
                    "RENDER_SUPERSEDED",
                    "gpu-mask-pages",
                    "render canceled",
                ));
            }
            let previous = page_index
                .checked_sub(1)
                .and_then(|index| self.pages.get(index))
                .map(Arc::as_ref)
                .unwrap_or(&zero);
            let next = self
                .pages
                .get(page_index + 1)
                .map(Arc::as_ref)
                .unwrap_or(&zero);
            let roi = self.roi_for_support(page_index, 1, output_support);
            if roi[2] == 0 || roi[3] == 0 {
                continue;
            }
            let parameter_bytes = [
                self.layout.width,
                self.layout.height,
                self.layout.page_rows,
                page_index as u32,
                u32::from(vertical),
                offset,
                u32::from(dilate),
                0,
                roi[0],
                roi[1],
                roi[2],
                roi[3],
            ]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
            let params =
                self.context
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Mask morphology stage parameters"),
                        contents: &parameter_bytes,
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
            let bind_group = self
                .context
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Mask morphology immutable source binding"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: previous.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: self.pages[page_index].as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: next.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: output.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: params.as_entire_binding(),
                        },
                    ],
                });
            let timestamp_token = self
                .context
                .compute_pass_timestamp_writes("mask/morphology");
            let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Mask min/max morphology"),
                timestamp_writes,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(roi[2].div_ceil(8), roi[3].div_ceil(8), 1);
        }
        let submission = self.context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        self.context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            })
            .map_err(|problem| fail(format!("morphology stage did not complete: {problem}")))?;
        Ok(Self {
            layout: self.layout.clone(),
            context: self.context.clone(),
            time: self.time,
            depth: self.depth,
            hdr: self.hdr,
            pages: destination,
            support_bounds: output_support,
            _reservation: reservation,
        })
    }

    pub(crate) fn box_blur_stage(
        &self,
        prefix: &GpuMaskPrefix,
        radius: u32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self> {
        if radius == 0 {
            return Err(fail("box blur radius must be positive"));
        }
        if self
            .context
            .device
            .limits()
            .max_storage_buffers_per_shader_stage
            < 8
        {
            return Err(fail(
                "device exposes fewer than eight storage buffers per compute stage",
            ));
        }
        let expected_lines = match prefix.axis {
            PrefixAxis::Horizontal => self.layout.height,
            PrefixAxis::Vertical => self.layout.width,
        };
        let expected_length = match prefix.axis {
            PrefixAxis::Horizontal => self.layout.width,
            PrefixAxis::Vertical => self.layout.height,
        };
        if prefix.layout.lines != expected_lines || prefix.layout.line_length != expected_length {
            return Err(fail("box blur prefix belongs to different mask dimensions"));
        }
        let mut reservation = self.reserve_pages("mask box-blur destination pages")?;
        let destination = self.blank_like("Vector mask box-blur destination")?;
        let output_support = self.expand_support_bounds(
            if prefix.axis == PrefixAxis::Horizontal {
                radius
            } else {
                0
            },
            if prefix.axis == PrefixAxis::Vertical {
                radius
            } else {
                0
            },
        );
        let output_rows_per_invocation = if prefix.axis == PrefixAxis::Vertical {
            4
        } else {
            1
        };
        let cropped =
            self.support_requires_crop_with_row_quantum(output_support, output_rows_per_invocation);
        let pipeline = box_pipeline(&self.context)?;
        let empty = empty_storage_buffer(&self.context, "Empty neighboring mask page");
        let axis = u32::from(prefix.axis == PrefixAxis::Vertical);
        let mut last_submission = None;
        for (page_index, output) in destination.iter().enumerate() {
            if cancelled() {
                if let Some(submission) = last_submission {
                    self.context
                        .device
                        .poll(wgpu::PollType::Wait {
                            submission_index: Some(submission),
                            timeout: Some(Duration::from_secs(30)),
                        })
                        .map_err(|problem| {
                            fail(format!(
                                "canceled mask box blur did not complete: {problem}"
                            ))
                        })?;
                }
                return Err(error(
                    "RENDER_SUPERSEDED",
                    "gpu-mask-pages",
                    "render canceled",
                ));
            }
            let roi = self.roi_for_support(page_index, output_rows_per_invocation, output_support);
            let mut encoder =
                self.context
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("Paged exact box-blur pass"),
                    });
            if cropped {
                encoder.clear_buffer(output, 0, None);
            }
            if roi[2] == 0 || roi[3] == 0 {
                let submission = self.context.queue.submit([encoder.finish()]);
                reservation.track_submission(&submission);
                last_submission = Some(submission);
                continue;
            }
            let previous = page_index
                .checked_sub(1)
                .and_then(|index| self.pages.get(index))
                .unwrap_or(&empty);
            let next = self.pages.get(page_index + 1).unwrap_or(&empty);
            let previous_prefix = page_index
                .checked_sub(1)
                .and_then(|index| prefix.local_pages.get(index))
                .unwrap_or(&empty);
            let next_prefix = prefix.local_pages.get(page_index + 1).unwrap_or(&empty);
            let params = uniform_buffer(
                &self.context,
                "Paged mask box-blur parameters",
                &[
                    self.layout.width,
                    self.layout.height,
                    self.layout.page_rows,
                    page_index as u32,
                    axis,
                    radius,
                    prefix.layout.blocks_per_line,
                    prefix.layout.words_per_line,
                    roi[0],
                    roi[1],
                    roi[2],
                    roi[3],
                ],
            );
            let group = self
                .context
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Paged exact box-blur pass"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: previous.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: self.pages[page_index].as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: next.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: previous_prefix.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: prefix.local_pages[page_index].as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: next_prefix.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: prefix.block_offsets.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: output.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: params.as_entire_binding(),
                        },
                    ],
                });
            let timestamp_token = self.context.compute_pass_timestamp_writes("mask/box-blur");
            let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Paged exact box-blur pass"),
                timestamp_writes,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(
                roi[2].div_ceil(8),
                roi[3].div_ceil(output_rows_per_invocation).div_ceil(8),
                1,
            );
            drop(pass);
            let submission = self.context.queue.submit([encoder.finish()]);
            reservation.track_submission(&submission);
            last_submission = Some(submission);
        }
        if let Some(submission) = last_submission {
            self.context
                .device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: Some(Duration::from_secs(30)),
                })
                .map_err(|problem| fail(format!("mask box blur did not complete: {problem}")))?;
        }
        Ok(Self {
            layout: self.layout.clone(),
            context: self.context.clone(),
            time: self.time,
            depth: self.depth,
            hdr: self.hdr,
            pages: destination,
            support_bounds: output_support,
            _reservation: reservation,
        })
    }
}

/// Rasterize a Shape into a packed u8 4x mask using one reusable bounded
/// texture tile. Edge preparation and binning are CPU geometry bookkeeping;
/// the scan conversion and byte quantization are GPU work.
pub(crate) fn rasterize_shape(
    template: &GpuFrame,
    shape: &Shape,
    transform: [f64; 6],
    required_filter_radius: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuMaskPages> {
    let telemetry_enabled = MASK_RASTERIZATION_TELEMETRY.with(|state| state.borrow().enabled);
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-mask-pages",
            "render canceled",
        ));
    }
    let high_width = template
        .width()
        .checked_mul(4)
        .ok_or_else(|| fail("high-resolution mask width overflow"))?;
    let high_height = template
        .height()
        .checked_mul(4)
        .ok_or_else(|| fail("high-resolution mask height overflow"))?;
    let high_transform = transform.map(|value| value * 4.0);
    let prepared = if let Some(prepared) =
        cached_prepared_mask_fill(shape, high_transform, high_width, high_height)
    {
        if telemetry_enabled {
            update_mask_telemetry(|stats| {
                stats.prepared_geometry_cache_hits =
                    stats.prepared_geometry_cache_hits.saturating_add(1);
            });
        }
        prepared
    } else {
        if telemetry_enabled {
            update_mask_telemetry(|stats| {
                stats.prepared_geometry_cache_misses =
                    stats.prepared_geometry_cache_misses.saturating_add(1);
            });
        }
        let geometry_started = telemetry_enabled.then(Instant::now);
        let path = vector_coverage::path(shape)
            .ok_or_else(|| fail("shape geometry cannot be prepared for mask rasterization"))?;
        let prepared = vector_coverage::prepare_tiny_path_fill_centered(
            &path,
            high_transform,
            high_width,
            high_height,
            false,
        )
        .ok_or_else(|| fail("shape geometry exceeds bounded mask raster limits"))?;
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-mask-pages",
                "render canceled",
            ));
        }
        if let Some(started) = geometry_started {
            update_mask_telemetry(|stats| {
                stats.cpu_geometry_prepare_us = stats
                    .cpu_geometry_prepare_us
                    .saturating_add(elapsed_us(started));
            });
        }
        let prepared = Arc::new(prepared);
        cache_prepared_mask_fill(
            shape,
            high_transform,
            high_width,
            high_height,
            prepared.clone(),
        );
        prepared
    };
    if telemetry_enabled {
        update_mask_telemetry(|stats| {
            stats.shape_count = stats.shape_count.saturating_add(1);
            stats.prepared_geometry_cache_bytes = PREPARED_MASK_GEOMETRY_CACHE
                .get()
                .and_then(|cache| cache.lock().ok().map(|cache| cache.bytes as u64))
                .unwrap_or(0);
        });
    }
    let geometry_bytes = u64::try_from(prepared.segments.len())
        .ok()
        .and_then(|count| count.checked_mul(32))
        .and_then(|segments| {
            u64::try_from(prepared.ranges.len())
                .ok()?
                .checked_mul(8)?
                .checked_add(segments)
        })
        .and_then(|bytes| {
            u64::try_from(prepared.indices.len())
                .ok()?
                .checked_mul(4)?
                .checked_add(bytes)
        })
        .and_then(|bytes| bytes.checked_add(20))
        .ok_or_else(|| fail("prepared mask geometry byte count overflow"))?;
    let tiles = vector_coverage::coverage_tiles(template.width(), template.height())
        .ok_or_else(|| fail("mask dimensions exceed bounded tile limits"))?;
    let active_tile_count = tiles
        .iter()
        .copied()
        .filter(|tile| {
            vector_coverage::coverage_tile_intersects_bounds(*tile, prepared.coverage_bounds)
        })
        .count();
    if telemetry_enabled {
        let candidate_count = tiles.len().try_into().unwrap_or(u64::MAX);
        let active_count = active_tile_count.try_into().unwrap_or(u64::MAX);
        update_mask_telemetry(|stats| {
            stats.candidate_tile_count = stats.candidate_tile_count.saturating_add(candidate_count);
            stats.tile_count = stats.tile_count.saturating_add(active_count);
            stats.skipped_tile_count = stats
                .skipped_tile_count
                .saturating_add(candidate_count.saturating_sub(active_count));
        });
    }
    let mut mask = GpuMaskPages::allocate(template, required_filter_radius, geometry_bytes)?;
    mask.support_bounds = Some(prepared.coverage_bounds);
    // The zeroed page already represents an entirely offscreen or empty path.
    // Keep later inversion, feather, expansion, and combine operations intact.
    if active_tile_count == 0 {
        return Ok(mask);
    }
    let mut geometry_reservation = GpuContext::reserve_transient(
        &mask.context,
        geometry_bytes,
        "vector mask raster geometry",
    )?;
    let upload_started = telemetry_enabled.then(Instant::now);
    let buffers = crate::gpu_vector_rows::upload_fill(&mask.context, &prepared)?;
    if let Some(started) = upload_started {
        update_mask_telemetry(|stats| {
            stats.cpu_geometry_upload_us = stats
                .cpu_geometry_upload_us
                .saturating_add(elapsed_us(started));
        });
    }
    let mut encoder = mask
        .context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Rasterize and pack vector mask tiles"),
        });
    let suppress_per_tile_timestamps = mask.context.pass_timestamp_scope_active();
    let timestamp_span = mask
        .context
        .compute_pass_timestamp_span("mask/rasterize-direct-packed-all-tiles");
    let tile_encode_started = telemetry_enabled.then(Instant::now);
    let mut active_tile_index = 0usize;
    for tile in tiles.iter().copied() {
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-mask-pages",
                "render canceled",
            ));
        }
        if !vector_coverage::coverage_tile_intersects_bounds(tile, prepared.coverage_bounds) {
            continue;
        }
        let [tile_width, tile_height] = tile.high_size();
        let [tile_x, tile_y] = tile.high_origin();
        let page_index = mask
            .page_for_row(tile_y)
            .ok_or_else(|| fail("mask tile does not map to a storage page"))?;
        let page = &mask.layout.pages[page_index];
        if tile_y + tile_height > page.start_row + page.rows {
            return Err(fail("mask tile crosses a storage page boundary"));
        }
        let is_first_tile = active_tile_index == 0;
        let is_last_tile = active_tile_index + 1 == active_tile_count;
        let coverage_timestamp =
            timestamp_span
                .as_ref()
                .and_then(|span| match (is_first_tile, is_last_tile) {
                    (true, true) => Some(span.whole_pass()),
                    (true, false) => Some(span.beginning()),
                    (false, true) => Some(span.ending()),
                    (false, false) => None,
                });
        crate::gpu_vector_rows::render_region_into_encoder_with_timestamp(
            crate::gpu_vector_rows::GpuVectorRegionRequest {
                template,
                prepared: &prepared,
                buffers: &buffers,
                logical_size: [tile_width, tile_height],
                global_origin: [tile_x, tile_y],
                output: &buffers.unused_output_texture,
                packed_mask: Some(crate::gpu_vector_rows::PackedMaskOutput {
                    buffer: &mask.pages[page_index],
                    page_start_row: page.start_row,
                    page_rows: page.rows,
                    words_per_row: mask.layout.width / 4,
                    canvas_width: mask.layout.width,
                    canvas_height: mask.layout.height,
                }),
                timestamp_writes: coverage_timestamp,
                suppress_default_timestamp: suppress_per_tile_timestamps,
            },
            &mut encoder,
            cancelled,
        )?;
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-mask-pages",
                "render canceled",
            ));
        }
        active_tile_index += 1;
    }
    if let Some(started) = tile_encode_started {
        update_mask_telemetry(|stats| {
            stats.cpu_tile_encode_us = stats.cpu_tile_encode_us.saturating_add(elapsed_us(started));
        });
    }
    // One ordered command buffer retains packed-byte raster writes and all
    // per-tile parameter resources through a single tracked queue submission.
    let shape_submit_started = telemetry_enabled.then(Instant::now);
    let submission = mask.context.queue.submit([encoder.finish()]);
    #[cfg(test)]
    MASK_RASTERIZE_SUBMISSIONS.fetch_add(1, Ordering::SeqCst);
    if let Some(started) = shape_submit_started {
        update_mask_telemetry(|stats| {
            stats.batched_shape_submit_count = stats.batched_shape_submit_count.saturating_add(1);
            stats.cpu_shape_submit_us = stats
                .cpu_shape_submit_us
                .saturating_add(elapsed_us(started));
        });
    }
    mask._reservation.track_submission(&submission);
    geometry_reservation.track_submission(&submission);
    Ok(mask)
}

static MORPH_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static PREFIX_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static SCAN_BLOCKS_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static BOX_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();

fn empty_storage_buffer(context: &GpuContext, label: &'static str) -> Arc<wgpu::Buffer> {
    Arc::new(context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: 4,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    }))
}

fn uniform_buffer(context: &GpuContext, label: &'static str, values: &[u32]) -> wgpu::Buffer {
    let contents = values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect::<Vec<_>>();
    context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: &contents,
            usage: wgpu::BufferUsages::UNIFORM,
        })
}

fn compute_pipeline(
    context: &GpuContext,
    cache: &OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>>,
    source: &'static str,
    label: &'static str,
) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = cache.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("mask compute pipeline cache lock poisoned"))?;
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
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let built = Arc::new(
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(label),
            layout: None,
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

fn prefix_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    compute_pipeline(context, &PREFIX_PIPELINE, PREFIX_WGSL, "Paged mask prefix")
}

fn scan_blocks_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    compute_pipeline(
        context,
        &SCAN_BLOCKS_PIPELINE,
        SCAN_BLOCKS_WGSL,
        "Mask prefix block scan",
    )
}

fn box_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    compute_pipeline(
        context,
        &BOX_PIPELINE,
        BOX_WGSL,
        "Paged exact mask box blur",
    )
}

fn morph_pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = MORPH_PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("mask morph pipeline lock poisoned"))?;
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
        label: Some("Immutable packed-u8 mask morphology"),
        entries: &[0, 1, 2, 3]
            .map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage {
                        read_only: binding != 3,
                    },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            })
            .into_iter()
            .chain(std::iter::once(wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(48),
                },
                count: None,
            }))
            .collect::<Vec<_>>(),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Paged mask morphology layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Paged mask morphology"),
        source: wgpu::ShaderSource::Wgsl(MORPH_WGSL.into()),
    });
    let built = Arc::new(
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Paged mask morphology"),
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

#[cfg(test)]
fn reference_block_prefix(line: &[u8]) -> (Vec<u32>, Vec<u16>) {
    let words_per_block = PREFIX_BLOCK_PIXELS / 4;
    let block_count = line.len().div_ceil(PREFIX_BLOCK_PIXELS);
    let mut offsets = Vec::with_capacity(block_count);
    let mut word_prefix = Vec::with_capacity(line.len().div_ceil(4));
    let mut cumulative = 0u32;
    for block in 0..block_count {
        offsets.push(cumulative);
        let block_start = block * PREFIX_BLOCK_PIXELS;
        let block_end = (block_start + PREFIX_BLOCK_PIXELS).min(line.len());
        let mut local = 0u32;
        for word in 0..words_per_block {
            let word_start = block_start + word * 4;
            if word_start >= block_end {
                break;
            }
            word_prefix.push(local as u16);
            let word_end = (word_start + 4).min(block_end);
            local += line[word_start..word_end]
                .iter()
                .map(|value| u32::from(*value))
                .sum::<u32>();
        }
        cumulative += local;
    }
    (offsets, word_prefix)
}

#[cfg(test)]
fn reference_prefix_at(line: &[u8], offsets: &[u32], word_prefix: &[u16], end: usize) -> u32 {
    if end == 0 {
        return 0;
    }
    let position = end - 1;
    let block = position / PREFIX_BLOCK_PIXELS;
    let word = position / 4;
    let byte = position % 4;
    offsets[block]
        + u32::from(word_prefix[word])
        + line[word * 4..word * 4 + byte + 1]
            .iter()
            .map(|value| u32::from(*value))
            .sum::<u32>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::Time,
        render::{Image, ImageRole},
    };

    #[test]
    fn prepared_mask_geometry_key_tracks_exact_shape_transform_and_extent() {
        let shape = Shape {
            kind: "rectangle".into(),
            points: vec![[1.0, 2.0], [17.0, 23.0]],
        };
        let transform = [1.0, 0.25, -0.5, 1.0, 4.0, 8.0];
        let key = prepared_mask_geometry_key(&shape, transform, 640, 360).unwrap();
        assert_eq!(
            key,
            prepared_mask_geometry_key(&shape, transform, 640, 360).unwrap()
        );
        assert_ne!(
            key,
            prepared_mask_geometry_key(&shape, [1.0, 0.25, -0.5, 1.0, 4.0, 8.000_001], 640, 360)
                .unwrap()
        );
        assert_ne!(
            key,
            prepared_mask_geometry_key(&shape, transform, 641, 360).unwrap()
        );
        let changed_shape = Shape {
            points: vec![[1.0, 2.0], [17.0, 23.000_001]],
            ..shape
        };
        assert_ne!(
            key,
            prepared_mask_geometry_key(&changed_shape, transform, 640, 360).unwrap()
        );
    }

    fn test_frame(width: u32, height: u32) -> GpuFrame {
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

    fn reference_box(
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
                let value = ((sum + ((end - start) as u64 / 2)) / (end - start) as u64) as u8;
                output[y * width + x] = value;
            }
        }
        output
    }

    fn read_page(page: &wgpu::Buffer, bytes: u64, context: &GpuContext) -> Vec<u8> {
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Mask prefix native oracle readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Mask prefix native oracle copy"),
            });
        encoder.copy_buffer_to_buffer(page, 0, &readback, 0, bytes);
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
        let mapped = readback.slice(..).get_mapped_range().unwrap();
        mapped.to_vec()
    }

    #[test]
    fn four_k_layout_pages_fit_binding_and_radius_limits() {
        let layout = MaskPageLayout::new(16_384, 8_640, 128 * 1024 * 1024, 2_000).unwrap();
        assert_eq!(layout.page_rows, 4_096);
        assert_eq!(layout.pages.len(), 3);
        assert_eq!(layout.pages[0].bytes, 64 * 1024 * 1024);
        assert_eq!(layout.pages[1].bytes, 64 * 1024 * 1024);
        assert_eq!(layout.pages[2].rows, 448);
        assert_eq!(layout.total_bytes, 16_384 * 8_640);
        assert!(layout
            .pages
            .iter()
            .all(|page| page.bytes <= 128 * 1024 * 1024));
    }

    #[test]
    fn working_set_accounts_for_packed_word_prefix_and_frame_boundaries() {
        let layout = MaskPageLayout::new(16_384, 8_640, 128 * 1024 * 1024, 2_000).unwrap();
        let bytes = layout.working_set_bytes(3, 1, 512 * 512 * 16, 0).unwrap();
        assert_eq!(layout.total_bytes / 2, 70_778_880);
        assert!(bytes > layout.total_bytes * 3);
        assert!(bytes < 1024 * 1024 * 1024);
    }

    #[test]
    fn prefix_layout_uses_half_byte_per_pixel_and_global_block_tables() {
        let horizontal = PrefixLayout::new(16_384, 8_640, 4_096, PrefixAxis::Horizontal).unwrap();
        let vertical = PrefixLayout::new(16_384, 8_640, 4_096, PrefixAxis::Vertical).unwrap();
        assert_eq!(horizontal.total_prefix_bytes, 70_778_880);
        assert_eq!(vertical.total_prefix_bytes, 70_778_880);
        assert_eq!(horizontal.max_page_prefix_bytes, 33_554_432);
        assert_eq!(vertical.max_page_prefix_bytes, 33_554_432);
        assert_eq!(
            horizontal.block_table_bytes + vertical.block_table_bytes,
            8_880_128
        );
        assert_eq!(
            horizontal.prefix_word_index(8_639, 16_383, 8_192, 4_096),
            Some(917_503)
        );
        assert_eq!(
            vertical.prefix_word_index(16_383, 8_639, 8_192, 4_096),
            Some(8_388_151)
        );
        assert_eq!(horizontal.block_index(8_639, 16_383), Some(552_959));
        assert_eq!(vertical.block_index(16_383, 8_639), Some(557_055));
    }

    #[test]
    fn prefix_layout_charges_padding_for_odd_packed_words_and_page_tails() {
        let high_width = 12; // Three source bytes per row, so the final u16 is padded.
        let high_height = 1_028; // Last page contains four rows: one padded u32 per column.
        let mask = MaskPageLayout::new(high_width, high_height, 8 * 1024, 1).unwrap();
        let horizontal = PrefixLayout::new(
            high_width,
            high_height,
            mask.page_rows,
            PrefixAxis::Horizontal,
        )
        .unwrap();
        let vertical = PrefixLayout::new(
            high_width,
            high_height,
            mask.page_rows,
            PrefixAxis::Vertical,
        )
        .unwrap();
        assert_eq!(mask.pages.last().unwrap().rows, 4);
        assert_eq!(horizontal.total_prefix_bytes, high_height as u64 * 8);
        assert_eq!(vertical.total_prefix_bytes, high_width as u64 * 516);
        assert_eq!(horizontal.page_bytes(high_width, 4), Some(32));
        assert_eq!(vertical.page_bytes(high_width, 4), Some(48));
        let estimate = mask.working_set_bytes(2, 1, 0, 0).unwrap();
        assert!(estimate >= mask.total_bytes * 2 + horizontal.total_prefix_bytes);
        assert!(estimate >= mask.total_bytes * 2 + vertical.total_prefix_bytes);
    }

    #[test]
    fn page_layout_refuses_insufficient_storage_binding_for_filter_radius() {
        assert!(MaskPageLayout::new(32_768, 8_640, 32 * 1024 * 1024, 2_000).is_none());
        assert!(MaskPageLayout::new(16_384, 8_640, 128 * 1024 * 1024, 4_096).is_none());
    }

    #[test]
    #[ignore = "requires native GPU; verifies prepared geometry cache invalidation and purge"]
    fn prepared_mask_geometry_cache_hits_exact_static_inputs_and_purges() {
        purge_prepared_mask_geometry_cache();
        let frame = test_frame(32, 24);
        let shape = Shape {
            kind: "rectangle".into(),
            points: vec![[3.25, 4.5], [22.75, 18.25]],
        };
        reset_mask_rasterization_telemetry(true);
        let first =
            rasterize_shape(&frame, &shape, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0, &|| false).unwrap();
        drop(first);
        let second =
            rasterize_shape(&frame, &shape, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0, &|| false).unwrap();
        drop(second);
        let animated =
            rasterize_shape(&frame, &shape, [1.0, 0.0, 0.0, 1.0, 0.0, 0.125], 0, &|| {
                false
            })
            .unwrap();
        drop(animated);
        let stats = take_mask_rasterization_telemetry();
        assert_eq!(stats.prepared_geometry_cache_misses, 2);
        assert_eq!(stats.prepared_geometry_cache_hits, 1);
        assert!(stats.prepared_geometry_cache_bytes > 0);

        purge_prepared_mask_geometry_cache();
        reset_mask_rasterization_telemetry(true);
        let after_purge =
            rasterize_shape(&frame, &shape, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0, &|| false).unwrap();
        drop(after_purge);
        let after_purge_stats = take_mask_rasterization_telemetry();
        assert_eq!(after_purge_stats.prepared_geometry_cache_misses, 1);
        assert_eq!(after_purge_stats.prepared_geometry_cache_hits, 0);
    }

    #[test]
    #[ignore = "requires native GPU; compares directly packed mask bytes with TinySkia"]
    fn direct_packed_mask_raster_matches_tinyskia_across_tile_and_page_edges() {
        use resvg::tiny_skia::{FillRule, Paint, Pixmap, Transform};

        let sentinel = [0.125, 0.375, 0.625, 0.875];
        let source_pixels = vec![sentinel; 130 * 1_300];
        let frame = GpuFrame::upload_image(
            &Image {
                role: ImageRole::Color,
                width: 130,
                height: 1_300,
                time: Time::new(0, 24).unwrap(),
                pixels: source_pixels.clone(),
            },
            32,
            false,
        )
        .unwrap();
        let shape = Shape {
            kind: "bezier".into(),
            points: vec![
                [124.0, 1_020.0],
                [124.0, 1_020.0],
                [132.0, 1_018.0],
                [132.0, 1_020.0],
                [136.0, 1_021.0],
                [134.0, 1_026.0],
                [134.0, 1_026.0],
                [132.0, 1_033.0],
                [128.0, 1_032.0],
                [128.0, 1_032.0],
                [122.0, 1_034.0],
                [122.0, 1_027.0],
                [122.0, 1_027.0],
                [120.0, 1_022.0],
                [124.0, 1_020.0],
            ],
        };
        let transform = [0.98, 0.16, -0.16, 0.98, 1.25, -0.75];
        let mask = rasterize_shape(&frame, &shape, transform, 0, &|| false).unwrap();
        let context = mask.context.clone();
        let mut actual = Vec::with_capacity(mask.layout.total_bytes as usize);
        for (page, span) in mask.pages.iter().zip(&mask.layout.pages) {
            actual.extend(read_page(page, span.bytes, &context));
        }

        let high_width = 130 * 4;
        let high_height = 1_300 * 4;
        let path = vector_coverage::path(&shape).unwrap();
        let high_transform = transform.map(|value| (value * 4.0) as f32);
        let transformed = path
            .transform(Transform::from_row(
                high_transform[0],
                high_transform[1],
                high_transform[2],
                high_transform[3],
                high_transform[4],
                high_transform[5],
            ))
            .unwrap();
        let mut pixmap = Pixmap::new(high_width, high_height).unwrap();
        let mut paint = Paint::default();
        paint.set_color_rgba8(255, 255, 255, 255);
        pixmap.fill_path(
            &transformed,
            &paint,
            FillRule::EvenOdd,
            Transform::identity(),
            None,
        );
        let expected = pixmap
            .data()
            .chunks_exact(4)
            .map(|pixel| pixel[3])
            .collect::<Vec<_>>();
        assert_eq!(
            mask.layout.pages.len(),
            2,
            "fixture crosses a page boundary"
        );
        assert_eq!(actual.len(), expected.len());
        assert_eq!(
            actual, expected,
            "direct packed mask bytes must match TinySkia"
        );
        assert_eq!(
            frame.readback_image().unwrap().pixels,
            source_pixels,
            "direct packed raster must leave the source color frame unchanged"
        );
    }

    #[test]
    fn packed_word_prefix_matches_exact_windows_at_page_and_byte_boundaries() {
        let page_rows = 4_096usize;
        let line = (0..8_640usize)
            .map(|index| ((index * 37 + index / 7 + 11) % 256) as u8)
            .collect::<Vec<_>>();
        let (offsets, words) = reference_block_prefix(&line);
        let centers = [
            page_rows - 2_000,
            page_rows - 1,
            page_rows,
            page_rows + 1,
            page_rows + 1_999,
            page_rows + 2_000,
        ];
        for center in centers {
            for radius in [1usize, 2, 3, 255, 256, 2_000] {
                let start = center.saturating_sub(radius);
                let end = (center + radius + 1).min(line.len());
                let expected = line[start..end]
                    .iter()
                    .map(|value| u32::from(*value))
                    .sum::<u32>();
                let actual = reference_prefix_at(&line, &offsets, &words, end)
                    - reference_prefix_at(&line, &offsets, &words, start);
                assert_eq!(actual, expected, "center={center} radius={radius}");
            }
        }
        for endpoint_lane in 1..=3 {
            let end = page_rows + 256 + endpoint_lane;
            assert_eq!(
                reference_prefix_at(&line, &offsets, &words, end),
                line[..end]
                    .iter()
                    .map(|value| u32::from(*value))
                    .sum::<u32>()
            );
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks shared transient reservations"]
    fn page_and_morphology_reservations_follow_actual_live_buffers() {
        let frame = test_frame(16, 16);
        let context = frame.context();
        let baseline = context.transient_usage().unwrap().0;
        let pages = GpuMaskPages::allocate(&frame, 1, 0).unwrap();
        let page_bytes = pages.layout.total_bytes;
        assert_eq!(context.transient_usage().unwrap().0, baseline + page_bytes);

        let expanded = pages
            .morphology_stage(&[1], false, true, &|| false)
            .unwrap();
        assert_eq!(
            context.transient_usage().unwrap().0,
            baseline + page_bytes * 2
        );
        drop(pages);
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        assert_eq!(context.transient_usage().unwrap().0, baseline + page_bytes);
        drop(expanded);
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        assert_eq!(context.transient_usage().unwrap().0, baseline);

        let pages = GpuMaskPages::allocate(&frame, 1, 0).unwrap();
        let prefix = pages
            .build_prefix(PrefixAxis::Horizontal, &|| false)
            .unwrap();
        let prefix_bytes = prefix.layout.total_prefix_bytes + prefix.layout.block_table_bytes;
        let blurred = pages.box_blur_stage(&prefix, 1, &|| false).unwrap();
        assert_eq!(
            context.transient_usage().unwrap().0,
            baseline + page_bytes * 2 + prefix_bytes
        );
        drop(pages);
        drop(prefix);
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        assert_eq!(context.transient_usage().unwrap().0, baseline + page_bytes);
        drop(blurred);
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        assert_eq!(context.transient_usage().unwrap().0, baseline);

        let pages = GpuMaskPages::allocate(&frame, 1, 0).unwrap();
        let refusal = pages.morphology_stage(&[1], false, true, &|| true);
        assert!(refusal.is_err());
        assert_eq!(context.transient_usage().unwrap().0, baseline + page_bytes);
        drop(pages);
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        assert_eq!(context.transient_usage().unwrap().0, baseline);

        // A 3x3 source produces 12x12 coverage: each local prefix page needs
        // row and page-tail padding beyond an exact half-byte-per-pixel size.
        let frame = test_frame(3, 3);
        let pages = GpuMaskPages::allocate(&frame, 1, 0).unwrap();
        let input = (0..(pages.layout.width * pages.layout.height))
            .map(|index| ((index * 37 + index / 5 + 19) % 256) as u8)
            .collect::<Vec<_>>();
        context.queue.write_buffer(&pages.pages[0], 0, &input);
        let prefix = pages
            .build_prefix(PrefixAxis::Horizontal, &|| false)
            .unwrap();
        assert_eq!(prefix.layout.total_prefix_bytes, 12 * 8);
        let horizontal = pages.box_blur_stage(&prefix, 3, &|| false).unwrap();
        let horizontal_bytes = read_page(
            &horizontal.pages[0],
            horizontal.layout.total_bytes,
            &context,
        );
        let expected = reference_box(&input, 12, 12, 3, true);
        assert_eq!(horizontal_bytes, expected);

        let vertical_prefix = horizontal
            .build_prefix(PrefixAxis::Vertical, &|| false)
            .unwrap();
        let vertical_prefix_bytes = read_page(
            &vertical_prefix.local_pages[0],
            vertical_prefix.layout.total_prefix_bytes,
            &context,
        );
        let mut expected_vertical_prefix = Vec::new();
        for x in 0..12 {
            let sum_after_four = (0..4).map(|y| u16::from(expected[y * 12 + x])).sum::<u16>();
            let sum_after_eight = (0..8).map(|y| u16::from(expected[y * 12 + x])).sum::<u16>();
            expected_vertical_prefix
                .extend_from_slice(&u32::from(sum_after_four).wrapping_shl(16).to_le_bytes());
            expected_vertical_prefix.extend_from_slice(&u32::from(sum_after_eight).to_le_bytes());
        }
        assert_eq!(vertical_prefix_bytes, expected_vertical_prefix);
        let offset_bytes = read_page(
            &vertical_prefix.block_offsets,
            vertical_prefix.layout.block_table_bytes / 2,
            &context,
        );
        assert!(offset_bytes.iter().all(|value| *value == 0));
        let vertical = horizontal
            .box_blur_stage(&vertical_prefix, 2, &|| false)
            .unwrap();
        let vertical_bytes = read_page(&vertical.pages[0], vertical.layout.total_bytes, &context);
        assert_eq!(vertical_bytes, reference_box(&expected, 12, 12, 2, false));
    }
}

#[cfg(test)]
#[path = "gpu_mask_roi_tests.rs"]
mod gpu_mask_roi_tests;
