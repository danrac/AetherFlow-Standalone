//! Local, bounded capture of the actual composition-preview worker.
//! Never infer pass durations from FPS or allocate GPU readback merely to draw this UI.
use super::*;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};

const FRAME_LIMIT: usize = 120;
const CAMERA_MOTION_LIMIT: usize = 1024;
const MEMORY_LIMIT: usize = 120;

#[derive(Clone, Copy)]
pub(super) struct Ticket(u64);
impl Ticket {
    pub(super) fn gpu_timestamps(self) -> bool {
        self.0 & 1 != 0
    }
}

#[derive(Clone, Debug, serde::Serialize)]
struct Sample {
    frame: i64,
    revision: u64,
    background: bool,
    divisor: u32,
    request_to_worker_complete_ms: f64,
    queued_before_render_ms: f64,
    current_at_completion: bool,
    worker: PreviewWorkerTelemetry,
    host_profile: aetherflow_headless::profile_capture::CaptureReport,
}

// Cache redisplays are valuable telemetry, but thousands of idle
// redisplays must not evict the actual composition renders.
#[derive(Clone,Debug,Default,serde::Serialize)]
struct CachedDisplayStats {
    count:u64,
    current:u64,
    request_ms_sum:f64,
    worker_ms_sum:f64,
    display_ms_sum:f64,
    worker_ms_max:f64,
    latest_frame:i64,
    latest_revision:u64,
}
#[derive(Default)]
struct History {
    epoch: u64,
    frames: VecDeque<Arc<Sample>>,
    evicted: usize,
    cached_display:BTreeMap<u32,CachedDisplayStats>,
}

#[derive(Default)]
pub(super) struct Capture {
    // Zero means off. Low bit identifies optional intrusive GPU timestamps.
    // Worker thread performs just one atomic load outside an active capture.
    active: AtomicU64,
    history: Mutex<History>,
}

impl Capture {
    fn set_running(&self, running: bool, timestamps: bool, clear: bool) {
        let Ok(mut h) = self.history.lock() else {
            return;
        };
        h.epoch = h.epoch.wrapping_add(1).max(1);
        if clear {
            h.frames.clear();
            h.evicted = 0;
            h.cached_display.clear();
        }
        self.active.store(
            if running {
                (h.epoch << 1) | u64::from(timestamps)
            } else {
                0
            },
            Ordering::Release,
        );
    }

    pub(super) fn ticket(&self) -> Option<Ticket> {
        let id = self.active.load(Ordering::Acquire);
        (id != 0).then_some(Ticket(id))
    }

    pub(super) fn record(
        &self,
        ticket: Ticket,
        frame: i64,
        revision: u64,
        background: bool,
        divisor: u32,
        total_ms: f64,
        queued_ms: f64,
        current: bool,
        telemetry: PreviewWorkerTelemetry,
        host_profile: aetherflow_headless::profile_capture::CaptureReport,
    ) {
        if self.active.load(Ordering::Acquire) != ticket.0 {
            return;
        }
        let Ok(mut h) = self.history.lock() else {
            return;
        };
        // A clear, Stop, or new Start rechecks the epoch under the same lock.
        if self.active.load(Ordering::Acquire) != ticket.0 {
            return;
        }
        // A source-frame reuse may still do meaningful work in a future
        // backend; aggregate only a verified pure display handoff.
        if telemetry.source_frame_reused && telemetry.render_wall_ms==0.
            && host_profile.stages.is_empty() && host_profile.counters.is_empty() {
            let stat=h.cached_display.entry(divisor).or_default();
            stat.count=stat.count.saturating_add(1);
            stat.current=stat.current.saturating_add(u64::from(current));
            stat.request_ms_sum+=total_ms;
            stat.worker_ms_sum+=telemetry.total_wall_ms;
            stat.display_ms_sum+=telemetry.display_wall_ms;
            stat.worker_ms_max=stat.worker_ms_max.max(telemetry.total_wall_ms);
            stat.latest_frame=frame;stat.latest_revision=revision;
            return;
        }
        if h.frames.len() >= FRAME_LIMIT {
            h.frames.pop_front();
            h.evicted += 1;
        }
        h.frames.push_back(Arc::new(Sample {
            frame,
            revision,
            background,
            divisor,
            request_to_worker_complete_ms: total_ms,
            queued_before_render_ms: queued_ms,
            current_at_completion: current,
            worker: telemetry,
            host_profile,
        }));
    }

    #[cfg(test)]
    pub(super) fn closed_authored_faces_for_test(&self)->u64{
        self.snapshot().0.iter().flat_map(|s|s.host_profile.counters.iter())
            .filter(|c|c.label=="3D closed relief authored faces").map(|c|c.sum).sum()
    }
    #[cfg(test)]
    pub(super) fn closed_motion_faces_for_revision_test(&self,revision:u64)->u64{
        // The bounded history may evict previous gestures during a fast
        // continuous stream. Qualify actual work from this gesture revision,
        // not a cumulative sum that can stop increasing at capacity.
        self.snapshot().0.iter().filter(|s|s.revision==revision).flat_map(|s|s.host_profile.counters.iter())
            .filter(|c|c.label=="3D closed relief motion faces").map(|c|c.sum).sum()
    }
    #[cfg(test)]
    pub(super) fn closed_motion_faces_for_test(&self)->u64{
        self.snapshot().0.iter().flat_map(|s|s.host_profile.counters.iter())
            .filter(|c|c.label=="3D closed relief motion faces").map(|c|c.sum).sum()
    }
    #[cfg(test)]
    pub(super) fn lod_faces_for_test(&self)->u64{
        self.snapshot().0.iter().flat_map(|s|s.host_profile.counters.iter())
            .filter(|c|c.label=="3D Layout LOD reduced faces").map(|c|c.sum).sum()
    }
    #[cfg(test)]
    pub(super) fn lod_mixed_distance_for_test(&self)->bool{
        self.snapshot().0.iter().any(|s|{
            let count=|label:&str|s.host_profile.counters.iter().find(|c|c.label==label).map_or(0,|c|c.sum);
            let reduced_sources=count("3D Layout LOD source faces");
            let original_sources=count("3D mesh source faces / visible");
            reduced_sources>0&&original_sources>reduced_sources
        })
    }
    fn snapshot(&self) -> (Vec<Arc<Sample>>, usize, BTreeMap<u32,CachedDisplayStats>) {
        self.history
            .lock()
            .map(|h| (h.frames.iter().cloned().collect(), h.evicted,h.cached_display.clone()))
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, Default, serde::Serialize)]
struct OsMemory {
    process_rss_bytes: Option<u64>,
    process_physical_footprint_bytes: Option<u64>,
    process_cpu_time_ns: Option<u64>,
    physical_memory_bytes: Option<u64>,
    system_free_plus_inactive_estimate_bytes: Option<u64>,
}

