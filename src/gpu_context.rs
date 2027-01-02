//! Process-wide native GPU device and queue shared by compute backends.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    ops::Deref,
    sync::{Arc, Mutex, OnceLock, Weak},
};

const MAX_GPU_PASS_TIMESTAMP_SAMPLES: u32 = 64;

struct PassTimestampCollector {
    prefix: Option<String>,
    query_set: Arc<wgpu::QuerySet>,
    capacity: u32,
    next: u32,
    labels: Vec<String>,
    dropped: u32,
}

thread_local! {
    static ACTIVE_PASS_TIMESTAMP_COLLECTOR: std::cell::RefCell<Option<Arc<Mutex<PassTimestampCollector>>>> = const { std::cell::RefCell::new(None) };
}

/// Timestamp indices reserved for one compute pass in the active bounded
/// preview collection. The token keeps the query set alive through encoding.
pub struct GpuPassTimestampWrites {
    query_set: Arc<wgpu::QuerySet>,
    start: Option<u32>,
    end: Option<u32>,
}

impl GpuPassTimestampWrites {
    pub fn descriptor(&self) -> wgpu::ComputePassTimestampWrites<'_> {
        wgpu::ComputePassTimestampWrites {
            query_set: &self.query_set,
            beginning_of_pass_write_index: self.start,
            end_of_pass_write_index: self.end,
        }
    }

    pub fn render_descriptor(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.query_set,
            beginning_of_pass_write_index: self.start,
            end_of_pass_write_index: self.end,
        }
    }
}

/// One bounded timestamp interval spanning several compute passes. This is
/// used for tiled mask rasterization, where per-tile samples would exceed the
/// preview collection cap and obscure the full operation cost.
pub struct GpuPassTimestampSpan {
    query_set: Arc<wgpu::QuerySet>,
    start: u32,
    end: u32,
}

impl GpuPassTimestampSpan {
    pub fn beginning(&self) -> GpuPassTimestampWrites {
        GpuPassTimestampWrites {
            query_set: self.query_set.clone(),
            start: Some(self.start),
            end: None,
        }
    }

    pub fn ending(&self) -> GpuPassTimestampWrites {
        GpuPassTimestampWrites {
            query_set: self.query_set.clone(),
            start: None,
            end: Some(self.end),
        }
    }

    pub fn whole_pass(&self) -> GpuPassTimestampWrites {
        GpuPassTimestampWrites {
            query_set: self.query_set.clone(),
            start: Some(self.start),
            end: Some(self.end),
        }
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct GpuPassTimestampSample {
    pub label: String,
    pub elapsed_ms: f64,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct GpuPassTimestampReport {
    pub samples: Vec<GpuPassTimestampSample>,
    pub dropped: u32,
}

/// Opt-in, thread-local pass timestamp collection for one preview worker.
/// At most 64 compute passes are sampled and their query results are read back
/// together after the render and display submissions finish.
pub struct GpuPassTimestampScope {
    context: Arc<GpuContext>,
    collector: Arc<Mutex<PassTimestampCollector>>,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
    reservation: Option<TransientReservation>,
    period_ns: f32,
    active: bool,
}

impl GpuPassTimestampScope {
    pub fn finish(mut self) -> crate::Result<GpuPassTimestampReport> {
        ACTIVE_PASS_TIMESTAMP_COLLECTOR.with(|active| {
            if active
                .borrow()
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &self.collector))
            {
                *active.borrow_mut() = None;
            }
        });
        self.active = false;
        let (query_set, labels, count, dropped) = {
            let collector = self.collector.lock().map_err(|error| {
                crate::error("GPU_TIMING", "preview.pass-timestamps", &error.to_string())
            })?;
            (
                collector.query_set.clone(),
                collector.labels.clone(),
                collector.next,
                collector.dropped,
            )
        };
        if count == 0 {
            return Ok(GpuPassTimestampReport {
                samples: Vec::new(),
                dropped,
            });
        }
        let bytes = u64::from(count) * 16;
        let mut encoder =
            self.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("preview per-pass timestamp resolve"),
                });
        encoder.resolve_query_set(&query_set, 0..count * 2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.readback, 0, bytes);
        let submission = self.context.queue.submit([encoder.finish()]);
        if let Some(reservation) = self.reservation.as_mut() {
            reservation.track_submission(&submission);
        }
        let slice = self.readback.slice(..bytes);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(|error| {
                crate::error("GPU_TIMING", "preview.pass-timestamps", &error.to_string())
            })?;
        rx.recv()
            .map_err(|error| {
                crate::error("GPU_TIMING", "preview.pass-timestamps", &error.to_string())
            })?
            .map_err(|error| {
                crate::error("GPU_TIMING", "preview.pass-timestamps", &error.to_string())
            })?;
        let mapped = slice.get_mapped_range().map_err(|error| {
            crate::error("GPU_TIMING", "preview.pass-timestamps", &error.to_string())
        })?;
        let mut samples = Vec::with_capacity(count as usize);
        for (index, label) in labels.into_iter().enumerate().take(count as usize) {
            let offset = index * 16;
            let start = u64::from_le_bytes(mapped[offset..offset + 8].try_into().unwrap());
            let end = u64::from_le_bytes(mapped[offset + 8..offset + 16].try_into().unwrap());
            if end < start || !self.period_ns.is_finite() || self.period_ns <= 0.0 {
                return Err(crate::error(
                    "GPU_TIMING",
                    "preview.pass-timestamps",
                    "device returned an invalid pass timestamp interval",
                ));
            }
            samples.push(GpuPassTimestampSample {
                label,
                elapsed_ms: (end - start) as f64 * self.period_ns as f64 / 1_000_000.0,
            });
        }
        drop(mapped);
        self.readback.unmap();
        Ok(GpuPassTimestampReport { samples, dropped })
    }
}

impl Drop for GpuPassTimestampScope {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        ACTIVE_PASS_TIMESTAMP_COLLECTOR.with(|active| {
            if active
                .borrow()
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &self.collector))
            {
                *active.borrow_mut() = None;
            }
        });
    }
}

/// Shared in-flight GPU scratch budget. Immutable graph frames, display
/// textures, and decoded-source caches have separate limits.
pub const MAX_GPU_TRANSIENT_BYTES: u64 = 1024 * 1024 * 1024;
/// Maximum storage binding and buffer size requested from devices that expose
/// more capacity. The adapter limit still wins on smaller GPUs.
pub const TARGET_GPU_STORAGE_BUFFER_BYTES: u64 = 512 * 1024 * 1024;

/// Build the same bounded limit request for headless and Studio-owned devices.
/// Keep all default/WebGPU safety limits while opting into enough storage for
/// UHD scene atlases and their mip chains on capable adapters.
pub fn bounded_requested_limits(adapter: &wgpu::Limits) -> wgpu::Limits {
    wgpu::Limits {
        max_storage_buffer_binding_size: adapter
            .max_storage_buffer_binding_size
            .min(TARGET_GPU_STORAGE_BUFFER_BYTES),
        max_buffer_size: adapter.max_buffer_size.min(TARGET_GPU_STORAGE_BUFFER_BYTES),
        ..wgpu::Limits::default()
    }
}

/// Request timestamps only when both adapter capabilities and the shared
/// device policy permit them. Encoder timestamps bracket the queue interval;
/// they are not a per-kernel profile and may include GPU idle gaps while the
/// CPU prepares later submissions.
pub fn bounded_requested_features(adapter: wgpu::Features) -> wgpu::Features {
    let mut requested = adapter & wgpu::Features::FLOAT32_BLENDABLE;
    if adapter.contains(wgpu::Features::TIMESTAMP_QUERY) {
        requested |= wgpu::Features::TIMESTAMP_QUERY;
        requested |= adapter & wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        requested |= adapter & wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES;
    }
    requested
}

