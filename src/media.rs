//! Bounded file-backed sources. Imported files are copied into a managed media directory.
use crate::{
    document::{ProjectItem, Time},
    error, Result,
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

/// Per-request stage witness for the ignored native shot perf test. Compiled
/// only in test builds and thread-local so concurrent test requests do not mix.
#[cfg(test)]
#[derive(Clone, Debug, Default)]
pub(crate) struct ShotSourceTelemetry {
    pub branch: String,
    pub native_fallback_reason: String,
    pub requested: Option<Time>,
    pub actual_pts: Option<Time>,
    pub source_fingerprint_us: u64,
    pub native_helper_us: u64,
    pub native_helper_response_bytes: u64,
    pub png_codec_us: u64,
    pub png_codec_bytes: u64,
    pub png_pack_us: u64,
    pub png_pack_bytes: u64,
    pub png_gpu_upload_us: u64,
    pub ffprobe_us: u64,
    pub ffprobe_json_bytes: u64,
    pub ffprobe_cache_outcome: String,
    pub ffprobe_lookup_ms: f64,
    pub ffmpeg_process_us: u64,
    pub raw_plane_read_us: u64,
    pub raw_plane_bytes: u64,
    pub yuv_gpu_scale_thumbnail_us: u64,
    pub yuv_gpu_resample_color_us: u64,
    pub yuv_gpu_thumbnail_us: u64,
    pub yuv_gpu_input_bytes: u64,
    pub yuv_gpu_output_width: u32,
    pub yuv_gpu_output_height: u32,
    pub final_source_validation_us: u64,
    pub signature_us: u64,
    pub total_call_us: u64,
}

#[cfg(test)]
thread_local! {
    static SHOT_SOURCE_TELEMETRY: std::cell::RefCell<Option<ShotSourceTelemetry>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn begin_shot_source_telemetry(requested: Time) {
    SHOT_SOURCE_TELEMETRY.with(|slot| {
        *slot.borrow_mut() = Some(ShotSourceTelemetry {
            requested: Some(requested),
            ..ShotSourceTelemetry::default()
        });
    });
}

#[cfg(test)]
pub(crate) fn take_shot_source_telemetry() -> Option<ShotSourceTelemetry> {
    SHOT_SOURCE_TELEMETRY.with(|slot| slot.borrow_mut().take())
}

#[cfg(test)]
pub(crate) fn update_shot_source_telemetry(update: impl FnOnce(&mut ShotSourceTelemetry)) {
    SHOT_SOURCE_TELEMETRY.with(|slot| {
        if let Some(record) = slot.borrow_mut().as_mut() {
            update(record);
        }
    });
}
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Straight linear RGB for high-depth sources; RGBA8 is only the analysis/display proxy.
    pub linear: Option<Vec<[f32; 4]>>,
}
type Cache = Vec<(String, Arc<Raster>)>;
static MEDIA_REQUEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
type GpuDecodeCache = Vec<(String, Arc<crate::gpu_media::DecodedRaster>)>;
static GPU_DECODE_CACHE: OnceLock<Mutex<GpuDecodeCache>> = OnceLock::new();
const MAX_GPU_VIDEO_DECODE_CACHE_BYTES: usize = 128 * 1024 * 1024;
const MAX_GPU_VIDEO_DECODE_CACHE_ENTRIES: usize = 64;
const MAX_GPU_VIDEO_DECODE_CACHE_KEY_BYTES: usize = 64 * 1024;
const GPU_VIDEO_INTERVAL_DECODE_PROFILE: &str =
    "verified-yuv420p8-avfoundation-ffmpeg-planes-source-interval-v1";
#[derive(Clone)]
struct GpuVideoDecodeCacheEntry {
    key: String,
    frame: Arc<DecodedVideoFrame>,
    sample_interval: Option<VideoSampleInterval>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct VideoSampleInterval {
    lower: Time,
    upper: Time,
}
type GpuVideoDecodeCache = Vec<GpuVideoDecodeCacheEntry>;
static GPU_VIDEO_DECODE_CACHE: OnceLock<Mutex<GpuVideoDecodeCache>> = OnceLock::new();
static GPU_VIDEO_FORMAT_CACHE: OnceLock<Mutex<Vec<(String, String)>>> = OnceLock::new();
type MeshCache = Vec<(String, Arc<ParsedMesh>)>;
static GEOMETRY: OnceLock<Mutex<MeshCache>> = OnceLock::new();
static CACHE_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static FRAME_SERVER: OnceLock<Mutex<FrameServerState>> = OnceLock::new();

#[cfg(test)]
pub(crate) fn media_cache_test_guard() -> std::sync::MutexGuard<'static, ()> {
    crate::plugin_api::external_runtime_test_guard()
}

/// Bounded source work performed by one caller thread. Snapshot deltas around
/// a render request; these counters do not include GPU texture upload bytes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GpuMediaSourceCounters {
    pub image_decode_cache_hits: u64,
    pub image_decode_cache_misses: u64,
    pub decoded_image_bytes: u64,
    pub image_decode_time_us: u64,
    pub video_decode_calls: u64,
    pub video_decode_cache_hits: u64,
    pub video_decode_cache_misses: u64,
    pub decoded_video_bytes: u64,
    pub video_frame_decode_time_us: u64,
    pub native_artwork_renders: u64,
    pub helper_transfer_bytes: u64,
}

thread_local! {
    static GPU_MEDIA_SOURCE_COUNTERS: std::cell::Cell<GpuMediaSourceCounters> =
        const { std::cell::Cell::new(GpuMediaSourceCounters {
            image_decode_cache_hits: 0,
            image_decode_cache_misses: 0,
            decoded_image_bytes: 0,
            image_decode_time_us: 0,
            video_decode_calls: 0,
            video_decode_cache_hits: 0,
            video_decode_cache_misses: 0,
            decoded_video_bytes: 0,
            video_frame_decode_time_us: 0,
            native_artwork_renders: 0,
            helper_transfer_bytes: 0,
        }) };
}

pub fn gpu_media_source_counters() -> GpuMediaSourceCounters {
    GPU_MEDIA_SOURCE_COUNTERS.with(std::cell::Cell::get)
}

pub fn reset_gpu_media_source_counters() {
    GPU_MEDIA_SOURCE_COUNTERS.with(|counters| counters.set(GpuMediaSourceCounters::default()));
}

fn update_gpu_media_source_counters(update: impl FnOnce(&mut GpuMediaSourceCounters)) {
    GPU_MEDIA_SOURCE_COUNTERS.with(|counters| {
        let mut current = counters.get();
        update(&mut current);
        counters.set(current);
    });
}

/// Pixel work performed by the legacy CPU `image_raster` path. GPU raw-source
/// producer tests read these separately from renderer counters so a CPU
/// thumbnail or channel conversion cannot be mistaken for resident processing.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct CpuImageRasterPixelCounters {
    pub codec_decode_pixels: u64,
    pub thumbnail_pixels: u64,
    pub channel_conversion_pixels: u64,
    pub high_depth_transfer_pixels: u64,
    pub vector_raster_pixels: u64,
}

#[cfg(test)]
thread_local! {
    static CPU_IMAGE_RASTER_PIXELS: std::cell::Cell<CpuImageRasterPixelCounters> =
        const { std::cell::Cell::new(CpuImageRasterPixelCounters {
            codec_decode_pixels: 0,
            thumbnail_pixels: 0,
            channel_conversion_pixels: 0,
            high_depth_transfer_pixels: 0,
            vector_raster_pixels: 0,
        }) };
}

#[cfg(test)]
pub(crate) fn cpu_image_raster_pixel_counters() -> CpuImageRasterPixelCounters {
    CPU_IMAGE_RASTER_PIXELS.with(std::cell::Cell::get)
}

#[cfg(test)]
pub(crate) fn reset_cpu_image_raster_pixel_counters() {
    CPU_IMAGE_RASTER_PIXELS.with(|pixels| pixels.set(CpuImageRasterPixelCounters::default()));
}

#[cfg(test)]
fn record_image_raster_pixels(update: impl FnOnce(&mut CpuImageRasterPixelCounters)) {
    CPU_IMAGE_RASTER_PIXELS.with(|pixels| {
        let mut current = pixels.get();
        update(&mut current);
        pixels.set(current);
    });
}

#[derive(Default)]
struct FrameServerState {
    server: Option<FrameServer>,
    quarantine: Option<FrameServerQuarantine>,
    lifetime: Option<std::sync::Weak<()>>,
    #[cfg(test)]
    writer_post_result_pause: Option<Arc<WriterPostResultPause>>,
    #[cfg(test)]
    successful_spawn_witness: Option<Arc<std::sync::atomic::AtomicUsize>>,
}

#[cfg(test)]
struct WriterPostResultPause {
    reached: mpsc::SyncSender<()>,
    observed_by_request: mpsc::SyncSender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

#[cfg(test)]
impl WriterPostResultPause {
    fn park_after_result(&self) {
        let _ = self.reached.try_send(());
        if let Ok(release) = self.release.lock() {
            let _ = release.recv();
        }
    }
}

struct FrameServerQuarantine {
    child: Child,
    _permit: Arc<()>,
}

struct FrameServerStartFailure {
    error: crate::Error,
    lifetime: std::sync::Weak<()>,
    // Windows Child owns larger OS handles. Keep the cold failure payload small
    // without changing quarantine ownership or releasing its lifetime permit.
    quarantine: Option<Box<FrameServerQuarantine>>,
}

struct FrameServer {
    child: Option<Child>,
    input: Option<Arc<Mutex<ChildStdin>>>,
    responses: Option<mpsc::Receiver<std::result::Result<Vec<u8>, String>>>,
    reader: Option<thread::JoinHandle<()>>,
    writer: Option<thread::JoinHandle<()>>,
    write_result: Option<mpsc::Receiver<std::result::Result<(), String>>>,
    reader_failed: Arc<AtomicBool>,
    permit: Arc<()>,
    #[cfg(test)]
    writer_post_result_pause: Option<Arc<WriterPostResultPause>>,
}

const EXACT_FRAME_SERVER_LINE_LIMIT: usize = 16 * 1024;
const EXACT_FRAME_SERVER_TIMEOUT: Duration = Duration::from_secs(30);
const EXACT_FRAME_SERVER_LEGACY_EXIT_GRACE: Duration = Duration::from_millis(100);
const FRAME_SERVER_POLL_INTERVAL: Duration = Duration::from_millis(5);
const FRAME_SERVER_SHUTDOWN_GRACE: Duration = Duration::from_millis(250);

/// Job-scoped owner for the native exact-PNG frame server. The helper caches
/// one AVAssetImageGenerator per source identity; dropping this value kills
/// the helper and releases its decoder state.
#[derive(Default)]
pub(crate) struct ExactPngFrameSession {
    process: Option<ExactPngFrameProcess>,
    source: Option<(PathBuf, String, String)>,
    unavailable: bool,
    #[cfg(test)]
    helper_override: Option<PathBuf>,
}

struct ExactPngFrameProcess {
    child: Child,
    input: Arc<Mutex<ChildStdin>>,
    responses: mpsc::Receiver<std::result::Result<Vec<u8>, String>>,
    reader: Option<thread::JoinHandle<()>>,
    stderr_reader: Option<thread::JoinHandle<()>>,
    writer: Option<thread::JoinHandle<()>>,
    write_result: Option<mpsc::Receiver<std::result::Result<(), String>>>,
    stderr: Arc<Mutex<Vec<u8>>>,
    reader_failed: Arc<AtomicBool>,
    served_request: bool,
    helper_path: PathBuf,
    helper_identity: FingerprintFileIdentity,
}

fn is_legacy_unknown_operation_stderr(stderr: &Arc<Mutex<Vec<u8>>>) -> bool {
    let captured = stderr
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    captured.as_slice() == b"Unknown operation" || captured.as_slice() == b"Unknown operation\n"
}

fn is_valid_legacy_frame_response(metadata: &serde_json::Value) -> bool {
    let time_is_valid = |value: &serde_json::Value| {
        value
            .get("num")
            .and_then(serde_json::Value::as_i64)
            .is_some()
            && value
                .get("den")
                .and_then(serde_json::Value::as_i64)
                .is_some_and(|denominator| denominator > 0)
    };
    let dimension_is_valid = |key: &str| {
        metadata
            .get(key)
            .and_then(serde_json::Value::as_u64)
            .is_some_and(|dimension| (1..=8192).contains(&dimension))
    };
    metadata.get("error").is_none()
        && metadata.get("pts").is_some_and(time_is_valid)
        && dimension_is_valid("fullWidth")
        && dimension_is_valid("fullHeight")
        && dimension_is_valid("width")
        && dimension_is_valid("height")
        && metadata
            .get("pixelAspect")
            .and_then(serde_json::Value::as_f64)
            .is_some_and(|aspect| aspect.is_finite() && aspect > 0.0)
}

impl ExactPngFrameSession {
    fn bind_source(
        &mut self,
        path: &Path,
        identity: &str,
        helper_source_identity: &str,
    ) -> Result<()> {
        let path = path
            .canonicalize()
            .map_err(|failure| error("MEDIA_ERROR", "media.analysis", &failure.to_string()))?;
        if let Some((bound_path, bound_identity, bound_helper_identity)) = &self.source {
            if bound_path != &path
                || bound_identity != identity
                || bound_helper_identity != helper_source_identity
            {
                self.terminate();
                return Err(error(
                    "MEDIA_CHANGED_DURING_READ",
                    "media.analysis",
                    "exact-PNG session source identity changed",
                ));
            }
        } else {
            self.source = Some((path, identity.to_owned(), helper_source_identity.to_owned()));
        }
        Ok(())
    }

    fn start(&mut self) -> Result<()> {
        if self.process.is_some() || self.unavailable {
            return Ok(());
        }
        #[cfg(test)]
        let helper = self.helper_override.clone().or_else(crate::movie::helper);
        #[cfg(not(test))]
        let helper = crate::movie::helper();
        let Some(helper) = helper else {
            self.unavailable = true;
            return Ok(());
        };
        let helper_path = helper.canonicalize().map_err(fail)?;
        let helper_metadata = std::fs::metadata(&helper_path).map_err(fail)?;
        if !helper_metadata.is_file() {
            self.unavailable = true;
            return Ok(());
        }
        let helper_identity = fingerprint_file_identity(&helper_metadata)?;
        let mut command = Command::new(&helper_path);
        command
            .arg("frame-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(_) => {
                self.unavailable = true;
                return Ok(());
            }
        };
        let Some(input) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            self.unavailable = true;
            return Ok(());
        };
        let Some(output) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            self.unavailable = true;
            return Ok(());
        };
        let Some(stderr_output) = child.stderr.take() else {
            let _ = child.kill();
            let _ = child.wait();
            self.unavailable = true;
            return Ok(());
        };
        let (sender, responses) = mpsc::sync_channel(1);
        let reader_failed = Arc::new(AtomicBool::new(false));
        let reader_failed_from_thread = Arc::clone(&reader_failed);
        let reader = thread::spawn(move || {
            let mut output = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                let read = (&mut output)
                    .take((EXACT_FRAME_SERVER_LINE_LIMIT + 1) as u64)
                    .read_until(b'\n', &mut line);
                match read {
                    Ok(0) => break,
                    Ok(count)
                        if count <= EXACT_FRAME_SERVER_LINE_LIMIT
                            && line.last() == Some(&b'\n') =>
                    {
                        line.pop();
                        if line.last() == Some(&b'\r') {
                            line.pop();
                        }
                        if sender.try_send(Ok(line)).is_err() {
                            reader_failed_from_thread.store(true, Ordering::Release);
                            break;
                        }
                    }
                    Ok(_) => {
                        let _ = sender.try_send(Err("FRAME_SERVER_LINE_TOO_LARGE".into()));
                        reader_failed_from_thread.store(true, Ordering::Release);
                        break;
                    }
                    Err(failure) => {
                        let _ = sender.try_send(Err(failure.to_string()));
                        reader_failed_from_thread.store(true, Ordering::Release);
                        break;
                    }
                }
            }
        });
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let stderr_for_thread = Arc::clone(&stderr);
        let stderr_reader = thread::spawn(move || {
            let mut stderr_output = stderr_output;
            let mut captured = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                match stderr_output.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        let remaining = 4096usize.saturating_sub(captured.len());
                        captured.extend_from_slice(&buffer[..count.min(remaining)]);
                    }
                }
            }
            if let Ok(mut target) = stderr_for_thread.lock() {
                *target = captured;
            }
        });
        self.process = Some(ExactPngFrameProcess {
            child,
            input: Arc::new(Mutex::new(input)),
            responses,
            reader: Some(reader),
            stderr_reader: Some(stderr_reader),
            writer: None,
            write_result: None,
            stderr,
            reader_failed,
            served_request: false,
            helper_path,
            helper_identity,
        });
        Ok(())
    }

    /// A helper that closes stdout or rejects stdin can become observable
    /// before the OS reports its natural exit status. Give a pre-response child
    /// a short bounded opportunity to exit naturally before teardown; status
    /// observed after we kill it is never compatibility evidence.
    fn wait_for_natural_pre_response_exit(
        child: &mut Child,
        started: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<std::process::ExitStatus>> {
        let grace_started = Instant::now();
        loop {
            if cancelled() {
                return Err(error(
                    "CANCELLED",
                    "media.analysis",
                    "shot analysis was cancelled",
                ));
            }
            if started.elapsed() >= EXACT_FRAME_SERVER_TIMEOUT {
                return Err(error(
                    "MEDIA_TIMEOUT",
                    "media.analysis",
                    "native exact-PNG frame request timed out",
                ));
            }
            if let Some(status) = child.try_wait().map_err(fail)? {
                return Ok(Some(status));
            }
            let grace_left =
                EXACT_FRAME_SERVER_LEGACY_EXIT_GRACE.saturating_sub(grace_started.elapsed());
            if grace_left.is_zero() {
                return Ok(None);
            }
            let request_left = EXACT_FRAME_SERVER_TIMEOUT.saturating_sub(started.elapsed());
            thread::sleep(Duration::from_millis(5).min(grace_left).min(request_left));
        }
    }

    /// `None` denotes a recognized older helper without the exact persistent
    /// protocol; callers then use the existing bounded one-shot compatibility
    /// route. A response without an explicit exact/mismatch status is never
    /// accepted as an exact frame.
    fn frame(
        &mut self,
        path: &Path,
        requested: Time,
        output: &Path,
        source_identity: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<u8>>> {
        if cancelled() {
            return Err(error(
                "CANCELLED",
                "media.analysis",
                "shot analysis was cancelled",
            ));
        }
        let helper_source_identity = gpu_source_cache_key(path)?;
        self.bind_source(path, source_identity, &helper_source_identity)?;
        let request = serde_json::json!({
            "path": path.display().to_string(),
            "num": requested.num,
            "den": requested.den,
            "output": output.display().to_string(),
            "identity": helper_source_identity,
            "raw": false,
            "yuv": false,
            "requireExactPTS": true,
        });
        let mut encoded = serde_json::to_vec(&request).map_err(fail)?;
        if encoded.len() + 1 > EXACT_FRAME_SERVER_LINE_LIMIT {
            return Err(fail("Exact-PNG frame-server request exceeds limit"));
        }
        encoded.push(b'\n');
        // Validate the complete bounded request before starting a persistent
        // child, so invalid input cannot leave a helper running in the job.
        self.start()?;
        let Some(mut process) = self.process.take() else {
            return Ok(None);
        };
        macro_rules! abandon {
            ($result:expr) => {{
                Self::terminate_process(&mut process);
                self.unavailable = true;
                return $result;
            }};
        }
        let current_helper = match std::fs::metadata(&process.helper_path)
            .map_err(fail)
            .and_then(|metadata| fingerprint_file_identity(&metadata))
        {
            Ok(identity) => identity,
            Err(failure) => abandon!(Err(failure)),
        };
        if current_helper != process.helper_identity {
            abandon!(Err(error(
                "MEDIA_CHANGED_DURING_READ",
                "media.analysis",
                "native movie helper changed during exact-PNG session",
            )));
        }
        match process.child.try_wait() {
            Ok(Some(exit_status)) => {
                let old_protocol = !process.served_request;
                Self::terminate_process(&mut process);
                self.unavailable = true;
                if old_protocol
                    && exit_status.code() == Some(1)
                    && is_legacy_unknown_operation_stderr(&process.stderr)
                {
                    return Ok(None);
                }
                return Err(error(
                    "MEDIA_PROTOCOL_ERROR",
                    "media.analysis",
                    "native frame-server exited unexpectedly",
                ));
            }
            Ok(None) => {}
            Err(failure) => abandon!(Err(fail(failure))),
        }
        if process.reader_failed.load(Ordering::Acquire) {
            abandon!(Err(error(
                "MEDIA_PROTOCOL_ERROR",
                "media.analysis",
                "native frame-server stdout protocol failed",
            )));
        }
        match process.responses.try_recv() {
            Ok(_) => abandon!(Err(error(
                "MEDIA_PROTOCOL_ERROR",
                "media.analysis",
                "native frame-server produced an unsolicited response",
            ))),
            Err(mpsc::TryRecvError::Disconnected) if process.served_request => {
                abandon!(Err(error(
                    "MEDIA_PROTOCOL_ERROR",
                    "media.analysis",
                    "native frame-server stopped after a successful response",
                )))
            }
            Err(mpsc::TryRecvError::Empty | mpsc::TryRecvError::Disconnected) => {}
        }
        let (writer_sender, writer_result) = mpsc::sync_channel(1);
        let writer_input = Arc::clone(&process.input);
        let writer = match thread::Builder::new()
            .name("afs-shot-frame-request".into())
            .spawn(move || {
                let result = writer_input
                    .lock()
                    .map_err(|_| "native frame-server stdin lock poisoned".to_owned())
                    .and_then(|mut input| {
                        input
                            .write_all(&encoded)
                            .and_then(|_| input.flush())
                            .map_err(|failure| failure.to_string())
                    });
                let _ = writer_sender.try_send(result);
            }) {
            Ok(writer) => writer,
            Err(failure) => abandon!(Err(fail(failure))),
        };
        process.writer = Some(writer);
        process.write_result = Some(writer_result);
        let started = Instant::now();
        let write_failure = loop {
            if cancelled() {
                abandon!(Err(error(
                    "CANCELLED",
                    "media.analysis",
                    "shot analysis was cancelled",
                )));
            }
            if started.elapsed() >= EXACT_FRAME_SERVER_TIMEOUT {
                abandon!(Err(error(
                    "MEDIA_TIMEOUT",
                    "media.analysis",
                    "native exact-PNG frame request timed out while writing",
                )));
            }
            match process
                .write_result
                .as_ref()
                .expect("writer result receiver is installed")
                .try_recv()
            {
                Ok(Ok(())) => break None,
                Ok(Err(failure)) => break Some(failure),
                Err(mpsc::TryRecvError::Disconnected) => {
                    break Some("native frame-server request writer stopped".into())
                }
                Err(mpsc::TryRecvError::Empty) => {
                    thread::sleep(Duration::from_millis(10));
                }
            }
        };
        if let Some(writer) = process.writer.take() {
            let _ = writer.join();
        }
        process.write_result = None;
        if let Some(failure) = write_failure {
            let natural_exit = if !process.served_request {
                match Self::wait_for_natural_pre_response_exit(
                    &mut process.child,
                    started,
                    cancelled,
                ) {
                    Ok(status) => status,
                    Err(failure) => abandon!(Err(failure)),
                }
            } else {
                None
            };
            Self::terminate_process(&mut process);
            self.unavailable = true;
            if natural_exit.is_some_and(|status| status.code() == Some(1))
                && is_legacy_unknown_operation_stderr(&process.stderr)
            {
                return Ok(None);
            }
            return Err(fail(failure));
        }

        let response = loop {
            if cancelled() {
                abandon!(Err(error(
                    "CANCELLED",
                    "media.analysis",
                    "shot analysis was cancelled",
                )));
            }
            if started.elapsed() >= EXACT_FRAME_SERVER_TIMEOUT {
                abandon!(Err(error(
                    "MEDIA_TIMEOUT",
                    "media.analysis",
                    "native exact-PNG frame request timed out",
                )));
            }
            match process.responses.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok(response)) => break response,
                Ok(Err(failure)) => {
                    let message = if failure == "FRAME_SERVER_LINE_TOO_LARGE" {
                        "native frame-server response exceeds limit"
                    } else {
                        "native frame-server stdout read failed"
                    };
                    abandon!(Err(error(
                        "MEDIA_PROTOCOL_ERROR",
                        "media.analysis",
                        message
                    )));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let natural_exit = if !process.served_request {
                        match Self::wait_for_natural_pre_response_exit(
                            &mut process.child,
                            started,
                            cancelled,
                        ) {
                            Ok(status) => status,
                            Err(failure) => abandon!(Err(failure)),
                        }
                    } else {
                        None
                    };
                    Self::terminate_process(&mut process);
                    self.unavailable = true;
                    if natural_exit.is_some_and(|status| status.code() == Some(1))
                        && is_legacy_unknown_operation_stderr(&process.stderr)
                    {
                        return Ok(None);
                    }
                    return Err(error(
                        "MEDIA_PROTOCOL_ERROR",
                        "media.analysis",
                        "native frame-server ended before responding",
                    ));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        };
        let metadata: serde_json::Value = match serde_json::from_slice(&response) {
            Ok(metadata) => metadata,
            Err(_) => abandon!(Err(error(
                "MEDIA_PROTOCOL_ERROR",
                "media.analysis",
                "malformed native frame-server JSON response",
            ))),
        };
        if metadata.get("error").is_some() {
            let message = metadata["error"].as_str().unwrap_or("");
            if message == "Unknown operation" {
                abandon!(Err(error(
                    "MEDIA_PROTOCOL_ERROR",
                    "media.analysis",
                    "current frame-server returned a legacy-operation error",
                )));
            }
            self.process = Some(process);
            return Err(fail(message));
        }
        let legacy_response = match metadata.get("status") {
            None if !process.served_request && is_valid_legacy_frame_response(&metadata) => true,
            None => abandon!(Err(error(
                "MEDIA_PROTOCOL_ERROR",
                "media.analysis",
                "native frame-server response lacks exact-PTS status",
            ))),
            Some(status) if matches!(status.as_str(), Some("exact" | "pts-mismatch")) => false,
            Some(_) => abandon!(Err(error(
                "MEDIA_PROTOCOL_ERROR",
                "media.analysis",
                "native frame-server response has invalid exact-PTS status",
            ))),
        };
        if cancelled() {
            abandon!(Err(error(
                "CANCELLED",
                "media.analysis",
                "shot analysis was cancelled",
            )));
        }
        let current_source = match gpu_source_cache_key(path) {
            Ok(identity) => identity,
            Err(failure) => abandon!(Err(failure)),
        };
        if current_source != helper_source_identity {
            abandon!(Err(error(
                "MEDIA_CHANGED_DURING_READ",
                "media.analysis",
                "source changed during exact-PNG frame request",
            )));
        }
        let current_helper = match std::fs::metadata(&process.helper_path)
            .map_err(fail)
            .and_then(|metadata| fingerprint_file_identity(&metadata))
        {
            Ok(identity) => identity,
            Err(failure) => abandon!(Err(failure)),
        };
        if current_helper != process.helper_identity {
            abandon!(Err(error(
                "MEDIA_CHANGED_DURING_READ",
                "media.analysis",
                "native movie helper changed during exact-PNG frame request",
            )));
        }
        if process.reader_failed.load(Ordering::Acquire) {
            abandon!(Err(error(
                "MEDIA_PROTOCOL_ERROR",
                "media.analysis",
                "native frame-server emitted extra or invalid output",
            )));
        }
        if legacy_response {
            // The pinned pre-status helper can answer frame-server requests,
            // but it does not implement requireExactPTS. Never trust its
            // output file; use the bounded one-shot compatibility route.
            Self::terminate_process(&mut process);
            self.unavailable = true;
            let _ = std::fs::remove_file(output);
            return Ok(None);
        }
        process.served_request = true;
        self.process = Some(process);
        Ok(Some(response))
    }

    fn terminate(&mut self) {
        if let Some(mut process) = self.process.take() {
            Self::terminate_process(&mut process);
        }
    }

    pub(crate) fn reset(&mut self) {
        self.terminate();
        self.source = None;
        self.unavailable = false;
    }

    fn terminate_process(process: &mut ExactPngFrameProcess) {
        #[cfg(unix)]
        {
            // Kill the process group as well as the helper. Descendants may
            // inherit stdout/stderr and otherwise keep the reader threads
            // blocked forever after the direct child exits.
            let pid = process.child.id() as libc::pid_t;
            if pid > 0 {
                // SAFETY: pid is the child process-group leader created with
                // process_group(0); a negative pid targets only that group.
                let _ = unsafe { libc::kill(-pid, libc::SIGKILL) };
            }
        }
        let _ = process.child.kill();
        let _ = process.child.wait();
        // Drop the receiver before joining so a full one-line channel cannot
        // leave its bounded stdout reader blocked in send.
        let replacement = mpsc::sync_channel(1).1;
        let responses = std::mem::replace(&mut process.responses, replacement);
        drop(responses);
        if let Some(reader) = process.reader.take() {
            let _ = reader.join();
        }
        if let Some(writer) = process.writer.take() {
            let _ = writer.join();
        }
        if let Some(reader) = process.stderr_reader.take() {
            let _ = reader.join();
        }
    }
}

impl Drop for ExactPngFrameSession {
    fn drop(&mut self) {
        self.terminate();
    }
}
pub fn purge_caches() {
    crate::render::purge_gpu_vector_frame_cache();
    // Weighted image-emitter sources retain GPU thumbnail/CDF buffers and
    // transient-memory reservations. Include them in the production purge so
    // project teardown releases the retained entries and advances their
    // publication generation along with decoded media.
    let _ = crate::gpu_particle_pixels::clear_weighted_source_cache();
    crate::roto::purge();
    crate::gpu_chroma::purge();
    crate::gpu_scene::purge();
    crate::gpu_media::purge();
    crate::gpu_mesh_textures::purge();
    crate::mesh_lod::purge();
    crate::text3d::purge();
    CACHE_GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Some(cache) = CACHE.get() {
        cache.lock().unwrap().clear();
    }
    if let Some(cache) = GPU_DECODE_CACHE.get() {
        cache.lock().unwrap().clear();
    }
    if let Some(cache) = GPU_VIDEO_DECODE_CACHE.get() {
        cache.lock().unwrap().clear();
    }
    if let Some(cache) = GPU_VIDEO_FORMAT_CACHE.get() {
        cache.lock().unwrap().clear();
    }
    crate::gpu_ffprobe_metadata_cache::clear();
    if let Some(cache) = GEOMETRY.get() {
        cache.lock().unwrap().clear();
    }
}
fn fail(e: impl std::fmt::Display) -> crate::Error {
    error("MEDIA_ERROR", "source", &e.to_string())
}
pub fn run_helper(args: &[String]) -> Result<Vec<u8>> {
    if args.first().is_some_and(|op| op == "frame") {
        return match run_frame_server(args) {
            Ok(output) => Ok(output),
            Err(native_error) => {
                let path = args.get(1).map(String::as_str).unwrap_or("");
                let (num, den) = args
                    .get(2)
                    .and_then(|v| v.parse::<i64>().ok())
                    .zip(args.get(3).and_then(|v| v.parse::<i64>().ok()))
                    .ok_or_else(|| fail("Invalid native video frame time"))?;
                let output = args.get(4).map(String::as_str).unwrap_or("");
                fallback_frame(path, Time::new(num, den)?, Path::new(output)).map_err(
                    |fallback| {
                        fail(format!(
                            "persistent native frame decode failed ({native_error}); FFmpeg fallback failed ({fallback})"
                        ))
                    },
                )
            }
        };
    }
    match run_native_helper(args) {
        Ok(output) => Ok(output),
        Err(native_error) if args.first().is_some_and(|op| op == "probe") => {
            fallback_probe(args.get(1).map(String::as_str).unwrap_or("")).map_err(|fallback| {
                fail(format!(
                "native media probe failed ({native_error}); FFmpeg fallback failed ({fallback})"
            ))
            })
        }
        Err(native_error) if args.first().is_some_and(|op| op == "frame") => {
            let path = args.get(1).map(String::as_str).unwrap_or("");
            let (num, den) = args
                .get(2)
                .and_then(|v| v.parse::<i64>().ok())
                .zip(args.get(3).and_then(|v| v.parse::<i64>().ok()))
                .ok_or_else(|| fail("Invalid native video frame time"))?;
            let output = args.get(4).map(String::as_str).unwrap_or("");
            fallback_frame(path, Time::new(num, den)?, Path::new(output))
                .map_err(|fallback| fail(format!("native frame decode failed ({native_error}); FFmpeg fallback failed ({fallback})")))
        }
        Err(error) => Err(error),
    }
}

impl FrameServer {
    fn spawn(
        helper: &Path,
        #[cfg(test)] writer_post_result_pause: Option<Arc<WriterPostResultPause>>,
    ) -> std::result::Result<Self, FrameServerStartFailure> {
        let permit = Arc::new(());
        let lifetime = Arc::downgrade(&permit);
        let mut command = Command::new(helper);
        command
            .arg("frame-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(failure) => {
                return Err(FrameServerStartFailure {
                    error: fail(failure),
                    lifetime,
                    quarantine: None,
                });
            }
        };
        let Some(input) = child.stdin.take() else {
            let quarantine = quarantine_frame_server_child(child, Arc::clone(&permit));
            return Err(FrameServerStartFailure {
                error: fail("Frame server stdin unavailable"),
                lifetime,
                quarantine: quarantine.map(Box::new),
            });
        };
        let Some(output) = child.stdout.take() else {
            let quarantine = quarantine_frame_server_child(child, Arc::clone(&permit));
            return Err(FrameServerStartFailure {
                error: fail("Frame server stdout unavailable"),
                lifetime,
                quarantine: quarantine.map(Box::new),
            });
        };
        let (sender, responses) = mpsc::sync_channel(1);
        let reader_failed = Arc::new(AtomicBool::new(false));
        let reader_failed_from_thread = Arc::clone(&reader_failed);
        let reader_permit = Arc::clone(&permit);
        let reader = match thread::Builder::new()
            .name("afs-frame-server-response".into())
            .spawn(move || {
                let _permit = reader_permit;
                let mut output = BufReader::new(output);
                loop {
                    let mut line = Vec::new();
                    let read = (&mut output)
                        .take((EXACT_FRAME_SERVER_LINE_LIMIT + 1) as u64)
                        .read_until(b'\n', &mut line);
                    let response = match read {
                        Ok(0) => break,
                        Ok(count) if count <= EXACT_FRAME_SERVER_LINE_LIMIT => {
                            if line.last() == Some(&b'\n') {
                                line.pop();
                                if line.last() == Some(&b'\r') {
                                    line.pop();
                                }
                            }
                            Ok(line)
                        }
                        Ok(_) => Err("FRAME_SERVER_LINE_TOO_LARGE".to_owned()),
                        Err(failure) => Err(failure.to_string()),
                    };
                    let terminal = response.is_err();
                    if sender.try_send(response).is_err() {
                        reader_failed_from_thread.store(true, Ordering::Release);
                        break;
                    }
                    if terminal {
                        reader_failed_from_thread.store(true, Ordering::Release);
                        break;
                    }
                }
            }) {
            Ok(reader) => reader,
            Err(failure) => {
                let quarantine = quarantine_frame_server_child(child, Arc::clone(&permit));
                return Err(FrameServerStartFailure {
                    error: fail(failure),
                    lifetime,
                    quarantine: quarantine.map(Box::new),
                });
            }
        };
        Ok(Self {
            child: Some(child),
            input: Some(Arc::new(Mutex::new(input))),
            responses: Some(responses),
            reader: Some(reader),
            writer: None,
            write_result: None,
            reader_failed,
            permit,
            #[cfg(test)]
            writer_post_result_pause,
        })
    }

    fn request(
        &mut self,
        encoded: Vec<u8>,
        started: Instant,
        timeout: Duration,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>> {
        if self.reader_failed.load(Ordering::Acquire) {
            return Err(error(
                "MEDIA_PROTOCOL_ERROR",
                "media.frame-server",
                "native frame-server stdout protocol failed",
            ));
        }
        match self
            .responses
            .as_ref()
            .expect("frame-server response receiver is present")
            .try_recv()
        {
            Ok(_) => {
                return Err(error(
                    "MEDIA_PROTOCOL_ERROR",
                    "media.frame-server",
                    "native frame-server produced an unsolicited response",
                ));
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(error(
                    "MEDIA_PROTOCOL_ERROR",
                    "media.frame-server",
                    "native frame-server stdout reader stopped",
                ));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if cancelled() {
            return Err(error(
                "CANCELLED",
                "media.frame-server",
                "native frame request cancelled",
            ));
        }
        if started.elapsed() >= timeout {
            return Err(error(
                "MEDIA_TIMEOUT",
                "media.frame-server",
                "native frame request timed out",
            ));
        }

        if self.writer.is_some() || self.write_result.is_some() {
            return Err(error(
                "MEDIA_PROTOCOL_ERROR",
                "media.frame-server",
                "previous native frame-server writer has not completed",
            ));
        }
        let input = Arc::clone(self.input.as_ref().expect("frame-server stdin is present"));
        let writer_permit = Arc::clone(&self.permit);
        #[cfg(test)]
        let writer_post_result_pause = self.writer_post_result_pause.clone();
        let (writer_sender, writer_result) = mpsc::sync_channel(1);
        let writer = thread::Builder::new()
            .name("afs-frame-server-request".into())
            .spawn(move || {
                let _permit = writer_permit;
                let result = input
                    .lock()
                    .map_err(|_| "native frame-server stdin lock poisoned".to_owned())
                    .and_then(|mut input| {
                        input
                            .write_all(&encoded)
                            .and_then(|_| input.flush())
                            .map_err(|failure| failure.to_string())
                    });
                let _ = writer_sender.try_send(result);
                #[cfg(test)]
                if let Some(pause) = writer_post_result_pause {
                    pause.park_after_result();
                }
            })
            .map_err(fail)?;
        self.writer = Some(writer);
        self.write_result = Some(writer_result);
        let mut writer_result_received = false;
        let mut write_complete = false;
        loop {
            if cancelled() {
                return Err(error(
                    "CANCELLED",
                    "media.frame-server",
                    "native frame request cancelled",
                ));
            }
            if started.elapsed() >= timeout {
                return Err(error(
                    "MEDIA_TIMEOUT",
                    "media.frame-server",
                    "native frame request timed out",
                ));
            }
            if self.reader_failed.load(Ordering::Acquire) {
                return Err(error(
                    "MEDIA_PROTOCOL_ERROR",
                    "media.frame-server",
                    "native frame-server stdout protocol failed",
                ));
            }
            if !write_complete {
                if !writer_result_received {
                    match self
                        .write_result
                        .as_ref()
                        .expect("frame-server write result is present")
                        .try_recv()
                    {
                        Ok(Ok(())) => {
                            writer_result_received = true;
                            self.write_result = None;
                            #[cfg(test)]
                            if let Some(pause) = self.writer_post_result_pause.as_ref() {
                                let _ = pause.observed_by_request.try_send(());
                            }
                        }
                        Ok(Err(failure)) => return Err(fail(failure)),
                        Err(mpsc::TryRecvError::Disconnected) => {
                            return Err(error(
                                "MEDIA_PROTOCOL_ERROR",
                                "media.frame-server",
                                "native frame-server request writer stopped",
                            ));
                        }
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                }
                if writer_result_received
                    && self
                        .writer
                        .as_ref()
                        .is_some_and(thread::JoinHandle::is_finished)
                {
                    if let Some(writer) = self.writer.take() {
                        if writer.join().is_err() {
                            return Err(error(
                                "MEDIA_PROTOCOL_ERROR",
                                "media.frame-server",
                                "native frame-server request writer panicked",
                            ));
                        }
                    }
                    write_complete = true;
                }
            }
            if write_complete {
                match self
                    .responses
                    .as_ref()
                    .expect("frame-server response receiver is present")
                    .try_recv()
                {
                    Ok(Ok(response)) => {
                        if self.reader_failed.load(Ordering::Acquire)
                            || self
                                .responses
                                .as_ref()
                                .expect("frame-server response receiver is present")
                                .try_recv()
                                .is_ok()
                        {
                            return Err(error(
                                "MEDIA_PROTOCOL_ERROR",
                                "media.frame-server",
                                "native frame-server emitted extra or invalid output",
                            ));
                        }
                        return Ok(response);
                    }
                    Ok(Err(failure)) => {
                        let message = if failure == "FRAME_SERVER_LINE_TOO_LARGE" {
                            "native frame-server response exceeds limit"
                        } else {
                            "native frame-server stdout read failed"
                        };
                        return Err(error("MEDIA_PROTOCOL_ERROR", "media.frame-server", message));
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        return Err(error(
                            "MEDIA_PROTOCOL_ERROR",
                            "media.frame-server",
                            "native frame-server stdout reader stopped",
                        ));
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            thread::sleep(FRAME_SERVER_POLL_INTERVAL);
        }
    }

    fn stop_bounded(mut self) -> Option<FrameServerQuarantine> {
        let mut child = self.child.take();
        if let Some(child) = child.as_mut() {
            terminate_frame_server_group(child);
        }
        drop(self.input.take());
        drop(self.responses.take());
        let shutdown_deadline = Instant::now() + FRAME_SERVER_SHUTDOWN_GRACE;
        loop {
            let child_reaped = match child.as_mut() {
                Some(process) => match process.try_wait() {
                    Ok(Some(_)) => true,
                    Ok(None) => false,
                    Err(_) => break,
                },
                None => false,
            };
            if child_reaped {
                drop(child.take());
            }
            let writer_done = self
                .writer
                .as_ref()
                .is_none_or(thread::JoinHandle::is_finished);
            let reader_done = self
                .reader
                .as_ref()
                .is_none_or(thread::JoinHandle::is_finished);
            if child.is_none() && writer_done && reader_done {
                break;
            }
            if Instant::now() >= shutdown_deadline {
                break;
            }
            thread::sleep(FRAME_SERVER_POLL_INTERVAL);
        }
        join_finished_worker(&mut self.writer);
        join_finished_worker(&mut self.reader);
        drop(self.write_result.take());
        child.map(|child| FrameServerQuarantine {
            child,
            _permit: Arc::clone(&self.permit),
        })
    }
}

fn join_finished_worker(worker: &mut Option<thread::JoinHandle<()>>) {
    if worker.as_ref().is_some_and(thread::JoinHandle::is_finished) {
        if let Some(worker) = worker.take() {
            let _ = worker.join();
        }
    } else {
        drop(worker.take());
    }
}

fn terminate_frame_server_group(child: &mut Child) {
    #[cfg(unix)]
    {
        // Only call before the first wait/try_wait, while this child owns its PID/PGID.
        let pid = child.id() as libc::pid_t;
        if pid > 0 {
            // SAFETY: CommandExt::process_group(0) made this child the leader
            // of a fresh process group; a negative pid targets only that group.
            let _ = unsafe { libc::kill(-pid, libc::SIGKILL) };
        }
    }
    let _ = child.kill();
}

fn quarantine_frame_server_child(
    mut child: Child,
    permit: Arc<()>,
) -> Option<FrameServerQuarantine> {
    terminate_frame_server_group(&mut child);
    let deadline = Instant::now() + FRAME_SERVER_SHUTDOWN_GRACE;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return None,
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(FRAME_SERVER_POLL_INTERVAL);
            }
            Ok(None) | Err(_) => {
                return Some(FrameServerQuarantine {
                    child,
                    _permit: permit,
                });
            }
        }
    }
}

fn poll_frame_server_cleanup(state: &mut FrameServerState) -> bool {
    if state.server.is_some() {
        return false;
    }
    let child_reaped = match state.quarantine.as_mut() {
        Some(quarantine) => matches!(quarantine.child.try_wait(), Ok(Some(_))),
        None => true,
    };
    if child_reaped {
        drop(state.quarantine.take());
    }
    if state.quarantine.is_some() {
        return true;
    }
    if let Some(permit) = state.lifetime.as_ref().and_then(std::sync::Weak::upgrade) {
        drop(permit);
        return true;
    }
    state.lifetime = None;
    false
}

fn retire_frame_server(state: &mut FrameServerState) {
    if let Some(server) = state.server.take() {
        state.lifetime = Some(Arc::downgrade(&server.permit));
        state.quarantine = server.stop_bounded();
    }
}

fn run_frame_server(args: &[String]) -> Result<Vec<u8>> {
    run_frame_server_cancelable(args, &|| false)
}

fn run_frame_server_cancelable(args: &[String], cancelled: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "media.frame-server",
            "native frame request cancelled",
        ));
    }
    let helper = crate::movie::helper().ok_or_else(|| fail("macOS media helper unavailable"))?;
    run_frame_server_with_helper(
        args,
        &helper,
        FRAME_SERVER.get_or_init(|| Mutex::new(FrameServerState::default())),
        cancelled,
        EXACT_FRAME_SERVER_TIMEOUT,
    )
}

fn cleanup_pending_error() -> crate::Error {
    error(
        "MEDIA_CLEANUP_PENDING",
        "media.frame-server",
        "a prior native frame helper is still shutting down",
    )
}

fn run_frame_server_with_helper(
    args: &[String],
    helper: &Path,
    slot: &Mutex<FrameServerState>,
    cancelled: &dyn Fn() -> bool,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let started = Instant::now();
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "media.frame-server",
            "native frame request cancelled",
        ));
    }
    let path = args.get(1).ok_or_else(|| fail("Missing video path"))?;
    let (num, den) = args
        .get(2)
        .and_then(|v| v.parse::<i64>().ok())
        .zip(args.get(3).and_then(|v| v.parse::<i64>().ok()))
        .ok_or_else(|| fail("Invalid native video frame time"))?;
    let requested = Time::new(num, den)?;
    let output = args
        .get(4)
        .ok_or_else(|| fail("Missing frame output path"))?;
    let identity = gpu_source_cache_key(Path::new(path))?;
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "media.frame-server",
            "native frame request cancelled",
        ));
    }
    let operation = args.first().map(String::as_str).unwrap_or("");
    let request = native_frame_server_request(path, num, den, output, &identity, operation);
    let mut encoded = serde_json::to_vec(&request).map_err(fail)?;
    if encoded.len().saturating_add(1) > EXACT_FRAME_SERVER_LINE_LIMIT {
        return Err(error(
            "LIMIT_EXCEEDED",
            "media.frame-server",
            "native frame-server request exceeds line limit",
        ));
    }
    encoded.push(b'\n');

    let (mut state, was_poisoned) = loop {
        if cancelled() {
            return Err(error(
                "CANCELLED",
                "media.frame-server",
                "native frame request cancelled while waiting for the server",
            ));
        }
        if started.elapsed() >= timeout {
            return Err(error(
                "MEDIA_TIMEOUT",
                "media.frame-server",
                "timed out waiting for the native frame server lock",
            ));
        }
        match slot.try_lock() {
            Ok(state) => break (state, false),
            Err(std::sync::TryLockError::WouldBlock) => {
                thread::sleep(FRAME_SERVER_POLL_INTERVAL);
            }
            Err(std::sync::TryLockError::Poisoned(poisoned)) => {
                break (poisoned.into_inner(), true);
            }
        }
    };
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "media.frame-server",
            "native frame request cancelled",
        ));
    }
    if was_poisoned {
        // A panic may have interrupted an exchange. Retire its process and
        // retain the single permit until all of its owners have ended.
        slot.clear_poison();
        retire_frame_server(&mut state);
    }
    if poll_frame_server_cleanup(&mut state) {
        return Err(cleanup_pending_error());
    }
    let existing_server_state = state.server.as_ref().map(|server| {
        (
            server.reader_failed.load(Ordering::Acquire),
            server
                .responses
                .as_ref()
                .expect("frame-server response receiver is present")
                .try_recv(),
        )
    });
    if let Some((reader_failed, response)) = existing_server_state {
        if reader_failed {
            retire_frame_server(&mut state);
            return Err(error(
                "MEDIA_PROTOCOL_ERROR",
                "media.frame-server",
                "native frame-server stdout protocol failed",
            ));
        }
        match response {
            Ok(_) => {
                retire_frame_server(&mut state);
                return Err(error(
                    "MEDIA_PROTOCOL_ERROR",
                    "media.frame-server",
                    "native frame-server produced an unsolicited response",
                ));
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                retire_frame_server(&mut state);
                if poll_frame_server_cleanup(&mut state) {
                    return Err(cleanup_pending_error());
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    if state.server.is_none() {
        #[cfg(test)]
        let spawn_result = FrameServer::spawn(helper, state.writer_post_result_pause.take());
        #[cfg(not(test))]
        let spawn_result = FrameServer::spawn(helper);
        match spawn_result {
            Ok(server) => {
                #[cfg(test)]
                if let Some(witness) = state.successful_spawn_witness.as_ref() {
                    witness.fetch_add(1, Ordering::Release);
                }
                state.lifetime = Some(Arc::downgrade(&server.permit));
                state.server = Some(server);
            }
            Err(failure) => {
                state.lifetime = Some(failure.lifetime);
                state.quarantine = failure.quarantine.map(|quarantine| *quarantine);
                return Err(failure.error);
            }
        }
    }
    let response = match state
        .server
        .as_mut()
        .expect("frame server was initialized")
        .request(encoded, started, timeout, cancelled)
    {
        Ok(response) => response,
        Err(failure) => {
            retire_frame_server(&mut state);
            return Err(failure);
        }
    };
    let response: serde_json::Value = match serde_json::from_slice(&response) {
        Ok(response) => response,
        Err(failure) => {
            retire_frame_server(&mut state);
            return Err(error(
                "MEDIA_PROTOCOL_ERROR",
                "media.frame-server",
                &format!("malformed native frame-server JSON response: {failure}"),
            ));
        }
    };
    if let Some(message) = response.get("error").and_then(serde_json::Value::as_str) {
        retire_frame_server(&mut state);
        if message == "MEDIA_CHANGED_DURING_READ" {
            return Err(error(
                "MEDIA_CHANGED_DURING_READ",
                "media.frame-server",
                "source changed during sample-interval decode",
            ));
        }
        if message == "MEDIA_CLEANUP_PENDING" {
            return Err(cleanup_pending_error());
        }
        if matches!(message, "CANCELLED" | "MEDIA_TIMEOUT") {
            return Err(error(
                message,
                "media.frame-server",
                "native sample-interval operation ended with a terminal status",
            ));
        }
        return Err(fail(message));
    }
    let response = match if operation == "frame-yuv-interval" {
        validate_native_frame_interval_envelope(requested, response)
    } else {
        validate_native_frame_response(requested, response)
    } {
        Ok(response) => response,
        Err(failure) => {
            retire_frame_server(&mut state);
            return Err(failure);
        }
    };
    if cancelled() {
        retire_frame_server(&mut state);
        return Err(error(
            "CANCELLED",
            "media.frame-server",
            "native frame request cancelled",
        ));
    }
    serde_json::to_vec(&response).map_err(fail)
}

fn native_frame_server_request(
    path: &str,
    num: i64,
    den: i64,
    output: &str,
    identity: &str,
    operation: &str,
) -> serde_json::Value {
    let raw = operation == "frame-raw";
    let yuv = operation == "frame-yuv";
    let yuv_reuse = yuv && num >= 0 && Time::new(num, den).is_ok();
    let mut request = serde_json::json!({
        "path": path,
        "num": num,
        "den": den,
        "output": output,
        "identity": identity,
        "raw": raw,
        "yuv": yuv,
        "yuvReuse": yuv_reuse,
    });
    if operation == "frame-yuv-interval" {
        request["operation"] = serde_json::json!(operation);
    }
    request
}

fn validate_native_frame_response(
    requested: Time,
    response: serde_json::Value,
) -> Result<serde_json::Value> {
    let actual: Time = serde_json::from_value(response.get("pts").cloned().ok_or_else(|| {
        error(
            "INVALID_NATIVE_PTS",
            "media.frame.pts",
            "native frame omitted its actual PTS",
        )
    })?)
    .map_err(|error| crate::error("INVALID_NATIVE_PTS", "media.frame.pts", &error.to_string()))?;
    let actual = actual.validated().map_err(|error| {
        crate::error("INVALID_NATIVE_PTS", "media.frame.pts", &error.to_string())
    })?;
    if !same_rational_time(requested, actual) {
        return Err(error(
            "FRAME_SELECTION_MISMATCH",
            "media.frame.pts",
            &format!(
                "native decoder selected {}/{} for request {}/{}",
                actual.num, actual.den, requested.num, requested.den
            ),
        ));
    }
    Ok(response)
}

fn validate_native_frame_interval_envelope(
    requested: Time,
    response: serde_json::Value,
) -> Result<serde_json::Value> {
    if response
        .get("operation")
        .and_then(serde_json::Value::as_str)
        != Some("frame-yuv-interval")
        || response
            .get("eligible")
            .and_then(serde_json::Value::as_bool)
            .is_none()
    {
        return Err(error(
            "MEDIA_PROTOCOL_ERROR",
            "media.frame-server",
            "sample interval response envelope is missing its operation or eligibility witness",
        ));
    }
    let request_pts: Time =
        serde_json::from_value(response.get("requestPts").cloned().ok_or_else(|| {
            error(
                "MEDIA_PROTOCOL_ERROR",
                "media.frame-server",
                "sample interval request PTS echo is missing",
            )
        })?)
        .map_err(|_| {
            error(
                "MEDIA_PROTOCOL_ERROR",
                "media.frame-server",
                "sample interval request PTS echo is malformed",
            )
        })?;
    let normalized_request_pts = request_pts.validated().map_err(|_| {
        error(
            "MEDIA_PROTOCOL_ERROR",
            "media.frame-server",
            "sample interval request PTS echo is invalid",
        )
    })?;
    if request_pts != normalized_request_pts || request_pts != requested {
        return Err(error(
            "MEDIA_PROTOCOL_ERROR",
            "media.frame-server",
            "sample interval request PTS echo does not match the request",
        ));
    }
    Ok(response)
}

fn same_rational_time(left: Time, right: Time) -> bool {
    (left.num as i128) * (right.den as i128) == (right.num as i128) * (left.den as i128)
}

#[cfg(all(test, unix))]
mod frame_server_cancelable_transport_tests {
    // These tests launch independent fake helpers; serializing this process-heavy
    // module avoids scheduler-induced startup delays under the parallel suite.
    // Each fixture/state and its internal cancellation/deadline threads remain local.
    use super::{
        poll_frame_server_cleanup, run_frame_server_with_helper, terminate_frame_server_group,
        FrameServerQuarantine, FrameServerState, WriterPostResultPause,
    };
    use std::{
        fs,
        os::unix::{fs::PermissionsExt, process::CommandExt},
        path::{Path, PathBuf},
        process::{self, Command},
        sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            mpsc, Arc, Mutex,
        },
        thread,
        time::{Duration, Instant},
    };

    struct ReleaseWriterOnDrop(mpsc::SyncSender<()>);

    impl Drop for ReleaseWriterOnDrop {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
        }
    }

    struct Fixture {
        root: PathBuf,
        helper: PathBuf,
        source: PathBuf,
        output: PathBuf,
        starts: PathBuf,
    }

    impl Fixture {
        fn new(script_body: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "afs-frame-server-transport-{}-{}",
                process::id(),
                super::MEDIA_REQUEST.fetch_add(1, Ordering::Relaxed),
            ));
            fs::create_dir(&root).unwrap();
            let helper = root.join("fake-frame-server.sh");
            let source = root.join("source.mov");
            let output = root.join("frame.yuv");
            let starts = root.join("starts.log");
            fs::write(&source, b"fake source identity").unwrap();
            fs::write(&helper, format!("#!/bin/sh\n{script_body}\n")).unwrap();
            let mut permissions = fs::metadata(&helper).unwrap().permissions();
            permissions.set_mode(0o700);
            fs::set_permissions(&helper, permissions).unwrap();
            Self {
                root,
                helper,
                source,
                output,
                starts,
            }
        }

        fn args(&self) -> Vec<String> {
            vec![
                "frame-yuv".into(),
                self.source.display().to_string(),
                "1".into(),
                "24".into(),
                self.output.display().to_string(),
            ]
        }

        fn run(
            &self,
            helper: &Path,
            state: &Mutex<FrameServerState>,
            cancelled: &dyn Fn() -> bool,
            timeout: Duration,
        ) -> crate::Result<Vec<u8>> {
            run_frame_server_with_helper(&self.args(), helper, state, cancelled, timeout)
        }

        fn cleanup(self) {
            let root = self.root.clone();
            drop(self);
            fs::remove_dir_all(root).unwrap();
        }
    }

    fn valid_script(starts: &Path) -> String {
        format!(
            "printf 'started\\n' >> '{}'\nwhile IFS= read -r request; do\n  printf '{{\"pts\":{{\"num\":1,\"den\":24}}}}\\n'\ndone",
            starts.display()
        )
    }

    fn cleanup_state(state: &Mutex<FrameServerState>) {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut state = state.lock().unwrap();
        super::retire_frame_server(&mut state);
        while poll_frame_server_cleanup(&mut state) {
            assert!(
                Instant::now() < deadline,
                "frame-server cleanup did not release permit"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn new_state() -> Mutex<FrameServerState> {
        Mutex::new(FrameServerState::default())
    }

    #[test]
    fn valid_responses_reuse_one_persistent_helper() {
        let _runtime_test_guard = super::media_cache_test_guard();
        let fixture = Fixture::new("");
        let valid = Fixture::new(&valid_script(&fixture.starts));
        let state = new_state();
        let first = fixture
            .run(&valid.helper, &state, &|| false, Duration::from_secs(2))
            .unwrap();
        let second = fixture
            .run(&valid.helper, &state, &|| false, Duration::from_secs(2))
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&first).unwrap()["pts"]["num"],
            1
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&second).unwrap()["pts"]["den"],
            24
        );
        assert_eq!(
            fs::read_to_string(&fixture.starts).unwrap().lines().count(),
            1
        );
        cleanup_state(&state);
        fixture.cleanup();
        valid.cleanup();
    }

    #[test]
    fn hung_reply_observes_cancellation_and_bounded_cleanup() {
        let _runtime_test_guard = super::media_cache_test_guard();
        let fixture = Fixture::new("while IFS= read -r request; do sleep 30; done");
        let state = new_state();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_after = Arc::clone(&cancelled);
        let trigger = thread::spawn(move || {
            thread::sleep(Duration::from_millis(60));
            cancel_after.store(true, Ordering::Release);
        });
        let started = Instant::now();
        let result = fixture.run(
            &fixture.helper,
            &state,
            &|| cancelled.load(Ordering::Acquire),
            Duration::from_secs(2),
        );
        trigger.join().unwrap();
        assert_eq!(result.unwrap_err().code, "CANCELLED");
        assert!(started.elapsed() < Duration::from_secs(2));
        cleanup_state(&state);
        fixture.cleanup();
    }

    fn writer_completion_wait_returns_before_release(
        expected_code: &'static str,
        request_timeout: Duration,
    ) {
        let fixture = Fixture::new("");
        let valid = Fixture::new(&valid_script(&fixture.starts));
        let state = Arc::new(Mutex::new(FrameServerState::default()));
        let spawn_witness = Arc::new(AtomicUsize::new(0));
        let cancelled = Arc::new(AtomicBool::new(false));
        let (reached_sender, reached_receiver) = mpsc::sync_channel(1);
        let (observed_sender, observed_receiver) = mpsc::sync_channel(1);
        let (release_sender, release_receiver) = mpsc::sync_channel(1);
        let _release_on_drop = ReleaseWriterOnDrop(release_sender.clone());
        {
            let mut state = state.lock().unwrap();
            state.writer_post_result_pause = Some(Arc::new(WriterPostResultPause {
                reached: reached_sender,
                observed_by_request: observed_sender,
                release: Mutex::new(release_receiver),
            }));
            state.successful_spawn_witness = Some(Arc::clone(&spawn_witness));
        }

        let args = fixture.args();
        let helper = valid.helper.clone();
        let state_for_request = Arc::clone(&state);
        let cancelled_for_request = Arc::clone(&cancelled);
        let (result_sender, result_receiver) = mpsc::sync_channel(1);
        let request_thread = thread::spawn(move || {
            let result = run_frame_server_with_helper(
                &args,
                &helper,
                &state_for_request,
                &|| cancelled_for_request.load(Ordering::Acquire),
                request_timeout,
            );
            let _ = result_sender.send(result);
        });

        reached_receiver
            .recv_timeout(Duration::from_secs(1))
            .expect("writer must report after sending its completion result");
        observed_receiver
            .recv_timeout(Duration::from_secs(1))
            .expect("request must consume the writer result before waiting for thread completion");
        assert_eq!(
            spawn_witness.load(Ordering::Acquire),
            1,
            "FrameServer::spawn must have succeeded before the writer parks"
        );
        if expected_code == "CANCELLED" {
            cancelled.store(true, Ordering::Release);
        }
        let first_result = result_receiver.recv_timeout(request_timeout + Duration::from_secs(1));
        let returned_before_release = first_result.is_ok();
        let first_code = first_result
            .as_ref()
            .ok()
            .and_then(|result| result.as_ref().err())
            .map(|failure| failure.code.as_str());
        let spawns_before_release = spawn_witness.load(Ordering::Acquire);
        if !returned_before_release {
            let _ = release_sender.try_send(());
            let _ = request_thread.join();
            cleanup_state(&state);
            fixture.cleanup();
            valid.cleanup();
            panic!("request did not return {expected_code} before writer release");
        }

        let replacement_before_release =
            fixture.run(&valid.helper, &state, &|| false, Duration::from_secs(1));
        let spawns_after_refusal = spawn_witness.load(Ordering::Acquire);

        let _ = release_sender.try_send(());
        let _ = request_thread.join();
        assert!(
            returned_before_release,
            "request outcome must arrive before writer release"
        );
        assert_eq!(first_code, Some(expected_code));
        assert_eq!(spawns_before_release, 1);
        assert_eq!(
            replacement_before_release.unwrap_err().code,
            "MEDIA_CLEANUP_PENDING"
        );
        assert_eq!(
            spawns_after_refusal, 1,
            "a replacement helper must not spawn while the writer owns its permit"
        );

        let deadline = Instant::now() + Duration::from_secs(2);
        // This recovery roundtrip exercises permit reuse, not helper startup latency.
        let replacement = loop {
            match fixture.run(
                &valid.helper,
                &state,
                &|| false,
                super::EXACT_FRAME_SERVER_TIMEOUT,
            ) {
                Ok(response) => break response,
                Err(failure) if failure.code == "MEDIA_CLEANUP_PENDING" => {
                    assert!(
                        Instant::now() < deadline,
                        "writer permit did not release after worker exit"
                    );
                    thread::sleep(Duration::from_millis(5));
                }
                Err(failure) => panic!("replacement helper failed after release: {failure}"),
            }
        };
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&replacement).unwrap()["pts"]["num"],
            1
        );
        assert_eq!(
            spawn_witness.load(Ordering::Acquire),
            2,
            "replacement helper should spawn only after the parked worker releases its permit"
        );
        cleanup_state(&state);
        fixture.cleanup();
        valid.cleanup();
    }

    #[test]
    fn writer_completion_wait_is_cancellable_and_keeps_permit_until_worker_exits() {
        let _runtime_test_guard = super::media_cache_test_guard();
        writer_completion_wait_returns_before_release("CANCELLED", Duration::from_secs(2));
    }

    #[test]
    fn writer_completion_wait_observes_deadline_and_keeps_permit_until_worker_exits() {
        let _runtime_test_guard = super::media_cache_test_guard();
        writer_completion_wait_returns_before_release("MEDIA_TIMEOUT", Duration::from_secs(3));
    }

    #[test]
    fn hung_reply_observes_deadline_and_bounded_cleanup() {
        let _runtime_test_guard = super::media_cache_test_guard();
        let fixture = Fixture::new("while IFS= read -r request; do sleep 30; done");
        let state = new_state();
        let started = Instant::now();
        let result = fixture.run(
            &fixture.helper,
            &state,
            &|| false,
            Duration::from_millis(80),
        );
        assert_eq!(result.unwrap_err().code, "MEDIA_TIMEOUT");
        assert!(started.elapsed() < Duration::from_secs(2));
        cleanup_state(&state);
        fixture.cleanup();
    }

    #[test]
    fn oversized_reply_is_bounded_and_server_is_reset() {
        let _runtime_test_guard = super::media_cache_test_guard();
        let fixture = Fixture::new(
            "while IFS= read -r request; do awk 'BEGIN { for (i=0; i<17000; i++) printf \"x\"; printf \"\\n\" }'; done",
        );
        let state = new_state();
        assert!(fixture
            .run(&fixture.helper, &state, &|| false, Duration::from_secs(2))
            .is_err());
        cleanup_state(&state);
        fixture.cleanup();
    }

    #[test]
    fn oversized_request_is_refused_before_helper_spawn() {
        let _runtime_test_guard = super::media_cache_test_guard();
        let fixture = Fixture::new("");
        let valid = Fixture::new(&valid_script(&fixture.starts));
        let mut args = fixture.args();
        args[4] = "o".repeat(16 * 1024);
        let state = new_state();
        let result = run_frame_server_with_helper(
            &args,
            &valid.helper,
            &state,
            &|| false,
            Duration::from_secs(2),
        );
        assert_eq!(result.unwrap_err().code, "LIMIT_EXCEEDED");
        assert!(
            !fixture.starts.exists(),
            "oversized request must not spawn helper"
        );
        cleanup_state(&state);
        fixture.cleanup();
        valid.cleanup();
    }

    #[test]
    fn eof_and_malformed_reply_reset_server() {
        let _runtime_test_guard = super::media_cache_test_guard();
        for script in [
            "while IFS= read -r request; do exit 0; done",
            "while IFS= read -r request; do printf 'not-json\\n'; done",
        ] {
            let fixture = Fixture::new(script);
            let state = new_state();
            assert!(fixture
                .run(&fixture.helper, &state, &|| false, Duration::from_secs(2))
                .is_err());
            cleanup_state(&state);
            fixture.cleanup();
        }
    }

    #[test]
    fn wrong_and_missing_pts_reset_before_a_fresh_helper() {
        let _runtime_test_guard = super::media_cache_test_guard();
        let fixture = Fixture::new("");
        let wrong = Fixture::new(
            "while IFS= read -r request; do printf '{\"pts\":{\"num\":2,\"den\":24}}\\n'; done",
        );
        let missing =
            Fixture::new("while IFS= read -r request; do printf '{\"width\":1}\\n'; done");
        let valid = Fixture::new(&valid_script(&fixture.starts));
        let state = new_state();
        assert_eq!(
            fixture
                .run(&wrong.helper, &state, &|| false, Duration::from_secs(2))
                .unwrap_err()
                .code,
            "FRAME_SELECTION_MISMATCH"
        );
        cleanup_state(&state);
        assert_eq!(
            fixture
                .run(&missing.helper, &state, &|| false, Duration::from_secs(2))
                .unwrap_err()
                .code,
            "INVALID_NATIVE_PTS"
        );
        cleanup_state(&state);
        assert!(fixture
            .run(&valid.helper, &state, &|| false, Duration::from_secs(2))
            .is_ok());
        cleanup_state(&state);
        fixture.cleanup();
        wrong.cleanup();
        missing.cleanup();
        valid.cleanup();
    }

    #[test]
    fn closed_child_stdin_covers_request_write_failure() {
        let _runtime_test_guard = super::media_cache_test_guard();
        let fixture = Fixture::new("exec 0<&-; sleep 30");
        let state = new_state();
        assert!(fixture
            .run(&fixture.helper, &state, &|| false, Duration::from_secs(2))
            .is_err());
        cleanup_state(&state);
        fixture.cleanup();
    }

    #[test]
    fn cancellation_is_observed_before_releasing_server_lock() {
        let _runtime_test_guard = super::media_cache_test_guard();
        let fixture = Fixture::new("");
        let valid = Fixture::new(&valid_script(&fixture.starts));
        let state = Arc::new(Mutex::new(FrameServerState::default()));
        let held = state.lock().unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let state_for_thread = Arc::clone(&state);
        let cancelled_for_thread = Arc::clone(&cancelled);
        let args = fixture.args();
        let helper = valid.helper.clone();
        let (sender, receiver) = mpsc::sync_channel(1);
        let waiter = thread::spawn(move || {
            let result = run_frame_server_with_helper(
                &args,
                &helper,
                &state_for_thread,
                &|| cancelled_for_thread.load(Ordering::Acquire),
                Duration::from_secs(2),
            );
            let _ = sender.send(result);
        });
        thread::sleep(Duration::from_millis(40));
        cancelled.store(true, Ordering::Release);
        let returned_while_locked = matches!(
            receiver.recv_timeout(Duration::from_millis(500)),
            Ok(Err(ref failure)) if failure.code == "CANCELLED"
        );
        drop(held);
        waiter.join().unwrap();
        assert!(
            returned_while_locked,
            "cancel must complete before lock release"
        );
        cleanup_state(&state);
        fixture.cleanup();
        valid.cleanup();
    }

    #[test]
    fn retained_pipe_owners_block_new_helper_until_all_owners_drop() {
        let _runtime_test_guard = super::media_cache_test_guard();
        let fixture = Fixture::new("");
        let valid = Fixture::new(&valid_script(&fixture.starts));
        let state = new_state();
        let permit = Arc::new(());
        let reader_owner = Arc::clone(&permit);
        let writer_owner = Arc::clone(&permit);
        state.lock().unwrap().lifetime = Some(Arc::downgrade(&permit));
        drop(permit);

        assert_eq!(
            fixture
                .run(&valid.helper, &state, &|| false, Duration::from_secs(2))
                .unwrap_err()
                .code,
            "MEDIA_CLEANUP_PENDING"
        );
        assert!(
            !fixture.starts.exists(),
            "must not spawn while old pipe owners live"
        );
        drop(reader_owner);
        assert_eq!(
            fixture
                .run(&valid.helper, &state, &|| false, Duration::from_secs(2))
                .unwrap_err()
                .code,
            "MEDIA_CLEANUP_PENDING"
        );
        assert!(!fixture.starts.exists());
        drop(writer_owner);
        assert!(fixture
            .run(&valid.helper, &state, &|| false, Duration::from_secs(2))
            .is_ok());
        cleanup_state(&state);
        fixture.cleanup();
        valid.cleanup();
    }

    #[test]
    fn quarantined_child_and_worker_hold_the_single_helper_permit() {
        let _runtime_test_guard = super::media_cache_test_guard();
        let fixture = Fixture::new("");
        let valid = Fixture::new(&valid_script(&fixture.starts));
        let state = new_state();
        let permit = Arc::new(());
        let worker_owner = Arc::clone(&permit);
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 30"]);
        command.process_group(0);
        let mut child = command.spawn().unwrap();
        terminate_frame_server_group(&mut child);
        {
            let mut state = state.lock().unwrap();
            state.lifetime = Some(Arc::downgrade(&permit));
            state.quarantine = Some(FrameServerQuarantine {
                child,
                _permit: Arc::clone(&permit),
            });
        }
        drop(permit);
        assert_eq!(
            fixture
                .run(&valid.helper, &state, &|| false, Duration::from_secs(2))
                .unwrap_err()
                .code,
            "MEDIA_CLEANUP_PENDING"
        );
        assert!(
            !fixture.starts.exists(),
            "quarantined child forbids another spawn"
        );
        drop(worker_owner);
        cleanup_state(&state);
        assert!(fixture
            .run(&valid.helper, &state, &|| false, Duration::from_secs(2))
            .is_ok());
        cleanup_state(&state);
        fixture.cleanup();
        valid.cleanup();
    }
}

fn helper_lacks_exact_pts_operation(failure: &crate::Error) -> bool {
    failure.code == "MEDIA_ERROR" && failure.message.trim() == "Unknown operation"
}

fn exact_pts_metadata_selected(
    metadata: &serde_json::Value,
    requested: Time,
    allow_legacy_response: bool,
) -> Result<bool> {
    let pts: Time = serde_json::from_value(metadata.get("pts").cloned().ok_or_else(|| {
        error(
            "INVALID_NATIVE_PTS",
            "media.frame.pts",
            "native frame omitted its actual PTS",
        )
    })?)
    .map_err(|failure| {
        error(
            "INVALID_NATIVE_PTS",
            "media.frame.pts",
            &failure.to_string(),
        )
    })?;
    let pts = pts.validated().map_err(|failure| {
        error(
            "INVALID_NATIVE_PTS",
            "media.frame.pts",
            &failure.to_string(),
        )
    })?;
    match metadata.get("status").and_then(serde_json::Value::as_str) {
        Some("pts-mismatch") => {
            let echoed: Time =
                serde_json::from_value(metadata.get("requested").cloned().ok_or_else(|| {
                    fail("Native exact-PTS response omitted the requested timestamp")
                })?)
                .map_err(fail)?;
            if !same_rational_time(echoed.validated()?, requested)
                || same_rational_time(pts, requested)
            {
                return Err(fail(
                    "Native exact-PTS helper returned an inconsistent mismatch response",
                ));
            }
            Ok(false)
        }
        Some("exact") => {
            if !same_rational_time(pts, requested) {
                return Err(fail(
                    "Native exact-PTS helper marked a non-exact sample as exact",
                ));
            }
            Ok(true)
        }
        None if allow_legacy_response => Ok(same_rational_time(pts, requested)),
        None => Err(fail("Exact-PTS helper omitted its response status")),
        Some(_) => Err(fail("Native exact-PTS helper returned an unknown status")),
    }
}

fn exact_frame_with_legacy_retry<T>(
    exact: Result<T>,
    legacy: impl FnOnce() -> Result<T>,
) -> Result<(T, bool)> {
    match exact {
        Ok(value) => Ok((value, false)),
        Err(failure) if helper_lacks_exact_pts_operation(&failure) => {
            legacy().map(|value| (value, true))
        }
        Err(failure) => Err(failure),
    }
}

fn terminal_video_decode_error(failure: &crate::Error) -> bool {
    matches!(
        failure.code.as_str(),
        "CANCELLED"
            | "MEDIA_TIMEOUT"
            | "MEDIA_CLEANUP_PENDING"
            | "SCRATCH_DISK_UNAVAILABLE"
            | "MEDIA_CHANGED_DURING_DECODE"
            | "MEDIA_CHANGED_DURING_READ"
    )
}

fn guard_native_video_fallback<T>(
    native: Result<T>,
    cancelled: bool,
    source_identity: impl FnOnce() -> Result<()>,
) -> Result<T> {
    if cancelled {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    match native {
        Err(failure) if terminal_video_decode_error(&failure) => Err(failure),
        Err(failure) => match source_identity() {
            Err(changed) => Err(changed),
            Ok(()) => Err(failure),
        },
        Ok(frame) => source_identity().map(|()| frame),
    }
}

fn with_single_fallback<T>(native: Result<T>, fallback: impl FnOnce() -> Result<T>) -> Result<T> {
    match native {
        Ok(value) => Ok(value),
        Err(native_error) => {
            #[cfg(test)]
            eprintln!("native video decode rejected; trying explicit raw fallback: {native_error}");
            fallback().map_err(|fallback_error| {
                fail(format!(
                    "raw video decode failed ({native_error}); FFmpeg fallback failed ({fallback_error})"
                ))
            })
        }
    }
}

fn with_gpu_video_fallback<T>(
    native: Result<T>,
    fallback: impl FnOnce() -> Result<T>,
) -> Result<T> {
    match native {
        Ok(value) => Ok(value),
        Err(native_error) if terminal_video_decode_error(&native_error) => Err(native_error),
        Err(native_error) => {
            #[cfg(test)]
            eprintln!(
                "native GPU video decode rejected; trying explicit raw fallback: {native_error}"
            );
            fallback().map_err(|fallback_error| {
                if terminal_video_decode_error(&fallback_error) {
                    // A superseded request (or invalidated source) is not a
                    // format error simply because it took the fallback path.
                    return fallback_error;
                }
                fail(format!(
                    "raw video decode failed ({native_error}); FFmpeg fallback failed ({fallback_error})"
                ))
            })
        }
    }
}

fn decode_video_raw(path: &Path, time: Time) -> Result<Raster> {
    let token = format!(
        "aetherflow-frame-{}-{}-{}",
        std::process::id(),
        MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let scratch_dir = crate::media_scratch::directory(16 * 1024 * 1024)?;
    let raw_path = scratch_dir.join(format!("{token}.rgba"));
    let args = vec![
        "frame-raw".into(),
        path.display().to_string(),
        time.num.to_string(),
        time.den.to_string(),
        raw_path.display().to_string(),
    ];
    let native = run_frame_server(&args).and_then(|metadata| {
        let metadata: serde_json::Value = serde_json::from_slice(&metadata).map_err(fail)?;
        let width = metadata["width"]
            .as_u64()
            .ok_or_else(|| fail("Native frame width is missing"))? as u32;
        let height = metadata["height"]
            .as_u64()
            .ok_or_else(|| fail("Native frame height is missing"))? as u32;
        if width == 0 || height == 0 || width > 1920 || height > 1080 {
            return Err(fail("Native frame has invalid dimensions"));
        }
        let expected = width as usize * height as usize * 4;
        let mut rgba = std::fs::read(&raw_path).map_err(fail)?;
        if rgba.len() != expected {
            return Err(fail("Native frame pixel data is incomplete"));
        }
        if metadata["pixelFormat"].as_str() == Some("bgra") {
            for pixel in rgba.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
        }
        // The CoreGraphics bitmap is premultiplied RGBA; the renderer consumes
        // straight alpha, matching the existing PNG/ImageIO decode path. The
        // sequential AVAssetReader path reports premultiplied BGRA and is first
        // reordered to RGBA above.
        for pixel in rgba.chunks_exact_mut(4) {
            let alpha = pixel[3] as u32;
            if alpha > 0 && alpha < 255 {
                for channel in &mut pixel[..3] {
                    *channel = ((*channel as u32 * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
        Ok(Raster {
            width,
            height,
            rgba,
            linear: None,
        })
    });
    let _ = std::fs::remove_file(&raw_path);
    let png_path = scratch_dir.join(format!("{token}.png"));
    let source_path = args.get(1).map(String::as_str).unwrap_or("");
    with_single_fallback(native, || {
        let fallback =
            fallback_frame(source_path, time, &png_path).and_then(|_| image_raster(&png_path));
        let _ = std::fs::remove_file(&png_path);
        fallback
    })
}

#[cfg(test)]
mod frame_selection_policy_tests {
    use super::{
        exact_frame_with_legacy_retry, exact_pts_metadata_selected, guard_native_video_fallback,
        helper_lacks_exact_pts_operation, native_frame_server_request, same_rational_time,
        validate_native_frame_interval_envelope, validate_native_frame_response,
        with_gpu_video_fallback, with_single_fallback, Time,
    };
    use crate::{error, Result};
    use std::cell::Cell;

    #[test]
    fn production_frame_server_enables_yuv_reuse_only_for_valid_yuv_requests() {
        let yuv =
            native_frame_server_request("movie.mov", 3, 24, "/tmp/frame.yuv", "id", "frame-yuv");
        assert_eq!(yuv["raw"], false);
        assert_eq!(yuv["yuv"], true);
        assert_eq!(yuv["yuvReuse"], true);

        for (operation, num, den) in [
            ("frame-raw", 3, 24),
            ("frame-png", 3, 24),
            ("frame-yuv-extra", 3, 24),
            ("frame-yuv", -1, 24),
            ("frame-yuv", 3, 0),
        ] {
            let request = native_frame_server_request(
                "movie.mov",
                num,
                den,
                "/tmp/frame.bin",
                "id",
                operation,
            );
            assert_eq!(
                request["yuvReuse"], false,
                "operation={operation}, time={num}/{den}"
            );
        }
    }

    #[test]
    fn sample_interval_operation_adds_only_its_new_selector_field() {
        let legacy = native_frame_server_request(
            "movie.mov",
            3,
            24,
            "/tmp/frame.yuv",
            "source-id",
            "frame-yuv",
        );
        assert!(legacy.get("operation").is_none());
        assert_eq!(legacy["yuv"], true);
        assert_eq!(legacy["yuvReuse"], true);
        let interval = native_frame_server_request(
            "movie.mov",
            3,
            24,
            "/tmp/frame.yuv",
            "source-id",
            "frame-yuv-interval",
        );
        assert_eq!(interval["operation"], "frame-yuv-interval");
        assert_eq!(interval["raw"], false);
        assert_eq!(interval["yuv"], false);
        assert_eq!(interval["yuvReuse"], false);
    }

    #[test]
    fn interval_transport_envelope_accepts_lower_source_pts_echoed_to_original_request() {
        let requested = Time::new(1, 24).unwrap();
        let response = serde_json::json!({
            "operation": "frame-yuv-interval",
            "eligible": true,
            "requestPts": {"num": 1, "den": 24},
            "pts": {"num": 1, "den": 30}
        });
        assert!(validate_native_frame_interval_envelope(requested, response).is_ok());
        let wrong_echo = serde_json::json!({
            "operation": "frame-yuv-interval",
            "eligible": true,
            "requestPts": {"num": 1, "den": 30},
            "pts": {"num": 1, "den": 30}
        });
        assert_eq!(
            validate_native_frame_interval_envelope(requested, wrong_echo)
                .unwrap_err()
                .code,
            "MEDIA_PROTOCOL_ERROR"
        );
        let missing_selector = serde_json::json!({
            "eligible": true,
            "requestPts": {"num": 1, "den": 24}
        });
        assert_eq!(
            validate_native_frame_interval_envelope(requested, missing_selector)
                .unwrap_err()
                .code,
            "MEDIA_PROTOCOL_ERROR"
        );
    }

    #[test]
    fn native_pts_is_accepted_only_when_rationally_exact() {
        let cases = [
            // Request, native PTS, exact-match accepted.
            (0, 1, 0, 600, true),
            (25081, 600, 50162, 1200, true), // equivalent representations
            (251, 6, 25081, 600, false),     // between-frame request selects a neighbor
            (50202, 600, 50201, 600, false), // after final known frame: no invented clamp
        ];
        for (request_num, request_den, pts_num, pts_den, expected) in cases {
            let request = Time::new(request_num, request_den).unwrap();
            let pts = Time::new(pts_num, pts_den).unwrap();
            assert_eq!(same_rational_time(request, pts), expected);
        }
    }

    #[test]
    fn native_mismatch_has_a_distinct_ffmpeg_fallback_decision() {
        let request = Time::new(41_800, 1_000).unwrap();
        let prior = Time::new(24_961, 600).unwrap();
        assert!(!same_rational_time(request, prior));
        let exact = Time::new(25_081, 600).unwrap();
        let response = serde_json::json!({"pts":{"num":exact.num,"den":exact.den}});
        assert_eq!(
            validate_native_frame_response(exact, response.clone()).unwrap(),
            response
        );
        let err = validate_native_frame_response(request, response).unwrap_err();
        assert_eq!(err.code, "FRAME_SELECTION_MISMATCH");
    }

    #[test]
    fn malformed_native_pts_fails_closed() {
        let request = Time::new(0, 1).unwrap();
        for response in [
            serde_json::json!({}),
            serde_json::json!({"pts":{"num":0,"den":0}}),
            serde_json::json!({"pts":{"num":"zero","den":1}}),
        ] {
            assert_eq!(
                validate_native_frame_response(request, response)
                    .unwrap_err()
                    .code,
                "INVALID_NATIVE_PTS"
            );
        }
        assert!(Time::new(0, 0).is_err());
    }

    #[test]
    fn exact_pts_legacy_retry_is_limited_to_unknown_operation() {
        assert!(helper_lacks_exact_pts_operation(&error(
            "MEDIA_ERROR",
            "source",
            "Unknown operation\n"
        )));
        for failure in [
            error("MEDIA_ERROR", "source", "Cannot Decode"),
            error("CANCELLED", "media.helper", "cancelled"),
            error(
                "MEDIA_ERROR",
                "source",
                "Unknown operation with extra detail",
            ),
        ] {
            assert!(!helper_lacks_exact_pts_operation(&failure));
        }
    }

    #[test]
    fn exact_pts_response_accepts_new_and_legacy_exact_metadata_only() {
        let requested = Time::new(1, 24).unwrap();
        let exact = serde_json::json!({"status":"exact", "pts":{"num":1,"den":24}});
        let legacy = serde_json::json!({"pts":{"num":2,"den":48}});
        let mismatch = serde_json::json!({
            "status":"pts-mismatch", "requested":{"num":1,"den":24}, "pts":{"num":1,"den":30}
        });
        assert!(exact_pts_metadata_selected(&exact, requested, false).unwrap());
        assert!(exact_pts_metadata_selected(&legacy, requested, true).unwrap());
        assert!(!exact_pts_metadata_selected(&mismatch, requested, false).unwrap());
        for malformed in [
            serde_json::json!({"status":"exact", "pts":{"num":1,"den":30}}),
            serde_json::json!({"status":"pts-mismatch", "requested":{"num":1,"den":30}, "pts":{"num":1,"den":30}}),
            serde_json::json!({"status":"new-status", "pts":{"num":1,"den":24}}),
            serde_json::json!({"status":"pts-mismatch", "pts":{"num":1,"den":30}}),
            serde_json::json!({"pts":{"num":1,"den":0}}),
        ] {
            assert!(
                exact_pts_metadata_selected(&malformed, requested, false).is_err(),
                "{malformed}"
            );
        }
        assert!(exact_pts_metadata_selected(&legacy, requested, false).is_err());
    }

    #[test]
    fn exact_pts_retries_only_unknown_operation_and_never_retries_cancellation() {
        let retries = Cell::new(0);
        let unknown: Result<&str> = Err(error("MEDIA_ERROR", "source", "Unknown operation"));
        let accepted = exact_frame_with_legacy_retry(unknown, || {
            retries.set(retries.get() + 1);
            Ok("legacy-frame")
        })
        .unwrap();
        assert_eq!(accepted, ("legacy-frame", true));
        assert_eq!(retries.get(), 1);

        let cancelled: Result<&str> = Err(error("CANCELLED", "media.helper", "cancelled"));
        let failure = exact_frame_with_legacy_retry(cancelled, || {
            retries.set(retries.get() + 1);
            Ok("must-not-run")
        })
        .unwrap_err();
        assert_eq!(failure.code, "CANCELLED");
        assert_eq!(retries.get(), 1);

        let helper_failure: Result<&str> = Err(error("MEDIA_ERROR", "source", "Cannot Decode"));
        assert!(exact_frame_with_legacy_retry(helper_failure, || {
            retries.set(retries.get() + 1);
            Ok("must-not-run")
        })
        .is_err());
        assert_eq!(retries.get(), 1);
    }

    #[test]
    fn raw_decode_uses_one_native_attempt_then_one_ffmpeg_fallback() {
        let native_attempts = Cell::new(0);
        let fallback_attempts = Cell::new(0);
        let native: Result<&str> = {
            native_attempts.set(native_attempts.get() + 1);
            Err(error("FRAME_SELECTION_MISMATCH", "pts", "not exact"))
        };
        let result = with_single_fallback(native, || {
            fallback_attempts.set(fallback_attempts.get() + 1);
            Ok("ffmpeg-frame")
        });
        assert_eq!(result.unwrap(), "ffmpeg-frame");
        assert_eq!(native_attempts.get(), 1);
        assert_eq!(fallback_attempts.get(), 1);
    }

    #[test]
    fn successful_native_frame_does_not_run_fallback() {
        let fallback_attempts = Cell::new(0);
        let native: Result<&str> = Ok("native-frame");
        let result = with_single_fallback(native, || {
            fallback_attempts.set(fallback_attempts.get() + 1);
            Ok("ffmpeg-frame")
        });
        assert_eq!(result.unwrap(), "native-frame");
        assert_eq!(fallback_attempts.get(), 0);
    }

    #[test]
    fn generic_native_failure_keeps_the_single_fallback_path() {
        let fallback_attempts = Cell::new(0);
        let native: Result<&str> = Err(error("NATIVE_DECODE", "frame", "decoder unavailable"));
        let result = with_single_fallback(native, || {
            fallback_attempts.set(fallback_attempts.get() + 1);
            Ok("fallback")
        });
        assert_eq!(result.unwrap(), "fallback");
        assert_eq!(fallback_attempts.get(), 1);
    }

    #[test]
    fn gpu_video_terminal_transport_and_source_errors_never_start_ffmpeg_fallback() {
        let mut fallback_attempts = 0;
        for code in [
            "CANCELLED",
            "MEDIA_TIMEOUT",
            "MEDIA_CLEANUP_PENDING",
            "MEDIA_CHANGED_DURING_DECODE",
            "MEDIA_CHANGED_DURING_READ",
        ] {
            let result = with_gpu_video_fallback(
                Err(error(code, "media.video", "terminal native failure")),
                || {
                    fallback_attempts += 1;
                    Ok::<_, crate::Error>("must-not-run")
                },
            );
            assert_eq!(result.unwrap_err().code, code);
        }
        assert_eq!(fallback_attempts, 0);

        let source_changed = guard_native_video_fallback(
            Err(error("NATIVE_DECODE", "media.video", "helper failed")),
            false,
            || {
                Err(error(
                    "MEDIA_CHANGED_DURING_DECODE",
                    "media.video",
                    "source changed before fallback",
                ))
            },
        );
        let result = with_gpu_video_fallback(source_changed, || {
            fallback_attempts += 1;
            Ok::<_, crate::Error>("must-not-run")
        });
        assert_eq!(result.unwrap_err().code, "MEDIA_CHANGED_DURING_DECODE");
        assert_eq!(fallback_attempts, 0);

        let cancelled = guard_native_video_fallback(
            Err(error("NATIVE_DECODE", "media.video", "helper failed")),
            true,
            || Ok(()),
        );
        let result = with_gpu_video_fallback(cancelled, || {
            fallback_attempts += 1;
            Ok::<_, crate::Error>("must-not-run")
        });
        assert_eq!(result.unwrap_err().code, "CANCELLED");
        assert_eq!(fallback_attempts, 0);
    }

    #[test]
    fn fallback_failure_keeps_native_and_fallback_diagnostics() {
        let native: Result<()> = Err(error("NATIVE", "pts", "frame selection mismatch"));
        let err = with_single_fallback(native, || Err(error("FFMPEG", "frame", "decode failed")))
            .unwrap_err();
        assert!(err.message.contains("frame selection mismatch"));
        assert!(err.message.contains("decode failed"));
    }
}

#[cfg(test)]
pub(crate) mod gpu_video_source_tests {
    use super::*;
    use crate::gpu_media::{AlphaMode, ChannelOrder, DecodedRaster};

    pub(crate) struct GeneratedVideoFixture {
        pub(crate) raw: PathBuf,
        pub(crate) video: PathBuf,
    }

    impl Drop for GeneratedVideoFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.raw);
            let _ = std::fs::remove_file(&self.video);
        }
    }

    pub(crate) fn generated_linear_rgb24_fixture() -> Result<GeneratedVideoFixture> {
        let id = MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stem = format!("aetherflow-linear-rgb24-{}-{id}", std::process::id());
        let root = std::env::temp_dir();
        let raw = root.join(format!("{stem}.rgb"));
        let intermediate = root.join(format!("{stem}-tagged.mov"));
        let video = root.join(format!("{stem}-remux.mov"));
        let samples = [16u8, 64, 128, 96, 32, 224, 180, 144, 48, 240, 200, 80];
        std::fs::write(&raw, samples).map_err(|error| {
            crate::error(
                "IO",
                "gpu-media.video-test",
                &format!("write packed RGB fixture: {error}"),
            )
        })?;
        let encode = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-nostats",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pixel_format",
                "rgb24",
                "-video_size",
                "2x2",
                "-framerate",
                "1",
                "-i",
            ])
            .arg(&raw)
            .args([
                "-frames:v",
                "1",
                "-c:v",
                "png",
                "-pix_fmt",
                "rgb24",
                "-color_range",
                "pc",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "linear",
                "-movflags",
                "+write_colr",
            ])
            .arg(&intermediate)
            .output()
            .map_err(|error| {
                crate::error(
                    "FFMPEG",
                    "gpu-media.video-test",
                    &format!("launch packed RGB fixture encoder: {error}"),
                )
            })?;
        if !encode.status.success() {
            let _ = std::fs::remove_file(&intermediate);
            return Err(crate::error(
                "FFMPEG",
                "gpu-media.video-test",
                &String::from_utf8_lossy(&encode.stderr),
            ));
        }
        let remux = Command::new("ffmpeg")
            .args(["-hide_banner", "-nostats", "-loglevel", "error", "-i"])
            .arg(&intermediate)
            .args([
                "-map",
                "0:v:0",
                "-c:v",
                "copy",
                "-color_range",
                "pc",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "linear",
                "-movflags",
                "+write_colr",
            ])
            .arg(&video)
            .output();
        let _ = std::fs::remove_file(&intermediate);
        let remux = remux.map_err(|error| {
            crate::error(
                "FFMPEG",
                "gpu-media.video-test",
                &format!("launch packed RGB fixture metadata remux: {error}"),
            )
        })?;
        if !remux.status.success() {
            let _ = std::fs::remove_file(&video);
            return Err(crate::error(
                "FFMPEG",
                "gpu-media.video-test",
                &String::from_utf8_lossy(&remux.stderr),
            ));
        }
        Ok(GeneratedVideoFixture { raw, video })
    }

    pub(crate) fn generated_yuv420p10_fixture() -> Result<GeneratedVideoFixture> {
        generated_yuv420p10_fixture_with_extremes(false)
    }

    pub(crate) fn generated_yuv420p10_extreme_fixture() -> Result<GeneratedVideoFixture> {
        generated_yuv420p10_fixture_with_extremes(true)
    }

    fn generated_yuv420p12_fixture() -> Result<GeneratedVideoFixture> {
        generated_yuv420p_depth_fixture(12, false)
    }

    fn generated_yuv420p16_fixture() -> Result<GeneratedVideoFixture> {
        generated_yuv420p_depth_fixture(16, false)
    }

    fn generated_yuv420p16_extreme_fixture() -> Result<GeneratedVideoFixture> {
        generated_yuv420p_depth_fixture(16, true)
    }

    fn generated_yuv420p_depth_fixture(
        sample_bits: u8,
        high_contrast: bool,
    ) -> Result<GeneratedVideoFixture> {
        if !matches!(sample_bits, 12 | 16) {
            return Err(crate::error(
                "INVALID_VALUE",
                "gpu-media.video-test",
                "fixture depth must be 12 or 16 bits",
            ));
        }
        let id = MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stem = format!(
            "aetherflow-yuv420p{sample_bits}-{}-{id}",
            std::process::id()
        );
        let root = std::env::temp_dir();
        let raw = root.join(format!("{stem}.yuv"));
        let video = root.join(format!("{stem}.mkv"));
        let width = 64usize;
        let height = 48usize;
        let chroma_width = width / 2;
        let chroma_height = height / 2;
        let mut bytes = Vec::with_capacity(width * height * 3 * 2 / 2);
        let legal_shift = u32::from(sample_bits - 8);
        let y_min = (16_u32 << legal_shift) as u16;
        let y_max = (235_u32 << legal_shift) as u16;
        let c_min = (16_u32 << legal_shift) as u16;
        let c_max = (240_u32 << legal_shift) as u16;
        let y_span = u32::from(y_max - y_min) + 1;
        let c_span = u32::from(c_max - c_min) + 1;
        for y in 0..height {
            for x in 0..width {
                let code = if high_contrast {
                    if (x + y) % 2 == 0 {
                        y_min
                    } else {
                        y_max
                    }
                } else {
                    y_min + ((x * 173 + y * 269) as u32 % y_span) as u16
                };
                bytes.extend_from_slice(&code.to_le_bytes());
            }
        }
        for y in 0..chroma_height {
            for x in 0..chroma_width {
                let code = if high_contrast {
                    if (x + y) % 2 == 0 {
                        c_min
                    } else {
                        c_max
                    }
                } else {
                    c_min + ((x * 379 + y * 521 + 173) as u32 % c_span) as u16
                };
                bytes.extend_from_slice(&code.to_le_bytes());
            }
        }
        for y in 0..chroma_height {
            for x in 0..chroma_width {
                let code = if high_contrast {
                    if (x + y) % 2 == 0 {
                        c_max
                    } else {
                        c_min
                    }
                } else {
                    c_min + ((x * 617 + y * 283 + 947) as u32 % c_span) as u16
                };
                bytes.extend_from_slice(&code.to_le_bytes());
            }
        }
        std::fs::write(&raw, bytes).map_err(|error| {
            crate::error(
                "IO",
                "gpu-media.video-test",
                &format!("write {sample_bits}-bit fixture: {error}"),
            )
        })?;
        let output = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-nostats",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pixel_format",
                &format!("yuv420p{sample_bits}le"),
                "-video_size",
                "64x48",
                "-framerate",
                "24",
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-i",
            ])
            .arg(&raw)
            .args([
                "-frames:v",
                "1",
                "-c:v",
                "ffv1",
                "-level",
                "3",
                "-pix_fmt",
                &format!("yuv420p{sample_bits}le"),
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-chroma_sample_location",
                "left",
            ])
            .arg(&video)
            .output()
            .map_err(|error| {
                crate::error(
                    "FFMPEG",
                    "gpu-media.video-test",
                    &format!("launch FFmpeg {sample_bits}-bit fixture encoder: {error}"),
                )
            })?;
        if !output.status.success() {
            return Err(crate::error(
                "FFMPEG",
                "gpu-media.video-test",
                &String::from_utf8_lossy(&output.stderr),
            ));
        }
        Ok(GeneratedVideoFixture { raw, video })
    }

    fn generated_yuv420p10_fixture_with_extremes(
        high_contrast: bool,
    ) -> Result<GeneratedVideoFixture> {
        let id = MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stem = format!("aetherflow-yuv420p10-{}-{id}", std::process::id());
        let root = std::env::temp_dir();
        let raw = root.join(format!("{stem}.yuv"));
        let video = root.join(format!("{stem}.mkv"));
        let width = 64usize;
        let height = 48usize;
        let chroma_width = width / 2;
        let chroma_height = height / 2;
        let mut bytes = Vec::with_capacity(width * height * 3);
        for y in 0..height {
            for x in 0..width {
                let code = if high_contrast {
                    if (x + y) % 2 == 0 {
                        64
                    } else {
                        940
                    }
                } else {
                    64 + ((x * 7 + y * 11) % 877) as u16
                };
                bytes.extend_from_slice(&code.to_le_bytes());
            }
        }
        for y in 0..chroma_height {
            for x in 0..chroma_width {
                let code = if high_contrast {
                    if (x + y) % 2 == 0 {
                        64
                    } else {
                        960
                    }
                } else {
                    64 + ((x * 29 + y * 41 + 17) % 897) as u16
                };
                bytes.extend_from_slice(&code.to_le_bytes());
            }
        }
        for y in 0..chroma_height {
            for x in 0..chroma_width {
                let code = if high_contrast {
                    if (x + y) % 2 == 0 {
                        960
                    } else {
                        64
                    }
                } else {
                    64 + ((x * 47 + y * 19 + 233) % 897) as u16
                };
                bytes.extend_from_slice(&code.to_le_bytes());
            }
        }
        std::fs::write(&raw, bytes).map_err(|error| {
            crate::error(
                "IO",
                "gpu-media.video-test",
                &format!("write fixture: {error}"),
            )
        })?;
        let output = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-nostats",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pixel_format",
                "yuv420p10le",
                "-video_size",
                "64x48",
                "-framerate",
                "24",
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-i",
            ])
            .arg(&raw)
            .args([
                "-frames:v",
                "1",
                "-c:v",
                "ffv1",
                "-level",
                "3",
                "-pix_fmt",
                "yuv420p10le",
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-chroma_sample_location",
                "left",
            ])
            .arg(&video)
            .output()
            .map_err(|error| {
                crate::error(
                    "FFMPEG",
                    "gpu-media.video-test",
                    &format!("launch FFmpeg fixture encoder: {error}"),
                )
            })?;
        if !output.status.success() {
            return Err(crate::error(
                "FFMPEG",
                "gpu-media.video-test",
                &String::from_utf8_lossy(&output.stderr),
            ));
        }
        Ok(GeneratedVideoFixture { raw, video })
    }

    fn generated_yuv444p8_fixture() -> Result<GeneratedVideoFixture> {
        let id = MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stem = format!("aetherflow-yuv444p8-{}-{id}", std::process::id());
        let root = std::env::temp_dir();
        let raw = root.join(format!("{stem}.yuv"));
        let video = root.join(format!("{stem}.mkv"));
        let width = 64usize;
        let height = 48usize;
        let mut bytes = Vec::with_capacity(width * height * 3);
        for plane in 0..3usize {
            for y in 0..height {
                for x in 0..width {
                    let code = match plane {
                        0 => 16 + ((x * 3 + y * 5) % 220) as u8,
                        1 => 16 + ((x * 7 + y * 11 + 4) % 225) as u8,
                        _ => 16 + ((x * 13 + y * 17 + 87) % 225) as u8,
                    };
                    bytes.push(code);
                }
            }
        }
        std::fs::write(&raw, bytes).map_err(|error| {
            crate::error(
                "IO",
                "gpu-media.video-test",
                &format!("write fixture: {error}"),
            )
        })?;
        let output = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-nostats",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pixel_format",
                "yuv444p",
                "-video_size",
                "64x48",
                "-framerate",
                "24",
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-i",
            ])
            .arg(&raw)
            .args([
                "-frames:v",
                "1",
                "-c:v",
                "ffv1",
                "-level",
                "3",
                "-pix_fmt",
                "yuv444p",
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
            ])
            .arg(&video)
            .output()
            .map_err(|error| {
                crate::error(
                    "FFMPEG",
                    "gpu-media.video-test",
                    &format!("launch FFmpeg fixture encoder: {error}"),
                )
            })?;
        if !output.status.success() {
            return Err(crate::error(
                "FFMPEG",
                "gpu-media.video-test",
                &String::from_utf8_lossy(&output.stderr),
            ));
        }
        Ok(GeneratedVideoFixture { raw, video })
    }

    pub(crate) fn legacy_png_raster(path: &Path, time: Time, max_dimension: u32) -> Result<Raster> {
        let png = std::env::temp_dir().join(format!(
            "aetherflow-legacy-video-oracle-{}-{}.png",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ));
        let result = fallback_frame_limited(
            path.to_str()
                .ok_or_else(|| fail("video path is not UTF-8"))?,
            time,
            &png,
            max_dimension,
        )
        .and_then(|_| image_raster(&png));
        let _ = std::fs::remove_file(png);
        result
    }

    /// Decode FFmpeg's bounded PNG directly for raw-source comparison. The
    /// legacy `legacy_png_raster` helper routes through `image_raster`, which
    /// applies a 1920x1080 thumbnail and is therefore not the raw PNG oracle
    /// for portrait frames. This test-only helper keeps the PNG's dimensions.
    pub(crate) fn legacy_png_unthumbnailed_raster(
        path: &Path,
        time: Time,
        max_dimension: u32,
    ) -> Result<Raster> {
        let png = std::env::temp_dir().join(format!(
            "aetherflow-legacy-raw-video-oracle-{}-{}.png",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ));
        let result = fallback_frame_limited(
            path.to_str()
                .ok_or_else(|| fail("video path is not UTF-8"))?,
            time,
            &png,
            max_dimension,
        )
        .and_then(|_| {
            let metadata = std::fs::symlink_metadata(&png).map_err(fail)?;
            if !metadata.file_type().is_file()
                || metadata.len() == 0
                || metadata.len() > 128 * 1024 * 1024
            {
                return Err(fail("FFmpeg raw PNG oracle is not a bounded regular file"));
            }
            let mut reader = image::ImageReader::open(&png)
                .map_err(fail)?
                .with_guessed_format()
                .map_err(fail)?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(max_dimension);
            limits.max_image_height = Some(max_dimension);
            limits.max_alloc = Some(128 * 1024 * 1024);
            reader.limits(limits);
            let decoded = reader.decode().map_err(fail)?;
            let rgba = decoded.to_rgba8();
            Ok(Raster {
                width: rgba.width(),
                height: rgba.height(),
                rgba: rgba.into_raw(),
                linear: None,
            })
        });
        let _ = std::fs::remove_file(png);
        result
    }

    fn legacy_native_png_frame(path: &Path, time: Time) -> Result<(Raster, Time)> {
        let png = std::env::temp_dir().join(format!(
            "aetherflow-native-imagegenerator-oracle-{}-{}.png",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ));
        let args = vec![
            "frame".into(),
            path.display().to_string(),
            time.num.to_string(),
            time.den.to_string(),
            png.display().to_string(),
        ];
        let result = run_frame_server(&args).and_then(|bytes| {
            let metadata: serde_json::Value = serde_json::from_slice(&bytes).map_err(fail)?;
            let pts: Time = serde_json::from_value(metadata["pts"].clone()).map_err(fail)?;
            let pts = pts.validated()?;
            Ok((image_raster(&png)?, pts))
        });
        let _ = std::fs::remove_file(png);
        result
    }

    fn legacy_native_raw_frame(path: &Path, time: Time) -> Result<(Raster, Time)> {
        let token = format!(
            "aetherflow-native-raw-oracle-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        );
        let raw = std::env::temp_dir().join(format!("{token}.rgba"));
        let args = vec![
            "frame-raw".into(),
            path.display().to_string(),
            time.num.to_string(),
            time.den.to_string(),
            raw.display().to_string(),
        ];
        let result = run_frame_server(&args).and_then(|bytes| {
            let metadata: serde_json::Value = serde_json::from_slice(&bytes).map_err(fail)?;
            let width = metadata["width"]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| fail("Raw ImageGenerator width is missing"))?;
            let height = metadata["height"]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| fail("Raw ImageGenerator height is missing"))?;
            if width == 0 || height == 0 || width > 8192 || height > 8192 {
                return Err(fail("Raw ImageGenerator dimensions are invalid"));
            }
            let pts: Time = serde_json::from_value(metadata["pts"].clone()).map_err(fail)?;
            let pts = pts.validated()?;
            let mut rgba = std::fs::read(&raw).map_err(fail)?;
            if rgba.len() != width as usize * height as usize * 4 {
                return Err(fail("Raw ImageGenerator pixel bytes are incomplete"));
            }
            if metadata["pixelFormat"].as_str() == Some("bgra") {
                for pixel in rgba.chunks_exact_mut(4) {
                    pixel.swap(0, 2);
                }
            }
            for pixel in rgba.chunks_exact_mut(4) {
                let alpha = u32::from(pixel[3]);
                if alpha > 0 && alpha < 255 {
                    for channel in &mut pixel[..3] {
                        *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
                    }
                }
            }
            Ok((
                Raster {
                    width,
                    height,
                    rgba,
                    linear: None,
                },
                pts,
            ))
        });
        let _ = std::fs::remove_file(raw);
        result
    }

    fn legacy_analysis_raster(raster: Raster) -> Result<DecodedRaster> {
        if let Some(linear) = raster.linear {
            let bytes = linear
                .into_iter()
                .flat_map(|pixel| pixel.into_iter().flat_map(f32::to_le_bytes))
                .collect();
            DecodedRaster::from_packed(
                raster.width,
                raster.height,
                4,
                32,
                false,
                ChannelOrder::Native,
                AlphaMode::Straight,
                bytes,
            )
        } else {
            DecodedRaster::from_packed(
                raster.width,
                raster.height,
                4,
                8,
                true,
                ChannelOrder::Native,
                AlphaMode::Straight,
                raster.rgba,
            )
        }
    }

    fn force_ffmpeg_fallback(path: &Path, time: Time) -> Result<DecodedVideoFrame> {
        let (pixels, pts, pixel_aspect, rotation_degrees, full_size, display_size) =
            fallback_raw_video_frame(
                path.to_str()
                    .ok_or_else(|| fail("video path is not UTF-8"))?,
                time,
                &|| false,
                Duration::from_secs(120),
            )?;
        Ok(DecodedVideoFrame {
            pixels,
            pts,
            full_size,
            pixel_aspect,
            rotation_degrees,
            display_size,
            decoder: "ffmpeg-fallback-raw-test".into(),
        })
    }

    fn encoded_byte_from_linear(value: f32) -> u8 {
        let value = value.clamp(0.0, 1.0);
        let encoded = if value <= 0.0031308 {
            value * 12.92
        } else {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        };
        (encoded * 255.0 + 0.5).floor() as u8
    }

    fn encoded_u16_from_linear(value: f32) -> u16 {
        let value = value.clamp(0.0, 1.0);
        let encoded = if value <= 0.0031308 {
            value * 12.92
        } else {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        };
        (encoded * 65535.0 + 0.5).floor() as u16
    }

    fn raw_plane_code(planes: &crate::gpu_media::DecodedVideoPlanes, offset: usize) -> u16 {
        if planes.sample_bits <= 8 {
            u16::from(planes.bytes[offset])
        } else {
            let word = if planes.big_endian {
                u16::from_be_bytes([planes.bytes[offset], planes.bytes[offset + 1]])
            } else {
                u16::from_le_bytes([planes.bytes[offset], planes.bytes[offset + 1]])
            };
            if planes.msb_aligned {
                word >> (16 - planes.sample_bits)
            } else {
                word
            }
        }
    }

    fn raw_yuv_at(decoded: &DecodedVideoFrame, x: u32, y: u32) -> Option<(u16, u16, u16)> {
        let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
            return None;
        };
        if planes.planar_rgb {
            return None;
        }
        let bytes_per_sample = usize::from(planes.sample_bits.div_ceil(8));
        let y_bytes = planes.y_stride as usize * planes.height as usize;
        let y_offset = y as usize * planes.y_stride as usize + x as usize * bytes_per_sample;
        let chroma_x = x / u32::from(planes.subsample_x);
        let chroma_y = y / u32::from(planes.subsample_y);
        let mut u_offset = y_bytes
            + chroma_y as usize * planes.chroma_stride as usize
            + chroma_x as usize * bytes_per_sample;
        let chroma_plane_bytes = planes.chroma_stride as usize * planes.chroma_height as usize;
        let mut v_offset = u_offset
            + if planes.interleaved_chroma {
                bytes_per_sample
            } else {
                chroma_plane_bytes
            };
        if planes.interleaved_chroma {
            let pair_offset = chroma_x as usize * bytes_per_sample * 2;
            u_offset = y_bytes + chroma_y as usize * planes.chroma_stride as usize + pair_offset;
            v_offset = u_offset + bytes_per_sample;
        }
        if planes.uv_reversed {
            std::mem::swap(&mut u_offset, &mut v_offset);
        }
        Some((
            raw_plane_code(planes, y_offset),
            raw_plane_code(planes, u_offset),
            raw_plane_code(planes, v_offset),
        ))
    }

    fn deinterleaved_nv12(
        planes: &crate::gpu_media::DecodedVideoPlanes,
    ) -> Result<crate::gpu_media::DecodedVideoPlanes> {
        if !planes.interleaved_chroma
            || planes.sample_bits != 8
            || planes.subsample_x != 2
            || planes.subsample_y != 2
        {
            return Err(crate::error(
                "TEST",
                "gpu-media.video-test",
                "probe expected NV12 8-bit 4:2:0 planes",
            ));
        }
        let y_bytes = planes.y_stride as usize * planes.height as usize;
        let chroma_plane_bytes = planes.chroma_stride as usize * planes.chroma_height as usize;
        let mut bytes = Vec::with_capacity(y_bytes + chroma_plane_bytes * 2);
        bytes.extend_from_slice(&planes.bytes[..y_bytes]);
        bytes.resize(y_bytes + chroma_plane_bytes * 2, 0);
        for row in 0..planes.chroma_height as usize {
            for column in 0..planes.chroma_width as usize {
                let source = y_bytes + row * planes.chroma_stride as usize + column * 2;
                let destination = y_bytes + row * planes.chroma_stride as usize + column;
                bytes[destination] = planes.bytes[source];
                bytes
                    [y_bytes + chroma_plane_bytes + row * planes.chroma_stride as usize + column] =
                    planes.bytes[source + 1];
            }
        }
        let mut planar = planes.clone();
        planar.interleaved_chroma = false;
        planar.bytes = Arc::from(bytes);
        planar.validate()?;
        Ok(planar)
    }

    fn assert_forced_raw_conversion_matches_legacy_png(
        path: &Path,
        time: Time,
        expected_distinct_colors: std::ops::RangeInclusive<usize>,
    ) -> Result<()> {
        let decoded = force_ffmpeg_fallback(path, time)?;
        assert_eq!(decoded.decoder, "ffmpeg-fallback-raw-test");
        assert_eq!(decoded.pts, time, "raw FFmpeg must select the oracle PTS");
        assert!(matches!(&decoded.pixels, DecodedVideoPixels::Planar(_)));

        let legacy = legacy_png_raster(path, time, 1920)?;
        assert_eq!([legacy.width, legacy.height], decoded.display_size);
        let distinct = legacy
            .rgba
            .chunks_exact(4)
            .map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect::<std::collections::HashSet<_>>();
        assert!(
            expected_distinct_colors.contains(&distinct.len()),
            "oracle frame at {time:?} has {} distinct RGB colors; expected {expected_distinct_colors:?}",
            distinct.len()
        );

        // Same-size normal and extreme fixtures share a timestamp. Include
        // the source fingerprint so a grouped run cannot reuse another clip.
        let actual = crate::gpu_media::upload_video_frame_cached(
            &gpu_video_source_cache_key(path, time)?,
            &decoded,
            decoded.display_size[0],
            decoded.display_size[1],
            decoded.pts,
            8,
            false,
            &|| false,
        )?
        .readback_image()?;
        assert_eq!((actual.width, actual.height), (legacy.width, legacy.height));
        let mut max_delta = 0u16;
        let mut mismatch_count = 0usize;
        let mut first = None;
        let mut maximum = None;
        let legacy_linear = legacy.linear.as_deref();
        for (index, (actual, legacy)) in actual
            .pixels
            .iter()
            .zip(legacy.rgba.chunks_exact(4))
            .enumerate()
        {
            let alpha_delta = if let Some(linear) = legacy_linear {
                let actual_alpha = (actual[3].clamp(0.0, 1.0) * 65535.0 + 0.5).floor() as u16;
                let expected_alpha =
                    (linear[index][3].clamp(0.0, 1.0) * 65535.0 + 0.5).floor() as u16;
                actual_alpha.abs_diff(expected_alpha)
            } else {
                let actual_alpha = (actual[3].clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8;
                u16::from(actual_alpha.abs_diff(legacy[3]))
            };
            max_delta = max_delta.max(alpha_delta);
            if alpha_delta > 1 {
                mismatch_count += 1;
                first.get_or_insert((index, 3, alpha_delta));
            }
            if actual[3] > 1.0e-8 {
                for channel in 0..3 {
                    let (a, b) = if let Some(linear) = legacy_linear {
                        (
                            encoded_u16_from_linear(actual[channel] / actual[3]),
                            encoded_u16_from_linear(
                                linear[index][channel] / linear[index][3].max(1.0e-8),
                            ),
                        )
                    } else {
                        (
                            u16::from(encoded_byte_from_linear(actual[channel] / actual[3])),
                            u16::from(legacy[channel]),
                        )
                    };
                    let delta = a.abs_diff(b);
                    max_delta = max_delta.max(delta);
                    if maximum.is_none_or(|(_, _, _, _, previous)| delta > previous) {
                        maximum = Some((index, channel, a, b, delta));
                    }
                    if delta > 1 {
                        mismatch_count += 1;
                        first.get_or_insert((index, channel, delta));
                    }
                }
            }
        }
        let diagnostic = first.map(|(index, channel, delta)| {
            let x = index as u32 % actual.width;
            let y = index as u32 / actual.width;
            let pixel = actual.pixels[index];
            let gpu_encoded = [
                encoded_byte_from_linear(pixel[0] / pixel[3].max(1.0e-8)),
                encoded_byte_from_linear(pixel[1] / pixel[3].max(1.0e-8)),
                encoded_byte_from_linear(pixel[2] / pixel[3].max(1.0e-8)),
            ];
            let cpu_encoded = &legacy.rgba[index * 4..index * 4 + 4];
            let source_meta = match &decoded.pixels {
                DecodedVideoPixels::Planar(planes) => format!(
                    "yuv={:?}, bits={}, range={}, matrix={}, chroma_location={}, pts={:?}",
                    raw_yuv_at(&decoded, x, y),
                    planes.sample_bits,
                    planes.full_range,
                    planes.matrix,
                    planes.chroma_location,
                    decoded.pts
                ),
                DecodedVideoPixels::Packed(_) => "packed raster".into(),
            };
            if let Some(linear) = legacy_linear {
                format!(
                    "first pixel=({x},{y}), channel={channel}, encoded_code_delta={delta}/65535, gpu_linear={pixel:?}, legacy_linear={:?}, gpu_pretransfer_rgb={gpu_encoded:?}, cpu_display_rgba={cpu_encoded:?}, {source_meta}",
                    linear[index]
                )
            } else {
                format!(
                    "first pixel=({x},{y}), channel={channel}, encoded_code_delta={delta}/255, gpu_pretransfer_rgb={gpu_encoded:?}, cpu_rgba={cpu_encoded:?}, {source_meta}"
                )
            }
        });
        let maximum_diagnostic = maximum.map(|(index, channel, gpu_code, cpu_code, delta)| {
            let x = index as u32 % actual.width;
            let y = index as u32 / actual.width;
            format!(
                "max pixel=({x},{y}), channel={channel}, GPU={gpu_code}, legacy={cpu_code}, delta={delta}, raw_yuv={:?}",
                raw_yuv_at(&decoded, x, y)
            )
        });
        assert_eq!(
            mismatch_count, 0,
            "forced raw FFmpeg GPU conversion at {time:?} must match decoded legacy PNG sample precision within one encoded channel code; max={max_delta}, first={diagnostic:?}, maximum={maximum_diagnostic:?}"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires native Metal GPU and FFmpeg; verifies tagged packed RGB24 bypasses YCbCr matrix parsing and uses linear transfer"]
    fn native_tagged_packed_rgb24_linear_upload_uses_source_codes() -> Result<()> {
        use std::io::Write;
        use std::process::Command;

        let directory = std::env::temp_dir().join(format!(
            "afs-packed-rgb24-linear-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        create_private_pdf_payload_dir(&directory).map_err(fail)?;
        let result = (|| {
            let ffmpeg = media_tool("AFS_FFMPEG", "ffmpeg")
                .ok_or_else(|| fail("FFmpeg is required for the tagged RGB24 fixture"))?;
            let raw_path = directory.join("source.rgb");
            let first_mov = directory.join("rgb24-png.mov");
            let tagged_mov = directory.join("rgb24-png-remux.mov");
            let raw_samples = [16u8, 64, 128, 96, 32, 224, 180, 144, 48, 240, 200, 80];
            std::fs::File::create(&raw_path)
                .map_err(fail)?
                .write_all(&raw_samples)
                .map_err(fail)?;
            let encoded = Command::new(&ffmpeg)
                .args([
                    "-hide_banner",
                    "-nostats",
                    "-loglevel",
                    "error",
                    "-f",
                    "rawvideo",
                    "-pixel_format",
                    "rgb24",
                    "-video_size",
                    "2x2",
                    "-framerate",
                    "1",
                    "-i",
                ])
                .arg(&raw_path)
                .args([
                    "-frames:v",
                    "1",
                    "-c:v",
                    "png",
                    "-pix_fmt",
                    "rgb24",
                    "-color_range",
                    "pc",
                    "-colorspace",
                    "bt709",
                    "-color_primaries",
                    "bt709",
                    "-color_trc",
                    "linear",
                    "-movflags",
                    "+write_colr",
                    "-y",
                ])
                .arg(&first_mov)
                .output()
                .map_err(fail)?;
            if !encoded.status.success() {
                return Err(fail(String::from_utf8_lossy(&encoded.stderr)));
            }
            let remuxed = Command::new(ffmpeg)
                .args(["-hide_banner", "-nostats", "-loglevel", "error", "-i"])
                .arg(&first_mov)
                .args([
                    "-map",
                    "0:v:0",
                    "-c:v",
                    "copy",
                    "-color_range",
                    "pc",
                    "-colorspace",
                    "bt709",
                    "-color_primaries",
                    "bt709",
                    "-color_trc",
                    "linear",
                    "-movflags",
                    "+write_colr",
                    "-y",
                ])
                .arg(&tagged_mov)
                .output()
                .map_err(fail)?;
            if !remuxed.status.success() {
                return Err(fail(String::from_utf8_lossy(&remuxed.stderr)));
            }

            let decoded = force_ffmpeg_fallback(&tagged_mov, Time::new(0, 1)?)?;
            let DecodedVideoPixels::Packed(raster) = &decoded.pixels else {
                return Err(fail("tagged RGB24 fixture did not decode as packed pixels"));
            };
            assert_eq!([raster.width, raster.height], [2, 2]);
            assert_eq!(raster.channels, 3);
            assert_eq!(raster.sample_bits, 8);
            assert_eq!(raster.source_transfer, 6);
            assert_eq!(raster.source_primaries, 1);
            assert!(!raster.transfer_srgb);
            assert_eq!(raster.bytes.as_ref(), raw_samples.as_slice());

            let frame = crate::gpu_media::upload_video_frame_cached(
                &format!("tagged-packed-rgb24-linear-{}", std::process::id()),
                &decoded,
                2,
                2,
                decoded.pts,
                16,
                false,
                &|| false,
            )?;
            let actual = frame.readback_image()?;
            assert_eq!([actual.width, actual.height], [2, 2]);
            for (index, pixel) in actual.pixels.iter().enumerate() {
                for channel in 0..3 {
                    let expected = f32::from(raw_samples[index * 3 + channel]) / 255.0;
                    assert!(
                        (pixel[channel] - expected).abs() < 1e-6,
                        "linear RGB24 pixel {index} channel {channel}: {} != {expected}",
                        pixel[channel]
                    );
                }
                assert_eq!(pixel[3], 1.0);
            }
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&directory);
        result
    }

    #[test]
    #[ignore = "requires the native Movie helper or configured FFmpeg tools"]
    fn native_video_source_keeps_raw_format_metadata_and_exact_pts() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let time = Time::new(0, 1).unwrap();
        let frame = decode_gpu_video_source(&path, time).unwrap();
        assert!(same_rational_time(frame.pts, time));
        match &frame.pixels {
            DecodedVideoPixels::Packed(raster) => {
                assert!(matches!(raster.channels, 1 | 3 | 4));
                assert!(matches!(raster.sample_bits, 8 | 16));
                if raster.channels == 3 {
                    assert_eq!(raster.alpha_mode, crate::gpu_media::AlphaMode::Opaque);
                    assert!(matches!(
                        raster.channel_order,
                        crate::gpu_media::ChannelOrder::Native
                            | crate::gpu_media::ChannelOrder::Bgr
                    ));
                }
                assert!(raster.width <= 8192 && raster.height <= 8192);
            }
            DecodedVideoPixels::Planar(planes) => {
                planes.validate().unwrap();
                assert!(planes.width <= 8192 && planes.height <= 8192);
            }
        }
        assert!(matches!(
            frame.decoder.as_str(),
            "avfoundation-yuv" | "avfoundation" | "ffmpeg-fallback-raw"
        ));
        assert!(
            gpu_video_source_cache_key(&path, time).unwrap()
                != gpu_video_source_cache_key(&path, Time::new(1, 24).unwrap()).unwrap()
        );
    }

    #[test]
    #[ignore = "requires the native Movie helper or configured FFmpeg tools"]
    fn decoded_video_cache_reuses_normalized_time_and_rejects_stale_sources() -> Result<()> {
        let _cache_test_guard = media_cache_test_guard();
        use std::cell::Cell;

        purge_caches();
        reset_gpu_media_source_counters();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");

        let cold_started = Instant::now();
        let first = decode_gpu_video_source_with_key(&source, Time::new(0, 1)?)?;
        let cold_elapsed = cold_started.elapsed();
        let warm_started = Instant::now();
        let same_frame = decode_gpu_video_source_with_key(&source, Time::new(0, 24)?)?;
        let warm_elapsed = warm_started.elapsed();
        assert_eq!(
            first.1, same_frame.1,
            "equivalent rational times share a cache key"
        );
        assert_eq!(first.0.pts, same_frame.0.pts);
        let counters = gpu_media_source_counters();
        assert_eq!(counters.video_decode_cache_misses, 1);
        assert_eq!(counters.video_decode_cache_hits, 1);
        assert_eq!(
            counters.decoded_video_bytes,
            decoded_video_frame_bytes(&first.0) as u64
        );
        eprintln!(
            "decoded-video-cache cold_us={} warm_us={} decoded_bytes={} hits={} misses={}",
            cold_elapsed.as_micros(),
            warm_elapsed.as_micros(),
            counters.decoded_video_bytes,
            counters.video_decode_cache_hits,
            counters.video_decode_cache_misses
        );

        let next_frame = decode_gpu_video_source_with_key(&source, Time::new(1, 24)?)?;
        assert_ne!(first.1, next_frame.1);
        assert_eq!(gpu_media_source_counters().video_decode_cache_misses, 2);

        let cancelled_probe = Cell::new(0);
        let cancelled =
            decode_gpu_video_source_with_key_cancelable(&source, Time::new(0, 1)?, &|| {
                let checks = cancelled_probe.get() + 1;
                cancelled_probe.set(checks);
                checks >= 2
            });
        assert_eq!(cancelled.unwrap_err().code, "CANCELLED");
        assert_eq!(gpu_media_source_counters().video_decode_cache_hits, 1);

        purge_caches();
        decode_gpu_video_source_with_key(&source, Time::new(0, 1)?)?;
        assert_eq!(gpu_media_source_counters().video_decode_cache_misses, 3);

        let token = format!(
            "aetherflow-video-cache-source-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let replacement = std::env::temp_dir().join(format!("{token}.mp4"));
        std::fs::copy(&source, &replacement).map_err(fail)?;
        let result = (|| -> Result<()> {
            decode_gpu_video_source_with_key(&replacement, Time::new(0, 1)?)?;
            let before = gpu_media_source_counters();
            std::fs::write(&replacement, b"replacement source identity").map_err(fail)?;
            assert_ne!(
                gpu_source_cache_key(&replacement)?,
                first.1.split(":video-profile=").next().unwrap()
            );
            assert!(decode_gpu_video_source_with_key(&replacement, Time::new(0, 1)?).is_err());
            let after = gpu_media_source_counters();
            assert_eq!(
                after.video_decode_cache_hits,
                before.video_decode_cache_hits
            );
            assert_eq!(
                after.video_decode_cache_misses,
                before.video_decode_cache_misses + 1
            );
            Ok(())
        })();
        let _ = std::fs::remove_file(replacement);
        purge_caches();
        result
    }

    #[test]
    #[ignore = "requires host Metal GPU and the native Movie helper; compares AVFoundation planes with its legacy PNG output"]
    fn native_avfoundation_yuv_video_matches_legacy_imagegenerator_png_oracle() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let time = Time::new(0, 1)?;
        assert_native_yuv_frame_matches_legacy_png(&path, time)?;
        Ok(())
    }

    #[test]
    #[ignore = "requires host Metal GPU and the native Movie helper; compares multiple AVFoundation seeks with legacy PNG output"]
    fn native_avfoundation_yuv_seeks_match_legacy_imagegenerator_png_oracle() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let mut first_pts = None;
        let mut previous_pts = None;
        for time in [
            Time::new(0, 1)?,
            Time::new(1, 24)?,
            Time::new(19, 12)?,
            Time::new(0, 24)?,
        ] {
            let decoded = assert_native_yuv_frame_matches_legacy_png(&path, time)?;
            if time.num == 0 {
                if let Some(pts) = first_pts {
                    assert_eq!(
                        decoded.pts, pts,
                        "seeking back to the first frame preserves its actual PTS"
                    );
                } else {
                    first_pts = Some(decoded.pts);
                }
            }
            if time.num != 0 {
                if let Some(previous) = previous_pts {
                    assert_ne!(
                        decoded.pts, previous,
                        "varied seek times should not return the prior cached PTS"
                    );
                }
                previous_pts = Some(decoded.pts);
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires local FFmpeg/ffprobe; no GPU required"]
    fn roto_video_route_preserves_12bit_444_planes_and_exact_pts() -> Result<()> {
        let id = MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stem = format!("afs-roto444-{}-{id}", std::process::id());
        let fixture = GeneratedVideoFixture {
            raw: std::env::temp_dir().join(format!("{stem}.yuv")),
            video: std::env::temp_dir().join(format!("{stem}.mkv")),
        };
        let expected: Vec<Vec<u8>> = (0..3).map(|frame| {
            (0..32 * 24 * 3).flat_map(|i| ((i * 337 + frame * 71) as u16 & 4095).to_le_bytes()).collect()
        }).collect();
        std::fs::write(&fixture.raw, expected.concat()).map_err(fail)?;
        let encoded = Command::new("ffmpeg")
            .args(["-v","error","-f","rawvideo","-pixel_format","yuv444p12le","-video_size",
                "32x24","-framerate","25","-color_range","tv","-colorspace","bt709",
                "-color_trc","bt709","-color_primaries","bt709","-i"])
            .arg(&fixture.raw)
            .args(["-c:v","ffv1","-level","3","-pix_fmt","yuv444p12le","-colorspace","bt709",
                "-color_trc","bt709","-color_primaries","bt709","-color_range","tv"])
            .arg(&fixture.video).output().map_err(fail)?;
        assert!(encoded.status.success(), "{}", String::from_utf8_lossy(&encoded.stderr));
        let probe = Command::new("ffprobe").args(["-v","error","-select_streams","v:0",
            "-show_entries","stream=color_space,color_transfer,color_primaries","-of","json"])
            .arg(&fixture.video).output().map_err(fail)?;
        assert!(probe.status.success());
        let metadata: serde_json::Value = serde_json::from_slice(&probe.stdout).map_err(fail)?;
        let color = &metadata["streams"][0];
        assert_eq!(color["color_space"].as_str(), Some("bt709"));
        // Not every local FFmpeg muxer stores the two optional tags.
        // Verify intent without inventing known values for missing tags.
        let primaries = if color["color_primaries"].as_str() == Some("bt709") { 1 } else { 0 };
        let transfer = if color["color_transfer"].as_str() == Some("bt709") { 1 } else { 0 };
        let (shot, _) = decode_gpu_video_source_with_key_cancelable(&fixture.video, Time::new(0, 1)?, &|| false)?;
        assert_eq!(shot.decoder, "ffmpeg-fallback-raw");
        for (index, bytes) in expected.iter().enumerate() {
            let time = Time::new(index as i64, 25)?;
            let (shot, _) = decode_gpu_video_source_with_key_cancelable(&fixture.video, time, &|| false)?;
            assert_eq!(shot.decoder, "ffmpeg-fallback-raw");
            assert!(same_rational_time(shot.pts, time), "expected {time:?}, got {:?}", shot.pts);
            let DecodedVideoPixels::Planar(planes) = shot.pixels else { panic!("must remain planar"); };
            assert_eq!((planes.width, planes.height), (32,24));
            assert_eq!((planes.sample_bits, planes.subsample_x, planes.subsample_y), (12,1,1));
            assert_eq!((planes.y_stride, planes.chroma_stride), (64,64));
            assert_eq!((planes.matrix, planes.source_primaries, planes.source_transfer), (1,primaries,transfer));
            assert!(!planes.full_range && !planes.big_endian && !planes.msb_aligned);
            assert_eq!(planes.bytes.as_ref(), bytes);
        }
        let cancelled = decode_gpu_video_source_with_key_cancelable(&fixture.video, Time::new(1, 25)?, &|| true);
        assert!(matches!(cancelled, Err(error) if error.code == "CANCELLED"));
        Ok(())
    }

    #[test]
    #[ignore = "requires local FFmpeg/ffprobe; no GPU required"]
    fn roto_video_route_admits_prores_4444_with_exact_12bit_frames() -> Result<()> {
        let id = MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stem = format!("afs-roto-prores4444-{}-{id}", std::process::id());
        let fixture = GeneratedVideoFixture {
            raw: std::env::temp_dir().join(format!("{stem}.raw")),
            video: std::env::temp_dir().join(format!("{stem}.mov")),
        };
        let encoded = Command::new("ffmpeg")
            .args(["-v","error","-f","lavfi","-i","testsrc2=size=96x64:rate=25","-frames:v","3",
                "-threads","1","-c:v","prores_ks","-profile:v","4","-pix_fmt","yuv444p10le",
                "-colorspace","bt709","-color_trc","bt709","-color_primaries","bt709"])
            .arg(&fixture.video).output().map_err(fail)?;
        assert!(encoded.status.success(), "{}", String::from_utf8_lossy(&encoded.stderr));
        // Decode the entire three-frame file sequentially as a seek-independent oracle.
        let oracle = Command::new("ffmpeg").args(["-v","error","-i"])
            .arg(&fixture.video).args(["-frames:v","3","-pix_fmt","yuv444p12le","-f","rawvideo","-"])
            .output().map_err(fail)?;
        assert!(oracle.status.success(), "{}", String::from_utf8_lossy(&oracle.stderr));
        let frame_bytes = 96 * 64 * 3 * 2;
        assert_eq!(oracle.stdout.len(), 3 * frame_bytes);
        let times = [Time::new(0,1)?, Time::new(1,25)?, Time::new(2,25)?];
        let missing = [times[0], times[2]];
        assert_eq!(prefill_roto_prores_window(&fixture.video, &missing, &|| false)?, 0);
        assert!(matches!(prefill_roto_prores_window(&fixture.video, &times, &|| true),
            Err(error) if error.code == "CANCELLED"));
        assert_eq!(prefill_roto_prores_window(&fixture.video, &times, &|| false)?, 3);
        for index in [1, 0, 2, 1] {
            let time = Time::new(index as i64, 25)?;
            let (frame, _) = decode_gpu_video_source_with_key_cancelable(&fixture.video, time, &|| false)?;
            assert_eq!(frame.decoder, "ffmpeg-fallback-raw");
            assert!(same_rational_time(frame.pts, time), "{:?} vs {time:?}", frame.pts);
            let DecodedVideoPixels::Planar(planes) = frame.pixels else { panic!("must remain planar"); };
            assert_eq!((planes.sample_bits, planes.subsample_x, planes.subsample_y), (12,1,1));
            assert!(!planes.big_endian && !planes.msb_aligned && !planes.full_range);
            assert_eq!(planes.matrix, 1, "explicit BT.709 matrix");
            assert_eq!(planes.bytes.as_ref(), &oracle.stdout[index * frame_bytes..(index+1) * frame_bytes]);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires installed FFmpeg/ffprobe; software-only synthetic 4K A/B"]
    fn roto_prores_production_window_4k_ab() -> Result<()> {
        let id = MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stem = format!("afs-prores-window-ab-{}-{id}", std::process::id());
        let fixture = GeneratedVideoFixture {
            raw: std::env::temp_dir().join(format!("{stem}.raw")),
            video: std::env::temp_dir().join(format!("{stem}.mov")),
        };
        let encoded = Command::new("ffmpeg")
            .args(["-v","error","-f","lavfi","-i","testsrc2=size=3840x2160:rate=25","-frames:v","4",
                "-threads","1","-c:v","prores_ks","-profile:v","4","-pix_fmt","yuv444p10le",
                "-colorspace","bt709","-color_range","tv"])
            .arg(&fixture.video).output().map_err(fail)?;
        assert!(encoded.status.success(), "{}", String::from_utf8_lossy(&encoded.stderr));
        let file = fixture.video.to_str().unwrap();
        let times = (0..4).map(|i| Time::new(i,25)).collect::<Result<Vec<_>>>()?;
        let mut timings = [Vec::new(), Vec::new()];
        let wait = Duration::from_secs(20);
        // Hash with the same existing streaming source verification primitive.
        let witness = |frame: &RawVideoFrameSelection| -> [u8;32] {
            let DecodedVideoPixels::Planar(planes) = &frame.0 else { panic!("raw 12-bit planes required"); };
            assert_eq!((planes.sample_bits, planes.subsample_x, planes.subsample_y, planes.bytes.len()),
                (12,1,1,3840 * 2160 * 6));
            let mut hash = FileSha256::new();
            hash.update(&planes.bytes);
            hash.finish()
        };
        for rep in 0..3 {
            let mut result = [Vec::new(), Vec::new()];
            for mode in [rep%2, 1-rep%2] {
                let start = Instant::now();
                if mode == 0 {
                    for &time in &times {
                        let actual = fallback_raw_video_frame(file,time,&|| false,wait)?;
                        assert_eq!(actual.1,time);
                        result[mode].push(witness(&actual));
                    }
                } else {
                    // At 4K 12-bit 4:4:4, the existing 128 MiB ceiling allows
                    // two raw frames, not four. Walk the remainder safely.
                    let mut cursor = 0;
                    while cursor < times.len() {
                        let frames = fallback_raw_video_window(file, &times[cursor..], &|| false, wait)?;
                        assert_eq!(frames.len(),2);
                        for actual in &frames {
                            assert_eq!(actual.1,times[cursor]);
                            result[mode].push(witness(actual));
                            cursor += 1;
                        }
                    }
                }
                timings[mode].push(start.elapsed());
            }
            assert_eq!(result[0],result[1]);
        }
        for times in &mut timings { times.sort_unstable(); }
        eprintln!("4x4K ordered exact timestamps & all plane SHA256s matched; 3 interleaved pairs");
        eprintln!("production media decode + validation + hash: independent {:?}, bounded 2-frame windows {:?}",
            timings[0], timings[1]);
        Ok(())
    }

    #[test]
    fn prores_window_metadata_refuses_vfr_wrong_layout_and_time_base() -> Result<()> {
        let mut metadata = serde_json::json!({"r_frame_rate":"25/1","avg_frame_rate":"25/1"});
        let times = [Time::new(0,1)?,Time::new(1,25)?];
        assert!(exact_cfr_window(&metadata,&times));
        metadata["avg_frame_rate"] = "23/1".into();
        assert!(!exact_cfr_window(&metadata,&times));
        let valid = "[Parsed_showinfo_0] config in time_base: 1/12800, frame_rate: 25/1\n                     [Parsed_showinfo_0] n: 0 pts: 0 fmt:yuv444p12le s:96x64\n                     [Parsed_showinfo_0] n: 1 pts: 512 fmt:yuv444p12le s:96x64";
        let parse = |text: &str| ffmpeg_raw_presentation_times(text,2,1,12800,Some(("yuv444p12le",96,64)));
        assert_eq!(parse(valid)?,times);
        assert!(parse(&valid.replace("1/12800","1/6400")).is_err());
        assert!(parse(&valid.replace("yuv444p12le","yuv420p")).is_err());
        assert!(parse(&valid.replace("n: 1","n: 2")).is_err());
        let skipped = parse(&valid.replace("pts: 512","pts: 1024"))?;
        assert_ne!(skipped, times, "the production exact-request comparison must reject this window");
        Ok(())
    }

    #[test]
    fn gpu_fallback_preserves_terminal_errors_but_explains_real_codec_failures() {
        let convert = |code| {
            with_gpu_video_fallback::<()>(
                Err(error("UNSUPPORTED_MEDIA_FORMAT", "native", "not NV12")),
                || Err(error(code, "fallback", "test result")),
            ).expect_err("failure must remain a failure")
        };
        for code in ["CANCELLED", "MEDIA_TIMEOUT", "MEDIA_CHANGED_DURING_DECODE", "MEDIA_CLEANUP_PENDING"] {
            assert_eq!(convert(code).code, code);
        }
        let codec = convert("INVALID_MEDIA_FRAME").to_string();
        assert!(codec.contains("not NV12") && codec.contains("test result"));
    }

    #[test]
    #[ignore = "requires host Metal GPU and configured FFmpeg tools; verifies unsupported source layouts bypass AVFoundation NV12 output"]
    fn unsupported_source_depth_and_subsampling_use_raw_ffmpeg_gpu_planes() -> Result<()> {
        for fixture in [
            generated_yuv420p10_fixture()?,
            generated_yuv444p8_fixture()?,
        ] {
            let decoded = decode_gpu_video_source(&fixture.video, Time::new(0, 1)?)?;
            assert_eq!(decoded.decoder, "ffmpeg-fallback-raw");
            let DecodedVideoPixels::Planar(planes) = decoded.pixels else {
                panic!("unsupported AVFoundation source must retain raw FFmpeg planes");
            };
            planes.validate()?;
            if fixture.video.to_string_lossy().contains("yuv420p10") {
                assert_eq!(
                    (planes.sample_bits, planes.subsample_x, planes.subsample_y),
                    (10, 2, 2)
                );
            } else {
                assert_eq!(
                    (planes.sample_bits, planes.subsample_x, planes.subsample_y),
                    (8, 1, 1)
                );
            }
        }
        Ok(())
    }

    fn assert_native_yuv_frame_matches_legacy_png(
        path: &Path,
        time: Time,
    ) -> Result<DecodedVideoFrame> {
        let decoded = decode_gpu_video_source(path, time)?;
        assert_eq!(decoded.pts, decoded.pts.validated()?);
        assert_eq!(
            decoded.decoder, "avfoundation-yuv",
            "fixture must exercise native raw planes"
        );
        if time.num == 0 {
            assert!(same_rational_time(decoded.pts, time));
        }
        let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
            panic!("AVFoundation native route must retain codec planes");
        };
        planes.validate()?;
        assert_eq!(
            (planes.sample_bits, planes.subsample_x, planes.subsample_y),
            (8, 2, 2)
        );
        assert!(!planes.full_range && !planes.has_alpha);

        let (legacy, legacy_pts) = legacy_native_png_frame(path, time)?;
        assert_eq!(
            decoded.pts, legacy_pts,
            "AVAssetReader and AVAssetImageGenerator must select the same source PTS for {time:?}"
        );
        assert_eq!([legacy.width, legacy.height], decoded.display_size);
        let actual = crate::gpu_media::upload_video_frame_cached(
            "native-avfoundation-yuv-vs-imagegenerator-png",
            &decoded,
            decoded.display_size[0],
            decoded.display_size[1],
            decoded.pts,
            8,
            false,
            &|| false,
        )?
        .readback_image()?;
        assert_eq!((actual.width, actual.height), (legacy.width, legacy.height));
        let mut max_delta = 0u8;
        let mut first = None;
        let mut maximum = None;
        for (index, (pixel, expected)) in actual
            .pixels
            .iter()
            .zip(legacy.rgba.chunks_exact(4))
            .enumerate()
        {
            let actual_channels = [
                encoded_byte_from_linear(pixel[0] / pixel[3].max(1.0e-8)),
                encoded_byte_from_linear(pixel[1] / pixel[3].max(1.0e-8)),
                encoded_byte_from_linear(pixel[2] / pixel[3].max(1.0e-8)),
                (pixel[3].clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8,
            ];
            for channel in 0..4 {
                let delta = actual_channels[channel].abs_diff(expected[channel]);
                let x = index as u32 % actual.width;
                let y = index as u32 / actual.width;
                if delta > max_delta {
                    max_delta = delta;
                    maximum = Some((x, y, actual_channels, expected.to_vec()));
                }
                if delta > 1 && first.is_none() {
                    first = Some((
                        x,
                        y,
                        channel,
                        actual_channels[channel],
                        expected[channel],
                        raw_yuv_at(&decoded, x, y),
                    ));
                }
            }
        }
        let maximum_neighborhood = maximum.as_ref().map(|(x, y, _, _)| {
            let mut samples = Vec::new();
            for dy in -2_i32..=2 {
                for dx in -2_i32..=2 {
                    let nx = (*x as i32 + dx).clamp(0, actual.width as i32 - 1) as u32;
                    let ny = (*y as i32 + dy).clamp(0, actual.height as i32 - 1) as u32;
                    let pixel_index = (ny * actual.width + nx) as usize;
                    let pixel = actual.pixels[pixel_index];
                    let gpu = [
                        encoded_byte_from_linear(pixel[0] / pixel[3].max(1.0e-8)),
                        encoded_byte_from_linear(pixel[1] / pixel[3].max(1.0e-8)),
                        encoded_byte_from_linear(pixel[2] / pixel[3].max(1.0e-8)),
                    ];
                    let png = &legacy.rgba[pixel_index * 4..pixel_index * 4 + 3];
                    samples.push((
                        nx,
                        ny,
                        raw_yuv_at(&decoded, nx, ny),
                        gpu,
                        [png[0], png[1], png[2]],
                    ));
                }
            }
            samples
        });
        let raw_oracle_diagnostic = if max_delta > 1 {
            let (cg_raw, cg_pts) = legacy_native_raw_frame(path, time)?;
            let (ffmpeg_raw, ffmpeg_key) =
                decode_gpu_video_source_forced_ffmpeg_test(path, decoded.pts, &|| false)?;
            let DecodedVideoPixels::Planar(ffmpeg_planes) = &ffmpeg_raw.pixels else {
                return Err(crate::error(
                    "TEST",
                    "gpu-media.video-test",
                    "FFmpeg diagnostic did not retain raw planes",
                ));
            };
            let av_filtered = crate::gpu_media::upload_video_planes_probe(planes, decoded.pts, 1)?
                .readback_image()?;
            let av_encoded = crate::gpu_media::upload_video_planes_probe(planes, decoded.pts, 2)?
                .readback_image()?;
            let ffmpeg_filtered =
                crate::gpu_media::upload_video_planes_probe(ffmpeg_planes, decoded.pts, 1)?
                    .readback_image()?;
            let ffmpeg_encoded =
                crate::gpu_media::upload_video_planes_probe(ffmpeg_planes, decoded.pts, 2)?
                    .readback_image()?;
            let mut plane_max_delta = 0u16;
            let mut plane_differing_pixels = 0usize;
            let mut plane_first_difference = None;
            let mut plane_maximum_difference = None;
            for y in 0..planes.height {
                for x in 0..planes.width {
                    let av = raw_yuv_at(&decoded, x, y).unwrap();
                    let ffmpeg = raw_yuv_at(&ffmpeg_raw, x, y).unwrap();
                    let deltas = [
                        av.0.abs_diff(ffmpeg.0),
                        av.1.abs_diff(ffmpeg.1),
                        av.2.abs_diff(ffmpeg.2),
                    ];
                    let local_max = *deltas.iter().max().unwrap();
                    if local_max != 0 {
                        plane_differing_pixels += 1;
                        if plane_first_difference.is_none() {
                            plane_first_difference = Some((x, y, av, ffmpeg, deltas));
                        }
                    }
                    if local_max > plane_max_delta {
                        plane_max_delta = local_max;
                        plane_maximum_difference = Some((x, y, av, ffmpeg, deltas));
                    }
                }
            }
            let mut samples = Vec::new();
            let mut centers = Vec::new();
            if let Some((x, y, _, _, _, _)) = first {
                centers.push((x, y));
            }
            if let Some((x, y, _, _)) = maximum.as_ref() {
                if !centers.contains(&(*x, *y)) {
                    centers.push((*x, *y));
                }
            }
            for (center_x, center_y) in centers {
                for dy in -1_i32..=1 {
                    for dx in -1_i32..=1 {
                        let x = (center_x as i32 + dx).clamp(0, actual.width as i32 - 1) as u32;
                        let y = (center_y as i32 + dy).clamp(0, actual.height as i32 - 1) as u32;
                        let index = (y * actual.width + x) as usize;
                        let pixel = actual.pixels[index];
                        let gpu = [
                            encoded_byte_from_linear(pixel[0] / pixel[3].max(1.0e-8)),
                            encoded_byte_from_linear(pixel[1] / pixel[3].max(1.0e-8)),
                            encoded_byte_from_linear(pixel[2] / pixel[3].max(1.0e-8)),
                        ];
                        let png = &legacy.rgba[index * 4..index * 4 + 3];
                        let cg = &cg_raw.rgba[index * 4..index * 4 + 3];
                        let av_filter = av_filtered.pixels[index];
                        let av_rgb = av_encoded.pixels[index];
                        let ffmpeg_filter = ffmpeg_filtered.pixels[index];
                        let ffmpeg_rgb = ffmpeg_encoded.pixels[index];
                        samples.push((
                            x,
                            y,
                            raw_yuv_at(&decoded, x, y),
                            raw_yuv_at(&ffmpeg_raw, x, y),
                            gpu,
                            [cg[0], cg[1], cg[2]],
                            [png[0], png[1], png[2]],
                            av_filter,
                            av_rgb,
                            ffmpeg_filter,
                            ffmpeg_rgb,
                        ));
                    }
                }
            }
            let ffmpeg_profile = (
                ffmpeg_planes.y_stride,
                ffmpeg_planes.chroma_stride,
                ffmpeg_planes.interleaved_chroma,
                ffmpeg_planes.full_range,
                ffmpeg_planes.matrix,
                ffmpeg_planes.chroma_location,
                ffmpeg_planes.legacy_fallback_chroma_upsampling,
                ffmpeg_planes.legacy_fallback_color_conversion,
            );
            Some((
                cg_pts,
                ffmpeg_raw.pts,
                ffmpeg_key,
                samples,
                (
                    plane_max_delta,
                    plane_differing_pixels,
                    plane_first_difference,
                    plane_maximum_difference,
                ),
                ffmpeg_profile,
            ))
        } else {
            None
        };
        let profile_diagnostics = if max_delta > 1 {
            let mut reports = Vec::new();
            let mut anchor_reports = Vec::new();
            for (name, legacy_chroma, legacy_color) in [
                ("bilinear-legacy-color", false, true),
                ("centered-generic-color", true, false),
                ("centered-legacy-color", true, true),
            ] {
                let mut candidate_planes = (**planes).clone();
                candidate_planes.legacy_fallback_chroma_upsampling = legacy_chroma;
                candidate_planes.legacy_fallback_color_conversion = legacy_color;
                let mut candidate = decoded.clone();
                candidate.pixels = DecodedVideoPixels::Planar(Arc::new(candidate_planes));
                let image = crate::gpu_media::upload_video_frame_cached(
                    &format!("native-av-profile-{name}"),
                    &candidate,
                    decoded.display_size[0],
                    decoded.display_size[1],
                    decoded.pts,
                    8,
                    false,
                    &|| false,
                )?
                .readback_image()?;
                let mut candidate_max = 0u8;
                let mut candidate_first = None;
                for (index, (pixel, expected)) in image
                    .pixels
                    .iter()
                    .zip(legacy.rgba.chunks_exact(4))
                    .enumerate()
                {
                    let channels = [
                        encoded_byte_from_linear(pixel[0] / pixel[3].max(1.0e-8)),
                        encoded_byte_from_linear(pixel[1] / pixel[3].max(1.0e-8)),
                        encoded_byte_from_linear(pixel[2] / pixel[3].max(1.0e-8)),
                    ];
                    for channel in 0..3 {
                        let delta = channels[channel].abs_diff(expected[channel]);
                        if delta > candidate_max {
                            candidate_max = delta;
                            candidate_first = Some((
                                index as u32 % image.width,
                                index as u32 / image.width,
                                channel,
                                channels,
                                [expected[0], expected[1], expected[2]],
                            ));
                        }
                    }
                }
                reports.push((name.to_owned(), candidate_max, candidate_first));
                for (label, position) in [
                    ("first", first.map(|entry| (entry.0, entry.1))),
                    ("maximum", maximum.as_ref().map(|entry| (entry.0, entry.1))),
                ] {
                    if let Some((x, y)) = position {
                        let pixel = image.pixels[(y * image.width + x) as usize];
                        let rgb = [
                            encoded_byte_from_linear(pixel[0] / pixel[3].max(1.0e-8)),
                            encoded_byte_from_linear(pixel[1] / pixel[3].max(1.0e-8)),
                            encoded_byte_from_linear(pixel[2] / pixel[3].max(1.0e-8)),
                        ];
                        let oracle = &legacy.rgba[((y * legacy.width + x) * 4) as usize..][..3];
                        anchor_reports.push((
                            name,
                            label,
                            (x, y),
                            rgb,
                            [oracle[0], oracle[1], oracle[2]],
                        ));
                    }
                }
            }
            let planar = deinterleaved_nv12(planes)?;
            let mut planar_frame = decoded.clone();
            planar_frame.pixels = DecodedVideoPixels::Planar(Arc::new(planar.clone()));
            let planar_image = crate::gpu_media::upload_video_frame_cached(
                "native-av-nv12-deinterleaved-layout-probe",
                &planar_frame,
                decoded.display_size[0],
                decoded.display_size[1],
                decoded.pts,
                8,
                false,
                &|| false,
            )?
            .readback_image()?;
            let mut layout_max = 0u8;
            for (a, b) in actual.pixels.iter().zip(&planar_image.pixels) {
                for (x, y) in a.iter().zip(b.iter()) {
                    layout_max = layout_max
                        .max(encoded_byte_from_linear(*x).abs_diff(encoded_byte_from_linear(*y)));
                }
            }
            let mut traces = Vec::new();
            let mut trace_centers = Vec::new();
            if let Some((x, y, _, _, _, _)) = first {
                trace_centers.push((x, y));
            }
            if let Some((x, y, _, _)) = maximum.as_ref() {
                if !trace_centers.contains(&(*x, *y)) {
                    trace_centers.push((*x, *y));
                }
            }
            for (x, y) in trace_centers {
                let x_f =
                    (x as f32 + 0.5) * planes.width as f32 / decoded.display_size[0] as f32 - 0.5;
                let y_f =
                    (y as f32 + 0.5) * planes.height as f32 / decoded.display_size[1] as f32 - 0.5;
                let mut gpu_probes = Vec::new();
                for (layout, candidate_planes) in [("nv12", planes.as_ref()), ("planar", &planar)] {
                    let mut samples = Vec::new();
                    for mode in [1, 2, 3] {
                        let probe = crate::gpu_media::upload_video_planes_probe(
                            candidate_planes,
                            decoded.pts,
                            mode,
                        )?
                        .readback_image()?;
                        samples.push(probe.pixels[(y * probe.width + x) as usize]);
                    }
                    let probe_coord = samples[2];
                    let expected_y = raw_yuv_at(&decoded, x, y).unwrap().0 as f32;
                    assert!((probe_coord[0] - x_f).abs() < 1e-4);
                    assert!((probe_coord[1] - y_f).abs() < 1e-4);
                    assert!(
                        (probe_coord[2] - expected_y).abs() < 1e-4,
                        "probe mode 3 must expose loaded luma at ({x},{y})"
                    );
                    assert!(
                        (samples[0][2] * 255.0 - expected_y).abs() < 1e-3,
                        "probe mode 1 must expose filtered luma at ({x},{y})"
                    );
                    assert!(
                        (samples[2][3] - samples[0][0] * 255.0).abs() < 1e-3,
                        "probe mode 3 U must agree with probe mode 1 filtered U at ({x},{y})"
                    );
                    gpu_probes.push((layout, samples));
                }
                traces.push(((x, y), (x_f, y_f), raw_yuv_at(&decoded, x, y), gpu_probes));
            }
            reports.push((
                "NV12-vs-planar-layout-max-delta".to_owned(),
                layout_max,
                None,
            ));
            eprintln!(
                "AV YUV trace metadata: y_stride={}, chroma_stride={}, chroma={}x{}, interleaved={}, uv_reversed={}, full_range={}, matrix={}, transfer={}, chroma_location={}, bits={}, flags={{legacy_chroma:{},legacy_color:{},subsample:{}x{},rotation:{},selected_branch:{}}}; probes=[1:filtered U/V/Y, 2:pretransfer RGB, 3:rawCoord XY/loadedY/U]; NV12/planar max display delta={layout_max}; traces={traces:?}; candidate anchors={anchor_reports:?}",
                planes.y_stride,
                planes.chroma_stride,
                planes.chroma_width,
                planes.chroma_height,
                planes.interleaved_chroma,
                planes.uv_reversed,
                planes.full_range,
                planes.matrix,
                planes.source_transfer,
                planes.chroma_location,
                planes.sample_bits,
                planes.legacy_fallback_chroma_upsampling,
                planes.legacy_fallback_color_conversion,
                planes.subsample_x,
                planes.subsample_y,
                decoded.rotation_degrees,
                if planes.legacy_fallback_color_conversion {
                    "ffmpeg-fixed-point-709"
                } else {
                    "generic-yuv-matrix"
                },
            );
            Some(reports)
        } else {
            None
        };
        let coefficient_diagnostics = if max_delta > 1 {
            let filtered = crate::gpu_media::upload_video_planes_probe(planes, decoded.pts, 1)?
                .readback_image()?;
            let mut results = Vec::new();
            for (name, coefficients) in [
                ("current-bt709-matrix", None),
                (
                    "bt709-limited-code-coefficients",
                    Some([
                        1.164_383_5_f32,
                        1.792_741_1,
                        -0.213_248_61,
                        -0.532_909_33,
                        2.112_401_7,
                    ]),
                ),
            ] {
                let mut candidate_max = 0u8;
                let mut candidate_first = None;
                for (index, (samples, expected)) in filtered
                    .pixels
                    .iter()
                    .zip(legacy.rgba.chunks_exact(4))
                    .enumerate()
                {
                    let yy = samples[2] * 255.0;
                    let uu = samples[0] * 255.0;
                    let vv = samples[1] * 255.0;
                    let [red, green, blue] =
                        if let Some([y_scale, r_v, g_u, g_v, b_u]) = coefficients {
                            let luma = y_scale * (yy - 16.0);
                            [
                                luma + r_v * (vv - 128.0),
                                luma + g_u * (uu - 128.0) + g_v * (vv - 128.0),
                                luma + b_u * (uu - 128.0),
                            ]
                        } else {
                            let luma = (yy - 16.0) / 219.0;
                            let cb = (uu - 128.0) / 224.0;
                            let cr = (vv - 128.0) / 224.0;
                            [
                                (luma + 2.0 * (1.0 - 0.2126) * cr) * 255.0,
                                (luma
                                    - 2.0 * 0.0722 * (1.0 - 0.0722) / 0.7152 * cb
                                    - 2.0 * 0.2126 * (1.0 - 0.2126) / 0.7152 * cr)
                                    * 255.0,
                                (luma + 2.0 * (1.0 - 0.0722) * cb) * 255.0,
                            ]
                        };
                    let channels = [red, green, blue]
                        .map(|value| (value.clamp(0.0, 255.0) + 0.5).floor() as u8);
                    for channel in 0..3 {
                        let delta = channels[channel].abs_diff(expected[channel]);
                        if delta > candidate_max {
                            candidate_max = delta;
                            candidate_first = Some((
                                index as u32 % filtered.width,
                                index as u32 / filtered.width,
                                channel,
                                channels,
                                [expected[0], expected[1], expected[2]],
                                [samples[2], samples[0], samples[1]],
                            ));
                        }
                    }
                }
                results.push((name, candidate_max, candidate_first));
            }
            Some(results)
        } else {
            None
        };
        assert!(
            max_delta <= 1,
            "native AVFoundation YUV GPU conversion must match its legacy ImageGenerator PNG within one 8-bit code at {time:?} (actual PTS {:?}); max={max_delta}, first={first:?}, maximum={maximum:?}, maximum_neighborhood={maximum_neighborhood:?}, raw_oracle_diagnostic={raw_oracle_diagnostic:?}, profile_diagnostics={profile_diagnostics:?}, coefficient_diagnostics={coefficient_diagnostics:?}, matrix={}, transfer={}, chroma_location={}, rotation={}",
            decoded.pts,
            planes.matrix,
            planes.source_transfer,
            planes.chroma_location,
            decoded.rotation_degrees
        );
        Ok(decoded)
    }

    #[test]
    #[ignore = "requires host Metal GPU and configured FFmpeg tools; forces raw FFmpeg decode"]
    fn forced_ffmpeg_raw_video_conversion_matches_legacy_png_pixel_oracle() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        assert_forced_raw_conversion_matches_legacy_png(&path, Time::new(19, 12)?, 8..=usize::MAX)
    }

    #[test]
    #[ignore = "requires host Metal GPU and configured FFmpeg tools; forces raw FFmpeg decode"]
    fn forced_ffmpeg_flat_video_conversion_matches_legacy_png_pixel_oracle() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        assert_forced_raw_conversion_matches_legacy_png(&path, Time::new(0, 1)?, 1..=1)
    }

    #[test]
    #[ignore = "requires host Metal GPU and configured FFmpeg tools; generates a 10-bit FFV1 fixture"]
    fn forced_ffmpeg_yuv420p10_video_matches_legacy_png_pixel_oracle() -> Result<()> {
        let fixture = generated_yuv420p10_fixture()?;
        let decoded = force_ffmpeg_fallback(&fixture.video, Time::new(0, 1)?)?;
        let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
            return Err(crate::error(
                "TEST",
                "gpu-media.video-test",
                "10-bit fixture did not decode into original-format planes",
            ));
        };
        assert_eq!(planes.sample_bits, 10);
        assert_eq!((planes.subsample_x, planes.subsample_y), (2, 2));
        assert!(!planes.full_range);
        assert_eq!(planes.matrix, 1, "expected BT.709 matrix metadata");
        assert_eq!(planes.chroma_location, 1, "expected left chroma siting");
        for (mode, label) in [(1, "filtered YUV"), (2, "pretransfer RGB")] {
            let probe =
                crate::gpu_media::upload_video_planes_probe(planes, Time::new(0, 1)?, mode)?;
            let image = probe.readback_image()?;
            for (x, y) in [(0, 0), (63, 43), (13, 40), (57, 47)] {
                let pixel = image.pixels[(y * image.width + x) as usize];
                eprintln!(
                    "10-bit swscale probe {label} at ({x},{y}) = {pixel:?}; raw YUV={:?}",
                    raw_yuv_at(&decoded, x, y)
                );
            }
        }
        assert_forced_raw_conversion_matches_legacy_png(
            &fixture.video,
            Time::new(0, 1)?,
            8..=usize::MAX,
        )
    }

    #[test]
    #[ignore = "requires host Metal GPU and FFmpeg tools; generates a high-contrast 10-bit FFV1 fixture"]
    fn forced_ffmpeg_yuv420p10_extreme_video_matches_legacy_png_pixel_oracle() -> Result<()> {
        let fixture = generated_yuv420p10_extreme_fixture()?;
        let decoded = force_ffmpeg_fallback(&fixture.video, Time::new(0, 1)?)?;
        let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
            return Err(crate::error(
                "TEST",
                "gpu-media.video-test",
                "extreme 10-bit fixture did not decode into original-format planes",
            ));
        };
        assert_eq!(planes.sample_bits, 10);
        assert_eq!((planes.subsample_x, planes.subsample_y), (2, 2));
        assert!(!planes.full_range);
        assert_eq!(planes.matrix, 1);
        assert_eq!(planes.chroma_location, 1);
        assert_forced_raw_conversion_matches_legacy_png(
            &fixture.video,
            Time::new(0, 1)?,
            8..=usize::MAX,
        )
    }

    #[test]
    #[ignore = "requires host Metal GPU and configured FFmpeg tools; generates a 12-bit FFV1 fixture"]
    fn forced_ffmpeg_yuv420p12_video_matches_legacy_rgb48_pixel_oracle() -> Result<()> {
        let fixture = generated_yuv420p12_fixture()?;
        let decoded = force_ffmpeg_fallback(&fixture.video, Time::new(0, 1)?)?;
        let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
            return Err(crate::error(
                "TEST",
                "gpu-media.video-test",
                "12-bit fixture did not decode into original-format planes",
            ));
        };
        assert_eq!(planes.sample_bits, 12);
        assert_eq!((planes.subsample_x, planes.subsample_y), (2, 2));
        assert!(!planes.full_range);
        assert_eq!(planes.matrix, 1, "expected BT.709 matrix metadata");
        assert_eq!(planes.chroma_location, 1, "expected left chroma siting");
        assert_forced_raw_conversion_matches_legacy_png(
            &fixture.video,
            Time::new(0, 1)?,
            8..=usize::MAX,
        )
    }

    #[test]
    #[ignore = "requires host Metal GPU and configured FFmpeg tools; generates a 16-bit FFV1 fixture"]
    fn forced_ffmpeg_yuv420p16_video_matches_legacy_rgb48_pixel_oracle() -> Result<()> {
        let fixture = generated_yuv420p16_fixture()?;
        let decoded = force_ffmpeg_fallback(&fixture.video, Time::new(0, 1)?)?;
        let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
            return Err(crate::error(
                "TEST",
                "gpu-media.video-test",
                "16-bit fixture did not decode into original-format planes",
            ));
        };
        assert_eq!(planes.sample_bits, 16);
        assert_eq!((planes.subsample_x, planes.subsample_y), (2, 2));
        assert!(!planes.full_range);
        assert_eq!(planes.matrix, 1, "expected BT.709 matrix metadata");
        assert_eq!(planes.chroma_location, 1, "expected left chroma siting");
        assert_forced_raw_conversion_matches_legacy_png(
            &fixture.video,
            Time::new(0, 1)?,
            8..=usize::MAX,
        )
    }

    #[test]
    #[ignore = "requires host Metal GPU and configured FFmpeg tools; generates a high-contrast 16-bit FFV1 fixture"]
    fn forced_ffmpeg_yuv420p16_extreme_video_matches_legacy_rgb48_pixel_oracle() -> Result<()> {
        let fixture = generated_yuv420p16_extreme_fixture()?;
        let decoded = force_ffmpeg_fallback(&fixture.video, Time::new(0, 1)?)?;
        let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
            return Err(crate::error(
                "TEST",
                "gpu-media.video-test",
                "extreme 16-bit fixture did not decode into original-format planes",
            ));
        };
        assert_eq!(planes.sample_bits, 16);
        assert_eq!((planes.subsample_x, planes.subsample_y), (2, 2));
        assert!(!planes.full_range);
        assert_eq!(planes.matrix, 1);
        assert_eq!(planes.chroma_location, 1);
        assert_forced_raw_conversion_matches_legacy_png(
            &fixture.video,
            Time::new(0, 1)?,
            8..=usize::MAX,
        )
    }

    #[test]
    #[ignore = "requires host Metal GPU and configured FFmpeg tools; generates a 4:4:4 FFV1 fixture"]
    fn forced_ffmpeg_yuv444p8_video_matches_legacy_png_pixel_oracle() -> Result<()> {
        let fixture = generated_yuv444p8_fixture()?;
        let decoded = force_ffmpeg_fallback(&fixture.video, Time::new(0, 1)?)?;
        let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
            return Err(crate::error(
                "TEST",
                "gpu-media.video-test",
                "4:4:4 fixture did not decode into original-format planes",
            ));
        };
        assert_eq!(planes.sample_bits, 8);
        assert_eq!((planes.subsample_x, planes.subsample_y), (1, 1));
        assert!(!planes.full_range);
        assert_eq!(planes.matrix, 1, "expected BT.709 matrix metadata");
        assert_forced_raw_conversion_matches_legacy_png(
            &fixture.video,
            Time::new(0, 1)?,
            8..=usize::MAX,
        )
    }

    #[test]
    #[ignore = "requires host Metal GPU and configured FFmpeg tools; forces raw FFmpeg decode"]
    fn forced_ffmpeg_video_analysis_matches_legacy_png_admission_and_lanczos() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        for requested in [Time::new(19, 12)?] {
            let decoded = force_ffmpeg_fallback(&path, requested)?;
            let legacy_image = legacy_png_raster(&path, requested, 1920)?;
            let distinct = legacy_image
                .rgba
                .chunks_exact(4)
                .map(|pixel| [pixel[0], pixel[1], pixel[2]])
                .collect::<std::collections::HashSet<_>>();
            assert!(
                distinct.len() >= 8,
                "analysis oracle frame at {requested:?} has only {} distinct RGB colors",
                distinct.len()
            );
            let legacy = legacy_analysis_raster(legacy_image)?;
            let source = |identity: String, decoder: &str| crate::gpu_analysis::AnalysisSource {
                decode_identity: identity,
                requested_time: requested,
                actual_pts: decoded.pts,
                full_dimensions: decoded.full_size,
                pixel_aspect: decoded.pixel_aspect,
                orientation_degrees: 0,
                orientation_applied: true,
                decoder: decoder.into(),
            };
            for max_long_edge in [512, 640] {
                let expected = crate::gpu_analysis::prepare_rgb8_bounded(
                    &legacy,
                    source("legacy-png-analysis-oracle".into(), "ffmpeg-png-oracle"),
                    max_long_edge,
                    &std::sync::atomic::AtomicBool::new(false),
                )?;
                let actual = crate::gpu_analysis::prepare_video_rgb8_bounded(
                    &decoded,
                    source("forced-ffmpeg-analysis-input".into(), &decoded.decoder),
                    max_long_edge,
                    &std::sync::atomic::AtomicBool::new(false),
                )?;
                assert_eq!(actual.admission_dimensions, expected.admission_dimensions);
                assert_eq!(
                    (actual.width, actual.height),
                    (expected.width, expected.height)
                );
                let mut max_delta = 0u8;
                let mut mismatches = 0usize;
                let mut first = None;
                for (index, (a, b)) in actual.rgb.iter().zip(&expected.rgb).enumerate() {
                    let delta = a.abs_diff(*b);
                    max_delta = max_delta.max(delta);
                    if delta > 1 {
                        mismatches += 1;
                        first.get_or_insert((index, *a, *b));
                    }
                }
                let mut admission_max = 0u8;
                let mut admission_mismatches = 0usize;
                let mut admission_first = None;
                for (index, (actual_pixel, expected_pixel)) in actual
                    .admission_rgba8
                    .iter()
                    .zip(&expected.admission_rgba8)
                    .enumerate()
                {
                    for channel in 0..4 {
                        let delta = actual_pixel[channel].abs_diff(expected_pixel[channel]);
                        admission_max = admission_max.max(delta);
                        if delta != 0 {
                            admission_mismatches += 1;
                            admission_first.get_or_insert((
                                index,
                                channel,
                                actual_pixel[channel],
                                expected_pixel[channel],
                            ));
                        }
                    }
                }
                let mut source_max = 0u8;
                let mut source_mismatches = 0usize;
                let mut source_first = None;
                for (index, (actual_byte, expected_byte)) in actual
                    .source_input_bytes
                    .iter()
                    .zip(&expected.source_input_bytes)
                    .enumerate()
                {
                    let delta = actual_byte.abs_diff(*expected_byte);
                    source_max = source_max.max(delta);
                    if delta != 0 {
                        source_mismatches += 1;
                        source_first.get_or_insert((index, *actual_byte, *expected_byte));
                    }
                }
                let source_trace = source_first.map(|(byte_index, actual_byte, expected_byte)| {
                    let pixel_index = byte_index / 4;
                    let x = pixel_index as u32 % decoded.full_size[0];
                    let y = pixel_index as u32 / decoded.full_size[0];
                    let samples = raw_yuv_at(&decoded, x, y);
                    let plane = match &decoded.pixels {
                        DecodedVideoPixels::Planar(planes) => format!(
                            "bits={}, full_range={}, matrix={:?}, chroma_location={:?}, pts={:?}",
                            planes.sample_bits,
                            planes.full_range,
                            planes.matrix,
                            planes.chroma_location,
                            decoded.pts
                        ),
                        DecodedVideoPixels::Packed(_) => "packed input".into(),
                    };
                    format!(
                        "pixel=({x},{y}), channel={}, raw_yuv={samples:?}, gpu={actual_byte}, legacy_png={expected_byte}, {plane}",
                        byte_index % 4
                    )
                });
                assert_eq!(
                    source_mismatches, 0,
                    "raw FFmpeg source RGB bytes at {requested:?} must match the legacy PNG before thumbnailing: max={source_max}, first={source_trace:?}"
                );
                assert_eq!(
                    admission_mismatches, 0,
                    "raw FFmpeg admission thumbnail at {requested:?} must match the legacy PNG bytes: max={admission_max}, first={admission_first:?}"
                );
                assert_eq!(
                    mismatches, 0,
                    "raw FFmpeg analysis at {requested:?}, long edge {max_long_edge} differs from the legacy PNG admission/Lanczos oracle: final max={max_delta}, first={first:?}; raw RGB max={source_max}, differing bytes={source_mismatches}, first={source_trace:?}; admission max={admission_max}, differing channels={admission_mismatches}, first={admission_first:?}"
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires host Metal GPU and FFmpeg; validates the real raw-fallback scale, RGB conversion, and resident shot-signature chain"]
    fn native_fallback_video_scale_rgb_thumbnail_and_signature_match_legacy() -> Result<()> {
        use std::process::Command;

        fn fixture(label: &str, size: &str, sparse_vfr: bool) -> Result<(PathBuf, PathBuf)> {
            let token = format!(
                "afs-shot-clip-parity-{label}-{}-{}",
                std::process::id(),
                MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            );
            let directory = std::env::temp_dir().join(token);
            create_private_pdf_payload_dir(&directory).map_err(fail)?;
            let clip = directory.join("fixture.mp4");
            let ffmpeg = media_tool("AFS_FFMPEG", "ffmpeg")
                .ok_or_else(|| fail("FFmpeg is required for shot clip parity fixtures"))?;
            let input = format!("testsrc2=size={size}:rate=30:duration=0.21");
            let mut command = Command::new(ffmpeg);
            command.args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                &input,
            ]);
            if sparse_vfr {
                command.args([
                    "-vf",
                    "select='eq(n,0)+eq(n,1)+eq(n,4)+eq(n,5)'",
                    "-fps_mode",
                    "vfr",
                ]);
            }
            let output = command
                .args([
                    "-frames:v",
                    "6",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "medium",
                    "-bf",
                    "3",
                    "-pix_fmt",
                    "yuv420p",
                    "-video_track_timescale",
                    "30000",
                    "-color_range",
                    "tv",
                    "-colorspace",
                    "bt709",
                    "-color_primaries",
                    "bt709",
                    "-color_trc",
                    "bt709",
                    "-y",
                ])
                .arg(&clip)
                .output()
                .map_err(fail)?;
            if !output.status.success() || !clip.is_file() {
                let _ = std::fs::remove_dir_all(&directory);
                return Err(fail(String::from_utf8_lossy(&output.stderr)));
            }
            Ok((directory, clip))
        }

        fn ffmpeg_scaled_yuv420p(
            input: &[u8],
            source_width: u32,
            source_height: u32,
            target_width: u32,
            target_height: u32,
        ) -> Result<Vec<u8>> {
            use std::io::Write;
            use std::process::Stdio;
            let ffmpeg = media_tool("AFS_FFMPEG", "ffmpeg")
                .ok_or_else(|| fail("FFmpeg is required for the scaled-plane oracle"))?;
            let mut child = Command::new(ffmpeg)
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "yuv420p",
                    "-video_size",
                ])
                .arg(format!("{source_width}x{source_height}"))
                .args(["-i", "pipe:0", "-frames:v", "1", "-vf"])
                .arg(format!(
                    "scale={target_width}:{target_height}:flags=lanczos"
                ))
                .args(["-pix_fmt", "yuv420p", "-f", "rawvideo", "pipe:1"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(fail)?;
            child
                .stdin
                .take()
                .ok_or_else(|| fail("FFmpeg scaler stdin unavailable"))?
                .write_all(input)
                .map_err(fail)?;
            let output = child.wait_with_output().map_err(fail)?;
            if !output.status.success() {
                return Err(fail(String::from_utf8_lossy(&output.stderr)));
            }
            Ok(output.stdout)
        }

        fn gpu_scaled_yuv420p(
            planes: &crate::gpu_media::DecodedVideoPlanes,
            target_width: u32,
            target_height: u32,
        ) -> Result<Vec<u8>> {
            use wgpu::util::DeviceExt;
            let context = crate::gpu_context::shared().map_err(fail)?;
            let layout = crate::gpu_shot_scaler::yuv420p_scale_layout(
                planes.width,
                planes.height,
                target_width,
                target_height,
            )
            .map_err(fail)?;
            let mut source_bytes = planes.bytes.to_vec();
            source_bytes.resize(source_bytes.len().div_ceil(4) * 4, 0);
            let source = context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Shot clip scaled-plane diagnostic source"),
                    contents: &source_bytes,
                    usage: wgpu::BufferUsages::STORAGE,
                });
            let mut encoder =
                context
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("Shot clip scaled-plane diagnostic"),
                    });
            let scaled = crate::gpu_shot_scaler::encode_yuv420p_scale(
                &context,
                planes,
                &source,
                target_width,
                target_height,
                &|| false,
                &mut encoder,
            )
            .map_err(fail)?;
            let size = u64::from(layout.total_words) * 4;
            let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Shot clip scaled-plane diagnostic readback"),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_buffer_to_buffer(&scaled.bytes_as_words, 0, &readback, 0, size);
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
                    timeout: Some(Duration::from_secs(60)),
                })
                .map_err(fail)?;
            receiver
                .recv_timeout(Duration::from_secs(2))
                .map_err(fail)?
                .map_err(fail)?;
            let mapped = readback.slice(..).get_mapped_range().map_err(fail)?;
            let bytes = mapped
                .chunks_exact(4)
                .map(|word| {
                    let code = u32::from_le_bytes(word.try_into().unwrap());
                    u8::try_from(code).map_err(fail)
                })
                .collect::<Result<Vec<_>>>()?;
            drop(mapped);
            readback.unmap();
            Ok(bytes)
        }

        fn run_case(path: &Path, requested: Time, expected_pts: Time, label: &str) -> Result<()> {
            let item = ProjectItem {
                primitive: None,
                path_geometry: None,
                shape: None,
                path: Some(path.display().to_string()),
                duration: None,
                id: format!("shot-parity-{label}"),
                name: label.to_owned(),
                kind: "video".into(),
                size: [512.0, 512.0],
                color_linear: [1.0; 4],
            };
            let source_fingerprint = fingerprint(&item)?;
            let (legacy, identity) = analysis_frame(&item, requested)?;
            let decoded = force_ffmpeg_fallback(path, requested)?;
            let png = legacy_png_unthumbnailed_raster(path, requested, 1920)?;
            let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
                return Err(fail(format!("{label}: expected FFmpeg raw planar frame")));
            };

            // Establish the exact legacy source selection before examining GPU pixels.
            assert_eq!(identity.requested, requested, "{label} requested time");
            assert_eq!(
                identity.fingerprint, source_fingerprint,
                "{label} source fingerprint before upload"
            );
            assert!(
                same_rational_time(identity.pts, expected_pts),
                "{label} legacy selected PTS {:?}, expected {expected_pts:?}",
                identity.pts
            );
            assert!(
                same_rational_time(decoded.pts, identity.pts),
                "{label} raw FFmpeg PTS {:?} differs from legacy {:?}",
                decoded.pts,
                identity.pts
            );
            assert_eq!(decoded.decoder, "ffmpeg-fallback-raw-test");
            assert_eq!(
                decoded.full_size,
                [planes.width, planes.height],
                "{label} raw source dimensions"
            );
            assert_eq!(
                identity.full_size, decoded.full_size,
                "{label} legacy/raw full-frame metadata"
            );
            assert_eq!(
                identity.pixel_aspect.to_bits(),
                decoded.pixel_aspect.to_bits(),
                "{label} pixel aspect metadata"
            );
            assert_eq!(
                (planes.sample_bits, planes.subsample_x, planes.subsample_y),
                (8, 2, 2),
                "{label} supported raw-plane subset"
            );
            assert!(
                !planes.full_range,
                "{label} fixture must use limited-range YUV"
            );
            assert_eq!(
                planes.matrix, 1,
                "{label} fixture must use BT.709 matrix metadata"
            );
            assert_eq!(
                planes.chroma_location, 1,
                "{label} fixture must use left chroma siting"
            );
            assert!(
                identity.pixel_aspect.is_finite() && (identity.pixel_aspect - 1.0).abs() <= 1e-6,
                "{label} requires square pixels"
            );
            eprintln!("SHOT_CLIP_SOURCE label={label} requested={requested:?} legacy_pts={:?} raw_pts={:?} full={:?} decoded={}x{} raw_png={}x{} pixel_aspect={} matrix={} chroma={} sample_bits={} decoder={}", identity.pts, decoded.pts, identity.full_size, planes.width, planes.height, png.width, png.height, identity.pixel_aspect, planes.matrix, planes.chroma_location, planes.sample_bits, decoded.decoder);
            let expected_scaled_planes = ffmpeg_scaled_yuv420p(
                &planes.bytes,
                planes.width,
                planes.height,
                png.width,
                png.height,
            )?;
            let actual_scaled_planes = gpu_scaled_yuv420p(planes, png.width, png.height)?;
            assert_eq!(
                actual_scaled_planes.len(),
                expected_scaled_planes.len(),
                "{label} scaled YUV plane length"
            );
            let y_bytes = (png.width * png.height) as usize;
            let c_bytes = ((png.width / 2) * (png.height / 2)) as usize;
            for (plane, start, end) in [
                ("Y", 0, y_bytes),
                ("U", y_bytes, y_bytes + c_bytes),
                ("V", y_bytes + c_bytes, y_bytes + 2 * c_bytes),
            ] {
                let actual = &actual_scaled_planes[start..end];
                let expected = &expected_scaled_planes[start..end];
                let first = actual.iter().zip(expected).position(|(a, b)| a != b);
                let differences = actual.iter().zip(expected).filter(|(a, b)| a != b).count();
                let max_delta = actual
                    .iter()
                    .zip(expected)
                    .map(|(a, b)| a.abs_diff(*b))
                    .max()
                    .unwrap_or(0);
                eprintln!("SHOT_CLIP_SCALED_YUV label={label} plane={plane} bytes={} differences={differences} max_code_delta={max_delta} first={first:?}", actual.len());
            }
            assert_eq!(
                actual_scaled_planes, expected_scaled_planes,
                "{label} GPU-scaled Y/U/V bytes differ from FFmpeg Lanczos before color conversion"
            );
            let width = png.width;
            let height = png.height;
            let expected_analysis_size =
                crate::gpu_particle_pixels::legacy_thumbnail_dimensions(width, height)
                    .ok_or_else(|| fail(format!("{label} invalid legacy thumbnail extent")))?;
            if label == "portrait-vfr" {
                assert_eq!([width, height], [1080, 1920], "portrait raw PNG dimensions");
                assert_eq!(
                    expected_analysis_size,
                    [608, 1080],
                    "portrait analysis thumbnail dimensions"
                );
            }
            assert_eq!(
                [legacy.width, legacy.height],
                expected_analysis_size,
                "{label} legacy analysis frame must use the ImageCrate thumbnail extent"
            );
            let png_image = image::RgbaImage::from_raw(width, height, png.rgba.clone())
                .ok_or_else(|| fail(format!("{label} invalid FFmpeg PNG raster")))?;
            let expected_thumbnail = image::DynamicImage::ImageRgba8(png_image)
                .thumbnail_exact(expected_analysis_size[0], expected_analysis_size[1])
                .to_rgba8()
                .into_raw();
            assert_eq!(legacy.rgba, expected_thumbnail, "{label} legacy analysis raster differs from the independent ImageCrate thumbnail oracle");

            let encoded_source = crate::gpu_shot_analysis::upload_fallback_yuv420p_encoded_test(
                planes,
                width,
                height,
                identity.pts,
                &|| false,
            )?;
            let source_image = encoded_source.readback_image()?;
            assert_eq!(
                [source_image.width, source_image.height],
                [width, height],
                "{label} scaled source extent"
            );
            let mut first_rgb_difference = None;
            let mut maximum_rgb_difference = 0u8;
            let mut different_rgb_channels = 0usize;
            for (index, expected) in png.rgba.chunks_exact(4).enumerate() {
                for (channel, expected_code) in expected.iter().enumerate() {
                    let actual =
                        (source_image.pixels[index][channel].clamp(0.0, 1.0) * 255.0).round() as u8;
                    let difference = actual.abs_diff(*expected_code);
                    maximum_rgb_difference = maximum_rgb_difference.max(difference);
                    if difference != 0 {
                        different_rgb_channels += 1;
                        first_rgb_difference.get_or_insert((
                            index,
                            channel,
                            actual,
                            expected[channel],
                        ));
                    }
                }
            }
            eprintln!("SHOT_CLIP_SCALED_RGB label={label} max_code_delta={maximum_rgb_difference} differing_channels={different_rgb_channels} first_difference={first_rgb_difference:?}");
            assert_eq!(
                maximum_rgb_difference, 0,
                "{label} GPU scaled RGB differs byte-for-byte before thumbnail"
            );

            // Exercise the production resident sequence again without any CPU pixel hop:
            // GPU plane scale/conversion -> encoded RGB texture -> ImageCrate thumbnail.
            let thumbnail = crate::gpu_shot_analysis::upload_fallback_yuv420p_analysis_thumbnail(
                planes,
                width,
                height,
                identity.pts,
                &|| false,
            )?;
            let thumbnail_frame = thumbnail.as_frame();
            assert_eq!(
                [thumbnail_frame.width(), thumbnail_frame.height()],
                expected_analysis_size,
                "{label} resident thumbnail extent"
            );
            let thumbnail_image = thumbnail_frame.readback_image()?;
            assert_eq!(
                [thumbnail_image.width, thumbnail_image.height],
                expected_analysis_size
            );
            let gpu_thumbnail = thumbnail_image
                .pixels
                .into_iter()
                .flat_map(|pixel| pixel.map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8))
                .collect::<Vec<_>>();
            assert_eq!(gpu_thumbnail, expected_thumbnail, "{label} resident GPU thumbnail differs byte-for-byte from legacy ImageCrate thumbnail");
            assert_eq!(
                gpu_thumbnail, legacy.rgba,
                "{label} resident GPU thumbnail differs from legacy analysis raster"
            );
            let (signature, stats) =
                crate::gpu_shot_analysis::analyze_encoded_frame(&thumbnail, None, 0.15, None)?;
            assert!(
                stats.is_none(),
                "{label} first frame should not return comparison stats"
            );
            let actual_signature = signature.read_packed_rgb_for_test()?;
            let mut expected_signature = Vec::with_capacity(64 * 36);
            for gy in 0..36usize {
                for gx in 0..64usize {
                    let px = (((2 * gx + 1) * legacy.width as usize) / 128)
                        .min(legacy.width as usize - 1);
                    let py = (((2 * gy + 1) * legacy.height as usize) / 72)
                        .min(legacy.height as usize - 1);
                    let offset = (py * legacy.width as usize + px) * 4;
                    expected_signature.push(
                        u32::from(legacy.rgba[offset])
                            | (u32::from(legacy.rgba[offset + 1]) << 8)
                            | (u32::from(legacy.rgba[offset + 2]) << 16),
                    );
                }
            }
            assert_eq!(
                actual_signature, expected_signature,
                "{label} resident GPU shot signature differs from legacy center samples"
            );
            assert_eq!(
                fingerprint(&item)?,
                source_fingerprint,
                "{label} source changed during GPU processing"
            );
            eprintln!("SHOT_CLIP_PARITY label={label} requested={requested:?} pts={:?} full={:?} scaled={}x{} analysis={}x{} rgb_pixels={} signature_samples={}", identity.pts, identity.full_size, width, height, thumbnail_frame.width(), thumbnail_frame.height(), width as usize * height as usize, actual_signature.len());
            Ok(())
        }

        let cases = [
            (
                "landscape-downscale",
                "2560x1440",
                false,
                Time::new(1, 24)?,
                Time::new(2, 30)?,
            ),
            (
                "portrait-vfr",
                "1080x1920",
                true,
                Time::new(2, 30)?,
                Time::new(4, 30)?,
            ),
            (
                "uhd-input",
                "3840x2160",
                false,
                Time::new(1, 24)?,
                Time::new(2, 30)?,
            ),
        ];
        for (label, size, sparse_vfr, request, expected_pts) in cases {
            let (directory, path) = fixture(label, size, sparse_vfr)?;
            match run_case(&path, request, expected_pts, label) {
                Ok(()) => {
                    let _ = std::fs::remove_dir_all(directory);
                }
                Err(failure) => {
                    eprintln!(
                        "SHOT_CLIP_FIXTURE_PRESERVED label={label} directory={}",
                        directory.display()
                    );
                    return Err(failure);
                }
            }
        }
        Ok(())
    }
}

fn run_native_helper(args: &[String]) -> Result<Vec<u8>> {
    run_native_helper_cancelable(args, &|| false)
}

fn run_native_helper_cancelable(args: &[String], cancelled: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    run_native_helper_cancelable_limited(args, cancelled, 128 * 1024 * 1024)
}

fn run_native_helper_cancelable_limited(
    args: &[String],
    cancelled: &dyn Fn() -> bool,
    output_limit: u64,
) -> Result<Vec<u8>> {
    if cancelled() {
        return Err(error("CANCELLED", "media.helper", "cancelled"));
    }
    let helper = crate::movie::helper().ok_or_else(|| fail("macOS media helper unavailable"))?;
    let mut command = Command::new(helper);
    command.args(args).stdin(Stdio::null());
    run_native_helper_command_bounded(
        &mut command,
        cancelled,
        output_limit,
        Duration::from_secs(30),
    )
}

fn run_native_helper_command_bounded(
    command: &mut Command,
    cancelled: &dyn Fn() -> bool,
    output_limit: u64,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let token = format!(
        "aetherflow-media-{}-{}-{}",
        std::process::id(),
        MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let stdout_path = std::env::temp_dir().join(format!("{token}.stdout"));
    let stderr_path = std::env::temp_dir().join(format!("{token}.stderr"));
    let stdout = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stdout_path)
        .map_err(fail)?;
    let stderr = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stderr_path)
    {
        Ok(file) => file,
        Err(error) => {
            let _ = std::fs::remove_file(&stdout_path);
            return Err(fail(error));
        }
    };
    command
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = std::fs::remove_file(&stdout_path);
            let _ = std::fs::remove_file(&stderr_path);
            return Err(fail(error));
        }
    };
    let start = Instant::now();
    let status = loop {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&stdout_path);
            let _ = std::fs::remove_file(&stderr_path);
            return Err(error("CANCELLED", "media.helper", "cancelled"));
        }
        let output_bytes = std::fs::metadata(&stdout_path)
            .map(|metadata| metadata.len())
            .and_then(|stdout_len| {
                std::fs::metadata(&stderr_path)
                    .map(|metadata| stdout_len.saturating_add(metadata.len()))
            });
        match output_bytes {
            Ok(bytes) if bytes > output_limit => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&stdout_path);
                let _ = std::fs::remove_file(&stderr_path);
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "media.helper",
                    "native helper stdout and stderr exceed their combined output limit",
                ));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&stdout_path);
                let _ = std::fs::remove_file(&stderr_path);
                return Err(fail(error));
            }
            _ => {}
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&stdout_path);
                let _ = std::fs::remove_file(&stderr_path);
                return Err(fail(error));
            }
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&stdout_path);
            let _ = std::fs::remove_file(&stderr_path);
            return Err(fail("media helper timed out"));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let stdout = std::fs::read(&stdout_path).map_err(fail);
    let stderr = std::fs::read(&stderr_path).map_err(fail);
    let _ = std::fs::remove_file(&stdout_path);
    let _ = std::fs::remove_file(&stderr_path);
    let stdout = stdout?;
    let stderr = stderr?;
    if !status.success() {
        return Err(fail(String::from_utf8_lossy(&stderr)));
    }
    Ok(stdout)
}

#[cfg(all(test, unix))]
mod native_helper_spool_tests {
    use super::*;

    #[test]
    fn helper_stderr_warning_does_not_contaminate_json_stdout() {
        let mut command = Command::new("sh");
        command.args([
            "-c",
            "printf '{\"ok\":true}\\n'; printf 'Quartz warning\\n' >&2",
        ]);
        let stdout = run_native_helper_command_bounded(
            &mut command,
            &|| false,
            1024,
            Duration::from_secs(2),
        )
        .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&stdout).unwrap();
        assert_eq!(json["ok"], true);
    }

    #[test]
    fn helper_spool_limit_covers_stdout_and_stderr() {
        let mut command = Command::new("sh");
        command.args(["-c", "printf 1234567890; printf abcdefghij >&2"]);
        let error =
            run_native_helper_command_bounded(&mut command, &|| false, 12, Duration::from_secs(2))
                .unwrap_err();
        assert_eq!(error.code, "LIMIT_EXCEEDED");
    }
}

/// Resolve FFmpeg tools without assuming a login-shell PATH (GUI applications
/// commonly inherit a shorter environment than Terminal-launched processes).
fn media_tool(variable: &str, name: &str) -> Option<PathBuf> {
    let valid = |path: PathBuf| path.is_file().then_some(path);
    // Explicit paths stay authoritative. PATH entries on Windows contain .exe
    // files, while callers use the same logical tool names on both platforms.
    let executable_name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if let Some(path) = std::env::var_os(variable).map(PathBuf::from) {
        return valid(path);
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&paths) {
            if let Some(path) = valid(directory.join(&executable_name)) {
                return Some(path);
            }
        }
    }
    ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"]
        .into_iter()
        .find_map(|directory| valid(Path::new(directory).join(&executable_name)))
}

fn media_command(executable: &Path) -> Command {
    let mut command = Command::new(executable);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A GUI launch has no console to inherit. Keep per-frame FFmpeg
        // processes from opening console windows over the Viewer.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn run_media_tool_bounded(
    command: &mut Command,
    output_limit: u64,
    cancelled: &dyn Fn() -> bool,
    timeout: Duration,
) -> Result<std::process::Output> {
    let token = format!(
        "aetherflow-tool-{}-{}-{}",
        std::process::id(),
        MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let stdout_path = std::env::temp_dir().join(format!("{token}.out"));
    let stderr_path = std::env::temp_dir().join(format!("{token}.err"));
    let stdout = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stdout_path)
        .map_err(fail)?;
    let stderr = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stderr_path)
    {
        Ok(file) => file,
        Err(error) => {
            let _ = std::fs::remove_file(&stdout_path);
            return Err(fail(error));
        }
    };
    command
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = std::fs::remove_file(&stdout_path);
            let _ = std::fs::remove_file(&stderr_path);
            return Err(fail(error));
        }
    };
    let started = Instant::now();
    let status = loop {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&stdout_path);
            let _ = std::fs::remove_file(&stderr_path);
            return Err(error(
                "CANCELLED",
                "media.tool",
                "external media operation cancelled",
            ));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&stdout_path);
                let _ = std::fs::remove_file(&stderr_path);
                return Err(fail(error));
            }
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&stdout_path);
            let _ = std::fs::remove_file(&stderr_path);
            return Err(error(
                "MEDIA_TIMEOUT",
                "media.tool",
                "external media operation timed out",
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let stdout_len = std::fs::metadata(&stdout_path).map_err(fail)?.len();
    let stderr_len = std::fs::metadata(&stderr_path).map_err(fail)?.len();
    if stdout_len > output_limit || stderr_len > 2 * 1024 * 1024 {
        let _ = std::fs::remove_file(&stdout_path);
        let _ = std::fs::remove_file(&stderr_path);
        return Err(error(
            "LIMIT_EXCEEDED",
            "media.tool",
            "external media tool output exceeds its bound",
        ));
    }
    let stdout = std::fs::read(&stdout_path).map_err(fail);
    let stderr = std::fs::read(&stderr_path).map_err(fail);
    let _ = std::fs::remove_file(&stdout_path);
    let _ = std::fs::remove_file(&stderr_path);
    Ok(std::process::Output {
        status,
        stdout: stdout?,
        stderr: stderr?,
    })
}

fn fallback_probe(path: &str) -> Result<Vec<u8>> {
    let ffprobe = media_tool("AFS_FFPROBE", "ffprobe")
        .ok_or_else(|| fail("ffprobe is unavailable; install FFmpeg or configure AFS_FFPROBE"))?;
    let result = media_command(&ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type,avg_frame_rate,duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(fail)?;
    if !result.status.success() {
        return Err(fail(String::from_utf8_lossy(&result.stderr)));
    }
    let probe: serde_json::Value = serde_json::from_slice(&result.stdout).map_err(fail)?;
    let streams = probe["streams"]
        .as_array()
        .ok_or_else(|| fail("ffprobe returned no streams array"))?;
    let video = streams
        .iter()
        .find(|stream| stream["codec_type"].as_str() == Some("video"));
    let audio = streams
        .iter()
        .any(|stream| stream["codec_type"].as_str() == Some("audio"));
    let duration = probe["format"]["duration"]
        .as_str()
        .and_then(|value| value.parse::<f64>().ok())
        .or_else(|| {
            streams
                .iter()
                .filter_map(|stream| stream["duration"].as_str()?.parse::<f64>().ok())
                .reduce(f64::max)
        })
        .ok_or_else(|| fail("ffprobe did not report a finite media duration"))?;
    if !duration.is_finite() || duration <= 0. || duration > 86400. {
        return Err(fail("ffprobe reported an unsupported media duration"));
    }
    let mut result = serde_json::json!({
        "duration": duration,
        "video": video.is_some(),
        "audio": audio,
    });
    if let Some(fps) = video
        .and_then(|stream| stream["avg_frame_rate"].as_str())
        .and_then(parse_ratio)
        .filter(|fps| fps.is_finite() && *fps > 0.)
    {
        result["fps"] = serde_json::json!(fps);
    }
    serde_json::to_vec(&result).map_err(fail)
}

fn parse_ratio(value: &str) -> Option<f64> {
    let (numerator, denominator) = value.split_once('/')?;
    let numerator = numerator.parse::<f64>().ok()?;
    let denominator = denominator.parse::<f64>().ok()?;
    (denominator != 0.).then_some(numerator / denominator)
}

#[derive(Clone, Copy, Debug)]
struct FallbackPixelLayout {
    sample_bits: u8,
    subsample_x: u8,
    subsample_y: u8,
    interleaved_chroma: bool,
    uv_reversed: bool,
    msb_aligned: bool,
    big_endian: bool,
    planar_rgb: bool,
    has_alpha: bool,
    force_full_range: bool,
}

#[derive(Clone, Copy, Debug)]
enum FallbackVideoLayout {
    Yuv(FallbackPixelLayout),
    Packed {
        channels: u32,
        sample_bits: u32,
        channel_order: crate::gpu_media::ChannelOrder,
        alpha_mode: crate::gpu_media::AlphaMode,
    },
}

fn fallback_layout_has_no_yuv_matrix(layout: FallbackVideoLayout) -> bool {
    match layout {
        FallbackVideoLayout::Yuv(pixel_layout) => pixel_layout.planar_rgb,
        // FFmpeg may report color_space for packed RGB, but that field is a
        // YCbCr matrix tag and does not transform packed samples.
        FallbackVideoLayout::Packed { .. } => true,
    }
}

fn fallback_video_layout(pixel_format: &str) -> Option<FallbackVideoLayout> {
    if let Some(layout) = fallback_yuv_layout(pixel_format) {
        return Some(FallbackVideoLayout::Yuv(layout));
    }
    let (channels, sample_bits, channel_order, alpha_mode) = match pixel_format {
        "rgb24" => (
            3,
            8,
            crate::gpu_media::ChannelOrder::Native,
            crate::gpu_media::AlphaMode::Opaque,
        ),
        "bgr24" => (
            3,
            8,
            crate::gpu_media::ChannelOrder::Bgr,
            crate::gpu_media::AlphaMode::Opaque,
        ),
        "rgba" => (
            4,
            8,
            crate::gpu_media::ChannelOrder::Native,
            crate::gpu_media::AlphaMode::Straight,
        ),
        "bgra" => (
            4,
            8,
            crate::gpu_media::ChannelOrder::Bgra,
            crate::gpu_media::AlphaMode::Straight,
        ),
        "gray" => (
            1,
            8,
            crate::gpu_media::ChannelOrder::Native,
            crate::gpu_media::AlphaMode::Opaque,
        ),
        "gray16le" => (
            1,
            16,
            crate::gpu_media::ChannelOrder::Native,
            crate::gpu_media::AlphaMode::Opaque,
        ),
        "rgb48le" => (
            3,
            16,
            crate::gpu_media::ChannelOrder::Native,
            crate::gpu_media::AlphaMode::Opaque,
        ),
        "rgba64le" => (
            4,
            16,
            crate::gpu_media::ChannelOrder::Native,
            crate::gpu_media::AlphaMode::Straight,
        ),
        _ => return None,
    };
    Some(FallbackVideoLayout::Packed {
        channels,
        sample_bits,
        channel_order,
        alpha_mode,
    })
}

fn fallback_yuv_layout(pixel_format: &str) -> Option<FallbackPixelLayout> {
    if pixel_format == "nv12" {
        return Some(FallbackPixelLayout {
            sample_bits: 8,
            subsample_x: 2,
            subsample_y: 2,
            interleaved_chroma: true,
            uv_reversed: false,
            msb_aligned: false,
            big_endian: false,
            planar_rgb: false,
            has_alpha: false,
            force_full_range: false,
        });
    }
    if pixel_format == "p010le" {
        return Some(FallbackPixelLayout {
            sample_bits: 10,
            subsample_x: 2,
            subsample_y: 2,
            interleaved_chroma: true,
            uv_reversed: false,
            msb_aligned: true,
            big_endian: false,
            planar_rgb: false,
            has_alpha: false,
            force_full_range: false,
        });
    }
    let (planar_rgb, planar_alpha, rgb_suffix) =
        if let Some(suffix) = pixel_format.strip_prefix("gbrap") {
            (true, true, suffix)
        } else if let Some(suffix) = pixel_format.strip_prefix("gbrp") {
            (true, false, suffix)
        } else {
            (false, false, "")
        };
    if planar_rgb {
        let (sample_bits, big_endian) = parse_planar_rgb_depth(rgb_suffix)?;
        return Some(FallbackPixelLayout {
            sample_bits,
            subsample_x: 1,
            subsample_y: 1,
            interleaved_chroma: false,
            uv_reversed: false,
            msb_aligned: false,
            big_endian,
            planar_rgb: true,
            has_alpha: planar_alpha,
            force_full_range: true,
        });
    }
    let (body, force_full_range, prefix_alpha) =
        if let Some(body) = pixel_format.strip_prefix("yuva") {
            (body, false, true)
        } else if let Some(body) = pixel_format.strip_prefix("yuvj") {
            (body, true, false)
        } else {
            (pixel_format.strip_prefix("yuv")?, false, false)
        };
    let (subsampling, suffix) = [
        ("444", (1, 1)),
        ("422", (2, 1)),
        ("420", (2, 2)),
        ("411", (4, 1)),
        ("410", (4, 4)),
    ]
    .into_iter()
    .find_map(|(prefix, subsampling)| {
        body.strip_prefix(prefix)
            .map(|suffix| (subsampling, suffix))
    })?;
    let suffix = suffix.strip_prefix('p')?;
    let (has_alpha, suffix) = if prefix_alpha {
        (true, suffix)
    } else if let Some(suffix) = suffix.strip_prefix('a') {
        (true, suffix)
    } else {
        (false, suffix)
    };
    let (sample_bits, big_endian) = if suffix.is_empty() || suffix == "le" {
        (8, false)
    } else if let Some(depth) = suffix.strip_suffix("le") {
        (depth.parse::<u8>().ok()?, false)
    } else if let Some(depth) = suffix.strip_suffix("be") {
        (depth.parse::<u8>().ok()?, true)
    } else {
        return None;
    };
    if !matches!(sample_bits, 8 | 9 | 10 | 12 | 14 | 16) {
        return None;
    }
    Some(FallbackPixelLayout {
        sample_bits,
        subsample_x: subsampling.0,
        subsample_y: subsampling.1,
        interleaved_chroma: false,
        uv_reversed: false,
        msb_aligned: false,
        big_endian,
        planar_rgb: false,
        has_alpha,
        force_full_range,
    })
}

fn parse_planar_rgb_depth(suffix: &str) -> Option<(u8, bool)> {
    if suffix.is_empty() {
        return Some((8, false));
    }
    let (depth, big_endian) = if let Some(depth) = suffix.strip_suffix("le") {
        (depth, false)
    } else if let Some(depth) = suffix.strip_suffix("be") {
        (depth, true)
    } else {
        return None;
    };
    let bits = depth.parse::<u8>().ok()?;
    matches!(bits, 8 | 9 | 10 | 12 | 14 | 16).then_some((bits, big_endian))
}

#[cfg(test)]
mod raw_video_layout_tests {
    use super::*;

    #[test]
    fn ffmpeg_raw_video_layout_keeps_packed_and_planar_formats_explicit() {
        let FallbackVideoLayout::Yuv(nv12) = fallback_video_layout("nv12").unwrap() else {
            panic!("NV12 must remain semi-planar");
        };
        assert_eq!(
            (nv12.sample_bits, nv12.subsample_x, nv12.subsample_y),
            (8, 2, 2)
        );
        assert!(nv12.interleaved_chroma);

        let FallbackVideoLayout::Yuv(p010) = fallback_video_layout("p010le").unwrap() else {
            panic!("P010 must remain semi-planar");
        };
        assert_eq!(p010.sample_bits, 10);
        assert!(p010.msb_aligned);
        assert!(p010.interleaved_chroma);

        let FallbackVideoLayout::Yuv(yuva) = fallback_video_layout("yuva420p10le").unwrap() else {
            panic!("YUVA must retain its alpha plane");
        };
        assert!(yuva.has_alpha);
        assert_eq!(yuva.sample_bits, 10);

        let FallbackVideoLayout::Packed {
            channels,
            channel_order,
            alpha_mode,
            ..
        } = fallback_video_layout("bgr24").unwrap()
        else {
            panic!("BGR24 must remain a packed BGR payload");
        };
        assert_eq!(channels, 3);
        assert_eq!(channel_order, crate::gpu_media::ChannelOrder::Bgr);
        assert_eq!(alpha_mode, crate::gpu_media::AlphaMode::Opaque);

        for (pixel_format, sample_bits, big_endian, planar_rgb, alpha) in [
            ("yuv420p10be", 10, true, false, false),
            ("yuv444p12be", 12, true, false, false),
            ("yuva422p14be", 14, true, false, true),
            ("gbrp", 8, false, true, false),
            ("gbrp10le", 10, false, true, false),
            ("gbrp12be", 12, true, true, false),
            ("gbrp16le", 16, false, true, false),
            ("gbrap10le", 10, false, true, true),
        ] {
            let FallbackVideoLayout::Yuv(layout) = fallback_video_layout(pixel_format).unwrap()
            else {
                panic!("{pixel_format} must remain planar");
            };
            assert_eq!(layout.sample_bits, sample_bits, "{pixel_format}");
            assert_eq!(layout.big_endian, big_endian, "{pixel_format}");
            assert_eq!(layout.planar_rgb, planar_rgb, "{pixel_format}");
            assert_eq!(layout.has_alpha, alpha, "{pixel_format}");
        }
        let gbr = fallback_video_layout("gbrp").unwrap();
        assert!(fallback_layout_has_no_yuv_matrix(gbr));
        assert_eq!(
            ffmpeg_video_matrix_code(Some("bt2020nc"), fallback_layout_has_no_yuv_matrix(gbr))
                .unwrap(),
            0,
            "GBR planes are already RGB and do not use a YCbCr matrix"
        );

        let yuv = fallback_video_layout("yuv420p").unwrap();
        assert!(!fallback_layout_has_no_yuv_matrix(yuv));
        assert_eq!(
            ffmpeg_video_matrix_code(Some("bt2020nc"), fallback_layout_has_no_yuv_matrix(yuv))
                .unwrap(),
            2,
            "YUV keeps its recognized matrix"
        );

        let packed = fallback_video_layout("rgb24").unwrap();
        assert!(fallback_layout_has_no_yuv_matrix(packed));
        for tag in [Some("bt709"), Some("bt2020nc"), Some("gbr"), None] {
            assert_eq!(
                ffmpeg_video_matrix_code(tag, fallback_layout_has_no_yuv_matrix(packed)).unwrap(),
                0,
                "Packed RGB does not interpret YCbCr matrix metadata"
            );
        }

        assert!(fallback_video_layout("gbrp11be").is_none());
        assert!(fallback_video_layout("yuv420p10xx").is_none());
    }
}

fn fallback_frame(path: &str, time: Time, output: &Path) -> Result<Vec<u8>> {
    fallback_frame_limited(path, time, output, 1920)
}

fn fallback_frame_limited(
    path: &str,
    time: Time,
    output: &Path,
    max_dimension: u32,
) -> Result<Vec<u8>> {
    let ffmpeg = media_tool("AFS_FFMPEG", "ffmpeg")
        .ok_or_else(|| fail("ffmpeg is unavailable; install FFmpeg or configure AFS_FFMPEG"))?;
    let ffprobe = media_tool("AFS_FFPROBE", "ffprobe")
        .ok_or_else(|| fail("ffprobe is unavailable; install FFmpeg or configure AFS_FFPROBE"))?;
    let metadata = media_command(&ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,time_base,sample_aspect_ratio:stream_side_data=rotation",
            "-show_streams",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(fail)?;
    if !metadata.status.success() {
        return Err(fail(String::from_utf8_lossy(&metadata.stderr)));
    }
    let metadata: serde_json::Value = serde_json::from_slice(&metadata.stdout).map_err(fail)?;
    let stream = metadata["streams"]
        .as_array()
        .and_then(|streams| streams.first())
        .ok_or_else(|| fail("ffprobe found no video stream"))?;
    let width = stream["width"]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| fail("ffprobe returned an invalid video width"))?;
    let height = stream["height"]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| fail("ffprobe returned an invalid video height"))?;
    let time_base = stream["time_base"]
        .as_str()
        .and_then(parse_ratio)
        .filter(|value| value.is_finite() && *value > 0.)
        .ok_or_else(|| fail("ffprobe returned an invalid video time base"))?;
    let (time_base_num, time_base_den) = stream["time_base"]
        .as_str()
        .and_then(|value| value.split_once('/'))
        .and_then(|(n, d)| Some((n.parse::<i64>().ok()?, d.parse::<i64>().ok()?)))
        .ok_or_else(|| fail("ffprobe returned an invalid video time base"))?;
    let pixel_aspect = stream["sample_aspect_ratio"]
        .as_str()
        .and_then(parse_ratio)
        .filter(|value| value.is_finite() && *value > 0.)
        .unwrap_or(1.);
    let rotation = stream["side_data_list"]
        .as_array()
        .and_then(|side_data| {
            side_data
                .iter()
                .find_map(|entry| entry["rotation"].as_f64())
        })
        .unwrap_or(0.)
        .rem_euclid(360.);
    let quarter_turns = (rotation / 90.).round() as i32;
    let (full_width, full_height) = if quarter_turns.rem_euclid(2) == 1 {
        (height, width)
    } else {
        (width, height)
    };
    if max_dimension == 8192 && (full_width > 8192 || full_height > 8192) {
        return Err(fail(
            "Video source exceeds the full-resolution GPU raster bound",
        ));
    }
    let seek = time.seconds();
    if !seek.is_finite() || !(0. ..=86400.).contains(&seek) {
        return Err(fail("Requested video time is outside the supported range"));
    }
    if max_dimension == 0 || max_dimension > 8192 {
        return Err(fail("Unsupported fallback video raster bound"));
    }
    let divisible = if max_dimension == 8192 { 1 } else { 2 };
    let filter = format!(
        "scale=w='min({max_dimension},iw)':h='min({max_dimension},ih)':force_original_aspect_ratio=decrease:force_divisible_by={divisible}:flags=lanczos,setsar=1,showinfo"
    );
    let decoded = media_command(&ffmpeg)
        .args([
            "-hide_banner",
            "-nostats",
            "-loglevel",
            "info",
            "-copyts",
            "-ss",
        ])
        .arg(format!("{seek:.9}"))
        .args([
            "-i",
            path,
            "-map",
            "0:v:0",
            "-vf",
            &filter,
            "-frames:v",
            "1",
            "-fps_mode",
            "passthrough",
            "-update",
            "1",
            "-y",
        ])
        .arg(output)
        .output()
        .map_err(fail)?;
    if !decoded.status.success() || !output.is_file() {
        return Err(fail(String::from_utf8_lossy(&decoded.stderr)));
    }
    let pts = decoded
        .stderr
        .split(|byte| *byte == b'\n')
        .find_map(|line| {
            let line = std::str::from_utf8(line).ok()?;
            let start = line.find(" pts:")? + " pts:".len();
            line[start..].split_whitespace().next()?.parse::<i64>().ok()
        })
        .ok_or_else(|| fail("ffmpeg decoded the frame but did not report its PTS"))?;
    if time_base_num <= 0 || time_base_den <= 0 || time_base.is_infinite() {
        return Err(fail("ffprobe returned an unsupported time base"));
    }
    let pts = Time::new(
        pts.checked_mul(time_base_num)
            .ok_or_else(|| fail("decoded frame PTS overflow"))?,
        time_base_den,
    )?;
    serde_json::to_vec(&serde_json::json!({
        "pts": pts,
        "fullWidth": full_width,
        "fullHeight": full_height,
        "pixelAspect": pixel_aspect,
        "decoder": "ffmpeg-fallback",
    }))
    .map_err(fail)
}

type RawVideoFrameSelection = (DecodedVideoPixels, Time, f64, u16, [u32; 2], [u32; 2]);

fn fallback_raw_video_frame(
    path: &str,
    time: Time,
    cancelled: &dyn Fn() -> bool,
    timeout: Duration,
) -> Result<RawVideoFrameSelection> {
    fallback_raw_video_window(path, std::slice::from_ref(&time), cancelled, timeout)?
        .pop().ok_or_else(|| fail("FFmpeg omitted the requested frame"))
}

/// Single frames retain old seek semantics. Multi-frame windows opt into
/// ProRes 4444 only, and require every decoded presentation timestamp exact.
fn fallback_raw_video_window(
    path: &str,
    requested: &[Time],
    cancelled: &dyn Fn() -> bool,
    timeout: Duration,
) -> Result<Vec<RawVideoFrameSelection>> {
    let [time, ..] = requested else { return Err(fail("No video frames requested")); };
    let time = time.validated()?;
    let batching = requested.len() > 1;
    if requested.len() > 4 {
        return Err(error("LIMIT_EXCEEDED", "media.video", "raw decode window has too many frames"));
    }
    if cancelled() {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    let ffmpeg = media_tool("AFS_FFMPEG", "ffmpeg")
        .ok_or_else(|| fail("ffmpeg is unavailable; install FFmpeg or configure AFS_FFMPEG"))?;
    let ffprobe = media_tool("AFS_FFPROBE", "ffprobe")
        .ok_or_else(|| fail("ffprobe is unavailable; install FFmpeg or configure AFS_FFPROBE"))?;
    let source_identity = gpu_source_cache_key(Path::new(path))?;
    let tool_identity = crate::gpu_ffprobe_metadata_cache::executable_identity(&ffprobe)?;
    let generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let request = crate::gpu_ffprobe_metadata_cache::ProbeRequest::new(
        &source_identity,
        &tool_identity,
        generation,
        || CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst),
        cancelled,
        || ensure_source_identity(Path::new(path), &source_identity),
        || {
            if crate::gpu_ffprobe_metadata_cache::executable_identity(&ffprobe)? == tool_identity {
                Ok(())
            } else {
                Err(error(
                    "MEDIA_CHANGED_DURING_DECODE",
                    "media.ffprobe",
                    "ffprobe executable changed during metadata lookup",
                ))
            }
        },
    );
    #[cfg(test)]
    let metadata_lookup_started = Instant::now();
    let metadata_lookup = crate::gpu_ffprobe_metadata_cache::get_or_probe_with_stats(
        request,
        |bytes| {
            let metadata: serde_json::Value = serde_json::from_slice(bytes).map_err(fail)?;
            if metadata["streams"]
                .as_array()
                .and_then(|streams| streams.first())
                .is_some()
            {
                Ok(metadata)
            } else {
                Err(fail("ffprobe found no video stream"))
            }
        },
        || {
            let mut probe = media_command(&ffprobe);
            probe
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "v:0",
                    "-show_entries",
                    FFMPEG_VIDEO_STREAM_ENTRIES,
                    "-show_streams",
                    "-of",
                    "json",
                ])
                .arg(path);
            let output = run_media_tool_bounded(&mut probe, 1024 * 1024, cancelled, timeout)?;
            if !output.status.success() {
                return Err(fail(String::from_utf8_lossy(&output.stderr)));
            }
            Ok(output.stdout)
        },
    )?;
    #[cfg(test)]
    update_shot_source_telemetry(|record| {
        record.ffprobe_cache_outcome = format!("{:?}", metadata_lookup.outcome);
        record.ffprobe_us = (metadata_lookup.probe_wall_ms * 1000.0) as u64;
        record.ffprobe_lookup_ms = metadata_lookup_started.elapsed().as_secs_f64() * 1000.0;
        record.ffprobe_json_bytes = metadata_lookup.json_bytes as u64;
    });
    let metadata = metadata_lookup.value;
    let stream = metadata["streams"]
        .as_array()
        .and_then(|streams| streams.first())
        .ok_or_else(|| fail("ffprobe found no video stream"))?;
    let width = stream["width"]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value > 0 && *value <= 8192)
        .ok_or_else(|| fail("ffprobe returned an invalid raw video width"))?;
    let height = stream["height"]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value > 0 && *value <= 8192)
        .ok_or_else(|| fail("ffprobe returned an invalid raw video height"))?;
    let time_base_text = stream["time_base"]
        .as_str()
        .ok_or_else(|| fail("ffprobe returned no video time base"))?;
    let (time_base_num, time_base_den) = time_base_text
        .split_once('/')
        .and_then(|(n, d)| Some((n.parse::<i64>().ok()?, d.parse::<i64>().ok()?)))
        .filter(|(n, d)| *n > 0 && *d > 0)
        .ok_or_else(|| fail("ffprobe returned an invalid video time base"))?;
    let pixel_aspect = stream["sample_aspect_ratio"]
        .as_str()
        .and_then(parse_ratio)
        .filter(|value| value.is_finite() && *value > 0.)
        .unwrap_or(1.0);
    let rotation = stream["side_data_list"]
        .as_array()
        .and_then(|side_data| {
            side_data
                .iter()
                .find_map(|entry| entry["rotation"].as_f64())
        })
        .unwrap_or(0.)
        .rem_euclid(360.);
    let rotation_degrees = ((rotation / 90.).round() as i32).rem_euclid(4) as u16 * 90;
    if (rotation - f64::from(rotation_degrees)).abs() > 0.01 {
        return Err(error(
            "UNSUPPORTED_MEDIA_FORMAT",
            "media.video",
            "video rotation is not a quarter turn",
        ));
    }
    let pixel_format = stream["pix_fmt"]
        .as_str()
        .ok_or_else(|| fail("ffprobe returned no video pixel format"))?;
    if batching && (stream["codec_name"].as_str() != Some("prores") || pixel_format != "yuv444p12le"
        || !exact_cfr_window(stream, requested))
    {
        return Err(error("NOT_BATCH_ELIGIBLE", "media.video", "media does not admit a contiguous ProRes 4444 window"));
    }
    let layout = fallback_video_layout(pixel_format).ok_or_else(|| {
        error(
            "UNSUPPORTED_MEDIA_FORMAT",
            "media.video",
            &format!(
                "raw GPU video conversion does not yet support FFmpeg pixel format {pixel_format}"
            ),
        )
    })?;
    let matrix = ffmpeg_video_matrix_code(
        stream["color_space"].as_str(),
        fallback_layout_has_no_yuv_matrix(layout),
    )?;
    let source_transfer = match stream["color_transfer"].as_str().unwrap_or("unknown") {
        "unknown" => 0,
        "bt709" => 1,
        "smpte170m" => 2,
        "iec61966-2-1" => 3,
        "smpte2084" => 4,
        "arib-std-b67" => 5,
        "linear" => 6,
        _ => 7,
    };
    let source_primaries = ffmpeg_video_primaries_code(stream["color_primaries"].as_str());
    let chroma_location = match stream["chroma_location"].as_str().unwrap_or("unknown") {
        "unknown" | "center" => 0,
        "left" => 1,
        "topleft" => 2,
        "top" => 3,
        "bottomleft" => 4,
        "bottom" => 5,
        other => {
            return Err(error(
                "UNSUPPORTED_MEDIA_FORMAT",
                "media.video",
                &format!("unsupported chroma location {other}"),
            ));
        }
    };
    let (
        bytes_per_sample,
        chroma_width,
        chroma_height,
        y_stride,
        chroma_stride,
        alpha_stride,
        expected_bytes,
    ) = match layout {
        FallbackVideoLayout::Yuv(layout) => {
            let bytes_per_sample = u32::from(layout.sample_bits.div_ceil(8));
            let chroma_width = width.div_ceil(u32::from(layout.subsample_x));
            let chroma_height = height.div_ceil(u32::from(layout.subsample_y));
            let y_stride = width
                .checked_mul(bytes_per_sample)
                .ok_or_else(|| error("LIMIT_EXCEEDED", "media.video", "Y plane stride overflow"))?;
            let chroma_stride = chroma_width
                .checked_mul(bytes_per_sample)
                .and_then(|stride| {
                    stride.checked_mul(if layout.interleaved_chroma { 2 } else { 1 })
                })
                .ok_or_else(|| {
                    error(
                        "LIMIT_EXCEEDED",
                        "media.video",
                        "chroma plane stride overflow",
                    )
                })?;
            let alpha_stride = if layout.has_alpha { y_stride } else { 0 };
            let y_bytes = u64::from(y_stride) * u64::from(height);
            let chroma_bytes = u64::from(chroma_stride) * u64::from(chroma_height);
            let expected = y_bytes
                .checked_add(if layout.interleaved_chroma {
                    chroma_bytes
                } else {
                    chroma_bytes * 2
                })
                .and_then(|bytes| bytes.checked_add(if layout.has_alpha { y_bytes } else { 0 }))
                .filter(|bytes| *bytes <= 128 * 1024 * 1024)
                .ok_or_else(|| {
                    error(
                        "LIMIT_EXCEEDED",
                        "media.video",
                        "raw decoded video exceeds byte bound",
                    )
                })?;
            (
                bytes_per_sample,
                chroma_width,
                chroma_height,
                y_stride,
                chroma_stride,
                alpha_stride,
                expected,
            )
        }
        FallbackVideoLayout::Packed {
            channels,
            sample_bits,
            ..
        } => {
            let bytes_per_sample = sample_bits / 8;
            let stride = width
                .checked_mul(channels)
                .and_then(|value| value.checked_mul(bytes_per_sample))
                .ok_or_else(|| {
                    error(
                        "LIMIT_EXCEEDED",
                        "media.video",
                        "packed frame stride overflow",
                    )
                })?;
            let expected = u64::from(stride) * u64::from(height);
            if expected > 128 * 1024 * 1024 {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "media.video",
                    "raw decoded video exceeds byte bound",
                ));
            }
            (bytes_per_sample, 0, 0, stride, 0, 0, expected)
        }
    };
    // Preserve the existing raw byte ceiling across the entire window.
    let count = requested.len().min((128 * 1024 * 1024 / expected_bytes) as usize);
    if count == 0 || (batching && count < 2) {
        return Err(error("NOT_BATCH_ELIGIBLE", "media.video", "contiguous window exceeds the raw byte budget"));
    }
    let expected_total = expected_bytes * count as u64;
    let token = format!(
        "aetherflow-video-{}-{}-{}",
        std::process::id(),
        MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let scratch_dir = crate::media_scratch::directory(expected_total)?;
    let raw_path = scratch_dir.join(format!("{token}.raw"));
    let log_path = scratch_dir.join(format!("{token}.log"));
    // Reap the decoder before touching its files; then guard all later
    // validation or I/O errors (including failed PTS parsing) as well.
    struct RawDecodeScratch<'a>([&'a Path; 2]);
    impl Drop for RawDecodeScratch<'_> {
        fn drop(&mut self) {
            for path in self.0 {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    let log_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&log_path)
        .map_err(fail)?;
    let _scratch = RawDecodeScratch([raw_path.as_path(), log_path.as_path()]);
    let seek = time.seconds();
    if !seek.is_finite() || !(0. ..=86400.).contains(&seek) {
        return Err(error(
            "INVALID_TIME",
            "media.video",
            "requested video time is outside supported range",
        ));
    }
    if cancelled() {
        let _ = std::fs::remove_file(&log_path);
        return Err(error("CANCELLED", "media.video", "raw frame decode cancelled"));
    }
    #[cfg(test)]
    let ffmpeg_process_started = Instant::now();
    let mut command = media_command(&ffmpeg);
    command
        .args([
            "-hide_banner",
            "-nostats",
            "-loglevel",
            "info",
            "-copyts",
            "-ss",
        ])
        .arg(format!("{seek:.9}"))
        .args(["-noautorotate", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            "showinfo",
            "-frames:v",
        ])
        .arg(count.to_string())
        .args([
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            pixel_format,
            "-f",
            "rawvideo",
            "-y",
        ]);
    if batching {
        command.args(["-fs", &expected_total.to_string()]);
    }
    let mut child = command.arg(&raw_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_file))
        .spawn()
        .map_err(|error| {
            let _ = std::fs::remove_file(&log_path);
            fail(error)
        })?;
    let started = Instant::now();
    let status = loop {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&raw_path);
            let _ = std::fs::remove_file(&log_path);
            return Err(error(
                "CANCELLED",
                "media.video",
                "raw frame decode cancelled",
            ));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&raw_path);
                let _ = std::fs::remove_file(&log_path);
                return Err(fail(error));
            }
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&raw_path);
            let _ = std::fs::remove_file(&log_path);
            return Err(error(
                "MEDIA_TIMEOUT",
                "media.video",
                "FFmpeg raw frame decode timed out",
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    #[cfg(test)]
    update_shot_source_telemetry(|record| {
        record.ffmpeg_process_us = ffmpeg_process_started.elapsed().as_micros() as u64;
    });
    let log_len = std::fs::metadata(&log_path).map_err(fail)?.len();
    if log_len > 2 * 1024 * 1024 {
        let _ = std::fs::remove_file(&raw_path);
        let _ = std::fs::remove_file(&log_path);
        return Err(error(
            "LIMIT_EXCEEDED",
            "media.video",
            "FFmpeg diagnostics exceed their bound",
        ));
    }
    let log = std::fs::read(&log_path).map_err(fail)?;
    let stderr = String::from_utf8_lossy(&log).to_string();
    let _ = std::fs::remove_file(&log_path);
    if !status.success() || !raw_path.is_file() {
        let _ = std::fs::remove_file(&raw_path);
        return Err(fail(stderr));
    }
    let actual_bytes = std::fs::metadata(&raw_path).map_err(fail)?.len();
    if actual_bytes != expected_total {
        return Err(error(
            "INVALID_MEDIA_FRAME", "media.video",
            &format!("raw video plane length {actual_bytes} does not match expected {expected_total}"),
        ));
    }
    let expected_format = batching.then_some((pixel_format, width, height));
    let pts = ffmpeg_raw_presentation_times(&stderr, count, time_base_num, time_base_den, expected_format)?;
    if batching && pts.iter().zip(requested).any(|(actual, wanted)| {
        !same_rational_time(*actual, *wanted)
    }) {
        return Err(error("NOT_BATCH_ELIGIBLE", "media.video", "raw sequential frames did not match exact requested timestamps"));
    }
    #[cfg(test)]
    let raw_read_started = Instant::now();
    let mut raw_file = std::fs::File::open(&raw_path).map_err(fail)?;
    let mut selections = Vec::with_capacity(count);
    let (full_width, full_height) = if rotation_degrees == 90 || rotation_degrees == 270 {
        (height, width)
    } else {
        (width, height)
    };
    // The old fallback reset SAR to one after scaling. Callers got oriented
    // pixel dimensions and retained PAR as metadata; do not stretch pixels.
    let display_size = [full_width, full_height];
    for actual_pts in pts {
        if cancelled() {
            return Err(error("CANCELLED", "media.video", "raw frame decode cancelled"));
        }
        let mut raw = vec![0; expected_bytes as usize];
        raw_file.read_exact(&mut raw).map_err(fail)?;
        let pixels = match layout {
            FallbackVideoLayout::Yuv(layout) => {
                let full_range = layout.force_full_range
                    || matches!(stream["color_range"].as_str(), Some("pc" | "jpeg"));
                let planes = crate::gpu_media::DecodedVideoPlanes {
                    width,
                    height,
                    y_stride,
                    chroma_stride,
                    alpha_stride,
                    chroma_width,
                    chroma_height,
                    sample_bits: layout.sample_bits,
                    msb_aligned: layout.msb_aligned,
                    big_endian: layout.big_endian,
                    subsample_x: layout.subsample_x,
                    subsample_y: layout.subsample_y,
                    interleaved_chroma: layout.interleaved_chroma,
                    planar_rgb: layout.planar_rgb,
                    legacy_fallback_chroma_upsampling: !layout.planar_rgb,
                    legacy_fallback_color_conversion: !layout.planar_rgb,
                    avfoundation_left_vertical_chroma_compat: false,
                    uv_reversed: layout.uv_reversed,
                    full_range,
                    has_alpha: layout.has_alpha,
                    matrix,
                    chroma_location,
                    source_transfer,
                    source_primaries,
                    bytes: Arc::from(raw),
                };
                planes.validate()?;
                DecodedVideoPixels::Planar(Arc::new(planes))
            }
            FallbackVideoLayout::Packed {
                channels,
                sample_bits,
                channel_order,
                alpha_mode,
            } => {
                let mut raster = crate::gpu_media::DecodedRaster::from_packed(
                    width,
                    height,
                    channels,
                    sample_bits,
                    source_transfer != 6,
                    channel_order,
                    alpha_mode,
                    raw,
                )?;
                raster.source_transfer = source_transfer;
                raster.source_primaries = source_primaries;
                DecodedVideoPixels::Packed(Arc::new(raster))
            }
        };
        selections.push((pixels, actual_pts, pixel_aspect, rotation_degrees,
            [full_width,full_height], display_size));
    }
    let _ = bytes_per_sample;
    #[cfg(test)]
    update_shot_source_telemetry(|record| {
        record.raw_plane_read_us = raw_read_started.elapsed().as_micros() as u64;
        record.raw_plane_bytes = expected_total;
    });
    Ok(selections)
}

fn exact_cfr_window(stream: &serde_json::Value, requested: &[Time]) -> bool {
    let rate = |key: &str| {
        let (n, d) = stream[key].as_str()?.split_once('/')?;
        Time::new(n.parse().ok()?, d.parse().ok()?).ok().filter(|rate| rate.num > 0)
    };
    let Some(rate_value) = rate("r_frame_rate") else { return false; };
    if rate("avg_frame_rate") != Some(rate_value) { return false; }
    let (n,d) = (i128::from(rate_value.num), i128::from(rate_value.den));
    requested.windows(2).all(|pair| {
        let (Ok(a), Ok(b)) = (pair[0].validated(), pair[1].validated()) else { return false; };
        let (an,ad,bn,bd) = (i128::from(a.num),i128::from(a.den),i128::from(b.num),i128::from(b.den));
        (bn*ad - an*bd).checked_mul(n) == (ad*bd).checked_mul(d)
            && (bn*ad - an*bd).checked_mul(n).is_some()
    })
}

fn ffmpeg_raw_presentation_times(
    stderr: &str, count: usize, time_base_num: i64, time_base_den: i64,
    expected_format: Option<(&str, u32, u32)>,
) -> Result<Vec<Time>> {
    let token = |line: &str, prefix: &str| {
        let start = line.find(prefix)? + prefix.len();
        Some(start)
    };
    let admitted = Time::new(time_base_num, time_base_den)?;
    let rows = stderr.lines().filter(|line| line.contains(" pts:"))
        .filter(|line| expected_format.is_none() || line.contains("showinfo"));
    if expected_format.is_some() {
        let reported_rate = stderr.lines().filter(|line| line.contains("showinfo"))
            .find_map(|line| {
                let value = line.split_once("config in time_base:")?.1.trim_start()
                    .split(',').next()?.trim();
                let (n, d) = value.split_once('/')?;
                Time::new(n.parse().ok()?, d.parse().ok()?).ok()
            });
        if reported_rate != Some(admitted) {
            return Err(error("NOT_BATCH_ELIGIBLE", "media.video", "unknown sequential frame time base"));
        }
    }
    let mut pts = Vec::with_capacity(count);
    for (index, line) in rows.take(count).enumerate() {
        if let Some((format, width, height)) = expected_format {
            let expected_size = format!("{width}x{height}");
            let ordinal = token(line, " n:").and_then(|at| line[at..].split_whitespace().next())
                .and_then(|value| value.parse::<usize>().ok());
            let format_hint = token(line, " fmt:").and_then(|at| line[at..].split_whitespace().next());
            let size_hint = token(line, " s:").and_then(|at| line[at..].split_whitespace().next());
            if ordinal != Some(index) || format_hint != Some(format) || size_hint != Some(&expected_size) {
                return Err(error("NOT_BATCH_ELIGIBLE", "media.video", "sequential frame layout changed"));
            }
        }
        let number = token(line, " pts:").and_then(|at| line[at..].split_whitespace().next())
            .and_then(|value| value.parse::<i64>().ok())
            .ok_or_else(|| error("INVALID_MEDIA_FRAME", "media.video", "FFmpeg omitted a raw frame timestamp"))?;
        pts.push(Time::new(number.checked_mul(time_base_num)
            .ok_or_else(|| error("LIMIT_EXCEEDED", "media.video", "PTS overflow"))?, time_base_den)?);
    }
    if pts.len() != count {
        return Err(error("INVALID_MEDIA_FRAME", "media.video", "FFmpeg omitted raw frame timestamps"));
    }
    Ok(pts)
}

pub const IMPORT_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "tif", "tiff", "bmp", "webp", "exr", "psd", "ai", "pdf", "svg",
    "obj", "glb", "mp4", "mov", "m4v", "wav", "aif", "aiff", "mp3", "m4a", "aac",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GpuNativeArtworkKind {
    Raster,
    Vector,
}

pub fn gpu_native_artwork_kind(path: &Path) -> Option<GpuNativeArtworkKind> {
    let extension = path.extension()?.to_str()?;
    if extension.eq_ignore_ascii_case("psd") {
        Some(GpuNativeArtworkKind::Raster)
    } else if extension.eq_ignore_ascii_case("pdf") || extension.eq_ignore_ascii_case("ai") {
        Some(GpuNativeArtworkKind::Vector)
    } else {
        None
    }
}

pub fn supports_gpu_native_artwork_path(path: &Path) -> bool {
    gpu_native_artwork_kind(path).is_some()
}

/// Decode an image source for GPU interpretation. Raster codecs preserve the
/// decoder's packed samples. PSD is the bounded exception: the validated
/// native Metal decoder returns RGBA8/sRGB/straight-alpha samples to preserve
/// ImageIO profile and legacy thumbnail semantics across supported PSD modes.
pub fn decode_gpu_source(path: &Path) -> Result<Arc<crate::gpu_media::DecodedRaster>> {
    decode_gpu_source_with_key(path).map(|(decoded, _)| decoded)
}

/// Decode an image and return the exact source identity captured for the
/// returned bytes. Callers must retain this key for GPU upload/cache identity
/// rather than querying the path again after decode.
pub fn decode_gpu_source_with_key(
    path: &Path,
) -> Result<(Arc<crate::gpu_media::DecodedRaster>, String)> {
    decode_gpu_source_with_key_cancelable(path, &|| false)
}

pub fn decode_gpu_source_with_key_cancelable(
    path: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Arc<crate::gpu_media::DecodedRaster>, String)> {
    if cancelled() {
        return Err(error("CANCELLED", "media.decode", "cancelled"));
    }
    if gpu_native_artwork_kind(path) == Some(GpuNativeArtworkKind::Vector) {
        return Err(error(
            "GPU_SOURCE_UNAVAILABLE",
            "media",
            "PDF/AI vector artwork must use render_gpu_native_artwork",
        ));
    }
    let generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let key = gpu_source_cache_key(path)?;
    let cache = GPU_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    if let Some((_, decoded)) = cache
        .lock()
        .unwrap()
        .iter()
        .find(|(cached, _)| cached == &key)
    {
        let decoded = decoded.clone();
        ensure_source_identity(path, &key)?;
        if cancelled() {
            return Err(error("CANCELLED", "media.decode", "cancelled"));
        }
        update_gpu_media_source_counters(|counters| {
            counters.image_decode_cache_hits = counters.image_decode_cache_hits.saturating_add(1);
        });
        return Ok((decoded, key));
    }
    update_gpu_media_source_counters(|counters| {
        counters.image_decode_cache_misses = counters.image_decode_cache_misses.saturating_add(1);
    });
    let decode_started = Instant::now();
    let metadata = std::fs::metadata(path).map_err(fail)?;
    let byte_limit = if gpu_native_artwork_kind(path) == Some(GpuNativeArtworkKind::Raster) {
        512 * 1024 * 1024
    } else {
        128 * 1024 * 1024
    };
    if metadata.len() > byte_limit {
        return Err(error(
            "LIMIT_EXCEEDED",
            "media",
            "source file exceeds decode budget",
        ));
    }
    let decoded = if gpu_native_artwork_kind(path) == Some(GpuNativeArtworkKind::Raster) {
        decode_gpu_psd_source(path, &key, cancelled)?
    } else {
        let mut reader = image::ImageReader::open(path)
            .map_err(fail)?
            .with_guessed_format()
            .map_err(fail)?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode().map_err(fail)?;
        let (image, _) = with_source_identity(path, &key, || Ok(image))?;
        let is_exr = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("exr"));
        Arc::new(crate::gpu_media::DecodedRaster::from_dynamic_image(
            &image, !is_exr,
        )?)
    };
    if cancelled() {
        return Err(error("CANCELLED", "media.decode", "cancelled"));
    }
    ensure_source_identity(path, &key)?;
    let decoded_bytes = decoded.bytes.len() as u64;
    update_gpu_media_source_counters(|counters| {
        counters.decoded_image_bytes = counters.decoded_image_bytes.saturating_add(decoded_bytes);
        counters.image_decode_time_us = counters.image_decode_time_us.saturating_add(
            decode_started
                .elapsed()
                .as_micros()
                .min(u128::from(u64::MAX)) as u64,
        );
    });
    let mut cache = cache.lock().map_err(fail)?;
    while cache
        .iter()
        .map(|(_, decoded)| decoded.bytes.len())
        .sum::<usize>()
        .saturating_add(decoded.bytes.len())
        > 128 * 1024 * 1024
        && !cache.is_empty()
    {
        cache.remove(0);
    }
    if generation == CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) {
        cache.push((key.clone(), decoded.clone()));
    }
    Ok((decoded, key))
}

fn ensure_source_identity(path: &Path, expected: &str) -> Result<()> {
    if gpu_source_cache_key(path)? == expected {
        Ok(())
    } else {
        Err(error(
            "MEDIA_CHANGED_DURING_DECODE",
            "media",
            "source changed while it was being decoded",
        ))
    }
}

fn with_source_identity<T>(
    path: &Path,
    expected: &str,
    decode: impl FnOnce() -> Result<T>,
) -> Result<(T, String)> {
    let decoded = decode()?;
    ensure_source_identity(path, expected)?;
    Ok((decoded, expected.to_owned()))
}

/// Stable key for the raw decode cache and its corresponding GPU upload.
pub fn gpu_source_cache_key(path: &Path) -> Result<String> {
    let metadata = std::fs::metadata(path).map_err(fail)?;
    Ok(gpu_source_key_for_metadata(path, &metadata))
}

fn gpu_source_key_for_metadata(path: &Path, metadata: &std::fs::Metadata) -> String {
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        format!(
            "{}:{}:{}:{}",
            metadata.dev(),
            metadata.ino(),
            metadata.ctime(),
            metadata.ctime_nsec()
        )
    };
    #[cfg(not(unix))]
    let identity = String::new();
    format!(
        "{}:{}:{:?}:{}",
        path.display(),
        metadata.len(),
        metadata.modified().ok(),
        identity
    )
}

/// Read a bounded external source while retaining the identity of the opened
/// file. The path is checked again after the read so callers cannot associate
/// bytes from a replaced file with a newer cache key.
pub(crate) fn read_gpu_source_bytes_with_key(
    path: &Path,
    max_bytes: u64,
    context: &str,
) -> Result<(Vec<u8>, String)> {
    read_gpu_source_bytes_with_key_after_read(path, max_bytes, context, || {})
}

fn read_gpu_source_bytes_with_key_after_read(
    path: &Path,
    max_bytes: u64,
    context: &str,
    after_read: impl FnOnce(),
) -> Result<(Vec<u8>, String)> {
    read_gpu_source_bytes_with_key_guard(path,max_bytes,context,after_read,false)
}
/// Accepted-frame watcher rereads only its exact originally authorized
/// canonical still/outline path, never follows a replacement leaf symlink.
pub(crate) fn read_gpu_source_bytes_with_key_nofollow(path:&Path,max_bytes:u64,context:&str)->Result<(Vec<u8>,String)>{
    read_gpu_source_bytes_with_key_guard(path,max_bytes,context,||{},true)
}
fn read_gpu_source_bytes_with_key_guard(
    path:&Path,max_bytes:u64,context:&str,after_read:impl FnOnce(),strict_path:bool,
)->Result<(Vec<u8>,String)>{
    use std::io::Read;
    if strict_path&&(!path.is_absolute()||path.canonicalize().ok().as_deref()!=Some(path)){
        return Err(error("MEDIA_CHANGED_DURING_READ",context,"authorized canonical source path changed"));
    }
    let mut file = if strict_path {
        #[cfg(unix)]{
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)
        }
        #[cfg(not(unix))]{return Err(error("MEDIA_ERROR",context,"strict opened source identity unavailable"));}
    }else{std::fs::File::open(path)}
        .map_err(|failure| error("MEDIA_ERROR", context, &failure.to_string()))?;
    let before = file
        .metadata()
        .map_err(|failure| error("MEDIA_ERROR", context, &failure.to_string()))?;
    if !before.is_file() || before.len() == 0 || before.len() > max_bytes {
        return Err(error(
            "LIMIT_EXCEEDED",
            context,
            "source file is empty or exceeds its byte limit",
        ));
    }
    let key = gpu_source_key_for_metadata(path, &before);
    let capacity = usize::try_from(before.len()).map_err(|_| {
        error(
            "LIMIT_EXCEEDED",
            context,
            "source size does not fit memory bounds",
        )
    })?;
    let mut bytes = Vec::with_capacity(capacity);
    std::io::Read::by_ref(&mut file)
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|failure| error("MEDIA_ERROR", context, &failure.to_string()))?;
    after_read();
    let after = file
        .metadata()
        .map_err(|failure| error("MEDIA_ERROR", context, &failure.to_string()))?;
    let after_key = gpu_source_key_for_metadata(path, &after);
    if bytes.is_empty()
        || bytes.len() as u64 > max_bytes
        || bytes.len() as u64 != before.len()
        || after_key != key
        || gpu_source_cache_key(path)? != key
        || (strict_path&&path.canonicalize().ok().as_deref()!=Some(path))
    {
        return Err(error(
            "MEDIA_CHANGED_DURING_READ",
            context,
            "source changed while it was being read",
        ));
    }
    Ok((bytes, key))
}

/// Decoder-owned video pixels. Packed helper frames preserve the legacy route;
/// native AVFoundation and FFmpeg planes remain in YUV so color conversion and
/// geometric transforms can happen on the GPU.
#[derive(Clone, Debug)]
pub enum DecodedVideoPixels {
    Packed(Arc<crate::gpu_media::DecodedRaster>),
    Planar(Arc<crate::gpu_media::DecodedVideoPlanes>),
}

/// Decoder-owned video frame bytes plus actual source interpretation and
/// display transform metadata. Packed helper frames are already oriented;
/// raw native and FFmpeg planes carry their rotation and SAR for GPU handling.
#[derive(Clone, Debug)]
pub struct DecodedVideoFrame {
    pub pixels: DecodedVideoPixels,
    pub pts: Time,
    pub full_size: [u32; 2],
    pub pixel_aspect: f64,
    pub rotation_degrees: u16,
    pub display_size: [u32; 2],
    /// Decoder route, including whether a raw-plane FFmpeg fallback was needed.
    pub decoder: String,
}

impl DecodedVideoFrame {
    pub fn packed_raster(&self) -> Result<&Arc<crate::gpu_media::DecodedRaster>> {
        match &self.pixels {
            DecodedVideoPixels::Packed(raster) => Ok(raster),
            DecodedVideoPixels::Planar(_) => Err(error(
                "GPU_SOURCE_REQUIRED",
                "media.video",
                "planar video must be converted through the GPU media upload path",
            )),
        }
    }
}

/// Actual decoder-owned raw video samples for explicit source color proof.
/// Do not reuse AVFoundation-converted RGB or default decoded-frame caches.
/// Stable source/file identity guards surround the native FFmpeg route.
pub fn decode_raw_video_color_frame(path:&Path,time:Time,cancelled:&dyn Fn()->bool)->Result<(DecodedVideoFrame,String)>{
    let time=time.validated()?;let key=gpu_source_cache_key(path)?;let path_utf8=path.to_str().ok_or_else(||fail("Video path is not UTF-8"))?;
    let cache_key=format!("explicit-raw-color|{}",gpu_video_frame_cache_key(&key,time));let generation=CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    if cancelled(){return Err(error("CANCELLED","media.video","raw video color decode cancelled"));}
    if let Some(frame)=gpu_video_frame_cache_lookup(&cache_key,generation){ensure_source_identity(path,&key)?;if !cancelled()&&CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst)==generation{return Ok((frame.as_ref().clone(),cache_key));}}
    let (pixels,pts,pixel_aspect,rotation_degrees,full_size,display_size)=fallback_raw_video_frame(path_utf8,time,cancelled,Duration::from_secs(30))?;
    ensure_source_identity(path,&key)?;if cancelled(){return Err(error("CANCELLED","media.video","raw video color decode cancelled"));}
    let frame=DecodedVideoFrame{pixels,pts,pixel_aspect,rotation_degrees,full_size,display_size,decoder:"ffmpeg-explicit-raw-color".into()};
    gpu_video_frame_cache_publish(cache_key.clone(),Arc::new(frame.clone()),generation);Ok((frame,cache_key))
}

pub(crate) fn cached_raw_video_color_frame(path:&Path,time:Time)->Option<DecodedVideoFrame>{
 let key=gpu_source_cache_key(path).ok()?;let cache_key=format!("explicit-raw-color|{}",gpu_video_frame_cache_key(&key,time.validated().ok()?));let generation=CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
 let frame=gpu_video_frame_cache_lookup(&cache_key,generation)?;ensure_source_identity(path,&key).ok()?;Some(frame.as_ref().clone())
}

fn decoded_video_frame_bytes(frame: &DecodedVideoFrame) -> usize {
    match &frame.pixels {
        DecodedVideoPixels::Packed(raster) => raster.bytes.len(),
        DecodedVideoPixels::Planar(planes) => planes.bytes.len(),
    }
}

/// Estimate cache-retained allocations, counting shared Arc backing storage
/// once even when several keys reference the same frame or pixel buffer.
/// Allocator bookkeeping outside Rust capacities is not observable here.
fn gpu_video_frame_cache_usage(cache: &GpuVideoDecodeCache) -> (usize, usize) {
    use std::collections::HashSet;

    let arc_header = 2 * std::mem::size_of::<usize>();
    let mut bytes = std::mem::size_of::<GpuVideoDecodeCache>().saturating_add(
        cache
            .capacity()
            .saturating_mul(std::mem::size_of::<GpuVideoDecodeCacheEntry>()),
    );
    let mut key_bytes = 0usize;
    let mut frames = HashSet::new();
    let mut rasters = HashSet::new();
    let mut planes = HashSet::new();
    let mut raw_buffers = HashSet::new();
    for entry in cache {
        bytes = bytes
            .saturating_add(entry.key.capacity())
            .saturating_add(arc_header);
        key_bytes = key_bytes.saturating_add(entry.key.capacity());
        let frame_pointer = Arc::as_ptr(&entry.frame) as usize;
        if frames.insert(frame_pointer) {
            bytes = bytes
                .saturating_add(std::mem::size_of::<DecodedVideoFrame>())
                .saturating_add(arc_header)
                .saturating_add(entry.frame.decoder.capacity())
                .saturating_add(arc_header);
            key_bytes = key_bytes.saturating_add(entry.frame.decoder.capacity());
            match &entry.frame.pixels {
                DecodedVideoPixels::Packed(raster) => {
                    let raster_pointer = Arc::as_ptr(raster) as usize;
                    if rasters.insert(raster_pointer) {
                        bytes = bytes
                            .saturating_add(std::mem::size_of::<crate::gpu_media::DecodedRaster>())
                            .saturating_add(arc_header);
                    }
                    let buffer_pointer = Arc::as_ptr(&raster.bytes) as *const u8 as usize;
                    if raw_buffers.insert(buffer_pointer) {
                        bytes = bytes
                            .saturating_add(raster.bytes.len())
                            .saturating_add(arc_header);
                    }
                }
                DecodedVideoPixels::Planar(source_planes) => {
                    let planes_pointer = Arc::as_ptr(source_planes) as usize;
                    if planes.insert(planes_pointer) {
                        bytes = bytes
                            .saturating_add(
                                std::mem::size_of::<crate::gpu_media::DecodedVideoPlanes>(),
                            )
                            .saturating_add(arc_header);
                    }
                    let buffer_pointer = Arc::as_ptr(&source_planes.bytes) as *const u8 as usize;
                    if raw_buffers.insert(buffer_pointer) {
                        bytes = bytes
                            .saturating_add(source_planes.bytes.len())
                            .saturating_add(arc_header);
                    }
                }
            }
        }
    }
    (bytes, key_bytes)
}

fn gpu_video_frame_cache_lookup(key: &str, generation: u64) -> Option<Arc<DecodedVideoFrame>> {
    let cache = GPU_VIDEO_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let mut cache = cache.lock().unwrap();
    if CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) != generation {
        return None;
    }
    let index = cache
        .iter()
        .position(|entry| entry.sample_interval.is_none() && entry.key == key)?;
    let entry = cache.remove(index);
    let frame = entry.frame.clone();
    cache.push(entry);
    Some(frame)
}

fn gpu_video_frame_cache_publish(key: String, frame: Arc<DecodedVideoFrame>, generation: u64) {
    gpu_video_frame_cache_publish_entry(
        GpuVideoDecodeCacheEntry {
            key,
            frame,
            sample_interval: None,
        },
        generation,
    );
}

fn gpu_video_sample_interval_cache_key(source_key: &str, interval: VideoSampleInterval) -> String {
    format!(
        "{source_key}:video-profile={GPU_VIDEO_INTERVAL_DECODE_PROFILE}:sample=[{}/{}..{}/{}]",
        interval.lower.num, interval.lower.den, interval.upper.num, interval.upper.den
    )
}

fn gpu_video_sample_interval_cache_lookup(
    source_key: &str,
    requested: Time,
    generation: u64,
) -> Option<(Arc<DecodedVideoFrame>, String)> {
    let cache = GPU_VIDEO_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let mut cache = cache.lock().unwrap();
    if CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) != generation {
        return None;
    }
    let index = cache.iter().position(|entry| {
        entry.sample_interval.is_some_and(|interval| {
            interval.lower.compare(requested) != std::cmp::Ordering::Greater
                && requested.compare(interval.upper) == std::cmp::Ordering::Less
                && entry.key == gpu_video_sample_interval_cache_key(source_key, interval)
        })
    })?;
    let entry = cache.remove(index);
    let frame = entry.frame.clone();
    let key = entry.key.clone();
    cache.push(entry);
    Some((frame, key))
}

fn guarded_video_sample_interval_cache_lookup(
    source_key: &str,
    requested: Time,
    generation: u64,
    cancelled: &dyn Fn() -> bool,
    check_source_identity: impl FnOnce() -> Result<()>,
) -> Result<Option<(Arc<DecodedVideoFrame>, String)>> {
    if cancelled() {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    let Some(hit) = gpu_video_sample_interval_cache_lookup(source_key, requested, generation)
    else {
        return Ok(None);
    };
    check_source_identity()?;
    if cancelled() {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    if CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) != generation {
        return Ok(None);
    }
    update_gpu_media_source_counters(|counters| {
        counters.video_decode_cache_hits = counters.video_decode_cache_hits.saturating_add(1);
    });
    Ok(Some(hit))
}

fn gpu_video_sample_interval_cache_publish(
    source_key: &str,
    interval: VideoSampleInterval,
    frame: Arc<DecodedVideoFrame>,
    generation: u64,
) {
    if interval.lower.compare(interval.upper) != std::cmp::Ordering::Less
        || frame.pts != interval.lower
    {
        return;
    }
    gpu_video_frame_cache_publish_entry(
        GpuVideoDecodeCacheEntry {
            key: gpu_video_sample_interval_cache_key(source_key, interval),
            frame,
            sample_interval: Some(interval),
        },
        generation,
    );
}

fn gpu_video_frame_cache_publish_entry(incoming: GpuVideoDecodeCacheEntry, generation: u64) {
    if incoming.key.len() > MAX_GPU_VIDEO_DECODE_CACHE_KEY_BYTES {
        return;
    }
    let mut incoming_entry = Vec::with_capacity(1);
    incoming_entry.push(incoming);
    let (incoming_bytes, incoming_key_bytes) = gpu_video_frame_cache_usage(&incoming_entry);
    if incoming_bytes > MAX_GPU_VIDEO_DECODE_CACHE_BYTES
        || incoming_key_bytes > MAX_GPU_VIDEO_DECODE_CACHE_KEY_BYTES
    {
        return;
    }
    let incoming = incoming_entry.pop().unwrap();
    let cache = GPU_VIDEO_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let mut cache = cache.lock().unwrap();
    if CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) != generation {
        return;
    }
    if let Some(index) = cache.iter().position(|entry| entry.key == incoming.key) {
        cache.remove(index);
    }
    cache.push(incoming);
    loop {
        let (total_bytes, total_key_bytes) = gpu_video_frame_cache_usage(&cache);
        if cache.len() <= MAX_GPU_VIDEO_DECODE_CACHE_ENTRIES
            && total_bytes <= MAX_GPU_VIDEO_DECODE_CACHE_BYTES
            && total_key_bytes <= MAX_GPU_VIDEO_DECODE_CACHE_KEY_BYTES
        {
            break;
        }
        if cache.is_empty() {
            break;
        }
        cache.remove(0);
    }
}

fn interval_protocol_error(message: &str) -> crate::Error {
    error("MEDIA_PROTOCOL_ERROR", "media.video-interval", message)
}

fn native_interval_output_exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

fn parse_interval_time(value: &serde_json::Value) -> Result<Time> {
    let parsed: Time = serde_json::from_value(value.clone()).map_err(|_| {
        interval_protocol_error("sample interval contains a malformed rational time")
    })?;
    let normalized = parsed
        .validated()
        .map_err(|_| interval_protocol_error("sample interval rational time is invalid"))?;
    if parsed != normalized {
        return Err(interval_protocol_error(
            "sample interval rational time is not normalized",
        ));
    }
    Ok(normalized)
}

fn validate_video_sample_interval(
    requested: Time,
    decoded_pts: Time,
    lower: Time,
    upper: Time,
) -> Result<VideoSampleInterval> {
    let requested = requested
        .validated()
        .map_err(|_| interval_protocol_error("requested video time is invalid"))?;
    let decoded_pts = decoded_pts
        .validated()
        .map_err(|_| interval_protocol_error("decoded sample PTS is invalid"))?;
    let lower = lower
        .validated()
        .map_err(|_| interval_protocol_error("sample interval lower bound is invalid"))?;
    let upper = upper
        .validated()
        .map_err(|_| interval_protocol_error("sample interval upper bound is invalid"))?;
    if lower.compare(upper) != std::cmp::Ordering::Less
        || lower.compare(requested) == std::cmp::Ordering::Greater
        || requested.compare(upper) != std::cmp::Ordering::Less
        || decoded_pts != lower
    {
        return Err(interval_protocol_error(
            "decoded sample PTS and request do not satisfy the half-open interval",
        ));
    }
    Ok(VideoSampleInterval { lower, upper })
}

fn parse_native_yuv_interval_response(
    bytes: &[u8],
    requested: Time,
    output_exists: bool,
) -> Result<Option<VideoSampleInterval>> {
    if bytes.len() > EXACT_FRAME_SERVER_LINE_LIMIT {
        return Err(interval_protocol_error(
            "sample interval response exceeds the native line limit",
        ));
    }
    let response: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|_| interval_protocol_error("sample interval response is not valid JSON"))?;
    if response
        .get("operation")
        .and_then(serde_json::Value::as_str)
        != Some("frame-yuv-interval")
    {
        return Err(interval_protocol_error(
            "sample interval operation echo is missing or mismatched",
        ));
    }
    let request_pts =
        parse_interval_time(response.get("requestPts").ok_or_else(|| {
            interval_protocol_error("sample interval request PTS echo is missing")
        })?)?;
    if request_pts != requested.validated()? {
        return Err(interval_protocol_error(
            "sample interval request PTS echo does not match the caller",
        ));
    }
    let eligible = response
        .get("eligible")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| interval_protocol_error("sample interval eligibility flag is missing"))?;
    if let Some(sample_decoded) = response.get("sampleDecoded") {
        if sample_decoded.as_bool().is_none() {
            return Err(interval_protocol_error(
                "sample interval decode witness is not boolean",
            ));
        }
        if eligible && sample_decoded.as_bool() != Some(true) {
            return Err(interval_protocol_error(
                "eligible interval does not contain a decoded sample witness",
            ));
        }
    }
    if !eligible {
        const REFUSAL_REASONS: &[&str] = &[
            "cursor_unavailable",
            "cursor_unbracketed",
            "cursor_step_limit",
            "invalid_cursor_time",
            "no_upper_sample",
            "reader_pts_mismatch",
            "reader_refused",
            "source_has_alpha",
            "unsupported_orientation",
        ];
        let reason = response
            .get("reason")
            .and_then(serde_json::Value::as_str)
            .filter(|reason| REFUSAL_REASONS.contains(reason))
            .ok_or_else(|| {
                interval_protocol_error("sample interval refusal reason is not allowlisted")
            })?;
        if reason.is_empty() || output_exists {
            return Err(interval_protocol_error(
                "sample interval refusal has an empty reason or left an output file",
            ));
        }
        for forbidden in [
            "pts",
            "sampleInterval",
            "width",
            "height",
            "yStride",
            "chromaStride",
            "chromaWidth",
            "chromaHeight",
            "fullWidth",
            "fullHeight",
            "displayWidth",
            "displayHeight",
            "pixelAspect",
            "rotation",
            "matrix",
            "transfer",
            "primaries",
            "chromaLocation",
            "pixelFormatFourCC",
            "planeCount",
            "decoder",
            "readback",
            "matrixAttachment",
            "transferAttachment",
            "primariesAttachment",
            "chromaLocationAttachment",
        ] {
            if response.get(forbidden).is_some() {
                return Err(interval_protocol_error(
                    "sample interval refusal includes forbidden frame metadata",
                ));
            }
        }
        return Ok(None);
    }
    if response.get("reason").is_some() || !output_exists {
        return Err(interval_protocol_error(
            "eligible sample interval has a refusal reason or no output payload",
        ));
    }
    if response.get("decoder").and_then(serde_json::Value::as_str) != Some("avfoundation-yuv")
        || response
            .get("pixelFormatFourCC")
            .and_then(serde_json::Value::as_i64)
            != Some(0x3432_3076)
        || response
            .get("planeCount")
            .and_then(serde_json::Value::as_u64)
            != Some(2)
    {
        return Err(interval_protocol_error(
            "eligible interval does not identify the verified AVFoundation NV12 layout",
        ));
    }
    let decoded_pts = parse_interval_time(
        response
            .get("pts")
            .ok_or_else(|| interval_protocol_error("eligible sample interval PTS is missing"))?,
    )?;
    let sample_interval = response
        .get("sampleInterval")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| interval_protocol_error("eligible sample interval bounds are missing"))?;
    if sample_interval
        .get("provenance")
        .and_then(serde_json::Value::as_str)
        != Some("avsamplecursor-adjacent-v1")
    {
        return Err(interval_protocol_error(
            "sample interval provenance is unsupported",
        ));
    }
    let lower = parse_interval_time(
        sample_interval
            .get("lower")
            .ok_or_else(|| interval_protocol_error("sample interval lower bound is missing"))?,
    )?;
    let upper = parse_interval_time(
        sample_interval
            .get("upper")
            .ok_or_else(|| interval_protocol_error("sample interval upper bound is missing"))?,
    )?;
    validate_video_sample_interval(requested, decoded_pts, lower, upper).map(Some)
}

#[cfg(test)]
mod gpu_video_frame_cache_tests {
    use super::*;

    fn packed_test_frame(
        raster: Arc<crate::gpu_media::DecodedRaster>,
        pts: Time,
    ) -> Arc<DecodedVideoFrame> {
        Arc::new(DecodedVideoFrame {
            pixels: DecodedVideoPixels::Packed(raster),
            pts,
            full_size: [1, 1],
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            display_size: [1, 1],
            decoder: "cache-test".into(),
        })
    }

    #[test]
    fn decoded_video_lru_enforces_entry_and_key_metadata_caps() {
        let _cache_test_guard = media_cache_test_guard();
        let generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
        let cache = GPU_VIDEO_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
        cache.lock().unwrap().clear();
        let raster = crate::gpu_media::DecodedRaster::from_packed(
            1,
            1,
            4,
            8,
            true,
            crate::gpu_media::ChannelOrder::Native,
            crate::gpu_media::AlphaMode::Opaque,
            vec![0; 4],
        )
        .unwrap();
        for index in 0..=MAX_GPU_VIDEO_DECODE_CACHE_ENTRIES {
            let frame = Arc::new(DecodedVideoFrame {
                pixels: DecodedVideoPixels::Packed(Arc::new(raster.clone())),
                pts: Time::new(index as i64, 24).unwrap(),
                full_size: [1, 1],
                pixel_aspect: 1.0,
                rotation_degrees: 0,
                display_size: [1, 1],
                decoder: "cache-test".into(),
            });
            gpu_video_frame_cache_publish(format!("cache-test-{index}"), frame, generation);
        }
        assert_eq!(
            cache.lock().unwrap().len(),
            MAX_GPU_VIDEO_DECODE_CACHE_ENTRIES
        );
        assert!(gpu_video_frame_cache_lookup("cache-test-0", generation).is_none());
        assert!(gpu_video_frame_cache_lookup("cache-test-1", generation).is_some());
        gpu_video_frame_cache_publish(
            "k".repeat(MAX_GPU_VIDEO_DECODE_CACHE_KEY_BYTES + 1),
            Arc::new(DecodedVideoFrame {
                pixels: DecodedVideoPixels::Packed(Arc::new(raster)),
                pts: Time::new(0, 1).unwrap(),
                full_size: [1, 1],
                pixel_aspect: 1.0,
                rotation_degrees: 0,
                display_size: [1, 1],
                decoder: "cache-test".into(),
            }),
            generation,
        );
        assert!(!cache
            .lock()
            .unwrap()
            .iter()
            .any(|entry| entry.key.len() > MAX_GPU_VIDEO_DECODE_CACHE_KEY_BYTES));
        cache.lock().unwrap().clear();
    }

    #[test]
    fn decoded_video_lru_enforces_aggregate_byte_budget() {
        let _cache_test_guard = media_cache_test_guard();
        let generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
        let cache = GPU_VIDEO_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
        cache.lock().unwrap().clear();
        // Each distinct 3 MiB backing allocation contributes to the retained
        // byte estimate, so the oldest entries must be evicted at 128 MiB.
        for index in 0..44 {
            let raster = Arc::new(
                crate::gpu_media::DecodedRaster::from_packed(
                    768,
                    1024,
                    4,
                    8,
                    true,
                    crate::gpu_media::ChannelOrder::Native,
                    crate::gpu_media::AlphaMode::Opaque,
                    vec![index as u8; 768 * 1024 * 4],
                )
                .unwrap(),
            );
            gpu_video_frame_cache_publish(
                format!("byte-cache-{index}"),
                packed_test_frame(raster, Time::new(index as i64, 24).unwrap()),
                generation,
            );
        }
        let cache = cache.lock().unwrap();
        assert!(gpu_video_frame_cache_usage(&cache).0 <= MAX_GPU_VIDEO_DECODE_CACHE_BYTES);
        assert!(cache.iter().all(|entry| entry.key != "byte-cache-0"));
        drop(cache);
        GPU_VIDEO_DECODE_CACHE
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .clear();
    }

    #[test]
    fn video_cache_memory_estimator_counts_shared_arc_storage_once() {
        let _cache_test_guard = media_cache_test_guard();
        let generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
        let cache = GPU_VIDEO_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
        cache.lock().unwrap().clear();
        let raster = Arc::new(
            crate::gpu_media::DecodedRaster::from_packed(
                1024,
                512,
                4,
                8,
                true,
                crate::gpu_media::ChannelOrder::Native,
                crate::gpu_media::AlphaMode::Opaque,
                vec![0; 1024 * 512 * 4],
            )
            .unwrap(),
        );
        let frame = packed_test_frame(raster, Time::new(0, 1).unwrap());
        for index in 0..MAX_GPU_VIDEO_DECODE_CACHE_ENTRIES {
            gpu_video_frame_cache_publish(format!("alias-{index}"), frame.clone(), generation);
        }
        let cache = cache.lock().unwrap();
        assert_eq!(cache.len(), MAX_GPU_VIDEO_DECODE_CACHE_ENTRIES);
        let (estimated, _) = gpu_video_frame_cache_usage(&cache);
        assert!(estimated < 3 * 1024 * 1024);
        drop(cache);
        GPU_VIDEO_DECODE_CACHE
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .clear();
    }

    #[test]
    fn purge_generation_blocks_stale_video_frame_publication() {
        let _cache_test_guard = media_cache_test_guard();
        let cache = GPU_VIDEO_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
        cache.lock().unwrap().clear();
        let old_generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
        let raster = Arc::new(
            crate::gpu_media::DecodedRaster::from_packed(
                1,
                1,
                4,
                8,
                true,
                crate::gpu_media::ChannelOrder::Native,
                crate::gpu_media::AlphaMode::Opaque,
                vec![0; 4],
            )
            .unwrap(),
        );
        gpu_video_frame_cache_publish(
            "generation-before-purge".into(),
            packed_test_frame(raster.clone(), Time::new(0, 1).unwrap()),
            old_generation,
        );
        assert!(gpu_video_frame_cache_lookup("generation-before-purge", old_generation).is_some());
        purge_caches();
        assert!(CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) > old_generation);
        gpu_video_frame_cache_publish(
            "generation-after-purge".into(),
            packed_test_frame(raster, Time::new(0, 1).unwrap()),
            old_generation,
        );
        assert!(cache.lock().unwrap().is_empty());
    }
}

/// Exact native frame pair for Frame Mix. The verified interval cache key
/// itself is produced only after decoded PTS equals the lower bracket.
pub(crate) struct VerifiedMixSamples{
    pub lower:DecodedVideoFrame,
    pub lower_key:String,
    pub upper:Option<(DecodedVideoFrame,String,f32)>,
}
pub(crate) fn decode_verified_mix_samples(path:&Path,requested:Time,cancelled:&dyn Fn()->bool)->Result<VerifiedMixSamples>{
    let source_key=gpu_source_cache_key(path)?;
    let (lower,lower_key)=decode_gpu_video_source_with_key_cancelable(path,requested,cancelled)?;
    ensure_source_identity(path,&source_key)?;
    if lower.pts.compare(requested).is_eq(){
        return Ok(VerifiedMixSamples{lower,lower_key,upper:None});
    }
    let interval={
        let cache=GPU_VIDEO_DECODE_CACHE.get_or_init(||Mutex::new(Vec::new()));
        let cache=cache.lock().unwrap();
        cache.iter().find(|entry|entry.key==lower_key).and_then(|entry|entry.sample_interval)
    };
    let interval=if let Some(interval)=interval{interval}else{
        // The verified native protocol refuses when no following sample
        // exists. Probe that explicit case; do not guess a nominal FPS.
        let format=gpu_video_source_pixel_format(path,&source_key,cancelled)?;
        if !native_avfoundation_nv12_source_format(&format){return Err(error("FRAME_MIX_UNSUPPORTED","media.video","Frame Mix needs a verified native presentation interval; disable Frame Mix for this format"));}
        let scratch=crate::media_scratch::directory(128*1024*1024)?;
        let raw=scratch.join(format!("frame-mix-terminal-{}.yuv",uuid::Uuid::new_v4()));
        let args=vec!["frame-yuv-interval".into(),path.display().to_string(),requested.num.to_string(),requested.den.to_string(),raw.display().to_string()];
        let response=run_frame_server_cancelable(&args,cancelled);
        let exists=native_interval_output_exists(&raw);
        if exists{std::fs::remove_file(&raw).map_err(fail)?;}
        let bytes=response?;
        let admitted=parse_native_yuv_interval_response(&bytes,requested,exists)?;
        ensure_source_identity(path,&source_key)?;
        let response:serde_json::Value=serde_json::from_slice(&bytes).map_err(fail)?;
        if admitted.is_none() && response["reason"].as_str()==Some("no_upper_sample") && lower.pts.compare(requested).is_le(){
            return Ok(VerifiedMixSamples{lower,lower_key,upper:None});
        }
        return Err(error("FRAME_MIX_UNSUPPORTED","media.video","No verified adjacent sample interval retained; disable Frame Mix for this source/time"));
    };
    let interval=validate_video_sample_interval(requested,lower.pts,interval.lower,interval.upper)?;
    let (upper,upper_key)=decode_gpu_video_source_with_key_cancelable(path,interval.upper,cancelled)?;
    ensure_source_identity(path,&source_key)?;
    if upper.pts!=interval.upper||upper.display_size!=lower.display_size{
        return Err(error("FRAME_MIX_UNSUPPORTED","media.video","Upper presentation sample differs or changes extent"));
    }
    let delta=crate::evaluate::subtract_time(requested,interval.lower)?;
    let span=crate::evaluate::subtract_time(interval.upper,interval.lower)?;
    let weight=(delta.seconds()/span.seconds()) as f32;
    if !weight.is_finite()||!(0.0..1.).contains(&weight){return Err(interval_protocol_error("invalid sample blend weight"));}
    Ok(VerifiedMixSamples{lower,lower_key,upper:Some((upper,upper_key,weight))})
}

/// Decode a video frame through the persistent native frame server when
/// available, preserving raw BGRA/RGBA bytes and alpha metadata for GPU work.
pub fn decode_gpu_video_source(path: &Path, time: Time) -> Result<DecodedVideoFrame> {
    decode_gpu_video_source_with_key(path, time).map(|(frame, _)| frame)
}

/// Decode a video frame and return the exact file identity plus requested PTS
/// key associated with the returned raw frame bytes.
pub fn decode_gpu_video_source_with_key(
    path: &Path,
    time: Time,
) -> Result<(DecodedVideoFrame, String)> {
    decode_gpu_video_source_with_key_cancelable(path, time, &|| false)
}

/// Warm the existing exact-PTS cache for an adjacent ProRes Roto span. The
/// optional route never publishes a partial/mismatched window or substitutes
/// a guessed frame. Zero means the caller should use the established seek path.
pub(crate) fn prefill_roto_prores_window(
    path: &Path, requested: &[Time], cancelled: &dyn Fn() -> bool,
) -> Result<usize> {
    if requested.len() < 2 || requested.len() > 4 { return Ok(0); }
    if cancelled() { return Err(error("CANCELLED", "media.video", "Roto decode window cancelled")); }
    let path_text = path.to_str().ok_or_else(|| fail("video path is not UTF-8"))?;
    let source_key = gpu_source_cache_key(path)?;
    let generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let times = requested.iter().map(|time| time.validated()).collect::<Result<Vec<_>>>()?;

    // Do not evict the first usable cached frame by prefetching behind it.
    let cached_prefix = times.iter().take_while(|time| {
        gpu_video_frame_cache_lookup(&gpu_video_frame_cache_key(&source_key, **time), generation).is_some()
    }).count();
    if cached_prefix > 0 {
        ensure_source_identity(path, &source_key)?;
        if cancelled() { return Err(error("CANCELLED", "media.video", "Roto decode window cancelled")); }
        return Ok(if CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) == generation {
            cached_prefix
        } else { 0 });
    }
    match gpu_video_source_pixel_format(path, &source_key, cancelled) {
        Ok(format) if format.eq_ignore_ascii_case("yuv444p12le") => {}
        Err(err) if terminal_video_decode_error(&err) => return Err(err),
        _ => return Ok(0),
    }
    let begin = Instant::now();
    let frames = match fallback_raw_video_window(path_text, &times, cancelled, Duration::from_secs(120)) {
        Ok(frames) => frames,
        Err(err) if terminal_video_decode_error(&err) => return Err(err),
        Err(_) => {
            ensure_source_identity(path, &source_key)?;
            if cancelled() { return Err(error("CANCELLED", "media.video", "Roto decode window cancelled")); }
            return Ok(0);
        }
    };
    ensure_source_identity(path, &source_key)?;
    if cancelled() { return Err(error("CANCELLED", "media.video", "Roto decode window cancelled")); }
    if CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) != generation { return Ok(0); }
    let count = frames.len();
    for (time, (pixels, pts, pixel_aspect, rotation_degrees, full_size, display_size))
        in times.into_iter().zip(frames)
    {
        let frame = Arc::new(DecodedVideoFrame {
            pixels, pts, pixel_aspect, rotation_degrees, full_size, display_size,
            decoder: "ffmpeg-fallback-raw".into(),
        });
        gpu_video_frame_cache_publish(gpu_video_frame_cache_key(&source_key, time), frame, generation);
    }
    crate::roto_broker::local_roto_stage("host_prores_window", begin.elapsed(), true);
    Ok(count)
}

pub fn decode_gpu_video_source_with_key_cancelable(
    path: &Path,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<(DecodedVideoFrame, String)> {
    if cancelled() {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    let time = time.validated()?;
    let generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let source_key = gpu_source_cache_key(path)?;
    update_gpu_media_source_counters(|counters| {
        counters.video_decode_calls = counters.video_decode_calls.saturating_add(1);
    });
    let frame_key = gpu_video_frame_cache_key(&source_key, time);
    if let Some(frame) = gpu_video_frame_cache_lookup(&frame_key, generation) {
        ensure_source_identity(path, &source_key)?;
        if cancelled() {
            return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
        }
        if CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) == generation {
            update_gpu_media_source_counters(|counters| {
                counters.video_decode_cache_hits =
                    counters.video_decode_cache_hits.saturating_add(1);
            });
            return Ok((frame.as_ref().clone(), frame_key));
        }
    }
    if let Some((frame, interval_key)) = guarded_video_sample_interval_cache_lookup(
        &source_key,
        time,
        generation,
        cancelled,
        || ensure_source_identity(path, &source_key),
    )? {
        return Ok((frame.as_ref().clone(), interval_key));
    }
    update_gpu_media_source_counters(|counters| {
        counters.video_decode_cache_misses = counters.video_decode_cache_misses.saturating_add(1);
    });
    let decode_started = Instant::now();
    let token = format!(
        "aetherflow-gpu-frame-{}-{}-{}",
        std::process::id(),
        MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let scratch_dir = crate::media_scratch::directory(128 * 1024 * 1024)?;
    let raw_path = scratch_dir.join(format!("{token}.yuv"));
    let args = vec![
        "frame-yuv".into(),
        path.display().to_string(),
        time.num.to_string(),
        time.den.to_string(),
        raw_path.display().to_string(),
    ];
    let interval_args = vec![
        "frame-yuv-interval".into(),
        path.display().to_string(),
        time.num.to_string(),
        time.den.to_string(),
        raw_path.display().to_string(),
    ];
    // The raw FFmpeg route already checks pixel format. Skip the separate
    // AVFoundation-only probe on Windows, retaining cancellation/identity guards.
    let native_format = if cfg!(windows) {
        Err(fail("AVFoundation is unavailable on Windows"))
    } else {
        gpu_video_source_pixel_format(path, &source_key, cancelled)
    };
    let native: Result<(DecodedVideoFrame, Option<VideoSampleInterval>)> =
        match native_format {
        Ok(source_pixel_format) if native_avfoundation_nv12_source_format(&source_pixel_format) => {
            let interval_attempt = run_frame_server_cancelable(&interval_args, cancelled).and_then(|bytes| {
                let interval = parse_native_yuv_interval_response(
                    &bytes,
                    time,
                    native_interval_output_exists(&raw_path),
                )?;
                Ok((bytes, interval))
            });
            let mut accepted_interval = None;
            let response = match interval_attempt {
                Ok((bytes, Some(interval))) => {
                    accepted_interval = Some(interval);
                    Ok(bytes)
                }
                Ok((_, None)) => run_frame_server_cancelable(&args, cancelled),
                Err(failure) if terminal_video_decode_error(&failure) => Err(failure),
                Err(_) => match std::fs::remove_file(&raw_path) {
                    Ok(()) => run_frame_server_cancelable(&args, cancelled),
                    Err(failure) if failure.kind() == std::io::ErrorKind::NotFound => {
                        run_frame_server_cancelable(&args, cancelled)
                    }
                    Err(_) => Err(cleanup_pending_error()),
                },
            };
            let decoded_response = response.and_then(|bytes| {
                update_gpu_media_source_counters(|counters| {
                    counters.helper_transfer_bytes = counters
                        .helper_transfer_bytes
                        .saturating_add(bytes.len() as u64);
                });
                let metadata: serde_json::Value = serde_json::from_slice(&bytes).map_err(fail)?;
                let width = metadata["width"]
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| fail("Native frame width is missing or invalid"))?;
                let height = metadata["height"]
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| fail("Native frame height is missing or invalid"))?;
                let y_stride = metadata["yStride"]
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| fail("Native luma stride is missing or invalid"))?;
                let chroma_stride = metadata["chromaStride"]
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| fail("Native chroma stride is missing or invalid"))?;
                let chroma_height = metadata["chromaHeight"]
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| fail("Native chroma height is missing or invalid"))?;
                if width == 0 || height == 0 || width > 8192 || height > 8192 {
                    return Err(fail("Native frame dimensions are invalid"));
                }
                let expected = u64::from(y_stride) * u64::from(height)
                    + u64::from(chroma_stride) * u64::from(chroma_height);
                if expected > 128 * 1024 * 1024 {
                    return Err(fail("Native frame byte count exceeds limit"));
                }
                let raw = std::fs::read(&raw_path).map_err(fail)?;
                update_gpu_media_source_counters(|counters| {
                    counters.helper_transfer_bytes = counters
                        .helper_transfer_bytes
                        .saturating_add(raw.len() as u64);
                });
                if raw.len() as u64 != expected {
                    return Err(fail("Native frame pixel data is incomplete"));
                }
                let planes = crate::gpu_media::DecodedVideoPlanes {
                    width,
                    height,
                    y_stride,
                    chroma_stride,
                    alpha_stride: 0,
                    chroma_width: metadata["chromaWidth"]
                        .as_u64()
                        .and_then(|value| u32::try_from(value).ok())
                        .ok_or_else(|| fail("Native chroma width is missing"))?,
                    chroma_height,
                    sample_bits: 8,
                    msb_aligned: false,
                    big_endian: false,
                    subsample_x: 2,
                    subsample_y: 2,
                    interleaved_chroma: true,
                    planar_rgb: false,
                    legacy_fallback_chroma_upsampling: false,
                    legacy_fallback_color_conversion: false,
                    avfoundation_left_vertical_chroma_compat: true,
                    uv_reversed: false,
                    full_range: false,
                    has_alpha: false,
                    matrix: metadata["matrix"]
                        .as_u64()
                        .and_then(|value| u8::try_from(value).ok())
                        .ok_or_else(|| fail("Native YUV matrix is missing"))?,
                    chroma_location: metadata["chromaLocation"]
                        .as_u64()
                        .and_then(|value| u8::try_from(value).ok())
                        .ok_or_else(|| fail("Native chroma siting is missing"))?,
                    source_transfer: metadata["transfer"]
                        .as_u64()
                        .and_then(|value| u8::try_from(value).ok())
                        .ok_or_else(|| fail("Native transfer function is missing"))?,
                    source_primaries: match metadata.get("primaries") {
                        None | Some(serde_json::Value::Null) => 0,
                        Some(value) => value
                            .as_u64()
                            .and_then(|value| u8::try_from(value).ok())
                            .ok_or_else(|| fail("Native source primaries are invalid"))?,
                    },
                    bytes: Arc::from(raw),
                };
                planes.validate()?;
                if accepted_interval.is_some()
                    && metadata["decoder"].as_str() != Some("avfoundation-yuv")
                {
                    return Err(interval_protocol_error(
                        "eligible interval did not use the verified AVFoundation YUV decoder",
                    ));
                }
                let pts: Time = serde_json::from_value(metadata["pts"].clone()).map_err(fail)?;
                let pts = pts.validated().map_err(fail)?;
                let full_width = metadata["fullWidth"]
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| fail("Native frame source width is missing"))?;
                let full_height = metadata["fullHeight"]
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| fail("Native frame source height is missing"))?;
                let pixel_aspect = metadata["pixelAspect"]
                    .as_f64()
                    .filter(|value| value.is_finite() && *value > 0.)
                    .ok_or_else(|| fail("Native frame pixel aspect is invalid"))?;
                let rotation_degrees = metadata["rotation"]
                    .as_u64()
                    .and_then(|value| u16::try_from(value).ok())
                    .filter(|value| matches!(value, 0 | 90 | 180 | 270))
                    .ok_or_else(|| fail("Native video rotation is invalid"))?;
                let display_width = metadata["displayWidth"]
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| fail("Native display width is missing"))?;
                let display_height = metadata["displayHeight"]
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| fail("Native display height is missing"))?;
                let expected_display_size = if matches!(rotation_degrees, 90 | 270) {
                    [height, width]
                } else {
                    [width, height]
                };
                if [display_width, display_height] != expected_display_size {
                    return Err(fail("Native oriented frame dimensions are inconsistent"));
                }
                Ok(DecodedVideoFrame {
                    pixels: DecodedVideoPixels::Planar(Arc::new(planes)),
                    pts,
                    full_size: [full_width, full_height],
                    pixel_aspect,
                    rotation_degrees,
                    display_size: [display_width, display_height],
                    decoder: metadata["decoder"]
                        .as_str()
                        .unwrap_or("avfoundation-yuv")
                        .to_owned(),
                })
            });
            decoded_response.map(|frame| (frame, accepted_interval))
        }
        Ok(source_pixel_format) => Err(error(
            "UNSUPPORTED_MEDIA_FORMAT",
            "media.video",
            &format!(
                "native AVFoundation NV12 is limited to verified 8-bit yuv420p sources; source pixel format is {source_pixel_format}"
            ),
        )),
        Err(error) => Err(error),
    };
    let _ = std::fs::remove_file(&raw_path);
    let native = guard_native_video_fallback(native, cancelled(), || {
        ensure_source_identity(path, &source_key)
    });
    let (frame, sample_interval) = with_gpu_video_fallback(native, || {
        let (pixels, pts, pixel_aspect, rotation_degrees, full_size, display_size) =
            fallback_raw_video_frame(
                path.to_str().unwrap_or(""),
                time,
                cancelled,
                Duration::from_secs(120),
            )?;
        let transfer_bytes = match &pixels {
            DecodedVideoPixels::Packed(raster) => raster.bytes.len(),
            DecodedVideoPixels::Planar(planes) => planes.bytes.len(),
        } as u64;
        update_gpu_media_source_counters(|counters| {
            counters.helper_transfer_bytes = counters
                .helper_transfer_bytes
                .saturating_add(transfer_bytes);
        });
        Ok((
            DecodedVideoFrame {
                pixels,
                pts,
                full_size,
                pixel_aspect,
                rotation_degrees,
                display_size,
                decoder: "ffmpeg-fallback-raw".into(),
            },
            None,
        ))
    })?;
    if cancelled() {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    let (frame, _) = with_source_identity(path, &source_key, || Ok(frame))?;
    if cancelled() {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    let returned_cache_key = if let Some(interval) = sample_interval {
        gpu_video_sample_interval_cache_publish(
            &source_key,
            interval,
            Arc::new(frame.clone()),
            generation,
        );
        gpu_video_sample_interval_cache_key(&source_key, interval)
    } else {
        gpu_video_frame_cache_publish(frame_key.clone(), Arc::new(frame.clone()), generation);
        frame_key
    };
    update_gpu_media_source_counters(|counters| {
        counters.decoded_video_bytes = counters
            .decoded_video_bytes
            .saturating_add(decoded_video_frame_bytes(&frame) as u64);
        counters.video_frame_decode_time_us = counters.video_frame_decode_time_us.saturating_add(
            decode_started
                .elapsed()
                .as_micros()
                .min(u128::from(u64::MAX)) as u64,
        );
    });
    Ok((frame, returned_cache_key))
}

fn gpu_video_source_pixel_format(
    path: &Path,
    source_key: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<String> {
    let cache = GPU_VIDEO_FORMAT_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    {
        let mut cache = cache.lock().map_err(fail)?;
        if let Some(index) = cache.iter().position(|(key, _)| key == source_key) {
            let entry = cache.remove(index);
            let pixel_format = entry.1.clone();
            cache.push(entry);
            return Ok(pixel_format);
        }
    }
    if cancelled() {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    let ffprobe = media_tool("AFS_FFPROBE", "ffprobe")
        .ok_or_else(|| fail("ffprobe is unavailable for source pixel-format admission"))?;
    let mut probe = media_command(&ffprobe);
    probe
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=pix_fmt",
            "-show_streams",
            "-of",
            "json",
        ])
        .arg(path);
    let result =
        run_media_tool_bounded(&mut probe, 1024 * 1024, cancelled, Duration::from_secs(60))?;
    if !result.status.success() {
        return Err(fail(String::from_utf8_lossy(&result.stderr)));
    }
    let metadata: serde_json::Value = serde_json::from_slice(&result.stdout).map_err(fail)?;
    let pixel_format = metadata["streams"]
        .as_array()
        .and_then(|streams| streams.first())
        .and_then(|stream| stream["pix_fmt"].as_str())
        .filter(|format| !format.is_empty())
        .ok_or_else(|| fail("ffprobe returned no source pixel format"))?
        .to_owned();
    ensure_source_identity(path, source_key)?;
    if cancelled() {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    if source_key.len() <= MAX_GPU_VIDEO_DECODE_CACHE_KEY_BYTES {
        let mut cache = cache.lock().map_err(fail)?;
        if let Some(index) = cache.iter().position(|(key, _)| key == source_key) {
            cache.remove(index);
        }
        while cache.len() >= MAX_GPU_VIDEO_DECODE_CACHE_ENTRIES {
            cache.remove(0);
        }
        cache.push((source_key.to_owned(), pixel_format.clone()));
    }
    Ok(pixel_format)
}

fn native_avfoundation_nv12_source_format(pixel_format: &str) -> bool {
    pixel_format == "yuv420p"
}

const FFMPEG_VIDEO_STREAM_ENTRIES: &str =
    "stream=width,height,time_base,sample_aspect_ratio,pix_fmt,color_range,color_space,color_transfer,color_primaries,chroma_location,codec_name,r_frame_rate,avg_frame_rate:stream_side_data=rotation";

fn ffmpeg_video_matrix_code(value: Option<&str>, matrix_inapplicable: bool) -> Result<u8> {
    // Planar GBR and packed RGB are already RGB; FFprobe's color_space field
    // does not describe YCbCr matrix coefficients for these layouts. Do not
    // infer RGB primaries from that field: color_primaries is parsed below.
    if matrix_inapplicable {
        return Ok(0);
    }
    match value.unwrap_or("unknown") {
        "bt709" => Ok(1),
        "bt2020nc" | "bt2020ncl" => Ok(2),
        "unknown" | "smpte170m" | "bt470bg" | "fcc" => Ok(0),
        other => Err(error(
            "UNSUPPORTED_MEDIA_FORMAT",
            "media.video",
            &format!("unsupported YUV matrix {other}"),
        )),
    }
}

fn ffmpeg_video_primaries_code(value: Option<&str>) -> u8 {
    match value.unwrap_or("unknown") {
        "unknown" => 0,
        "bt709" => 1,
        "bt2020" => 2,
        "smpte432" => 3, // Display P3 D65 (not DCI white / gamma)
        _ => 7,
    }
}

#[cfg(test)]
mod native_avfoundation_source_admission_tests {
    use super::native_avfoundation_nv12_source_format;

    #[test]
    fn native_nv12_admission_requires_verified_limited_8bit_420_source() {
        assert!(native_avfoundation_nv12_source_format("yuv420p"));
        for unsupported in [
            "yuvj420p",
            "yuv420p10le",
            "yuv420p12le",
            "yuv422p",
            "yuv444p",
            "gbrp",
            "unknown",
        ] {
            assert!(
                !native_avfoundation_nv12_source_format(unsupported),
                "source format {unsupported} must use the raw FFmpeg GPU fallback"
            );
        }
    }
}

#[cfg(test)]
pub(crate) fn decode_gpu_video_source_forced_ffmpeg_test(
    path: &Path,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<(DecodedVideoFrame, String)> {
    if cancelled() {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    let source_key = gpu_source_cache_key(path)?;
    let (pixels, pts, pixel_aspect, rotation_degrees, full_size, display_size) =
        fallback_raw_video_frame(
            path.to_str()
                .ok_or_else(|| fail("video path is not UTF-8"))?,
            time,
            cancelled,
            Duration::from_secs(120),
        )?;
    let frame = DecodedVideoFrame {
        pixels,
        pts,
        full_size,
        pixel_aspect,
        rotation_degrees,
        display_size,
        decoder: "ffmpeg-fallback-raw-test".into(),
    };
    let (frame, key) = with_source_identity(path, &source_key, || Ok(frame))?;
    if cancelled() {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    Ok((
        frame,
        format!(
            "{key}:video-profile=forced-ffmpeg-oracle-v1:frame={}/{}",
            time.num, time.den
        ),
    ))
}

#[cfg(test)]
pub(crate) fn legacy_ffmpeg_png_analysis_source_for_test(
    path: &Path,
    time: Time,
    max_dimension: u32,
) -> Result<crate::gpu_media::DecodedRaster> {
    let png = std::env::temp_dir().join(format!(
        "aetherflow-legacy-analysis-{}-{}.png",
        std::process::id(),
        MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
    ));
    let result = fallback_frame_limited(
        path.to_str()
            .ok_or_else(|| fail("video path is not UTF-8"))?,
        time,
        &png,
        max_dimension,
    )
    .and_then(|_| image_raster(&png))
    .and_then(|raster| {
        if let Some(linear) = raster.linear {
            let bytes = linear
                .into_iter()
                .flat_map(|pixel| pixel.into_iter().flat_map(f32::to_le_bytes))
                .collect();
            crate::gpu_media::DecodedRaster::from_packed(
                raster.width,
                raster.height,
                4,
                32,
                false,
                crate::gpu_media::ChannelOrder::Native,
                crate::gpu_media::AlphaMode::Straight,
                bytes,
            )
        } else {
            crate::gpu_media::DecodedRaster::from_packed(
                raster.width,
                raster.height,
                4,
                8,
                true,
                crate::gpu_media::ChannelOrder::Native,
                crate::gpu_media::AlphaMode::Straight,
                raster.rgba,
            )
        }
    });
    let _ = std::fs::remove_file(png);
    result
}

const GPU_VIDEO_DECODE_PROFILE: &str = "verified-yuv420p8-avfoundation-ffmpeg-planes-v2";

fn gpu_video_frame_cache_key(source_key: &str, time: Time) -> String {
    format!(
        "{source_key}:video-profile={GPU_VIDEO_DECODE_PROFILE}:frame={}/{}",
        time.num, time.den
    )
}

pub fn gpu_video_source_cache_key(path: &Path, time: Time) -> Result<String> {
    let time = time.validated()?;
    Ok(gpu_video_frame_cache_key(
        &gpu_source_cache_key(path)?,
        time,
    ))
}

#[cfg(test)]
mod gpu_video_sample_interval_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn interval_success(request: Time) -> serde_json::Value {
        serde_json::json!({
            "operation": "frame-yuv-interval",
            "eligible": true,
            "requestPts": {"num": request.num, "den": request.den},
            "pts": {"num": 1, "den": 30},
            "sampleInterval": {
                "lower": {"num": 1, "den": 30},
                "upper": {"num": 1, "den": 15},
                "provenance": "avsamplecursor-adjacent-v1"
            },
            "width": 320,
            "height": 180,
            "yStride": 320,
            "chromaStride": 320,
            "chromaWidth": 160,
            "chromaHeight": 90,
            "matrix": 1,
            "transfer": 3,
            "primaries": 1,
            "chromaLocation": 1,
            "decoder": "avfoundation-yuv",
            "pixelFormatFourCC": 0x34323076_i64,
            "planeCount": 2
        })
    }

    fn test_frame(pts: Time, byte: u8) -> Arc<DecodedVideoFrame> {
        let raster = Arc::new(
            crate::gpu_media::DecodedRaster::from_packed(
                1,
                1,
                4,
                8,
                true,
                crate::gpu_media::ChannelOrder::Native,
                crate::gpu_media::AlphaMode::Opaque,
                vec![byte; 4],
            )
            .unwrap(),
        );
        Arc::new(DecodedVideoFrame {
            pixels: DecodedVideoPixels::Packed(raster),
            pts,
            full_size: [1, 1],
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            display_size: [1, 1],
            decoder: "interval-test".into(),
        })
    }

    #[test]
    fn half_open_interval_validates_exact_rational_edges_and_lower_sample_pts() {
        let lower = Time::new(1, 30).unwrap();
        let upper = Time::new(2, 30).unwrap();
        assert!(validate_video_sample_interval(lower, lower, lower, upper).is_ok());
        let inside = Time::new(1, 24).unwrap();
        assert!(validate_video_sample_interval(inside, lower, lower, upper).is_ok());
        assert!(validate_video_sample_interval(upper, lower, lower, upper).is_err());
        assert!(validate_video_sample_interval(inside, inside, lower, upper).is_err());
        assert!(validate_video_sample_interval(inside, lower, upper, lower).is_err());
        assert!(validate_video_sample_interval(lower, lower, lower, lower).is_err());
    }

    #[test]
    fn interval_response_accepts_success_and_typed_refusal_only() {
        let request = Time::new(1, 24).unwrap();
        let success = interval_success(request);
        let bytes = serde_json::to_vec(&success).unwrap();
        assert_eq!(
            parse_native_yuv_interval_response(&bytes, request, true).unwrap(),
            Some(VideoSampleInterval {
                lower: Time::new(1, 30).unwrap(),
                upper: Time::new(1, 15).unwrap(),
            })
        );
        let refusal = serde_json::json!({
            "operation": "frame-yuv-interval",
            "eligible": false,
            "requestPts": {"num": request.num, "den": request.den},
            "reason": "no_upper_sample",
            "sampleDecoded": true
        });
        let bytes = serde_json::to_vec(&refusal).unwrap();
        assert_eq!(
            parse_native_yuv_interval_response(&bytes, request, false).unwrap(),
            None
        );
        assert!(parse_native_yuv_interval_response(&bytes, request, true).is_err());

        for reason in ["cursor_step_limit", "invalid_cursor_time"] {
            let refusal = serde_json::json!({
                "operation": "frame-yuv-interval",
                "eligible": false,
                "requestPts": {"num": request.num, "den": request.den},
                "reason": reason
            });
            assert_eq!(
                parse_native_yuv_interval_response(
                    &serde_json::to_vec(&refusal).unwrap(),
                    request,
                    false
                )
                .unwrap(),
                None
            );
        }

        for invalid in [
            serde_json::json!({"operation":"other","eligible":true}),
            serde_json::json!({"operation":"frame-yuv-interval","eligible":false,"requestPts":{"num":1,"den":24},"reason":"made_up"}),
            serde_json::json!({"operation":"frame-yuv-interval","eligible":false,"requestPts":{"num":1,"den":24},"reason":"reader_refused","pts":{"num":1,"den":30}}),
        ] {
            assert!(parse_native_yuv_interval_response(
                &serde_json::to_vec(&invalid).unwrap(),
                request,
                false
            )
            .is_err());
        }
        let mut non_normalized = success;
        non_normalized["sampleInterval"]["lower"] = serde_json::json!({"num":2,"den":60});
        assert!(parse_native_yuv_interval_response(
            &serde_json::to_vec(&non_normalized).unwrap(),
            request,
            true
        )
        .is_err());
        for field in ["decoder", "pixelFormatFourCC", "planeCount"] {
            let mut wrong_layout = interval_success(request);
            wrong_layout[field] = match field {
                "decoder" => serde_json::json!("ffmpeg"),
                "pixelFormatFourCC" => serde_json::json!(0),
                _ => serde_json::json!(1),
            };
            assert!(parse_native_yuv_interval_response(
                &serde_json::to_vec(&wrong_layout).unwrap(),
                request,
                true
            )
            .is_err());
        }
    }

    #[test]
    fn interval_cache_uses_source_profile_generation_and_half_open_membership() {
        let _guard = media_cache_test_guard();
        let cache = GPU_VIDEO_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
        cache.lock().unwrap().clear();
        let generation = CACHE_GENERATION.load(Ordering::SeqCst);
        let interval = VideoSampleInterval {
            lower: Time::new(1, 30).unwrap(),
            upper: Time::new(1, 15).unwrap(),
        };
        let frame = test_frame(interval.lower, 7);
        gpu_video_sample_interval_cache_publish("source-A", interval, frame, generation);
        assert!(
            gpu_video_sample_interval_cache_lookup("source-A", interval.lower, generation)
                .is_some()
        );
        assert!(gpu_video_sample_interval_cache_lookup(
            "source-A",
            Time::new(1, 24).unwrap(),
            generation
        )
        .is_some());
        assert!(
            gpu_video_sample_interval_cache_lookup("source-A", interval.upper, generation)
                .is_none()
        );
        assert!(gpu_video_sample_interval_cache_lookup(
            "source-B",
            Time::new(1, 24).unwrap(),
            generation
        )
        .is_none());
        assert!(gpu_video_sample_interval_cache_lookup(
            "source-A",
            Time::new(1, 24).unwrap(),
            generation.wrapping_add(1)
        )
        .is_none());
        let key = gpu_video_sample_interval_cache_key("source-A", interval);
        assert!(key.contains(GPU_VIDEO_INTERVAL_DECODE_PROFILE));
        assert!(gpu_video_frame_cache_lookup(&key, generation).is_none());
        cache.lock().unwrap().clear();
    }

    #[test]
    fn interval_cache_rejects_profile_looking_source_identity_prefix_collision() {
        let _guard = media_cache_test_guard();
        let cache = GPU_VIDEO_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
        cache.lock().unwrap().clear();
        let generation = CACHE_GENERATION.load(Ordering::SeqCst);
        let source_a = "source-A";
        let source_b =
            format!("{source_a}:video-profile={GPU_VIDEO_INTERVAL_DECODE_PROFILE}:sample=[");
        let interval = VideoSampleInterval {
            lower: Time::new(1, 30).unwrap(),
            upper: Time::new(1, 15).unwrap(),
        };
        gpu_video_sample_interval_cache_publish(
            &source_b,
            interval,
            test_frame(interval.lower, 19),
            generation,
        );
        assert!(gpu_video_sample_interval_cache_lookup(
            source_a,
            Time::new(1, 24).unwrap(),
            generation
        )
        .is_none());
        assert!(gpu_video_sample_interval_cache_lookup(
            &source_b,
            Time::new(1, 24).unwrap(),
            generation
        )
        .is_some());
        cache.lock().unwrap().clear();
    }

    #[test]
    fn native_interval_output_probe_detects_any_filesystem_entry() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-interval-output-probe-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("file");
        let directory = root.join("directory");
        #[cfg(unix)]
        let broken_symlink = root.join("broken-symlink");
        assert!(!native_interval_output_exists(&file));
        std::fs::write(&file, b"x").unwrap();
        std::fs::create_dir(&directory).unwrap();
        assert!(native_interval_output_exists(&file));
        assert!(native_interval_output_exists(&directory));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("missing-target"), &broken_symlink).unwrap();
            assert!(native_interval_output_exists(&broken_symlink));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interval_cache_hit_checks_cancel_source_identity_and_generation() {
        let _guard = media_cache_test_guard();
        let cache = GPU_VIDEO_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
        cache.lock().unwrap().clear();
        let generation = CACHE_GENERATION.load(Ordering::SeqCst);
        let interval = VideoSampleInterval {
            lower: Time::new(1, 30).unwrap(),
            upper: Time::new(1, 15).unwrap(),
        };
        gpu_video_sample_interval_cache_publish(
            "source-guarded",
            interval,
            test_frame(interval.lower, 8),
            generation,
        );
        let cancelled = AtomicBool::new(true);
        let result = guarded_video_sample_interval_cache_lookup(
            "source-guarded",
            Time::new(1, 24).unwrap(),
            generation,
            &|| cancelled.load(Ordering::SeqCst),
            || Ok(()),
        );
        assert_eq!(result.unwrap_err().code, "CANCELLED");

        let changed = guarded_video_sample_interval_cache_lookup(
            "source-guarded",
            Time::new(1, 24).unwrap(),
            generation,
            &|| false,
            || Err(error("MEDIA_CHANGED_DURING_READ", "test", "changed")),
        );
        assert_eq!(changed.unwrap_err().code, "MEDIA_CHANGED_DURING_READ");

        let cancelled = AtomicBool::new(false);
        let late_cancel = guarded_video_sample_interval_cache_lookup(
            "source-guarded",
            Time::new(1, 24).unwrap(),
            generation,
            &|| cancelled.load(Ordering::SeqCst),
            || {
                cancelled.store(true, Ordering::SeqCst);
                Ok(())
            },
        );
        assert_eq!(late_cancel.unwrap_err().code, "CANCELLED");
        cache.lock().unwrap().clear();
    }

    #[test]
    fn interval_entries_share_existing_entry_byte_and_lru_budgets() {
        let _guard = media_cache_test_guard();
        let cache = GPU_VIDEO_DECODE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
        cache.lock().unwrap().clear();
        let generation = CACHE_GENERATION.load(Ordering::SeqCst);
        for index in 0..=MAX_GPU_VIDEO_DECODE_CACHE_ENTRIES {
            let pts = Time::new(index as i64, 24).unwrap();
            let interval = VideoSampleInterval {
                lower: pts,
                upper: Time::new(index as i64 + 1, 24).unwrap(),
            };
            gpu_video_sample_interval_cache_publish(
                &format!("interval-entry-{index}"),
                interval,
                test_frame(pts, index as u8),
                generation,
            );
        }
        assert_eq!(
            cache.lock().unwrap().len(),
            MAX_GPU_VIDEO_DECODE_CACHE_ENTRIES
        );
        assert!(gpu_video_sample_interval_cache_lookup(
            "interval-entry-0",
            Time::new(1, 48).unwrap(),
            generation
        )
        .is_none());
        let (_, retained_bytes) = gpu_video_frame_cache_usage(&cache.lock().unwrap());
        assert!(retained_bytes <= MAX_GPU_VIDEO_DECODE_CACHE_KEY_BYTES);
        cache.lock().unwrap().clear();

        for index in 0..44 {
            let pts = Time::new(index as i64, 24).unwrap();
            let interval = VideoSampleInterval {
                lower: pts,
                upper: Time::new(index as i64 + 1, 24).unwrap(),
            };
            let raster = Arc::new(
                crate::gpu_media::DecodedRaster::from_packed(
                    768,
                    1024,
                    4,
                    8,
                    true,
                    crate::gpu_media::ChannelOrder::Native,
                    crate::gpu_media::AlphaMode::Opaque,
                    vec![index as u8; 768 * 1024 * 4],
                )
                .unwrap(),
            );
            let frame = Arc::new(DecodedVideoFrame {
                pixels: DecodedVideoPixels::Packed(raster),
                pts,
                full_size: [768, 1024],
                pixel_aspect: 1.0,
                rotation_degrees: 0,
                display_size: [768, 1024],
                decoder: "interval-byte-budget-test".into(),
            });
            gpu_video_sample_interval_cache_publish(
                &format!("interval-byte-budget-{index}"),
                interval,
                frame,
                generation,
            );
        }
        let cache = cache.lock().unwrap();
        assert!(gpu_video_frame_cache_usage(&cache).0 <= MAX_GPU_VIDEO_DECODE_CACHE_BYTES);
        assert!(!cache
            .iter()
            .any(|entry| entry.key.contains("interval-byte-budget-0")));
        assert!(cache
            .iter()
            .any(|entry| entry.key.contains("interval-byte-budget-43")));
    }
}

#[cfg(test)]
mod gpu_source_identity_tests {
    use super::{
        gpu_source_cache_key, read_gpu_source_bytes_with_key,
        read_gpu_source_bytes_with_key_after_read, with_source_identity,
    };
    use std::{
        fs,
        sync::{Arc, Barrier},
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn video_frame_identity_uses_decoder_profile_pts_and_source_fingerprint() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-video-frame-identity-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("source.mov");
        fs::write(&path, b"first source bytes").unwrap();

        let t0 = super::gpu_video_source_cache_key(&path, super::Time::new(0, 1).unwrap()).unwrap();
        let same_t0 =
            super::gpu_video_source_cache_key(&path, super::Time::new(0, 24).unwrap()).unwrap();
        let t1 =
            super::gpu_video_source_cache_key(&path, super::Time::new(1, 24).unwrap()).unwrap();
        assert_eq!(t0, same_t0, "equivalent rational PTS values share a key");
        assert_ne!(t0, t1, "different frame PTS values have different keys");
        assert!(t0.contains("video-profile=verified-yuv420p8-avfoundation-ffmpeg-planes-v2"));

        fs::write(&path, b"replacement source bytes with a different length").unwrap();
        let replaced =
            super::gpu_video_source_cache_key(&path, super::Time::new(0, 1).unwrap()).unwrap();
        assert_ne!(
            t0, replaced,
            "a changed source fingerprint changes the frame key"
        );
        let invalid_time = super::gpu_video_source_cache_key(&path, super::Time { num: 0, den: 0 });
        assert!(invalid_time.is_err(), "invalid frame times are refused");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn decode_identity_rejects_source_replacement_before_return() {
        let nonce = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-source-identity-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("source.bin");
        fs::write(&path, b"old source bytes").unwrap();
        let expected = gpu_source_cache_key(&path).unwrap();
        let entered_decode = Arc::new(Barrier::new(2));
        let allow_decode_return = Arc::new(Barrier::new(2));

        let worker_path = path.clone();
        let worker_expected = expected.clone();
        let worker_entered = entered_decode.clone();
        let worker_allow = allow_decode_return.clone();
        let worker = std::thread::spawn(move || {
            with_source_identity(&worker_path, &worker_expected, || {
                worker_entered.wait();
                worker_allow.wait();
                Ok("decoded old bytes")
            })
        });

        entered_decode.wait();
        #[cfg(windows)]
        fs::write(&path, b"new replacement bytes").unwrap();
        #[cfg(not(windows))]
        {
            let replacement = root.join("replacement.bin");
            fs::write(&replacement, b"new replacement bytes").unwrap();
            fs::rename(&replacement, &path).unwrap();
        }
        allow_decode_return.wait();
        let error = worker.join().unwrap().unwrap_err();
        assert_eq!(error.code, "MEDIA_CHANGED_DURING_DECODE");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn bounded_source_read_returns_identity_and_refuses_oversize_before_read() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-bounded-source-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("source.svg");
        fs::write(&path, b"<svg/>").unwrap();
        let (bytes, identity) = read_gpu_source_bytes_with_key(&path, 16, "test").unwrap();
        assert_eq!(bytes, b"<svg/>");
        assert_eq!(identity, gpu_source_cache_key(&path).unwrap());
        assert_eq!(
            read_gpu_source_bytes_with_key(&path, 5, "test")
                .unwrap_err()
                .code,
            "LIMIT_EXCEEDED"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn bounded_source_read_rejects_replacement_before_returning_identity() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-bounded-source-race-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("source.svg");
        fs::write(&path, b"<svg/>").unwrap();
        let replacement = root.join("replacement.svg");
        fs::write(&replacement, b"<svg id='new'/>").unwrap();
        let error = read_gpu_source_bytes_with_key_after_read(&path, 32, "test", || {
            #[cfg(windows)]
            fs::write(&path, b"new source").unwrap();
            #[cfg(not(windows))]
            fs::rename(&replacement, &path).unwrap();
        })
        .unwrap_err();
        assert_eq!(error.code, "MEDIA_CHANGED_DURING_READ");
        let _ = fs::remove_dir_all(root);
    }
}

fn native_artwork(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        ["ai", "pdf", "psd"]
            .iter()
            .any(|e| s.eq_ignore_ascii_case(e))
    })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FlatPdfArtwork {
    width: u32,
    height: u32,
    paths: Vec<FlatPdfPath>,
    #[serde(default)]
    images: Vec<FlatPdfImage>,
    #[serde(default, rename = "axialShadings")]
    axial_shadings: Vec<FlatPdfAxialShading>,
    #[serde(default, rename = "paintOrder")]
    paint_order: Vec<String>,
    #[serde(default)]
    image_payload_version: Option<u32>,
    #[serde(default)]
    image_payload_bytes: Option<u64>,
    #[serde(skip)]
    image_payload_data: Arc<[u8]>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FlatPdfAxialShading {
    #[serde(default)]
    id: String,
    d: String,
    coords: [f64; 4],
    domain: [f64; 2],
    function_domain: [f64; 2],
    c0: [f64; 3],
    c1: [f64; 3],
    exponent: f64,
    extend: [bool; 2],
    inverse: [f64; 6],
    opacity: f64,
    #[serde(default)]
    function_range: Option<[f64; 6]>,
    #[serde(default)]
    bbox: Option<[f64; 4]>,
    clips: Vec<FlatPdfClip>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FlatPdfImage {
    #[serde(default)]
    href: Option<String>,
    #[serde(default)]
    raw_samples: Option<String>,
    #[serde(default)]
    sample_width: Option<u32>,
    #[serde(default)]
    sample_height: Option<u32>,
    #[serde(default)]
    raw_payload_offset: Option<u64>,
    #[serde(default)]
    raw_payload_length: Option<u64>,
    #[serde(default)]
    raw_row_bytes: Option<u32>,
    #[serde(default)]
    raw_pixel_format: Option<String>,
    #[serde(skip)]
    raw_pixels: Option<FlatPdfImageRawPixels>,
    #[serde(default)]
    pdf_color_space: FlatPdfImageColorSpace,
    #[serde(default = "pdf_image_default_opacity")]
    opacity: f64,
    transform: [f64; 6],
    // Retained from PDF metadata; current SVG sampling does not apply it.
    #[expect(
        dead_code,
        reason = "Preserve parsed PDF Interpolate metadata while SVG sampling policy remains unimplemented"
    )]
    interpolate: bool,
    clips: Vec<FlatPdfClip>,
}

struct FlatPdfImageRawPixels {
    width: u32,
    height: u32,
    row_bytes: u32,
    format: String,
    bytes: Arc<[u8]>,
}

fn pdf_image_default_opacity() -> f64 {
    1.0
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
enum FlatPdfImageColorSpace {
    #[default]
    DeviceRGB,
    DeviceGray,
}

impl FlatPdfImageColorSpace {
    fn as_pdf_name(self) -> &'static str {
        match self {
            Self::DeviceRGB => "DeviceRGB",
            Self::DeviceGray => "DeviceGray",
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FlatPdfPath {
    d: String,
    #[serde(default)]
    stroke_d: Option<String>,
    #[serde(default)]
    stroke_transform: Option<[f64; 6]>,
    fill_color: Option<[f64; 4]>,
    fill_rule: String,
    stroke: Option<FlatPdfStroke>,
    clips: Vec<FlatPdfClip>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FlatPdfStroke {
    color: [f64; 4],
    width: f64,
    hairline: bool,
    cap: String,
    join: String,
    miter_limit: f64,
    dash: Vec<f64>,
    dash_phase: f64,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FlatPdfClip {
    d: String,
    rule: String,
}

fn flat_psd_header_dimensions(path: &Path) -> Result<(u32, u32)> {
    use std::io::Read;
    let metadata = std::fs::metadata(path).map_err(fail)?;
    if metadata.len() < 26 || metadata.len() > 512 * 1024 * 1024 {
        return Err(fail("PSD header or file size is invalid"));
    }
    let mut header = [0u8; 26];
    std::fs::File::open(path)
        .and_then(|file| file.take(header.len() as u64).read_exact(&mut header))
        .map_err(fail)?;
    if &header[0..4] != b"8BPS"
        || u16::from_be_bytes([header[4], header[5]]) != 1
        || header[6..12].iter().any(|byte| *byte != 0)
    {
        return Err(fail("Unsupported or malformed PSD header"));
    }
    let channels = u16::from_be_bytes([header[12], header[13]]);
    let height = u32::from_be_bytes(header[14..18].try_into().map_err(fail)?);
    let width = u32::from_be_bytes(header[18..22].try_into().map_err(fail)?);
    let depth = u16::from_be_bytes([header[22], header[23]]);
    let color_mode = u16::from_be_bytes([header[24], header[25]]);
    let pixels = u64::from(width).checked_mul(u64::from(height));
    if channels == 0
        || channels > 56
        || width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || pixels.is_none_or(|count| count > 16_777_216)
        || !matches!(depth, 1 | 8 | 16 | 32)
        || !matches!(color_mode, 0 | 1 | 2 | 3 | 4 | 7 | 8 | 9)
    {
        return Err(fail(
            "PSD header dimensions, depth, or color mode are unsupported",
        ));
    }
    Ok((width, height))
}

/// Parse the supported PDF/AI path subset as bounded scalar geometry, then
/// rasterize and pack it with the resident GPU vector path. This deliberately
/// does not call Quartz page rasterization or fall back to the flattened CPU
/// artwork helper when the vector parser rejects an operator.
fn flat_pdf_vector_artwork(path: &Path) -> Result<FlatPdfArtwork> {
    flat_pdf_vector_artwork_cancelable(path, &|| false)
}

fn flat_pdf_vector_artwork_cancelable(
    path: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<FlatPdfArtwork> {
    let key = gpu_source_cache_key(path)?;
    with_source_identity(path, &key, || {
        flat_pdf_vector_artwork_unchecked(path, cancelled)
    })
    .map(|(artwork, _)| artwork)
}

fn valid_pdf_path_data(data: &str) -> bool {
    if data.is_empty()
        || data.len() > 32_768
        || !data
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b" .+-eEMLCZ".contains(&byte))
    {
        return false;
    }
    let mut tokens = data.split_ascii_whitespace();
    let mut saw_move = false;
    let mut command_count = 0usize;
    while let Some(command) = tokens.next() {
        command_count += 1;
        if command_count > 8192 {
            return false;
        }
        let (letter, number_count) = match command {
            "M" => {
                saw_move = true;
                ('M', 2)
            }
            "L" => ('L', 2),
            "C" => ('C', 6),
            "Z" => ('Z', 0),
            _ => return false,
        };
        if letter != 'M' && !saw_move {
            return false;
        }
        for _ in 0..number_count {
            let Some(value) = tokens.next().and_then(|token| token.parse::<f64>().ok()) else {
                return false;
            };
            if !value.is_finite() {
                return false;
            }
        }
    }
    saw_move && command_count > 0
}

/// Validates and attaches the helper's byte-preserving ImageIO JPEG payload.
/// The 18-byte header is `AFPDF1`, record count (u32 BE), and data length
/// (u64 BE); each image record must occupy the next contiguous range.
fn decode_pdf_image_payload(artwork: &mut FlatPdfArtwork) -> Result<()> {
    const HEADER_BYTES: usize = 18;
    const MAX_BYTES: usize = 128 * 1024 * 1024;
    let records: Vec<usize> = artwork
        .images
        .iter()
        .enumerate()
        .filter_map(|(index, image)| image.raw_payload_offset.map(|_| index))
        .collect();
    let data = &artwork.image_payload_data;
    if data.len() < HEADER_BYTES || &data[..6] != b"AFPDF1" {
        return Err(fail("PDF image payload header is missing or invalid"));
    }
    let count = u32::from_be_bytes(data[6..10].try_into().map_err(fail)?) as usize;
    let data_len = usize::try_from(u64::from_be_bytes(data[10..18].try_into().map_err(fail)?))
        .map_err(fail)?;
    if count != records.len()
        || data_len > MAX_BYTES
        || data_len != data.len() - HEADER_BYTES
        || artwork.image_payload_version != Some(1)
        || artwork.image_payload_bytes != Some(data_len as u64)
    {
        return Err(fail("PDF image payload header does not match its metadata"));
    }
    let mut cursor = HEADER_BYTES;
    for image in &mut artwork.images {
        let has_any_raw_field = image.raw_payload_offset.is_some()
            || image.raw_payload_length.is_some()
            || image.raw_row_bytes.is_some()
            || image.raw_pixel_format.is_some();
        if !has_any_raw_field {
            continue;
        }
        let (Some(offset), Some(length), Some(row_bytes), Some(format), Some(width), Some(height)) = (
            image.raw_payload_offset,
            image.raw_payload_length,
            image.raw_row_bytes,
            image.raw_pixel_format.as_deref(),
            image.sample_width,
            image.sample_height,
        ) else {
            return Err(fail("PDF raw JPEG image metadata is incomplete"));
        };
        if image.href.is_none()
            || image.raw_samples.is_some()
            || usize::try_from(offset).ok() != Some(cursor)
            || width == 0
            || height == 0
            || width > 8192
            || height > 8192
            || u64::from(width) * u64::from(height) > 16_777_216
        {
            return Err(fail("PDF raw JPEG image range or dimensions are invalid"));
        }
        let (channels, _alpha_mode, expected_space) = match format {
            "Rgbx8" => (
                4usize,
                crate::gpu_svg::PdfImageAlphaMode::Opaque,
                FlatPdfImageColorSpace::DeviceRGB,
            ),
            "Gray8" => (
                1usize,
                crate::gpu_svg::PdfImageAlphaMode::Opaque,
                FlatPdfImageColorSpace::DeviceGray,
            ),
            _ => return Err(fail("PDF ImageIO provider layout is unsupported")),
        };
        let min_row = usize::try_from(width)
            .ok()
            .and_then(|width| width.checked_mul(channels))
            .ok_or_else(|| fail("PDF raw JPEG row size overflowed"))?;
        let row_bytes = usize::try_from(row_bytes).map_err(fail)?;
        let expected_len = row_bytes
            .checked_mul(usize::try_from(height).map_err(fail)?)
            .ok_or_else(|| fail("PDF raw JPEG payload length overflowed"))?;
        let end = cursor
            .checked_add(expected_len)
            .ok_or_else(|| fail("PDF raw JPEG payload range overflowed"))?;
        let color_space_matches = matches!(
            (image.pdf_color_space, expected_space),
            (
                FlatPdfImageColorSpace::DeviceRGB,
                FlatPdfImageColorSpace::DeviceRGB
            ) | (
                FlatPdfImageColorSpace::DeviceGray,
                FlatPdfImageColorSpace::DeviceGray
            )
        );
        if !color_space_matches
            || row_bytes < min_row
            || expected_len != usize::try_from(length).map_err(fail)?
            || end > data.len()
        {
            return Err(fail(
                "PDF raw JPEG layout does not match its image metadata",
            ));
        }
        image.raw_pixels = Some(FlatPdfImageRawPixels {
            width,
            height,
            row_bytes: u32::try_from(row_bytes).map_err(fail)?,
            format: format.to_owned(),
            bytes: Arc::from(&data[cursor..end]),
        });
        image.raw_payload_offset = None;
        image.raw_payload_length = None;
        image.raw_row_bytes = None;
        image.raw_pixel_format = None;
        image.sample_width = None;
        image.sample_height = None;
        cursor = end;
    }
    if cursor != data.len() || records.len() != count {
        return Err(fail("PDF image payload has gaps or unreferenced bytes"));
    }
    artwork.image_payload_data = Arc::from([]);
    Ok(())
}

fn create_private_pdf_payload_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(path)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir(path)
    }
}

fn read_private_pdf_payload(path: &Path, max_bytes: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;

    let link_metadata = std::fs::symlink_metadata(path)?;
    if !link_metadata.file_type().is_file() || link_metadata.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "PDF image payload is not a bounded regular file",
        ));
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(path)?;
    let opened_metadata = file.metadata()?;
    if !opened_metadata.is_file() || opened_metadata.len() != link_metadata.len() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "PDF image payload changed during validation",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if opened_metadata.dev() != link_metadata.dev()
            || opened_metadata.ino() != link_metadata.ino()
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "PDF image payload identity changed during validation",
            ));
        }
    }
    let mut payload = Vec::with_capacity(opened_metadata.len() as usize);
    let mut limited = file.take(max_bytes.saturating_add(1));
    limited.read_to_end(&mut payload)?;
    if payload.len() as u64 != opened_metadata.len() || payload.len() as u64 > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "PDF image payload changed or exceeds its byte limit",
        ));
    }
    Ok(payload)
}

fn flat_pdf_vector_artwork_unchecked(
    path: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<FlatPdfArtwork> {
    if cancelled() {
        return Err(error("CANCELLED", "media.native-artwork", "cancelled"));
    }
    let metadata = std::fs::metadata(path).map_err(fail)?;
    // The native helper enforces the same 128 MiB document bound. Keep this
    // GPU transport admission aligned with that producer boundary.
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > 128 * 1024 * 1024 {
        return Err(fail(
            "PDF/AI source is empty or exceeds the artwork input limit",
        ));
    }
    let payload_dir = std::env::temp_dir().join(format!(
        "aetherflow-pdf-image-payload-{}-{}",
        std::process::id(),
        MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    create_private_pdf_payload_dir(&payload_dir).map_err(fail)?;
    let payload_path = payload_dir.join("images.afpdf");
    let helper_result = run_native_helper_cancelable_limited(
        &[
            "vector-artwork-gpu-payload".into(),
            path.display().to_string(),
            payload_path.display().to_string(),
        ],
        cancelled,
        1_048_576,
    )
    .and_then(|source| {
        if cancelled() {
            return Err(error("CANCELLED", "media.native-artwork", "cancelled"));
        }
        let payload =
            read_private_pdf_payload(&payload_path, 128 * 1024 * 1024 + 18).map_err(fail)?;
        if cancelled() {
            return Err(error("CANCELLED", "media.native-artwork", "cancelled"));
        }
        Ok((source, payload))
    });
    let cleanup_result = std::fs::remove_dir_all(&payload_dir);
    let (source, image_payload_data) = match helper_result {
        Ok(result) => {
            cleanup_result.map_err(fail)?;
            result
        }
        Err(err) => {
            let _ = cleanup_result;
            return Err(err);
        }
    };
    update_gpu_media_source_counters(|counters| {
        counters.helper_transfer_bytes = counters
            .helper_transfer_bytes
            .saturating_add(source.len() as u64)
            .saturating_add(image_payload_data.len() as u64);
    });
    if source.len() > 1_048_576 {
        return Err(fail("PDF vector geometry exceeds its bounded result size"));
    }
    let mut artwork: FlatPdfArtwork = serde_json::from_slice(&source).map_err(fail)?;
    artwork.image_payload_data = Arc::from(image_payload_data);
    decode_pdf_image_payload(&mut artwork)?;
    if artwork.width == 0
        || artwork.height == 0
        || artwork.width > 8192
        || artwork.height > 8192
        || (artwork.paths.is_empty()
            && artwork.images.is_empty()
            && artwork.axial_shadings.is_empty())
        || artwork.paths.len() > 128
        || artwork.axial_shadings.len() > 64
        || artwork.paths.len() + artwork.images.len() + artwork.axial_shadings.len() > 256
    {
        return Err(fail("PDF vector dimensions or path count are unsupported"));
    }
    for path in &artwork.paths {
        if !valid_pdf_path_data(&path.d)
            || path
                .stroke_d
                .as_deref()
                .is_some_and(|data| !valid_pdf_path_data(data))
            || path
                .stroke_transform
                .is_some_and(|transform| transform.iter().any(|value| !value.is_finite()))
            || !matches!(path.fill_rule.as_str(), "nonzero" | "evenodd")
            || path.fill_color.is_none() && path.stroke.is_none()
            || path.fill_color.is_some_and(|color| {
                color
                    .iter()
                    .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
            })
            || path.clips.len() > 64
            || path.clips.iter().any(|clip| {
                !valid_pdf_path_data(&clip.d)
                    || !matches!(clip.rule.as_str(), "nonzero" | "evenodd")
            })
            || path.stroke.as_ref().is_some_and(|stroke| {
                stroke.width < 0.0
                    || stroke.hairline != (stroke.width == 0.0)
                    || !stroke.width.is_finite()
                    || !stroke.miter_limit.is_finite()
                    || stroke.miter_limit < 1.0
                    || !matches!(stroke.cap.as_str(), "butt" | "round" | "square")
                    || !matches!(stroke.join.as_str(), "miter" | "round" | "bevel")
                    || !matches!(stroke.dash.len(), 0..=32)
                    || stroke
                        .dash
                        .iter()
                        .any(|value| !value.is_finite() || *value < 0.0)
                    || !stroke.dash.is_empty() && !stroke.dash.iter().any(|value| *value > 0.0)
                    || !stroke.dash_phase.is_finite()
                    || stroke
                        .color
                        .iter()
                        .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
            })
        {
            return Err(fail("PDF vector path geometry or paint is invalid"));
        }
    }
    for (index, shading) in artwork.axial_shadings.iter().enumerate() {
        let axis_x = shading.coords[2] - shading.coords[0];
        let axis_y = shading.coords[3] - shading.coords[1];
        let axis_length_squared = axis_x * axis_x + axis_y * axis_y;
        let inverse_determinant =
            shading.inverse[0] * shading.inverse[4] - shading.inverse[1] * shading.inverse[3];
        if shading.id != format!("pdf-shading-{index}")
            || !valid_pdf_path_data(&shading.d)
            || shading.coords.iter().any(|value| !value.is_finite())
            || !axis_length_squared.is_finite()
            || axis_length_squared <= 1.0e-20
            || !shading.domain.iter().all(|value| value.is_finite())
            || shading.domain[0] >= shading.domain[1]
            || !shading
                .function_domain
                .iter()
                .all(|value| value.is_finite())
            || shading.function_domain[0] >= shading.function_domain[1]
            || shading.function_domain[0] > shading.domain[0]
            || shading.function_domain[1] < shading.domain[1]
            || !shading
                .c0
                .iter()
                .chain(&shading.c1)
                .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
            || !shading.exponent.is_finite()
            || shading.exponent <= 0.0
            || !shading.inverse.iter().all(|value| value.is_finite())
            || !inverse_determinant.is_finite()
            || inverse_determinant == 0.0
            || !shading.opacity.is_finite()
            || !(0.0..=1.0).contains(&shading.opacity)
            || shading.function_range.is_some_and(|range| {
                !range.iter().all(|value| value.is_finite())
                    || (0..3).any(|channel| range[channel * 2] > range[channel * 2 + 1])
            })
            || shading.bbox.is_some_and(|bbox| {
                !bbox.iter().all(|value| value.is_finite())
                    || bbox[2] <= bbox[0]
                    || bbox[3] <= bbox[1]
            })
            || shading.clips.len() > 64
            || shading.clips.iter().any(|clip| {
                !valid_pdf_path_data(&clip.d)
                    || !matches!(clip.rule.as_str(), "nonzero" | "evenodd")
            })
        {
            return Err(fail("PDF axial shading geometry or function is invalid"));
        }
    }
    let mut decoded_sample_bytes = 0usize;
    for image in &mut artwork.images {
        match (
            image.href.as_deref(),
            image.raw_samples.as_deref(),
            image.sample_width,
            image.sample_height,
        ) {
            (None, Some(encoded_samples), Some(width), Some(height)) => {
                if !matches!(image.pdf_color_space, FlatPdfImageColorSpace::DeviceRGB)
                    || width == 0
                    || height == 0
                    || width > 8192
                    || height > 8192
                {
                    return Err(fail("PDF Flate image sample metadata is unsupported"));
                }
                let expected = usize::try_from(width)
                    .ok()
                    .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
                    .and_then(|pixels| pixels.checked_mul(3))
                    .filter(|bytes| *bytes <= 512 * 1024)
                    .ok_or_else(|| fail("PDF Flate image sample dimensions exceed the limit"))?;
                let samples = decode_pdf_base64(encoded_samples, expected)?;
                if samples.len() != expected {
                    return Err(fail(
                        "PDF Flate image sample length does not match RGB8 dimensions",
                    ));
                }
                decoded_sample_bytes = decoded_sample_bytes
                    .checked_add(samples.len())
                    .filter(|bytes| *bytes <= 512 * 1024)
                    .ok_or_else(|| fail("combined PDF decoded image samples exceed the limit"))?;
                let png_bytes = encode_pdf_rgb8_png(width, height, &samples)?;
                let png_base64 = encode_pdf_base64(&png_bytes);
                if png_base64.len() > 700_000 {
                    return Err(fail("PDF Flate image PNG payload exceeds the result limit"));
                }
                image.href = Some(format!("data:image/png;base64,{png_base64}"));
                image.raw_samples = None;
                image.sample_width = None;
                image.sample_height = None;
            }
            (Some(_), None, Some(width), Some(height))
                if image.raw_pixels.is_some()
                    && image.raw_payload_offset.is_none()
                    && image.raw_payload_length.is_none()
                    && image.raw_row_bytes.is_none()
                    && image.raw_pixel_format.is_none() =>
            {
                if width == 0 || height == 0 || width > 8192 || height > 8192 {
                    return Err(fail("PDF JPEG image dimensions are unsupported"));
                }
                image.sample_width = None;
                image.sample_height = None;
            }
            (Some(_), None, None, None) => {}
            _ => {
                return Err(fail(
                    "PDF image must provide either an encoded image or raw samples",
                ));
            }
        }
    }
    Ok(artwork)
}

pub(crate) fn decode_pdf_base64(encoded: &str, decoded_limit: usize) -> Result<Vec<u8>> {
    if encoded.is_empty() || encoded.len() > 700_000 || !encoded.len().is_multiple_of(4) {
        return Err(fail("PDF image base64 sample payload is invalid"));
    }
    let decoded_len = encoded
        .len()
        .checked_div(4)
        .and_then(|groups| groups.checked_mul(3))
        .and_then(|length| {
            let padding = encoded
                .as_bytes()
                .iter()
                .rev()
                .take_while(|byte| **byte == b'=')
                .count();
            length.checked_sub(padding)
        })
        .ok_or_else(|| fail("PDF image base64 sample length overflowed"))?;
    if decoded_len > decoded_limit {
        return Err(fail(
            "PDF image base64 sample payload exceeds its decoded limit",
        ));
    }
    let value = |byte: u8| -> Option<u8> {
        Some(match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    };
    let mut decoded = Vec::with_capacity(decoded_len);
    for (group_index, group) in encoded.as_bytes().chunks_exact(4).enumerate() {
        let final_group = group_index + 1 == encoded.len() / 4;
        let a = value(group[0]).ok_or_else(|| fail("PDF image base64 alphabet is invalid"))?;
        let b = value(group[1]).ok_or_else(|| fail("PDF image base64 alphabet is invalid"))?;
        let c = if group[2] == b'=' {
            if !final_group || group[3] != b'=' || b & 0x0f != 0 {
                return Err(fail("PDF image base64 padding is invalid"));
            }
            None
        } else {
            Some(value(group[2]).ok_or_else(|| fail("PDF image base64 alphabet is invalid"))?)
        };
        let d = if group[3] == b'=' {
            if !final_group || c.is_some_and(|value| value & 0x03 != 0) {
                return Err(fail("PDF image base64 padding is invalid"));
            }
            None
        } else {
            Some(value(group[3]).ok_or_else(|| fail("PDF image base64 alphabet is invalid"))?)
        };
        let c_value = c.unwrap_or(0);
        let d_value = d.unwrap_or(0);
        decoded.push((a << 2) | (b >> 4));
        if c.is_some() {
            decoded.push((b << 4) | (c_value >> 2));
        }
        if d.is_some() {
            decoded.push((c_value << 6) | d_value);
        }
    }
    if decoded.len() != decoded_len {
        return Err(fail("PDF image base64 sample length is inconsistent"));
    }
    Ok(decoded)
}

fn encode_pdf_rgb8_png(width: u32, height: u32, samples: &[u8]) -> Result<Vec<u8>> {
    let expected = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .and_then(|pixels| pixels.checked_mul(3))
        .filter(|bytes| *bytes <= 512 * 1024)
        .ok_or_else(|| fail("PDF Flate image sample dimensions exceed the limit"))?;
    if width == 0 || height == 0 || samples.len() != expected {
        return Err(fail("PDF Flate image RGB8 sample layout is invalid"));
    }
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(fail)?;
        writer.write_image_data(samples).map_err(fail)?;
    }
    Ok(png_bytes)
}

pub(crate) fn encode_pdf_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        encoded.push(TABLE[(a >> 2) as usize] as char);
        encoded.push(TABLE[(((a & 0x03) << 4) | (b >> 4)) as usize] as char);
        encoded.push(if chunk.len() > 1 {
            TABLE[(((b & 0x0f) << 2) | (c >> 6)) as usize] as char
        } else {
            '='
        });
        encoded.push(if chunk.len() > 2 {
            TABLE[(c & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    encoded
}

fn flat_pdf_raster_dimensions(width: u32, height: u32) -> (u32, u32, f64) {
    let scale = (1920.0 / f64::from(width))
        .min(1080.0 / f64::from(height))
        .min(1.0);
    (
        (f64::from(width) * scale).ceil().max(1.0) as u32,
        (f64::from(height) * scale).ceil().max(1.0) as u32,
        scale,
    )
}

#[cfg(test)]
fn flat_pdf_vector_svg(artwork: FlatPdfArtwork) -> Result<Vec<u8>> {
    flat_pdf_vector_svg_with_paints(artwork).map(|(svg, _)| svg)
}

#[cfg(test)]
fn flat_pdf_vector_svg_with_paints(
    artwork: FlatPdfArtwork,
) -> Result<(Vec<u8>, crate::gpu_svg::PdfPaintSidecar)> {
    flat_pdf_vector_svg_with_paints_profile(artwork, false)
}

fn flat_pdf_vector_svg_for_gpu(
    artwork: FlatPdfArtwork,
) -> Result<(Vec<u8>, crate::gpu_svg::PdfPaintSidecar)> {
    flat_pdf_vector_svg_with_paints_profile(artwork, true)
}

fn flat_pdf_axial_shading_inputs(
    shadings: &[FlatPdfAxialShading],
) -> Result<Vec<crate::gpu_svg::PdfAxialShadingInput>> {
    let to_f32 = |value: f64| {
        let value = value as f32;
        value
            .is_finite()
            .then_some(value)
            .ok_or_else(|| fail("PDF axial shading value exceeds GPU scalar range"))
    };
    shadings
        .iter()
        .map(|shading| {
            Ok(crate::gpu_svg::PdfAxialShadingInput {
                id: shading.id.clone(),
                kind: crate::gpu_svg::PdfPaintKind::Fill,
                p0: [to_f32(shading.coords[0])?, to_f32(shading.coords[1])?],
                p1: [to_f32(shading.coords[2])?, to_f32(shading.coords[3])?],
                domain: [to_f32(shading.domain[0])?, to_f32(shading.domain[1])?],
                function_domain: [
                    to_f32(shading.function_domain[0])?,
                    to_f32(shading.function_domain[1])?,
                ],
                c0: [
                    to_f32(shading.c0[0])?,
                    to_f32(shading.c0[1])?,
                    to_f32(shading.c0[2])?,
                ],
                c1: [
                    to_f32(shading.c1[0])?,
                    to_f32(shading.c1[1])?,
                    to_f32(shading.c1[2])?,
                ],
                exponent: to_f32(shading.exponent)?,
                extend: shading.extend,
                inverse: [
                    to_f32(shading.inverse[0])?,
                    to_f32(shading.inverse[1])?,
                    to_f32(shading.inverse[2])?,
                    to_f32(shading.inverse[3])?,
                    to_f32(shading.inverse[4])?,
                    to_f32(shading.inverse[5])?,
                ],
                opacity: to_f32(shading.opacity)?,
                function_range: match shading.function_range {
                    Some(range) => Some([
                        to_f32(range[0])?,
                        to_f32(range[1])?,
                        to_f32(range[2])?,
                        to_f32(range[3])?,
                        to_f32(range[4])?,
                        to_f32(range[5])?,
                    ]),
                    None => None,
                },
            })
        })
        .collect()
}

fn flat_pdf_vector_svg_with_paints_profile(
    artwork: FlatPdfArtwork,
    image_opacity_in_sidecar: bool,
) -> Result<(Vec<u8>, crate::gpu_svg::PdfPaintSidecar)> {
    let FlatPdfArtwork {
        width,
        height,
        paths,
        images,
        axial_shadings,
        paint_order,
        image_payload_version: _,
        image_payload_bytes: _,
        image_payload_data: _,
    } = artwork;
    let (raster_width, raster_height, raster_scale) = flat_pdf_raster_dimensions(width, height);
    let mut svg = String::new();
    let path_count = paths.len();
    let image_count = images.len();
    let mut pdf_paints = crate::gpu_svg::PdfPaintSidecar {
        paints: Vec::new(),
        images: Vec::new(),
        axial_shadings: Vec::new(),
    };
    let shading_count = axial_shadings.len();
    let mut elements = Vec::with_capacity(
        path_count
            .saturating_add(image_count)
            .saturating_add(shading_count),
    );
    pdf_paints.axial_shadings = flat_pdf_axial_shading_inputs(&axial_shadings)?;
    use std::fmt::Write as FmtWrite;
    write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{raster_width}\" height=\"{raster_height}\" viewBox=\"0 0 {width} {height}\">"
    )
    .map_err(fail)?;
    for (path_index, path) in paths.into_iter().enumerate() {
        let mut element = String::new();
        if !valid_pdf_path_data(&path.d)
            || path.fill_color.is_none() && path.stroke.is_none()
            || !matches!(path.fill_rule.as_str(), "nonzero" | "evenodd")
            || path.clips.len() > 64
        {
            return Err(fail("PDF vector path geometry or paint is invalid"));
        }
        for (clip_index, clip) in path.clips.iter().enumerate() {
            if !valid_pdf_path_data(&clip.d) || !matches!(clip.rule.as_str(), "nonzero" | "evenodd")
            {
                return Err(fail("PDF vector clip geometry is invalid"));
            }
            write!(
                element,
                "<defs><clipPath id=\"pdf-clip-{path_index}-{clip_index}\" clipPathUnits=\"userSpaceOnUse\"><path d=\"{}\" clip-rule=\"{}\" fill-rule=\"{}\"/></clipPath></defs><g clip-path=\"url(#pdf-clip-{path_index}-{clip_index})\">",
                clip.d, clip.rule, clip.rule
            )
            .map_err(fail)?;
        }
        if let Some(color) = path.fill_color {
            let id = format!("pdf-path-{path_index}-fill");
            write!(
                element,
                "<path id=\"{id}\" d=\"{}\" fill=\"rgb({:.12}%,{:.12}%,{:.12}%)\" fill-opacity=\"{:.17}\" fill-rule=\"{}\" stroke=\"none\"/> ",
                path.d,
                color[0] * 100.0,
                color[1] * 100.0,
                color[2] * 100.0,
                color[3],
                path.fill_rule
            )
            .map_err(fail)?;
            if color[3] > 0.0 {
                pdf_paints.paints.push(crate::gpu_svg::PdfPaintInput {
                    id,
                    kind: crate::gpu_svg::PdfPaintKind::Fill,
                    rgba: color.map(|component| component as f32),
                });
            }
        }
        if let Some(stroke) = path.stroke {
            let stroke_d = path.stroke_d.as_deref().unwrap_or(&path.d);
            if !valid_pdf_path_data(stroke_d)
                || path
                    .stroke_transform
                    .is_some_and(|transform| transform.iter().any(|value| !value.is_finite()))
            {
                return Err(fail("PDF vector stroke transform or geometry is invalid"));
            }
            if stroke.width < 0.0
                || stroke.hairline != (stroke.width == 0.0)
                || !stroke.width.is_finite()
                || !stroke.miter_limit.is_finite()
                || stroke.miter_limit < 1.0
                || stroke
                    .color
                    .iter()
                    .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
                || !matches!(stroke.cap.as_str(), "butt" | "round" | "square")
                || !matches!(stroke.join.as_str(), "miter" | "round" | "bevel")
                || stroke.dash.len() > 32
                || stroke
                    .dash
                    .iter()
                    .any(|value| !value.is_finite() || *value < 0.0)
                || !stroke.dash.is_empty() && !stroke.dash.iter().any(|value| *value > 0.0)
                || !stroke.dash_phase.is_finite()
            {
                return Err(fail("PDF vector stroke is invalid"));
            }
            if let Some([a, b, c, d, e, f]) = path.stroke_transform {
                write!(
                    element,
                    "<g transform=\"matrix({a:.17} {b:.17} {c:.17} {d:.17} {e:.17} {f:.17})\">"
                )
                .map_err(fail)?;
            }
            let id = format!("pdf-path-{path_index}-stroke");
            write!(
                element,
                "<path id=\"{id}\" d=\"{}\" fill=\"none\" stroke=\"rgb({:.12}%,{:.12}%,{:.12}%)\" stroke-opacity=\"{:.17}\" stroke-width=\"{:.17}\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\" stroke-miterlimit=\"{:.17}\"",
                stroke_d,
                stroke.color[0] * 100.0,
                stroke.color[1] * 100.0,
                stroke.color[2] * 100.0,
                stroke.color[3],
                if stroke.hairline {
                    1.0 / raster_scale
                } else {
                    stroke.width
                },
                stroke.cap,
                stroke.join,
                stroke.miter_limit
            )
            .map_err(fail)?;
            if !stroke.dash.is_empty() {
                write!(
                    element,
                    " stroke-dasharray=\"{}\" stroke-dashoffset=\"{:.17}\"",
                    stroke
                        .dash
                        .iter()
                        .map(|value| format!("{value:.17}"))
                        .collect::<Vec<_>>()
                        .join(" "),
                    stroke.dash_phase
                )
                .map_err(fail)?;
            }
            element.push_str("/> ");
            if stroke.color[3] > 0.0 {
                pdf_paints.paints.push(crate::gpu_svg::PdfPaintInput {
                    id,
                    kind: crate::gpu_svg::PdfPaintKind::Stroke,
                    rgba: stroke.color.map(|component| component as f32),
                });
            }
            if path.stroke_transform.is_some() {
                element.push_str("</g>");
            }
        }
        for _ in 0..path.clips.len() {
            element.push_str("</g>");
        }
        elements.push(element);
    }
    if images.len() > 32 {
        return Err(fail("PDF image XObject count exceeds the limit"));
    }
    let mut embedded_bytes = 0usize;
    for (image_index, image) in images.into_iter().enumerate() {
        let mut element = String::new();
        const JPEG_PREFIX: &str = "data:image/jpeg;base64,";
        const PNG_PREFIX: &str = "data:image/png;base64,";
        if image.raw_samples.is_some()
            || image.sample_width.is_some()
            || image.sample_height.is_some()
            || image.raw_payload_offset.is_some()
            || image.raw_payload_length.is_some()
            || image.raw_row_bytes.is_some()
            || image.raw_pixel_format.is_some()
        {
            return Err(fail(
                "PDF raw image samples were not normalized by the codec boundary",
            ));
        }
        let href = image
            .href
            .as_deref()
            .ok_or_else(|| fail("PDF image XObject has no normalized image payload"))?;
        let (mime_type, encoded) = href
            .strip_prefix(JPEG_PREFIX)
            .map(|encoded| ("jpeg", encoded))
            .or_else(|| {
                href.strip_prefix(PNG_PREFIX)
                    .map(|encoded| ("png", encoded))
            })
            .ok_or_else(|| fail("PDF image XObject is not a supported embedded JPEG/PNG"))?;
        if encoded.is_empty()
            || encoded.len() > 700_000
            || !encoded
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
            || image.transform.iter().any(|value| !value.is_finite())
            || !image.opacity.is_finite()
            || !(0.0..=1.0).contains(&image.opacity)
            || image.clips.len() > 64
        {
            return Err(fail(
                "PDF image XObject payload, transform, or clips are invalid",
            ));
        }
        let pdf_color_space = image.pdf_color_space.as_pdf_name();
        if image.opacity > 0.0 {
            pdf_paints.images.push(crate::gpu_svg::PdfImageInput {
                id: format!("pdf-image-{image_index}"),
                color_space: match image.pdf_color_space {
                    FlatPdfImageColorSpace::DeviceRGB => {
                        crate::gpu_svg::PdfImageColorSpace::DeviceRgb
                    }
                    FlatPdfImageColorSpace::DeviceGray => {
                        crate::gpu_svg::PdfImageColorSpace::DeviceGray
                    }
                },
                opacity: image.opacity as f32,
                raw_pixels: image.raw_pixels.as_ref().map(|raw| {
                    crate::gpu_svg::PdfImageRawPixels {
                        width: raw.width,
                        height: raw.height,
                        row_bytes: raw.row_bytes,
                        format: match raw.format.as_str() {
                            "Rgbx8" => crate::gpu_svg::PdfImagePixelFormat::Rgbx8,
                            "Gray8" => crate::gpu_svg::PdfImagePixelFormat::Gray8,
                            _ => unreachable!("validated PDF raw image format"),
                        },
                        alpha_mode: crate::gpu_svg::PdfImageAlphaMode::Opaque,
                        bytes: Arc::clone(&raw.bytes),
                    }
                }),
            });
        }
        embedded_bytes = embedded_bytes
            .checked_add(encoded.len())
            .filter(|bytes| *bytes <= 700_000)
            .ok_or_else(|| fail("combined PDF image payload exceeds the limit"))?;
        for (clip_index, clip) in image.clips.iter().enumerate() {
            if !valid_pdf_path_data(&clip.d) || !matches!(clip.rule.as_str(), "nonzero" | "evenodd")
            {
                return Err(fail("PDF image clip geometry is invalid"));
            }
            write!(
                element,
                "<defs><clipPath id=\"pdf-image-clip-{image_index}-{clip_index}\" clipPathUnits=\"userSpaceOnUse\"><path d=\"{}\" clip-rule=\"{}\" fill-rule=\"{}\"/></clipPath></defs><g clip-path=\"url(#pdf-image-clip-{image_index}-{clip_index})\">",
                clip.d, clip.rule, clip.rule
            )
            .map_err(fail)?;
        }
        let [a, b, c, d, e, f] = image.transform;
        let svg_opacity = if image_opacity_in_sidecar && image.opacity > 0.0 {
            1.0
        } else {
            image.opacity
        };
        write!(
            element,
            "<image id=\"pdf-image-{image_index}\" data-pdf-color-space=\"{pdf_color_space}\" opacity=\"{:.17}\" x=\"0\" y=\"0\" width=\"1\" height=\"1\" preserveAspectRatio=\"none\" style=\"image-rendering:high-quality\" href=\"data:image/{mime_type};base64,{encoded}\" transform=\"matrix({a:.17} {b:.17} {c:.17} {d:.17} {e:.17} {f:.17}) translate(0 1) scale(1 -1)\"/> ",
            svg_opacity,
        )
        .map_err(fail)?;
        for _ in 0..image.clips.len() {
            element.push_str("</g>");
        }
        elements.push(element);
    }
    for shading in axial_shadings {
        if !valid_pdf_path_data(&shading.d) || shading.clips.len() > 64 {
            return Err(fail("PDF axial shading geometry or clips are invalid"));
        }
        let mut element = String::new();
        for (clip_index, clip) in shading.clips.iter().enumerate() {
            if !valid_pdf_path_data(&clip.d) || !matches!(clip.rule.as_str(), "nonzero" | "evenodd")
            {
                return Err(fail("PDF axial shading clip geometry is invalid"));
            }
            write!(
                element,
                "<defs><clipPath id=\"pdf-shading-clip-{}-{clip_index}\" clipPathUnits=\"userSpaceOnUse\"><path d=\"{}\" clip-rule=\"{}\" fill-rule=\"{}\"/></clipPath></defs><g clip-path=\"url(#pdf-shading-clip-{}-{clip_index})\">",
                shading.id,
                clip.d,
                clip.rule,
                clip.rule,
                shading.id,
            )
            .map_err(fail)?;
        }
        write!(
            element,
            "<path id=\"{}\" d=\"{}\" fill=\"black\" stroke=\"none\"/> ",
            shading.id, shading.d
        )
        .map_err(fail)?;
        for _ in 0..shading.clips.len() {
            element.push_str("</g>");
        }
        elements.push(element);
    }
    if !paint_order.is_empty() {
        if paint_order.len() != path_count + image_count + shading_count {
            return Err(fail(
                "PDF paint-order list does not cover every paint operation",
            ));
        }
        let mut emitted = vec![false; elements.len()];
        for item in paint_order {
            let Some((kind, index)) = item.split_once(':') else {
                return Err(fail("PDF paint-order entry is malformed"));
            };
            let index = index
                .parse::<usize>()
                .map_err(|_| fail("PDF paint-order index is invalid"))?;
            let operation_index = match kind {
                "path" if index < path_count => index,
                "image" if index < image_count => path_count + index,
                "shading" if index < shading_count => path_count + image_count + index,
                _ => return Err(fail("PDF paint-order entry is unsupported")),
            };
            if emitted[operation_index] {
                return Err(fail("PDF paint-order entry is duplicated"));
            }
            emitted[operation_index] = true;
            svg.push_str(&elements[operation_index]);
        }
        if emitted.iter().any(|was_emitted| !was_emitted) {
            return Err(fail("PDF paint-order list omits a paint operation"));
        }
    } else {
        for element in elements {
            svg.push_str(&element);
        }
    }
    svg.push_str("</svg>");
    if svg.len() > 16 * 1024 * 1024 {
        return Err(fail(
            "PDF SVG image and geometry payload exceeds the import limit",
        ));
    }
    Ok((svg.into_bytes(), pdf_paints))
}

/// Render the bounded PDF/AI vector subset directly into a resident frame.
/// The parsed geometry crosses the helper boundary as bounded JSON; pixels
/// remain on the GPU unless an explicit downstream readback is requested.
pub fn render_gpu_native_artwork(
    path: &Path,
    time: Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    render_gpu_native_artwork_with_key(path, time, depth, hdr, cancelled).map(|(frame, _)| frame)
}

pub fn render_gpu_native_artwork_with_key(
    path: &Path,
    time: Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<(crate::gpu_frame::GpuFrame, String)> {
    if gpu_native_artwork_kind(path) != Some(GpuNativeArtworkKind::Vector) {
        return Err(error(
            "GPU_UNSUPPORTED",
            "media.native-artwork",
            "resident vector rendering supports PDF and AI paths only",
        ));
    }
    if cancelled() {
        return Err(error("CANCELLED", "media.native-artwork", "cancelled"));
    }
    let key = gpu_source_cache_key(path)?;
    let (frame, _) = with_source_identity(path, &key, || {
        let artwork = flat_pdf_vector_artwork_cancelable(path, cancelled)?;
        let (bytes, pdf_paints) = flat_pdf_vector_svg_for_gpu(artwork)?;
        if cancelled() {
            return Err(error("CANCELLED", "media.native-artwork", "cancelled"));
        }
        crate::gpu_svg::render_vector_svg_with_pdf_paints(
            &bytes,
            &pdf_paints,
            time,
            depth,
            hdr,
            cancelled,
        )
    })?;
    update_gpu_media_source_counters(|counters| {
        counters.native_artwork_renders = counters.native_artwork_renders.saturating_add(1);
    });
    Ok((frame, key))
}

fn flat_pdf_vector_raster(path: &Path) -> Result<Raster> {
    let frame = render_gpu_native_artwork(path, Time::new(0, 1)?, 8, false, &|| false)?;
    let width = frame.width();
    let height = frame.height();
    let packed = crate::gpu_output::pack_rgba(
        &frame,
        crate::gpu_output::OutputOptions {
            format: crate::gpu_output::OutputFormat::Rgba8,
            byte_order: crate::gpu_output::ByteOrder::LittleEndian,
            transfer: crate::gpu_output::TransferEncoding::Srgb,
            alpha: crate::gpu_output::AlphaMode::Straight,
            alpha_zero_rgb: crate::gpu_output::AlphaZeroRgb::Zero,
        },
        &std::sync::atomic::AtomicBool::new(false),
    )?;
    if packed.width != width
        || packed.height != height
        || packed.bytes.len() != width as usize * height as usize * 4
    {
        return Err(fail(
            "GPU PDF raster returned inconsistent output dimensions",
        ));
    }
    Ok(Raster {
        width,
        height,
        rgba: packed.bytes,
        linear: None,
    })
}

fn decoded_psd_gpu_payload(
    width: u32,
    height: u32,
    status_bytes: &[u8],
    raw: &[u8],
) -> Result<Arc<crate::gpu_media::DecodedRaster>> {
    if status_bytes.len() > 16 * 1024 {
        return Err(fail("PSD decoder returned oversized status data"));
    }
    let status: serde_json::Value = serde_json::from_slice(status_bytes).map_err(fail)?;
    if status.get("status").and_then(serde_json::Value::as_str) != Some("complete")
        || status.get("mode").and_then(serde_json::Value::as_str) != Some("gpu-psd-decode")
        || status.get("width").and_then(serde_json::Value::as_u64) != Some(u64::from(width))
        || status.get("height").and_then(serde_json::Value::as_u64) != Some(u64::from(height))
    {
        return Err(fail(
            "PSD decoder returned inconsistent dimensions or status",
        ));
    }
    let expected = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(4))
        .filter(|bytes| *bytes <= 64 * 1024 * 1024)
        .and_then(|bytes| usize::try_from(bytes).ok())
        .ok_or_else(|| fail("PSD decoded byte count exceeds the bounded output limit"))?;
    if raw.len() != 14 + expected {
        return Err(fail("PSD GPU decoder output size is invalid"));
    }
    let expected_width = width.to_be_bytes();
    let expected_height = height.to_be_bytes();
    if raw.get(..6) != Some(&b"AFPSD1"[..])
        || raw.get(6..10) != Some(&expected_width[..])
        || raw.get(10..14) != Some(&expected_height[..])
    {
        return Err(fail("PSD GPU decoder output header is invalid"));
    }
    crate::gpu_media::DecodedRaster::from_packed(
        width,
        height,
        4,
        8,
        true,
        crate::gpu_media::ChannelOrder::Native,
        crate::gpu_media::AlphaMode::Straight,
        raw[14..].to_vec(),
    )
    .map(Arc::new)
}

fn decode_gpu_psd_source(
    path: &Path,
    key: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<Arc<crate::gpu_media::DecodedRaster>> {
    with_source_identity(path, key, || {
        if cancelled() {
            return Err(error("CANCELLED", "media.psd", "cancelled"));
        }
        let metadata = std::fs::metadata(path).map_err(fail)?;
        if metadata.len() > 512 * 1024 * 1024 {
            return Err(fail("PSD exceeds the flattened decode budget"));
        }
        let (width, height) = flat_psd_header_dimensions(path)?;
        let pixel_count = u64::from(width)
            .checked_mul(u64::from(height))
            .filter(|count| *count > 0 && *count <= 16_777_216)
            .ok_or_else(|| fail("PSD merged composite exceeds the pixel limit"))?;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(fail)?
            .as_nanos();
        let output = std::env::temp_dir().join(format!(
            "afs-psd-gpu-{}-{}-{nonce}.raw",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ));
        let result = (|| {
            if cancelled() {
                return Err(error("CANCELLED", "media.psd", "cancelled"));
            }
            let status = run_native_helper_cancelable(
                &[
                    "psd-gpu-decode".into(),
                    path.display().to_string(),
                    output.display().to_string(),
                ],
                cancelled,
            )?;
            let raw_metadata = std::fs::metadata(&output).map_err(fail)?;
            if raw_metadata.len() > 64 * 1024 * 1024 + 14 {
                return Err(fail("PSD GPU decoder output size is invalid"));
            }
            let raw = std::fs::read(&output).map_err(fail)?;
            if cancelled() {
                return Err(error("CANCELLED", "media.psd", "cancelled"));
            }
            update_gpu_media_source_counters(|counters| {
                counters.helper_transfer_bytes = counters
                    .helper_transfer_bytes
                    .saturating_add(status.len() as u64)
                    .saturating_add(raw.len() as u64);
            });
            let decoded = decoded_psd_gpu_payload(width, height, &status, &raw)?;
            #[cfg(test)]
            record_image_raster_pixels(|pixels| {
                pixels.codec_decode_pixels = pixels.codec_decode_pixels.saturating_add(pixel_count);
            });
            Ok(decoded)
        })();
        let _ = std::fs::remove_file(output);
        let _ = pixel_count;
        result
    })
    .map(|(decoded, _)| decoded)
}

/// Decode ImageIO's PSD merged composite, then do profile conversion,
/// thumbnail filtering, transfer, alpha handling, and final RGBA packing on
/// the device-bound Metal path. The output retains the legacy preview sizing.
fn flat_psd_gpu_raster(path: &Path) -> Result<Raster> {
    let (decoded, exact_key) = decode_gpu_source_with_key(path)?;
    let (width, height) = thumbnail_dimensions(decoded.width, decoded.height);
    let frame = crate::gpu_media::upload_static_decoded_cached(
        &exact_key,
        &decoded,
        width,
        height,
        Time::new(0, 1)?,
        8,
        false,
    )?;
    let packed = crate::gpu_output::pack_rgba(
        &frame,
        crate::gpu_output::OutputOptions {
            format: crate::gpu_output::OutputFormat::Rgba8,
            byte_order: crate::gpu_output::ByteOrder::LittleEndian,
            transfer: crate::gpu_output::TransferEncoding::Srgb,
            alpha: crate::gpu_output::AlphaMode::Straight,
            alpha_zero_rgb: crate::gpu_output::AlphaZeroRgb::Zero,
        },
        &std::sync::atomic::AtomicBool::new(false),
    )?;
    if packed.width != width
        || packed.height != height
        || packed.bytes.len() != width as usize * height as usize * 4
    {
        return Err(fail(
            "GPU PSD raster returned inconsistent output dimensions",
        ));
    }
    Ok(Raster {
        width,
        height,
        rgba: packed.bytes,
        linear: None,
    })
}

fn image_raster(path: &Path) -> Result<Raster> {
    if native_artwork(path) {
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if extension.eq_ignore_ascii_case("pdf") || extension.eq_ignore_ascii_case("ai") {
            return flat_pdf_vector_raster(path);
        }
        if extension.eq_ignore_ascii_case("psd") {
            return flat_psd_gpu_raster(path);
        }
        let out = std::env::temp_dir().join(format!(
            "afs-artwork-{}-{}-{}.png",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let result = run_helper(&[
            "artwork".into(),
            path.display().to_string(),
            out.display().to_string(),
        ])
        .and_then(|_| image_raster(&out));
        let _ = std::fs::remove_file(out);
        return result;
    }
    let mut reader = image::ImageReader::open(path)
        .map_err(fail)?
        .with_guessed_format()
        .map_err(fail)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().map_err(fail)?;
    let high_depth = decoded.color().bits_per_pixel() / decoded.color().channel_count() as u16 > 8;
    let is_exr = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exr"));
    let image = if decoded.width() > 1920 || decoded.height() > 1080 {
        let thumbnail = decoded.thumbnail(1920, 1080);
        #[cfg(test)]
        record_image_raster_pixels(|pixels| {
            pixels.thumbnail_pixels = pixels
                .thumbnail_pixels
                .saturating_add(u64::from(thumbnail.width()) * u64::from(thumbnail.height()));
        });
        thumbnail
    } else {
        decoded
    };
    let width = image.width();
    let height = image.height();
    #[cfg(test)]
    record_image_raster_pixels(|pixels| {
        pixels.channel_conversion_pixels = pixels
            .channel_conversion_pixels
            .saturating_add(u64::from(width) * u64::from(height));
    });
    if high_depth {
        let floats = image.to_rgba32f();
        let mut linear = Vec::with_capacity((width * height) as usize);
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        #[cfg(test)]
        record_image_raster_pixels(|pixels| {
            pixels.high_depth_transfer_pixels = pixels
                .high_depth_transfer_pixels
                .saturating_add(u64::from(width) * u64::from(height));
        });
        for px in floats.pixels() {
            if px.0.iter().any(|v| !v.is_finite()) {
                return Err(fail("Image contains non-finite samples"));
            }
            let mut value = px.0;
            value[3] = value[3].clamp(0., 1.);
            if !is_exr {
                for v in &mut value[..3] {
                    *v = if *v <= 0.04045 {
                        *v / 12.92
                    } else {
                        ((*v + 0.055) / 1.055).powf(2.4)
                    };
                }
            }
            linear.push(value);
            for v in &value[..3] {
                let display = if *v <= 0.0031308 {
                    *v * 12.92
                } else {
                    1.055 * v.powf(1. / 2.4) - 0.055
                };
                rgba.push((display.clamp(0., 1.) * 255.).round() as u8);
            }
            rgba.push((value[3] * 255.).round() as u8);
        }
        Ok(Raster {
            width,
            height,
            rgba,
            linear: Some(linear),
        })
    } else {
        Ok(Raster {
            width,
            height,
            rgba: image.to_rgba8().into_raw(),
            linear: None,
        })
    }
}
fn vector_raster(path: &Path) -> Result<Raster> {
    if std::fs::metadata(path).map_err(fail)?.len() > 16 * 1024 * 1024 {
        return Err(fail("SVG exceeds 16 MiB"));
    }
    let bytes = std::fs::read(path).map_err(fail)?;
    let options = resvg::usvg::Options::default();
    // Nested loading explicitly excludes external file references in SVG.
    let tree = resvg::usvg::Tree::from_data_nested(&bytes, &options).map_err(fail)?;
    let size = tree.size();
    let scale = (1920. / size.width()).min(1080. / size.height()).min(1.);
    let w = (size.width() * scale).ceil().max(1.) as u32;
    let h = (size.height() * scale).ceil().max(1.) as u32;
    #[cfg(test)]
    record_image_raster_pixels(|pixels| {
        pixels.vector_raster_pixels = pixels
            .vector_raster_pixels
            .saturating_add(u64::from(w) * u64::from(h));
    });
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).ok_or_else(|| fail("invalid SVG size"))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let mut rgba = pixmap.data().to_vec();
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a > 0 {
            for v in &mut p[..3] {
                *v = (*v as u32 * 255 + a / 2)
                    .checked_div(a)
                    .unwrap_or(0)
                    .min(255) as u8;
            }
        }
    }
    Ok(Raster {
        linear: None,
        width: w,
        height: h,
        rgba,
    })
}
pub type MeshGeometry = (Vec<[f32; 3]>, Vec<[usize; 3]>);
pub type CornerUvs = Vec<Option<[[f64; 2]; 3]>>;
pub type CornerNormals = Vec<Option<[[f64; 3]; 3]>>;
struct ParsedMesh {
    geometry: Arc<MeshGeometry>,
    normals: Arc<CornerNormals>,
    uvs: Arc<CornerUvs>,
}
fn read_mesh_geometry(path: &Path) -> Result<ParsedMesh> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(fail)?
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err(fail("OBJ exceeds 16 MiB"));
    }
    let text = std::str::from_utf8(&bytes).map_err(fail)?;
    let mut vertices = vec![];
    let mut faces = vec![];
    let mut normals = vec![];
    let mut corners = vec![];
    let mut uv_values = vec![];
    let mut uv_corners = vec![];
    fn index(value: &str, len: usize) -> Result<usize> {
        let n: i64 = value.parse().map_err(fail)?;
        let i = if n > 0 { n - 1 } else { len as i64 + n };
        if n == 0 || i < 0 || i >= len as i64 {
            return Err(fail("invalid OBJ face/normal reference"));
        }
        Ok(i as usize)
    }
    for line in text.lines() {
        let fields: Vec<_> = line
            .split('#')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        if fields.is_empty() {
            continue;
        }
        if ["v", "vn"].contains(&fields[0]) {
            if fields.len() < 4 {
                return Err(fail("OBJ vertex/normal needs three coordinates"));
            }
            let mut v = [0f32; 3];
            for j in 0..3 {
                v[j] = fields[j + 1].parse().map_err(fail)?;
            }
            if v.iter().any(|x| !x.is_finite() || x.abs() > 1e9) {
                return Err(fail("invalid OBJ vertex/normal"));
            }
            if fields[0] == "v" {
                vertices.push(v);
            } else {
                let n = v.map(f64::from);
                let length = n.iter().map(|x| x * x).sum::<f64>().sqrt();
                if length < 1e-12 {
                    return Err(fail("zero OBJ normal"));
                }
                normals.push(n.map(|x| x / length));
            }
        }
        if fields[0] == "vt" {
            if fields.len() < 3 {
                return Err(fail("OBJ UV needs two coordinates"));
            }
            let uv = [
                fields[1].parse::<f64>().map_err(fail)?,
                fields[2].parse::<f64>().map_err(fail)?,
            ];
            if uv.iter().any(|v| !v.is_finite() || v.abs() > 1e6) {
                return Err(fail("Invalid OBJ UV"));
            }
            uv_values.push(uv);
        }
        if fields[0] == "f" {
            if fields.len() > 100_001 {
                return Err(fail("OBJ face corner limit exceeded"));
            }
            if fields.len() < 4 {
                return Err(fail("OBJ face needs three corners"));
            }
            let mut face = vec![];
            let mut ni = vec![];
            let mut ti = vec![];
            for field in &fields[1..] {
                let parts: Vec<_> = field.split('/').collect();
                if parts.len() > 3 {
                    return Err(fail("invalid OBJ corner"));
                }
                face.push(index(parts[0], vertices.len())?);
                ti.push(match parts.get(1).filter(|s| !s.is_empty()) {
                    Some(t) => Some(index(t, uv_values.len())?),
                    None => None,
                });
                ni.push(match parts.get(2).filter(|s| !s.is_empty()) {
                    Some(n) => Some(index(n, normals.len())?),
                    None => None,
                });
            }
            for i in 1..face.len() - 1 {
                if faces.len() >= 200_000 {
                    return Err(fail("OBJ triangle limit exceeded"));
                }
                faces.push([face[0], face[i], face[i + 1]]);
                uv_corners.push(match [ti[0], ti[i], ti[i + 1]] {
                    [Some(a), Some(b), Some(c)] => Some([uv_values[a], uv_values[b], uv_values[c]]),
                    _ => None,
                });
                corners.push(match [ni[0], ni[i], ni[i + 1]] {
                    [Some(a), Some(b), Some(c)] => Some([normals[a], normals[b], normals[c]]),
                    _ => None,
                });
            }
        }
        if vertices.len() > 100_000
            || normals.len() > 100_000
            || uv_values.len() > 100_000
            || faces.len() > 200_000
        {
            return Err(fail("OBJ geometry limit exceeded"));
        }
    }
    if vertices.is_empty() || faces.is_empty() {
        return Err(fail("OBJ needs vertices and polygon faces"));
    }
    Ok(ParsedMesh {
        geometry: Arc::new((vertices, faces)),
        normals: Arc::new(corners),
        uvs: Arc::new(uv_corners),
    })
}
pub fn mesh_geometry(path: &Path) -> Result<Arc<MeshGeometry>> {
    Ok(cached_mesh(path)?.geometry.clone())
}
pub fn mesh_normals(path: &Path) -> Result<Arc<CornerNormals>> {
    Ok(cached_mesh(path)?.normals.clone())
}
pub fn mesh_uvs(path: &Path) -> Result<Arc<CornerUvs>> {
    Ok(cached_mesh(path)?.uvs.clone())
}
pub(crate) fn mesh_lod_inputs(path:&Path)->Result<(Arc<MeshGeometry>,Arc<CornerNormals>,Arc<CornerUvs>)>{
    let m=cached_mesh(path)?;
    Ok((m.geometry.clone(),m.normals.clone(),m.uvs.clone()))
}
fn cached_mesh(path: &Path) -> Result<Arc<ParsedMesh>> {
    let generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let metadata = std::fs::metadata(path).map_err(fail)?;
    let key = format!(
        "{}:{}:{:?}",
        path.display(),
        metadata.len(),
        metadata.modified().ok()
    );
    let cache = GEOMETRY.get_or_init(|| Mutex::new(vec![]));
    if let Some((_, mesh)) = cache.lock().unwrap().iter().find(|(k, _)| *k == key) {
        crate::profile_capture::count("3D immutable OBJ source cache hit",1);
        return Ok(mesh.clone());
    }
    crate::profile_capture::count("3D immutable OBJ source cache miss",1);
    let mesh = Arc::new(read_mesh_geometry(path)?);
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 8 {
        cache.remove(0);
    }
    if generation == CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) {
        cache.push((key, mesh.clone()));
    }
    Ok(mesh)
}
fn mesh_raster(path: &Path, object: Option<&crate::document::ObjectTransform>) -> Result<Raster> {
    let mesh = mesh_geometry(path)?;
    let (vertices, faces) = (&mesh.0, &mesh.1);
    if let Some(object) = object {
        return Ok(project_mesh(vertices, faces, object));
    }
    let points: Vec<_> = vertices
        .iter()
        .map(|v| [v[0] - v[2] * 0.45, -v[1] + v[2] * 0.25])
        .collect();
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for p in &points {
        for j in 0..2 {
            min[j] = min[j].min(p[j]);
            max[j] = max[j].max(p[j]);
        }
    }
    let scale = 450. / (max[0] - min[0]).max(max[1] - min[1]).max(0.001);
    let mut faces = faces.clone();
    faces.sort_by(|a, b| {
        let z = |f: &[usize; 3]| f.iter().map(|i| vertices[*i][2]).sum::<f32>();
        z(a).total_cmp(&z(b))
    });
    let mut pixmap = resvg::tiny_skia::Pixmap::new(512, 512).unwrap();
    for face in faces {
        let mut path = resvg::tiny_skia::PathBuilder::new();
        for (j, i) in face.iter().enumerate() {
            let p = points[*i];
            let x = 256. + (p[0] - (min[0] + max[0]) * 0.5) * scale;
            let y = 256. + (p[1] - (min[1] + max[1]) * 0.5) * scale;
            if j == 0 {
                path.move_to(x, y);
            } else {
                path.line_to(x, y);
            }
        }
        path.close();
        if let Some(path) = path.finish() {
            let a = vertices[face[0]];
            let b = vertices[face[1]];
            let c = vertices[face[2]];
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let len = (n.iter().map(|x| x * x).sum::<f32>()).sqrt().max(0.0001);
            let light = (0.4 + 0.6 * ((n[0] * 0.3 + n[1] * 0.5 + n[2] * 0.8) / len).abs()).min(1.);
            let mut paint = resvg::tiny_skia::Paint::default();
            paint.set_color_rgba8(
                (170. * light) as u8,
                (150. * light) as u8,
                (245. * light) as u8,
                255,
            );
            pixmap.fill_path(
                &path,
                &paint,
                resvg::tiny_skia::FillRule::Winding,
                resvg::tiny_skia::Transform::identity(),
                None,
            );
        }
    }
    Ok(Raster {
        linear: None,
        width: 512,
        height: 512,
        rgba: {
            let mut bytes = pixmap.data().to_vec();
            for p in bytes.chunks_exact_mut(4) {
                let a = p[3] as u32;
                for v in &mut p[..3] {
                    *v = (*v as u32 * 255 + a / 2)
                        .checked_div(a)
                        .unwrap_or(0)
                        .min(255) as u8;
                }
            }
            bytes
        },
    })
}

fn thumbnail_dimensions(width: u32, height: u32) -> (u32, u32) {
    if width <= 1920 && height <= 1080 {
        return (width, height);
    }
    let ratio = (1920.0 / f64::from(width))
        .min(1080.0 / f64::from(height))
        .min(1.0);
    (
        (f64::from(width) * ratio).round().max(1.0) as u32,
        (f64::from(height) * ratio).round().max(1.0) as u32,
    )
}

fn vector_dimensions(path: &Path) -> Result<(u32, u32)> {
    let (bytes, _) = read_gpu_source_bytes_with_key(path, 16 * 1024 * 1024, "media.import")?;
    let tree = resvg::usvg::Tree::from_data_nested(&bytes, &resvg::usvg::Options::default())
        .map_err(fail)?;
    let size = tree.size();
    let width = size.width();
    let height = size.height();
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(fail("SVG dimensions are invalid"));
    }
    let scale = (1920.0 / width).min(1080.0 / height).min(1.0);
    Ok((
        (width * scale).ceil().max(1.0) as u32,
        (height * scale).ceil().max(1.0) as u32,
    ))
}

fn import_preview_dimensions(item: &ProjectItem, path: &Path) -> Result<(u32, u32)> {
    if item.primitive.is_some() {
        return Ok((512, 512));
    }
    match item.kind.as_str() {
        "image"
            if path
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.eq_ignore_ascii_case("psd")) =>
        {
            let (width, height) = flat_psd_header_dimensions(path)?;
            Ok(thumbnail_dimensions(width, height))
        }
        "image" if native_artwork(path) => {
            let artwork = flat_pdf_vector_artwork(path)?;
            let (width, height, _) = flat_pdf_raster_dimensions(artwork.width, artwork.height);
            Ok((width, height))
        }
        "image" => {
            let decoded = decode_gpu_source(path)?;
            Ok(thumbnail_dimensions(decoded.width, decoded.height))
        }
        "vector" | "text" => vector_dimensions(path),
        "mesh" => {
            let _ = mesh_geometry(path)?;
            Ok((512, 512))
        }
        "video" => {
            let decoded = decode_gpu_video_source(path, Time::new(0, 1)?)?;
            Ok((decoded.display_size[0], decoded.display_size[1]))
        }
        _ => Err(fail("source has no visual raster")),
    }
}

#[cfg(test)]
mod import_dimension_tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    #[ignore = "requires DX12 and local FFmpeg/ffprobe with libx264 and AAC"]
    fn windows_video_import_decodes_managed_frames_at_exact_pts_on_gpu() -> Result<()> {
        let _guard = media_cache_test_guard();
        let root = std::env::temp_dir().join(format!("afs import {}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).map_err(fail)?;
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _fixture = Fixture(root.clone());
        let source = root.join("café test.mp4");
        let ffmpeg = media_tool("AFS_FFMPEG", "ffmpeg").ok_or_else(|| fail("Missing FFmpeg"))?;
        let status = media_command(&ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg("color=black:size=64x48:rate=24:duration=0.5,drawbox=color=white:t=fill:enable='gte(n,6)'")
            .args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=0.5"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-n"])
            .arg(&source)
            .status()
            .map_err(fail)?;
        assert!(status.success());
        let info = inspect_file_source(&source, "clip".into())?;
        assert_eq!(info.fps, Some(24.0));
        assert_eq!((info.has_video, info.has_audio), (Some(true), Some(true)));
        let item = import(&source, &root.join("Managed media"), "clip".into())?;
        assert_eq!(item.size, [64.0, 48.0]);
        assert_eq!(item.duration, Some(0.5));
        std::fs::remove_file(source).map_err(fail)?;
        let managed = Path::new(item.path.as_deref().unwrap());
        for (index, expected) in [(0, 0.0), (6, 1.0)] {
            let time = Time::new(index, 24)?;
            let (decoded, key) = decode_gpu_video_source_with_key(managed, time)?;
            assert_eq!(decoded.pts, time);
            assert_eq!(decoded.decoder, "ffmpeg-fallback-raw");
            let frame = crate::gpu_media::upload_video_frame_cached(
                &key,
                &decoded,
                64,
                48,
                time,
                8,
                false,
                &|| false,
            )?
            .readback_image()?;
            assert_eq!((frame.width, frame.height), (64, 48));
            // DX12 may round a normalized one to the adjacent f32. Require
            // exact encoded endpoints and sub-code precision for all RGBA.
            let target = [expected, expected, expected, 1.0];
            for pixel in &frame.pixels {
                for (&value, reference) in pixel.iter().zip(target) {
                    assert!(
                        (value - reference).abs() <= 1e-6,
                        "frame {index}: actual {pixel:?}, expected {target:?}"
                    );
                    assert_eq!((value * 255.0).round(), reference * 255.0);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn scalar_thumbnail_size_matches_the_legacy_image_profile() {
        assert_eq!(thumbnail_dimensions(1920, 1080), (1920, 1080));
        assert_eq!(thumbnail_dimensions(3840, 2160), (1920, 1080));
        assert_eq!(thumbnail_dimensions(1921, 1081), (1919, 1080));
        assert_eq!(thumbnail_dimensions(800, 1600), (540, 1080));
    }

    #[test]
    fn image_import_uses_raw_decode_for_dimensions_without_cpu_pixel_conversion() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-image-import-size-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.png");
        image::RgbaImage::from_fn(4, 3, |x, y| image::Rgba([x as u8, y as u8, 90, 255]))
            .save(&source)
            .unwrap();
        reset_cpu_image_raster_pixel_counters();
        let item = import(&source, &root, "image-size-fixture".into()).unwrap();
        assert_eq!(item.size, [4.0, 3.0]);
        assert_eq!(
            cpu_image_raster_pixel_counters(),
            CpuImageRasterPixelCounters::default()
        );
        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod flat_psd_gpu_tests {
    use super::*;

    #[test]
    fn psd_gpu_sidecar_requires_matching_bounded_status_and_pixel_layout() {
        let status = br#"{"status":"complete","mode":"gpu-psd-decode","width":1,"height":1}"#;
        let mut raw = b"AFPSD1".to_vec();
        raw.extend(1u32.to_be_bytes());
        raw.extend(1u32.to_be_bytes());
        raw.extend([10, 20, 30, 40]);
        let decoded = decoded_psd_gpu_payload(1, 1, status, &raw).unwrap();
        assert_eq!((decoded.width, decoded.height, decoded.channels), (1, 1, 4));
        assert_eq!(decoded.sample_bits, 8);
        assert!(decoded.transfer_srgb);
        assert_eq!(decoded.alpha_mode, crate::gpu_media::AlphaMode::Straight);
        assert_eq!(decoded.bytes.as_ref(), &[10, 20, 30, 40]);

        let mismatched_status =
            br#"{"status":"complete","mode":"gpu-psd-decode","width":2,"height":1}"#;
        assert!(decoded_psd_gpu_payload(1, 1, mismatched_status, &raw).is_err());
        assert!(decoded_psd_gpu_payload(1, 1, status, &raw[..raw.len() - 1]).is_err());
        assert!(decoded_psd_gpu_payload(1, 1, b"{}", &raw).is_err());
    }

    #[test]
    fn psd_import_size_reads_bounded_header_without_rasterizing() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("afs-psd-header-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("header.psd");
        std::fs::write(&source, raw_psd(13, 7)).unwrap();
        assert_eq!(flat_psd_header_dimensions(&source).unwrap(), (13, 7));
        let mut bytes = std::fs::read(&source).unwrap();
        bytes[22..24].copy_from_slice(&16u16.to_be_bytes());
        bytes[24..26].copy_from_slice(&4u16.to_be_bytes());
        std::fs::write(&source, bytes).unwrap();
        assert_eq!(flat_psd_header_dimensions(&source).unwrap(), (13, 7));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pdf_gpu_dimensions_match_the_raster_scale_and_rounding() {
        assert_eq!(flat_pdf_raster_dimensions(64, 36), (64, 36, 1.0));
        let (width, height, scale) = flat_pdf_raster_dimensions(3840, 2160);
        assert_eq!((width, height), (1920, 1080));
        assert_eq!(scale, 0.5);
    }

    #[test]
    fn pdf_gpu_svg_viewport_caps_output_without_changing_pdf_user_space() {
        let artwork = FlatPdfArtwork {
            width: 3840,
            height: 2160,
            image_payload_version: None,
            image_payload_bytes: None,
            image_payload_data: Arc::from([]),
            images: vec![],
            axial_shadings: vec![],
            paint_order: vec![],
            paths: vec![
                FlatPdfPath {
                    d: "M 0 0 L 3840 0".into(),
                    stroke_d: Some("M 0 0 L 3840 0".into()),
                    stroke_transform: None,
                    fill_color: None,
                    fill_rule: "nonzero".into(),
                    stroke: Some(FlatPdfStroke {
                        color: [1.0, 0.0, 0.0, 1.0],
                        width: 0.0,
                        hairline: true,
                        cap: "butt".into(),
                        join: "miter".into(),
                        miter_limit: 10.0,
                        dash: vec![],
                        dash_phase: 0.0,
                    }),
                    clips: vec![],
                },
                FlatPdfPath {
                    d: "M 0 10 L 3840 10".into(),
                    stroke_d: Some("M 0 10 L 3840 10".into()),
                    stroke_transform: None,
                    fill_color: None,
                    fill_rule: "nonzero".into(),
                    stroke: Some(FlatPdfStroke {
                        color: [0.0, 0.0, 1.0, 1.0],
                        width: 4.0,
                        hairline: false,
                        cap: "butt".into(),
                        join: "miter".into(),
                        miter_limit: 10.0,
                        dash: vec![],
                        dash_phase: 0.0,
                    }),
                    clips: vec![],
                },
            ],
        };
        let (svg, sidecar) = flat_pdf_vector_svg_with_paints(artwork).unwrap();
        let svg = String::from_utf8(svg).unwrap();
        assert!(svg.starts_with(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1920\" height=\"1080\" viewBox=\"0 0 3840 2160\">"
        ));
        assert!(svg.contains("stroke-width=\"2.00000000000000000\""));
        assert!(svg.contains("stroke-width=\"4.00000000000000000\""));
        assert_eq!(sidecar.paints.len(), 2);
    }

    #[test]
    fn psd_metadata_sizing_preserves_supported_legacy_axis_and_pixel_bounds() {
        for (width, height, accepted) in [
            (8192u32, 1u32, true),
            (1, 8192, true),
            (4096, 4096, true),
            (8192, 2049, false),
            (8193, 1, false),
            (1, 0, false),
        ] {
            let root = std::env::temp_dir().join(format!(
                "afs-psd-metadata-bounds-{}-{}-{}",
                std::process::id(),
                width,
                height
            ));
            std::fs::create_dir_all(&root).unwrap();
            let path = root.join("header.psd");
            let mut header = b"8BPS".to_vec();
            header.extend(1u16.to_be_bytes());
            header.extend([0; 6]);
            header.extend(4u16.to_be_bytes());
            header.extend(height.to_be_bytes());
            header.extend(width.to_be_bytes());
            header.extend(8u16.to_be_bytes());
            header.extend(3u16.to_be_bytes());
            std::fs::write(&path, header).unwrap();
            assert_eq!(flat_psd_header_dimensions(&path).is_ok(), accepted);
            let _ = std::fs::remove_dir_all(root);
        }
    }

    fn raw_psd(width: u32, height: u32) -> Vec<u8> {
        let pixel_count = (width * height) as usize;
        raw_psd_pixels(width, height, &vec![[240, 40, 12, 128]; pixel_count])
    }

    pub(super) fn raw_psd_pixels(width: u32, height: u32, pixels: &[[u8; 4]]) -> Vec<u8> {
        assert_eq!(pixels.len(), (width * height) as usize);
        let channels: Vec<Vec<u8>> = (0..4)
            .map(|channel| pixels.iter().map(|pixel| pixel[channel]).collect())
            .collect();
        raw_psd_channel_data(width, height, 8, 3, &[], &channels)
    }

    fn raw_psd_channel_data(
        width: u32,
        height: u32,
        depth: u16,
        color_mode: u16,
        color_mode_data: &[u8],
        channels: &[Vec<u8>],
    ) -> Vec<u8> {
        let expected_channel_bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(usize::from(depth / 8)))
            .unwrap();
        assert!(channels
            .iter()
            .all(|channel| channel.len() == expected_channel_bytes));
        let mut bytes = b"8BPS".to_vec();
        bytes.extend(1u16.to_be_bytes());
        bytes.extend([0; 6]);
        bytes.extend((channels.len() as u16).to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend(width.to_be_bytes());
        bytes.extend(depth.to_be_bytes());
        bytes.extend(color_mode.to_be_bytes());
        bytes.extend((color_mode_data.len() as u32).to_be_bytes());
        bytes.extend(color_mode_data);
        bytes.extend(0u32.to_be_bytes()); // image resources
        bytes.extend(0u32.to_be_bytes()); // layer and mask information
        bytes.extend(0u16.to_be_bytes()); // raw merged image compression
        for channel in channels {
            bytes.extend(channel);
        }
        bytes
    }

    fn legacy_flattened_psd_png(path: &Path, output: &Path) -> Vec<u8> {
        run_helper(&[
            "artwork".into(),
            path.display().to_string(),
            output.display().to_string(),
        ])
        .unwrap();
        image::open(output).unwrap().to_rgba8().into_raw()
    }

    #[test]
    #[ignore = "requires native GPU; validates the bounded PSD producer route"]
    fn native_flattened_psd_uses_gpu_resize_transfer_and_output_pack() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-psd-gpu-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("flat.psd");
        let dimensions = [1921, 1080];
        std::fs::write(&source, raw_psd(dimensions[0], dimensions[1])).unwrap();
        reset_cpu_image_raster_pixel_counters();
        let raster = image_raster(&source).unwrap();
        let (expected_width, expected_height) = thumbnail_dimensions(dimensions[0], dimensions[1]);
        assert_eq!(
            (raster.width, raster.height),
            (expected_width, expected_height)
        );
        assert_eq!(
            raster.rgba.len(),
            expected_width as usize * expected_height as usize * 4
        );
        assert!(raster
            .rgba
            .chunks_exact(4)
            .all(|pixel| pixel == [120, 20, 6, 128]));
        assert_eq!(
            cpu_image_raster_pixel_counters(),
            CpuImageRasterPixelCounters {
                codec_decode_pixels: u64::from(dimensions[0]) * u64::from(dimensions[1]),
                ..CpuImageRasterPixelCounters::default()
            }
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires native GPU; compares PSD output to the retained legacy thumbnail PNG bytes"]
    fn native_flattened_psd_preserves_legacy_thumbnail_alpha_rounding() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-psd-alpha-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("alpha.psd");
        let pixels = [
            [240, 40, 12, 128],
            [10, 50, 90, 255],
            [20, 60, 100, 64],
            [30, 70, 110, 0],
        ];
        std::fs::write(&source, raw_psd_pixels(2, 2, &pixels)).unwrap();
        reset_cpu_image_raster_pixel_counters();
        let raster = image_raster(&source).unwrap();
        assert_eq!((raster.width, raster.height), (2, 2));
        assert_eq!(
            raster.rgba,
            [120, 20, 6, 128, 10, 50, 90, 255, 4, 16, 24, 64, 0, 0, 0, 0]
        );
        assert_eq!(
            cpu_image_raster_pixel_counters(),
            CpuImageRasterPixelCounters {
                codec_decode_pixels: 4,
                ..CpuImageRasterPixelCounters::default()
            }
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires native GPU and ImageIO; compares higher-depth and CMYK decoding to the legacy flattened PNG path"]
    fn native_psd_extended_modes_match_legacy_flattened_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-psd-imageio-modes-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let cases = [
            (
                "rgb16.psd",
                raw_psd_channel_data(
                    2,
                    2,
                    16,
                    3,
                    &[],
                    &[
                        [0x0000u16, 0x2345, 0x8000, 0xffff]
                            .into_iter()
                            .flat_map(u16::to_be_bytes)
                            .collect(),
                        [0x1111u16, 0x4567, 0xaaaa, 0x8000]
                            .into_iter()
                            .flat_map(u16::to_be_bytes)
                            .collect(),
                        [0x2222u16, 0x6789, 0x5555, 0x0000]
                            .into_iter()
                            .flat_map(u16::to_be_bytes)
                            .collect(),
                        [0xffffu16, 0x8000, 0x4000, 0x0000]
                            .into_iter()
                            .flat_map(u16::to_be_bytes)
                            .collect(),
                    ],
                ),
            ),
            (
                "cmyk8.psd",
                raw_psd_channel_data(
                    2,
                    2,
                    8,
                    4,
                    &[],
                    &[
                        vec![0, 32, 128, 255],
                        vec![0, 96, 200, 255],
                        vec![0, 128, 220, 255],
                        vec![0, 64, 180, 255],
                        vec![255, 192, 64, 0],
                    ],
                ),
            ),
        ];
        let mut extended_cases = cases.into_iter().collect::<Vec<_>>();
        extended_cases.push((
            "gray8.psd",
            raw_psd_channel_data(
                2,
                2,
                8,
                1,
                &[],
                &[vec![0, 64, 180, 255], vec![255, 192, 64, 0]],
            ),
        ));
        let mut indexed_palette = vec![0u8; 768];
        for index in 0..256 {
            indexed_palette[index] = index as u8;
            indexed_palette[256 + index] = (255 - index) as u8;
            indexed_palette[512 + index] = (index.wrapping_mul(37) & 0xff) as u8;
        }
        extended_cases.push((
            "indexed8.psd",
            raw_psd_channel_data(2, 2, 8, 2, &indexed_palette, &[vec![0, 1, 127, 255]]),
        ));
        extended_cases.push((
            "lab8.psd",
            raw_psd_channel_data(
                2,
                2,
                8,
                9,
                &[],
                &[
                    vec![0, 64, 128, 255],
                    vec![0, 64, 128, 255],
                    vec![255, 192, 64, 0],
                ],
            ),
        ));
        extended_cases.push((
            "rgb32.psd",
            raw_psd_channel_data(
                2,
                2,
                32,
                3,
                &[],
                &[
                    [0.0f32, 0.25, 0.5, 1.0]
                        .into_iter()
                        .flat_map(|value| value.to_bits().to_be_bytes())
                        .collect(),
                    [1.0f32, 0.75, 0.5, 0.0]
                        .into_iter()
                        .flat_map(|value| value.to_bits().to_be_bytes())
                        .collect(),
                    [0.125f32, 0.375, 0.625, 0.875]
                        .into_iter()
                        .flat_map(|value| value.to_bits().to_be_bytes())
                        .collect(),
                    [1.0f32, 0.5, 0.25, 0.0]
                        .into_iter()
                        .flat_map(|value| value.to_bits().to_be_bytes())
                        .collect(),
                ],
            ),
        ));
        for (filename, contents) in extended_cases {
            let source = root.join(filename);
            let legacy = root.join(format!("{filename}.legacy.png"));
            std::fs::write(&source, contents).unwrap();
            let expected = legacy_flattened_psd_png(&source, &legacy);

            reset_gpu_media_source_counters();
            let (decoded, key) = decode_gpu_source_with_key(&source).unwrap();
            let (cached, cached_key) = decode_gpu_source_with_key(&source).unwrap();
            assert_eq!(cached_key, key);
            assert!(Arc::ptr_eq(&decoded, &cached));
            let frame = crate::gpu_media::upload_static_legacy_thumbnail_cached(
                &key,
                &decoded,
                Time::new(0, 1).unwrap(),
                8,
                false,
            )
            .unwrap();
            let rendered = crate::gpu_output::pack_rgba(
                &frame,
                crate::gpu_output::OutputOptions {
                    format: crate::gpu_output::OutputFormat::Rgba8,
                    byte_order: crate::gpu_output::ByteOrder::LittleEndian,
                    transfer: crate::gpu_output::TransferEncoding::Srgb,
                    alpha: crate::gpu_output::AlphaMode::Straight,
                    alpha_zero_rgb: crate::gpu_output::AlphaZeroRgb::Zero,
                },
                &std::sync::atomic::AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(
                rendered.bytes, expected,
                "resident PSD source path for {filename}"
            );
            let counters = gpu_media_source_counters();
            assert_eq!(counters.image_decode_cache_misses, 1);
            assert_eq!(counters.image_decode_cache_hits, 1);
            assert!(counters.decoded_image_bytes > 0);
            assert!(counters.helper_transfer_bytes >= counters.decoded_image_bytes);

            let actual = image_raster(&source).unwrap();
            assert_eq!(
                actual.rgba, expected,
                "GPU flattened PSD output differs from the legacy ImageIO/PNG path for {filename}"
            );
        }
        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod flat_pdf_gpu_tests {
    use super::*;

    fn print_rgba_neighborhood(
        label: &str,
        actual: &[u8],
        expected: &[u8],
        width: usize,
        height: usize,
        center_x: usize,
        center_y: usize,
    ) {
        for y in center_y.saturating_sub(1)..=(center_y + 1).min(height - 1) {
            let mut row = Vec::new();
            for x in center_x.saturating_sub(1)..=(center_x + 1).min(width - 1) {
                let offset = (y * width + x) * 4;
                let actual_pixel = &actual[offset..offset + 4];
                let expected_pixel = &expected[offset..offset + 4];
                let premultiplied = |pixel: &[u8]| {
                    std::array::from_fn::<_, 4, _>(|channel| {
                        if channel == 3 {
                            pixel[3]
                        } else {
                            ((u32::from(pixel[channel]) * u32::from(pixel[3]) + 127) / 255) as u8
                        }
                    })
                };
                row.push((
                    x,
                    y,
                    actual_pixel,
                    expected_pixel,
                    premultiplied(actual_pixel),
                    premultiplied(expected_pixel),
                    (actual_pixel[3], expected_pixel[3]),
                ));
            }
            eprintln!("PDF parity neighborhood {label} row={row:?}");
        }
    }

    fn print_pdf_image_operation_diagnostic(
        path: &Path,
        actual: &[u8],
        expected: &[u8],
        x: usize,
        y: usize,
    ) {
        let artwork = flat_pdf_vector_artwork(path).expect("reparse bounded PDF image metadata");
        let (svg, sidecar) = flat_pdf_vector_svg_for_gpu(artwork).expect("emit PDF image SVG");
        let operation = crate::gpu_svg::inspect_svg_raster_operation(&svg)
            .expect("inspect parsed PDF raster operation");
        let source_pixel = |sx: usize, sy: usize| {
            let offset =
                sy * operation.source_row_bytes as usize + sx * operation.source_channels as usize;
            let end = (offset + operation.source_channels as usize).min(operation.samples.len());
            operation
                .samples
                .get(offset..end)
                .unwrap_or_default()
                .to_vec()
        };
        let center = [x as f32 + 0.5, y as f32 + 0.5];
        let inverse = operation.inverse;
        let source_coord = [
            inverse[0] * center[0] + inverse[1] * center[1] + inverse[2],
            inverse[3] * center[0] + inverse[4] * center[1] + inverse[5],
        ];
        let sx = source_coord[0].floor().max(0.0) as usize;
        let sy = source_coord[1].floor().max(0.0) as usize;
        let raw = sidecar
            .images
            .first()
            .and_then(|image| image.raw_pixels.as_ref());
        let provider_pixel = |raw: &crate::gpu_svg::PdfImageRawPixels, px: usize, py: usize| {
            if px >= raw.width as usize || py >= raw.height as usize {
                return None;
            }
            let channels = match raw.format {
                crate::gpu_svg::PdfImagePixelFormat::Gray8 => 1,
                crate::gpu_svg::PdfImagePixelFormat::Rgbx8 => 4,
                _ => 0,
            };
            if channels == 0 {
                return None;
            }
            let offset = py * raw.row_bytes as usize + px * channels;
            raw.bytes.get(offset..offset + channels).map(<[u8]>::to_vec)
        };
        let provider_sample = raw.and_then(|raw| {
            if sx >= raw.width as usize || sy >= raw.height as usize {
                return None;
            }
            provider_pixel(raw, sx, sy)
        });
        let provider_taps = raw.map(|raw| {
            (-1isize..=1)
                .flat_map(|dy| (-1isize..=1).map(move |dx| (dx, dy)))
                .map(|(dx, dy)| {
                    let px = sx as isize + dx;
                    let py = sy as isize + dy;
                    (
                        px,
                        py,
                        if px < 0 || py < 0 {
                            None
                        } else {
                            provider_pixel(raw, px as usize, py as usize)
                        },
                    )
                })
                .collect::<Vec<_>>()
        });
        eprintln!(
            "PDF JPEG raster diagnostic parsed_source={:?} channels={} bits={} row_bytes={} sampling={} bounds={:?} inverse={:?} output_anchor=({}, {}) mapped_source={:?} generic_decoded_sample={:?} provider={:?} provider_sample={:?} provider_3x3_taps={:?}",
            operation.source_dimensions,
            operation.source_channels,
            operation.source_bits_per_channel,
            operation.source_row_bytes,
            operation.sampling,
            operation.path_bounds,
            inverse,
            x,
            y,
            source_coord,
            source_pixel(sx, sy),
            raw.map(|raw| (
                raw.width,
                raw.height,
                raw.row_bytes,
                raw.format,
                raw.alpha_mode,
                raw.bytes.len()
            )),
            provider_sample,
            provider_taps,
        );
        print_rgba_neighborhood("scaled-jpeg-gpu-vs-quartz", actual, expected, 64, 36, x, y);
    }

    fn assert_pdf_image_uses_legacy_quality_sampling(path: &Path) {
        let artwork = flat_pdf_vector_artwork(path).expect("parse PDF image sampling fixture");
        assert!(!artwork.images.is_empty());
        let (svg, _) = flat_pdf_vector_svg_for_gpu(artwork).expect("emit PDF image sampling SVG");
        let operation = crate::gpu_svg::inspect_svg_raster_operation(&svg)
            .expect("inspect PDF image sampling mode");
        assert_eq!(
            operation.sampling, 2,
            "PDF image CSS must preserve the legacy high-quality sampling profile"
        );
    }

    fn print_raw_rgba_neighborhood(
        label: &str,
        actual: &[u8],
        expected: &[u8],
        width: usize,
        height: usize,
        center_x: usize,
        center_y: usize,
    ) {
        for y in center_y.saturating_sub(1)..=(center_y + 1).min(height - 1) {
            let mut row = Vec::new();
            for x in center_x.saturating_sub(1)..=(center_x + 1).min(width - 1) {
                let offset = (y * width + x) * 4;
                row.push((
                    x,
                    y,
                    actual[offset..offset + 4].to_vec(),
                    expected[offset..offset + 4].to_vec(),
                ));
            }
            eprintln!("PDF raw RGBA neighborhood {label} row={row:?}");
        }
    }

    struct PremulComparison<'a> {
        label: &'a str,
        gpu: &'a [u8],
        resvg: &'a [u8],
        quartz_png: &'a [u8],
        quartz_context: &'a [u8],
        extent: [usize; 2],
        center: [usize; 2],
    }

    fn print_premul_comparison(request: PremulComparison<'_>) {
        let PremulComparison {
            label,
            gpu,
            resvg,
            quartz_png,
            quartz_context,
            extent: [width, height],
            center: [center_x, center_y],
        } = request;
        let premul = |pixel: &[u8]| {
            std::array::from_fn::<_, 4, _>(|channel| {
                if channel == 3 {
                    pixel[3]
                } else {
                    ((u32::from(pixel[channel]) * u32::from(pixel[3]) + 127) / 255) as u8
                }
            })
        };
        for y in center_y.saturating_sub(1)..=(center_y + 1).min(height - 1) {
            let mut row = Vec::new();
            for x in center_x.saturating_sub(1)..=(center_x + 1).min(width - 1) {
                let offset = (y * width + x) * 4;
                let reverse_offset = ((height - 1 - y) * width + x) * 4;
                row.push((
                    x,
                    y,
                    premul(&gpu[offset..offset + 4]),
                    premul(&resvg[offset..offset + 4]),
                    &quartz_context[offset..offset + 4],
                    &quartz_context[reverse_offset..reverse_offset + 4],
                    &quartz_png[offset..offset + 4],
                ));
            }
            eprintln!("PDF premul comparison {label} row={row:?}");
        }
    }

    fn print_pdf_paint_rounding_candidates(label: &str, color: [f64; 3], alpha: u8) {
        for (paint_rounding, quantize) in [
            ("floor-code", f64::floor as fn(f64) -> f64),
            ("nearest-code", f64::round),
        ] {
            let codes = color.map(|channel| quantize(channel * 255.0) as u32);
            let premul_floor = codes.map(|code| ((code * u32::from(alpha)) / 255) as u8);
            let premul_nearest = codes.map(|code| ((code * u32::from(alpha) + 127) / 255) as u8);
            eprintln!(
                "PDF paint rounding {label} source={color:?} alpha={alpha} {paint_rounding} codes={codes:?} premul-floor={premul_floor:?} premul-nearest={premul_nearest:?}"
            );
        }
    }

    fn resvg_pdf_candidate(path: &Path, root: &Path) -> Raster {
        let artwork = flat_pdf_vector_artwork(path).unwrap();
        for (index, vector_path) in artwork.paths.iter().enumerate() {
            eprintln!(
                "PDF generated path index={index} d={} fillRule={} clipRules={:?} stroke={}",
                vector_path.d,
                vector_path.fill_rule,
                vector_path
                    .clips
                    .iter()
                    .map(|clip| clip.rule.as_str())
                    .collect::<Vec<_>>(),
                vector_path.stroke.is_some()
            );
            if let Some(stroke) = vector_path.stroke.as_ref() {
                eprintln!(
                    "PDF stroke geometry index={index} d={:?} transform={:?} width={} cap={} join={}",
                    vector_path.stroke_d,
                    vector_path.stroke_transform,
                    stroke.width,
                    stroke.cap,
                    stroke.join
                );
            }
        }
        let svg = flat_pdf_vector_svg(artwork).unwrap();
        let svg_path = root.join("generated-candidate.svg");
        std::fs::write(&svg_path, svg).unwrap();
        vector_raster(&svg_path).unwrap()
    }

    pub(super) fn one_page_pdf(stream: &str) -> Vec<u8> {
        one_page_pdf_sized(stream, 64, 36)
    }

    fn one_page_pdf_sized(stream: &str, width: u32, height: u32) -> Vec<u8> {
        one_page_pdf_sized_with_rotation(stream, width, height, 0)
    }

    fn one_page_pdf_with_alpha_states(
        stream: &str,
        width: u32,
        height: u32,
        fill_alpha_a: f64,
        fill_alpha_b: f64,
    ) -> Vec<u8> {
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        let mut add_object = |body: &[u8]| {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
            pdf.extend_from_slice(body);
            pdf.extend_from_slice(b"\nendobj\n");
        };
        add_object(b"<< /Type /Catalog /Pages 2 0 R >>");
        add_object(b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>");
        add_object(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << /ExtGState << /Half 5 0 R /Quarter 6 0 R >> >> /Contents 4 0 R >>"
            )
            .as_bytes(),
        );
        add_object(
            format!(
                "<< /Length {} >>\nstream\n{}endstream",
                stream.len(),
                stream
            )
            .as_bytes(),
        );
        add_object(
            format!(
                "<< /Type /ExtGState /ca {fill_alpha_a:.17} /CA {fill_alpha_a:.17} /BM /Normal >>"
            )
            .as_bytes(),
        );
        add_object(
            format!(
                "<< /Type /ExtGState /ca {fill_alpha_b:.17} /CA {fill_alpha_b:.17} /BM /Normal >>"
            )
            .as_bytes(),
        );
        let xref = pdf.len();
        pdf.extend_from_slice(b"xref\n0 7\n0000000000 65535 f \n");
        for offset in offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
        );
        pdf
    }

    fn one_page_pdf_sized_with_rotation(
        stream: &str,
        width: u32,
        height: u32,
        rotation: i32,
    ) -> Vec<u8> {
        one_page_pdf_with_boxes(
            stream,
            [0, 0, width as i32, height as i32],
            [0, 0, width as i32, height as i32],
            rotation,
        )
    }

    fn one_page_pdf_with_boxes(
        stream: &str,
        media_box: [i32; 4],
        crop_box: [i32; 4],
        rotation: i32,
    ) -> Vec<u8> {
        let rotation_entry = if rotation == 0 {
            String::new()
        } else {
            format!(" /Rotate {rotation}")
        };
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [{} {} {} {}] /CropBox [{} {} {} {}]{rotation_entry} /Resources << >> /Contents 4 0 R >>",
                media_box[0],
                media_box[1],
                media_box[2],
                media_box[3],
                crop_box[0],
                crop_box[1],
                crop_box[2],
                crop_box[3]
            ),
            format!(
                "<< /Length {} >>\nstream\n{}endstream",
                stream.len(),
                stream
            ),
        ];
        let mut pdf = "%PDF-1.4\n".to_string();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf += &format!("{} 0 obj\n{}\nendobj\n", index + 1, object);
        }
        let xref = pdf.len();
        pdf += "xref\n0 5\n0000000000 65535 f \n";
        for offset in offsets {
            pdf += &format!("{offset:010} 00000 n \n");
        }
        pdf += &format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
        pdf.into_bytes()
    }

    fn one_page_pdf_with_jpeg_xobject(
        content: &str,
        width: u32,
        height: u32,
        jpeg: &[u8],
        image_width: u32,
        image_height: u32,
        color_space: &str,
    ) -> Vec<u8> {
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        let mut add_object = |body: &[u8]| {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
            pdf.extend_from_slice(body);
            pdf.extend_from_slice(b"\nendobj\n");
        };
        add_object(b"<< /Type /Catalog /Pages 2 0 R >>");
        add_object(b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>");
        add_object(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>"
            )
            .as_bytes(),
        );
        let content_object = format!(
            "<< /Length {} >>\nstream\n{}endstream",
            content.len(),
            content
        );
        add_object(content_object.as_bytes());
        let image_header = format!(
            "<< /Type /XObject /Subtype /Image /Width {image_width} /Height {image_height} /ColorSpace /{color_space} /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            jpeg.len()
        );
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        pdf.extend_from_slice(image_header.as_bytes());
        pdf.extend_from_slice(jpeg);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
        let xref = pdf.len();
        pdf.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
        for offset in offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
        );
        pdf
    }

    fn one_page_pdf_with_flate_rgb_xobject(
        content: &str,
        width: u32,
        height: u32,
        samples: &[u8],
        image_width: u32,
        image_height: u32,
    ) -> Vec<u8> {
        assert_eq!(samples.len(), (image_width * image_height * 3) as usize);
        assert!(samples.len() <= u16::MAX as usize);
        let mut zlib = vec![0x78, 0x01, 0x01];
        let len = samples.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(samples);
        let mut adler_a = 1u32;
        let mut adler_b = 0u32;
        for byte in samples {
            adler_a = (adler_a + u32::from(*byte)) % 65_521;
            adler_b = (adler_b + adler_a) % 65_521;
        }
        zlib.extend_from_slice(&((adler_b << 16) | adler_a).to_be_bytes());

        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        {
            let mut add_object = |body: &[u8]| {
                offsets.push(pdf.len());
                pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
                pdf.extend_from_slice(body);
                pdf.extend_from_slice(b"\nendobj\n");
            };
            add_object(b"<< /Type /Catalog /Pages 2 0 R >>");
            add_object(b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>");
            add_object(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>"
                )
                .as_bytes(),
            );
            add_object(
                format!(
                    "<< /Length {} >>\nstream\n{}endstream",
                    content.len(),
                    content
                )
                .as_bytes(),
            );
        }
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        pdf.extend_from_slice(
            format!(
                "<< /Type /XObject /Subtype /Image /Width {image_width} /Height {image_height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
                zlib.len()
            )
            .as_bytes(),
        );
        pdf.extend_from_slice(&zlib);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
        let xref = pdf.len();
        pdf.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
        for offset in offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
        );
        pdf
    }

    struct FlateRgbPredictorPdf<'a> {
        content: &'a str,
        canvas: (u32, u32),
        samples: &'a [u8],
        image: (u32, u32),
        declared_image: Option<(u32, u32)>,
        filter: &'a str,
        decode_parms: Option<&'a str>,
        truncated_payload: usize,
    }

    fn one_page_pdf_with_flate_rgb_predictor_xobject(fixture: FlateRgbPredictorPdf<'_>) -> Vec<u8> {
        let FlateRgbPredictorPdf {
            content,
            canvas: (width, height),
            samples,
            image: (image_width, image_height),
            declared_image,
            filter,
            decode_parms,
            truncated_payload,
        } = fixture;
        let row_bytes = (image_width * 3) as usize;
        assert_eq!(samples.len(), row_bytes * image_height as usize);
        assert!(samples.len() <= u16::MAX as usize);
        let mut encoded = Vec::with_capacity(samples.len());
        for row in samples.chunks_exact(row_bytes) {
            for (index, sample) in row.iter().enumerate() {
                encoded.push(if index < 3 {
                    *sample
                } else {
                    sample.wrapping_sub(row[index - 3])
                });
            }
        }
        let mut zlib = vec![0x78, 0x01, 0x01];
        let len = encoded.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&encoded);
        let mut adler_a = 1u32;
        let mut adler_b = 0u32;
        for byte in &encoded {
            adler_a = (adler_a + u32::from(*byte)) % 65_521;
            adler_b = (adler_b + adler_a) % 65_521;
        }
        zlib.extend_from_slice(&((adler_b << 16) | adler_a).to_be_bytes());

        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        {
            let mut add_object = |body: &[u8]| {
                offsets.push(pdf.len());
                pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
                pdf.extend_from_slice(body);
                pdf.extend_from_slice(b"\nendobj\n");
            };
            add_object(b"<< /Type /Catalog /Pages 2 0 R >>");
            add_object(b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>");
            add_object(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>"
                )
                .as_bytes(),
            );
            add_object(
                format!(
                    "<< /Length {} >>\nstream\n{}endstream",
                    content.len(),
                    content
                )
                .as_bytes(),
            );
        }
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        let decode_parms = decode_parms
            .map(|parameters| format!(" /DecodeParms {parameters}"))
            .unwrap_or_default();
        let payload_len = zlib
            .len()
            .checked_sub(truncated_payload)
            .expect("test fixture truncation cannot exceed its zlib payload");
        let (declared_width, declared_height) =
            declared_image.unwrap_or((image_width, image_height));
        pdf.extend_from_slice(
            format!(
                "<< /Type /XObject /Subtype /Image /Width {declared_width} /Height {declared_height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /{filter}{decode_parms} /Length {payload_len} >>\nstream\n"
            )
            .as_bytes(),
        );
        pdf.extend_from_slice(&zlib[..payload_len]);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
        let xref = pdf.len();
        pdf.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
        for offset in offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
        );
        pdf
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; validates TIFF Predictor 2 producer and GPU-consumer path"]
    fn native_pdf_flate_rgb_predictor2_image_xobject_matches_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-predictor2-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let (image_width, image_height) = (8u32, 8u32);
        let mut samples = Vec::with_capacity((image_width * image_height * 3) as usize);
        for y in 0..image_height {
            for x in 0..image_width {
                samples.extend_from_slice(&[
                    ((x * 31 + y * 9) & 255) as u8,
                    ((y * 27 + x * 5 + 17) & 255) as u8,
                    ((x * 13 + y * 23 + 41) & 255) as u8,
                ]);
            }
        }
        samples[..6].copy_from_slice(&[0, 255, 0, 255, 0, 255]);
        let source = root.join("predictor2.pdf");
        let decode_parms =
            format!("<< /Predictor 2 /Colors 3 /BitsPerComponent 8 /Columns {image_width} >>");
        std::fs::write(
            &source,
            one_page_pdf_with_flate_rgb_predictor_xobject(FlateRgbPredictorPdf {
                content: "8 0 0 8 0 0 cm /Im0 Do\n",
                canvas: (8, 8),
                samples: &samples,
                image: (image_width, image_height),
                declared_image: None,
                filter: "FlateDecode",
                decode_parms: Some(&decode_parms),
                truncated_payload: 0,
            }),
        )
        .unwrap();
        let artwork = flat_pdf_vector_artwork(&source).expect("bounded Predictor 2 profile parses");
        let image = artwork.images.first().expect("one Flate XObject");
        assert_eq!(image.sample_width, None);
        assert_eq!(image.sample_height, None);
        let png = image
            .href
            .as_deref()
            .and_then(|href| href.strip_prefix("data:image/png;base64,"))
            .expect("RGB8 samples pass through the PNG codec wrapper");
        let decoded_png = decode_pdf_base64(png, 700_000).expect("bounded PNG payload");
        assert_eq!(
            image::load_from_memory(&decoded_png)
                .unwrap()
                .to_rgb8()
                .as_raw(),
            &samples,
            "CoreGraphics raw stream reconstruction and codec wrapping preserve source codes"
        );
        assert!(samples.contains(&0) && samples.contains(&255));

        let legacy_png = root.join("predictor2-quartz.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let actual = flat_pdf_vector_raster(&source).expect("RGB8 samples reach the GPU consumer");
        assert_eq!((actual.width, actual.height), (8, 8));
        assert_eq!(actual.rgba.len(), expected.len());
        let max_delta = actual
            .rgba
            .iter()
            .zip(&expected)
            .map(|(gpu, quartz)| gpu.abs_diff(*quartz))
            .max()
            .unwrap_or(0);
        assert!(
            max_delta <= 1,
            "Predictor 2 Quartz PNG parity max={max_delta}"
        );

        let png_predictor = root.join("predictor10.pdf");
        std::fs::write(
            &png_predictor,
            one_page_pdf_with_flate_rgb_predictor_xobject(FlateRgbPredictorPdf {
                content: "8 0 0 8 0 0 cm /Im0 Do\n",
                canvas: (8, 8),
                samples: &samples,
                image: (image_width, image_height),
                declared_image: None,
                filter: "FlateDecode",
                decode_parms: Some("<< /Predictor 10 /Colors 3 /BitsPerComponent 8 /Columns 8 >>"),
                truncated_payload: 0,
            }),
        )
        .unwrap();
        assert!(
            flat_pdf_vector_artwork(&png_predictor).is_err(),
            "PNG predictors remain refused"
        );

        let refusal_cases = [
            (
                "wrong-columns",
                "<< /Predictor 2 /Colors 3 /BitsPerComponent 8 /Columns 7 >>",
                "FlateDecode",
                0,
            ),
            (
                "wrong-colors",
                "<< /Predictor 2 /Colors 1 /BitsPerComponent 8 /Columns 8 >>",
                "FlateDecode",
                0,
            ),
            (
                "wrong-depth",
                "<< /Predictor 2 /Colors 3 /BitsPerComponent 16 /Columns 8 >>",
                "FlateDecode",
                0,
            ),
            (
                "noninteger",
                "<< /Predictor 2.0 /Colors 3 /BitsPerComponent 8 /Columns 8 >>",
                "FlateDecode",
                0,
            ),
            (
                "unknown-key",
                "<< /Predictor 2 /Colors 3 /BitsPerComponent 8 /Columns 8 /EarlyChange 1 >>",
                "FlateDecode",
                0,
            ),
            (
                "dct-parameters",
                "<< /Predictor 2 /Colors 3 /BitsPerComponent 8 /Columns 8 >>",
                "DCTDecode",
                0,
            ),
            (
                "truncated-sample-payload",
                "<< /Predictor 2 /Colors 3 /BitsPerComponent 8 /Columns 8 >>",
                "FlateDecode",
                64,
            ),
        ];
        // CoreGraphics accepts a missing Adler trailer when the decoded samples are complete;
        // this control intentionally truncates sample bytes and does not claim checksum checking.
        for (name, decode_parms, filter, truncated_payload) in refusal_cases {
            let path = root.join(format!("{name}.pdf"));
            std::fs::write(
                &path,
                one_page_pdf_with_flate_rgb_predictor_xobject(FlateRgbPredictorPdf {
                    content: "8 0 0 8 0 0 cm /Im0 Do\n",
                    canvas: (8, 8),
                    samples: &samples,
                    image: (image_width, image_height),
                    declared_image: None,
                    filter,
                    decode_parms: Some(decode_parms),
                    truncated_payload,
                }),
            )
            .unwrap();
            assert!(
                flat_pdf_vector_artwork(&path).is_err(),
                "{name} must be refused"
            );
        }
        let decoded_size_mismatch = root.join("decoded-size-mismatch.pdf");
        std::fs::write(
            &decoded_size_mismatch,
            one_page_pdf_with_flate_rgb_predictor_xobject(FlateRgbPredictorPdf {
                content: "8 0 0 8 0 0 cm /Im0 Do\n",
                canvas: (8, 8),
                samples: &samples,
                image: (image_width, image_height),
                declared_image: Some((7, 8)),
                filter: "FlateDecode",
                decode_parms: None,
                truncated_payload: 0,
            }),
        )
        .unwrap();
        assert!(
            flat_pdf_vector_artwork(&decoded_size_mismatch).is_err(),
            "reconstructed RGB8 length must match declared dimensions"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; validates bounded Flate RGB image samples"]
    fn native_pdf_flate_rgb_image_xobject_matches_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-flate-rgb-image-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let (image_width, image_height) = (8, 8);
        let mut samples = Vec::with_capacity(image_width * image_height * 3);
        for y in 0..image_height {
            for x in 0..image_width {
                samples.extend_from_slice(&[
                    ((x * 31 + y * 9) & 255) as u8,
                    ((y * 27 + x * 5 + 17) & 255) as u8,
                    ((x * 13 + y * 23 + 41) & 255) as u8,
                ]);
            }
        }
        let source = root.join("flate-rgb-image.pdf");
        std::fs::write(
            &source,
            one_page_pdf_with_flate_rgb_xobject(
                "8 0 0 8 0 0 cm /Im0 Do\n",
                8,
                8,
                &samples,
                image_width as u32,
                image_height as u32,
            ),
        )
        .unwrap();
        let legacy_png = root.join("flate-rgb-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let artwork = flat_pdf_vector_artwork(&source).unwrap();
        assert_eq!(artwork.images.len(), 1);
        assert!(artwork.images[0]
            .href
            .as_deref()
            .is_some_and(|href| href.starts_with("data:image/png;base64,")));
        let decoded_samples = decode_pdf_base64(
            artwork.images[0]
                .href
                .as_deref()
                .unwrap()
                .strip_prefix("data:image/png;base64,")
                .unwrap(),
            700_000,
        )
        .unwrap();
        let decoded = image::load_from_memory(&decoded_samples).unwrap().to_rgb8();
        assert_eq!(
            decoded.as_raw(),
            &samples,
            "Flate RGB8 codec wrapping changed source codes"
        );
        let svg = flat_pdf_vector_svg(artwork).unwrap();
        let raster = crate::gpu_svg::inspect_svg_raster_operation(&svg).unwrap();
        assert_eq!(raster.canvas_origin, [0, 0]);
        assert_eq!(raster.pattern_depth, 0);
        assert_eq!(raster.mask_depth, 0);
        let output_center = [6.5f32, 6.5f32];
        let source_center = [
            raster.inverse[0] * output_center[0]
                + raster.inverse[1] * output_center[1]
                + raster.inverse[2],
            raster.inverse[3] * output_center[0]
                + raster.inverse[4] * output_center[1]
                + raster.inverse[5],
        ];
        let source_sample = |x: i32, y: i32| {
            if x < 0
                || y < 0
                || x >= raster.source_dimensions[0] as i32
                || y >= raster.source_dimensions[1] as i32
            {
                return None;
            }
            let offset = y as usize * raster.source_row_bytes as usize
                + x as usize * raster.source_channels as usize;
            Some(raster.samples[offset..offset + raster.source_channels as usize].to_vec())
        };
        eprintln!(
            "Flate parsed raster metadata dimensions={:?} channels={} bits={} row_bytes={} sampling={} bounds={:?} inverse={:?} output_center={output_center:?} source_center={source_center:?} source_neighbors={:?}",
            raster.source_dimensions,
            raster.source_channels,
            raster.source_bits_per_channel,
            raster.source_row_bytes,
            raster.sampling,
            raster.path_bounds,
            raster.inverse,
            (-1..=1)
                .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                .map(|(dx, dy)| {
                    let x = source_center[0].floor() as i32 + dx;
                    let y = source_center[1].floor() as i32 + dy;
                    ((x, y), source_sample(x, y))
                })
                .collect::<Vec<_>>()
        );
        let actual = flat_pdf_vector_raster(&source).unwrap();
        let resvg = resvg_pdf_candidate(&source, &root);
        assert_eq!((actual.width, actual.height), (8, 8));
        assert_eq!(actual.rgba.len(), expected.len());
        assert_eq!((resvg.width, resvg.height), (8, 8));
        let width = actual.width as usize;
        let mut max_delta = 0u8;
        let mut first = None;
        let mut interior_max = 0u8;
        let mut edge_max = 0u8;
        let mut gpu_resvg_max = 0u8;
        for (index, (gpu, quartz)) in actual.rgba.iter().zip(&expected).enumerate() {
            let delta = gpu.abs_diff(*quartz);
            if delta > max_delta {
                max_delta = delta;
                first = Some((
                    index / 4 % width,
                    index / 4 / width,
                    index % 4,
                    *gpu,
                    *quartz,
                ));
            }
            if index % 4 != 3 {
                let x = index / 4 % width;
                let y = index / 4 / width;
                if x > 0 && x + 1 < width && y > 0 && y + 1 < actual.height as usize {
                    interior_max = interior_max.max(delta);
                } else {
                    edge_max = edge_max.max(delta);
                }
            }
            gpu_resvg_max = gpu_resvg_max.max(gpu.abs_diff(resvg.rgba[index]));
        }
        if let Some((x, y, channel, _, _)) = first {
            let source_offset = (y * width + x) * 3;
            let flipped_source_offset = ((actual.height as usize - 1 - y) * width + x) * 3;
            eprintln!(
                "Flate RGB image mismatch max={max_delta} first=({x},{y},channel={channel}) GPU={:?} Quartz={:?} sourceRGB={:?} verticallyFlippedSourceRGB={:?} interiorMax={interior_max} edgeMax={edge_max} GPU-vs-ResvgMax={gpu_resvg_max}",
                &actual.rgba[(y * width + x) * 4..(y * width + x) * 4 + 4],
                &expected[(y * width + x) * 4..(y * width + x) * 4 + 4],
                &samples[source_offset..source_offset + 3],
                &samples[flipped_source_offset..flipped_source_offset + 3],
            );
            print_rgba_neighborhood(
                "flate-rgb-gpu-vs-quartz",
                &actual.rgba,
                &expected,
                width,
                actual.height as usize,
                x,
                y,
            );
            print_rgba_neighborhood(
                "flate-rgb-gpu-vs-resvg",
                &actual.rgba,
                &resvg.rgba,
                width,
                actual.height as usize,
                x,
                y,
            );
        }
        assert!(
            max_delta <= 1,
            "Flate RGB image max byte delta={max_delta}, first={first:?}, interiorMax={interior_max}, edgeMax={edge_max}, GPU-vs-ResvgMax={gpu_resvg_max}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; validates clipped transformed Flate RGB painter order"]
    fn native_pdf_flate_rgb_image_xobject_preserves_clip_and_painter_order() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-flate-rgb-order-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let (image_width, image_height) = (8, 8);
        let mut samples = Vec::with_capacity(image_width * image_height * 3);
        for y in 0..image_height {
            for x in 0..image_width {
                samples.extend_from_slice(&[
                    ((x * 31 + y * 9) & 255) as u8,
                    ((y * 27 + x * 5 + 17) & 255) as u8,
                    ((x * 13 + y * 23 + 41) & 255) as u8,
                ]);
            }
        }
        let source = root.join("flate-rgb-order.pdf");
        let content = concat!(
            "0.08 0.2 0.8 rg 0 0 12 12 re f\n",
            "q 3 3 6 6 re W n 8 0 0 8 2 2 cm /Im0 Do Q\n",
            "0.9 0.1 0.2 rg 6 6 2 2 re f\n"
        );
        std::fs::write(
            &source,
            one_page_pdf_with_flate_rgb_xobject(
                content,
                12,
                12,
                &samples,
                image_width as u32,
                image_height as u32,
            ),
        )
        .unwrap();
        let legacy_png = root.join("flate-rgb-order-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let artwork = flat_pdf_vector_artwork(&source).unwrap();
        assert_eq!(artwork.paths.len(), 2);
        assert_eq!(artwork.images.len(), 1);
        assert_eq!(
            artwork
                .paint_order
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["path:0", "image:0", "path:1"]
        );
        let actual = flat_pdf_vector_raster(&source).unwrap();
        assert_eq!((actual.width, actual.height), (12, 12));
        assert_eq!(actual.rgba.len(), expected.len());
        let max_delta = actual
            .rgba
            .iter()
            .zip(&expected)
            .map(|(actual, expected)| actual.abs_diff(*expected))
            .max()
            .unwrap_or(0);
        assert!(
            max_delta <= 1,
            "clipped Flate RGB image max byte delta={max_delta}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    fn one_page_pdf_with_alpha_jpeg_xobject(
        content: &str,
        width: u32,
        height: u32,
        jpeg: &[u8],
        image_width: u32,
        image_height: u32,
        opacity: f64,
    ) -> Vec<u8> {
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        {
            let mut add_object = |body: &[u8]| {
                offsets.push(pdf.len());
                pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
                pdf.extend_from_slice(body);
                pdf.extend_from_slice(b"\nendobj\n");
            };
            add_object(b"<< /Type /Catalog /Pages 2 0 R >>");
            add_object(b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>");
            add_object(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << /XObject << /Im0 5 0 R >> /ExtGState << /Half 6 0 R >> >> /Contents 4 0 R >>"
                )
                .as_bytes(),
            );
            add_object(
                format!(
                    "<< /Length {} >>\nstream\n{}endstream",
                    content.len(),
                    content
                )
                .as_bytes(),
            );
        }
        let image_header = format!(
            "<< /Type /XObject /Subtype /Image /Width {image_width} /Height {image_height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            jpeg.len()
        );
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        pdf.extend_from_slice(image_header.as_bytes());
        pdf.extend_from_slice(jpeg);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        pdf.extend_from_slice(
            format!("<< /Type /ExtGState /ca {opacity:.17} /BM /Normal >>\nendobj\n").as_bytes(),
        );
        let xref = pdf.len();
        pdf.extend_from_slice(b"xref\n0 7\n0000000000 65535 f \n");
        for offset in offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
        );
        pdf
    }

    fn one_page_pdf_with_form_xobject(
        page_content: &str,
        form_content: &str,
        width: u32,
        height: u32,
    ) -> Vec<u8> {
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        let mut add_object = |body: &[u8]| {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
            pdf.extend_from_slice(body);
            pdf.extend_from_slice(b"\nendobj\n");
        };
        add_object(b"<< /Type /Catalog /Pages 2 0 R >>");
        add_object(b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>");
        add_object(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << /XObject << /Fm0 5 0 R >> >> /Contents 4 0 R >>"
            )
            .as_bytes(),
        );
        let page_stream = format!(
            "<< /Length {} >>\nstream\n{}endstream",
            page_content.len(),
            page_content
        );
        add_object(page_stream.as_bytes());
        let form_stream = format!(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 20 18] /Matrix [1 0 0 1 21 9] /Resources << >> /Length {} >>\nstream\n{}endstream",
            form_content.len(),
            form_content
        );
        add_object(form_stream.as_bytes());
        let xref = pdf.len();
        pdf.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
        for offset in offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
        );
        pdf
    }

    fn one_page_pdf_with_axial_shading(exponent: f64) -> Vec<u8> {
        one_page_pdf_with_axial_shading_content(
            exponent,
            "q 1 1 10 10 re W n /Half gs /Sh0 sh Q /Sh0 sh\n",
            true,
        )
    }

    fn one_page_pdf_with_axial_shading_content(
        exponent: f64,
        content: &str,
        include_bbox: bool,
    ) -> Vec<u8> {
        let bbox = if include_bbox {
            "/BBox [2 3 46 28]"
        } else {
            ""
        };
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 48 30] /Resources << /Shading << /Sh0 5 0 R >> /ExtGState << /Half 7 0 R >> >> /Contents 4 0 R >>".into(),
            format!("<< /Length {} >>\nstream\n{}endstream", content.len(), content),
            format!("<< /ShadingType 2 /ColorSpace /DeviceRGB /Coords [4 5 42 19] /Domain [0.2 0.8] /Function 6 0 R /Extend [true false] {bbox} >>"),
            format!("<< /FunctionType 2 /Domain [0 1] /C0 [0.1 0.2 0.8] /C1 [0.9 0.7 0.05] /N {exponent} /Range [0 1 0 1 0 1] >>"),
            "<< /Type /ExtGState /ca 0.625 /CA 0.5 /BM /Normal >>".into(),
        ];
        let mut pdf = "%PDF-1.4\n".to_string();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf += &format!("{} 0 obj\n{}\nendobj\n", index + 1, object);
        }
        let xref = pdf.len();
        pdf += "xref\n0 8\n0000000000 65535 f \n";
        for offset in offsets {
            pdf += &format!("{offset:010} 00000 n \n");
        }
        pdf += &format!("trailer\n<< /Size 8 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
        pdf.into_bytes()
    }

    #[test]
    #[ignore = "requires the native PDF geometry helper; validates Type 2 axial shading extraction"]
    fn native_pdf_type2_axial_shading_preserves_function_and_paint_metadata() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-axial-shading-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();

        for (index, exponent) in [1.0, 2.5].into_iter().enumerate() {
            let source = root.join(format!("axial-{index}.pdf"));
            std::fs::write(&source, one_page_pdf_with_axial_shading(exponent)).unwrap();
            let artwork = flat_pdf_vector_artwork(&source).unwrap();
            assert_eq!((artwork.width, artwork.height), (48, 30));
            assert!(artwork.paths.is_empty());
            assert!(artwork.images.is_empty());
            assert_eq!(artwork.axial_shadings.len(), 2);
            assert_eq!(artwork.paint_order, ["shading:0", "shading:1"]);
            let shading = &artwork.axial_shadings[0];
            assert_eq!(shading.id, "pdf-shading-0");
            assert_eq!(shading.coords, [4.0, 5.0, 42.0, 19.0]);
            assert_eq!(shading.domain, [0.2, 0.8]);
            assert_eq!(shading.function_domain, [0.0, 1.0]);
            for (actual, expected) in shading
                .c0
                .iter()
                .chain(&shading.c1)
                .zip([0.1, 0.2, 0.8, 0.9, 0.7, 0.05])
            {
                assert!((actual - expected).abs() <= f64::EPSILON * 2.0);
            }
            assert_eq!(shading.exponent, exponent);
            assert_eq!(shading.extend, [true, false]);
            assert_eq!(shading.opacity, 0.625);
            assert_eq!(shading.function_range, Some([0.0, 1.0, 0.0, 1.0, 0.0, 1.0]));
            assert_eq!(shading.bbox, Some([2.0, 3.0, 46.0, 28.0]));
            assert_eq!(shading.clips.len(), 1, "preserve the active user clip");
            let clip_tokens: Vec<_> = shading.clips[0].d.split_ascii_whitespace().collect();
            let clip_points: Vec<[f64; 2]> = clip_tokens
                .chunks_exact(3)
                .filter_map(|chunk| {
                    if matches!(chunk[0], "M" | "L") {
                        Some([chunk[1].parse().ok()?, chunk[2].parse().ok()?])
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(clip_points.len(), 4);
            let clip_bounds = [
                clip_points
                    .iter()
                    .map(|point| point[0])
                    .fold(f64::INFINITY, f64::min),
                clip_points
                    .iter()
                    .map(|point| point[1])
                    .fold(f64::INFINITY, f64::min),
                clip_points
                    .iter()
                    .map(|point| point[0])
                    .fold(f64::NEG_INFINITY, f64::max),
                clip_points
                    .iter()
                    .map(|point| point[1])
                    .fold(f64::NEG_INFINITY, f64::max),
            ];
            assert_eq!(clip_bounds, [1.0, 19.0, 11.0, 29.0]);
            assert!(
                artwork.axial_shadings[1].clips.is_empty(),
                "Q restores the prior clip state"
            );
            assert!(shading.inverse.iter().all(|value| value.is_finite()));
            let sidecar = flat_pdf_axial_shading_inputs(&artwork.axial_shadings).unwrap();
            assert_eq!(sidecar.len(), 2);
            assert_eq!(sidecar[0].id, "pdf-shading-0");
            assert_eq!(sidecar[0].kind, crate::gpu_svg::PdfPaintKind::Fill);
            assert_eq!(sidecar[0].p0, [4.0, 5.0]);
            assert_eq!(sidecar[0].p1, [42.0, 19.0]);
            assert_eq!(sidecar[0].exponent, exponent as f32);
            assert_eq!(sidecar[0].opacity, 0.625);
            assert!(sidecar[0].inverse.iter().all(|value| value.is_finite()));
            assert_ne!(
                sidecar[0].inverse[0] * sidecar[0].inverse[4]
                    - sidecar[0].inverse[1] * sidecar[0].inverse[3],
                0.0,
                "the canvas-to-PDF affine must remain invertible"
            );
            assert_eq!(
                sidecar[0].function_range,
                Some([0.0, 1.0, 0.0, 1.0, 0.0, 1.0])
            );
            assert_eq!(sidecar[1].id, "pdf-shading-1");
            assert_eq!(sidecar[1].opacity, 1.0);
            assert_eq!(
                artwork.axial_shadings[1].opacity, 1.0,
                "Q must restore fill alpha"
            );
            assert!(
                artwork.axial_shadings[1].clips.is_empty(),
                "Q must restore user clips"
            );
        }

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; validates Type 2 axial shading pixels"]
    fn native_pdf_type2_axial_shading_matches_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-axial-pixels-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();

        type PixelDifference = (usize, usize, usize, u8, u8);
        type ShadingFailure = (f64, u8, Option<PixelDifference>);
        let mut failures: Vec<ShadingFailure> = Vec::new();
        for (index, exponent) in [1.0, 2.5].into_iter().enumerate() {
            let source = root.join(format!("axial-{index}.pdf"));
            let content = "q /Half gs /Sh0 sh Q 1 0 0 rg 21 4 18 20 re f /Sh0 sh\n";
            std::fs::write(
                &source,
                one_page_pdf_with_axial_shading_content(exponent, content, true),
            )
            .unwrap();
            let artwork = flat_pdf_vector_artwork(&source).unwrap();
            assert_eq!(artwork.paint_order, ["shading:0", "path:0", "shading:1"]);
            assert_eq!(artwork.axial_shadings.len(), 2);
            assert_eq!(artwork.paths.len(), 1);
            for shading in &artwork.axial_shadings {
                eprintln!(
                    "Type 2 axial input id={} d={} coords={:?} domain={:?} function_domain={:?} inverse={:?} clips={:?}",
                    shading.id,
                    shading.d,
                    shading.coords,
                    shading.domain,
                    shading.function_domain,
                    shading.inverse,
                    shading
                        .clips
                        .iter()
                        .map(|clip| clip.d.as_str())
                        .collect::<Vec<_>>(),
                );
            }
            let quartz_png = root.join(format!("axial-{index}-quartz.png"));
            run_native_helper(&[
                "artwork".into(),
                source.display().to_string(),
                quartz_png.display().to_string(),
            ])
            .unwrap();
            let expected = image::open(&quartz_png).unwrap().to_rgba8().into_raw();
            let quartz_premul =
                run_native_helper(&["artwork-premul-pixels".into(), source.display().to_string()])
                    .unwrap();
            let actual = flat_pdf_vector_raster(&source).unwrap();
            assert_eq!((actual.width, actual.height), (48, 30));
            assert_eq!(actual.rgba.len(), expected.len());
            assert_eq!(quartz_premul.len(), expected.len());
            let sample = |bytes: &[u8], x: usize, y: usize| {
                let offset = (y * 48 + x) * 4;
                [
                    bytes[offset],
                    bytes[offset + 1],
                    bytes[offset + 2],
                    bytes[offset + 3],
                ]
            };
            eprintln!(
                "Type 2 axial N={exponent} samples (GPU, Quartz PNG, Quartz premul): (0,0) {:?}/{:?}/{:?}, (1,1) {:?}/{:?}/{:?}, (2,3) {:?}/{:?}/{:?}, (24,15) {:?}/{:?}/{:?}, (47,29) {:?}/{:?}/{:?}",
                sample(&actual.rgba, 0, 0),
                sample(&expected, 0, 0),
                sample(&quartz_premul, 0, 0),
                sample(&actual.rgba, 1, 1),
                sample(&expected, 1, 1),
                sample(&quartz_premul, 1, 1),
                sample(&actual.rgba, 2, 3),
                sample(&expected, 2, 3),
                sample(&quartz_premul, 2, 3),
                sample(&actual.rgba, 24, 15),
                sample(&expected, 24, 15),
                sample(&quartz_premul, 24, 15),
                sample(&actual.rgba, 47, 29),
                sample(&expected, 47, 29),
                sample(&quartz_premul, 47, 29),
            );

            let mut max_delta = 0u8;
            let mut first = None;
            for (index, (actual, expected)) in actual.rgba.iter().zip(&expected).enumerate() {
                let delta = actual.abs_diff(*expected);
                if delta > max_delta {
                    max_delta = delta;
                }
                if delta > 1 && first.is_none() {
                    first = Some((
                        index / 4 % 48,
                        index / 4 / 48,
                        index % 4,
                        *actual,
                        *expected,
                    ));
                }
            }
            if max_delta > 1 {
                failures.push((exponent, max_delta, first));
            }
        }

        let source = root.join("axial-no-bbox.pdf");
        let content = "q /Half gs /Sh0 sh Q 1 0 0 rg 21 4 18 20 re f /Sh0 sh\n";
        std::fs::write(
            &source,
            one_page_pdf_with_axial_shading_content(1.0, content, false),
        )
        .unwrap();
        let quartz_png = root.join("axial-no-bbox-quartz.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            quartz_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&quartz_png).unwrap().to_rgba8().into_raw();
        let quartz_premul =
            run_native_helper(&["artwork-premul-pixels".into(), source.display().to_string()])
                .unwrap();
        let actual = flat_pdf_vector_raster(&source).unwrap();
        let sample = |bytes: &[u8], x: usize, y: usize| {
            let offset = (y * 48 + x) * 4;
            [
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ]
        };
        let no_bbox_max = actual
            .rgba
            .iter()
            .zip(&expected)
            .map(|(actual, expected)| actual.abs_diff(*expected))
            .max()
            .unwrap_or(0);
        eprintln!(
            "Type 2 axial no-BBox control max={no_bbox_max} samples (GPU, Quartz PNG, Quartz premul): (0,0) {:?}/{:?}/{:?}, (1,1) {:?}/{:?}/{:?}, (2,3) {:?}/{:?}/{:?}, (24,15) {:?}/{:?}/{:?}, (47,29) {:?}/{:?}/{:?}",
            sample(&actual.rgba, 0, 0),
            sample(&expected, 0, 0),
            sample(&quartz_premul, 0, 0),
            sample(&actual.rgba, 1, 1),
            sample(&expected, 1, 1),
            sample(&quartz_premul, 1, 1),
            sample(&actual.rgba, 2, 3),
            sample(&expected, 2, 3),
            sample(&quartz_premul, 2, 3),
            sample(&actual.rgba, 24, 15),
            sample(&expected, 24, 15),
            sample(&quartz_premul, 24, 15),
            sample(&actual.rgba, 47, 29),
            sample(&expected, 47, 29),
            sample(&quartz_premul, 47, 29),
        );

        assert!(
            failures.is_empty(),
            "Type 2 axial shading differs from Quartz PNG: {failures:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; validates rotated nonzero-origin crop-box fill mapping"]
    fn native_pdf_rotated_crop_fills_match_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-rotated-crop-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let fills = concat!(
            "1 0 0 rg 14 22 28 16 re f\n",
            "0 1 0 rg 42 22 28 16 re f\n",
            "0 0 1 rg 14 38 28 16 re f\n",
            "0.8 0.4 0.1 rg 42 38 28 16 re f\n"
        );
        for rotation in [0, 90, 180, 270] {
            let source = root.join(format!("rotated-{rotation}-fills.pdf"));
            std::fs::write(
                &source,
                one_page_pdf_with_boxes(fills, [10, 20, 74, 56], [14, 22, 70, 54], rotation),
            )
            .unwrap();
            let legacy_png = root.join(format!("rotated-{rotation}-fills-legacy.png"));
            run_native_helper(&[
                "artwork".into(),
                source.display().to_string(),
                legacy_png.display().to_string(),
            ])
            .unwrap();
            let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
            let legacy_dimensions = image::image_dimensions(&legacy_png).unwrap();
            let actual = flat_pdf_vector_raster(&source).unwrap();
            let resvg = resvg_pdf_candidate(&source, &root);
            assert_eq!((actual.width, actual.height), legacy_dimensions);
            assert_eq!((resvg.width, resvg.height), legacy_dimensions);
            assert_eq!(actual.rgba.len(), expected.len());
            let width = actual.width as usize;
            let mut max_delta = 0u8;
            let mut first = None;
            for (index, (actual_pixel, expected_pixel)) in
                actual.rgba.iter().zip(&expected).enumerate()
            {
                let delta = actual_pixel.abs_diff(*expected_pixel);
                if delta > max_delta {
                    max_delta = delta;
                    first = Some((
                        index / 4 % width,
                        index / 4 / width,
                        index % 4,
                        *actual_pixel,
                        *expected_pixel,
                    ));
                }
            }
            if let Some((x, y, _, _, _)) = first {
                print_rgba_neighborhood(
                    &format!("rotated-crop-{rotation}-fills-first-mismatch"),
                    &actual.rgba,
                    &expected,
                    actual.width as usize,
                    actual.height as usize,
                    x,
                    y,
                );
                print_rgba_neighborhood(
                    &format!("rotated-crop-{rotation}-gpu-vs-resvg"),
                    &actual.rgba,
                    &resvg.rgba,
                    actual.width as usize,
                    actual.height as usize,
                    x,
                    y,
                );
            }
            assert!(
                max_delta <= 1,
                "rotated crop-box PDF fill parity rotation={rotation}, dimensions={legacy_dimensions:?}, max={max_delta}, first={first:?}"
            );
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; separates stroke raster coverage from page rotation"]
    fn native_pdf_unrotated_stroke_coverage_control_matches_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-stroke-control-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("unrotated-stroke.pdf");
        let content = concat!(
            "0.9 0.7 0.2 rg 0 0 64 36 re f\n",
            "0.1 0.2 0.8 RG 2 w 14 22 m 70 54 l S\n"
        );
        std::fs::write(
            &source,
            one_page_pdf_with_boxes(content, [10, 20, 74, 56], [14, 22, 70, 54], 0),
        )
        .unwrap();
        let legacy_png = root.join("unrotated-stroke-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let actual = flat_pdf_vector_raster(&source).unwrap();
        assert_eq!(
            (actual.width, actual.height),
            image::image_dimensions(&legacy_png).unwrap()
        );
        assert_eq!(actual.rgba.len(), expected.len());
        let width = actual.width as usize;
        let mut max_delta = 0u8;
        let mut first = None;
        for (index, (actual_pixel, expected_pixel)) in actual.rgba.iter().zip(&expected).enumerate()
        {
            let delta = actual_pixel.abs_diff(*expected_pixel);
            if delta > max_delta {
                max_delta = delta;
                first = Some((
                    index / 4 % width,
                    index / 4 / width,
                    index % 4,
                    *actual_pixel,
                    *expected_pixel,
                ));
            }
        }
        assert!(
            max_delta <= 1,
            "unrotated PDF stroke coverage control max={max_delta}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; validates ExtGState fill opacity and painter-order compositing"]
    fn native_pdf_extgstate_fill_alpha_matches_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-extgstate-alpha-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("extgstate-alpha.pdf");
        let content = concat!(
            "/Half gs 0 0.2 1 rg 0 0 64 36 re f\n",
            "q /Quarter gs 1 0.1 0 rg 8 6 48 24 re f Q\n",
            "0.1 1 0.2 rg 24 12 16 12 re f\n"
        );
        std::fs::write(
            &source,
            one_page_pdf_with_alpha_states(content, 64, 36, 0.5, 0.25),
        )
        .unwrap();
        let legacy_png = root.join("extgstate-alpha-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let quartz_premul =
            run_native_helper(&["artwork-premul-pixels".into(), source.display().to_string()])
                .unwrap();
        let actual = flat_pdf_vector_raster(&source).unwrap();
        let resvg = resvg_pdf_candidate(&source, &root);
        assert_eq!((actual.width, actual.height), (64, 36));
        assert_eq!(actual.rgba.len(), expected.len());
        assert_eq!(quartz_premul.len(), expected.len());
        let mut max_delta = 0u8;
        let mut first = None;
        let mut premul_max = 0u8;
        for (index, (gpu, quartz)) in actual.rgba.iter().zip(&expected).enumerate() {
            let delta = gpu.abs_diff(*quartz);
            if delta > max_delta {
                max_delta = delta;
                first = Some((index / 4 % 64, index / 4 / 64, index % 4, *gpu, *quartz));
            }
            let gpu_premul = if index % 4 == 3 {
                *gpu
            } else {
                ((u16::from(*gpu) * u16::from(actual.rgba[index / 4 * 4 + 3]) + 127) / 255) as u8
            };
            premul_max = premul_max.max(gpu_premul.abs_diff(quartz_premul[index]));
        }
        if let Some((x, y, _, _, _)) = first {
            print_rgba_neighborhood(
                "extgstate-alpha-gpu-vs-quartz",
                &actual.rgba,
                &expected,
                64,
                36,
                x,
                y,
            );
            print_rgba_neighborhood(
                "extgstate-alpha-gpu-vs-resvg",
                &actual.rgba,
                &resvg.rgba,
                64,
                36,
                x,
                y,
            );
            print_raw_rgba_neighborhood(
                "extgstate-alpha-quartz-premul",
                &quartz_premul,
                &quartz_premul,
                64,
                36,
                x,
                y,
            );
        }
        assert!(
            max_delta <= 1 && premul_max <= 1,
            "PDF ExtGState alpha parity max straight={max_delta}, max GPU-vs-Quartz premultiplied={premul_max}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; measures PDF alpha source-over byte quantization"]
    fn native_pdf_extgstate_source_over_quantization_probe() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-alpha-quantization-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let render_case = |name: &str, content: &str, half: f64, quarter: f64| {
            let source = root.join(format!("{name}.pdf"));
            std::fs::write(
                &source,
                one_page_pdf_with_alpha_states(content, 64, 36, half, quarter),
            )
            .unwrap();
            let legacy_png = root.join(format!("{name}-legacy.png"));
            run_native_helper(&[
                "artwork".into(),
                source.display().to_string(),
                legacy_png.display().to_string(),
            ])
            .unwrap();
            let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
            let quartz_premul =
                run_native_helper(&["artwork-premul-pixels".into(), source.display().to_string()])
                    .unwrap();
            let gpu = flat_pdf_vector_raster(&source).unwrap();
            assert_eq!((gpu.width, gpu.height), (64, 36));
            assert_eq!(expected.len(), gpu.rgba.len());
            assert_eq!(quartz_premul.len(), gpu.rgba.len());
            let offset = (6 * 64 + 8) * 4;
            eprintln!(
                "PDF alpha quantization case={name} pixel=(8,6) QuartzPNG={:?} QuartzPremul={:?} GPU={:?}",
                &expected[offset..offset + 4],
                &quartz_premul[offset..offset + 4],
                &gpu.rgba[offset..offset + 4]
            );
            (expected, quartz_premul, gpu.rgba)
        };

        let opaque_blue = render_case(
            "opaque-blue-control",
            "0 0.2 1 rg 0 0 64 36 re f\n",
            0.5,
            0.25,
        );
        let opaque_red = render_case(
            "opaque-red-control",
            "1 0.1 0 rg 0 0 64 36 re f\n",
            0.5,
            0.25,
        );
        let half_blue = render_case(
            "half-blue-single-paint",
            "/Half gs 0 0.2 1 rg 0 0 64 36 re f\n",
            0.5,
            0.25,
        );
        let quarter_red = render_case(
            "quarter-red-single-paint",
            "/Quarter gs 1 0.1 0 rg 0 0 64 36 re f\n",
            0.5,
            0.25,
        );
        let overlap = render_case(
            "half-blue-over-quarter-red",
            concat!(
                "/Half gs 0 0.2 1 rg 0 0 64 36 re f\n",
                "/Quarter gs 1 0.1 0 rg 0 0 64 36 re f\n"
            ),
            0.5,
            0.25,
        );
        for (round_name, round_bias) in [("floor", 0u16), ("nearest", 127u16)] {
            let mut max_delta = 0u8;
            for (index, (source, destination)) in quarter_red
                .1
                .chunks_exact(4)
                .zip(half_blue.1.chunks_exact(4))
                .enumerate()
            {
                let dst_alpha = u16::from(destination[3]);
                let source_alpha = u16::from(source[3]);
                for channel in 0..4 {
                    let src = u16::from(source[channel]);
                    let dst = u16::from(destination[channel]);
                    let attenuated = (dst * (255 - source_alpha) + round_bias) / 255;
                    let predicted = src.saturating_add(attenuated).min(255) as u8;
                    max_delta = max_delta.max(predicted.abs_diff(overlap.1[index * 4 + channel]));
                }
                let alpha_prediction =
                    source_alpha + (dst_alpha * (255 - source_alpha) + round_bias) / 255;
                max_delta = max_delta
                    .max((alpha_prediction.min(255) as u8).abs_diff(overlap.1[index * 4 + 3]));
            }
            eprintln!(
                "PDF alpha premultiplied source-over hypothesis rounding={round_name} max_vs_QuartzPremul={max_delta}"
            );
        }
        assert_eq!(opaque_blue.1[3], 255);
        assert_eq!(opaque_red.1[3], 255);
        assert_eq!(half_blue.1[3], 128);
        assert_eq!(quarter_red.1[3], 64);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; validates q/Q-restored ExtGState alpha on image XObjects"]
    fn native_pdf_extgstate_image_alpha_matches_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-extgstate-image-alpha-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let pixels = [203u8, 49, 87].repeat(8 * 8);
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
            .encode(&pixels, 8, 8, image::ExtendedColorType::Rgb8)
            .unwrap();
        let content = concat!(
            "q /Half gs 8 0 0 8 2 2 cm /Im0 Do Q\n",
            "8 0 0 8 14 2 cm /Im0 Do\n"
        );
        let source = root.join("extgstate-image-alpha.pdf");
        std::fs::write(
            &source,
            one_page_pdf_with_alpha_jpeg_xobject(content, 24, 12, &jpeg, 8, 8, 0.5),
        )
        .unwrap();
        let legacy_png = root.join("extgstate-image-alpha-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let quartz_premul =
            run_native_helper(&["artwork-premul-pixels".into(), source.display().to_string()])
                .unwrap();
        let actual = flat_pdf_vector_raster(&source).unwrap();
        assert_eq!((actual.width, actual.height), (24, 12));
        assert_eq!(actual.rgba.len(), expected.len());
        assert_eq!(quartz_premul.len(), expected.len());
        let sample = |bytes: &[u8], x: usize, y: usize| {
            let offset = (y * 24 + x) * 4;
            [
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ]
        };
        let translucent = sample(&actual.rgba, 5, 5);
        let opaque = sample(&actual.rgba, 17, 5);
        assert_eq!(translucent[3], 128);
        assert_eq!(opaque[3], 255);
        let mut max_delta = 0u8;
        let mut first = None;
        let mut premul_max = 0u8;
        for (index, (gpu, quartz)) in actual.rgba.iter().zip(&expected).enumerate() {
            let delta = gpu.abs_diff(*quartz);
            if delta > max_delta {
                max_delta = delta;
                first = Some((index / 4 % 24, index / 4 / 24, index % 4, *gpu, *quartz));
            }
            let gpu_premul = if index % 4 == 3 {
                *gpu
            } else {
                ((u16::from(*gpu) * u16::from(actual.rgba[index / 4 * 4 + 3]) + 127) / 255) as u8
            };
            premul_max = premul_max.max(gpu_premul.abs_diff(quartz_premul[index]));
        }
        assert!(
            max_delta <= 1 && premul_max <= 1,
            "PDF image ExtGState alpha parity max straight={max_delta}, max GPU-vs-Quartz premultiplied={premul_max}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; isolates image opacity quantization from sampling and coverage"]
    fn native_pdf_image_alpha_quantization_diagnostic() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-image-alpha-quantization-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let pixels = [203u8, 49, 87].repeat(8 * 8);
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
            .encode(&pixels, 8, 8, image::ExtendedColorType::Rgb8)
            .unwrap();
        let decoded = image::load_from_memory(&jpeg).unwrap().to_rgb8();
        let source = decoded.get_pixel(4, 4).0;
        let jpeg_source = root.join("constant-source.jpg");
        std::fs::write(&jpeg_source, &jpeg).unwrap();
        let imageio_metadata = run_native_helper(&[
            "pdf-jpeg-imageio-metadata".into(),
            jpeg_source.display().to_string(),
        ])
        .unwrap();
        let imageio_metadata: serde_json::Value =
            serde_json::from_slice(&imageio_metadata).unwrap();
        eprintln!("Constant JPEG ImageIO CGImage metadata/provider: {imageio_metadata}");
        let imageio_png = run_native_helper(&[
            "pdf-jpeg-imageio-png".into(),
            jpeg_source.display().to_string(),
        ])
        .unwrap();
        let imageio = image::load_from_memory(&imageio_png).unwrap().to_rgb8();
        assert_eq!(imageio.dimensions(), (8, 8));
        let imageio_source = imageio.get_pixel(4, 4).0;
        let mut imageio_source_max = 0u8;
        let mut imageio_source_first = None;
        for y in 0..8 {
            for x in 0..8 {
                let imagecrate = decoded.get_pixel(x, y).0;
                let imageio_pixel = imageio.get_pixel(x, y).0;
                for channel in 0..3 {
                    let delta = imagecrate[channel].abs_diff(imageio_pixel[channel]);
                    if delta > imageio_source_max {
                        imageio_source_max = delta;
                        imageio_source_first = Some((x, y, channel, imagecrate, imageio_pixel));
                    }
                }
            }
        }
        let mut opaque_mismatches = Vec::new();
        for opacity in [0.25, 0.5, 0.75] {
            let stem = format!("opacity-{opacity:.2}");
            let pdf = root.join(format!("{stem}.pdf"));
            let content =
                "q /Half gs 8 0 0 8 2 2 cm /Im0 Do Q\n8 0 0 8 14 2 cm /Im0 Do\n".to_string();
            std::fs::write(
                &pdf,
                one_page_pdf_with_alpha_jpeg_xobject(&content, 24, 12, &jpeg, 8, 8, opacity),
            )
            .unwrap();
            let png = root.join(format!("{stem}.png"));
            run_native_helper(&[
                "artwork".into(),
                pdf.display().to_string(),
                png.display().to_string(),
            ])
            .unwrap();
            let expected = image::open(png).unwrap().to_rgba8().into_raw();
            let quartz_premul =
                run_native_helper(&["artwork-premul-pixels".into(), pdf.display().to_string()])
                    .unwrap();
            let actual = flat_pdf_vector_raster(&pdf).unwrap();
            let sample = |bytes: &[u8], x: usize, y: usize| {
                let offset = (y * 24 + x) * 4;
                [
                    bytes[offset],
                    bytes[offset + 1],
                    bytes[offset + 2],
                    bytes[offset + 3],
                ]
            };
            let gpu = sample(&actual.rgba, 5, 5);
            let quartz = sample(&expected, 5, 5);
            let quartz_pre = sample(&quartz_premul, 5, 5);
            let gpu_pre = [
                ((u16::from(gpu[0]) * u16::from(gpu[3]) + 127) / 255) as u8,
                ((u16::from(gpu[1]) * u16::from(gpu[3]) + 127) / 255) as u8,
                ((u16::from(gpu[2]) * u16::from(gpu[3]) + 127) / 255) as u8,
                gpu[3],
            ];
            let opaque_gpu = sample(&actual.rgba, 17, 5);
            let opaque_quartz = sample(&expected, 17, 5);
            eprintln!(
                "PDF image opacity probe alpha={opacity} ImageCrate/ImageIO decoded={source:?}/{imageio_source:?} source-code max delta={imageio_source_max} at {imageio_source_first:?} translucent_gpu={gpu:?} translucent_quartz_png={quartz:?} translucent_gpu_premul={gpu_pre:?} translucent_quartz_premul={quartz_pre:?} opaque_gpu={opaque_gpu:?} opaque_quartz={opaque_quartz:?}"
            );
            assert_eq!(actual.width, 24);
            assert_eq!(actual.height, 12);
            assert_eq!(gpu[3], (opacity * 255.0).round() as u8);
            if opaque_gpu != opaque_quartz {
                opaque_mismatches.push((opacity, opaque_gpu, opaque_quartz));
            }
        }
        assert!(
            opaque_mismatches.is_empty(),
            "opaque decoded-image controls differ across opacity probes: {opaque_mismatches:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; validates a clipped affine JPEG image XObject"]
    fn native_pdf_jpeg_image_xobject_matches_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-image-xobject-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let image_width = 8;
        let image_height = 8;
        // Asymmetric rows and columns make the image-origin convention
        // observable; a solid-color XObject would not catch a vertical flip.
        let mut rgb = Vec::with_capacity((image_width * image_height * 3) as usize);
        for y in 0..image_height {
            for x in 0..image_width {
                rgb.extend_from_slice(&[
                    (x * 29 + y * 7) as u8,
                    (y * 31 + x * 3) as u8,
                    (x * 11 + y * 23 + 17) as u8,
                ]);
            }
        }
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
            .encode(
                &rgb,
                image_width,
                image_height,
                image::ExtendedColorType::Rgb8,
            )
            .unwrap();
        let source = root.join("image-xobject.pdf");
        let content = concat!(
            "0.9 0.8 0.1 rg 0 0 64 36 re f\n",
            "q 0 0 56 30 re W n\n",
            "32 0 0 24 4 6 cm\n",
            "/Im0 Do\n",
            "Q\n",
            "0 1 0 rg 26 15 4 4 re f\n"
        );
        std::fs::write(
            &source,
            one_page_pdf_with_jpeg_xobject(
                content,
                64,
                36,
                &jpeg,
                image_width,
                image_height,
                "DeviceRGB",
            ),
        )
        .unwrap();
        let legacy_png = root.join("image-xobject-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        assert_pdf_image_uses_legacy_quality_sampling(&source);
        let actual = flat_pdf_vector_raster(&source).unwrap();
        assert_eq!((actual.width, actual.height), (64, 36));
        assert_eq!(actual.rgba.len(), expected.len());
        let mut max_delta = 0u8;
        let mut first = None;
        for (index, (actual_pixel, expected_pixel)) in actual.rgba.iter().zip(&expected).enumerate()
        {
            let delta = actual_pixel.abs_diff(*expected_pixel);
            if delta > max_delta {
                max_delta = delta;
                first = Some((
                    index / 4 % 64,
                    index / 4 / 64,
                    index % 4,
                    *actual_pixel,
                    *expected_pixel,
                ));
            }
        }
        if max_delta > 1 {
            if let Some((x, y, _, _, _)) = first {
                print_pdf_image_operation_diagnostic(&source, &actual.rgba, &expected, x, y);
            }
        }
        assert!(
            max_delta <= 1,
            "PDF JPEG XObject Quartz PNG parity max={max_delta}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; validates an asymmetric DeviceGray JPEG image XObject"]
    fn native_pdf_grayscale_jpeg_image_xobject_matches_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-gray-image-xobject-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let image_width = 11;
        let image_height = 7;
        let mut gray = Vec::with_capacity((image_width * image_height) as usize);
        for y in 0..image_height {
            for x in 0..image_width {
                gray.push((x * 17 + y * 29 + 13) as u8);
            }
        }
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
            .encode(
                &gray,
                image_width,
                image_height,
                image::ExtendedColorType::L8,
            )
            .unwrap();
        let source = root.join("gray-image-xobject.pdf");
        let content = concat!(
            "0.1 0.2 0.8 rg 0 0 64 36 re f\n",
            "q 4 3 55 29 re W n\n",
            "38 0 0 26 9 4 cm\n",
            "/Im0 Do\n",
            "Q\n",
            "0 0.8 0.2 rg 5 27 5 5 re f\n"
        );
        std::fs::write(
            &source,
            one_page_pdf_with_jpeg_xobject(
                content,
                64,
                36,
                &jpeg,
                image_width,
                image_height,
                "DeviceGray",
            ),
        )
        .unwrap();
        let legacy_png = root.join("gray-image-xobject-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        assert_pdf_image_uses_legacy_quality_sampling(&source);
        let actual = flat_pdf_vector_raster(&source).unwrap();
        assert_eq!((actual.width, actual.height), (64, 36));
        assert_eq!(actual.rgba.len(), expected.len());
        let mut max_delta = 0u8;
        let mut first = None;
        for (index, (actual_pixel, expected_pixel)) in actual.rgba.iter().zip(&expected).enumerate()
        {
            let delta = actual_pixel.abs_diff(*expected_pixel);
            if delta > max_delta {
                max_delta = delta;
                first = Some((
                    index / 4 % 64,
                    index / 4 / 64,
                    index % 4,
                    *actual_pixel,
                    *expected_pixel,
                ));
            }
        }
        if max_delta > 1 {
            if let Some((x, y, _, _, _)) = first {
                print_pdf_image_operation_diagnostic(&source, &actual.rgba, &expected, x, y);
            }
        }
        assert!(
            max_delta <= 1,
            "PDF DeviceGray JPEG XObject Quartz PNG parity max={max_delta}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; isolates native RGB and Gray JPEG samples without scaling"]
    fn native_pdf_unscaled_jpeg_image_samples_match_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-unscaled-jpeg-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let width = 8;
        let height = 8;
        let content = "q 8 0 0 8 2 2 cm /Im0 Do Q\n";

        let mut rgb = Vec::with_capacity((width * height * 3) as usize);
        for y in 0..height {
            for x in 0..width {
                rgb.extend_from_slice(&[
                    (x * 29 + y * 7) as u8,
                    (y * 31 + x * 3) as u8,
                    (x * 11 + y * 23 + 17) as u8,
                ]);
            }
        }
        let mut rgb_jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut rgb_jpeg, 100)
            .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
            .unwrap();

        let mut gray = Vec::with_capacity((width * height) as usize);
        for y in 0..height {
            for x in 0..width {
                gray.push((x * 17 + y * 29 + 13) as u8);
            }
        }
        let mut gray_jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut gray_jpeg, 100)
            .encode(&gray, width, height, image::ExtendedColorType::L8)
            .unwrap();

        let mut cohort_max = 0u8;
        let mut cohort_first = None;
        for (label, color_space, jpeg) in [
            ("rgb", "DeviceRGB", rgb_jpeg.as_slice()),
            ("gray", "DeviceGray", gray_jpeg.as_slice()),
        ] {
            let codec_rgb = image::load_from_memory(jpeg).unwrap().to_rgb8();
            let codec_center = codec_rgb.get_pixel(4, 4).0;
            let jpeg_source = root.join(format!("unscaled-{label}.jpg"));
            std::fs::write(&jpeg_source, jpeg).unwrap();
            let imageio_metadata = run_native_helper(&[
                "pdf-jpeg-imageio-metadata".into(),
                jpeg_source.display().to_string(),
            ])
            .unwrap();
            let imageio_metadata: serde_json::Value =
                serde_json::from_slice(&imageio_metadata).unwrap();
            println!(
                "Unscaled {color_space} ImageIO CGImage metadata/provider: {imageio_metadata}"
            );
            let imageio_png = run_native_helper(&[
                "pdf-jpeg-imageio-png".into(),
                jpeg_source.display().to_string(),
            ])
            .unwrap();
            let imageio_rgb = image::load_from_memory(&imageio_png).unwrap().to_rgb8();
            assert_eq!(imageio_rgb.dimensions(), (width, height));
            let mut imageio_max = 0u8;
            let mut imageio_first = None;
            for y in 0..height {
                for x in 0..width {
                    let codec = codec_rgb.get_pixel(x, y).0;
                    let imageio = imageio_rgb.get_pixel(x, y).0;
                    for channel in 0..3 {
                        let delta = codec[channel].abs_diff(imageio[channel]);
                        if delta > imageio_max {
                            imageio_max = delta;
                            imageio_first = Some((x, y, channel, codec, imageio));
                        }
                    }
                }
            }
            let imageio_center = imageio_rgb.get_pixel(4, 4).0;
            let source = root.join(format!("unscaled-{label}.pdf"));
            std::fs::write(
                &source,
                one_page_pdf_with_jpeg_xobject(content, 12, 12, jpeg, width, height, color_space),
            )
            .unwrap();
            let legacy_png = root.join(format!("unscaled-{label}-legacy.png"));
            run_native_helper(&[
                "artwork".into(),
                source.display().to_string(),
                legacy_png.display().to_string(),
            ])
            .unwrap();
            let quartz_premul =
                run_native_helper(&["artwork-premul-pixels".into(), source.display().to_string()])
                    .unwrap();
            let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
            let actual = flat_pdf_vector_raster(&source).unwrap();
            assert_eq!((actual.width, actual.height), (12, 12));
            assert_eq!(actual.rgba.len(), expected.len());
            assert_eq!(quartz_premul.len(), expected.len());
            let mut profile_max = 0u8;
            let mut profile_first = None;
            let mut interior_max = 0u8;
            let mut interior_first = None;
            for (index, (actual_pixel, expected_pixel)) in
                actual.rgba.iter().zip(&expected).enumerate()
            {
                let delta = actual_pixel.abs_diff(*expected_pixel);
                let x = index / 4 % 12;
                let y = index / 4 / 12;
                if delta > profile_max {
                    profile_max = delta;
                    profile_first = Some((x, y, index % 4, *actual_pixel, *expected_pixel));
                }
                if (3..9).contains(&x) && (3..9).contains(&y) && delta > interior_max {
                    interior_max = delta;
                    interior_first = Some((x, y, index % 4, *actual_pixel, *expected_pixel));
                }
                if delta > cohort_max {
                    cohort_max = delta;
                    cohort_first = Some((label, x, y, index % 4, *actual_pixel, *expected_pixel));
                }
            }
            let sample = |bytes: &[u8], x: usize, y: usize| {
                let offset = (y * 12 + x) * 4;
                [
                    bytes[offset],
                    bytes[offset + 1],
                    bytes[offset + 2],
                    bytes[offset + 3],
                ]
            };
            println!(
                "Unscaled {color_space} JPEG: imagecrate/ImageIO decoded center={codec_center:?}/{imageio_center:?}, source-code max delta={imageio_max} at {imageio_first:?}, PDF-render max={profile_max} at {profile_first:?}, interior max={interior_max} at {interior_first:?}, corner (2,2) GPU/QuartzPremul/PNG={:?}/{:?}/{:?}, interior (5,5) GPU/QuartzPremul/PNG={:?}/{:?}/{:?}",
                sample(&actual.rgba, 2, 2),
                sample(&quartz_premul, 2, 2),
                sample(&expected, 2, 2),
                sample(&actual.rgba, 5, 5),
                sample(&quartz_premul, 5, 5),
                sample(&expected, 5, 5),
            );
        }
        assert!(
            cohort_max <= 1,
            "unscaled RGB/Gray JPEG XObject strict parity max={cohort_max}, first={cohort_first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; diagnoses DeviceGray JPEG transfer independently of scaling"]
    fn native_pdf_devicegray_jpeg_transfer_diagnostic() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-gray-transfer-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let width = 8;
        let height = 8;
        let content = "q 8 0 0 8 2 2 cm /Im0 Do Q\n";
        let mut comparisons = Vec::new();
        let mut max_delta = 0u8;
        let mut first = None;
        for source_gray in [24u8, 64, 128, 192, 232] {
            let gray = vec![source_gray; (width * height) as usize];
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
                .encode(&gray, width, height, image::ExtendedColorType::L8)
                .unwrap();
            let decoded_gray = image::load_from_memory(&jpeg).unwrap().to_luma8();
            let codec_sample = decoded_gray.get_pixel(4, 4)[0];
            let source = root.join(format!("gray-{source_gray}.pdf"));
            std::fs::write(
                &source,
                one_page_pdf_with_jpeg_xobject(content, 12, 12, &jpeg, width, height, "DeviceGray"),
            )
            .unwrap();
            let legacy_png = root.join(format!("gray-{source_gray}-legacy.png"));
            run_native_helper(&[
                "artwork".into(),
                source.display().to_string(),
                legacy_png.display().to_string(),
            ])
            .unwrap();
            let raw_quartz =
                run_native_helper(&["artwork-premul-pixels".into(), source.display().to_string()])
                    .unwrap();
            let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
            let actual = flat_pdf_vector_raster(&source).unwrap();
            assert_eq!(actual.rgba.len(), expected.len());
            assert_eq!(raw_quartz.len(), expected.len());
            for (index, (actual_pixel, expected_pixel)) in
                actual.rgba.iter().zip(&expected).enumerate()
            {
                let delta = actual_pixel.abs_diff(*expected_pixel);
                if delta > max_delta {
                    max_delta = delta;
                    first = Some((
                        source_gray,
                        index / 4 % 12,
                        index / 4 / 12,
                        index % 4,
                        *actual_pixel,
                        *expected_pixel,
                    ));
                }
            }
            let sample_index = (5 * 12 + 5) * 4;
            comparisons.push((
                source_gray,
                codec_sample,
                [
                    raw_quartz[sample_index],
                    raw_quartz[sample_index + 1],
                    raw_quartz[sample_index + 2],
                    raw_quartz[sample_index + 3],
                ],
                [
                    expected[sample_index],
                    expected[sample_index + 1],
                    expected[sample_index + 2],
                    expected[sample_index + 3],
                ],
                [
                    actual.rgba[sample_index],
                    actual.rgba[sample_index + 1],
                    actual.rgba[sample_index + 2],
                    actual.rgba[sample_index + 3],
                ],
            ));
        }
        println!(
            "DeviceGray JPEG transfer samples (source L8, codec L8, Quartz premul RGBA, PNG RGBA, GPU RGBA): {comparisons:?}"
        );
        assert!(
            max_delta <= 1,
            "DeviceGray JPEG transfer strict parity max={max_delta}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; validates a transformed clipped Form XObject"]
    fn native_pdf_form_xobject_matches_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-form-xobject-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("form-xobject.pdf");
        let page_content = concat!(
            "0.9 0.8 0.1 rg 0 0 64 36 re f\n",
            "q 0 0 16 14 re W n\n",
            "1 0 0 1 16 6 cm /Fm0 Do\n",
            "Q\n",
            "0 0 1 rg 22 12 4 4 re f\n"
        );
        let form_content = concat!("0 0 1 rg 0 0 20 18 re f\n", "1 1 0 rg 4 4 8 8 re f\n");
        std::fs::write(
            &source,
            one_page_pdf_with_form_xobject(page_content, form_content, 64, 36),
        )
        .unwrap();
        let legacy_png = root.join("form-xobject-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let actual = flat_pdf_vector_raster(&source).unwrap();
        assert_eq!((actual.width, actual.height), (64, 36));
        assert_eq!(actual.rgba.len(), expected.len());
        let mut max_delta = 0u8;
        let mut first = None;
        for (index, (actual_pixel, expected_pixel)) in actual.rgba.iter().zip(&expected).enumerate()
        {
            let delta = actual_pixel.abs_diff(*expected_pixel);
            if delta > max_delta {
                max_delta = delta;
                first = Some((
                    index / 4 % 64,
                    index / 4 / 64,
                    index % 4,
                    *actual_pixel,
                    *expected_pixel,
                ));
            }
        }
        assert!(
            max_delta <= 1,
            "PDF Form XObject Quartz PNG parity max={max_delta}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pdf_vector_svg_preserves_compound_fill_stroke_and_clip_attributes() {
        let artwork = FlatPdfArtwork {
            width: 3840,
            height: 2160,
            image_payload_version: None,
            image_payload_bytes: None,
            image_payload_data: Arc::from([]),
            images: vec![],
            axial_shadings: vec![],
            paint_order: vec![],
            paths: vec![FlatPdfPath {
                d: "M 2 2 L 30 2 L 30 30 Z M 8 8 L 8 24 L 24 24 Z".into(),
                stroke_d: Some("M 2 2 L 30 2 L 30 30 Z M 8 8 L 8 24 L 24 24 Z".into()),
                stroke_transform: Some([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
                fill_color: Some([0.25, 0.5, 0.75, 1.0]),
                fill_rule: "evenodd".into(),
                stroke: Some(FlatPdfStroke {
                    color: [1.0, 0.0, 0.0, 1.0],
                    width: 0.0,
                    hairline: true,
                    cap: "round".into(),
                    join: "bevel".into(),
                    miter_limit: 4.0,
                    dash: vec![3.0, 1.5],
                    dash_phase: 0.5,
                }),
                clips: vec![FlatPdfClip {
                    d: "M 0 0 L 40 0 L 40 36 L 0 36 Z".into(),
                    rule: "nonzero".into(),
                }],
            }],
        };
        let (svg, sidecar) = flat_pdf_vector_svg_with_paints(artwork).unwrap();
        let svg = String::from_utf8(svg).unwrap();
        assert!(svg.contains("id=\"pdf-path-0-fill\""));
        assert!(svg.contains("id=\"pdf-path-0-stroke\""));
        assert_eq!(sidecar.paints.len(), 2);
        assert_eq!(sidecar.paints[0].id, "pdf-path-0-fill");
        assert_eq!(sidecar.paints[0].kind, crate::gpu_svg::PdfPaintKind::Fill);
        assert_eq!(sidecar.paints[0].rgba, [0.25, 0.5, 0.75, 1.0]);
        assert_eq!(sidecar.paints[1].id, "pdf-path-0-stroke");
        assert_eq!(sidecar.paints[1].kind, crate::gpu_svg::PdfPaintKind::Stroke);
        assert_eq!(sidecar.paints[1].rgba, [1.0, 0.0, 0.0, 1.0]);
        assert!(svg.contains("fill-rule=\"evenodd\""));
        assert!(svg.contains("clip-rule=\"nonzero\""));
        assert!(svg.contains("stroke-linecap=\"round\""));
        assert!(svg.contains("stroke-linejoin=\"bevel\""));
        assert!(svg.contains("stroke-width=\"2.00000000000000000\""));
        assert!(svg.contains("stroke-dasharray=\"3.00000000000000000 1.50000000000000000\""));
        assert!(svg.contains("stroke-dashoffset=\"0.50000000000000000\""));
    }

    #[test]
    fn pdf_float_paint_sidecar_omits_fully_transparent_pruned_paints() {
        let artwork = FlatPdfArtwork {
            width: 8,
            height: 8,
            image_payload_version: None,
            image_payload_bytes: None,
            image_payload_data: Arc::from([]),
            images: vec![],
            axial_shadings: vec![],
            paint_order: vec![],
            paths: vec![FlatPdfPath {
                d: "M 0 0 L 8 0 L 8 8 Z".into(),
                stroke_d: None,
                stroke_transform: None,
                fill_color: Some([0.1, 0.2, 0.8, 0.0]),
                fill_rule: "nonzero".into(),
                stroke: None,
                clips: vec![],
            }],
        };
        let (svg, sidecar) = flat_pdf_vector_svg_with_paints(artwork).unwrap();
        let svg = String::from_utf8(svg).unwrap();
        assert!(svg.contains("id=\"pdf-path-0-fill\""));
        assert!(sidecar.paints.is_empty());
    }

    #[test]
    fn pdf_image_sidecar_omits_fully_transparent_pruned_images() {
        let artwork = FlatPdfArtwork {
            width: 8,
            height: 8,
            image_payload_version: None,
            image_payload_bytes: None,
            image_payload_data: Arc::from([]),
            paths: vec![],
            axial_shadings: vec![],
            paint_order: vec![],
            images: vec![FlatPdfImage {
                href: Some("data:image/jpeg;base64,/9j/".into()),
                raw_samples: None,
                sample_width: None,
                sample_height: None,
                raw_payload_offset: None,
                raw_payload_length: None,
                raw_row_bytes: None,
                raw_pixel_format: None,
                raw_pixels: None,
                pdf_color_space: FlatPdfImageColorSpace::DeviceRGB,
                opacity: 0.0,
                transform: [8.0, 0.0, 0.0, 8.0, 0.0, 0.0],
                interpolate: false,
                clips: vec![],
            }],
        };
        let (svg, sidecar) = flat_pdf_vector_svg_with_paints(artwork).unwrap();
        let svg = String::from_utf8(svg).unwrap();
        assert!(svg.contains("id=\"pdf-image-0\""));
        assert!(svg.contains("opacity=\"0.00000000000000000\""));
        assert!(sidecar.images.is_empty());
    }

    #[test]
    fn pdf_gpu_image_opacity_is_applied_once_by_the_typed_sidecar() {
        let json = br#"{"width":8,"height":8,"paths":[],"images":[{"href":"data:image/jpeg;base64,/9j/","pdfColorSpace":"DeviceRGB","opacity":0.5,"transform":[8.0,0.0,0.0,8.0,0.0,0.0],"interpolate":false,"clips":[]}] }"#;
        let artwork: FlatPdfArtwork = serde_json::from_slice(json).unwrap();
        let (gpu_svg, sidecar) = flat_pdf_vector_svg_for_gpu(artwork).unwrap();
        let gpu_svg = String::from_utf8(gpu_svg).unwrap();
        assert!(gpu_svg.contains("id=\"pdf-image-0\""));
        assert!(gpu_svg.contains("opacity=\"1.00000000000000000\""));
        assert_eq!(sidecar.images.len(), 1);
        assert_eq!(sidecar.images[0].opacity, 0.5);

        let artwork: FlatPdfArtwork = serde_json::from_slice(json).unwrap();
        let reference_svg = String::from_utf8(flat_pdf_vector_svg(artwork).unwrap()).unwrap();
        assert!(reference_svg.contains("opacity=\"0.50000000000000000\""));
    }

    #[test]
    fn pdf_vector_svg_keeps_nonuniform_stroke_transform_in_paint_space() {
        let artwork = FlatPdfArtwork {
            width: 64,
            height: 36,
            image_payload_version: None,
            image_payload_bytes: None,
            image_payload_data: Arc::from([]),
            images: vec![],
            axial_shadings: vec![],
            paint_order: vec![],
            paths: vec![FlatPdfPath {
                d: "M 9 11 L 31 17".into(),
                stroke_d: Some("M 2 3 L 18 7".into()),
                stroke_transform: Some([2.0, 0.5, -0.25, 3.0, 4.0, 5.0]),
                fill_color: None,
                fill_rule: "nonzero".into(),
                stroke: Some(FlatPdfStroke {
                    color: [0.0, 0.0, 1.0, 1.0],
                    width: 2.0,
                    hairline: false,
                    cap: "round".into(),
                    join: "bevel".into(),
                    miter_limit: 4.0,
                    dash: vec![],
                    dash_phase: 0.0,
                }),
                clips: vec![FlatPdfClip {
                    d: "M 0 0 L 64 0 L 64 36 L 0 36 Z".into(),
                    rule: "nonzero".into(),
                }],
            }],
        };
        let svg = String::from_utf8(flat_pdf_vector_svg(artwork).unwrap()).unwrap();
        assert!(svg.contains("<g transform=\"matrix(2.00000000000000000 0.50000000000000000 -0.25000000000000000 3.00000000000000000 4.00000000000000000 5.00000000000000000)\">"));
        let stroke_path = svg
            .split("<path ")
            .filter_map(|element| element.split_once('>').map(|(attributes, _)| attributes))
            .find(|attributes| attributes.contains("id=\"pdf-path-0-stroke\""))
            .expect("stable stroke paint node");
        assert!(stroke_path.contains("d=\"M 2 3 L 18 7\""));
        assert!(stroke_path.contains("fill=\"none\""));
        assert!(stroke_path
            .contains("stroke=\"rgb(0.000000000000%,0.000000000000%,100.000000000000%)\""));
        assert!(stroke_path.contains("stroke-width=\"2.00000000000000000\""));
        assert!(stroke_path.contains("stroke-linecap=\"round\""));
        assert!(stroke_path.contains("stroke-linejoin=\"bevel\""));
        assert!(stroke_path.contains("stroke-miterlimit=\"4.00000000000000000\""));
    }

    #[test]
    fn pdf_vector_helper_json_uses_the_swift_camel_case_schema() {
        let json = br#"{"width":64,"height":36,"paths":[{"d":"M 0 0 L 4 0 Z","fillColor":[1.0,0.0,0.0,1.0],"fillRule":"evenodd","stroke":{"color":[0.0,0.0,1.0,1.0],"width":1.0,"hairline":false,"cap":"butt","join":"miter","miterLimit":10.0,"dash":[],"dashPhase":0.0},"clips":[{"d":"M 0 0 L 4 0 Z","rule":"nonzero"}]}]}"#;
        let artwork: FlatPdfArtwork = serde_json::from_slice(json).unwrap();
        assert_eq!(artwork.paths[0].fill_rule, "evenodd");
        assert_eq!(artwork.paths[0].stroke.as_ref().unwrap().miter_limit, 10.0);
        assert_eq!(artwork.paths[0].clips[0].rule, "nonzero");
    }

    #[test]
    fn pdf_image_color_space_metadata_is_typed_and_legacy_json_defaults_to_rgb() {
        let json = br#"{"width":12,"height":12,"paths":[],"images":[{"href":"data:image/jpeg;base64,/9j/","pdfColorSpace":"DeviceGray","transform":[8.0,0.0,0.0,8.0,2.0,2.0],"interpolate":false,"clips":[]}]}"#;
        let artwork: FlatPdfArtwork = serde_json::from_slice(json).unwrap();
        assert!(matches!(
            artwork.images[0].pdf_color_space,
            FlatPdfImageColorSpace::DeviceGray
        ));
        assert_eq!(artwork.images[0].opacity, 1.0);
        let (svg, sidecar) = flat_pdf_vector_svg_with_paints(artwork).unwrap();
        let svg = String::from_utf8(svg).unwrap();
        assert!(svg.contains("id=\"pdf-image-0\""));
        assert!(svg.contains("data-pdf-color-space=\"DeviceGray\""));
        assert!(svg.contains("opacity=\"1.00000000000000000\""));
        assert_eq!(sidecar.images.len(), 1);
        assert_eq!(sidecar.images[0].id, "pdf-image-0");
        assert_eq!(sidecar.images[0].opacity, 1.0);
        assert!(matches!(
            sidecar.images[0].color_space,
            crate::gpu_svg::PdfImageColorSpace::DeviceGray
        ));

        let legacy_json = br#"{"width":12,"height":12,"paths":[],"images":[{"href":"data:image/jpeg;base64,/9j/","transform":[8.0,0.0,0.0,8.0,2.0,2.0],"interpolate":false,"clips":[] }]}"#;
        let legacy: FlatPdfArtwork = serde_json::from_slice(legacy_json).unwrap();
        assert!(matches!(
            legacy.images[0].pdf_color_space,
            FlatPdfImageColorSpace::DeviceRGB
        ));
        assert_eq!(legacy.images[0].opacity, 1.0);
    }

    #[test]
    fn pdf_raw_image_payload_fields_must_be_normalized_as_one_typed_payload() {
        let raw_only = br#"{"width":2,"height":2,"paths":[],"images":[{"href":null,"rawSamples":"AQID","sampleWidth":1,"sampleHeight":1,"pdfColorSpace":"DeviceRGB","transform":[1.0,0.0,0.0,1.0,0.0,0.0],"interpolate":false,"clips":[]}] }"#;
        let raw: FlatPdfArtwork = serde_json::from_slice(raw_only).unwrap();
        assert!(flat_pdf_vector_svg(raw).is_err());

        let mixed = br#"{"width":2,"height":2,"paths":[],"images":[{"href":"data:image/jpeg;base64,/9j/","rawSamples":"AQID","sampleWidth":1,"sampleHeight":1,"pdfColorSpace":"DeviceRGB","transform":[1.0,0.0,0.0,1.0,0.0,0.0],"interpolate":false,"clips":[]}] }"#;
        let mixed: FlatPdfArtwork = serde_json::from_slice(mixed).unwrap();
        assert!(flat_pdf_vector_svg(mixed).is_err());

        let missing = br#"{"width":2,"height":2,"paths":[],"images":[{"href":null,"pdfColorSpace":"DeviceRGB","transform":[1.0,0.0,0.0,1.0,0.0,0.0],"interpolate":false,"clips":[]}] }"#;
        let missing: FlatPdfArtwork = serde_json::from_slice(missing).unwrap();
        assert!(flat_pdf_vector_svg(missing).is_err());
    }

    #[test]
    fn pdf_imageio_payload_validates_layout_ranges_and_preserves_provider_bytes() {
        fn artwork(
            format: &str,
            color_space: &str,
            row_bytes: u32,
            bytes: &[u8],
        ) -> FlatPdfArtwork {
            let json = format!(
                r#"{{"width":2,"height":2,"paths":[],"images":[{{"href":"data:image/jpeg;base64,/9j/","sampleWidth":2,"sampleHeight":2,"rawPayloadOffset":18,"rawPayloadLength":{},"rawRowBytes":{},"rawPixelFormat":"{}","pdfColorSpace":"{}","transform":[2.0,0.0,0.0,2.0,0.0,0.0],"interpolate":false,"clips":[]}}],"imagePayloadVersion":1,"imagePayloadBytes":{}}}"#,
                bytes.len(),
                row_bytes,
                format,
                color_space,
                bytes.len()
            );
            let mut artwork: FlatPdfArtwork = serde_json::from_str(&json).unwrap();
            let mut payload = Vec::from(&b"AFPDF1"[..]);
            payload.extend_from_slice(&1u32.to_be_bytes());
            payload.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
            payload.extend_from_slice(bytes);
            artwork.image_payload_data = Arc::from(payload);
            artwork
        }

        let rgbx = [
            202, 49, 87, 255, 203, 50, 88, 0, 204, 51, 89, 11, 205, 52, 90, 99,
        ];
        let mut rgbx_art = artwork("Rgbx8", "DeviceRGB", 8, &rgbx);
        decode_pdf_image_payload(&mut rgbx_art).unwrap();
        let raw = rgbx_art.images[0].raw_pixels.as_ref().unwrap();
        assert_eq!((raw.width, raw.height, raw.row_bytes), (2, 2, 8));
        assert_eq!(raw.format, "Rgbx8");
        assert_eq!(&*raw.bytes, &rgbx);
        assert_eq!(rgbx_art.image_payload_data.len(), 0);
        let (_, sidecar) = flat_pdf_vector_svg_with_paints_profile(rgbx_art, true).unwrap();
        let gpu_raw = sidecar.images[0].raw_pixels.as_ref().unwrap();
        assert_eq!(gpu_raw.format, crate::gpu_svg::PdfImagePixelFormat::Rgbx8);
        assert_eq!(
            gpu_raw.alpha_mode,
            crate::gpu_svg::PdfImageAlphaMode::Opaque
        );
        assert_eq!(gpu_raw.row_bytes, 8);
        assert_eq!(&*gpu_raw.bytes, &rgbx);

        let gray = [13, 30, 47, 64, 81, 98, 116, 132];
        let mut gray_art = artwork("Gray8", "DeviceGray", 4, &gray);
        decode_pdf_image_payload(&mut gray_art).unwrap();
        let raw = gray_art.images[0].raw_pixels.as_ref().unwrap();
        assert_eq!((raw.width, raw.height, raw.row_bytes), (2, 2, 4));
        assert_eq!(&*raw.bytes, &gray);
        let (_, sidecar) = flat_pdf_vector_svg_with_paints_profile(gray_art, true).unwrap();
        let gpu_raw = sidecar.images[0].raw_pixels.as_ref().unwrap();
        assert_eq!(gpu_raw.format, crate::gpu_svg::PdfImagePixelFormat::Gray8);
        assert_eq!(
            gpu_raw.alpha_mode,
            crate::gpu_svg::PdfImageAlphaMode::Opaque
        );
        assert_eq!(&*gpu_raw.bytes, &gray);

        let mut truncated = artwork("Rgbx8", "DeviceRGB", 8, &rgbx);
        truncated.image_payload_data = Arc::from(&truncated.image_payload_data[..25]);
        assert!(decode_pdf_image_payload(&mut truncated).is_err());

        let mut bad_stride = artwork("Gray8", "DeviceGray", 1, &[13, 30]);
        assert!(decode_pdf_image_payload(&mut bad_stride).is_err());

        let mut wrong_color = artwork("Gray8", "DeviceRGB", 4, &gray);
        assert!(decode_pdf_image_payload(&mut wrong_color).is_err());

        let mut trailing = artwork("Rgbx8", "DeviceRGB", 8, &rgbx);
        let mut data = trailing.image_payload_data.to_vec();
        data.push(0);
        trailing.image_payload_data = Arc::from(data);
        assert!(decode_pdf_image_payload(&mut trailing).is_err());

        let mut overlapping = artwork("Rgbx8", "DeviceRGB", 8, &rgbx);
        overlapping.images[0].raw_payload_offset = Some(19);
        assert!(decode_pdf_image_payload(&mut overlapping).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn pdf_image_payload_directory_is_private() {
        use std::os::unix::fs::PermissionsExt;

        let path = std::env::temp_dir().join(format!(
            "afs-pdf-private-payload-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        create_private_pdf_payload_dir(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        std::fs::remove_dir(&path).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn pdf_image_payload_reader_rejects_symlinks() {
        let root = std::env::temp_dir().join(format!(
            "afs-pdf-payload-symlink-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        create_private_pdf_payload_dir(&root).unwrap();
        let target = root.join("target");
        let link = root.join("payload");
        std::fs::write(&target, b"bounded provider bytes").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(read_private_pdf_payload(&link, 128).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pdf_flate_rgb_sample_transport_and_png_wrapper_preserve_exact_codes() {
        let samples = [0, 1, 2, 127, 128, 129, 253, 254, 255, 19, 83, 241];
        let encoded = encode_pdf_base64(&samples);
        let decoded = decode_pdf_base64(&encoded, samples.len()).unwrap();
        assert_eq!(decoded, samples);
        let png = encode_pdf_rgb8_png(2, 2, &decoded).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().color_type, png::ColorType::Rgb);
        assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
        let mut output = vec![0; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut output).unwrap();
        assert_eq!((frame.width, frame.height), (2, 2));
        assert_eq!(frame.buffer_size(), samples.len());
        assert_eq!(output, samples);

        assert!(decode_pdf_base64("AA=A", 3).is_err());
        assert!(decode_pdf_base64("////", 2).is_err());
        assert!(decode_pdf_base64("AB==", 1).is_err());
        assert!(decode_pdf_base64("AAB=", 2).is_err());
        assert_eq!(
            decode_pdf_base64(&encode_pdf_base64(&[0xf0]), 1).unwrap(),
            [0xf0]
        );
        assert_eq!(
            decode_pdf_base64(&encode_pdf_base64(&[0xf0, 0x0d]), 2).unwrap(),
            [0xf0, 0x0d]
        );
        assert_eq!(
            decode_pdf_base64(&encode_pdf_base64(&[0xf0, 0x0d, 0x80]), 3).unwrap(),
            [0xf0, 0x0d, 0x80]
        );
        assert!(encode_pdf_rgb8_png(2, 2, &samples[..11]).is_err());
        assert!(encode_pdf_rgb8_png(u32::MAX, 1, &[]).is_err());
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; checks scaled zero-width hairline"]
    fn native_pdf_scaled_hairline_matches_quartz_device_pixel() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-hairline-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("hairline.pdf");
        let stream = "0.1 0.2 0.8 RG 0 w 80 100 m 3760 100 l S\n";
        std::fs::write(&source, one_page_pdf_sized(stream, 3840, 2160)).unwrap();
        let legacy_png = root.join("hairline-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let resvg = resvg_pdf_candidate(&source, &root);
        let actual = flat_pdf_vector_raster(&source).unwrap();
        assert_eq!((actual.width, actual.height), (1920, 1080));
        assert_eq!((resvg.width, resvg.height), (actual.width, actual.height));
        let quartz_premul =
            run_native_helper(&["artwork-premul-pixels".into(), source.display().to_string()])
                .unwrap();
        assert_eq!(quartz_premul.len(), actual.rgba.len());
        assert_eq!(expected.len(), actual.rgba.len());
        print_rgba_neighborhood(
            "hairline-center-40-1029",
            &actual.rgba,
            &expected,
            1920,
            1080,
            40,
            1029,
        );
        print_rgba_neighborhood(
            "hairline-resvg-center-40-1029",
            &resvg.rgba,
            &expected,
            1920,
            1080,
            40,
            1029,
        );
        print_premul_comparison(PremulComparison {
            label: "hairline-center-40-1029",
            gpu: &actual.rgba,
            resvg: &resvg.rgba,
            quartz_png: &expected,
            quartz_context: &quartz_premul,
            extent: [1920, 1080],
            center: [40, 1029],
        });
        let mut max_delta = 0u8;
        let mut first = None;
        for (index, (actual, expected)) in actual.rgba.iter().zip(&expected).enumerate() {
            let delta = actual.abs_diff(*expected);
            if delta > max_delta {
                max_delta = delta;
                first = Some((
                    index / 4 % 1920,
                    index / 4 / 1920,
                    index % 4,
                    *actual,
                    *expected,
                ));
            }
        }
        assert!(
            max_delta <= 1,
            "scaled Quartz hairline parity max={max_delta}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; reports PDF paint quantization candidates"]
    fn native_pdf_paint_quantization_swatches_report() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-paint-swatches-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("paint-swatches.pdf");
        let stream = concat!(
            "0.1 0.2 0.8 rg 2 2 10 8 re f\n",
            "0.09996078431372549 0.2 0.8 rg 14 2 8 8 re f\n",
            "0.1 0.2 0.8 rg 23.25 2.25 8 8 re f\n",
            "0.10003921568627451 0.2 0.8 rg 35 2 8 8 re f\n",
            "0.1 0.2 0.8 rg 47.25 2.25 10 8 re f\n"
        );
        std::fs::write(&source, one_page_pdf(stream)).unwrap();
        let legacy_png = root.join("paint-swatches-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let quartz_premul =
            run_native_helper(&["artwork-premul-pixels".into(), source.display().to_string()])
                .unwrap();
        let resvg = resvg_pdf_candidate(&source, &root);
        let actual = flat_pdf_vector_raster(&source).unwrap();
        assert_eq!((actual.width, actual.height), (64, 36));
        assert_eq!(expected.len(), actual.rgba.len());
        assert_eq!(quartz_premul.len(), expected.len());
        let samples = [
            ("opaque-base", 6usize, 29usize, [0.1, 0.2, 0.8]),
            (
                "below-red-byte-half",
                18,
                29,
                [0.09996078431372549, 0.2, 0.8],
            ),
            ("fractional-left", 23, 27, [0.1, 0.2, 0.8]),
            (
                "above-red-byte-half",
                39,
                29,
                [0.10003921568627451, 0.2, 0.8],
            ),
            ("fractional-top-left", 47, 26, [0.1, 0.2, 0.8]),
        ];
        for (label, x, y, color) in samples {
            let offset = (y * 64 + x) * 4;
            let q = &quartz_premul[offset..offset + 4];
            eprintln!(
                "PDF paint sample {label} at ({x},{y}) Quartz-premul={q:?} PNG={:?} GPU={:?} Resvg={:?}",
                &expected[offset..offset + 4],
                &actual.rgba[offset..offset + 4],
                &resvg.rgba[offset..offset + 4],
            );
            print_pdf_paint_rounding_candidates(label, color, q[3]);
        }
        print_premul_comparison(PremulComparison {
            label: "paint-swatches-fractional-left",
            gpu: &actual.rgba,
            resvg: &resvg.rgba,
            quartz_png: &expected,
            quartz_context: &quartz_premul,
            extent: [64, 36],
            center: [23, 27],
        });
        print_premul_comparison(PremulComparison {
            label: "paint-swatches-fractional-top-left",
            gpu: &actual.rgba,
            resvg: &resvg.rgba,
            quartz_png: &expected,
            quartz_context: &quartz_premul,
            extent: [64, 36],
            center: [47, 26],
        });
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; compares compound/clipped strokes bytewise"]
    fn native_pdf_compound_clipped_stroke_matches_quartz_png_oracle() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-compound-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("compound.pdf");
        let stream = concat!(
            "q 2 1 1 2 4 2 cm\n",
            "0 0 12 12 re 3 3 6 6 re W* n\n",
            "0 0.7 0.2 rg\n",
            "0 0 m 16 0 l 16 16 l 0 16 l h f*\n",
            "Q\n",
            "q 1 0 0 1 2 1 cm\n",
            "0 0 40 34 re W n\n",
            "0.8 0.5 0.1 rg\n",
            "0 0 1 RG 2 w 1 J 2 j 4 M [5 2] 1 d\n",
            "1 1 m 48 1 l 48 30 l 1 30 l B*\n",
            "Q\n"
        );
        std::fs::write(&source, one_page_pdf(stream)).unwrap();
        let legacy_png = root.join("compound-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let resvg = resvg_pdf_candidate(&source, &root);
        let actual = flat_pdf_vector_raster(&source).unwrap();
        assert_eq!((actual.width, actual.height), (64, 36));
        assert_eq!((resvg.width, resvg.height), (actual.width, actual.height));
        assert_eq!(expected.len(), 64 * 36 * 4);
        let quartz_premul =
            run_native_helper(&["artwork-premul-pixels".into(), source.display().to_string()])
                .unwrap();
        assert_eq!(quartz_premul.len(), expected.len());
        print_rgba_neighborhood("compound-center-8-4", &actual.rgba, &expected, 64, 36, 8, 4);
        print_rgba_neighborhood(
            "compound-resvg-center-8-4",
            &resvg.rgba,
            &expected,
            64,
            36,
            8,
            4,
        );
        print_premul_comparison(PremulComparison {
            label: "compound-center-8-4",
            gpu: &actual.rgba,
            resvg: &resvg.rgba,
            quartz_png: &expected,
            quartz_context: &quartz_premul,
            extent: [64, 36],
            center: [8, 4],
        });
        let width = actual.width as usize;
        let mut max_delta = 0u8;
        let mut first = None;
        for (index, (actual, expected)) in actual.rgba.iter().zip(&expected).enumerate() {
            let delta = actual.abs_diff(*expected);
            if delta > max_delta {
                max_delta = delta;
                first = Some((
                    index / 4 % width,
                    index / 4 / width,
                    index % 4,
                    *actual,
                    *expected,
                ));
            }
        }
        assert!(
            max_delta <= 1,
            "Quartz PDF PNG parity max={max_delta}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; checks nonuniform/sheared stroke transform"]
    fn native_pdf_nonuniform_sheared_stroke_matches_quartz_png_oracle() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-sheared-stroke-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("sheared-stroke.pdf");
        let stream = concat!(
            "q 1.5 0.5 0.25 2 4 1 cm\n",
            "0.1 0.2 0.8 RG 2 w 1 J 2 j 4 M\n",
            "4 4 m 24 12 l 30 26 l S\n",
            "Q\n"
        );
        std::fs::write(&source, one_page_pdf(stream)).unwrap();
        let legacy_png = root.join("sheared-stroke-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let quartz_premul =
            run_native_helper(&["artwork-premul-pixels".into(), source.display().to_string()])
                .unwrap();
        let actual = flat_pdf_vector_raster(&source).unwrap();
        let resvg = resvg_pdf_candidate(&source, &root);
        let outline_path = root.join("sheared-outline-quartz.rgba");
        run_native_helper(&[
            "vector-artwork-gpu-outline-raster".into(),
            source.display().to_string(),
            outline_path.display().to_string(),
        ])
        .unwrap();
        let outline_quartz = std::fs::read(&outline_path).unwrap();
        assert_eq!((actual.width, actual.height), (64, 36));
        assert_eq!(actual.rgba.len(), expected.len());
        assert_eq!(quartz_premul.len(), expected.len());
        assert_eq!(outline_quartz.len(), expected.len());
        print_rgba_neighborhood(
            "sheared-stroke-39-4",
            &actual.rgba,
            &expected,
            64,
            36,
            39,
            4,
        );
        print_rgba_neighborhood("sheared-resvg-39-4", &resvg.rgba, &expected, 64, 36, 39, 4);
        print_raw_rgba_neighborhood(
            "sheared-quartz-filled-emitted-outline-39-4",
            &outline_quartz,
            &quartz_premul,
            64,
            36,
            39,
            4,
        );
        let outline_max = outline_quartz
            .iter()
            .zip(&quartz_premul)
            .map(|(outline, expected)| outline.abs_diff(*expected))
            .max()
            .unwrap_or(0);
        eprintln!(
            "Quartz fill of emitted CoreGraphics outline vs original Quartz premultiplied bytes max delta={outline_max}"
        );
        let mut max_delta = 0u8;
        let mut first = None;
        let mut max_alpha_delta = 0u8;
        let mut max_premultiplied_delta = 0u8;
        let actual_pixels = &actual.rgba;
        let expected_pixels = &expected;
        for (index, (actual, expected)) in actual_pixels.iter().zip(expected_pixels).enumerate() {
            let delta = actual.abs_diff(*expected);
            if delta > max_delta {
                max_delta = delta;
                first = Some((
                    index / 4 % 64,
                    index / 4 / 64,
                    index % 4,
                    *actual,
                    *expected,
                ));
            }
            if index % 4 == 3 {
                max_alpha_delta = max_alpha_delta.max(delta);
                let pixel_start = index - 3;
                for channel in 0..3 {
                    let actual_alpha = u16::from(actual_pixels[pixel_start + 3]);
                    let actual_premultiplied =
                        (u16::from(actual_pixels[pixel_start + channel]) * actual_alpha + 127)
                            / 255;
                    let expected_premultiplied = u16::from(quartz_premul[pixel_start + channel]);
                    max_premultiplied_delta = max_premultiplied_delta
                        .max(actual_premultiplied.abs_diff(expected_premultiplied) as u8);
                }
            }
        }
        eprintln!(
            "sheared Quartz stroke diagnostics max_straight_rgba={max_delta}, max_alpha={max_alpha_delta}, max_premultiplied_rgba={max_premultiplied_delta}"
        );
        assert!(
            max_delta <= 1,
            "nonuniform/sheared Quartz stroke parity max={max_delta}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires native PDF operator parser and Metal GPU"]
    fn native_simple_pdf_fill_uses_gpu_vector_raster_and_output_pack() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-gpu-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("flat.pdf");
        std::fs::write(&source, one_page_pdf("1 0 0 rg 0 0 64 36 re f\n")).unwrap();
        assert_eq!(
            gpu_native_artwork_kind(&source),
            Some(GpuNativeArtworkKind::Vector)
        );
        reset_gpu_media_source_counters();
        let cancelled = || true;
        let cancellation = match render_gpu_native_artwork(
            &source,
            Time::new(0, 1).unwrap(),
            8,
            false,
            &cancelled,
        ) {
            Ok(_) => panic!("cancelled vector render was admitted"),
            Err(error) => error,
        };
        assert_eq!(cancellation.code, "CANCELLED");
        let (resident, source_key) = render_gpu_native_artwork_with_key(
            &source,
            Time::new(0, 1).unwrap(),
            8,
            false,
            &|| false,
        )
        .unwrap();
        assert_eq!(source_key, gpu_source_cache_key(&source).unwrap());
        assert_eq!((resident.width(), resident.height()), (64, 36));
        assert_eq!(gpu_media_source_counters().native_artwork_renders, 1);
        reset_cpu_image_raster_pixel_counters();
        let raster = image_raster(&source).unwrap();
        assert_eq!((raster.width, raster.height), (64, 36));
        assert_eq!(raster.rgba.len(), 64 * 36 * 4);
        assert!(raster.rgba[0] > 240 && raster.rgba[1] < 10 && raster.rgba[2] < 10);
        assert!(raster.rgba.chunks_exact(4).all(|pixel| pixel[3] == 255));
        assert_eq!(
            cpu_image_raster_pixel_counters(),
            CpuImageRasterPixelCounters::default()
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; checks DeviceCMYK scalar fills"]
    fn native_device_cmyk_pdf_fills_match_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-cmyk-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("device-cmyk.pdf");
        let stream = concat!(
            "0 1 0 0 k 0 0 21 36 re f\n",
            "0 0.5 0.9 0.2 k 21 0 21 36 re f\n",
            "0.2 0.1 0.9 0.4 k 42 0 22 36 re f\n",
            "0.2 0.6 0.4 0.3 K 2 w 2 2 m 62 34 l S\n"
        );
        std::fs::write(&source, one_page_pdf(stream)).unwrap();
        let legacy_png = root.join("device-cmyk-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let actual = flat_pdf_vector_raster(&source).unwrap();
        assert_eq!((actual.width, actual.height), (64, 36));
        assert_eq!(actual.rgba.len(), expected.len());
        let mut max_delta = 0u8;
        let mut first = None;
        for (index, (actual, expected)) in actual.rgba.iter().zip(&expected).enumerate() {
            let delta = actual.abs_diff(*expected);
            if delta > max_delta {
                max_delta = delta;
                first = Some((
                    index / 4 % 64,
                    index / 4 / 64,
                    index % 4,
                    *actual,
                    *expected,
                ));
            }
        }
        assert!(
            max_delta <= 1,
            "DeviceCMYK PDF Quartz PNG parity max={max_delta}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; isolates opaque DeviceCMYK fill conversion"]
    fn native_device_cmyk_opaque_fill_interiors_match_quartz_png() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-cmyk-fills-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("device-cmyk-fills.pdf");
        let stream = concat!(
            "0 1 0 0 k 0 0 21 36 re f\n",
            "0 0.5 0.9 0.2 k 21 0 21 36 re f\n",
            "0.2 0.1 0.9 0.4 k 42 0 22 36 re f\n"
        );
        std::fs::write(&source, one_page_pdf(stream)).unwrap();
        let legacy_png = root.join("device-cmyk-fills-legacy.png");
        run_native_helper(&[
            "artwork".into(),
            source.display().to_string(),
            legacy_png.display().to_string(),
        ])
        .unwrap();
        let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
        let actual = flat_pdf_vector_raster(&source).unwrap();
        assert_eq!((actual.width, actual.height), (64, 36));
        assert_eq!(actual.rgba.len(), expected.len());
        let mut max_delta = 0u8;
        let mut first = None;
        for (index, (actual_pixel, expected_pixel)) in actual.rgba.iter().zip(&expected).enumerate()
        {
            let delta = actual_pixel.abs_diff(*expected_pixel);
            if delta > max_delta {
                max_delta = delta;
                first = Some((
                    index / 4 % 64,
                    index / 4 / 64,
                    index % 4,
                    *actual_pixel,
                    *expected_pixel,
                ));
            }
        }
        assert!(
            max_delta <= 1,
            "opaque DeviceCMYK fill Quartz PNG parity max={max_delta}, first={first:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "requires native PDF operator parser"]
    fn pdf_text_is_refused_by_the_bounded_path_subset() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-reject-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("text.pdf");
        std::fs::write(
            &source,
            one_page_pdf("1 0 0 rg 0 0 8 8 re f\nBT /F1 12 Tf 4 12 Td (text content) Tj ET\n"),
        )
        .unwrap();
        let error = match flat_pdf_vector_raster(&source) {
            Ok(_) => panic!("PDF text was silently omitted by the vector subset"),
            Err(error) => error,
        };
        assert_eq!(error.code, "MEDIA_ERROR");
        assert!(error.message.contains("unsupported"));
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; validates PDF byte-grid rectangle coverage and paint quantization"]
    fn native_pdf_byte_grid_rectangles_match_quartz_across_alpha_and_backgrounds() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-byte-grid-rectangles-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let target_rectangles = concat!(
            // Four one-dimensional 1/8 edge overlaps, one for each direction.
            "q /Quarter gs 0.78 0.35 0.19 rg 2.875 4 8 8 re f Q\n",
            "q /Quarter gs 0.78 0.35 0.19 rg 16 4 8.125 8 re f Q\n",
            "q /Quarter gs 0.78 0.35 0.19 rg 28 18.875 8 8 re f Q\n",
            "q /Quarter gs 0.78 0.35 0.19 rg 44 28 8 8.285714285714286 re f Q\n",
            // Dyadic and non-dyadic lower-left corner overlaps.
            "q /Quarter gs 0.78 0.35 0.19 rg 2.875 44.75 8 8 re f Q\n",
            "q /Quarter gs 0.78 0.35 0.19 rg 2.857142857142857 54.714285714285715 8 8 re f Q\n"
        );
        let alphas = [0.25, 0.75, 254.0 / 255.0, 0.999];
        let backgrounds = ["transparent", "opaque", "translucent"];
        for (opacity_index, opacity) in alphas.into_iter().enumerate() {
            for background in backgrounds {
                let background_paint = match background {
                    "transparent" => "",
                    "opaque" => "q 0.12 0.23 0.34 rg 0 0 64 64 re f Q\n",
                    "translucent" => "q /Half gs 0.12 0.23 0.34 rg 0 0 64 64 re f Q\n",
                    _ => unreachable!(),
                };
                let content = format!("{background_paint}{target_rectangles}");
                let stem = format!("alpha-{opacity_index}-{background}");
                let source = root.join(format!("{stem}.pdf"));
                std::fs::write(
                    &source,
                    one_page_pdf_with_alpha_states(&content, 64, 64, 0.5, opacity),
                )
                .unwrap();
                let legacy_png = root.join(format!("{stem}-quartz.png"));
                run_native_helper(&[
                    "artwork".into(),
                    source.display().to_string(),
                    legacy_png.display().to_string(),
                ])
                .unwrap();
                let expected = image::open(&legacy_png).unwrap().to_rgba8().into_raw();
                let quartz_premul = run_native_helper(&[
                    "artwork-premul-pixels".into(),
                    source.display().to_string(),
                ])
                .unwrap();
                crate::gpu_axis_rect::reset_analytic_dispatch_count();
                let actual = flat_pdf_vector_raster(&source).unwrap();
                let dispatches = crate::gpu_axis_rect::analytic_dispatch_count();
                assert_eq!((actual.width, actual.height), (64, 64));
                assert_eq!(actual.rgba.len(), expected.len());
                assert_eq!(quartz_premul.len(), expected.len());
                assert!(
                    dispatches >= 6,
                    "PDF rectangle fixture bypassed byte-grid route"
                );

                let mut straight_max = 0u8;
                let mut premul_max = 0u8;
                let mut first_straight = None;
                let mut first_premul = None;
                for (pixel_index, (gpu_pixel, quartz_pixel)) in actual
                    .rgba
                    .chunks_exact(4)
                    .zip(expected.chunks_exact(4))
                    .enumerate()
                {
                    for channel in 0..4 {
                        let delta = gpu_pixel[channel].abs_diff(quartz_pixel[channel]);
                        if delta > straight_max {
                            straight_max = delta;
                            first_straight = Some((
                                pixel_index % 64,
                                pixel_index / 64,
                                channel,
                                gpu_pixel[channel],
                                quartz_pixel[channel],
                            ));
                        }
                    }
                    let quartz_offset = pixel_index * 4;
                    for channel in 0..4 {
                        let gpu_premul = if channel == 3 {
                            gpu_pixel[channel]
                        } else {
                            ((u16::from(gpu_pixel[channel]) * u16::from(gpu_pixel[3]) + 127) / 255)
                                as u8
                        };
                        let delta = gpu_premul.abs_diff(quartz_premul[quartz_offset + channel]);
                        if delta > premul_max {
                            premul_max = delta;
                            first_premul = Some((
                                pixel_index % 64,
                                pixel_index / 64,
                                channel,
                                gpu_premul,
                                quartz_premul[quartz_offset + channel],
                            ));
                        }
                    }
                }
                assert!(
                    straight_max <= 1 && premul_max <= 1,
                    "PDF byte-grid rectangle Quartz gate opacity={opacity:.17} background={background}, max straight={straight_max} premul={premul_max}, first straight={first_straight:?}, first premul={first_premul:?}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    #[ignore = "requires Quartz PDF oracle, helper, and Metal GPU; independently validates V7 opaque-source rectangle source-over bytes"]
    fn native_pdf_byte_grid_sourcebyte_floatopacity_matches_quartz_alpha_background_holdout() {
        let root = std::env::temp_dir().join(format!(
            "afs-flat-pdf-byte-grid-sourcebyte-floatopacity-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let target_rectangles = concat!(
            // Shifted fractional edges: left, right, top, and bottom.
            "q /Quarter gs 0.13 0.67 0.91 rg 11.875 5 8 8 re f Q\n",
            "q /Quarter gs 0.13 0.67 0.91 rg 25 5 8.125 8 re f Q\n",
            "q /Quarter gs 0.13 0.67 0.91 rg 38 16.875 8 8 re f Q\n",
            "q /Quarter gs 0.13 0.67 0.91 rg 48 26 8 8.285714285714286 re f Q\n",
            // Shifted dyadic and non-dyadic corner overlaps.
            "q /Quarter gs 0.13 0.67 0.91 rg 11.875 40.75 8 8 re f Q\n",
            "q /Quarter gs 0.13 0.67 0.91 rg 11.857142857142857 51.714285714285715 8 8 re f Q\n"
        );
        let source_alphas = [0.9985, 0.9995, 1.0];
        let background_alphas = [0.125, 0.375, 0.625];
        for (source_index, source_alpha) in source_alphas.into_iter().enumerate() {
            for (background_index, background_alpha) in background_alphas.into_iter().enumerate() {
                let background_paint = "q /Half gs 0.19 0.31 0.47 rg 0 0 64 64 re f Q\n";
                let content = format!("{background_paint}{target_rectangles}");
                let stem = format!("source-{source_index}-background-{background_index}");
                let source = root.join(format!("{stem}.pdf"));
                std::fs::write(
                    &source,
                    one_page_pdf_with_alpha_states(
                        &content,
                        64,
                        64,
                        background_alpha,
                        source_alpha,
                    ),
                )
                .unwrap();
                let quartz_png = root.join(format!("{stem}-quartz.png"));
                run_native_helper(&[
                    "artwork".into(),
                    source.display().to_string(),
                    quartz_png.display().to_string(),
                ])
                .unwrap();
                let expected = image::open(&quartz_png).unwrap().to_rgba8().into_raw();
                let quartz_premul = run_native_helper(&[
                    "artwork-premul-pixels".into(),
                    source.display().to_string(),
                ])
                .unwrap();
                crate::gpu_axis_rect::reset_analytic_dispatch_count();
                let actual = flat_pdf_vector_raster(&source).unwrap();
                let dispatches = crate::gpu_axis_rect::analytic_dispatch_count();
                assert_eq!((actual.width, actual.height), (64, 64));
                assert_eq!(actual.rgba.len(), expected.len());
                assert_eq!(quartz_premul.len(), expected.len());
                assert!(
                    dispatches >= 6,
                    "V7 source-over fixture bypassed the eligible PDF rectangle route"
                );

                let mut straight_max = 0u8;
                let mut premul_max = 0u8;
                let mut first_straight = None;
                let mut first_premul = None;
                for (pixel_index, (gpu_pixel, quartz_pixel)) in actual
                    .rgba
                    .chunks_exact(4)
                    .zip(expected.chunks_exact(4))
                    .enumerate()
                {
                    for channel in 0..4 {
                        let delta = gpu_pixel[channel].abs_diff(quartz_pixel[channel]);
                        if delta > straight_max {
                            straight_max = delta;
                            first_straight = Some((
                                pixel_index % 64,
                                pixel_index / 64,
                                channel,
                                gpu_pixel[channel],
                                quartz_pixel[channel],
                            ));
                        }
                        let gpu_premul = if channel == 3 {
                            gpu_pixel[channel]
                        } else {
                            ((u16::from(gpu_pixel[channel]) * u16::from(gpu_pixel[3]) + 127) / 255)
                                as u8
                        };
                        let offset = pixel_index * 4 + channel;
                        let delta = gpu_premul.abs_diff(quartz_premul[offset]);
                        if delta > premul_max {
                            premul_max = delta;
                            first_premul = Some((
                                pixel_index % 64,
                                pixel_index / 64,
                                channel,
                                gpu_premul,
                                quartz_premul[offset],
                            ));
                        }
                    }
                }
                assert!(
                    straight_max <= 1 && premul_max <= 1,
                    "PDF V7 source-byte/float-opacity Quartz gate source_alpha={source_alpha:.4} background_alpha={background_alpha:.3}, max straight={straight_max} premul={premul_max}, first straight={first_straight:?}, first premul={first_premul:?}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
pub(crate) fn gpu_test_rgb8_psd_2x2() -> Vec<u8> {
    flat_psd_gpu_tests::raw_psd_pixels(
        2,
        2,
        &[
            [240, 40, 12, 128],
            [10, 50, 90, 255],
            [20, 60, 100, 64],
            [30, 70, 110, 0],
        ],
    )
}

#[cfg(test)]
pub(crate) fn gpu_test_filled_pdf(stream: &str) -> Vec<u8> {
    flat_pdf_gpu_tests::one_page_pdf(stream)
}

pub fn raster(item: &ProjectItem, time: Time) -> Result<Arc<Raster>> {
    raster_object(item, time, None)
}
pub fn raster_object(
    item: &ProjectItem,
    time: Time,
    object: Option<&crate::document::ObjectTransform>,
) -> Result<Arc<Raster>> {
    if let Some(primitive) = &item.primitive {
        let mesh = crate::primitives::geometry(primitive)?;
        let pose = object.cloned().unwrap_or(crate::document::ObjectTransform {
            rotation: [15., 25., 0.],
            ..Default::default()
        });
        return Ok(Arc::new(project_mesh(&mesh.0, &mesh.1, &pose)));
    }
    let generation = CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let path = Path::new(
        item.path
            .as_deref()
            .ok_or_else(|| fail("source file missing"))?,
    );
    let meta = std::fs::metadata(path).map_err(fail)?;
    #[cfg(unix)]
    let file_identity = {
        use std::os::unix::fs::MetadataExt;
        format!(
            "{}:{}:{}:{}",
            meta.dev(),
            meta.ino(),
            meta.ctime(),
            meta.ctime_nsec()
        )
    };
    #[cfg(not(unix))]
    let file_identity = String::new();
    let key = format!(
        "{}:{}:{:?}:{}:{}:{:?}",
        path.display(),
        meta.len(),
        meta.modified().ok(),
        file_identity,
        if item.kind == "video" {
            format!("{}/{}", time.num, time.den)
        } else {
            String::new()
        },
        object
    );
    let cache = CACHE.get_or_init(|| Mutex::new(vec![]));
    if let Some((_, r)) = cache.lock().unwrap().iter().find(|(k, _)| k == &key) {
        return Ok(r.clone());
    }
    let image = match item.kind.as_str() {
        "image" => image_raster(path)?,
        "vector" | "text" => vector_raster(path)?,
        "mesh" => mesh_raster(path, object)?,
        "video" => decode_video_raw(path, time)?,
        _ => return Err(fail("source has no visual raster")),
    };
    let image = Arc::new(image);
    let mut cache = cache.lock().unwrap();
    while cache
        .iter()
        .map(|(_, r)| r.rgba.len() + r.linear.as_ref().map_or(0, |v| v.len() * 16))
        .sum::<usize>()
        + image.rgba.len()
        + image.linear.as_ref().map_or(0, |v| v.len() * 16)
        > 64 * 1024 * 1024
        && !cache.is_empty()
    {
        cache.remove(0);
    }
    if generation == CACHE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) {
        cache.push((key, image.clone()));
    }
    Ok(image)
}
/// The same native technical probe used by Import, without copying any bytes
/// or assigning a new Project item. Relink uses this before a user approves.
#[derive(Clone, Debug)]
pub struct SourceInspection {
    pub item: ProjectItem,
    pub fps: Option<f64>,
    pub has_audio: Option<bool>,
    pub has_video: Option<bool>,
}
pub fn inspect_file_source(path: &Path, id: String) -> Result<SourceInspection> {
    let metadata = std::fs::metadata(path).map_err(fail)?;
    if !metadata.is_file() {
        return Err(fail("source must be a file"));
    }
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    let kind = match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "tiff" | "tif" | "bmp" | "webp" | "exr" | "psd" | "ai"
        | "pdf" => "image",
        "svg" => "vector",
        "obj" => "mesh",
        "glb" => return Err(fail("GLB requires managed bundle import so geometry, images and material are admitted atomically.")),
        "mp4" | "mov" | "m4v" => "video",
        "wav" | "aif" | "aiff" | "mp3" | "m4a" | "aac" => "audio",
        _ => {
            return Err(fail(
                "Supported: PNG/JPEG/GIF/TIFF/BMP/WebP/EXR, PSD and PDF-compatible AI (macOS), SVG, OBJ, managed GLB, MP4/MOV/M4V, WAV/AIFF/MP3/M4A/AAC",
            ));
        }
    };
    let limit = if kind == "video" || kind == "audio" {
        64_u64 * 1024 * 1024 * 1024
    } else {
        512_u64 * 1024 * 1024
    };
    if metadata.len() > limit {
        return Err(fail(
            "source exceeds import limit (64 GiB video/audio; 512 MiB other assets)",
        ));
    }
    let mut item = ProjectItem {
        primitive: None,
        path_geometry: None,
        shape: None,
        id,
        name: path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        kind: kind.into(),
        size: [512., 512.],
        color_linear: [1.; 4],
        path: Some(path.canonicalize().map_err(fail)?.display().to_string()),
        duration: None,
    };
    let mut fps=None;let mut has_audio=None;let mut has_video=None;
    if kind == "video" || kind == "audio" {
        let data = run_helper(&["probe".into(), path.display().to_string()])?;
        let info: serde_json::Value = serde_json::from_slice(&data).map_err(fail)?;
        item.duration = info["duration"].as_f64();
        fps=info["fps"].as_f64().filter(|v|v.is_finite()&&*v>0.);
        has_audio=info["audio"].as_bool();has_video=info["video"].as_bool();
        if kind == "video" && info["video"].as_bool() != Some(true) {
            return Err(fail("file has no video track"));
        }
        if kind == "audio" && info["audio"].as_bool() != Some(true) {
            return Err(fail("file has no audio track"));
        }
    }
    if kind != "audio" {
        let (width, height) = import_preview_dimensions(&item, path)?;
        item.size = [width as f64, height as f64];
    }
    let after=std::fs::metadata(path).map_err(fail)?;
    if fingerprint_file_identity(&metadata)?!=fingerprint_file_identity(&after)?{
        return Err(fail("Source changed during technical inspection"));
    }
    Ok(SourceInspection{item,fps,has_audio,has_video})
}
pub fn import(path: &Path, directory: &Path, id: String) -> Result<ProjectItem> {
    let metadata=std::fs::metadata(path).map_err(fail)?;
    let mut item=inspect_file_source(path,id)?.item;
    let extension=path.extension().and_then(|s|s.to_str()).unwrap_or("").to_lowercase();
    let kind=item.kind.clone();
    let limit=if kind=="video"||kind=="audio"{64_u64*1024*1024*1024}else{512_u64*1024*1024};
    std::fs::create_dir_all(directory).map_err(fail)?;
    let destination = directory.join(format!(
        "{}-{}.{}",
        item.id,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        extension
    ));
    use std::io::Read;
    let input = std::fs::File::open(path).map_err(fail)?;
    let mut input = input.take(limit + 1);
    let mut output = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&destination)
        .map_err(fail)?;
    let copied = std::io::copy(&mut input, &mut output).and_then(|count| {
        let after = std::fs::metadata(path)?;
        if count != metadata.len()
            || after.len() != metadata.len()
            || after.modified()? != metadata.modified()?
        {
            return Err(std::io::Error::other("source changed during import"));
        }
        output.sync_all()
    });
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&destination);
        return Err(fail(e));
    }
    item.path = Some(
        destination
            .canonicalize()
            .map_err(fail)?
            .display()
            .to_string(),
    );
    if kind=="video" {
        let sidecar=crate::provenance::sidecar_path(path);
        if let Ok(xml)=crate::provenance::read_xml_file(&sidecar) {
            if crate::provenance::Origin::from_xml(&xml).is_ok() {
                let _=crate::storage::atomic_write_new(&crate::provenance::sidecar_path(&destination),xml.as_bytes());
            }
        }
    }
    Ok(item)
}
/// Prepared user-facing import entry shared by File > Import and file drop.
/// The legacy single-item API remains available for generated and ordinary media.
pub struct PreparedImport {
    payload: PreparedImportPayload,
    committed: bool,
    video_color_probe:Option<(String,Option<crate::video_input_color::SourceMetadata>)>,
}
enum PreparedImportPayload {
    Item(ProjectItem),
    ManagedMesh(crate::glb_import::Prepared),
}
impl PreparedImport {
    pub fn prepare(path: &Path, directory: &Path) -> Result<Self> {
        let payload=if path.extension().is_some_and(|e|e.eq_ignore_ascii_case("glb")) {
            PreparedImportPayload::ManagedMesh(crate::glb_import::prepare(path,directory)?)
        } else if path.extension().is_some_and(|e|e.eq_ignore_ascii_case("obj")) {
            match crate::glb_import::prepare_obj_mtl(path,directory)?{
                Some(prepared)=>PreparedImportPayload::ManagedMesh(prepared),
                None=>PreparedImportPayload::Item(import(path,directory,"import".into())?),
            }
        } else {
            PreparedImportPayload::Item(import(path,directory,"import".into())?)
        };
        Ok(Self{payload,committed:false,video_color_probe:None})
    }
    /// Actual file import worker can pre-warm immutable metadata cache.
    /// Installation still verifies the current file identity and setting.
    pub fn prepare_with_input_color(path:&Path,directory:&Path,assumption_active:bool)->Result<Self>{
        let mut item=Self::prepare(path,directory)?;
        if assumption_active {
            if let PreparedImportPayload::Item(source)=&item.payload {
                if crate::source_color::eligible(source) {
                    let _=crate::source_color::detect(Path::new(source.path.as_deref().unwrap()));
                }else if source.kind=="video"{
                    if let Some(path)=source.path.as_deref(){if let Ok(key)=gpu_source_cache_key(Path::new(path)){let metadata=crate::video_input_color::detect_source(source).ok();item.video_color_probe=Some((key,metadata));}}
                }
            }
        }
        Ok(item)
    }
    /// Install into a candidate document, returning only the main selectable
    /// item (not its ancillary material textures) plus the total asset IDs.
    pub fn install(&self, doc: &crate::document::Document) -> Result<(crate::document::Document,String,Vec<String>)> {
        match &self.payload {
            PreparedImportPayload::Item(item)=>{
                let mut next=doc.clone();
                let mut item=item.clone();
                item.id=crate::editor::unique_layer_id(&next);
                let id=item.id.clone();
                next.assets.push(item);
                crate::editor::feature(&mut next,"project-items.v1");
                crate::editor::feature(&mut next,"media-sources.v1");
                let mut video_metadata=None;
                if let Some((key,metadata))=&self.video_color_probe{
                    let path=next.assets.iter().find(|a|a.id==id).and_then(|a|a.path.as_deref()).ok_or_else(||fail("Prepared video source missing"))?;
                    ensure_source_identity(Path::new(path),key)?;video_metadata=*metadata;
                }
                crate::assumed_input::apply_new_import_with_video_witness(&mut next,&id,video_metadata)?;
                next.validate()?;
                Ok((next,id.clone(),vec![id]))
            }
            PreparedImportPayload::ManagedMesh(prepared)=>Ok((prepared.install(doc)?,prepared.source.clone(),prepared.items.iter().map(|a|a.id.clone()).collect())),
        }
    }
    /// After document commit, the managed resources belong to the project and
    /// its Undo/Redo history. Until then, dropping the job rolls them back.
    pub fn commit(mut self) { self.committed=true; }
    pub fn discard(self) {}
}
impl Drop for PreparedImport {
    fn drop(&mut self) {
        if self.committed { return; }
        let items=match &self.payload {
            PreparedImportPayload::Item(item)=>std::slice::from_ref(item),
            PreparedImportPayload::ManagedMesh(prepared)=>&prepared.items,
        };
        for item in items {
            if let Some(path)=&item.path {
                if item.kind=="video" {let _=std::fs::remove_file(crate::provenance::sidecar_path(Path::new(path)));}
                let _=std::fs::remove_file(path);
            }
        }
    }
}

pub fn media_directory(project: &str) -> PathBuf {
    Path::new(project)
        .parent()
        .unwrap_or(Path::new("."))
        .join("AetherFlow Media")
}

/// Perspective object projection with per-pixel depth, independent per instance.
fn project_mesh(
    vertices: &[[f32; 3]],
    faces: &[[usize; 3]],
    tr: &crate::document::ObjectTransform,
) -> Raster {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in vertices {
        for i in 0..3 {
            lo[i] = lo[i].min(v[i] as f64);
            hi[i] = hi[i].max(v[i] as f64);
        }
    }
    let radius = (0..3)
        .map(|i| (hi[i] - lo[i]) * 0.5)
        .fold(0., f64::max)
        .max(0.000001);
    let points: Vec<[f64; 3]> = vertices
        .iter()
        .map(|v| {
            let mut p = [0.; 3];
            for i in 0..3 {
                p[i] = (v[i] as f64 - (lo[i] + hi[i]) * 0.5) / radius * tr.scale[i];
            }
            for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                let (s, c) = tr.rotation[axis].to_radians().sin_cos();
                let x = p[a] * c - p[b] * s;
                p[b] = p[a] * s + p[b] * c;
                p[a] = x;
            }
            for (i, v) in p.iter_mut().enumerate() {
                *v += tr.position[i];
            }
            p
        })
        .collect();
    let mut rgba = vec![0; 512 * 512 * 4];
    let mut depth = vec![f64::NEG_INFINITY; 512 * 512];
    for face in faces {
        let world = face.map(|i| points[i]);
        if world.iter().any(|p| 4. - p[2] < 0.05) {
            continue;
        }
        let projected = world.map(|p| {
            [
                256. + p[0] * 660. / (4. - p[2]),
                256. - p[1] * 660. / (4. - p[2]),
                1. / (4. - p[2]),
            ]
        });
        let edge = |a: [f64; 3], b: [f64; 3], x: f64, y: f64| {
            (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
        };
        let area = edge(projected[0], projected[1], projected[2][0], projected[2][1]);
        if area.abs() < 1e-9 {
            continue;
        }
        let xmin = projected
            .iter()
            .map(|p| p[0])
            .fold(f64::INFINITY, f64::min)
            .floor()
            .clamp(0., 512.) as usize;
        let xmax = projected
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .clamp(0., 512.) as usize;
        let ymin = projected
            .iter()
            .map(|p| p[1])
            .fold(f64::INFINITY, f64::min)
            .floor()
            .clamp(0., 512.) as usize;
        let ymax = projected
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .clamp(0., 512.) as usize;
        let u = [
            world[1][0] - world[0][0],
            world[1][1] - world[0][1],
            world[1][2] - world[0][2],
        ];
        let v = [
            world[2][0] - world[0][0],
            world[2][1] - world[0][1],
            world[2][2] - world[0][2],
        ];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let length = n.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
        let light = (0.3 + 0.7 * ((n[0] * 0.3 + n[1] * 0.5 + n[2] * 0.8) / length).abs()).min(1.);
        for y in ymin..ymax {
            for x in xmin..xmax {
                let px = x as f64 + 0.5;
                let py = y as f64 + 0.5;
                let a = edge(projected[1], projected[2], px, py) / area;
                let b = edge(projected[2], projected[0], px, py) / area;
                let c = 1. - a - b;
                if a >= 0. && b >= 0. && c >= 0. {
                    let z = a * projected[0][2] + b * projected[1][2] + c * projected[2][2];
                    let i = y * 512 + x;
                    if z > depth[i] {
                        depth[i] = z;
                        rgba[i * 4..i * 4 + 4].copy_from_slice(&[
                            (170. * light) as u8,
                            (150. * light) as u8,
                            (245. * light) as u8,
                            255,
                        ]);
                    }
                }
            }
        }
    }
    Raster {
        linear: None,
        width: 512,
        height: 512,
        rgba,
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FrameIdentity {
    pub requested: Time,
    pub pts: Time,
    pub full_size: [u32; 2],
    pub analysis_size: [u32; 2],
    pub pixel_aspect: f64,
    pub fingerprint: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FingerprintFileIdentity {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    changed_seconds: i64,
    #[cfg(unix)]
    changed_nanoseconds: i64,
}

pub(crate) fn fingerprint_file_identity(metadata: &std::fs::Metadata) -> Result<FingerprintFileIdentity> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(FingerprintFileIdentity {
            len: metadata.len(),
            modified: metadata.modified().map_err(fail)?,
            device: metadata.dev(),
            inode: metadata.ino(),
            changed_seconds: metadata.ctime(),
            changed_nanoseconds: metadata.ctime_nsec(),
        })
    }
    #[cfg(not(unix))]
    {
        Ok(FingerprintFileIdentity {
            len: metadata.len(),
            modified: metadata.modified().map_err(fail)?,
        })
    }
}

/// CommonCrypto's public CC_SHA256_CTX ABI (CommonDigest.h). Keep the
/// existing streaming byte/identity guards around the accelerated digest.
#[cfg(target_os = "macos")]
#[repr(C)]
pub(crate) struct FileSha256 {
    count: [u32; 2],
    hash: [u32; 8],
    wbuf: [u32; 16],
}
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn CC_SHA256_Init(context: *mut FileSha256) -> std::ffi::c_int;
    fn CC_SHA256_Update(
        context: *mut FileSha256,
        data: *const std::ffi::c_void,
        len: u32,
    ) -> std::ffi::c_int;
    fn CC_SHA256_Final(digest: *mut u8, context: *mut FileSha256) -> std::ffi::c_int;
}
#[cfg(target_os = "macos")]
impl FileSha256 {
    pub(crate) fn new() -> Self {
        let mut context = Self { count: [0; 2], hash: [0; 8], wbuf: [0; 16] };
        // SAFETY: the fixed-size C context has its public documented layout.
        unsafe { CC_SHA256_Init(&mut context) };
        context
    }
    pub(crate) fn update(&mut self, bytes: &[u8]) {
        // CC_LONG is 32-bit; chunking also covers callers larger than one read.
        for chunk in bytes.chunks(65536) {
            // SAFETY: chunk is live for the call; length is within CC_LONG.
            unsafe { CC_SHA256_Update(self, chunk.as_ptr().cast(), chunk.len() as u32) };
        }
    }
    pub(crate) fn finish(mut self) -> [u8; 32] {
        let mut digest = [0; 32];
        // SAFETY: output has CC_SHA256_DIGEST_LENGTH bytes.
        unsafe { CC_SHA256_Final(digest.as_mut_ptr(), &mut self) };
        digest
    }
}
#[cfg(not(target_os = "macos"))]
pub(crate) type FileSha256 = crate::particle_bake::StreamingSha256;

pub fn fingerprint(item: &ProjectItem) -> Result<String> {
    fingerprint_cancelable(item, &|| false)
}

pub(crate) fn fingerprint_cancelable(
    item: &ProjectItem,
    cancelled: &dyn Fn() -> bool,
) -> Result<String> {
    use std::io::Read;
    static IDENTITIES: OnceLock<Mutex<Vec<(String, String)>>> = OnceLock::new();
    let path = item
        .path
        .as_ref()
        .ok_or_else(|| fail("File source required"))?;
    if cancelled() {
        return Err(fail("Source fingerprinting cancelled"));
    }
    let before_metadata = std::fs::metadata(path).map_err(fail)?;
    if !before_metadata.file_type().is_file() {
        return Err(fail("Tracking source must be a regular file"));
    }
    let before = fingerprint_file_identity(&before_metadata)?;
    let key = format!("{}:{before:?}", path);
    let cache = IDENTITIES.get_or_init(|| Mutex::new(vec![]));
    if let Some((_, value)) = cache.lock().unwrap().iter().find(|(k, _)| k == &key) {
        return Ok(value.clone());
    }
    let large = before.len > 512 * 1024 * 1024;
    if large && item.kind != "video" {
        return Err(fail("Tracking still image exceeds 512 MiB"));
    }
    let mut file = std::fs::File::open(path).map_err(fail)?;
    let opened = fingerprint_file_identity(&file.metadata().map_err(fail)?)?;
    if opened != before {
        return Err(fail("Source changed before fingerprinting began"));
    }
    let mut buffer = [0u8; 65536];
    // Keep stored small-source identities compatible. Long videos use
    // a full strong digest with the same bounded host read buffer.
    let mut hash = 0xcbf29ce484222325u64;
    let mut sha = large.then(FileSha256::new);
    let mut bytes_read = 0u64;
    loop {
        if cancelled() {
            return Err(fail("Source fingerprinting cancelled"));
        }
        let n = file.read(&mut buffer).map_err(fail)?;
        if n == 0 {
            break;
        }
        bytes_read = bytes_read
            .checked_add(n as u64)
            .filter(|count| *count <= before.len)
            .ok_or_else(|| fail("Source grew beyond the fingerprint byte bound"))?;
        if let Some(sha) = &mut sha {
            sha.update(&buffer[..n]);
        } else {
            for byte in &buffer[..n] {
                hash = (hash ^ *byte as u64).wrapping_mul(0x100000001b3);
            }
        }
    }
    if bytes_read != before.len {
        return Err(fail("Source size changed during fingerprinting"));
    }
    let after_file = fingerprint_file_identity(&file.metadata().map_err(fail)?)?;
    let after_path = fingerprint_file_identity(&std::fs::metadata(path).map_err(fail)?)?;
    if after_file != before || after_path != before {
        return Err(fail("Source changed during fingerprinting"));
    }
    let value = if let Some(sha) = sha {
        let hex: String = sha.finish().iter().map(|byte| format!("{byte:02x}")).collect();
        format!("sha256-v1:{}:{hex}:oriented-srgb-v1", before.len)
    } else {
        format!("fnv1a64-v1:{}:{hash:016x}:oriented-srgb-v1", before.len)
    };
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 32 {
        cache.remove(0);
    }
    cache.push((key, value.clone()));
    Ok(value)
}

/// Decode the same oriented AVFoundation PNG used by `analysis_frame` while
/// retaining the codec's packed channel representation for a GPU analysis path.
/// No CPU thumbnail, RGBA expansion, or per-pixel color conversion is performed.
/// Produce the legacy shot-analysis thumbnail entirely through validated GPU
/// upload paths. The native PNG route is accepted only for an exact requested
/// PTS; any native decode/selection failure follows the legacy FFmpeg raw-frame
/// route, whose YUV scaling and thumbnail remain resident on the GPU.
#[cfg(test)]
pub(crate) fn analysis_encoded_frame_gpu(
    item: &ProjectItem,
    requested: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<(crate::gpu_media::EncodedRgb8AnalysisFrame, FrameIdentity)> {
    analysis_encoded_frame_gpu_inner(item, requested, cancelled, None)
}

pub(crate) fn analysis_encoded_frame_gpu_with_session(
    item: &ProjectItem,
    requested: Time,
    cancelled: &dyn Fn() -> bool,
    native_session: &mut ExactPngFrameSession,
) -> Result<(crate::gpu_media::EncodedRgb8AnalysisFrame, FrameIdentity)> {
    analysis_encoded_frame_gpu_inner(item, requested, cancelled, Some(native_session))
}

fn analysis_encoded_frame_gpu_inner(
    item: &ProjectItem,
    requested: Time,
    cancelled: &dyn Fn() -> bool,
    native_session: Option<&mut ExactPngFrameSession>,
) -> Result<(crate::gpu_media::EncodedRgb8AnalysisFrame, FrameIdentity)> {
    if item.kind != "video" {
        return Err(error(
            "GPU_UNSUPPORTED",
            "media.analysis",
            "GPU shot analysis currently requires video",
        ));
    }
    requested.validated()?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "media.analysis",
            "shot analysis was cancelled",
        ));
    }
    #[cfg(test)]
    let total_started = Instant::now();
    #[cfg(test)]
    update_shot_source_telemetry(|record| record.branch = "starting".into());
    #[cfg(test)]
    let fingerprint_started = Instant::now();
    let source_fingerprint = fingerprint(item)?;
    #[cfg(test)]
    update_shot_source_telemetry(|record| {
        record.source_fingerprint_us = fingerprint_started.elapsed().as_micros() as u64;
    });
    let path = Path::new(
        item.path
            .as_deref()
            .ok_or_else(|| fail("File source required"))?,
    );
    let temp_dir = std::env::temp_dir().join(format!(
        "afs-shot-gpu-source-{}-{}-{}",
        std::process::id(),
        MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    ));
    create_private_pdf_payload_dir(&temp_dir).map_err(fail)?;
    let output = temp_dir.join("native-frame.png");
    let result = (|| {
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "media.analysis",
                "shot analysis was cancelled",
            ));
        }
        match native_exact_analysis_frame(
            item,
            path,
            &output,
            requested,
            &source_fingerprint,
            cancelled,
            native_session,
        ) {
            Ok(Some(result)) => {
                #[cfg(test)]
                update_shot_source_telemetry(|record| {
                    record.actual_pts = Some(result.1.pts);
                    record.branch = "native_png".into();
                });
                return Ok(result);
            }
            // The helper returns None only when native decode/selection is unavailable
            // or it cannot provide the exact requested PTS; those cases use the
            // established raw FFmpeg route. GPU upload/profile failures remain errors.
            Ok(None) => {
                #[cfg(test)]
                update_shot_source_telemetry(|record| {
                    if record.native_fallback_reason.is_empty() {
                        record.native_fallback_reason = "native_selection_unavailable".into();
                    }
                });
            }
            Err(failure) => return Err(failure),
        }
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "media.analysis",
                "shot analysis was cancelled",
            ));
        }
        let (pixels, pts, pixel_aspect, rotation_degrees, full_size, display_size) =
            fallback_raw_video_frame(
                path.to_str()
                    .ok_or_else(|| fail("video path is not UTF-8"))?,
                requested,
                cancelled,
                Duration::from_secs(30),
            )?;
        if !pixel_aspect.is_finite() || (pixel_aspect - 1.0).abs() > 1e-6 {
            return Err(error(
                "GPU_UNSUPPORTED",
                "media.analysis.pixel_aspect",
                "shot analysis requires square pixels",
            ));
        }
        // The FFmpeg PNG fallback autorotates before scaling. Until rotation is
        // represented by the GPU plane scaler, reject this fallback profile.
        if rotation_degrees != 0 || display_size != full_size {
            return Err(error(
                "GPU_UNSUPPORTED",
                "media.analysis.rotation",
                "rotated FFmpeg fallback is not supported by the GPU analysis scaler",
            ));
        }
        let DecodedVideoPixels::Planar(planes) = pixels else {
            return Err(error(
                "GPU_UNSUPPORTED",
                "media.analysis.pixel_format",
                "GPU fallback currently requires planar 8-bit YUV420P",
            ));
        };
        validate_shot_fallback_profile(&planes)?;
        let [target_width, target_height] =
            legacy_fallback_scale_dimensions(planes.width, planes.height)?;
        #[cfg(test)]
        update_shot_source_telemetry(|record| {
            record.branch = "ffmpeg_raw_yuv".into();
            record.actual_pts = Some(pts);
            record.yuv_gpu_input_bytes = planes
                .bytes
                .len()
                .checked_add(3)
                .map(|n| n & !3)
                .unwrap_or(planes.bytes.len()) as u64;
            record.yuv_gpu_output_width = target_width;
            record.yuv_gpu_output_height = target_height;
        });
        #[cfg(test)]
        let yuv_gpu_started = Instant::now();
        let thumbnail = crate::gpu_shot_analysis::upload_fallback_yuv420p_analysis_thumbnail(
            &planes,
            target_width,
            target_height,
            pts,
            cancelled,
        )?;
        #[cfg(test)]
        update_shot_source_telemetry(|record| {
            record.yuv_gpu_scale_thumbnail_us = yuv_gpu_started.elapsed().as_micros() as u64;
        });
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "media.analysis",
                "shot analysis was cancelled",
            ));
        }
        #[cfg(test)]
        let final_fingerprint_started = Instant::now();
        let final_fingerprint = fingerprint(item)?;
        #[cfg(test)]
        update_shot_source_telemetry(|record| {
            record.final_source_validation_us =
                final_fingerprint_started.elapsed().as_micros() as u64;
        });
        if final_fingerprint != source_fingerprint {
            return Err(error(
                "MEDIA_CHANGED_DURING_READ",
                "media.analysis",
                "source changed while decoding",
            ));
        }
        let frame = thumbnail.as_frame();
        let identity = FrameIdentity {
            requested,
            pts,
            full_size,
            analysis_size: [frame.width(), frame.height()],
            pixel_aspect,
            fingerprint: source_fingerprint,
        };
        Ok((thumbnail, identity))
    })();
    let _ = std::fs::remove_dir_all(temp_dir);
    #[cfg(test)]
    update_shot_source_telemetry(|record| {
        record.total_call_us = total_started.elapsed().as_micros() as u64;
    });
    result
}

fn native_exact_analysis_frame(
    item: &ProjectItem,
    path: &Path,
    output: &Path,
    requested: Time,
    expected_fingerprint: &str,
    cancelled: &dyn Fn() -> bool,
    native_session: Option<&mut ExactPngFrameSession>,
) -> Result<Option<(crate::gpu_media::EncodedRgb8AnalysisFrame, FrameIdentity)>> {
    #[cfg(test)]
    let helper_started = Instant::now();
    let helper_args = |operation: &str| {
        vec![
            operation.into(),
            path.display().to_string(),
            requested.num.to_string(),
            requested.den.to_string(),
            output.display().to_string(),
        ]
    };
    let persistent = match native_session {
        Some(session) => {
            match session.frame(path, requested, output, expected_fingerprint, cancelled) {
                Ok(response) => response.map(|response| (response, false)),
                Err(failure) if failure.code == "CANCELLED" => {
                    return Err(error(
                        "RENDER_SUPERSEDED",
                        "media.analysis",
                        "shot analysis was cancelled",
                    ));
                }
                Err(failure) if failure.code == "MEDIA_CHANGED_DURING_READ" => return Err(failure),
                Err(failure) if failure.code == "MEDIA_PROTOCOL_ERROR" => return Err(failure),
                Err(_failure) => {
                    #[cfg(test)]
                    update_shot_source_telemetry(|record| {
                        record.native_fallback_reason =
                            format!("persistent_native_{}", _failure.code);
                    });
                    return Ok(None);
                }
            }
        }
        None => None,
    };
    let (response, allow_legacy_response) = match persistent.map_or_else(
        || {
            exact_frame_with_legacy_retry(
                run_native_helper_cancelable_limited(
                    &helper_args("frame-if-exact"),
                    cancelled,
                    EXACT_FRAME_SERVER_LINE_LIMIT as u64,
                ),
                || {
                    run_native_helper_cancelable_limited(
                        &helper_args("frame"),
                        cancelled,
                        EXACT_FRAME_SERVER_LINE_LIMIT as u64,
                    )
                },
            )
        },
        Ok,
    ) {
        Ok(response) => {
            #[cfg(test)]
            update_shot_source_telemetry(|record| {
                record.native_helper_us = helper_started.elapsed().as_micros() as u64;
                record.native_helper_response_bytes = response.0.len() as u64;
                if response.1 {
                    record.native_fallback_reason =
                        "legacy_helper_without_exact_pts_command".into();
                }
            });
            response
        }
        Err(failure) if failure.code == "CANCELLED" => {
            return Err(error(
                "RENDER_SUPERSEDED",
                "media.analysis",
                "shot analysis was cancelled",
            ));
        }
        Err(_failure) => {
            #[cfg(test)]
            update_shot_source_telemetry(|record| {
                record.native_helper_us = helper_started.elapsed().as_micros() as u64;
                record.native_fallback_reason = format!("native_helper_{}", _failure.code);
            });
            return Ok(None);
        }
    };
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "media.analysis",
            "shot analysis was cancelled",
        ));
    }
    let metadata: serde_json::Value = serde_json::from_slice(&response).map_err(fail)?;
    let exact = exact_pts_metadata_selected(&metadata, requested, allow_legacy_response)?;
    let pts: Time = serde_json::from_value(metadata["pts"].clone()).map_err(fail)?;
    let pts = pts.validated()?;
    if !exact {
        if metadata.get("status").and_then(serde_json::Value::as_str) == Some("pts-mismatch")
            && output.exists()
        {
            return Err(fail(
                "Native exact-PTS helper wrote a frame for a rejected PTS",
            ));
        }
        // The legacy native helper would reject this source selection and use
        // FFmpeg. Do not accept its ceil-to-next sample as the requested frame.
        let _ = std::fs::remove_file(output);
        #[cfg(test)]
        update_shot_source_telemetry(|record| {
            record.native_fallback_reason = "native_pts_mismatch".into();
        });
        return Ok(None);
    }
    let full_size = [
        metadata["fullWidth"]
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| fail("Native frame source width is missing or invalid"))?,
        metadata["fullHeight"]
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| fail("Native frame source height is missing or invalid"))?,
    ];
    let pixel_aspect = metadata["pixelAspect"]
        .as_f64()
        .filter(|value| value.is_finite() && *value > 0.0)
        .ok_or_else(|| fail("Native frame pixel aspect is invalid"))?;
    if full_size.contains(&0) || full_size.iter().any(|value| *value > 16384) {
        return Err(error(
            "GPU_UNSUPPORTED",
            "media.analysis.dimensions",
            "native source dimensions exceed shot analysis bounds",
        ));
    }
    if (pixel_aspect - 1.0).abs() > 1e-6 {
        return Err(error(
            "GPU_UNSUPPORTED",
            "media.analysis.pixel_aspect",
            "shot analysis requires square pixels",
        ));
    }
    let dimensions = [
        metadata["width"]
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| fail("Native frame width is missing or invalid"))?,
        metadata["height"]
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| fail("Native frame height is missing or invalid"))?,
    ];
    if dimensions.contains(&0) || dimensions.iter().any(|value| *value > 8192) {
        return Err(error(
            "GPU_UNSUPPORTED",
            "media.analysis.dimensions",
            "native frame dimensions exceed shot analysis bounds",
        ));
    }
    let png_metadata = std::fs::symlink_metadata(output).map_err(fail)?;
    if !png_metadata.file_type().is_file()
        || png_metadata.len() == 0
        || png_metadata.len() > 128 * 1024 * 1024
    {
        return Err(fail("Native frame PNG is not a bounded regular file"));
    }
    let mut reader = image::ImageReader::open(output)
        .map_err(fail)?
        .with_guessed_format()
        .map_err(fail)?;
    #[cfg(test)]
    let png_codec_started = Instant::now();
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().map_err(fail)?;
    #[cfg(test)]
    update_shot_source_telemetry(|record| {
        record.png_codec_us = png_codec_started.elapsed().as_micros() as u64;
        record.png_codec_bytes = png_metadata.len();
        record.actual_pts = Some(pts);
    });
    if [decoded.width(), decoded.height()] != dimensions {
        return Err(fail("Native PNG dimensions differ from helper metadata"));
    }
    let color = decoded.color();
    let channels = color.channel_count();
    if color.bits_per_pixel() / u16::from(channels) != 8 || !matches!(channels, 3 | 4) {
        return Err(error(
            "GPU_UNSUPPORTED",
            "media.analysis.pixel_format",
            "native shot analysis requires 8-bit RGB or RGBA",
        ));
    }
    #[cfg(test)]
    let png_pack_started = Instant::now();
    let packed = crate::gpu_media::DecodedRaster::from_dynamic_image(&decoded, true)?;
    #[cfg(test)]
    update_shot_source_telemetry(|record| {
        record.png_pack_us = png_pack_started.elapsed().as_micros() as u64;
        record.png_pack_bytes = packed.bytes.len() as u64;
    });
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "media.analysis",
            "shot analysis was cancelled",
        ));
    }
    let cache_key = format!(
        "{expected_fingerprint}:shot-native-exact:{}/{}",
        pts.num, pts.den
    );
    #[cfg(test)]
    let png_gpu_started = Instant::now();
    let frame = crate::gpu_media::upload_legacy_thumbnail_analysis_cached_cancelable(
        &cache_key, &packed, pts, cancelled,
    )?;
    #[cfg(test)]
    update_shot_source_telemetry(|record| {
        record.png_gpu_upload_us = png_gpu_started.elapsed().as_micros() as u64;
    });
    #[cfg(test)]
    let final_fingerprint_started = Instant::now();
    let final_fingerprint = self::fingerprint(item)?;
    #[cfg(test)]
    update_shot_source_telemetry(|record| {
        record.final_source_validation_us = final_fingerprint_started.elapsed().as_micros() as u64;
    });
    if final_fingerprint != expected_fingerprint {
        return Err(error(
            "MEDIA_CHANGED_DURING_READ",
            "media.analysis",
            "source changed while decoding",
        ));
    }
    let gpu = frame.as_frame();
    let analysis_size = [gpu.width(), gpu.height()];
    Ok(Some((
        frame,
        FrameIdentity {
            requested,
            pts,
            full_size,
            analysis_size,
            pixel_aspect,
            fingerprint: expected_fingerprint.to_owned(),
        },
    )))
}

fn validate_shot_fallback_profile(planes: &crate::gpu_media::DecodedVideoPlanes) -> Result<()> {
    planes.validate()?;
    if planes.sample_bits != 8
        || planes.subsample_x != 2
        || planes.subsample_y != 2
        || planes.interleaved_chroma
        || planes.planar_rgb
        || planes.has_alpha
        || planes.full_range
        || planes.matrix != 1
        || planes.chroma_location != 1
        || !planes.legacy_fallback_chroma_upsampling
        || !planes.legacy_fallback_color_conversion
    {
        return Err(error(
            "GPU_UNSUPPORTED",
            "media.analysis.pixel_format",
            "FFmpeg shot fallback currently requires limited-range 8-bit BT.709 left-sited planar YUV420P",
        ));
    }
    Ok(())
}

/// Match fallback_frame_limited's first-stage 1920-pixel cap on both axes,
/// preserve-aspect and force-divisible-by-two sizing. The legacy image reader
/// then applies its separate 1920x1080 ImageCrate thumbnail; the GPU path
/// performs the same second stage on encoded RGB after plane scaling.
fn legacy_fallback_scale_dimensions(width: u32, height: u32) -> Result<[u32; 2]> {
    if width < 2 || height < 2 || width > 8192 || height > 8192 {
        return Err(error(
            "GPU_UNSUPPORTED",
            "media.analysis.dimensions",
            "FFmpeg fallback dimensions are outside the GPU scaler bounds",
        ));
    }
    let ratio = (1920.0 / f64::from(width))
        .min(1920.0 / f64::from(height))
        .min(1.0);
    let even_at_most = |source: u32| -> u32 {
        let scaled = (f64::from(source) * ratio).round().max(2.0) as u32;
        (scaled.div_ceil(2) * 2).min(source & !1).clamp(2, 1920)
    };
    Ok([even_at_most(width), even_at_most(height)])
}

#[cfg(test)]
pub fn analysis_decoded_frame(
    item: &ProjectItem,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<(crate::gpu_media::DecodedRaster, FrameIdentity)> {
    if item.kind != "video" {
        return Err(fail(
            "The packed shot-analysis source path currently supports video only",
        ));
    }
    time.validated()?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "media.analysis",
            "frame analysis was cancelled",
        ));
    }
    let fingerprint = fingerprint(item)?;
    let path = item
        .path
        .as_deref()
        .ok_or_else(|| fail("File source required"))?;
    let temp_dir = std::env::temp_dir().join(format!(
        "afs-analysis-packed-{}-{}-{}",
        std::process::id(),
        MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    ));
    create_private_pdf_payload_dir(&temp_dir).map_err(fail)?;
    let out = temp_dir.join("frame.png");
    let result = (|| {
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "media.analysis",
                "frame analysis was cancelled",
            ));
        }
        // Call the one-shot AVFoundation helper directly. `run_helper("frame")`
        // may substitute an FFmpeg frame after a PTS mismatch, which would hide
        // the source identity from the GPU analysis path.
        let response = run_native_helper_cancelable_limited(
            &[
                "frame".into(),
                path.into(),
                time.num.to_string(),
                time.den.to_string(),
                out.display().to_string(),
            ],
            cancelled,
            16 * 1024,
        )
        .map_err(|failure| {
            if failure.code == "CANCELLED" {
                error(
                    "RENDER_SUPERSEDED",
                    "media.analysis",
                    "frame analysis was cancelled",
                )
            } else {
                failure
            }
        })?;
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "media.analysis",
                "frame analysis was cancelled",
            ));
        }
        let metadata: serde_json::Value = serde_json::from_slice(&response).map_err(fail)?;
        let pts: Time = serde_json::from_value(metadata["pts"].clone()).map_err(fail)?;
        let pts = pts.validated()?;
        let full_size = [
            metadata["fullWidth"]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| fail("Missing or invalid source width"))?,
            metadata["fullHeight"]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| fail("Missing or invalid source height"))?,
        ];
        let pixel_aspect = metadata["pixelAspect"]
            .as_f64()
            .ok_or_else(|| fail("Missing pixel aspect"))?;
        if full_size.contains(&0)
            || full_size.iter().any(|value| *value > 16384)
            || !pixel_aspect.is_finite()
            || (pixel_aspect - 1.0).abs() > 1e-6
        {
            return Err(fail(
                "Tracking currently requires square-pixel footage with supported dimensions",
            ));
        }
        let png_metadata = std::fs::symlink_metadata(&out).map_err(fail)?;
        if !png_metadata.file_type().is_file()
            || png_metadata.len() == 0
            || png_metadata.len() > 128 * 1024 * 1024
        {
            return Err(fail("Native frame PNG is not a bounded regular file"));
        }
        let mut reader = image::ImageReader::open(&out)
            .map_err(fail)?
            .with_guessed_format()
            .map_err(fail)?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        let decoded = reader.decode().map_err(fail)?;
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "media.analysis",
                "frame analysis was cancelled",
            ));
        }
        let response_size = [
            metadata["width"]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| fail("Missing or invalid decoded frame width"))?,
            metadata["height"]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| fail("Missing or invalid decoded frame height"))?,
        ];
        if response_size != [decoded.width(), decoded.height()] {
            return Err(fail(
                "Decoded PNG dimensions do not match the native frame response",
            ));
        }
        if decoded.color().bits_per_pixel() / u16::from(decoded.color().channel_count()) != 8
            || !matches!(decoded.color().channel_count(), 3 | 4)
        {
            return Err(fail(
                "AVFoundation shot analysis requires decoded 8-bit RGB or RGBA PNG data",
            ));
        }
        let packed = crate::gpu_media::DecodedRaster::from_dynamic_image(&decoded, true)?;
        let analysis_size =
            crate::gpu_particle_pixels::legacy_thumbnail_dimensions(packed.width, packed.height)
                .ok_or_else(|| fail("Decoded frame dimensions are invalid"))?;
        if fingerprint != self::fingerprint(item)? {
            return Err(fail("Source changed while decoding"));
        }
        Ok((
            packed,
            FrameIdentity {
                requested: time,
                pts,
                full_size,
                analysis_size,
                pixel_aspect,
                fingerprint,
            },
        ))
    })();
    let _ = std::fs::remove_dir_all(temp_dir);
    result
}

pub fn analysis_frame(item: &ProjectItem, time: Time) -> Result<(Arc<Raster>, FrameIdentity)> {
    let fingerprint = fingerprint(item)?;
    let path = item
        .path
        .as_deref()
        .ok_or_else(|| fail("File source required"))?;
    let (r, pts, full_size, pixel_aspect) = if item.kind == "video" {
        let out = std::env::temp_dir().join(format!(
            "afs-analysis-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let result = (|| {
            let bytes = run_helper(&[
                "frame".into(),
                path.into(),
                time.num.to_string(),
                time.den.to_string(),
                out.display().to_string(),
            ])?;
            let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(fail)?;
            let pts: Time = serde_json::from_value(v["pts"].clone()).map_err(fail)?;
            let pts = pts.validated()?;
            let size = [
                v["fullWidth"]
                    .as_u64()
                    .ok_or_else(|| fail("Missing source width"))? as u32,
                v["fullHeight"]
                    .as_u64()
                    .ok_or_else(|| fail("Missing source height"))? as u32,
            ];
            let aspect = v["pixelAspect"]
                .as_f64()
                .ok_or_else(|| fail("Missing pixel aspect"))?;
            Ok((Arc::new(image_raster(&out)?), pts, size, aspect))
        })();
        let _ = std::fs::remove_file(out);
        result?
    } else if item.kind == "image" {
        let size = if native_artwork(Path::new(path)) {
            let r = raster(item, time)?;
            (r.width, r.height)
        } else {
            image::image_dimensions(path).map_err(fail)?
        };
        (raster(item, time)?, time, [size.0, size.1], 1.)
    } else {
        return Err(fail("Tracking supports decoded video and still images"));
    };
    if full_size.contains(&0)
        || full_size.iter().any(|v| *v > 16384)
        || !pixel_aspect.is_finite()
        || (pixel_aspect - 1.).abs() > 1e-6
    {
        return Err(fail(
            "Tracking currently requires square-pixel footage with supported dimensions",
        ));
    }
    if fingerprint != self::fingerprint(item)? {
        return Err(fail("Source changed while decoding"));
    }
    let identity = FrameIdentity {
        requested: time,
        pts,
        full_size,
        analysis_size: [r.width, r.height],
        pixel_aspect,
        fingerprint,
    };
    Ok((r, identity))
}

#[cfg(test)]
mod gpu_shot_source_bridge_tests {
    use super::*;

    #[cfg(unix)]
    fn fake_frame_server(directory: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let helper = directory.join("fake-afs-movie");
        std::fs::write(&helper, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
        helper
    }

    #[cfg(unix)]
    fn fake_session(directory: &Path, body: &str) -> (ExactPngFrameSession, PathBuf) {
        let helper = fake_frame_server(directory, body);
        let mut session = ExactPngFrameSession::default();
        session.helper_override = Some(helper.clone());
        (session, helper)
    }

    #[cfg(unix)]
    fn fake_source(directory: &Path) -> PathBuf {
        let source = directory.join("source.bin");
        std::fs::write(&source, b"original source bytes").unwrap();
        source
    }

    #[cfg(unix)]
    fn fake_exact_response() -> &'static str {
        r#"{"status":"exact","pts":{"num":0,"den":1},"requested":{"num":0,"den":1}}"#
    }

    fn motion_item() -> ProjectItem {
        ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("examples/media/Motion.mp4")
                    .display()
                    .to_string(),
            ),
            duration: None,
            id: "shot-source-test".into(),
            name: "Motion.mp4".into(),
            kind: "video".into(),
            size: [512.0, 512.0],
            color_linear: [1.0; 4],
        }
    }

    #[test]
    fn packed_shot_decode_cancellation_is_checked_before_native_io() {
        let cancelled = || true;
        let result = analysis_decoded_frame(&motion_item(), Time::new(0, 1).unwrap(), &cancelled);
        assert_eq!(
            result
                .expect_err("cancelled encoded source decode fails")
                .code,
            "RENDER_SUPERSEDED"
        );
    }

    #[test]
    fn encoded_shot_adapter_cancellation_is_checked_before_native_io() {
        let cancelled = || true;
        let result =
            analysis_encoded_frame_gpu(&motion_item(), Time::new(0, 1).unwrap(), &cancelled);
        let failure = match result {
            Ok(_) => panic!("cancelled source adapter must not produce a frame"),
            Err(failure) => failure,
        };
        assert_eq!(failure.code, "RENDER_SUPERSEDED");
    }

    #[cfg(unix)]
    #[test]
    fn exact_png_session_waits_for_natural_legacy_exit_after_stdout_eof() -> Result<()> {
        let directory = std::env::temp_dir().join(format!(
            "afs-shot-helper-eof-grace-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        create_private_pdf_payload_dir(&directory).map_err(fail)?;
        let result = (|| {
            let source = fake_source(&directory);
            let marker = directory.join("stdout-closed");
            let marker_arg = marker.display().to_string();
            let (mut legacy, _) = fake_session(
                &directory,
                &format!(
                    "IFS= read -r request; exec 1>&-; touch '{marker_arg}'; sleep 0.05; echo 'Unknown operation' >&2; exit 1"
                ),
            );
            let output = directory.join("legacy.png");
            let fallback = legacy.frame(
                &source,
                Time::new(0, 1)?,
                &output,
                "test-source-identity",
                &|| false,
            )?;
            assert!(
                fallback.is_none(),
                "recognized legacy helper uses fallback route"
            );
            assert!(
                marker.is_file(),
                "fake helper closed stdout before delayed exit"
            );
            assert!(
                legacy.process.is_none(),
                "legacy helper was joined and reaped"
            );
            assert!(!output.exists());

            for (name, trailer) in [
                (
                    "wrong-exit",
                    "IFS= read -r request; exec 1>&-; sleep 0.02; echo 'Unknown operation' >&2; exit 7",
                ),
                (
                    "wrong-marker",
                    "IFS= read -r request; exec 1>&-; sleep 0.02; echo 'Not the legacy marker' >&2; exit 1",
                ),
            ] {
                let subdir = directory.join(name);
                create_private_pdf_payload_dir(&subdir).map_err(fail)?;
                let source = fake_source(&subdir);
                let (mut session, _) = fake_session(&subdir, trailer);
                let failure = session
                    .frame(
                        &source,
                        Time::new(0, 1)?,
                        &subdir.join("frame.png"),
                        "test-source-identity",
                        &|| false,
                    )
                    .expect_err("only exact marker plus natural exit status 1 is compatible");
                assert_eq!(failure.code, "MEDIA_PROTOCOL_ERROR");
                assert!(session.process.is_none());
            }

            let slow_dir = directory.join("grace-expired");
            create_private_pdf_payload_dir(&slow_dir).map_err(fail)?;
            let source = fake_source(&slow_dir);
            let (mut slow, _) = fake_session(
                &slow_dir,
                "IFS= read -r request; exec 1>&-; sleep 1; echo 'Unknown operation' >&2; exit 1",
            );
            let failure = slow
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &slow_dir.join("frame.png"),
                    "test-source-identity",
                    &|| false,
                )
                .expect_err("a helper still alive after the grace is not legacy evidence");
            assert_eq!(failure.code, "MEDIA_PROTOCOL_ERROR");
            assert!(slow.process.is_none(), "grace-expired helper is reaped");

            let cancel_dir = directory.join("cancel");
            create_private_pdf_payload_dir(&cancel_dir).map_err(fail)?;
            let source = fake_source(&cancel_dir);
            let marker = cancel_dir.join("stdout-closed");
            let marker_arg = marker.display().to_string();
            let (mut session, _) = fake_session(
                &cancel_dir,
                &format!(
                    "IFS= read -r request; exec 1>&-; sleep 0.05; touch '{marker_arg}'; sleep 0.5; echo 'Unknown operation' >&2; exit 1"
                ),
            );
            let failure = session
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &cancel_dir.join("frame.png"),
                    "test-source-identity",
                    &|| marker.is_file(),
                )
                .expect_err("cancellation during the natural-exit grace must remain cancellation");
            assert_eq!(failure.code, "CANCELLED");
            assert!(session.process.is_none(), "cancelled helper is reaped");
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(directory);
        result
    }

    #[cfg(unix)]
    #[test]
    fn exact_png_session_rejects_malformed_and_oversized_protocol_output() -> Result<()> {
        let directory = std::env::temp_dir().join(format!(
            "afs-shot-helper-protocol-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        create_private_pdf_payload_dir(&directory).map_err(fail)?;
        let result = (|| {
            for (name, body) in [
                ("malformed", "while IFS= read -r request; do echo not-json; done".to_owned()),
                (
                    "oversized",
                    "while IFS= read -r request; do head -c 16385 /dev/zero | tr '\\000' x; echo; done"
                        .to_owned(),
                ),
            ] {
                let subdir = directory.join(name);
                create_private_pdf_payload_dir(&subdir).map_err(fail)?;
                let source = fake_source(&subdir);
                let (mut session, _) = fake_session(&subdir, &body);
                let output = subdir.join("frame.png");
                let failure = session
                    .frame(
                        &source,
                        Time::new(0, 1)?,
                        &output,
                        "test-source-identity",
                        &|| false,
                    )
                    .expect_err("malformed helper output must fail closed");
                assert_eq!(failure.code, "MEDIA_PROTOCOL_ERROR");
                assert!(session.process.is_none(), "failed helper must be reaped");
            }
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(directory);
        result
    }

    #[cfg(unix)]
    #[test]
    fn exact_png_session_accepts_only_a_valid_statusless_legacy_record_as_fallback() -> Result<()> {
        let directory = std::env::temp_dir().join(format!(
            "afs-shot-helper-legacy-record-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        create_private_pdf_payload_dir(&directory).map_err(fail)?;
        let result = (|| {
            let source = fake_source(&directory);
            let output = directory.join("legacy.png");
            let response = r#"{"pts":{"num":0,"den":1},"fullWidth":320,"fullHeight":180,"width":320,"height":180,"pixelAspect":1.0}"#;
            let body = format!(
                "touch '{}'
while IFS= read -r request; do printf '%s\n' '{}'; done",
                output.display(),
                response
            );
            let (mut legacy, _) = fake_session(&directory, &body);
            assert!(legacy
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &output,
                    "test-source-identity",
                    &|| false,
                )?
                .is_none());
            assert!(!output.exists(), "legacy server PNG must never be trusted");
            assert!(legacy.process.is_none());

            let subdir = directory.join("malformed");
            create_private_pdf_payload_dir(&subdir).map_err(fail)?;
            let source = fake_source(&subdir);
            let (mut malformed, _) = fake_session(
                &subdir,
                "while IFS= read -r request; do echo '{\"pts\":{\"num\":0,\"den\":1}}'; done",
            );
            let failure = malformed
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &subdir.join("malformed.png"),
                    "test-source-identity",
                    &|| false,
                )
                .expect_err("an incomplete statusless record must fail closed");
            assert_eq!(failure.code, "MEDIA_PROTOCOL_ERROR");
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(directory);
        result
    }

    #[cfg(unix)]
    #[test]
    fn oversized_frame_request_is_rejected_before_helper_start() -> Result<()> {
        let directory = std::env::temp_dir().join(format!(
            "afs-shot-helper-oversized-request-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        create_private_pdf_payload_dir(&directory).map_err(fail)?;
        let result = (|| {
            let source = fake_source(&directory);
            let marker = directory.join("started");
            let (mut session, _) = fake_session(
                &directory,
                &format!(
                    "touch '{}'\nwhile IFS= read -r request; do :; done",
                    marker.display()
                ),
            );
            let oversized_output = PathBuf::from(format!("/tmp/{}", "x".repeat(20_000)));
            let failure = session
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &oversized_output,
                    "test-source-identity",
                    &|| false,
                )
                .expect_err("oversized request must be rejected");
            assert!(failure.message.contains("request exceeds limit"));
            assert!(!marker.exists(), "invalid input must not start a child");
            assert!(session.process.is_none());
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(directory);
        result
    }

    #[cfg(unix)]
    #[test]
    fn exact_png_session_recognizes_only_the_legacy_unknown_operation_exit() -> Result<()> {
        let directory = std::env::temp_dir().join(format!(
            "afs-shot-helper-compat-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        create_private_pdf_payload_dir(&directory).map_err(fail)?;
        let result = (|| {
            let source = fake_source(&directory);
            let (mut old, _) = fake_session(&directory, "echo 'Unknown operation' >&2; exit 1");
            assert!(old
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &directory.join("old.png"),
                    "test-source-identity",
                    &|| false,
                )?
                .is_none());

            let subdir = directory.join("malformed-error");
            create_private_pdf_payload_dir(&subdir).map_err(fail)?;
            let source = fake_source(&subdir);
            let (mut current, _) = fake_session(
                &subdir,
                "while IFS= read -r request; do echo '{\"error\":\"Unknown operation\"}'; done",
            );
            let failure = current
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &subdir.join("current.png"),
                    "test-source-identity",
                    &|| false,
                )
                .expect_err("a structured helper error is not a legacy protocol marker");
            assert_eq!(failure.code, "MEDIA_PROTOCOL_ERROR");

            let subdir = directory.join("status-disappears");
            create_private_pdf_payload_dir(&subdir).map_err(fail)?;
            let source = fake_source(&subdir);
            let response = r#"{"pts":{"num":0,"den":1},"fullWidth":320,"fullHeight":180,"width":320,"height":180,"pixelAspect":1.0}"#;
            let body = format!(
                "IFS= read -r request; printf '%s\n' '{}'; IFS= read -r request; printf '%s\n' '{}'",
                fake_exact_response(),
                response
            );
            let (mut regressed, _) = fake_session(&subdir, &body);
            assert!(regressed
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &subdir.join("first.png"),
                    "test-source-identity",
                    &|| false,
                )?
                .is_some());
            let failure = regressed
                .frame(
                    &source,
                    Time::new(1, 1)?,
                    &subdir.join("second.png"),
                    "test-source-identity",
                    &|| false,
                )
                .expect_err("a status-less reply after protocol confirmation is fatal");
            assert_eq!(failure.code, "MEDIA_PROTOCOL_ERROR");
            assert!(regressed.process.is_none());

            let subdir = directory.join("extra-output");
            create_private_pdf_payload_dir(&subdir).map_err(fail)?;
            let source = fake_source(&subdir);
            let (mut noisy, _) = fake_session(
                &subdir,
                &format!(
                    "while IFS= read -r request; do printf '%s\\n' '{}'; printf '%s\\n' '{}'; done",
                    fake_exact_response(),
                    fake_exact_response()
                ),
            );
            let first = noisy.frame(
                &source,
                Time::new(0, 1)?,
                &subdir.join("first.png"),
                "test-source-identity",
                &|| false,
            );
            std::thread::sleep(Duration::from_millis(150));
            let second = noisy.frame(
                &source,
                Time::new(0, 1)?,
                &subdir.join("second.png"),
                "test-source-identity",
                &|| false,
            );
            assert!(first.is_err() || second.is_err());
            assert!(
                noisy.process.is_none(),
                "extra response must stop the helper"
            );
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(directory);
        result
    }

    #[cfg(unix)]
    #[test]
    fn exact_png_session_cancellation_source_replacement_and_drop_release_child() -> Result<()> {
        use std::cell::Cell;
        use std::os::unix::fs::PermissionsExt;

        let directory = std::env::temp_dir().join(format!(
            "afs-shot-helper-lifecycle-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        create_private_pdf_payload_dir(&directory).map_err(fail)?;
        let result = (|| {
            let source = fake_source(&directory);
            let (mut stalled, _) = fake_session(
                &directory,
                "IFS= read -r request; IFS= read -r never_received",
            );
            let checks = Cell::new(0usize);
            let failure = stalled
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &directory.join("cancelled.png"),
                    "test-source-identity",
                    &|| {
                        checks.set(checks.get() + 1);
                        checks.get() > 1
                    },
                )
                .expect_err("request cancelled while waiting on helper response");
            assert_eq!(failure.code, "CANCELLED");
            assert!(
                stalled.process.is_none(),
                "cancelled helper must be killed and reaped"
            );

            let response_body = format!(
                "while IFS= read -r request; do printf '%s\\n' '{}'; done",
                fake_exact_response()
            );
            let (mut session, helper) = fake_session(&directory, &response_body);
            let output = directory.join("frame.png");
            assert!(session
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &output,
                    "test-source-identity",
                    &|| false,
                )?
                .is_some());
            let process_id = session
                .process
                .as_ref()
                .expect("helper remains available after valid response")
                .child
                .id();
            let helper_identity = session
                .process
                .as_ref()
                .expect("helper remains available after valid response")
                .helper_identity
                .clone();

            // Replacing the already-running helper must stop this job's server.
            std::fs::write(&helper, "#!/bin/sh\necho replacement\n").map_err(fail)?;
            std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700))
                .map_err(fail)?;
            let failure = session
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &directory.join("after-tool-change.png"),
                    "test-source-identity",
                    &|| false,
                )
                .expect_err("changed helper binary must invalidate the session");
            assert_eq!(failure.code, "MEDIA_CHANGED_DURING_READ");
            assert!(session.process.is_none());
            assert_ne!(
                helper_identity,
                fingerprint_file_identity(&std::fs::metadata(&helper).map_err(fail)?)?
            );

            drop(session);
            let still_alive = Command::new("/bin/kill")
                .args(["-0", &process_id.to_string()])
                .status()
                .map_err(fail)?
                .success();
            assert!(
                !still_alive,
                "dropping the session must reap its helper child"
            );

            let source_dir = directory.join("source-replacement");
            create_private_pdf_payload_dir(&source_dir).map_err(fail)?;
            let source = fake_source(&source_dir);
            let (mut source_session, _) = fake_session(
                &source_dir,
                &format!(
                    "while IFS= read -r request; do printf '%s\\n' '{}'; done",
                    fake_exact_response()
                ),
            );
            assert!(source_session
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &source_dir.join("first.png"),
                    "stable-source-fingerprint",
                    &|| false,
                )?
                .is_some());
            std::fs::write(&source, b"replacement with different length").map_err(fail)?;
            let failure = source_session
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &source_dir.join("second.png"),
                    "stable-source-fingerprint",
                    &|| false,
                )
                .expect_err("source replacement must invalidate an active session");
            assert_eq!(failure.code, "MEDIA_CHANGED_DURING_READ");
            assert!(source_session.process.is_none());

            let reset_dir = directory.join("reset");
            create_private_pdf_payload_dir(&reset_dir).map_err(fail)?;
            let source = fake_source(&reset_dir);
            let (mut reset_session, _) = fake_session(
                &reset_dir,
                &format!(
                    "while IFS= read -r request; do printf '%s\\n' '{}'; done",
                    fake_exact_response()
                ),
            );
            assert!(reset_session
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &reset_dir.join("before-reset.png"),
                    "reset-source",
                    &|| false,
                )?
                .is_some());
            let reset_pid = reset_session
                .process
                .as_ref()
                .expect("reset test helper starts")
                .child
                .id();
            reset_session.reset();
            assert!(reset_session.process.is_none());
            let still_alive = Command::new("/bin/kill")
                .args(["-0", &reset_pid.to_string()])
                .status()
                .map_err(fail)?
                .success();
            assert!(!still_alive, "reset must terminate its helper child");

            // A descendant that inherits the helper pipes must also be killed,
            // otherwise joining stdout/stderr readers can hang during reset.
            let descendant_dir = directory.join("descendant");
            create_private_pdf_payload_dir(&descendant_dir).map_err(fail)?;
            let source = fake_source(&descendant_dir);
            let marker = descendant_dir.join("descendant-survived");
            let body = format!(
                "(sleep 1; touch '{}') &\nwhile IFS= read -r request; do printf '%s\n' '{}'; done",
                marker.display(),
                fake_exact_response()
            );
            let (mut descendant_session, _) = fake_session(&descendant_dir, &body);
            assert!(descendant_session
                .frame(
                    &source,
                    Time::new(0, 1)?,
                    &descendant_dir.join("frame.png"),
                    "descendant-source",
                    &|| false,
                )?
                .is_some());
            descendant_session.reset();
            std::thread::sleep(Duration::from_millis(1200));
            assert!(
                !marker.exists(),
                "reset must kill descendants that inherited helper pipes"
            );
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(directory);
        result
    }

    #[test]
    #[ignore = "requires host Metal GPU and the native Movie helper; compares the exact legacy shot signature bytes"]
    fn native_packed_shot_source_matches_legacy_oriented_png_analysis() -> Result<()> {
        let item = motion_item();
        for time in [Time::new(0, 1)?, Time::new(1, 24)?, Time::new(19, 12)?] {
            let legacy = analysis_frame(&item, time)?;
            let cancelled = || false;
            let (decoded, identity) = analysis_decoded_frame(&item, time, &cancelled)?;
            assert_eq!(
                identity, legacy.1,
                "frame identity at requested time {time:?}"
            );
            let frame = crate::gpu_media::upload_legacy_thumbnail_analysis_cached_cancelable(
                &format!(
                    "shot-source:{}:{}/{}",
                    identity.fingerprint, identity.pts.num, identity.pts.den
                ),
                &decoded,
                identity.pts,
                &|| false,
            )?;
            let gpu = frame.as_frame().readback_image()?;
            assert_eq!([gpu.width, gpu.height], identity.analysis_size);
            for y in 0..36usize {
                for x in 0..64usize {
                    let px = ((2 * x + 1) * legacy.0.width as usize / 128)
                        .min(legacy.0.width as usize - 1);
                    let py = ((2 * y + 1) * legacy.0.height as usize / 72)
                        .min(legacy.0.height as usize - 1);
                    let cpu_offset = (py * legacy.0.width as usize + px) * 4;
                    let gpu_offset = py * gpu.width as usize + px;
                    for channel in 0..3 {
                        let gpu_code = (gpu.pixels[gpu_offset][channel] * 255.0).round() as u8;
                        assert_eq!(
                            gpu_code,
                            legacy.0.rgba[cpu_offset + channel],
                            "RGB signature ({x},{y}) at {time:?}, channel {channel}"
                        );
                    }
                }
            }
        }
        Ok(())
    }

    fn make_30fps_shot_item(directory: &Path) -> Result<ProjectItem> {
        use std::process::Command;

        let clip = directory.join("fixture-30fps.mp4");
        let ffmpeg = media_tool("AFS_FFMPEG", "ffmpeg")
            .ok_or_else(|| fail("FFmpeg is required for the 30 fps source fixture"))?;
        let generated = Command::new(ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=30:duration=1",
                "-frames:v",
                "30",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-video_track_timescale",
                "30000",
                "-y",
            ])
            .arg(&clip)
            .output()
            .map_err(fail)?;
        if !generated.status.success() || !clip.is_file() {
            return Err(fail(String::from_utf8_lossy(&generated.stderr)));
        }
        let mut item = motion_item();
        item.path = Some(clip.display().to_string());
        item.id = "shot-source-30fps-test".into();
        item.name = "30 fps source-selection fixture".into();
        Ok(item)
    }

    #[test]
    #[ignore = "requires FFmpeg, the native Movie helper, and host Metal; exercises 30 fps source selection against 24 fps requests"]
    fn native_packed_shot_source_matches_legacy_for_30fps_clip_at_24fps_requests() -> Result<()> {
        let token = format!(
            "afs-shot-30fps-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let directory = std::env::temp_dir().join(token);
        create_private_pdf_payload_dir(&directory).map_err(fail)?;
        let result = (|| {
            let item = make_30fps_shot_item(&directory)?;
            // These requests fall between frame boundaries in a 30 fps source.
            // Compare the actual native PTS and the final GPU analysis codes to
            // the established legacy decode path; never rewrite native PTS to
            // make the cache identity appear equivalent.
            for time in [Time::new(1, 24)?, Time::new(5, 24)?, Time::new(1, 12)?] {
                let legacy = analysis_frame(&item, time)?;
                let (decoded, identity) = analysis_decoded_frame(&item, time, &|| false)?;
                eprintln!(
                    "30fps source oracle requested={time:?} legacy_pts={:?} native_pts={:?} full={:?} analysis={:?}",
                    legacy.1.pts, identity.pts, identity.full_size, identity.analysis_size
                );
                assert_eq!(
                    identity, legacy.1,
                    "source identity for 30 fps request {time:?}"
                );
                let (resident, resident_identity) =
                    analysis_encoded_frame_gpu(&item, time, &|| false)?;
                assert_eq!(
                    resident_identity, legacy.1,
                    "resident adapter identity for 30 fps request {time:?}"
                );
                let resident_image = resident.as_frame().readback_image()?;
                assert_eq!(
                    [resident_image.width, resident_image.height],
                    [legacy.0.width, legacy.0.height]
                );
                for (index, expected) in legacy.0.rgba.chunks_exact(4).enumerate() {
                    for (channel, expected_code) in expected.iter().enumerate().take(3) {
                        let actual = (resident_image.pixels[index][channel] * 255.0).round() as u8;
                        assert_eq!(actual, *expected_code, "resident fallback RGB byte index {index}, channel {channel}, request {time:?}");
                    }
                }
                let frame = crate::gpu_media::upload_legacy_thumbnail_analysis_cached_cancelable(
                    &format!(
                        "shot-source:{}:{}/{}",
                        identity.fingerprint, identity.pts.num, identity.pts.den
                    ),
                    &decoded,
                    identity.pts,
                    &|| false,
                )?;
                let gpu = frame.as_frame().readback_image()?;
                assert_eq!([gpu.width, gpu.height], identity.analysis_size);
                assert_eq!([gpu.width, gpu.height], [legacy.0.width, legacy.0.height]);
                for (index, expected) in legacy.0.rgba.chunks_exact(4).enumerate() {
                    for (channel, expected_code) in expected.iter().enumerate().take(3) {
                        let actual = (gpu.pixels[index][channel] * 255.0).round() as u8;
                        assert_eq!(actual, *expected_code, "30 fps source RGB byte index {index}, channel {channel}, request {time:?}");
                    }
                }
            }
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(directory);
        result
    }

    fn make_tagged_30fps_shot_item(directory: &Path) -> Result<ProjectItem> {
        use std::process::Command;

        let clip = directory.join("fixture-30fps-bt709-limited-left.mp4");
        let ffmpeg = media_tool("AFS_FFMPEG", "ffmpeg")
            .ok_or_else(|| fail("FFmpeg is required for the tagged 30 fps source fixture"))?;
        let generated = Command::new(ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=30:duration=1",
                "-frames:v",
                "30",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-chroma_sample_location",
                "left",
                "-x264-params",
                "colorprim=bt709:transfer=bt709:colormatrix=bt709",
                "-video_track_timescale",
                "30000",
                "-y",
            ])
            .arg(&clip)
            .output()
            .map_err(fail)?;
        if !generated.status.success() || !clip.is_file() {
            return Err(fail(String::from_utf8_lossy(&generated.stderr)));
        }

        let ffprobe = media_tool("AFS_FFPROBE", "ffprobe")
            .ok_or_else(|| fail("ffprobe is required to verify tagged fixture metadata"))?;
        let mut probe_command = Command::new(ffprobe);
        probe_command.args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,pix_fmt,color_range,color_space,color_primaries,color_transfer,chroma_location",
            "-of",
            "json",
        ]);
        probe_command.arg(&clip);
        let probe = run_media_tool_bounded(
            &mut probe_command,
            64 * 1024,
            &|| false,
            Duration::from_secs(10),
        )?;
        if !probe.status.success() {
            return Err(fail(String::from_utf8_lossy(&probe.stderr)));
        }
        let metadata: serde_json::Value = serde_json::from_slice(&probe.stdout).map_err(fail)?;
        let streams = metadata["streams"]
            .as_array()
            .ok_or_else(|| fail("ffprobe returned no tagged fixture streams array"))?;
        if streams.len() != 1 {
            return Err(fail(format!(
                "expected one tagged fixture video stream, got {}",
                streams.len()
            )));
        }
        let stream = &streams[0];
        let actual = (
            stream["width"].as_u64(),
            stream["height"].as_u64(),
            stream["pix_fmt"].as_str(),
            stream["color_range"].as_str(),
            stream["color_space"].as_str(),
            stream["color_primaries"].as_str(),
            stream["color_transfer"].as_str(),
            stream["chroma_location"].as_str(),
        );
        let expected = (
            Some(320),
            Some(180),
            Some("yuv420p"),
            Some("tv"),
            Some("bt709"),
            Some("bt709"),
            Some("bt709"),
            Some("left"),
        );
        if actual != expected {
            return Err(fail(format!(
                "tagged fixture metadata mismatch: actual={actual:?}, expected={expected:?}"
            )));
        }

        let mut item = motion_item();
        item.path = Some(clip.display().to_string());
        item.id = "shot-source-30fps-bt709-test".into();
        item.name = "30 fps BT.709 limited left-sited source fixture".into();
        Ok(item)
    }

    #[test]
    #[ignore = "requires FFmpeg, the native Movie helper, and host Metal; validates production exact-PTS session fallback against legacy full RGBA bytes"]
    fn native_packed_shot_production_session_matches_legacy_at_30fps_24fps_requests() -> Result<()>
    {
        let token = format!(
            "afs-shot-30fps-production-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let directory = std::env::temp_dir().join(token);
        create_private_pdf_payload_dir(&directory).map_err(fail)?;
        let result = (|| {
            let item = make_tagged_30fps_shot_item(&directory)?;
            let mut session = ExactPngFrameSession::default();
            for time in [Time::new(1, 24)?, Time::new(5, 24)?, Time::new(1, 12)?] {
                let legacy = analysis_frame(&item, time)?;
                let (resident, identity) =
                    analysis_encoded_frame_gpu_with_session(&item, time, &|| false, &mut session)?;
                assert_eq!(identity, legacy.1, "production source identity at {time:?}");
                let image = resident.as_frame().readback_image()?;
                assert_eq!(
                    [image.width, image.height],
                    [legacy.0.width, legacy.0.height],
                    "production extent at {time:?}"
                );
                assert_eq!(image.pixels.len() * 4, legacy.0.rgba.len());
                for (index, (pixel, expected)) in image
                    .pixels
                    .iter()
                    .zip(legacy.0.rgba.chunks_exact(4))
                    .enumerate()
                {
                    assert!(
                        pixel.iter().all(|value| value.is_finite() && (0.0..=1.0).contains(value)),
                        "production RGBA float pixel outside finite normalized range at request {time:?}, pixel {index}: {pixel:?}"
                    );
                    for (channel, expected_code) in expected.iter().enumerate() {
                        let actual = (pixel[channel] * 255.0).round() as u8;
                        assert_eq!(
                            actual, *expected_code,
                            "production RGBA byte at request {time:?}, pixel {index}, channel {channel}"
                        );
                    }
                }
            }
            drop(session);
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(directory);
        result
    }

    #[test]
    #[ignore = "requires FFmpeg and the rebuilt native Movie helper; verifies persistent exact-PNG parity across ordered, repeated, rewind, and B-frame/VFR requests"]
    fn native_exact_png_session_matches_one_shot_for_ordered_bframe_vfr_requests() -> Result<()> {
        use std::process::Command;

        let token = format!(
            "afs-shot-frame-session-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let directory = std::env::temp_dir().join(token);
        create_private_pdf_payload_dir(&directory).map_err(fail)?;
        let clip = directory.join("fixture-bframe-vfr.mp4");
        let result = (|| {
            let ffmpeg = media_tool("AFS_FFMPEG", "ffmpeg")
                .ok_or_else(|| fail("FFmpeg is required for the persistent frame fixture"))?;
            let generated = Command::new(ffmpeg)
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=320x180:rate=30:duration=1",
                    "-vf",
                    "setpts='if(lt(N,10),N*2,N*3)'",
                    "-fps_mode",
                    "vfr",
                    "-frames:v",
                    "20",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "medium",
                    "-bf",
                    "3",
                    "-pix_fmt",
                    "yuv420p",
                    "-video_track_timescale",
                    "30000",
                    "-y",
                ])
                .arg(&clip)
                .output()
                .map_err(fail)?;
            if !generated.status.success() || !clip.is_file() {
                return Err(fail(String::from_utf8_lossy(&generated.stderr)));
            }

            // The sequence deliberately includes forward seeks, repeats,
            // and rewinds. The source has reordered H.264 pictures and VFR
            // presentation times, so equality here verifies that the
            // persistent AVAssetImageGenerator path keeps one-shot selection
            // semantics instead of relying on decode-order adjacency.
            let times = [
                Time::new(0, 1)?,
                Time::new(1, 15)?,
                Time::new(1, 15)?,
                Time::new(2, 15)?,
                Time::new(1, 30)?,
                Time::new(1, 5)?,
                Time::new(1, 15)?,
            ];
            let helper =
                crate::movie::helper().ok_or_else(|| fail("native Movie helper unavailable"))?;
            let path = clip.as_path();
            let identity = gpu_source_cache_key(path)?;
            let source_fingerprint = fingerprint(&ProjectItem {
                path: Some(clip.display().to_string()),
                path_geometry: None,
                primitive: None,
                shape: None,
                duration: None,
                id: "frame-session-fixture".into(),
                name: "fixture-bframe-vfr.mp4".into(),
                kind: "video".into(),
                size: [320.0, 180.0],
                color_linear: [1.0; 4],
            })?;
            let mut session = ExactPngFrameSession::default();
            for (index, requested) in times.into_iter().enumerate() {
                let persistent_png = directory.join(format!("persistent-{index}.png"));
                let oneshot_png = directory.join(format!("oneshot-{index}.png"));
                let persistent_json = session
                    .frame(
                        path,
                        requested,
                        &persistent_png,
                        &source_fingerprint,
                        &|| false,
                    )?
                    .ok_or_else(|| {
                        fail("current helper did not provide the persistent frame protocol")
                    })?;
                let oneshot_json = run_native_helper_cancelable_limited(
                    &[
                        "frame-if-exact".into(),
                        path.display().to_string(),
                        requested.num.to_string(),
                        requested.den.to_string(),
                        oneshot_png.display().to_string(),
                    ],
                    &|| false,
                    EXACT_FRAME_SERVER_LINE_LIMIT as u64,
                )?;
                let persistent_value: serde_json::Value =
                    serde_json::from_slice(&persistent_json).map_err(fail)?;
                let oneshot_value: serde_json::Value =
                    serde_json::from_slice(&oneshot_json).map_err(fail)?;
                assert_eq!(
                    persistent_value["status"], oneshot_value["status"],
                    "persistent exact status at request {requested:?}"
                );
                assert_eq!(
                    persistent_value["pts"], oneshot_value["pts"],
                    "persistent selected PTS at request {requested:?}"
                );
                assert_eq!(persistent_value["fullWidth"], oneshot_value["fullWidth"]);
                assert_eq!(persistent_value["fullHeight"], oneshot_value["fullHeight"]);
                if persistent_value["status"] == "exact" {
                    assert_eq!(
                        std::fs::read(&persistent_png).map_err(fail)?,
                        std::fs::read(&oneshot_png).map_err(fail)?,
                        "persistent PNG bytes at request {requested:?}"
                    );
                } else {
                    assert_eq!(persistent_value["status"], "pts-mismatch");
                    assert!(!persistent_png.exists());
                    assert!(!oneshot_png.exists());
                }
                let current = gpu_source_cache_key(path)?;
                assert_eq!(current, identity, "source identity changed during fixture");
                assert_eq!(persistent_value["requested"], oneshot_value["requested"]);
                let helper_now = helper.canonicalize().map_err(fail)?;
                assert!(helper_now.is_file());
            }
            drop(session);
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(directory);
        result
    }

    #[test]
    #[ignore = "requires FFmpeg and the rebuilt native Movie helper; checks early exact-PTS rejection and accepted-frame compatibility"]
    fn native_exact_pts_rejects_without_png_and_preserves_accepted_frame_bytes() -> Result<()> {
        let token = format!(
            "afs-shot-exact-pts-{}-{}",
            std::process::id(),
            MEDIA_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let directory = std::env::temp_dir().join(token);
        create_private_pdf_payload_dir(&directory).map_err(fail)?;
        let result = (|| {
            let legacy_helper = std::env::var_os("AFS_MOVIE_LEGACY_HELPER")
                .map(PathBuf::from)
                .ok_or_else(|| {
                    fail("AFS_MOVIE_LEGACY_HELPER must name the pinned pre-change helper")
                })?;
            if !legacy_helper.is_file() {
                return Err(fail("Pinned legacy Movie helper is missing"));
            }
            let motion = motion_item();
            let source = PathBuf::from(
                motion
                    .path
                    .as_ref()
                    .ok_or_else(|| fail("fixture path missing"))?,
            );
            let mut persistent_legacy = ExactPngFrameSession::default();
            persistent_legacy.helper_override = Some(legacy_helper.clone());
            let old_server_output = directory.join("legacy-server-output.png");
            let old_server = persistent_legacy.frame(
                &source,
                Time::new(0, 1)?,
                &old_server_output,
                "legacy-helper-source",
                &|| false,
            )?;
            assert!(
                old_server.is_none(),
                "pinned status-less server must select one-shot compatibility"
            );
            assert!(!old_server_output.exists());
            assert!(persistent_legacy.process.is_none());

            let run_pinned = |args: &[String]| -> Result<Vec<u8>> {
                let output = Command::new(&legacy_helper)
                    .args(args)
                    .output()
                    .map_err(fail)?;
                if !output.status.success() {
                    return Err(fail(String::from_utf8_lossy(&output.stderr)));
                }
                Ok(output.stdout)
            };
            // For timestamps the 24 fps source selects exactly, the opt-in
            // command must preserve both the pinned old helper's and this
            // fresh helper's legacy PNG bytes and exact actual PTS.
            let motion = motion_item();
            for (index, time) in [Time::new(0, 1)?, Time::new(1, 24)?, Time::new(19, 12)?]
                .into_iter()
                .enumerate()
            {
                let pinned = directory.join(format!("pinned-{index}.png"));
                let legacy = directory.join(format!("legacy-{index}.png"));
                let exact = directory.join(format!("exact-{index}.png"));
                let base = [
                    motion
                        .path
                        .as_ref()
                        .ok_or_else(|| fail("fixture path missing"))?
                        .clone(),
                    time.num.to_string(),
                    time.den.to_string(),
                ];
                let legacy_json = run_native_helper_cancelable_limited(
                    &[
                        "frame".into(),
                        base[0].clone(),
                        base[1].clone(),
                        base[2].clone(),
                        legacy.display().to_string(),
                    ],
                    &|| false,
                    16 * 1024,
                )?;
                let pinned_json = run_pinned(&[
                    "frame".into(),
                    base[0].clone(),
                    base[1].clone(),
                    base[2].clone(),
                    pinned.display().to_string(),
                ])?;
                let exact_json = run_native_helper_cancelable_limited(
                    &[
                        "frame-if-exact".into(),
                        base[0].clone(),
                        base[1].clone(),
                        base[2].clone(),
                        exact.display().to_string(),
                    ],
                    &|| false,
                    16 * 1024,
                )?;
                let legacy_metadata: serde_json::Value =
                    serde_json::from_slice(&legacy_json).map_err(fail)?;
                let pinned_metadata: serde_json::Value =
                    serde_json::from_slice(&pinned_json).map_err(fail)?;
                let exact_metadata: serde_json::Value =
                    serde_json::from_slice(&exact_json).map_err(fail)?;
                assert_eq!(legacy_metadata["pts"], exact_metadata["pts"]);
                assert_eq!(legacy_metadata["pts"], pinned_metadata["pts"]);
                assert_eq!(exact_metadata["status"], "exact");
                assert_eq!(
                    std::fs::read(&pinned).map_err(fail)?,
                    std::fs::read(&legacy).map_err(fail)?
                );
                assert_eq!(
                    std::fs::read(&legacy).map_err(fail)?,
                    std::fs::read(&exact).map_err(fail)?
                );
            }

            // On a 30 fps stream the 1/24 request lands between samples. The
            // new operation returns the selected PTS without encoding a PNG;
            // the old operation remains available as the compatibility oracle.
            let ffmpeg = media_tool("AFS_FFMPEG", "ffmpeg")
                .ok_or_else(|| fail("FFmpeg is required for the 30 fps exact-PTS fixture"))?;
            let clip = directory.join("fixture-30fps.mp4");
            let generated = Command::new(ffmpeg)
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=320x180:rate=30:duration=1",
                    "-frames:v",
                    "30",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-pix_fmt",
                    "yuv420p",
                    "-video_track_timescale",
                    "30000",
                    "-y",
                ])
                .arg(&clip)
                .output()
                .map_err(fail)?;
            if !generated.status.success() || !clip.is_file() {
                return Err(fail(String::from_utf8_lossy(&generated.stderr)));
            }
            let rejected = directory.join("rejected.png");
            let exact_json = run_native_helper_cancelable_limited(
                &[
                    "frame-if-exact".into(),
                    clip.display().to_string(),
                    "1".into(),
                    "24".into(),
                    rejected.display().to_string(),
                ],
                &|| false,
                16 * 1024,
            )?;
            let exact_metadata: serde_json::Value =
                serde_json::from_slice(&exact_json).map_err(fail)?;
            assert_eq!(exact_metadata["status"], "pts-mismatch");
            assert_eq!(
                exact_metadata["requested"],
                serde_json::json!({"num": 1, "den": 24})
            );
            let selected: Time =
                serde_json::from_value(exact_metadata["pts"].clone()).map_err(fail)?;
            assert!(same_rational_time(selected.validated()?, Time::new(1, 30)?));
            assert!(
                !rejected.exists(),
                "a rejected PTS must return before PNG creation"
            );

            let legacy = directory.join("legacy-ceil.png");
            let legacy_json = run_native_helper_cancelable_limited(
                &[
                    "frame".into(),
                    clip.display().to_string(),
                    "1".into(),
                    "24".into(),
                    legacy.display().to_string(),
                ],
                &|| false,
                16 * 1024,
            )?;
            let legacy_metadata: serde_json::Value =
                serde_json::from_slice(&legacy_json).map_err(fail)?;
            assert_eq!(legacy_metadata["pts"], exact_metadata["pts"]);
            assert!(legacy.is_file());
            let pinned = directory.join("pinned-ceil.png");
            let pinned_json = run_pinned(&[
                "frame".into(),
                clip.display().to_string(),
                "1".into(),
                "24".into(),
                pinned.display().to_string(),
            ])?;
            let pinned_metadata: serde_json::Value =
                serde_json::from_slice(&pinned_json).map_err(fail)?;
            assert_eq!(pinned_metadata["pts"], legacy_metadata["pts"]);
            assert_eq!(
                std::fs::read(&pinned).map_err(fail)?,
                std::fs::read(&legacy).map_err(fail)?
            );
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(directory);
        result
    }
}

#[cfg(all(test, unix))]
mod fingerprint_replacement_identity_tests {
    use super::fingerprint;
    use crate::document::ProjectItem;
    use std::{
        fs::{self, File, FileTimes},
        os::unix::fs::MetadataExt,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn same_length_same_mtime_atomic_replacement_gets_new_fingerprint() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-fingerprint-replacement-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        let replacement = root.join("replacement.mp4");
        fs::write(&source, b"alpha-video-bytes").unwrap();
        let original_metadata = fs::metadata(&source).unwrap();
        let original_time = original_metadata.modified().unwrap();
        let original_inode = original_metadata.ino();
        let item = ProjectItem {
            primitive: None,
            path_geometry: None,
            shape: None,
            id: "fingerprint-replacement-test".into(),
            name: "replacement".into(),
            kind: "video".into(),
            size: [1., 1.],
            color_linear: [1.; 4],
            path: Some(source.display().to_string()),
            duration: None,
        };
        let before = fingerprint(&item).unwrap();

        fs::write(&replacement, b"bravo-video-bytes").unwrap();
        File::open(&replacement)
            .unwrap()
            .set_times(FileTimes::new().set_modified(original_time))
            .unwrap();
        assert_eq!(
            fs::metadata(&replacement).unwrap().len(),
            original_metadata.len()
        );
        assert_eq!(
            fs::metadata(&replacement).unwrap().modified().unwrap(),
            original_time
        );
        fs::rename(&replacement, &source).unwrap();
        assert_ne!(fs::metadata(&source).unwrap().ino(), original_inode);

        let after = fingerprint(&item).unwrap();
        assert_ne!(
            after, before,
            "same-size replacement must invalidate fingerprint cache"
        );
        let _ = fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod ffmpeg_video_primaries_tests {
    use super::{
        ffmpeg_video_matrix_code, ffmpeg_video_primaries_code, FFMPEG_VIDEO_STREAM_ENTRIES,
    };

    #[test]
    fn ffmpeg_primaries_keep_unknown_709_2020_and_other_tags_distinct() {
        assert_eq!(ffmpeg_video_primaries_code(None), 0);
        assert_eq!(ffmpeg_video_primaries_code(Some("unknown")), 0);
        assert_eq!(ffmpeg_video_primaries_code(Some("bt709")), 1);
        assert_eq!(ffmpeg_video_primaries_code(Some("bt2020")), 2);
        assert_eq!(ffmpeg_video_primaries_code(Some("smpte432")), 3);
        assert_eq!(ffmpeg_video_primaries_code(Some("smpte431")), 7);
    }

    #[test]
    fn rgb_layouts_do_not_interpret_yuv_matrix_or_infer_primaries() {
        assert_eq!(ffmpeg_video_matrix_code(Some("gbr"), true).unwrap(), 0);
        assert_eq!(ffmpeg_video_matrix_code(Some("bt2020nc"), true).unwrap(), 0);
        assert_eq!(ffmpeg_video_matrix_code(None, true).unwrap(), 0);
        assert_eq!(ffmpeg_video_matrix_code(Some("bt709"), false).unwrap(), 1);
        assert_eq!(
            ffmpeg_video_matrix_code(Some("bt2020nc"), false).unwrap(),
            2
        );
        assert_eq!(ffmpeg_video_primaries_code(Some("bt709")), 1);
        assert_eq!(ffmpeg_video_primaries_code(Some("bt2020")), 2);
        assert_eq!(ffmpeg_video_primaries_code(None), 0);
    }

    #[test]
    fn ffprobe_stream_query_requests_color_primaries() {
        assert!(FFMPEG_VIDEO_STREAM_ENTRIES
            .split(',')
            .any(|field| field == "color_primaries"));
    }
}