#[cfg(target_os = "macos")]
fn os_memory() -> OsMemory {
    // XNU proc_pid_rusage provides current resident/physical footprint and
    // cumulative CPU durations; self PID only. No other process is inspected.
    let mut out = OsMemory::default();
    unsafe {
        let mut usage: libc::rusage_info_v0 = std::mem::zeroed();
        if libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V0,
            (&mut usage as *mut libc::rusage_info_v0).cast::<libc::rusage_info_t>(),
        ) == 0
        {
            out.process_rss_bytes = Some(usage.ri_resident_size);
            out.process_physical_footprint_bytes = Some(usage.ri_phys_footprint);
            out.process_cpu_time_ns = Some(usage.ri_user_time.saturating_add(usage.ri_system_time));
        }
        let mut total: u64 = 0;
        let mut size = std::mem::size_of::<u64>();
        if libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&mut total as *mut u64).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        ) == 0
            && size == std::mem::size_of::<u64>()
        {
            out.physical_memory_bytes = Some(total);
        }

        // VM free + inactive is a coarse reclaimability indication, not an
        // allocation entitlement or Activity Monitor's memory-pressure metric.
        #[allow(deprecated)]
        let task = libc::mach_task_self();
        unsafe extern "C" {
            fn mach_port_deallocate(
                task: libc::mach_port_t,
                name: libc::mach_port_t,
            ) -> libc::kern_return_t;
        }
        let host = libc::mach_host_self();
        let mut vm: libc::vm_statistics64 = std::mem::zeroed();
        let mut count = libc::HOST_VM_INFO64_COUNT;
        let page = libc::sysconf(libc::_SC_PAGESIZE);
        if host != 0 {
            let result = libc::host_statistics64(
                host,
                libc::HOST_VM_INFO64,
                (&mut vm as *mut libc::vm_statistics64).cast(),
                &mut count,
            );
            // mach_host_self adds a send-right reference each time.
            let _ = mach_port_deallocate(task, host);
            if result == 0 && count >= 3 && page > 0 {
                out.system_free_plus_inactive_estimate_bytes = Some(
                    (u64::from(vm.free_count) + u64::from(vm.inactive_count))
                        .saturating_mul(page as u64),
                );
            }
        }
    }
    out
}

#[cfg(not(target_os = "macos"))]
fn os_memory() -> OsMemory {
    OsMemory::default()
}

#[derive(Clone, Default, serde::Serialize)]
struct MemorySample {
    elapsed_ms: u64,
    os: OsMemory,
    preview_cache_logical_bytes: usize,
    preview_cache_budget_bytes: usize,
    preview_cached_frames: usize,
    preview_adaptive_cached_frames: usize,
    preview_adaptive_cache_logical_bytes: usize,
    preview_adaptive_reused_presentations: u64,
    generation_job_running: bool,
    creative_design_planning: bool,
    creative_artist_active: bool,
}

/// Main-thread Composition text events; no text contents or paths in receipt.
#[derive(Clone,Debug,serde::Serialize)]
pub(super) struct TextUiSample {
    pub session:u64,
    pub revision_before:u64,
    pub revision_after:u64,
    pub native_keys:usize,
    pub changed:bool,
    pub caret_ms:f64,
    pub input_layout_ms:f64,
    pub build:authoring::TextBuildTiming,
    pub publish_ms:f64,
    pub commit_ms:f64,
    pub ui_wall_ms:f64,
    pub presentation_wall_ms:Option<f64>,
}
/// Actual GPU texture commits during an active camera gesture, separate
/// from worker completions (which do not imply a displayed image).
#[derive(Clone,Debug,serde::Serialize)]
pub(super) struct CameraMotionPresentation {
    pub(super) session:u64,pub(super) revision:u64,pub(super) frame:i64,
    pub(super) scope_epoch:u64,pub(super) request_generation:u64,pub(super) divisor:u32,
    pub(super) exact_latest_pose:bool,pub(super) capture_elapsed_ms:f64,pub(super) request_to_texture_commit_ms:f64,
}
#[derive(Default)]
pub(super) struct State {
    pub(super) open: bool,
    pub(super) capture: Arc<Capture>,
    timestamps: bool,
    started: Option<Instant>,
    last_memory: Option<Instant>,
    memory: VecDeque<MemorySample>,
    text_ui:VecDeque<(TextUiSample,Instant)>,
    camera_motion:VecDeque<CameraMotionPresentation>,
    camera_motion_evicted:usize,
    message: String,
}

impl State {
    pub(super) fn record_text_ui(&mut self,sample:TextUiSample,start:Instant){
        if self.capture.ticket().is_none(){return;}
        if self.text_ui.len()>=FRAME_LIMIT {self.text_ui.pop_front();}
        self.text_ui.push_back((sample,start));
    }
    #[cfg(test)]
    pub(super) fn text_ui_snapshot(&self)->Vec<TextUiSample>{
        self.text_ui.iter().map(|(sample,_)|sample.clone()).collect()
    }
    pub(super) fn record_text_presentation(&mut self,session:u64,revision:u64){
        if self.capture.ticket().is_none(){return;}
        for (sample,start) in self.text_ui.iter_mut().rev(){
            if sample.session==session && sample.revision_after==revision && sample.changed
                && sample.revision_after!=sample.revision_before && sample.presentation_wall_ms.is_none(){
                sample.presentation_wall_ms=Some(start.elapsed().as_secs_f64()*1000.);
            }
        }
    }
    pub(super) fn record_camera_motion_presentation(&mut self,session:u64,revision:u64,frame:i64,
        scope_epoch:u64,request_generation:u64,divisor:u32,exact_latest_pose:bool,requested:Instant) {
        if self.capture.ticket().is_none(){return;}
        if self.camera_motion.len()>=CAMERA_MOTION_LIMIT{
            self.camera_motion.pop_front();self.camera_motion_evicted+=1;
        }
        self.camera_motion.push_back(CameraMotionPresentation{
            session,revision,frame,scope_epoch,request_generation,divisor,exact_latest_pose,
            capture_elapsed_ms:self.started.map_or(0.,|t|t.elapsed().as_secs_f64()*1000.),
            request_to_texture_commit_ms:requested.elapsed().as_secs_f64()*1000.,
        });
    }
    #[cfg(test)]
    pub(super) fn camera_motion_snapshot(&self)->Vec<CameraMotionPresentation>{
        self.camera_motion.iter().cloned().collect()
    }
    pub(super) fn stop(&mut self) {
        if self.capture.ticket().is_some() {
            self.capture.set_running(false, self.timestamps, false);
        }
    }

    pub(super) fn start(&mut self) {
        if self.started.is_none() {
            self.started = Some(Instant::now());
        }
        self.last_memory = None;
        self.capture.set_running(true, self.timestamps, false);
    }

    fn clear(&mut self) {
        let running = self.capture.ticket().is_some();
        self.capture.set_running(running, self.timestamps, true);
        self.memory.clear();
        self.text_ui.clear();
        self.camera_motion.clear();self.camera_motion_evicted=0;
        self.last_memory = None;
        self.started = running.then(Instant::now);
    }