pub struct GpuQueueTimestampScope {
    context: Arc<GpuContext>,
    query_set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
    reservation: Option<TransientReservation>,
    period_ns: f32,
}

impl GpuQueueTimestampScope {
    /// Finish the queue interval and return its device timestamp duration.
    /// The single 16-byte readback is intentionally blocking; callers should
    /// use this only in opt-in profiling runs, never ordinary interactive work.
    pub fn finish(mut self) -> crate::Result<f64> {
        let mut encoder =
            self.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("preview GPU timestamp end"),
                });
        encoder.write_timestamp(&self.query_set, 1);
        encoder.resolve_query_set(&self.query_set, 0..2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.readback, 0, 16);
        let submission = self.context.queue.submit([encoder.finish()]);
        if let Some(reservation) = self.reservation.as_mut() {
            reservation.track_submission(&submission);
        }
        let slice = self.readback.slice(..16);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(|error| crate::error("GPU_TIMING", "preview.timestamp", &error.to_string()))?;
        rx.recv()
            .map_err(|error| crate::error("GPU_TIMING", "preview.timestamp", &error.to_string()))?
            .map_err(|error| crate::error("GPU_TIMING", "preview.timestamp", &error.to_string()))?;
        let mapped = slice
            .get_mapped_range()
            .map_err(|error| crate::error("GPU_TIMING", "preview.timestamp", &error.to_string()))?;
        let first = u64::from_le_bytes(mapped[0..8].try_into().unwrap());
        let last = u64::from_le_bytes(mapped[8..16].try_into().unwrap());
        drop(mapped);
        self.readback.unmap();
        if last < first || !self.period_ns.is_finite() || self.period_ns <= 0.0 {
            return Err(crate::error(
                "GPU_TIMING",
                "preview.timestamp",
                "device returned an invalid timestamp interval",
            ));
        }
        Ok((last - first) as f64 * self.period_ns as f64 / 1_000_000.0)
    }
}

/// A shared queue whose enqueue operations cannot race UI surface configuration.
/// The gate covers enqueueing only. GPU completion waits and callbacks run
/// after releasing it so surface configuration can drain the existing queue.
pub struct GpuQueue {
    inner: wgpu::Queue,
    submission_lock: Arc<Mutex<()>>,
}

impl GpuQueue {
    fn new(inner: wgpu::Queue, submission_lock: Arc<Mutex<()>>) -> Self {
        Self {
            inner,
            submission_lock,
        }
    }

    pub fn submit<I>(&self, command_buffers: I) -> wgpu::SubmissionIndex
    where
        I: IntoIterator<Item = wgpu::CommandBuffer>,
    {
        with_submission_lock(&self.submission_lock, || self.inner.submit(command_buffers))
    }

    pub fn write_buffer(&self, buffer: &wgpu::Buffer, offset: u64, data: &[u8]) {
        with_submission_lock(&self.submission_lock, || {
            self.inner.write_buffer(buffer, offset, data)
        })
    }

    pub fn write_texture(
        &self,
        texture: wgpu::TexelCopyTextureInfo<'_>,
        data: &[u8],
        layout: wgpu::TexelCopyBufferLayout,
        size: wgpu::Extent3d,
    ) {
        with_submission_lock(&self.submission_lock, || {
            self.inner.write_texture(texture, data, layout, size)
        })
    }
}

fn with_submission_lock<T>(lock: &Mutex<()>, operation: impl FnOnce() -> T) -> T {
    // The mutex protects queue access, with no mutable application state.
    let _guard = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    operation()
}

impl Deref for GpuQueue {
    type Target = wgpu::Queue;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

/// Native scene completion token. For a Studio-adopted device the callback
/// is attached to the command buffer before submit. wgpu registers deferred
/// actions just after its inner submit; a racing UI submission can extend
/// the callback's watermark, never make it report an earlier completion.
pub struct SceneSubmissionFence {
    pub submission: wgpu::SubmissionIndex,
    completion: Option<std::sync::mpsc::Receiver<()>>,
}

/// Test-only headless opt-in witness for the same wait policy used by Studio.
thread_local! {
    static RESPONSIVE_SCENE_WAIT_DIAGNOSTIC:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    static INTERACTIVE_OPTICAL_PACING:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
#[doc(hidden)]
pub fn with_responsive_scene_wait_diagnostic<T>(operation:impl FnOnce()->T)->T {
    struct Restore(bool);
    impl Drop for Restore{fn drop(&mut self){RESPONSIVE_SCENE_WAIT_DIAGNOSTIC.with(|v|v.set(self.0));}}
    let _restore=Restore(RESPONSIVE_SCENE_WAIT_DIAGNOSTIC.with(|v|v.replace(true)));
    operation()
}
/// Explicit Composition foreground worker scope, never a saved setting.
/// RAM fill, background work and export retain their established throughput.
#[doc(hidden)]
pub fn with_interactive_scene_pacing<T>(enabled:bool,operation:impl FnOnce()->T)->T{
    struct Restore(bool);
    impl Drop for Restore{fn drop(&mut self){INTERACTIVE_OPTICAL_PACING.with(|v|v.set(self.0));}}
    let _restore=Restore(INTERACTIVE_OPTICAL_PACING.with(|v|v.replace(enabled)));
    operation()
}
pub struct GpuContext {
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<GpuQueue>,
    presentation_shared: bool,
    pub adapter_info: wgpu::AdapterInfo,
    pub adapter_limits: wgpu::Limits,
    pub format_features: wgpu::TextureFormatFeatures,
    pub adapter_features: wgpu::Features,
    pub device_features: wgpu::Features,
    pub failures: Arc<Mutex<Vec<String>>>,
    device_lost: Arc<Mutex<Option<String>>>,
    /// Error scopes are stack based per device; serialize pipeline creation.
    pub pipeline_lock: Mutex<()>,
    transient: Arc<Mutex<TransientBudget>>,
    logical_textures: Arc<Mutex<LogicalTextureBudget>>,
}

/// Live logical texture bytes retained by tracked frame/display wrappers.
/// It counts texture descriptor bytes including mip levels, but excludes
/// unwrapped resources, queued-command references after wrapper drop, and
/// internal driver allocations/residency.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct LogicalTextureUsage {
    pub current_bytes: u64,
    pub peak_bytes: u64,
    pub tracked_texture_count: usize,
}

/// Reservation admission totals are reported separately from texture bytes:
/// reservations may conservatively cover some of the same output resources.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct TransientReservationUsage {
    pub current_bytes: u64,
    pub peak_bytes: u64,
    pub reservation_count: usize,
    pub budget_limit_bytes: u64,
}

/// Separate logical texture ownership from allocation reservations. The two
/// byte totals must not be added as if disjoint because reservation estimates
/// may include the same texture allocation.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct GpuResourceUsage {
    pub tracked_textures: LogicalTextureUsage,
    pub transient_reservations: TransientReservationUsage,
}

#[derive(Debug, Default)]
struct LogicalTextureBudget {
    by_hash: HashMap<u64, Vec<LogicalTextureEntry>>,
    current_bytes: u64,
    peak_bytes: u64,
    next_id: u64,
}

#[derive(Debug)]
struct LogicalTextureEntry {
    id: u64,
    bytes: u64,
    owners: HashMap<u64, Weak<wgpu::Texture>>,
}