    fn push_memory(&mut self, mut sample: MemorySample) {
        if self.memory.len() >= MEMORY_LIMIT {
            self.memory.pop_front();
        }
        sample.elapsed_ms = self
            .started
            .map(|s| s.elapsed().as_millis() as u64)
            .unwrap_or(0);
        self.memory.push_back(sample);
        self.last_memory = Some(Instant::now());
    }

    fn receipt(
        &self,
        samples: &[Arc<Sample>],
        evicted: usize,
        cached_display:&BTreeMap<u32,CachedDisplayStats>,
    ) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec_pretty(&serde_json::json!({
            "format": "aetherflow.local-preview-profiler",
            "schemaVersion": 2,
            "scope": "completed composition-preview worker requests and sampled app state; not whole-system tracing",
            "hostTiming": "worker wall times may include work submission, wait, transfer or decode (not pure CPU or GPU); grouped effect reports overlap render wall",
            "gpuTiming": "optional device queue/pass timestamps; queue interval is not summed kernel time",
            "memory": "process footprint excludes helpers; logical GPU texture, transient reservations and cache are not disjoint physical allocations; free+inactive is estimate",
            "samplesEvicted": evicted,
            "cachedDisplaySummary": cached_display,
            "frameHistory": "actual render/other work samples retained separately; pure source-reuse display-only requests aggregated by quality divisor",
            "frames": samples.iter().map(|s| s.as_ref()).collect::<Vec<_>>(),
            "memorySamples": self.memory,
            "compositionTextUi": self.text_ui.iter().map(|(sample,_)|sample).collect::<Vec<_>>(),
            "cameraMotionPresentations": self.camera_motion,
            "cameraMotionPresentationsEvicted": self.camera_motion_evicted,
            "cameraMotionTiming": "Actual main-thread GPU texture commits from a captured camera drag; request-to-commit includes queue/render/display preparation, not physical input-to-screen. Intermediate camera poses retain their own identity and are excluded from authored RAM cache.",
            "textUiTiming": "Main-thread event-to-layout, outline, managed write and commit timings; presentation is measured only for the exact completed revision, excluding superseded edits. No text contents recorded. Worker timings correlate by revision.",
        }))
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.stop();
    }
}

fn bytes(value: u64) -> String {
    const MIB: f64 = 1048576.;
    if value >= 1024 * 1024 * 1024 {
        format!("{:.2} GiB", value as f64 / (MIB * 1024.))
    } else if value >= 1024 * 1024 {
        format!("{:.1} MiB", value as f64 / MIB)
    } else {
        format!("{:.1} KiB", value as f64 / 1024.)
    }
}
fn optional_bytes(value: Option<u64>) -> String {
    value.map(bytes).unwrap_or_else(|| "Unavailable".into())
}
fn row(ui: &mut egui::Ui, name: &str, value: impl Into<String>) {
    ui.label(name);
    ui.label(value.into());
    ui.end_row();
}