/// Lifetime token for one tracked wgpu texture. Texture hash/equality
/// registration deduplicates aliases while a wrapper lease retains it.
pub(crate) struct LogicalTextureLease {
    context: Weak<GpuContext>,
    texture_hash: u64,
    entry_id: u64,
    owner_id: u64,
}

impl Drop for LogicalTextureLease {
    fn drop(&mut self) {
        let Some(context) = self.context.upgrade() else {
            return;
        };
        let Ok(mut budget) = context.logical_textures.lock() else {
            return;
        };
        let (released_bytes, remove_bucket) = {
            let Some(entries) = budget.by_hash.get_mut(&self.texture_hash) else {
                return;
            };
            let Some(index) = entries.iter().position(|entry| entry.id == self.entry_id) else {
                return;
            };
            entries[index].owners.remove(&self.owner_id);
            if entries[index].owners.is_empty() {
                let bytes = entries.remove(index).bytes;
                (bytes, entries.is_empty())
            } else {
                (0, false)
            }
        };
        budget.current_bytes = budget.current_bytes.saturating_sub(released_bytes);
        if remove_bucket {
            budget.by_hash.remove(&self.texture_hash);
        }
    }
}

#[derive(Debug,Clone,Default,serde::Serialize)]
pub struct TransientLabelUsage{pub current_bytes:u64,pub pending_completion_bytes:u64,pub reservation_count:usize}
#[derive(Debug)]
struct TransientBudget {
    limit: u64,
    used: u64,
    reservations: usize,
    peak_used: u64,
    labels:std::collections::BTreeMap<String,TransientLabelUsage>,
}

impl Default for TransientBudget {
    fn default() -> Self {
        Self {
            limit: MAX_GPU_TRANSIENT_BYTES,
            used: 0,
            reservations: 0,
            peak_used: 0,
            labels:Default::default(),
        }
    }
}

impl TransientBudget {
    fn reserve(&mut self, bytes: u64) -> bool {
        let Some(used) = self.used.checked_add(bytes) else {
            return false;
        };
        if used > self.limit {
            return false;
        }
        self.used = used;
        self.reservations = self.reservations.saturating_add(1);
        self.peak_used = self.peak_used.max(used);
        true
    }

    fn reserve_labeled(&mut self,bytes:u64,label:&str)->bool{
        if !self.reserve(bytes){return false;}
        let e=self.labels.entry(label.to_owned()).or_default();e.current_bytes+=bytes;e.reservation_count+=1;true
    }
    fn mark_pending(&mut self,bytes:u64,label:&str){
        if let Some(e)=self.labels.get_mut(label){e.pending_completion_bytes+=bytes;}
    }
    fn release_labeled(&mut self,bytes:u64,label:&str,pending:bool){
        if let Some(e)=self.labels.get_mut(label){
            e.current_bytes=e.current_bytes.saturating_sub(bytes);e.reservation_count=e.reservation_count.saturating_sub(1);
            if pending{e.pending_completion_bytes=e.pending_completion_bytes.saturating_sub(bytes);}
            if e.reservation_count==0{self.labels.remove(label);}
        }
        self.release(bytes);
    }
    fn release(&mut self, bytes: u64) {
        self.used = self.used.saturating_sub(bytes);
        self.reservations = self.reservations.saturating_sub(1);
    }
}

fn release_after_queue_work<F>(budget: Arc<Mutex<TransientBudget>>, bytes: u64, register: F)
where
    F: FnOnce(Box<dyn FnOnce() + Send + 'static>),
{
    register(Box::new(move || {
        if let Ok(mut budget) = budget.lock() {
            budget.release(bytes);
        }
    }));
}

/// Reservation for transient GPU allocations. Callers acquire this before
/// allocating buffers/textures and keep it beside those resources. Tracking
/// queue submissions defers quota release until the queue reports completion.
/// Dropping the guard never blocks and never frees capacity while submitted
/// work may still reference the allocation.
pub struct TransientReservation {
    context: Arc<GpuContext>,
    bytes: u64,
    label: String,
    has_submission: bool,
}

impl TransientReservation {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn track_submission(&mut self, _submission: &wgpu::SubmissionIndex) {
        self.has_submission = true;
    }
    /// Adopt an extant GPU allocation that may have work already queued.
    /// Drop must register the normal completion callback even when this
    /// caller was not the original submitter. Does not submit empty work.
    pub(crate) fn track_existing_queue_work(&mut self) {
        self.has_submission=true;
    }
}

impl Drop for TransientReservation {
    fn drop(&mut self) {
        if self.has_submission {
            // The callback is queued after all work already submitted, so it
            // necessarily follows the tracked submission. It owns only the
            // budget state, avoiding a Queue -> GpuContext reference cycle.
            let budget = self.context.transient.clone();
            let queue = self.context.queue.clone();
            let bytes=self.bytes;let label=self.label.clone();
            if let Ok(mut b)=budget.lock(){b.mark_pending(bytes,&label);}
            // The completion callback owns only the ledger; UI and device
            // locks are never held while registering or invoking it.
            queue.on_submitted_work_done(move ||{if let Ok(mut b)=budget.lock(){b.release_labeled(bytes,&label,true);}});
        } else if let Ok(mut budget) = self.context.transient.lock() {
            budget.release_labeled(self.bytes,&self.label,false);
        }
    }
}

static CONTEXT: OnceLock<std::result::Result<Arc<GpuContext>, String>> = OnceLock::new();

pub fn shared() -> std::result::Result<Arc<GpuContext>, String> {
    CONTEXT
        .get_or_init(|| GpuContext::create().map(Arc::new))
        .clone()
}

impl GpuContext {
    /// Create an independent device context for diagnostics that must destroy
    /// and recreate a renderer without replacing the process-wide app context.
    pub(crate) fn standalone() -> std::result::Result<Arc<Self>, String> {
        Self::create().map(Arc::new)
    }

    pub fn pass_timestamp_status(&self) -> &'static str {
        if !self
            .adapter_features
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            "unsupported by adapter"
        } else if !self
            .device_features
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            "adapter supports pass timestamps, but device did not enable them"
        } else {
            "enabled"
        }
    }

    /// Reserve the bounded query/readback storage used by pass timestamp
    /// descriptors. This is opt-in and should wrap one preview worker.
    pub fn begin_gpu_pass_timestamp_scope(
        self: &Arc<Self>,
    ) -> crate::Result<Option<GpuPassTimestampScope>> {
        self.begin_gpu_pass_timestamp_scope_for_prefix(None)
    }
    /// Diagnostic subset: preserve the bounded query count and collect only
    /// matching pass labels; default profiler behavior remains unchanged.
    pub fn begin_gpu_pass_timestamp_scope_for_prefix(
        self:&Arc<Self>, prefix:Option<&str>
    )->crate::Result<Option<GpuPassTimestampScope>>{
        if !self
            .device_features
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            return Ok(None);
        }
        if ACTIVE_PASS_TIMESTAMP_COLLECTOR.with(|active| active.borrow().is_some()) {
            return Err(crate::error(
                "GPU_TIMING",
                "preview.pass-timestamps",
                "a pass timestamp collection is already active on this worker thread",
            ));
        }
        let capacity = MAX_GPU_PASS_TIMESTAMP_SAMPLES;
        let query_count = capacity * 2;
        let resolve_bytes = u64::from(capacity) * 16;
        let reservation_bytes = u64::from(capacity) * 48;
        let reservation =
            self.reserve_transient(reservation_bytes, "preview per-pass timestamp storage")?;
        let query_set = Arc::new(self.device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("preview per-pass timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: query_count,
        }));
        let resolve = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("preview pass timestamp resolve buffer"),
            size: resolve_bytes,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("preview pass timestamp readback buffer"),
            size: resolve_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let collector = Arc::new(Mutex::new(PassTimestampCollector {
            prefix:prefix.map(str::to_owned),
            query_set,
            capacity,
            next: 0,
            labels: Vec::with_capacity(capacity as usize),
            dropped: 0,
        }));
        ACTIVE_PASS_TIMESTAMP_COLLECTOR
            .with(|active| *active.borrow_mut() = Some(collector.clone()));
        Ok(Some(GpuPassTimestampScope {
            context: self.clone(),
            collector,
            resolve,
            readback,
            reservation: Some(reservation),
            period_ns: self.queue.get_timestamp_period(),
            active: true,
        }))
    }

    pub fn compute_pass_timestamp_writes(&self, label: &str) -> Option<GpuPassTimestampWrites> {
        if !self
            .device_features
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            return None;
        }
        ACTIVE_PASS_TIMESTAMP_COLLECTOR.with(|active| {
            let collector = active.borrow().as_ref()?.clone();
            let mut collector = collector.lock().ok()?;
            if collector.prefix.as_deref().is_some_and(|p|!label.starts_with(p)){return None;}
            if collector.next >= collector.capacity {
                collector.dropped = collector.dropped.saturating_add(1);
                return None;
            }
            let slot = collector.next;
            collector.next += 1;
            collector.labels.push(label.chars().take(96).collect());
            Some(GpuPassTimestampWrites {
                query_set: collector.query_set.clone(),
                start: Some(slot * 2),
                end: Some(slot * 2 + 1),
            })
        })
    }

    /// Reserve a single timestamp pair for the first and last pass of a
    /// multi-pass operation. It shares the worker's bounded 64-sample budget.
    pub fn compute_pass_timestamp_span(&self, label: &str) -> Option<GpuPassTimestampSpan> {
        if !self
            .device_features
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            return None;
        }
        ACTIVE_PASS_TIMESTAMP_COLLECTOR.with(|active| {
            let collector = active.borrow().as_ref()?.clone();
            let mut collector = collector.lock().ok()?;
            if collector.prefix.as_deref().is_some_and(|p|!label.starts_with(p)){return None;}
            if collector.next >= collector.capacity {
                collector.dropped = collector.dropped.saturating_add(1);
                return None;
            }
            let slot = collector.next;
            collector.next += 1;
            collector.labels.push(label.chars().take(96).collect());
            Some(GpuPassTimestampSpan {
                query_set: collector.query_set.clone(),
                start: slot * 2,
                end: slot * 2 + 1,
            })
        })
    }

    pub fn pass_timestamp_scope_active(&self) -> bool {
        self.device_features
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            && ACTIVE_PASS_TIMESTAMP_COLLECTOR.with(|active| active.borrow().is_some())
    }

    pub fn queue_timestamp_status(&self) -> &'static str {
        let required =
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        if !self.adapter_features.contains(required) {
            "unsupported by adapter"
        } else if !self.device_features.contains(required) {
            "adapter supports timestamps, but device did not enable them"
        } else {
            "enabled"
        }
    }

    /// Start an opt-in queue timestamp interval. `None` means the adapter did
    /// not expose the exact feature set requested by both headless and Studio.
    pub fn begin_gpu_queue_timestamp_scope(
        self: &Arc<Self>,
    ) -> crate::Result<Option<GpuQueueTimestampScope>> {
        let needed =
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        if !self.device_features.contains(needed) {
            return Ok(None);
        }
        let mut reservation = self.reserve_transient(48, "preview timestamp buffers")?;
        let query_set = self.device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("preview queue interval timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let resolve = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("preview timestamp resolve buffer"),
            size: 16,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("preview timestamp readback buffer"),
            size: 16,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("preview GPU timestamp start"),
            });
        encoder.write_timestamp(&query_set, 0);
        let submission = self.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        Ok(Some(GpuQueueTimestampScope {
            context: self.clone(),
            query_set,
            resolve,
            readback,
            reservation: Some(reservation),
            period_ns: self.queue.get_timestamp_period(),
        }))
    }
    /// Installs eframe's device before any application GPU runtime is created.
    ///
    /// Desktop rendering must share the device that backs egui's native
    /// textures. The process-wide OnceLock deliberately makes this a one-shot
    /// choice: replacing the context after a runtime has cached pipelines or
    /// textures would make those resources belong to the wrong device.
    pub fn install_eframe_render_state(
        state: &eframe::egui_wgpu::RenderState,
        repaint_context: &eframe::egui::Context,
    ) -> std::result::Result<Arc<Self>, String> {
        let context = Self::from_eframe_render_state(state, repaint_context).map(Arc::new);
        CONTEXT
            .set(context.clone())
            .map_err(|_| "GPU context was initialized before eframe device adoption".to_owned())?;
        context
    }

    fn from_eframe_render_state(
        state: &eframe::egui_wgpu::RenderState,
        repaint_context: &eframe::egui::Context,
    ) -> std::result::Result<Self, String> {
        let adapter_info = state.adapter.get_info();
        if !matches!(
            adapter_info.backend,
            wgpu::Backend::Metal | wgpu::Backend::Dx12
        ) || matches!(adapter_info.device_type, wgpu::DeviceType::Cpu)
        {
            return Err("real Metal/D3D12 GPU required".into());
        }
        let format_features = state
            .adapter
            .get_texture_format_features(wgpu::TextureFormat::Rgba32Float);
        if !format_features.allowed_usages.contains(
            wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
        ) {
            return Err("RGBA32F storage/copy unsupported on eframe device".into());
        }
        let device = state.device.clone();
        let queue = Arc::new(GpuQueue::new(
            state.queue.clone(),
            state.queue_submission_lock.clone(),
        ));
        let device_features = device.features();
        let adapter_features = state.adapter.features();
        let required = bounded_requested_features(adapter_features);
        if !device_features.contains(required) {
            return Err(format!(
                "eframe device is missing requested GPU features: {:?}",
                required - device_features
            ));
        }
        let failures = Arc::new(Mutex::new(Vec::new()));
        let device_lost = Arc::new(Mutex::new(None));
        let repaint_context = repaint_context.clone();
        let repaint: Arc<dyn Fn() + Send + Sync> =
            Arc::new(move || repaint_context.request_repaint());
        install_failure_handlers(&device, &failures, &device_lost, Some(repaint));
        Ok(Self {
            device: Arc::new(device),
            queue,
            presentation_shared:true,
            adapter_info,
            adapter_limits: state.adapter.limits(),
            format_features,
            adapter_features,
            device_features,
            failures,
            device_lost,
            pipeline_lock: Mutex::new(()),
            transient: Arc::new(Mutex::new(TransientBudget::default())),
            logical_textures: Arc::new(Mutex::new(LogicalTextureBudget::default())),
        })
    }

    fn create() -> std::result::Result<Self, String> {
        let backends = crate::gpu_backend::selected_backends()?;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapters = pollster::block_on(instance.enumerate_adapters(backends));
        if adapters.is_empty() {
            return Err(crate::gpu::no_adapter_message(backends, &adapters));
        }
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
            ..Default::default()
        }))
        .map_err(|error| {
            format!(
                "{}; request failed: {error}",
                crate::gpu::no_adapter_message(backends, &adapters)
            )
        })?;
        let adapter_info = adapter.get_info();
        if !matches!(
            adapter_info.backend,
            wgpu::Backend::Metal | wgpu::Backend::Dx12
        ) || matches!(adapter_info.device_type, wgpu::DeviceType::Cpu)
        {
            return Err("real Metal/D3D12 GPU required".into());
        }
        let format_features = adapter.get_texture_format_features(wgpu::TextureFormat::Rgba32Float);
        if !format_features.allowed_usages.contains(
            wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
        ) {
            return Err("RGBA32F storage/copy unsupported".into());
        }
        let adapter_limits = adapter.limits();
        let adapter_features = adapter.features();
        let requested_features = bounded_requested_features(adapter_features);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("AetherFlow shared GPU context"),
            required_features: requested_features,
            required_limits: bounded_requested_limits(&adapter_limits),
            ..Default::default()
        }))
        .map_err(|error| error.to_string())?;
        let device_features = device.features();
        let failures = Arc::new(Mutex::new(Vec::new()));
        let device_lost = Arc::new(Mutex::new(None));
        install_failure_handlers(&device, &failures, &device_lost, None);
        Ok(Self {
            device: Arc::new(device),
            queue: Arc::new(GpuQueue::new(queue, Arc::new(Mutex::new(())))),
            presentation_shared:false,
            adapter_info,
            adapter_limits,
            format_features,
            adapter_features,
            device_features,
            failures,
            device_lost,
            pipeline_lock: Mutex::new(()),
            transient: Arc::new(Mutex::new(TransientBudget::default())),
            logical_textures: Arc::new(Mutex::new(LogicalTextureBudget::default())),
        })
    }

    /// The first device-loss callback for this context, if any.
    pub fn device_lost_reason(&self) -> Option<String> {
        self.device_lost
            .lock()
            .ok()
            .and_then(|reason| reason.clone())
    }

    /// Fail closed after an asynchronous validation error or device loss.
    pub fn ensure_healthy(&self) -> std::result::Result<(), String> {
        ensure_healthy(&self.failures)
    }

    /// Only the adopted presentation device (or the explicit native
    /// diagnostic) needs UI-latency scheduling; offline Final remains stock.
    pub(crate) fn responsive_scene_wait_active(&self)->bool {
        self.presentation_shared||RESPONSIVE_SCENE_WAIT_DIAGNOSTIC.with(|v|v.get())
    }
    pub(crate) fn interactive_optical_batch_active(&self)->bool{
        self.responsive_scene_wait_active()&&INTERACTIVE_OPTICAL_PACING.with(|v|v.get())
    }
    /// Scene commands that share the eframe presentation device cannot call
    /// Device::poll(Wait) for a long fence. wgpu-core 30 holds its snatchable
    /// resource reader across that HAL wait; Queue::present needs the writer.
    /// Register a completion action on the command buffer before enqueueing.
    #[doc(hidden)]
    pub fn submit_scene_fence(&self, command:wgpu::CommandBuffer)->SceneSubmissionFence {
        let responsive=self.responsive_scene_wait_active();
        let completion=if responsive{
            let(tx,rx)=std::sync::mpsc::sync_channel(1);
            command.on_submitted_work_done(move||{let _=tx.try_send(());});
            Some(rx)
        }else{None};
        SceneSubmissionFence{submission:self.queue.submit([command]),completion}
    }

    /// Preserve the same actual GPU completion and 30s scene watchdog.
    /// Poll once per short slice then sleep outside all wgpu locks. A callback
    /// is not success after device failure; retain the existing health/error
    /// scope checks in the scene caller. Cancelled scene commands still drain
    /// their accepted submission before scratch may be reused by another
    /// frame (same lifetime rule as the legacy blocking wait).
    #[doc(hidden)]
    pub fn wait_scene_fence(&self, fence:&SceneSubmissionFence, timeout:std::time::Duration)->std::result::Result<(),String>{
        let Some(completion)=&fence.completion else {
            return self.device.poll(wgpu::PollType::Wait{submission_index:Some(fence.submission.clone()),timeout:Some(timeout)})
                .map(|_|()).map_err(|e|e.to_string());
        };
        let deadline=std::time::Instant::now()+timeout;
        loop {
            self.device.poll(wgpu::PollType::Poll).map_err(|e|e.to_string())?;
            self.ensure_healthy()?;
            match completion.try_recv(){
                Ok(())=>{crate::profile_capture::count("3D responsive exact scene fence completed",1);return Ok(());},
                Err(std::sync::mpsc::TryRecvError::Disconnected)=>return Err("GPU scene completion callback disconnected".into()),
                Err(std::sync::mpsc::TryRecvError::Empty)=>{}
            }
            let remaining=deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero(){return Err("GPU scene submission completion timed out".into());}
            // Sleep on channel outside the native device reader lock. If
            // eframe's own submit/poll delivers the callback, wake immediately.
            match completion.recv_timeout(remaining.min(std::time::Duration::from_millis(1))){
                Ok(())=>{self.ensure_healthy()?;crate::profile_capture::count("3D responsive exact scene fence completed",1);return Ok(());},
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected)=>return Err("GPU scene completion callback disconnected".into()),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)=>{}
            }
        }
    }

    /// Reserve transient resources before allocation. The shared pool rejects
    /// concurrent/nested requests that would exceed the device-wide cap.
    pub fn reserve_transient(
        self: &Arc<Self>,
        bytes: u64,
        label: impl Into<String>,
    ) -> crate::Result<TransientReservation> {
        // Drive completion callbacks without blocking. A callback that has not
        // run keeps its reservation charged; admission never assumes that
        // dropped guards imply completed GPU work.
        if let Err(error) = self.device.poll(wgpu::PollType::Poll) {
            if let Ok(mut failures) = self.failures.lock() {
                failures.push(format!("GPU completion poll failed: {error}"));
            }
            return Err(crate::error(
                "GPU_UNAVAILABLE",
                "gpu.transient",
                &format!("GPU completion polling failed: {error}"),
            ));
        }
        self.ensure_healthy()
            .map_err(|message| crate::error("GPU_UNAVAILABLE", "gpu.transient", &message))?;
        let label = label.into();
        let (used, limit) = {
            let mut budget = self.transient.lock().map_err(|_| {
                crate::error(
                    "GPU_RESOURCE_BUDGET",
                    "gpu.transient",
                    "budget lock is unavailable",
                )
            })?;
            let limit = budget.limit;
            if bytes <= limit && budget.reserve_labeled(bytes,&label) {
                return Ok(TransientReservation {
                    context: self.clone(),
                    bytes,
                    label,
                    has_submission: false,
                });
            }
            (budget.used, limit)
        };
        let pressure_miss =
            bytes <= limit && used.checked_add(bytes).is_some_and(|next| next > limit);
        let evicted = if pressure_miss {
            // Both optional caches hold actual GPU reservations. Evaluate
            // both eviction hooks without short-circuiting, no budget lock.
            let masks=crate::gpu_mask_stack::evict_filtered_mask_cache_for_context(self);
            let recipes=crate::mesh_texture::evict_static_recipe_cache_for_context(self);
            let generated=crate::mesh_texture::evict_idle_shader_map_cache_for_context(self);
            let merged=crate::gpu_material_maps::evict_idle_closed_merge_cache_for_context(self);
            let decoded=crate::gpu_mesh_textures::evict_idle_pressure_decoded_cache(self);
            let volumes=crate::volume::evict_sequence_cache_for_context(self);
            masks||recipes||generated||merged||decoded||volumes
        }else{false};
        if !evicted {
            self.log_transient_pressure(&label,bytes);
            return Err(crate::error(
                "GPU_RESOURCE_BUDGET",
                "gpu.transient",
                &format!(
                    "{label} requires {bytes} bytes; {used}/{limit} bytes are already reserved",
                ),
            ));
        }
        // The cache eviction helper drops reservations after releasing its
        // LRU mutex. Poll those queue callbacks before one admission retry;
        // never block or release bytes ahead of actual work completion.
        if let Err(error) = self.device.poll(wgpu::PollType::Poll) {
            if let Ok(mut failures) = self.failures.lock() {
                failures.push(format!("GPU completion poll failed: {error}"));
            }
            return Err(crate::error(
                "GPU_UNAVAILABLE",
                "gpu.transient",
                &format!("GPU completion polling failed: {error}"),
            ));
        }
        self.ensure_healthy()
            .map_err(|message| crate::error("GPU_UNAVAILABLE", "gpu.transient", &message))?;
        let mut budget = self.transient.lock().map_err(|_| {
            crate::error(
                "GPU_RESOURCE_BUDGET",
                "gpu.transient",
                "budget lock is unavailable",
            )
        })?;
        let retry_used = budget.used;
        let retry_limit = budget.limit;
        if bytes > retry_limit || !budget.reserve_labeled(bytes,&label) {
            drop(budget);self.log_transient_pressure(&label,bytes);
            return Err(crate::error(
                "GPU_RESOURCE_BUDGET",
                "gpu.transient",
                &format!(
                    "{label} requires {bytes} bytes; {retry_used}/{retry_limit} bytes are already reserved"
                ),
            ));
        }
        Ok(TransientReservation {
            context: self.clone(),
            bytes,
            label,
            has_submission: false,
        })
    }

    /// Disjoint live/pending reservation breakdown. Logical texture totals
    /// overlap these bytes; never add the two ledgers as disjoint allocations.
    pub fn transient_usage_by_label(&self)->crate::Result<std::collections::BTreeMap<String,TransientLabelUsage>>{
        self.transient.lock().map(|b|b.labels.clone()).map_err(|_|crate::error("GPU_RESOURCE_BUDGET","gpu.transient","budget lock is unavailable"))
    }
    fn log_transient_pressure(&self,label:&str,bytes:u64){
        if std::env::var_os("AF_DIAGNOSTIC_TRANSIENT_LEDGER").as_deref()!=Some(std::ffi::OsStr::new("1")){return;}
        if let Ok(labels)=self.transient_usage_by_label(){eprintln!("native transient pressure {label} requests {bytes}: {}",serde_json::to_string(&labels).unwrap_or_default());}
    }
    /// Current transient scratch admission, for diagnostics and tests.
    pub fn transient_usage(&self) -> crate::Result<(u64, u64, usize)> {
        let budget = self.transient.lock().map_err(|_| {
            crate::error(
                "GPU_RESOURCE_BUDGET",
                "gpu.transient",
                "budget lock is unavailable",
            )
        })?;
        Ok((budget.used, budget.limit, budget.reservations))
    }

    /// Current and peak transient reservation accounting. This is an admission
    /// bound, reported separately because it can overlap tracked textures.
    pub fn transient_reservation_usage(&self) -> crate::Result<TransientReservationUsage> {
        let budget = self.transient.lock().map_err(|_| {
            crate::error(
                "GPU_RESOURCE_BUDGET",
                "gpu.transient",
                "budget lock is unavailable",
            )
        })?;
        Ok(TransientReservationUsage {
            current_bytes: budget.used,
            peak_bytes: budget.peak_used,
            reservation_count: budget.reservations,
            budget_limit_bytes: budget.limit,
        })
    }

    /// Current and peak logical bytes for textures retained by GpuFrame and
    /// GpuDisplayTexture wrappers. Unwrapped internal textures and driver
    /// residency overhead are not included.
    pub fn logical_texture_usage(&self) -> crate::Result<LogicalTextureUsage> {
        let budget = self.logical_textures.lock().map_err(|_| {
            crate::error(
                "GPU_RESOURCE_BUDGET",
                "gpu.logical-textures",
                "logical texture tracker is unavailable",
            )
        })?;
        Ok(LogicalTextureUsage {
            current_bytes: budget.current_bytes,
            peak_bytes: budget.peak_bytes,
            tracked_texture_count: budget.by_hash.values().map(Vec::len).sum(),
        })
    }

    /// Reset tracked texture high-water to current live usage. This interval is
    /// process-context scoped: concurrent render workers contribute to it.
    pub fn reset_logical_texture_peak(&self) -> crate::Result<LogicalTextureUsage> {
        let mut budget = self.logical_textures.lock().map_err(|_| {
            crate::error(
                "GPU_RESOURCE_BUDGET",
                "gpu.logical-textures",
                "logical texture tracker is unavailable",
            )
        })?;
        budget.peak_bytes = budget.current_bytes;
        Ok(LogicalTextureUsage {
            current_bytes: budget.current_bytes,
            peak_bytes: budget.peak_bytes,
            tracked_texture_count: budget.by_hash.values().map(Vec::len).sum(),
        })
    }

    pub fn gpu_resource_usage(&self) -> crate::Result<GpuResourceUsage> {
        Ok(GpuResourceUsage {
            tracked_textures: self.logical_texture_usage()?,
            transient_reservations: self.transient_reservation_usage()?,
        })
    }

    /// Begin a process-context accounting interval. The returned live values
    /// are the baseline; later peaks include concurrent users of this device.
    pub fn reset_gpu_resource_high_water(&self) -> crate::Result<GpuResourceUsage> {
        let tracked_textures = self.reset_logical_texture_peak()?;
        let transient_reservations = {
            let mut budget = self.transient.lock().map_err(|_| {
                crate::error(
                    "GPU_RESOURCE_BUDGET",
                    "gpu.transient",
                    "budget lock is unavailable",
                )
            })?;
            budget.peak_used = budget.used;
            TransientReservationUsage {
                current_bytes: budget.used,
                peak_bytes: budget.peak_used,
                reservation_count: budget.reservations,
                budget_limit_bytes: budget.limit,
            }
        };
        Ok(GpuResourceUsage {
            tracked_textures,
            transient_reservations,
        })
    }

    pub(crate) fn track_logical_texture(
        self: &Arc<Self>,
        texture: &Arc<wgpu::Texture>,
    ) -> crate::Result<LogicalTextureLease> {
        let size = texture.size();
        let format = texture.format();
        let block_size = format.block_copy_size(None).ok_or_else(|| {
            crate::error(
                "GPU_RESOURCE_BUDGET",
                "gpu.logical-textures",
                "texture format has no supported byte-size accounting",
            )
        })?;
        let (block_width, block_height) = format.block_dimensions();
        if size.depth_or_array_layers != 1
            || texture.dimension() != wgpu::TextureDimension::D2
            || texture.sample_count() != 1
            || block_width == 0
            || block_height == 0
        {
            return Err(crate::error(
                "GPU_RESOURCE_BUDGET",
                "gpu.logical-textures",
                "only single-layer, single-sample 2D textures are currently accounted",
            ));
        }
        let mut bytes = 0_u64;
        for mip in 0..texture.mip_level_count() {
            let mip_width = (size.width >> mip).max(1);
            let mip_height = (size.height >> mip).max(1);
            let blocks_x = u64::from(mip_width.div_ceil(block_width));
            let blocks_y = u64::from(mip_height.div_ceil(block_height));
            let mip_bytes = blocks_x
                .checked_mul(blocks_y)
                .and_then(|blocks| blocks.checked_mul(u64::from(block_size)))
                .ok_or_else(|| {
                    crate::error(
                        "LIMIT_EXCEEDED",
                        "gpu.logical-textures",
                        "texture byte size overflow",
                    )
                })?;
            bytes = bytes.checked_add(mip_bytes).ok_or_else(|| {
                crate::error(
                    "LIMIT_EXCEEDED",
                    "gpu.logical-textures",
                    "texture mip byte size overflow",
                )
            })?;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        texture.hash(&mut hasher);
        let texture_hash = hasher.finish();
        let mut budget = self.logical_textures.lock().map_err(|_| {
            crate::error(
                "GPU_RESOURCE_BUDGET",
                "gpu.logical-textures",
                "logical texture tracker is unavailable",
            )
        })?;
        let existing_id = budget.by_hash.get(&texture_hash).and_then(|entries| {
            entries.iter().find_map(|entry| {
                entry
                    .owners
                    .values()
                    .any(|owner| {
                        owner
                            .upgrade()
                            .is_some_and(|existing| *existing == **texture)
                    })
                    .then_some(entry.id)
            })
        });
        budget.next_id = budget.next_id.wrapping_add(1).max(1);
        let owner_id = budget.next_id;
        let entry_id = if let Some(existing_id) = existing_id {
            let entry = budget
                .by_hash
                .get_mut(&texture_hash)
                .and_then(|entries| entries.iter_mut().find(|entry| entry.id == existing_id))
                .ok_or_else(|| {
                    crate::error(
                        "GPU_RESOURCE_BUDGET",
                        "gpu.logical-textures",
                        "texture alias disappeared during registration",
                    )
                })?;
            entry.owners.insert(owner_id, Arc::downgrade(texture));
            existing_id
        } else {
            let next_current_bytes = budget.current_bytes.checked_add(bytes).ok_or_else(|| {
                crate::error(
                    "LIMIT_EXCEEDED",
                    "gpu.logical-textures",
                    "tracked texture total overflow",
                )
            })?;
            budget.next_id = budget.next_id.wrapping_add(1).max(1);
            let entry_id = budget.next_id;
            let mut owners = HashMap::new();
            owners.insert(owner_id, Arc::downgrade(texture));
            budget
                .by_hash
                .entry(texture_hash)
                .or_default()
                .push(LogicalTextureEntry {
                    id: entry_id,
                    bytes,
                    owners,
                });
            budget.current_bytes = next_current_bytes;
            budget.peak_bytes = budget.peak_bytes.max(budget.current_bytes);
            entry_id
        };
        drop(budget);
        Ok(LogicalTextureLease {
            context: Arc::downgrade(self),
            texture_hash,
            entry_id,
            owner_id,
        })
    }
}