impl Studio {
    /// Disable capture promptly on hide/close, even when the panel isn't drawn.
    pub(super) fn profiler_tick(&mut self, ctx: &egui::Context) {
        if self.profiler.open && self.ux.prefs.hidden_panels.contains("Profiler") {
            self.profiler.open = false;
        }
        if !self.profiler.open {
            self.profiler.stop();
        }
        let running = self.profiler.capture.ticket().is_some();
        if running
            && self
                .profiler
                .last_memory
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            let memory = MemorySample {
                os: os_memory(),
                preview_cache_logical_bytes: self.preview_cache.bytes,
                preview_cache_budget_bytes: self.preview_cache.budget,
                preview_cached_frames: self.preview_cache.frame_count(),
                preview_adaptive_cached_frames: self.preview_cache.adaptive_frame_count(),
                preview_adaptive_cache_logical_bytes: self.preview_cache.adaptive_bytes(),
                preview_adaptive_reused_presentations: self.preview_cache.adaptive_reused_presentations(),
                generation_job_running: self.authoring.nodes.workflows.generation.is_running(),
                creative_design_planning: self.creative_assistant.planning,
                creative_artist_active: self.creative_assistant.artist_active,
                ..Default::default()
            };
            self.profiler.push_memory(memory);
        }
        if running {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
    pub(super) fn profiler_panel(&mut self, ui: &mut egui::Ui) {
        let running = self.profiler.capture.ticket().is_some();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!running, egui::Button::new("Start"))
                .clicked()
            {
                self.profiler.start();
            }
            if ui.add_enabled(running, egui::Button::new("Stop")).clicked() {
                self.profiler.stop();
            }
            if ui.button("Clear").clicked() {
                self.profiler.clear();
            }
            let (frames, evicted, cached_display) = self.profiler.capture.snapshot();
            if ui
                .add_enabled(
                    !frames.is_empty() || !cached_display.is_empty() || !self.profiler.memory.is_empty()
                        || !self.profiler.camera_motion.is_empty(),
                    egui::Button::new("Export JSON…"),
                )
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("aetherflow-profiler.json")
                    .add_filter("JSON", &["json"])
                    .save_file()
                {
                    self.profiler.message = self
                        .profiler
                        .receipt(&frames, evicted,&cached_display)
                        .map_err(|e| e.to_string())
                        .and_then(|data| std::fs::write(&path, data).map_err(|e| e.to_string()))
                        .map_or_else(
                            |e| format!("Export failed: {e}"),
                            |_| format!("Saved {}", path.display()),
                        );
                }
            }
        });
        ui.add_enabled(!running, egui::Checkbox::new(&mut self.profiler.timestamps, "GPU pass timestamps"))
            .on_hover_text("Optional GPU query/resolve/readback introduces synchronization overhead. Off by default.");
        ui.small(if self.profiler.capture.ticket().is_some() {
            "Recording completed preview work. Interact, scrub or play; cached frames may do no render work."
        } else { "Stopped. Start a local capture to measure actual preview work." });
        if !self.profiler.message.is_empty() {
            ui.small(&self.profiler.message);
        }
        if let Some(last)=self.profiler.camera_motion.back(){
            ui.small(format!("Camera motion: {} actual texture commits · latest request → commit {:.1} ms · {}",
                self.profiler.camera_motion.len(),last.request_to_texture_commit_ms,
                if last.exact_latest_pose{"latest pose"}else{"intermediate pose"}));
        }
        ui.separator();

        let (samples, evicted, cached_display) = self.profiler.capture.snapshot();
        ui.heading(format!(
            "Render history · {} / {FRAME_LIMIT}",
            samples.len()
        ));
        if evicted > 0 {
            ui.small(format!("{evicted} oldest actual work samples evicted"));
        }
        for (divisor,stat) in &cached_display {
            ui.small(format!("Cached display 1/{divisor}: {} requests · mean worker {:.2} ms · max {:.2} ms",
                stat.count,stat.worker_ms_sum/stat.count.max(1) as f64,stat.worker_ms_max));
        }
        if !samples.is_empty() {
            let max = samples
                .iter()
                .map(|s| s.worker.total_wall_ms)
                .fold(1.0_f64, f64::max);
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width().max(20.), 64.),
                egui::Sense::hover(),
            );
            let p = ui.painter();
            let step = rect.width() / samples.len() as f32;
            for (i, s) in samples.iter().enumerate() {
                let x = rect.left_top().x + step * i as f32;
                let y = rect.bottom() - rect.height() * (s.worker.total_wall_ms / max) as f32;
                p.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(x, y),
                        egui::pos2(
                            x + step.max(1.) - if step >= 2. { 1. } else { 0. },
                            rect.bottom(),
                        ),
                    ),
                    0.,
                    if s.current_at_completion {
                        egui::Color32::from_rgb(96, 170, 226)
                    } else {
                        egui::Color32::GRAY
                    },
                );
            }
            let mean =
                samples.iter().map(|s| s.worker.total_wall_ms).sum::<f64>() / samples.len() as f64;
            ui.small(format!(
                "Worker elapsed, mean {mean:.1} ms · max {max:.1} ms · gray: superseded"
            ));
        } else {
            ui.small("Waiting for a completed GPU preview. No synthetic frame samples.");
        }

        if let Some(s) = samples.last() {
            let t = &s.worker;
            ui.collapsing("Latest frame / timings", |ui| {
                ui.small(format!("Frame {} · revision {} · {} · 1/{} · {}×{} → {}×{}", s.frame,s.revision,
                    if s.background {"Background"}else{"Foreground"},s.divisor,t.target_extent[0],t.target_extent[1],t.display_extent[0],t.display_extent[1]));
                ui.small("Measured worker wall time includes CPU planning, submission and any waits; overlapping rows are not additive.");
                egui::Grid::new("profiler-frame-timings").num_columns(2).striped(true).show(ui, |ui| {
                    row(ui, "Queued before render", format!("{:.2} ms",s.queued_before_render_ms));
                    row(ui, "Request → worker complete", format!("{:.2} ms",s.request_to_worker_complete_ms));
                    row(ui, "Render wall", format!("{:.2} ms",t.render_wall_ms));
                    row(ui, "Display preparation wall", format!("{:.2} ms",t.display_wall_ms));
                    row(ui, "Effect batches wall sum", format!("{:.2} ms",t.effect_stage_wall_ms));
                    row(ui, "Worker total wall", format!("{:.2} ms",t.total_wall_ms));
                    row(ui, "GPU queue interval", t.gpu_queue_interval_ms.map(|x| format!("{x:.2} ms")).unwrap_or_else(|| t.gpu_timestamp_status.clone()));
                    row(ui, "Per-pass timestamps",t.gpu_pass_timestamp_status.clone());
                    row(ui, "Resident source frame reused", if t.source_frame_reused {"Yes"} else {"No"});
                });
            });
            ui.collapsing("Host preparation / geometry · latest frame", |ui| {
                ui.small("Inclusive actual host elapsed, including waits; nested rows overlap. Only instrumented callsites are listed.");
                let mut stages: Vec<_> = s.host_profile.stages.iter().collect();
                stages.sort_by(|a,b| b.elapsed_ms.total_cmp(&a.elapsed_ms));
                if stages.is_empty() { ui.small("No instrumented geometry stages in this preview."); }
                for stage in stages { ui.label(format!("{:.3} ms · {} ({} calls)",stage.elapsed_ms,stage.label,stage.calls)); }
            });
            ui.collapsing("Geometry & transfer counters · latest frame", |ui| {
                ui.small("Observed counts and byte quantities. Sum is cumulative work across callsites; max is largest observation, not live allocation.");
                if s.host_profile.counters.is_empty() { ui.small("No instrumented geometry counters in this preview."); }
                for counter in &s.host_profile.counters {
                    ui.label(format!("{} · sum {} · max {} · {} observations",counter.label,counter.sum,counter.max,counter.observations));
                }
            });
            ui.collapsing("GPU passes · latest frame", |ui| {
                ui.small("Device timestamps only. Queue interval is not GPU busy time; labels may repeat.");
                if t.gpu_pass_timings.is_empty() { ui.label(&t.gpu_pass_timestamp_status); }
                let mut totals: BTreeMap<&str,(usize,f64)> = BTreeMap::new();
                for p in &t.gpu_pass_timings {
                    let e = totals.entry(&p.label).or_default();
                    e.0 += 1; e.1 += p.elapsed_ms;
                }
                let mut rows: Vec<_> = totals.into_iter().collect();
                rows.sort_by(|a,b| b.1.1.total_cmp(&a.1.1));
                for (label,(n,ms)) in rows { ui.label(format!("{ms:.3} ms · {label} ({n} passes)")); }
                if t.gpu_pass_timestamps_dropped > 0 { ui.small(format!("{} samples omitted by bounded query collector",t.gpu_pass_timestamps_dropped)); }
            });
            ui.collapsing("Effect / particle work · latest frame", |ui| {
                ui.small("Host elapsed per real grouped dispatch, not per-layer attribution or isolated kernel time. Completion-wait status is explicit.");
                let mut effects: Vec<_> = t.effect_dispatches.iter().collect();
                effects.sort_by(|a,b| b.elapsed_ms.total_cmp(&a.elapsed_ms));
                for e in effects {
                    ui.label(format!("{:.2} ms · {} · {}×{} · {}+{} passes",e.elapsed_ms,e.effects.join(" / "),e.extent[0],e.extent[1],e.effect_passes,e.precision_passes));
                    ui.small(format!("Upload {} · readback {} · waited: {}",bytes(e.upload_bytes),bytes(e.readback_bytes),e.completion_waited));
                }
                for p in &t.particle_dispatches {
                    ui.label(format!("{:.2} ms · {} · {} particles",p.elapsed_ms,p.effect_id,p.particle_count));
                    ui.small(format!("{}+{} passes · upload {} · readback {}",p.effect_passes,p.precision_passes,bytes(p.upload_bytes),bytes(p.readback_bytes)));
                }
                if t.effect_dispatches.is_empty() && t.particle_dispatches.is_empty() { ui.small("No effect/particle dispatches reported for this frame."); }
            });
            ui.collapsing("GPU resource accounting · latest frame", |ui| {
                ui.small(&t.resource_accounting_scope);
                ui.small("Logical/estimated reservations, NOT device allocation or total VRAM. Overlapping ownership, do not sum.");
                egui::Grid::new("profiler-gpu-bytes").num_columns(2).striped(true).show(ui, |ui| {
                    row(ui,"Logical source frame",bytes(t.logical_frame_bytes));
                    row(ui,"Logical display frame",bytes(t.display_bytes));
                    if t.resource_accounting_scope == "unavailable" {
                        row(ui,"Tracked resources","Unavailable");
                    } else {
                        row(ui,"Tracked textures",format!("{} / {}",t.tracked_texture_count,bytes(t.tracked_texture_current_bytes)));
                        row(ui,"Tracked texture peak",bytes(t.tracked_texture_peak_bytes));
                        row(ui,"Transient reservations",format!("{} / {}",t.transient_reservation_count,bytes(t.transient_reservation_current_bytes)));
                        row(ui,"Transient reservation peak",bytes(t.transient_reservation_peak_bytes));
                    }
                });
            });
            ui.collapsing("Sources & cache work · latest frame", |ui| {
                let d = &t.source;
                egui::Grid::new("profiler-sources")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        row(
                            ui,
                            "Image decode hits / misses",
                            format!(
                                "{} / {}",
                                d.image_decode_cache_hits, d.image_decode_cache_misses
                            ),
                        );
                        row(
                            ui,
                            "Image decoded / time",
                            format!(
                                "{} / {:.2} ms",
                                bytes(d.decoded_image_bytes),
                                d.image_decode_time_us as f64 / 1000.
                            ),
                        );
                        row(
                            ui,
                            "Video calls / hits / misses",
                            format!(
                                "{} / {} / {}",
                                d.video_decode_calls,
                                d.video_decode_cache_hits,
                                d.video_decode_cache_misses
                            ),
                        );
                        row(
                            ui,
                            "Video decoded / time",
                            format!(
                                "{} / {:.2} ms",
                                bytes(d.decoded_video_bytes),
                                d.video_frame_decode_time_us as f64 / 1000.
                            ),
                        );
                        row(
                            ui,
                            "Vector frame hits / misses",
                            format!(
                                "{} / {}",
                                d.imported_vector_frame_cache_hits,
                                d.imported_vector_frame_cache_misses
                            ),
                        );
                        row(ui, "Helper transfer", bytes(d.helper_transfer_bytes));
                        row(
                            ui,
                            "Mask geometry cache",
                            bytes(t.mask_rasterization.prepared_geometry_cache_bytes),
                        );
                        row(
                            ui,
                            "Mask coverage cache",
                            bytes(t.mask_rasterization.coverage_cache_bytes),
                        );
                        row(
                            ui,
                            "Filtered mask cache",
                            bytes(t.mask_rasterization.filtered_mask_cache_bytes),
                        );
                    });
                ui.small(&d.gpu_upload_cache_and_queue_bytes);
            });
        }
        ui.collapsing("Process, memory & jobs", |ui| {
            if let Some(m) = self.profiler.memory.back() {
                egui::Grid::new("profiler-process-memory").num_columns(2).striped(true).show(ui, |ui| {
                    row(ui,"App resident memory",optional_bytes(m.os.process_rss_bytes));
                    row(ui,"App physical footprint",optional_bytes(m.os.process_physical_footprint_bytes));
                    if let Some(previous) = self.profiler.memory.iter().rev().nth(1) {
                        let cpu = m.os.process_cpu_time_ns.zip(previous.os.process_cpu_time_ns)
                            .zip(m.elapsed_ms.checked_sub(previous.elapsed_ms))
                            .and_then(|((a,b),ms)| (ms > 0).then(|| a.saturating_sub(b) as f64 / (ms as f64 * 1_000_000.) * 100.));
                        row(ui, "App CPU (one core = 100%)",
                            cpu.map(|v| format!("{v:.1}%")).unwrap_or_else(|| "Unavailable".into()));
                    }
                    row(ui,"System physical RAM",optional_bytes(m.os.physical_memory_bytes));
                    row(ui,"System free + inactive (estimate)",optional_bytes(m.os.system_free_plus_inactive_estimate_bytes));
                    row(ui,"Preview cache (logical)",format!("{} / {}",bytes(m.preview_cache_logical_bytes as u64),bytes(m.preview_cache_budget_bytes as u64)));
                    row(ui,"Authored cached frames",m.preview_cached_frames.to_string());
                    row(ui,"Adaptive cached frames",format!("{} ({})",m.preview_adaptive_cached_frames,bytes(m.preview_adaptive_cache_logical_bytes as u64)));
                    row(ui,"Adaptive reused presentations (app lifetime)",m.preview_adaptive_reused_presentations.to_string());
                    row(ui,"Image generation job",if m.generation_job_running {"Running"} else {"Idle"});
                    row(ui,"Creative design planning",if m.creative_design_planning {"Running"} else {"Idle"});
                    row(ui,"Creative artist work",if m.creative_artist_active {"Active"} else {"Idle"});
                });
                ui.small("Latest captured 1 Hz app sample. App memory excludes helper/model processes; job states do not attribute helper memory or CPU time. Unified GPU/shared allocations overlap the above counters.");
            } else { ui.label("Start to collect process and cache samples."); }
        });
        ui.separator();
        ui.small("Scope: composition preview only. Final exports, complete per-layer timing and driver-wide VRAM/CPU/GPU utilization are not yet instrumented here. Local only; export is explicit.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_epoch_stop_and_clear_invalidates_inflight_requests() {
        let c = Capture::default();
        assert!(c.ticket().is_none());
        c.set_running(true, false, false);
        let old = c.ticket().unwrap();
        assert!(!old.gpu_timestamps());
        c.set_running(true, true, true);
        let new = c.ticket().unwrap();
        assert!(new.gpu_timestamps());
        assert_ne!(old.0, new.0);
        c.set_running(false, true, false);
        assert!(c.ticket().is_none());
    }

    #[test]
    fn window_menu_opens_and_closes_profiler_and_stops_capture() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        assert!(!s.profiler.open);
        s.dispatch("panel_profiler", &ctx);
        assert!(s
            .panel_visibility()
            .iter()
            .any(|(k, _, v)| k == "profiler" && *v));
        s.profiler.start();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(360., 720.),
                )),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    s.profiler_tick(ui.ctx());
                    s.profiler_panel(ui);
                });
            },
        );
        out.textures_delta.clear();
        assert_eq!(s.profiler.memory.len(), 1);
        s.dispatch("panel_profiler", &ctx);
        assert!(s.profiler.capture.ticket().is_none());
        assert!(!s.profiler.open);
    }

    #[test]
    #[ignore = "native GPU required; exercises actual preview worker and capture UI"]
    fn native_preview_worker_reports_real_capture_and_local_receipt() {
        let capture = Arc::new(Capture::default());
        let ctx = egui::Context::default();
        let (tx, rx, epochs) = super::super::worker_with_profiler(ctx.clone(), capture.clone());
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.render_epochs = epochs.clone();
        studio.profiler.capture = capture.clone();
        studio.dispatch("panel_profiler", &ctx);
        studio.profiler.start();
        let mut document = studio.session.snapshot().document;
        document.composition_mut().width = 128;
        document.composition_mut().height = 72;
        document.validate().unwrap();
        let r = super::super::RenderRequest {
            guide_overlay:false,
            divisor: 1,
            preview_context:None,
            display_extent: [128, 72],
            resident_frame: None,
            accepted:None,
            view: None,
            priority: RenderPriority::Foreground,
            ticket: epochs.ticket(),
            generation: 0,
            doc: Arc::new(document),
            deferred_camera:None,
            revision: 2,
            frame: 0,
            session: 1,
            started: Instant::now(),
        };
        assert!(studio.tx.try_send(r));
        let start = Instant::now();
        loop {
            if let Ok(result) = studio.rx.try_recv() {
                assert!(matches!(
                    result.result,
                    super::super::RenderOutcome::ReadyGpu(..)
                ));
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "native preview worker timed out"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let (samples, evicted, cached_display) = capture.snapshot();
        assert_eq!(samples.len(), 1);
        assert_eq!(evicted, 0);
        let sample = &samples[0];
        assert_eq!(sample.worker.target_extent, [128, 72]);
        assert!(sample.worker.total_wall_ms > 0.);
        assert_eq!(sample.revision, 2);
        assert!(sample.request_to_worker_complete_ms >= sample.queued_before_render_ms);
        let value: serde_json::Value =
            serde_json::from_slice(&studio.profiler.receipt(&samples, evicted,&cached_display).unwrap()).unwrap();
        assert_eq!(value["schemaVersion"], 2);
        assert_eq!(value["frames"].as_array().unwrap().len(), 1);
        // A long idle redisplay run must retain the expensive actual
        // sample. The counters remain useful and separately exportable.
        let mut display=sample.worker.clone();
        display.source_frame_reused=true;display.render_wall_ms=0.;
        display.total_wall_ms=1.;display.display_wall_ms=0.9;
        let ticket=capture.ticket().unwrap();
        for _ in 0..641 {
            capture.record(ticket,0,2,false,1,1.2,0.01,true,display.clone(),Default::default());
        }
        let (retained,evicted,summary)=capture.snapshot();
        assert_eq!(retained.len(),1);assert_eq!(evicted,0);
        assert_eq!(summary[&1].count,641);
        let value:serde_json::Value=serde_json::from_slice(&studio.profiler.receipt(&retained,evicted,&summary).unwrap()).unwrap();
        assert_eq!(value["cachedDisplaySummary"]["1"]["count"],641);
        assert_eq!(value["frames"].as_array().unwrap().len(),1);
        studio.profiler.clear();
        let (cleared,_,summary)=capture.snapshot();
        assert!(cleared.is_empty()&&summary.is_empty());
        studio.dispatch("panel_profiler", &ctx);
        assert!(capture.ticket().is_none());
    }

    #[test]
    #[ignore="native GPU; actual Studio camera gesture and transport requests through real worker"]
    fn actual_auto_pilot_gesture_transport_and_native_profiler_receipt(){
        use super::super::{RenderRequest,RenderResult,RenderOutcome};
        let path=std::env::var_os("AF_ADAPTIVE_DENSE_FIXTURE").map(std::path::PathBuf::from)
            .unwrap_or_else(||std::path::PathBuf::from("examples/native-primitives.afp"));
        let mut doc=storage::open(&path).unwrap();
        // Keep the test fixture genuinely 3D and material-lit.
        let mesh_ids:Vec<_>=doc.composition().layers.iter().filter(|l|l.scene_3d&&l.camera.is_none()&&l.light.is_none())
            .map(|l|l.id.clone()).collect();
        for id in mesh_ids {
            if aetherflow_headless::lighting::surface(&doc,&id).is_none(){
                let light=aetherflow_headless::lighting::light(&doc);
                aetherflow_headless::lighting::set(&mut doc,&id,aetherflow_headless::lighting::Surface::default(),light).unwrap();
            }
        }
        let width=doc.composition().width;let height=doc.composition().height;
        let camera=doc.composition().layers.iter().find(|l|l.camera.is_some()&&l.visible).map(|l|l.id.clone());
        let (tx,requests)=mpsc::sync_channel(8);let (presented,rx)=mpsc::sync_channel(8);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());let ctx=egui::Context::default();
        studio.session=Session::new(doc).unwrap();
        studio.ux.prefs.preview_divisor=1;
        studio.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Auto;
        studio.ux.viewer_focus="Node Editor".into();studio.authoring.views.enabled=true;
        if let Some(id)=camera{studio.start_camera_pilot(&id);}else{studio.new_camera();}
        assert_eq!(studio.ux.viewer_focus,"Timeline","actual pilot action must take Auto Smart Viewer composition focus");
        assert!(studio.editor_view().is_some());
        let before=studio.session.snapshot();
        let capture=Arc::new(Capture::default());
        let (native_tx,native_rx,epochs)=super::super::worker_with_profiler(ctx.clone(),capture.clone());
        studio.profiler.capture=capture.clone();studio.profiler.timestamps=true;studio.profiler.start();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut output=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(600.,400.))),events,..Default::default()},|ui|{
                let rect=ui.available_rect_before_wrap();s.editor_camera_input(ui,rect);
            });output.textures_delta.clear();
        };
        let point=egui::pos2(150.,150.);
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::ALT};
        draw(&mut studio,vec![]);draw(&mut studio,vec![egui::Event::PointerMoved(point)]);
        draw(&mut studio,vec![button(point,true)]);
        draw(&mut studio,vec![egui::Event::PointerMoved(point+egui::vec2(35.,17.))]);
        assert_eq!(studio.session.revision(),before.revision,"pilot navigation is uncommitted during actual drag");
        studio.request_render(&ctx);
        let native_render=|mut r:RenderRequest|{
            let fake=RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,revision:r.revision,
                frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
                result:super::super::RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![egui::Color32::WHITE]),"verified native presentation receipt".into())};
            let q=r.divisor;r.ticket=epochs.ticket();
            assert!(native_tx.try_send(r));
            let start=Instant::now();
            loop{
                if let Ok(done)=native_rx.try_recv(){
                    assert!(matches!(done.result,RenderOutcome::ReadyGpu(..)),"native request q={q} failed");
                    break;
                }
                assert!(start.elapsed()<Duration::from_secs(60),"actual native request q={q} timed out");
                std::thread::sleep(Duration::from_millis(10));
            }
            fake
        };
        let native_and_present=|r:RenderRequest,s:&mut Studio|{
            // No eframe graphics surface exists in this headless UI test;
            // acknowledge the actual GPU worker's verified completed frame.
            presented.send(native_render(r)).unwrap();s.request_render(&ctx);
        };
        let moving=requests.try_recv().unwrap();assert_eq!(moving.divisor,4);
        assert!(moving.preview_context.as_ref().unwrap().interaction);
        native_and_present(moving,&mut studio);
        draw(&mut studio,vec![button(point+egui::vec2(35.,17.),false)]);
        assert!(studio.session.revision()>before.revision,"actual pilot release commits");
        studio.request_render(&ctx);
        let released=requests.try_recv().unwrap();assert_eq!(released.divisor,4);
        native_and_present(released,&mut studio);
        studio.adaptive_viewport.age_for_test();studio.request_render(&ctx);
        let half=requests.try_recv().unwrap();assert_eq!(half.divisor,2);
        native_and_present(half,&mut studio);
        studio.adaptive_viewport.age_for_test();studio.request_render(&ctx);
        let full=requests.try_recv().unwrap();assert_eq!(full.divisor,1);
        // This is a genuinely rendered native Full completion, deliberately
        // delivered late to the Studio presentation route after a new gesture.
        let stale_full=native_render(full);
        draw(&mut studio,vec![egui::Event::PointerMoved(point)]);
        draw(&mut studio,vec![button(point,true)]);
        draw(&mut studio,vec![egui::Event::PointerMoved(point+egui::vec2(-19.,24.))]);
        studio.request_render(&ctx);let newer=requests.try_recv().unwrap();assert_eq!(newer.divisor,4);
        native_and_present(newer,&mut studio);
        let shown_pose=studio.shown_editor.clone();let stale_before=studio.stale_count;
        presented.send(stale_full).unwrap();studio.request_render(&ctx);
        assert!(studio.stale_count>stale_before,"obsolete native Full completion must be rejected");
        assert_eq!(studio.shown_editor,shown_pose,"late Full must not replace newer native proxy pose");
        draw(&mut studio,vec![button(point+egui::vec2(-19.,24.),false)]);
        studio.request_render(&ctx);let second_release=requests.try_recv().unwrap();assert_eq!(second_release.divisor,4);
        native_and_present(second_release,&mut studio);

        // Active Camera Space path must no longer fall into authored RAM
        // cache-fill while Auto 3D is selected.
        studio.authoring.views.editor.pilot=None;studio.authoring.views.editor.enabled=false;
        studio.toggle_cache_then_play();
        assert!(studio.playing);assert_eq!(studio.cache_intent,preview::CacheIntent::Idle);
        studio.request_render(&ctx);let playing=requests.try_recv().unwrap();assert_eq!(playing.divisor,4);
        native_and_present(playing,&mut studio);
        studio.toggle_cache_then_play();assert!(!studio.playing);
        // An authored camera inspector edit invalidates stale cache-fill
        // before admission; the very first current request is Quarter.
        studio.preview_cache.scope=Some((studio.session.session_id(),studio.session.revision()));
        studio.cache_intent=preview::CacheIntent::SpaceFillAndPlay{first:0,last:3};
        let camera=studio.session.document().composition().layers.iter().find(|l|l.camera.is_some()&&l.visible).unwrap().clone();
        let x=camera.object_transform.as_ref().unwrap().position[0];
        let cmd=editor::property(&camera,"objectPositionX",serde_json::json!(x+13.),studio.time(),false);
        studio.apply(vec![cmd]);studio.request_render(&ctx);
        let edited=requests.try_recv().unwrap();assert_eq!(edited.divisor,4);
        assert_eq!(studio.cache_intent,preview::CacheIntent::Idle);
        native_and_present(edited,&mut studio);
        studio.timeline_scrub=true;studio.frame+=1;studio.request_render(&ctx);
        let scrub=requests.try_recv().unwrap();assert_eq!(scrub.divisor,4);
        assert!(scrub.preview_context.as_ref().unwrap().interaction);native_and_present(scrub,&mut studio);
        studio.timeline_scrub=false;

        // Native live transform draft uses the separately instrumented
        // GPU worker with its real Quarter extent, not authored Full.
        let mut draft=studio.session.snapshot().document;
        let layer=draft.composition_mut().layers.iter_mut().find(|l|l.scene_3d&&l.camera.is_none()&&l.light.is_none()&&l.object_transform.is_some()).unwrap();
        layer.object_transform.as_mut().unwrap().position[0]+=4.;
        preview::AdaptiveStage::Proxy.apply(&mut draft);
        let context=PreviewRequestContext{mode:"auto",route:"gizmo_draft",effective_stage:"Quarter proxy",idle_divisor:1,adaptive_admitted:true,native_reduced_supported:true,interaction:true,reason:"eligible",deferrable_refinement:false};
        super::super::comp_gizmo::render_drag_preview_profiled(&draft,studio.frame,4,studio.session.revision(),&capture,context,Instant::now(),&||false).unwrap();

        // Parked Half remains native reduced with authored ray quality.
        // An explicit same-divisor RAM fill retains its own authored path,
        // rather than redisplaying different native reduced proxy pixels.
        studio.ux.prefs.preview_divisor=2;
        studio.request_render(&ctx);
        let reduced_cap=requests.try_recv().unwrap();assert_eq!(reduced_cap.divisor,4);
        native_and_present(reduced_cap,&mut studio);
        studio.adaptive_viewport.age_for_test();studio.request_render(&ctx);
        let parked_half=requests.try_recv().unwrap();assert_eq!(parked_half.divisor,2);
        assert_eq!(parked_half.preview_context.as_ref().unwrap().reason,"authored_reduced");
        native_and_present(parked_half,&mut studio);
        let current=studio.session.snapshot().document;
        studio.toggle_ram_preview(&current);
        assert!(matches!(studio.cache_intent,preview::CacheIntent::RamFillAndPlay{..}));
        studio.request_render(&ctx);
        let ram_half=requests.try_recv().unwrap();assert_eq!(ram_half.divisor,2);
        assert_eq!(ram_half.preview_context.as_ref().unwrap().mode,"authored");
        assert_eq!(ram_half.preview_context.as_ref().unwrap().reason,"cached_transport");
        native_and_present(ram_half,&mut studio);

        let (samples,evicted,cached_display)=capture.snapshot();
        assert!(samples.len()>=5);assert_eq!(evicted,0);
        let name=|p:&Sample,label:&str|p.host_profile.counters.iter().find(|c|c.label==label).map_or(0,|c|c.sum);
        assert!(samples.iter().any(|p|p.divisor==4&&p.worker.preview_context.as_ref().is_some_and(|c|c.interaction&&c.route=="timeline")&&
            name(p,"3D raster tiles")==u64::from(width.div_ceil(4).div_ceil(16))*u64::from(height.div_ceil(4).div_ceil(16))&&name(p,"3D GPU projected raster source faces")>0));
        assert!(samples.iter().any(|p|p.divisor==2&&name(p,"3D raster tiles")==u64::from(width.div_ceil(2).div_ceil(16))*u64::from(height.div_ceil(2).div_ceil(16))&&name(p,"3D GPU projected raster source faces")>0));
        assert!(samples.iter().any(|p|p.divisor==1&&name(p,"3D GPU projected raster source faces")==0));
        assert!(samples.iter().any(|p|p.divisor==4&&p.worker.preview_context.as_ref().is_some_and(|c|c.route=="gizmo_draft")&&name(p,"3D GPU projected raster source faces")>0));
        assert!(samples.iter().any(|p|p.divisor==2&&p.worker.preview_context.as_ref().is_some_and(|c|c.reason=="authored_reduced")&&name(p,"3D GPU projected raster source faces")>0));
        assert!(samples.iter().any(|p|p.divisor==2&&p.worker.preview_context.as_ref().is_some_and(|c|c.mode=="authored"&&c.reason=="cached_transport")&&name(p,"3D GPU projected raster source faces")==0));
        if let Some(path)=std::env::var_os("AF_ADAPTIVE_LIVE_PROOF"){
            std::fs::write(path,studio.profiler.receipt(&samples,evicted,&cached_display).unwrap()).unwrap();
        }
        studio.profiler.stop();
    }

    #[test]
    #[ignore="actual native GPU material-lit dense scene; physical no-modifier Pilot orbit through four-view UI"]
    fn actual_primary_pilot_orbit_native_dense_worker_and_pixel_proof(){
        use super::super::{RenderRequest,RenderResult,RenderOutcome};
        let path=std::env::var_os("AF_ADAPTIVE_DENSE_FIXTURE").expect("frozen native fixture");
        let original=storage::open(&std::path::PathBuf::from(path)).unwrap();
        let (tx,requests)=mpsc::sync_channel(12);let (presented,rx)=mpsc::sync_channel(12);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());let ctx=egui::Context::default();
        studio.session=Session::new(original.clone()).unwrap();
        studio.ux.prefs.preview_divisor=1;
        studio.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Auto;
        studio.authoring.views.enabled=true;
        let camera=original.composition().layers.iter().find(|l|l.camera.is_some()&&l.visible).unwrap().id.clone();
        studio.start_camera_pilot(&camera);
        let before=studio.session.snapshot();let nav=studio.editor_view().unwrap();
        assert!(studio.authoring.views.editor.pilot_orbit);
        let capture=Arc::new(Capture::default());
        let (native_tx,native_rx,epochs)=super::super::worker_with_profiler(ctx.clone(),capture.clone());
        studio.profiler.capture=capture.clone();studio.profiler.timestamps=false;studio.profiler.start();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{
                screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,660.))),events,..Default::default()
            },|ui|{
                s.app_shortcuts(&ctx);s.timeline_playback_shortcut(&ctx);
                ui.horizontal(|ui|s.four_view_tools(ui));
                let doc=s.session.snapshot().document;s.four_views(ui,&ctx,&doc);
            });out.textures_delta.clear();
        };
        let prove=|mut r:RenderRequest,record:bool,s:&mut Studio|->Option<Vec<u8>>{
            let fake=RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,revision:r.revision,
                frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
                result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::WHITE]),"native worker verified (no actual window)".into())};
            let q=r.divisor;r.ticket=epochs.ticket();assert!(native_tx.try_send(r));
            let start=Instant::now();
            let image=loop{
                if let Ok(done)=native_rx.try_recv(){
                    match done.result{
                        RenderOutcome::ReadyGpu(_,_,frame,_)=>{
                            break record.then(||aetherflow_headless::export::gpu_image_bytes(&frame,aetherflow_headless::export::ImageFormat::Png8,None,&std::sync::atomic::AtomicBool::new(false)).unwrap());
                        }
                        RenderOutcome::Failed(e)=>panic!("native orbit q={q}: {e}"),
                        _=>panic!("native orbit q={q} not completed"),
                    }
                }
                assert!(start.elapsed()<Duration::from_secs(60),"native orbit q={q} timed out");
                std::thread::sleep(Duration::from_millis(2));
            };
            presented.send(fake).unwrap();s.request_render(&ctx);image
        };
        let a=egui::pos2(460.,310.);
        let button=|p,pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        draw(&mut studio,vec![]);
        draw(&mut studio,vec![egui::Event::PointerMoved(a),button(a,true)]);
        assert!(studio.authoring.views.editor.drag.is_some());
        studio.request_render(&ctx);
        let baseline=requests.try_recv().unwrap();assert_eq!(baseline.divisor,4);
        let baseline=prove(baseline,true,&mut studio).unwrap();
        let mut last=None;let mut pos=a;
        for i in 1..=10 {
            pos=a+egui::vec2(i as f32*4.,i as f32*1.5);
            draw(&mut studio,vec![egui::Event::PointerMoved(pos)]);
            studio.request_render(&ctx);
            let moving=requests.try_recv().unwrap();assert_eq!(moving.divisor,4);
            let v=moving.view.as_ref().unwrap();
            assert_eq!(v.distance,nav.distance);assert_eq!(v.target,nav.target);
            assert_ne!(v.yaw,nav.yaw);assert_ne!(v.pitch,nav.pitch);
            assert!(moving.preview_context.as_ref().unwrap().interaction);
            let proof=prove(moving,i==10,&mut studio);
            if proof.is_some(){last=proof;}
            assert_eq!(studio.session.revision(),before.revision);
        }
        let orbit=last.unwrap();
        let before_pixels=image::load_from_memory(&baseline).unwrap().to_rgba8();
        let after_pixels=image::load_from_memory(&orbit).unwrap().to_rgba8();
        assert_eq!(before_pixels.dimensions(),after_pixels.dimensions());
        let changed=before_pixels.pixels().zip(after_pixels.pixels()).filter(|(a,b)|a!=b).count();
        eprintln!("Native Quarter orbit changed {changed} of {} pixels; yaw/pitch {:?} -> {:?}",before_pixels.width()*before_pixels.height(),(nav.yaw,nav.pitch),(studio.editor_view().unwrap().yaw,studio.editor_view().unwrap().pitch));
        assert!(changed>100);
        draw(&mut studio,vec![button(pos,false)]);
        assert_eq!(studio.session.revision(),before.revision+1);
        studio.request_render(&ctx);let released=requests.try_recv().unwrap();assert_eq!(released.divisor,4);
        prove(released,false,&mut studio);
        studio.adaptive_viewport.age_for_test();studio.request_render(&ctx);let half=requests.try_recv().unwrap();assert_eq!(half.divisor,2);
        prove(half,false,&mut studio);
        studio.adaptive_viewport.age_for_test();studio.request_render(&ctx);let full=requests.try_recv().unwrap();assert_eq!(full.divisor,1);
        let parked=prove(full,true,&mut studio).unwrap();
        let (samples,evicted,cached)=capture.snapshot();assert_eq!(evicted,0);
        assert!(samples.iter().filter(|p|p.divisor==4).count()>=12);
        let c=original.composition();
        for sample in samples.iter().filter(|p|p.divisor==4){
            let count=|label:&str|sample.host_profile.counters.iter().find(|c|c.label==label).map_or(0,|c|c.sum);
            assert_eq!(count("3D raster tiles"),u64::from(c.width.div_ceil(4).div_ceil(16))*u64::from(c.height.div_ceil(4).div_ceil(16)));
            assert!(count("3D GPU projected raster source faces")>0);
        }
        if let Some(dir)=std::env::var_os("AF_ORBIT_NATIVE_PROOF_DIR"){
            let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("Before-Quarter.png"),baseline).unwrap();
            std::fs::write(dir.join("Orbit-Quarter.png"),orbit).unwrap();
            std::fs::write(dir.join("Parked-Full.png"),parked).unwrap();
            std::fs::write(dir.join("Native-Orbit-Profiler.json"),studio.profiler.receipt(&samples,evicted,&cached).unwrap()).unwrap();
        }
        studio.profiler.stop();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn actual_os_memory_queries_return_nonzero_resident_and_footprint() {
        let m = os_memory();
        assert!(m.process_rss_bytes.is_some_and(|x| x > 0), "{m:?}");
        assert!(
            m.process_physical_footprint_bytes.is_some_and(|x| x > 0),
            "{m:?}"
        );
        assert!(m.physical_memory_bytes.is_some_and(|x| x > 0), "{m:?}");
        assert!(
            m.system_free_plus_inactive_estimate_bytes
                .is_some_and(|x| x > 0),
            "{m:?}"
        );
    }
}