fn ensure_healthy(failures: &Mutex<Vec<String>>) -> std::result::Result<(), String> {
    let failures = failures
        .lock()
        .map_err(|_| "GPU failure state is unavailable".to_owned())?;
    match failures.first() {
        Some(failure) => Err(format!("GPU device is unavailable: {failure}")),
        None => Ok(()),
    }
}

fn install_failure_handlers(
    device: &wgpu::Device,
    failures: &Arc<Mutex<Vec<String>>>,
    device_lost: &Arc<Mutex<Option<String>>>,
    repaint: Option<Arc<dyn Fn() + Send + Sync>>,
) {
    let uncaptured = failures.clone();
    device.on_uncaptured_error(Arc::new(move |error| {
        if let Ok(mut failures) = uncaptured.lock() {
            failures.push(format!("uncaptured: {error}"));
        }
    }));
    let lost = failures.clone();
    let signal = device_lost.clone();
    device.set_device_lost_callback(move |reason, message| {
        let description: String = format!("{reason:?}: {message}").chars().take(512).collect();
        if let Ok(mut first_loss) = signal.lock() {
            record_first_device_loss(&mut first_loss, &description);
        }
        if let Ok(mut failures) = lost.lock() {
            if failures.is_empty() {
                failures.push(format!("device lost: {description}"));
            }
        }
        if let Some(repaint) = &repaint {
            repaint();
        }
    });
}

fn record_first_device_loss(slot: &mut Option<String>, description: &str) {
    if slot.is_none() {
        *slot = Some(description.to_owned());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn queue_submission_is_excluded_while_surface_reconfiguration_holds_gate() {
        use std::sync::{mpsc, Arc, Mutex};
        use std::time::Duration;

        let gate = Arc::new(Mutex::new(()));
        let held = gate.lock().unwrap();
        let worker_gate = gate.clone();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            ready_tx.send(()).unwrap();
            super::with_submission_lock(&worker_gate, || tx.send(()).unwrap());
        });
        ready_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(20)).is_err());
        drop(held);
        rx.recv_timeout(Duration::from_secs(1)).unwrap();
        worker.join().unwrap();
    }

    use super::{
        ensure_healthy, record_first_device_loss, TransientBudget, MAX_GPU_TRANSIENT_BYTES,
    };

    #[test]
    fn device_loss_signal_is_context_local_and_first_reason_is_stable() {
        let mut signal = None;
        record_first_device_loss(&mut signal, "DeviceLost: removed");
        record_first_device_loss(&mut signal, "DeviceLost: later callback");
        assert_eq!(signal.as_deref(), Some("DeviceLost: removed"));
        let mut another_context = None;
        assert_eq!(another_context, None);
        record_first_device_loss(&mut another_context, "DeviceLost: other context");
        assert_eq!(
            another_context.as_deref(),
            Some("DeviceLost: other context")
        );
    }
    use std::sync::Mutex;

    #[test]
    fn captured_device_failures_are_reported_and_fail_closed() {
        let failures = Mutex::new(vec!["device lost: Destroyed: test".to_owned()]);
        let error = ensure_healthy(&failures).unwrap_err();
        assert!(error.contains("device lost: Destroyed: test"));
    }

    #[test]
    fn transient_reservations_share_one_bounded_pool_and_release_by_lifetime() {
        let mut budget = TransientBudget {
            limit: 10,
            used: 0,
            reservations: 0,
            peak_used: 0,
            labels:Default::default(),
        };
        assert!(budget.reserve(6));
        assert_eq!((budget.used, budget.reservations), (6, 1));
        assert!(budget.reserve(4));
        assert_eq!((budget.used, budget.reservations), (10, 2));
        let mut allocation_attempted = false;
        if budget.reserve(1) {
            allocation_attempted = true;
        }
        assert!(
            !allocation_attempted,
            "budget admission precedes allocation"
        );
        budget.release(4);
        assert!(budget.reserve(4));
        budget.release(4);
        budget.release(6);
        assert_eq!((budget.used, budget.reservations), (0, 0));
        assert_eq!(MAX_GPU_TRANSIENT_BYTES, 1024 * 1024 * 1024);
    }

    #[test]
    fn labeled_reservation_accounting_preserves_pending_and_live_admission(){
        let mut b=TransientBudget{limit:100,..Default::default()};
        assert!(b.reserve_labeled(30,"resident material-map texture"));assert!(b.reserve_labeled(60,"active scene scratch"));
        b.mark_pending(30,"resident material-map texture");assert_eq!(b.labels["resident material-map texture"].pending_completion_bytes,30);
        assert!(!b.reserve_labeled(11,"refused"));assert!(!b.labels.contains_key("refused"));assert_eq!(b.used,90);
        b.release_labeled(30,"resident material-map texture",true);assert_eq!(b.used,60);assert!(!b.labels.contains_key("resident material-map texture"));
        assert!(b.reserve_labeled(40,"new map"));b.release_labeled(40,"new map",false);b.release_labeled(60,"active scene scratch",false);assert_eq!(b.used,0);assert!(b.labels.is_empty());
    }
    #[test]
    fn deferred_release_keeps_quota_until_completion_callback() {
        use super::release_after_queue_work;
        use std::sync::{Arc, Mutex};

        let budget = Arc::new(Mutex::new(TransientBudget {
            limit: 10,
            used: 0,
            reservations: 0,
            peak_used: 0,
            labels:Default::default(),
        }));
        assert!(budget.lock().unwrap().reserve(6));
        let callback = Arc::new(Mutex::new(None::<Box<dyn FnOnce() + Send>>));
        let pending = callback.clone();
        release_after_queue_work(budget.clone(), 6, move |completion| {
            *pending.lock().unwrap() = Some(completion);
        });
        {
            let budget = budget.lock().unwrap();
            assert_eq!((budget.used, budget.reservations), (6, 1));
        }
        assert!(
            !budget.lock().unwrap().reserve(5),
            "pending GPU work stays charged"
        );
        callback.lock().unwrap().take().unwrap()();
        {
            let budget = budget.lock().unwrap();
            assert_eq!((budget.used, budget.reservations), (0, 0));
        }
    }

    #[test]
    fn missing_completion_callback_fails_closed_and_keeps_quota() {
        use super::release_after_queue_work;
        use std::sync::{Arc, Mutex};

        let budget = Arc::new(Mutex::new(TransientBudget {
            limit: 10,
            used: 0,
            reservations: 0,
            peak_used: 0,
            labels:Default::default(),
        }));
        assert!(budget.lock().unwrap().reserve(6));
        // Model a timed-out/device-lost queue that never invokes its callback.
        release_after_queue_work(budget.clone(), 6, |_completion| {});
        {
            let budget = budget.lock().unwrap();
            assert_eq!((budget.used, budget.reservations), (6, 1));
        }
        assert!(!budget.lock().unwrap().reserve(5));
    }

    #[test]
    #[ignore = "requires native GPU; verifies queue-completion callback accounting"]
    fn native_tracked_reservation_releases_after_completion_poll() {
        use super::shared;
        use std::time::Duration;

        let context = shared().expect("native GPU context");
        let (before, _, _) = context.transient_usage().unwrap();
        let mut reservation = context.reserve_transient(64, "completion-test").unwrap();
        let submission = context.queue.submit([]);
        reservation.track_submission(&submission);
        drop(reservation);
        let (pending, _, _) = context.transient_usage().unwrap();
        assert!(pending >= before + 64);
        let labeled=context.transient_usage_by_label().unwrap();
        assert_eq!(labeled["completion-test"].current_bytes,64);
        assert_eq!(labeled["completion-test"].pending_completion_bytes,64);
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(5)),
            })
            .expect("completion poll");
        let (after, _, _) = context.transient_usage().unwrap();
        assert_eq!(after, before);
        assert!(!context.transient_usage_by_label().unwrap().contains_key("completion-test"));
    }

    #[test]
    #[ignore = "requires native GPU; reports adapter and requested device storage limits"]
    fn native_report_adapter_and_device_storage_limits() {
        let context = super::shared().expect("native GPU context");
        let adapter = &context.adapter_limits;
        let device = context.device.limits();
        eprintln!(
            "GPU_LIMITS backend={:?} device_type={:?} name={:?} adapter_max_storage_buffer_binding_size={} device_max_storage_buffer_binding_size={} adapter_max_buffer_size={} device_max_buffer_size={} adapter_max_storage_buffers_per_shader_stage={} device_max_storage_buffers_per_shader_stage={} adapter_max_texture_dimension_2d={} device_max_texture_dimension_2d={} transient_budget_bytes={}",
            context.adapter_info.backend,
            context.adapter_info.device_type,
            context.adapter_info.name,
            adapter.max_storage_buffer_binding_size,
            device.max_storage_buffer_binding_size,
            adapter.max_buffer_size,
            device.max_buffer_size,
            adapter.max_storage_buffers_per_shader_stage,
            device.max_storage_buffers_per_shader_stage,
            adapter.max_texture_dimension_2d,
            device.max_texture_dimension_2d,
            super::MAX_GPU_TRANSIENT_BYTES,
        );
        assert!(device.max_storage_buffer_binding_size <= adapter.max_storage_buffer_binding_size);
        assert!(device.max_buffer_size <= adapter.max_buffer_size);
    }

    #[test]
    fn concurrent_transient_admission_never_overcommits_shared_pool() {
        use std::sync::{Arc, Barrier};
        use std::thread;

        let budget = Arc::new(Mutex::new(TransientBudget {
            limit: 10,
            used: 0,
            reservations: 0,
            peak_used: 0,
            labels:Default::default(),
        }));
        let gate = Arc::new(Barrier::new(12));
        let workers: Vec<_> = (0..12)
            .map(|_| {
                let budget = budget.clone();
                let gate = gate.clone();
                thread::spawn(move || {
                    let admitted = budget.lock().unwrap().reserve(8);
                    gate.wait();
                    if admitted {
                        budget.lock().unwrap().release(8);
                    }
                    admitted
                })
            })
            .collect();
        let admitted = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .filter(|admitted| *admitted)
            .count();
        assert_eq!(admitted, 1);
        let budget = budget.lock().unwrap();
        assert_eq!((budget.used, budget.reservations), (0, 0));
    }

    #[test]
    fn requested_storage_limits_are_bounded_by_target_and_adapter() {
        let capable = wgpu::Limits {
            max_storage_buffer_binding_size: 2 * 1024 * 1024 * 1024u64,
            max_buffer_size: 3 * 1024 * 1024 * 1024u64,
            ..Default::default()
        };
        let requested = super::bounded_requested_limits(&capable);
        assert_eq!(
            requested.max_storage_buffer_binding_size,
            super::TARGET_GPU_STORAGE_BUFFER_BYTES
        );
        assert_eq!(
            requested.max_buffer_size,
            super::TARGET_GPU_STORAGE_BUFFER_BYTES
        );

        let small = wgpu::Limits {
            max_storage_buffer_binding_size: 192 * 1024 * 1024,
            max_buffer_size: 256 * 1024 * 1024,
            ..Default::default()
        };
        let requested = super::bounded_requested_limits(&small);
        assert_eq!(
            requested.max_storage_buffer_binding_size,
            small.max_storage_buffer_binding_size
        );
        assert_eq!(requested.max_buffer_size, small.max_buffer_size);
    }

    #[test]
    fn timestamp_capabilities_are_requested_independently_when_supported() {
        let both = wgpu::Features::TIMESTAMP_QUERY
            | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS
            | wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES
            | wgpu::Features::FLOAT32_BLENDABLE;
        let requested = super::bounded_requested_features(both);
        assert!(requested.contains(wgpu::Features::FLOAT32_BLENDABLE));
        assert!(requested.contains(wgpu::Features::TIMESTAMP_QUERY));
        assert!(requested.contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS));
        assert!(requested.contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES));

        let partial = super::bounded_requested_features(wgpu::Features::TIMESTAMP_QUERY);
        assert!(partial.contains(wgpu::Features::TIMESTAMP_QUERY));
        assert!(!partial.contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS));
        assert!(!partial.contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES));
        let pass_only = super::bounded_requested_features(
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES,
        );
        assert!(pass_only.contains(wgpu::Features::TIMESTAMP_QUERY));
        assert!(pass_only.contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES));
        assert!(!pass_only.contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS));
        assert!(super::bounded_requested_features(wgpu::Features::empty()).is_empty());
    }
}
