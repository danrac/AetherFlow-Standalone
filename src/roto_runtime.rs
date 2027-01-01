//! Private resident inference child. Requests/results are versioned; no network or project scripts.
use crate::{
    document::{Document, ProjectItem},
    media,
    roto::{self, Frame, Object},
};
#[cfg(test)]
use image::GenericImageView;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
type R<T> = std::result::Result<T, String>;
struct AcceptedSeed {
    ordinal: u32,
    size: [u32; 2],
    selection: Vec<u8>,
    alpha16_le: Vec<u8>,
}

struct Worker {
    child: Child,
    input: ChildStdin,
    output: mpsc::Receiver<Value>,
    diagnostic: Arc<Mutex<std::collections::VecDeque<String>>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
static WORKER: OnceLock<Mutex<Option<Worker>>> = OnceLock::new();

// Keep only a few RGB24 readbacks, not decoded 4K frames or Metal textures.
// The native cache still owns texture/decoder eviction; this avoids re-running
// bounded preparation for every correction on an unchanged frame.
const PREPARED_ROTO_FRAME_LIMIT: usize = 8;
#[derive(Clone)]
struct PreparedFrameCacheEntry {
    key: String,
    rgb: crate::gpu_analysis::PreparedAnalysisRgb8,
    identity: media::FrameIdentity,
    primed_in_viewer: bool,
}
static PREPARED_ROTO_FRAMES: OnceLock<Mutex<std::collections::VecDeque<PreparedFrameCacheEntry>>> =
    OnceLock::new();

// Playback resubmits the exact painted anchor and prefix to SAM for temporal
// context. Holding only eight normalized frames forces this forward replay to
// evict and re-prepare itself. Keep one bounded, verified live subject's span;
// ordinary scrub/paint priming retains its small independent LRU.
const PLAYBACK_PREPARED_LIMIT: usize = roto::MAX_SPAN as usize;
#[derive(Clone, PartialEq, Eq)]
struct PlaybackScope {
    session: u64,
    composition: String,
    layer: String,
    subject: String,
    generation: String,
    fingerprint: String,
}
#[derive(Default)]
struct PlaybackPrepared {
    scope: Option<PlaybackScope>,
    frames: std::collections::VecDeque<PreparedFrameCacheEntry>,
}
impl PlaybackPrepared {
    fn bind(&mut self, scope: &PlaybackScope) {
        if self.scope.as_ref() != Some(scope) {
            self.frames.clear();
            self.scope = Some(scope.clone());
        }
    }

    fn contains(&self, scope: &PlaybackScope, time: crate::document::Time) -> bool {
        self.scope.as_ref() == Some(scope)
            && self.frames.iter().any(|entry| entry.identity.requested == time)
    }

    fn get(&mut self, scope: &PlaybackScope, time: crate::document::Time) -> Option<PreparedFrameCacheEntry> {
        if self.scope.as_ref() != Some(scope) { return None; }
        let i = self.frames.iter().position(|entry| entry.identity.requested == time)?;
        let entry = self.frames.remove(i)?;
        self.frames.push_back(entry.clone());
        Some(entry)
    }

    fn insert(&mut self, scope: &PlaybackScope, entry: PreparedFrameCacheEntry) {
        if self.scope.as_ref() != Some(scope) || entry.key != scope.generation
            || entry.identity.fingerprint != scope.fingerprint
            || entry.rgb.rgb.len() > 512*512*3
        { return; }
        self.frames.retain(|previous| previous.identity.requested != entry.identity.requested);
        if self.frames.len() >= PLAYBACK_PREPARED_LIMIT { self.frames.pop_front(); }
        self.frames.push_back(entry);
    }
}
static PLAYBACK_PREPARED: OnceLock<Mutex<PlaybackPrepared>> = OnceLock::new();

fn exact_cached_for_playback(scope: &PlaybackScope, time: crate::document::Time) -> bool {
    PLAYBACK_PREPARED.get().and_then(|cache| cache.lock().ok())
        .is_some_and(|cache| cache.contains(scope,time))
        || PREPARED_ROTO_FRAMES.get().and_then(|cache| cache.lock().ok()).is_some_and(|cache| {
            cache.iter().any(|frame| frame.key == scope.generation
                && frame.identity.fingerprint == scope.fingerprint && frame.identity.requested == time)
        })
}

fn prepare_playback_frame(
    item: &ProjectItem, time: crate::document::Time, cancel: &AtomicBool, scope: &PlaybackScope,
) -> R<(crate::gpu_analysis::PreparedAnalysisRgb8, media::FrameIdentity)> {
    let path = Path::new(item.path.as_deref().ok_or("File source required")?);
    let guard = || -> R<()> {
        if cancel.load(Ordering::Acquire)
            || media::gpu_source_cache_key(path).map_err(|error| error.to_string())? != scope.generation
        { return Err("Roto playback source changed or the request was cancelled".into()); }
        Ok(())
    };
    guard()?;
    let cache = PLAYBACK_PREPARED.get_or_init(|| Mutex::new(PlaybackPrepared::default()));
    if let Some(hit) = cache.lock().ok().and_then(|mut cache| cache.get(scope,time)) {
        guard()?;
        return Ok((hit.rgb, hit.identity));
    }
    let (rgb, identity) = prepare_gpu_roto_analysis_frame(item, time, cancel)?;
    guard()?;
    if let Ok(mut cache) = cache.lock() {
        cache.insert(scope,PreparedFrameCacheEntry {
            key: scope.generation.clone(), rgb: rgb.clone(), identity: identity.clone(),
            primed_in_viewer: false,
        });
    }
    Ok((rgb, identity))
}

/// The signed worker uses an existing mask only for refine-only, the seed,
/// or a frame with foreground/background prompts. Unpainted propagation
/// prefix frames otherwise unnecessarily decoded/converted/transfer it.
fn playback_requires_prior(refine_only: bool, frame: i64, seed: i64, strokes: &[roto::Stroke]) -> bool {
    refine_only || frame == seed || strokes.iter().any(|stroke| stroke.frame == frame
        && matches!(stroke.mode.as_str(), "foreground" | "background"))
}

fn current_playback_matte(
    frame: &roto::Frame, revision: u64, identity: &media::FrameIdentity,
    check_assets: impl FnOnce() -> R<bool>,
) -> R<bool> {
    if frame.revision != revision || frame.absent || frame.frozen
        || frame.size != identity.analysis_size || frame.identity != *identity
    { return Ok(false); }
    check_assets()
}

fn prepare_gpu_roto_analysis_frame(
    item: &ProjectItem,
    requested_time: crate::document::Time,
    cancelled: &AtomicBool,
) -> R<(crate::gpu_analysis::PreparedAnalysisRgb8, media::FrameIdentity)> {
    prepare_gpu_roto_analysis_frame_inner(item, requested_time, cancelled, None)
}

fn prepare_gpu_roto_analysis_frame_inner(
    item: &ProjectItem,
    requested_time: crate::document::Time,
    cancelled: &AtomicBool,
    expected_prime: Option<(&str, [u32; 2])>,
) -> R<(
    crate::gpu_analysis::PreparedAnalysisRgb8,
    media::FrameIdentity,
)> {
    let began = Instant::now();
    let priming = expected_prime.is_some();
    let cancel = || cancelled.load(Ordering::Acquire);
    let path = Path::new(item.path.as_deref().ok_or("File source required")?);
    let key = media::gpu_source_cache_key(path).map_err(|e| e.to_string())?;
    let fingerprint = media::fingerprint_cancelable(item, &cancel).map_err(|e| e.to_string())?;
    let cache = PREPARED_ROTO_FRAMES.get_or_init(|| Mutex::new(Default::default()));
    let cached = if let Ok(mut entries) = cache.lock() {
        let matching = entries.iter().position(|p| p.key == key
            && p.identity.fingerprint == fingerprint && p.identity.requested == requested_time);
        matching.and_then(|index| entries.remove(index)).map(|entry| {
            let result = (entry.rgb.clone(), entry.identity.clone(), entry.primed_in_viewer);
            entries.push_back(entry);
            result
        })
    } else { None };
    if cancel() {
        return Err("Cancelled while preparing GPU analysis pixels".into());
    }
    if let Some((rgb, identity, primed)) = cached {
        if media::gpu_source_cache_key(path).map_err(|e| e.to_string())? != key || cancel() {
            return Err("Source changed or the prepared Roto frame was cancelled".into());
        }
        if primed && !priming {
            crate::roto_broker::local_roto_stage("viewer_primed_frame_hit", began.elapsed(), true);
        }
        return Ok((rgb, identity));
    }
    let result = prepare_gpu_roto_analysis_frame_with_decoder(
        item,
        requested_time,
        cancelled,
        |path, time, cancel| media::decode_gpu_video_source_with_key_cancelable(path, time, cancel),
    )?;
    if result.1.fingerprint != fingerprint
        || media::gpu_source_cache_key(path).map_err(|e| e.to_string())? != key
        || cancel()
    {
        return Err("Source changed or was cancelled while preparing GPU analysis pixels".into());
    }
    if expected_prime.is_some_and(|(expected, size)| {
        result.1.fingerprint != expected || result.1.full_size != size
    }) {
        return Err("Prepared Roto frame did not match the current viewer subject".into());
    }
    if result.0.rgb.len() <= 512 * 512 * 3 {
        if let Ok(mut entries) = cache.lock() {
            entries.retain(|p| p.key != key || p.identity.requested != requested_time);
            if entries.len() == PREPARED_ROTO_FRAME_LIMIT {
                entries.pop_front();
            }
            entries.push_back(PreparedFrameCacheEntry {
                key, rgb: result.0.clone(), identity: result.1.clone(), primed_in_viewer: priming,
            });
        }
    }
    Ok(result)
}

/// Opportunistically fill the existing exact, bounded RGB cache after the
/// first Roto Layer Viewer source draw. No helper/media job is submitted here.
pub fn prime_roto_viewer_analysis_frame(
    item: &ProjectItem, time: crate::document::Time, expected_fingerprint: &str,
    expected_size: [u32; 2], cancel: &AtomicBool,
) {
    static SINGLE_PRIME: Mutex<()> = Mutex::new(());
    let Ok(_exclusive) = SINGLE_PRIME.try_lock() else { return; };
    let began = Instant::now();
    let cancelled = || cancel.load(Ordering::Acquire);
    if cancelled() || !matches!(item.kind.as_str(), "image" | "video")
        || !media::fingerprint_cancelable(item, &cancelled).is_ok_and(|fingerprint| {
            fingerprint == expected_fingerprint
        })
    {
        return;
    }
    if let Ok((_, identity)) = prepare_gpu_roto_analysis_frame_inner(item, time, cancel, Some((expected_fingerprint, expected_size))) {
        if !cancelled() && identity.fingerprint == expected_fingerprint && identity.full_size == expected_size {
            crate::roto_broker::local_roto_stage("viewer_prime_frame", began.elapsed(), true);
        }
    }
}

fn prepare_gpu_roto_analysis_frame_with_decoder(
    item: &ProjectItem,
    requested_time: crate::document::Time,
    cancelled: &AtomicBool,
    decode_video: impl Fn(
        &Path,
        crate::document::Time,
        &dyn Fn() -> bool,
    ) -> crate::Result<(media::DecodedVideoFrame, String)>,
) -> R<(
    crate::gpu_analysis::PreparedAnalysisRgb8,
    media::FrameIdentity,
)> {
    let fingerprint = media::fingerprint_cancelable(item, &|| cancelled.load(Ordering::Acquire)).map_err(|error| error.to_string())?;
    let path = Path::new(item.path.as_deref().ok_or("File source required")?);
    let prepared = match item.kind.as_str() {
        "image" => {
            let (decoded, key) =
                media::decode_gpu_source_with_key(path).map_err(|error| error.to_string())?;
            let dimensions = [decoded.width, decoded.height];
            let source = crate::gpu_analysis::AnalysisSource {
                decode_identity: key,
                requested_time,
                actual_pts: requested_time,
                full_dimensions: dimensions,
                pixel_aspect: 1.0,
                orientation_degrees: 0,
                orientation_applied: true,
                decoder: "image-rs".to_owned(),
            };
            crate::gpu_analysis::prepare_rgb8(&decoded, source, cancelled)
                .map_err(|error| error.to_string())?
        }
        "video" => {
            let (decoded, key) =
                decode_video(path, requested_time, &|| cancelled.load(Ordering::Acquire))
                    .map_err(|error| error.to_string())?;
            let source = crate::gpu_analysis::AnalysisSource {
                decode_identity: key,
                requested_time,
                actual_pts: decoded.pts,
                full_dimensions: decoded.full_size,
                pixel_aspect: decoded.pixel_aspect,
                // The planar video conversion applies the source rotation
                // as it creates the resident analysis-sized frame.
                orientation_degrees: 0,
                orientation_applied: true,
                decoder: decoded.decoder.clone(),
            };
            crate::gpu_analysis::prepare_video_rgb8_bounded(&decoded, source, 512, cancelled)
                .map_err(|error| error.to_string())?
        }
        _ => return Err("Roto supports decoded video and still images".into()),
    };
    if cancelled.load(Ordering::Acquire) {
        return Err("Cancelled while preparing GPU analysis pixels".into());
    }
    if media::fingerprint_cancelable(item, &|| cancelled.load(Ordering::Acquire)).map_err(|error| error.to_string())? != fingerprint {
        return Err("Source changed while preparing GPU analysis pixels".into());
    }
    let identity = media::FrameIdentity {
        requested: requested_time,
        pts: prepared.source.actual_pts,
        full_size: prepared.source.full_dimensions,
        analysis_size: [prepared.width, prepared.height],
        pixel_aspect: prepared.source.pixel_aspect,
        fingerprint,
    };
    Ok((prepared, identity))
}

fn load_prior_mask_gpu(path: &Path, width: u32, height: u32, cancelled: &AtomicBool) -> R<Vec<u8>> {
    let decoded = media::decode_gpu_source(path).map_err(|_| "Invalid segmentation estimate")?;
    crate::gpu_analysis::resize_mask_nearest(&decoded, [width, height], cancelled)
        .map_err(|error| format!("Could not resize prior segmentation on GPU: {error}"))
}
/// Read-only process inspection. Does not start inference or claim model residency.
pub fn process_status() -> &'static str {
    let Some(worker) = WORKER.get() else {
        return "Stopped";
    };
    let Ok(mut guard) = worker.try_lock() else {
        return "Busy";
    };
    let Some(worker) = guard.as_mut() else {
        return "Stopped";
    };
    match worker.child.try_wait() {
        Ok(None) => "Running",
        Ok(Some(_)) => "Exited",
        Err(_) => "Status unavailable",
    }
}
pub fn model_directory() -> R<PathBuf> {
    if let Some(path) = crate::runtime_locations::library_subdirectory("roto-model")? {
        return Ok(path);
    }
    if let Some(path) = crate::app_profile::local_test_path("roto-model") {
        return Ok(path);
    }
    if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("AetherFlow/roto-model"))
    } else {
        std::env::var_os("HOME")
            .map(|p| PathBuf::from(p).join("Library/Application Support/AetherFlow/roto-model"))
    }
    .ok_or("Application data directory unavailable".into())
}
fn runtime_location() -> R<PathBuf> {
    let name = if cfg!(target_os = "windows") {
        "afs-roto/afs-roto.exe"
    } else {
        "afs-roto/afs-roto"
    };
    let path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("Application path missing")?
        .join(name);
    let resources = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("Application path missing")?
        .join("../Resources")
        .join(name);
    if cfg!(target_os = "macos") && resources.is_file() {
        return Ok(resources);
    }
    if path.is_file() {
        return Ok(path);
    }
    if let Ok(root) = std::env::var("AETHERFLOW_ROTO_DEVELOPMENT_ROOT") {
        let p = PathBuf::from(root).join("out/roto-runtime").join(name);
        if p.is_file() {
            return Ok(p);
        }
    }
    Err("Install the packaged AetherFlow Roto runtime first".into())
}
const MODEL_FILE: &str = "sam2.1_hiera_small.pt";
const MODEL_BYTES: u64 = 184_416_285;
#[derive(Clone, Debug)]
pub struct ModelCopy {
    pub origin: &'static str,
    pub path: PathBuf,
    pub bytes: u64,
    pub active: bool,
    pub removable: bool,
}
fn copies(candidates: Vec<(&'static str, PathBuf)>) -> Vec<ModelCopy> {
    let mut found = vec![];
    for (origin, path) in candidates {
        if let Ok(metadata) = std::fs::metadata(&path) {
            if metadata.is_file() {
                let removable = origin == "Imported"
                    && std::fs::symlink_metadata(&path).is_ok_and(|m| !m.file_type().is_symlink());
                found.push(ModelCopy {
                    origin,
                    path,
                    bytes: metadata.len(),
                    active: found.is_empty(),
                    removable,
                });
            }
        }
    }
    found
}

fn bound_model_copy(path: &Path) -> Vec<ModelCopy> {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return Vec::new();
    };
    if !metadata.file_type().is_file() || metadata.len() != MODEL_BYTES {
        return Vec::new();
    }
    vec![ModelCopy {
        origin: "Runtime Manager",
        path: path.to_path_buf(),
        bytes: metadata.len(),
        active: true,
        removable: false,
    }]
}

fn model_copies_for_binding(
    bound: Option<PathBuf>,
    fallback_candidates: Vec<(&'static str, PathBuf)>,
) -> Vec<ModelCopy> {
    match bound {
        Some(path) => bound_model_copy(&path),
        None => copies(fallback_candidates),
    }
}

pub fn model_copies() -> R<Vec<ModelCopy>> {
    let bound = crate::runtime_locations::component_binding(
        crate::runtime_locations::ComponentId::RotoSamSmall,
    )?;
    let candidates = if bound.is_none() {
        let executable = std::env::current_exe().map_err(|e| e.to_string())?;
        let parent = executable.parent().ok_or("Application path missing")?;
        let mut candidates = vec![("Imported", model_directory()?.join(MODEL_FILE))];
        if cfg!(target_os = "macos") {
            candidates.push((
                "Bundled",
                parent.join("../Resources/roto-model").join(MODEL_FILE),
            ));
        }
        candidates.push(("Bundled", parent.join("roto-model").join(MODEL_FILE)));
        if let Ok(root) = std::env::var("AETHERFLOW_ROTO_DEVELOPMENT_ROOT") {
            candidates.push((
                "Development",
                PathBuf::from(root).join(".tooling/roto").join(MODEL_FILE),
            ));
        }
        candidates
    } else {
        Vec::new()
    };
    Ok(model_copies_for_binding(bound, candidates))
}
/// Resolve the standard local checkpoint for the enrolled model-free broker.
/// A configured binding is authoritative; invalid bindings never fall back.
#[cfg(target_os = "macos")]
pub fn open_verified_broker_checkpoint(external: bool) -> R<Option<std::fs::File>> {
    open_verified_broker_checkpoint_controlled(external, &AtomicBool::new(false))
}
#[cfg(target_os = "macos")]
pub(crate) fn open_verified_broker_checkpoint_controlled(
    external: bool, cancel: &AtomicBool,
) -> R<Option<std::fs::File>> {
    use crate::runtime_locations::{self, ComponentId};
    runtime_locations::ensure_component_enabled(ComponentId::RotoSamSmall)?;
    let path = match runtime_locations::component_binding(ComponentId::RotoSamSmall)? {
        Some(path) => path,
        None if external => {
            let installed = model_directory()?.join(MODEL_FILE);
            if !installed.is_file() {
                return Err("The verified local Roto checkpoint is missing".into());
            }
            installed
        }
        None => return Ok(None),
    };
    runtime_locations::verified_roto_model_file_controlled(&path, cancel).map(Some)
}
pub fn location() -> R<(PathBuf, PathBuf)> {
    let runtime = runtime_location()?;
    let model = model_copies()?
        .into_iter()
        .next()
        .ok_or("Import the approved offline SAM 2.1 model package")?;
    Ok((runtime, model.path))
}
fn remove_imported_at(directory: &Path) -> R<()> {
    let path = directory.join(MODEL_FILE);
    let metadata = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !metadata.file_type().is_file() {
        return Err("Imported model is not a regular file; remove it manually".into());
    }
    std::fs::remove_file(path).map_err(|e| e.to_string())
}
/// Explicit filesystem action; document undo does not restore deleted model bytes.
pub fn remove_imported_model() -> R<()> {
    let mutex = WORKER.get_or_init(|| Mutex::new(None));
    let mut guard = mutex
        .try_lock()
        .map_err(|_| "Roto runtime is busy; stop analysis first")?;
    *guard = None;
    remove_imported_at(&model_directory()?)
}
pub fn import_model(directory: &Path) -> R<()> {
    let library = crate::runtime_locations::library_root()?
        .ok_or("Choose a model library folder before importing Roto models")?;
    let destination = crate::runtime_locations::library_subdirectory("roto-model")?
        .ok_or("Choose a model library folder before importing Roto models")?;
    if destination != library.join("roto-model") {
        return Err("Configured Roto import path is inconsistent with the model library".into());
    }
    import_model_at(directory, &destination)
}
fn import_model_at(directory: &Path, destination: &Path) -> R<()> {
    let expected: Value = serde_json::from_str(include_str!("../native/roto/model-manifest.json"))
        .map_err(|e| e.to_string())?;
    let bytes = bounded_read(&directory.join("model-manifest.json"), 16384)?;
    if bytes.len() > 16384 {
        return Err("Model manifest too large".into());
    }
    let supplied: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if supplied != expected {
        return Err(
            "Unapproved model/config package; this build supports SAM 2.1 small only".into(),
        );
    }
    let bytes = bounded_read(&directory.join("sam2.1_hiera_small.pt"), 200 * 1024 * 1024)?;
    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    let destination_identity = std::fs::symlink_metadata(destination).map_err(|e| e.to_string())?;
    if destination_identity.file_type().is_symlink()
        || !destination_identity.is_dir()
        || destination.canonicalize().map_err(|e| e.to_string())? != destination
    {
        return Err("Roto model install folder must be a canonical real directory".into());
    }
    let temporary = destination.join(format!(
        "afs-model-import-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
    ));
    std::fs::create_dir(&temporary).map_err(|e| e.to_string())?;
    let _owned = Temp(temporary.clone());
    let path = temporary.join("checkpoint.pt");
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    let mutex = WORKER.get_or_init(|| Mutex::new(None));
    let mut guard = mutex.lock().map_err(|e| e.to_string())?;
    if guard.is_none() {
        *guard = Some(worker(None)?);
    }
    let token = format!(
        "verify-{}",
        temporary.file_name().unwrap().to_string_lossy()
    );
    let request = json!({"version":1,"id":token,"op":"verify_model","model":path});
    let w = guard.as_mut().unwrap();
    writeln!(w.input, "{request}")
        .and_then(|_| w.input.flush())
        .map_err(|e| e.to_string())?;
    let started = Instant::now();
    let result = loop {
        if started.elapsed() > Duration::from_secs(30) {
            *guard = None;
            return Err("Model verification timed out".into());
        }
        match guard
            .as_ref()
            .unwrap()
            .output
            .recv_timeout(Duration::from_millis(50))
        {
            Ok(v) if v["id"].as_str() == Some(&token) => break v,
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => {
                *guard = None;
                return Err("Model verification worker disconnected".into());
            }
        }
    };
    if result["stage"] != "verified" || result["sha256"] != expected["sha256"] {
        return Err(result["message"]
            .as_str()
            .unwrap_or("Model validation failed")
            .into());
    }
    std::fs::create_dir_all(destination).map_err(|e| e.to_string())?;
    crate::storage::atomic_write(
        &destination.join("sam2.1_hiera_small.pt"),
        &bytes,
        crate::storage::Fault::None,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
fn bounded_read(path: &Path, limit: usize) -> R<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err("Resource exceeds allowed size".into());
    }
    Ok(bytes)
}
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn worker(cancel: Option<&AtomicBool>) -> R<Worker> {
    let path = runtime_location()?;
    let mut child = Command::new(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let input = child.stdin.take().ok_or("Worker stdin unavailable")?;
    let stdout = child.stdout.take().ok_or("Worker stdout unavailable")?;
    let stderr = child.stderr.take().ok_or("Worker stderr unavailable")?;
    let diagnostic = Arc::new(Mutex::new(std::collections::VecDeque::new()));
    let history = diagnostic.clone();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        loop {
            let mut line = Vec::new();
            let Ok(n) = (&mut reader).take(4097).read_until(b'\n', &mut line) else {
                break;
            };
            if n == 0 {
                break;
            }
            let mut history = history.lock().unwrap();
            if history.len() == 16 {
                history.pop_front();
            }
            history.push_back(String::from_utf8_lossy(&line[..line.len().min(4096)]).into_owned());
        }
    });
    let (tx, rx) = mpsc::sync_channel(8);
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut line = Vec::new();
            let Ok(n) = (&mut reader)
                .take(1024 * 1024 + 1)
                .read_until(b'\n', &mut line)
            else {
                break;
            };
            if n == 0 || n > 1024 * 1024 {
                break;
            }
            if let Ok(v) = serde_json::from_slice::<Value>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    let w = Worker {
        child,
        input,
        output: rx,
        diagnostic,
    };
    let start = Instant::now();
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err("Cancelled during runtime initialization".into());
        }
        if start.elapsed() > Duration::from_secs(120) {
            return Err("Roto worker initialization timed out".into());
        }
        match w.output.recv_timeout(Duration::from_millis(50)) {
            Ok(ready) => {
                if ready["stage"] != "ready" || ready["version"] != 1 {
                    return Err("Roto runtime protocol mismatch".into());
                }
                return Ok(w);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => {
                return Err(format!(
                    "Roto worker failed to initialize: {}",
                    w.diagnostic
                        .lock()
                        .unwrap()
                        .back()
                        .cloned()
                        .unwrap_or_default()
                ));
            }
        }
    }
}
pub struct Completed {
    pub object: Object,
    pub assets: Vec<ProjectItem>,
    pub message: String,
}
pub struct Analysis<'a> {
    pub first: i64,
    pub last: i64,
    pub seed: i64,
    pub reverse: bool,
    pub device: &'a str,
    pub assets_dir: &'a Path,
}

/// MPS-only product implementation. Studio keeps source identity and decoded
/// media on the host; the helper receives only bounded raster bytes. Standard
/// Roto analysis routes here after the asynchronous capability check succeeds,
/// independent of the separate plug-in sandbox policy.
pub fn analyze_brokered(
    doc: &Document,
    object: Object,
    request: Analysis<'_>,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(String),
) -> R<Completed> {
    analyze_with_provisional(doc, object, request, cancel, progress, None)
}

/// Verified broker seed observer for a non-authoring Layer Viewer overlay.
/// Publishing is advisory and never changes seed acceptance or GPU refinement.
pub type ProvisionalObserver = Box<dyn Fn(Option<Arc<ProvisionalOverlay>>) + Send>;

pub struct ProvisionalOverlay {
    pub texture: Arc<crate::gpu_display::GpuDisplayTexture>,
    source: Arc<ProvisionalSource>,
}

struct ProvisionalSource {
    path: PathBuf,
    generation: media::FingerprintFileIdentity,
}

impl ProvisionalSource {
    fn unchanged(&self) -> bool {
        std::fs::metadata(&self.path).ok()
            .and_then(|meta| media::fingerprint_file_identity(&meta).ok())
            .is_some_and(|generation| generation == self.generation)
    }
}

impl ProvisionalOverlay {
    pub fn source_is_current(&self) -> bool {
        self.source.unchanged()
    }
}

pub fn analyze_with_provisional(
    doc: &Document,
    object: Object,
    request: Analysis<'_>,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(String),
    observer: Option<ProvisionalObserver>,
) -> R<Completed> {
    analyze_scoped(doc, object, request, cancel, progress, observer, None)
}

pub fn analyze_playback(
    doc: &Document,
    object: Object,
    request: Analysis<'_>,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(String),
    session: u64,
) -> R<Completed> {
    analyze_scoped(doc, object, request, cancel, progress, None, Some(session))
}

fn analyze_scoped(
    doc: &Document,
    mut object: Object,
    request: Analysis<'_>,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(String),
    observer: Option<ProvisionalObserver>,
    playback_session: Option<u64>,
) -> R<Completed> {
    crate::runtime_locations::ensure_component_enabled(
        crate::runtime_locations::ComponentId::RotoSamSmall,
    )?;
    static ACTIVE: Mutex<()> = Mutex::new(());
    let _active = ACTIVE
        .try_lock()
        .map_err(|_| "A Roto sandbox job is already active".to_owned())?;
    let Analysis {
        first,
        last,
        seed,
        reverse,
        device,
        assets_dir,
    } = request;
    if device != "mps" {
        return Err(
            "Strict Roto analysis requires the MPS GPU with operator fallback disabled".into(),
        );
    }
    if first < 0 || last < first || last - first >= roto::MAX_SPAN || seed < first || seed > last {
        return Err("Choose up to 48 frames containing the base frame".into());
    }
    if object.model != "sam2.1_hiera_small" || object.backend != roto::Backend::default() {
        return Err("The Roto broker only accepts the enrolled SAM 2.1 small MPS model".into());
    }
    if object
        .frames
        .iter()
        .any(|frame| frame.absent && (first..=last).contains(&frame.frame))
    {
        return Err("An authored Subject absent frame is a propagation boundary".into());
    }
    if object.source_size.contains(&0)
        || object
            .source_size
            .iter()
            .any(|dimension| *dimension > 16_384)
        || u64::from(object.source_size[0]) * u64::from(object.source_size[1]) > 4096u64 * 4096
    {
        return Err("Source dimensions exceed the Roto broker limit".into());
    }
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == object.layer)
        .ok_or("Layer deleted")?;
    if layer.source.as_deref() != Some(object.source.as_str())
        || doc.composition().id != object.composition
        || layer.timing != object.timing
        || doc.composition().fps != object.fps
    {
        return Err("Roto layer/source binding or timing changed".into());
    }
    if object
        .frames
        .iter()
        .any(|frame| frame.frozen && (first..=last).contains(&frame.frame))
    {
        return Err("Choose a span without frozen Roto frames".into());
    }
    let source = doc
        .assets
        .iter()
        .find(|asset| asset.id == object.source)
        .ok_or("Footage missing")?;
    let provisional_source = observer.as_ref().and_then(|_| {
        let path = PathBuf::from(source.path.as_deref()?);
        let generation = media::fingerprint_file_identity(&std::fs::metadata(&path).ok()?).ok()?;
        Some(Arc::new(ProvisionalSource { path, generation }))
    });
    if media::fingerprint(source).map_err(|error| error.to_string())? != object.fingerprint {
        return Err("Analysis source changed".into());
    }

    let playback_scope = playback_session.map(|session| -> R<_> {
        let path = Path::new(source.path.as_deref().ok_or("File source required")?);
        let scope = PlaybackScope {
            session, composition: object.composition.clone(), layer: object.layer.clone(),
            subject: object.id.clone(), generation: media::gpu_source_cache_key(path)
                .map_err(|error| error.to_string())?, fingerprint: object.fingerprint.clone(),
        };
        if let Ok(mut cache) = PLAYBACK_PREPARED.get_or_init(|| Mutex::new(PlaybackPrepared::default())).lock() {
            cache.bind(&scope);
        }
        Ok(scope)
    }).transpose()?;
    // The input loop used to derive this after building the full window, so
    // its length is simply the already validated frame span here.
    let refine_only = object.strokes.iter().rev().find(|stroke| stroke.frame == seed)
        .is_some_and(|stroke| matches!(stroke.mode.as_str(), "unknown" | "known_foreground" | "known_background"))
        && object.frames.iter().filter(|frame| (first..=last).contains(&frame.frame)).count()
            == (last - first + 1) as usize;
    let prepare_start=std::time::Instant::now();
    let mut input_frames = Vec::new();
    let mut retained_rgb = std::collections::BTreeMap::new();
    let mut identities = std::collections::BTreeMap::new();
    let mut dimensions = Vec::new();
    let mut next_prores_window = first;
    let mut eligible_prores_windows = source.kind == "video";
    for frame in first..=last {
        if cancel.load(Ordering::Acquire) {
            return Err("Cancelled while decoding".into());
        }
        progress(format!(
            "Decoding {} / {}",
            frame - first + 1,
            last - first + 1
        ));
        let time = crate::tracking::source_time(doc, &object.layer, frame)
            .map_err(|error| error.to_string())?;
        let prepared_hit = playback_scope.as_ref().is_some_and(|scope| exact_cached_for_playback(scope, time));
        if eligible_prores_windows && !prepared_hit && frame >= next_prores_window && frame < last {
            let path = Path::new(source.path.as_deref().ok_or("File source required")?);
            let times = (frame..=frame.saturating_add(3).min(last)).map(|index| {
                crate::tracking::source_time(doc, &object.layer, index)
            }).collect::<crate::Result<Vec<_>>>().map_err(|error| error.to_string())?;
            let uncached: Vec<_> = times.into_iter().take_while(|time| playback_scope.as_ref()
                .is_none_or(|scope| !exact_cached_for_playback(scope, *time))).collect();
            if uncached.len() >= 2 {
                let prepared = media::prefill_roto_prores_window(path, &uncached, &|| cancel.load(Ordering::Acquire))
                    .map_err(|error| error.to_string())?;
                eligible_prores_windows = prepared > 0;
                next_prores_window = frame.saturating_add(prepared as i64);
            }
        }
        let (prepared, identity) = if let Some(scope) = playback_scope.as_ref() {
            prepare_playback_frame(source, time, cancel.as_ref(), scope)?
        } else {
            prepare_gpu_roto_analysis_frame(source, time, cancel.as_ref())?
        };
        if identity.full_size != object.source_size || identity.fingerprint != object.fingerprint {
            return Err("Captured source identity does not match this Roto subject".into());
        }
        let (width, height) = (prepared.width, prepared.height);
        let rgb = prepared.rgb;
        let ordinal = u32::try_from(frame - first).map_err(|_| "Invalid frame ordinal")?;
        retained_rgb.insert(ordinal, rgb.clone());
        let prior_expected = playback_scope.is_none()
            || playback_requires_prior(refine_only, frame, seed, &object.strokes);
        let prior_mask = if let Some(old) = object.frames.iter().find(|old| old.frame == frame && prior_expected) {
            let asset = doc
                .assets
                .iter()
                .find(|asset| asset.id == old.segmentation)
                .and_then(|asset| asset.path.as_ref())
                .ok_or("Missing segmentation estimate")?;
            if roto::hash(Path::new(asset)).map_err(|error| error.to_string())?
                != old.segmentation_hash
            {
                return Err("Corrupt segmentation estimate".into());
            }
            let prior = load_prior_mask_gpu(Path::new(asset), width, height, cancel.as_ref())?;
            Some(prior)
        } else {
            None
        };
        input_frames.push(crate::roto_broker::InputFrame {
            ordinal,
            width,
            height,
            rgb,
            prior_mask,
        });
        dimensions.push((ordinal, width, height));
        identities.insert(frame, identity);
    }
    let wire_strokes =
        crate::roto_broker::wire_strokes(&object.strokes, first, object.source_size, &dimensions)
            .map_err(|_| "Roto prompts exceed the broker bounds")?;
    let seed_ordinal = u32::try_from(seed - first).map_err(|_| "Invalid seed ordinal")?;
    let expected = dimensions
        .iter()
        .filter(|(ordinal, _, _)| {
            refine_only
                || if reverse {
                    *ordinal <= seed_ordinal
                } else {
                    *ordinal >= seed_ordinal
                }
        })
        .copied()
        .collect::<Vec<_>>();
    let expected_count = expected.len();
    let retained_rgb = Arc::new(retained_rgb);
    let cached_priors = if refine_only {
        input_frames
            .iter()
            .filter_map(|frame| {
                frame
                    .prior_mask
                    .as_ref()
                    .map(|mask| (frame.ordinal, mask.clone()))
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    } else {
        std::collections::BTreeMap::new()
    };
    let accepted_seed: Arc<Mutex<Option<AcceptedSeed>>> = Arc::new(Mutex::new(None));
    let seed_gate: Option<crate::roto_broker::SeedGate> = if refine_only {
        None
    } else {
        let rgb = Arc::clone(&retained_rgb);
        let accepted = Arc::clone(&accepted_seed);
        let cancellation = Arc::clone(&cancel);
        let constraints = wire_strokes
            .iter()
            .filter(|stroke| stroke.ordinal == seed_ordinal)
            .cloned()
            .collect::<Vec<_>>();
        let band = object.band.round().clamp(1.0, 32.0) as u32;
        Some(Box::new(move |frame| {
            let pixels = rgb
                .get(&frame.ordinal)
                .ok_or_else(|| std::io::Error::other("unknown seed RGB identity"))?;
            let cancelled = || cancellation.load(Ordering::Acquire);
            if let Some((observer, source)) = observer.as_ref().zip(provisional_source.as_ref())
                .filter(|(_, source)| !cancelled() && source.unchanged())
            {
                let display = crate::gpu_display::prepare_provisional_roto_overlay(
                    &frame.selection8, frame.width, frame.height, &cancelled,
                ).ok().filter(|_| !cancelled() && source.unchanged()).map(|texture| {
                    Arc::new(ProvisionalOverlay { texture: Arc::new(texture), source: source.clone() })
                });
                observer(display);
            }
            let refine_start=std::time::Instant::now();
            let result=crate::gpu_roto_refine::refine_alpha(
                frame.width,
                frame.height,
                pixels,
                &frame.selection8,
                &constraints,
                band,
                cancellation.as_ref(),
            );
            crate::roto_broker::local_roto_stage("seed_refine",refine_start.elapsed(),result.is_ok());
            if result.is_err() {
                if let Some(observer) = &observer {
                    observer(None);
                }
            }
            match result {
                Ok(alpha) => {
                    *accepted
                        .lock()
                        .map_err(|_| std::io::Error::other("seed gate state poisoned"))? =
                        Some(AcceptedSeed {
                            ordinal: frame.ordinal,
                            size: [frame.width, frame.height],
                            selection: frame.selection8.clone(),
                            alpha16_le: alpha.alpha16_le,
                        });
                    Ok(false)
                }
                Err(error) if error.code == "ROTO_SOLVER_DID_NOT_CONVERGE" => Ok(true),
                Err(error) => Err(std::io::Error::new(
                    if cancellation.load(Ordering::Acquire) {
                        std::io::ErrorKind::Interrupted
                    } else {
                        std::io::ErrorKind::Other
                    },
                    error.to_string(),
                )),
            }
        }))
    };
    let token = crate::roto_broker::random_token().map_err(|_| "Roto broker token unavailable")?;
    progress("Starting the signed MPS Roto helper · CPU operator fallback disabled".into());
    crate::roto_broker::local_roto_stage("host_prep",prepare_start.elapsed(),true);
    let response = crate::roto_broker::run_worker(
        token.clone(),
        seed_ordinal,
        reverse,
        object.band,
        refine_only,
        input_frames,
        wire_strokes.clone(),
        expected,
        Arc::clone(&cancel),
        seed_gate,
    )
    .map_err(|error| match error.kind() {
        std::io::ErrorKind::Interrupted => "Roto analysis cancelled".to_owned(),
        std::io::ErrorKind::TimedOut => "Roto analysis timed out".to_owned(),
        _ => format!("Roto sandbox helper failed: {error}"),
    })?;
    if cancel.load(Ordering::Acquire) || response.token != token {
        return Err("Roto result was cancelled or has a stale token".into());
    }
    if response.alpha_ready {
        return Err("Roto helper returned alpha instead of deferring GPU refinement".into());
    }

    // No authored assets are written until all response bytes and the captured
    // source identity have passed validation.
    if media::fingerprint(source).map_err(|error| error.to_string())? != object.fingerprint
        || doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == object.layer)
            .is_none_or(|layer| {
                layer.source.as_deref() != Some(object.source.as_str())
                    || layer.timing != object.timing
            })
        || doc.composition().fps != object.fps
    {
        return Err("Roto source or binding changed; discarded".into());
    }
    let persist_start=std::time::Instant::now();
    let mut staged = Vec::new();
    let mut validated_seed = accepted_seed
        .lock()
        .map_err(|_| "seed gate state poisoned")?
        .take();
    let mut inferred_absent = 0usize;
    let mut retained_current = 0usize;
    for frame in response.frames {
        if cancel.load(Ordering::Acquire) {
            return Err("Roto analysis cancelled while receiving matte frames".into());
        }
        let source_frame = first + i64::from(frame.ordinal);
        let identity = identities
            .get(&source_frame)
            .ok_or("Unknown broker frame identity")?
            .clone();
        if identity.fingerprint != object.fingerprint {
            return Err("Stale broker frame identity".into());
        }
        // The broker already validated this frame as part of the complete
        // stamped result. The UI previously kept the exact current matte and
        // discarded the new asset after doing its GPU solve, PNGs and fsyncs.
        // Do not skip seed-gate/absence evidence, or any new/stale matte.
        if playback_scope.is_some() && !refine_only && !frame.absent && frame.ordinal != seed_ordinal {
            if let Some(old) = object.frames.iter().find(|old| old.frame == source_frame) {
                let still_current = current_playback_matte(old, object.revision, &identity, || {
                    for (id, expected) in [(&old.alpha, &old.alpha_hash), (&old.segmentation, &old.segmentation_hash)] {
                        let path = doc.assets.iter().find(|item| &item.id == id)
                            .and_then(|item| item.path.as_deref()).ok_or("Missing existing playback matte")?;
                        if roto::hash(Path::new(path)).map_err(|error| error.to_string())? != *expected {
                            return Err("Existing playback matte no longer matches its verified content".into());
                        }
                    }
                    Ok(true)
                })?;
                if still_current && [frame.width,frame.height] == identity.analysis_size {
                    retained_current += 1;
                    continue;
                }
            }
        }
        let rgb = retained_rgb
            .get(&frame.ordinal)
            .ok_or("Missing retained Roto analysis pixels")?;
        let frame_strokes = wire_strokes
            .iter()
            .filter(|stroke| stroke.ordinal == frame.ordinal)
            .cloned()
            .collect::<Vec<_>>();
        let alpha16_le = if frame.absent {
            if frame_strokes
                .iter()
                .any(|stroke| matches!(stroke.mode.as_str(), "foreground" | "known_foreground"))
            {
                return Err("Absence conflicts with a foreground constraint".into());
            }
            match frame.presence_logit {
                Some(score) if score.is_finite() && score <= 0.0 => {}
                None if refine_only
                    && cached_priors.get(&frame.ordinal) == Some(&frame.selection8) => {}
                _ => return Err("Missing or inconsistent absence evidence".into()),
            }
            inferred_absent += 1;
            crate::gpu_roto_absence::alpha16(
                frame.width,
                frame.height,
                &frame.selection8,
                cancel.as_ref(),
            )
            .map_err(|error| error.to_string())?
        } else if frame.ordinal == seed_ordinal && !refine_only {
            let seed = validated_seed
                .take()
                .ok_or("Missing validated seed alpha")?;
            if seed.ordinal != frame.ordinal
                || seed.size != [frame.width, frame.height]
                || seed.selection != frame.selection8
            {
                return Err("Seed selection changed after GPU acceptance".into());
            }
            seed.alpha16_le
        } else {
            crate::gpu_roto_refine::refine_alpha(
                frame.width,
                frame.height,
                rgb,
                &frame.selection8,
                &frame_strokes,
                object.band.round().clamp(1.0, 32.0) as u32,
                cancel.as_ref(),
            )
            .map_err(|error| format!("GPU Roto refinement failed: {error}"))?
            .alpha16_le
        };
        let expected_alpha_bytes = usize::try_from(frame.width)
            .ok()
            .and_then(|width| {
                usize::try_from(frame.height)
                    .ok()
                    .and_then(|height| width.checked_mul(height))
            })
            .and_then(|pixels| pixels.checked_mul(2))
            .ok_or("Invalid GPU Roto output dimensions")?;
        if alpha16_le.len() != expected_alpha_bytes {
            return Err("GPU Roto refinement returned an invalid alpha buffer".into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Roto analysis cancelled during GPU refinement".into());
        }
        let alpha_values = alpha16_le
            .chunks_exact(2)
            .map(|value| u16::from_le_bytes([value[0], value[1]]))
            .collect::<Vec<_>>();
        let alpha = image::ImageBuffer::<image::Luma<u16>, _>::from_raw(
            frame.width,
            frame.height,
            alpha_values,
        )
        .ok_or("Invalid broker alpha length")?;
        let selection = image::ImageBuffer::<image::Luma<u8>, _>::from_raw(
            frame.width,
            frame.height,
            frame.selection8,
        )
        .ok_or("Invalid broker selection length")?;
        let mut alpha_png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma16(alpha)
            .write_to(&mut alpha_png, image::ImageFormat::Png)
            .map_err(|error| error.to_string())?;
        let mut selection_png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma8(selection)
            .write_to(&mut selection_png, image::ImageFormat::Png)
            .map_err(|error| error.to_string())?;
        staged.push((
            source_frame,
            identity,
            [frame.width, frame.height],
            alpha_png.into_inner(),
            selection_png.into_inner(),
        ));
    }
    if staged.is_empty() || staged.len() + retained_current != expected_count {
        return Err("Roto broker returned an incomplete frame set".into());
    }

    let mut assets = Vec::new();
    let mut created_paths = Vec::new();
    let persist = (|| -> R<()> {
        std::fs::create_dir_all(assets_dir).map_err(|error| error.to_string())?;
        for (frame, identity, size, alpha_bytes, selection_bytes) in staged {
            let mut records = Vec::new();
            for (prefix, bytes) in [("alpha", alpha_bytes), ("seg", selection_bytes)] {
                let id = format!("roto-{token}-{prefix}-{frame}");
                let path = assets_dir.join(format!("{id}.png"));
                if path.exists() {
                    return Err("Roto asset token collision".into());
                }
                crate::storage::atomic_write(&path, &bytes, crate::storage::Fault::None)
                    .map_err(|error| error.to_string())?;
                created_paths.push(path.clone());
                let hash = roto::hash(&path).map_err(|error| error.to_string())?;
                records.push((id.clone(), hash));
                assets.push(ProjectItem {
                    primitive: None,
                    path_geometry: None,
                    id,
                    name: format!("Roto {prefix} · {frame}"),
                    kind: "image".into(),
                    size: [size[0] as f64, size[1] as f64],
                    color_linear: [1.; 4],
                    path: Some(
                        path.canonicalize()
                            .map_err(|error| error.to_string())?
                            .display()
                            .to_string(),
                    ),
                    duration: None,
                    shape: None,
                });
            }
            object.frames.retain(|old| old.frame != frame);
            object.frames.push(Frame {
                frame,
                identity,
                alpha: records[0].0.clone(),
                segmentation: records[1].0.clone(),
                alpha_hash: records[0].1.clone(),
                segmentation_hash: records[1].1.clone(),
                size,
                revision: object.revision,
                frozen: false,
                // Model-confirmed emptiness is a normal immutable zero matte.
                // The existing absent flag remains reserved for authored span boundaries.
                absent: false,
            });
        }
        Ok(())
    })();
    if let Err(error) = persist {
        for path in created_paths {
            let _ = std::fs::remove_file(path);
        }
        return Err(error);
    }
    if media::fingerprint(source).map_err(|error| error.to_string())? != object.fingerprint {
        for asset in &assets {
            if let Some(path) = &asset.path {
                let _ = std::fs::remove_file(path);
            }
        }
        return Err("Source changed while storing broker results; discarded".into());
    }
    crate::roto_broker::local_roto_stage("host_persist",persist_start.elapsed(),true);
    Ok(Completed {
        object,
        assets,
        message: format!("Analysis complete · {inferred_absent} empty frames · review and Freeze"),
    })
}

/// Standard Roto analysis always uses the signed, MPS-only broker. Plug-in
/// sandbox policy controls other plug-ins; it must not select a CPU image path.
pub fn analyze(
    doc: &Document,
    object: Object,
    request: Analysis<'_>,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(String),
) -> R<Completed> {
    analyze_brokered(doc, object, request, cancel, progress)
}

/// Historical local-worker route retained only as a CPU reference oracle for
/// existing tests. Product Roto controls never call this path.
#[cfg(test)]
#[allow(dead_code)]
fn analyze_legacy_reference(
    doc: &Document,
    mut object: Object,
    request: Analysis<'_>,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(String),
) -> R<Completed> {
    if crate::plugin_api::plugin_execution_policy()
        == crate::plugin_api::PluginExecutionPolicy::MacOsSandboxRequired
    {
        // Required mode must never fall through to the user-selected Python
        // runtime, source paths, or scratch-file AnalysisJob protocol below.
        return analyze_brokered(doc, object, request, cancel, progress);
    }
    crate::runtime_locations::ensure_component_enabled(
        crate::runtime_locations::ComponentId::RotoSamSmall,
    )?;
    let Analysis {
        first,
        last,
        seed,
        reverse,
        device,
        assets_dir,
    } = request;
    if first < 0 || last < first || last - first >= roto::MAX_SPAN || seed < first || seed > last {
        return Err("Choose up to 48 frames containing the base frame".into());
    }
    if object.model != "sam2.1_hiera_small" || object.backend != roto::Backend::default() {
        return Err("This object uses a different model; create a new subject to explicitly select the installed model".into());
    }
    if object
        .frames
        .iter()
        .any(|f| f.absent && f.frame >= first && f.frame <= last)
    {
        return Err("An authored Subject absent frame is a propagation boundary. Clear it or choose a span on one side.".into());
    }
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == object.layer)
        .ok_or("Layer deleted")?;
    if layer.source.as_deref() != Some(object.source.as_str())
        || doc.composition().id != object.composition
    {
        return Err("Roto layer/source binding changed; create a new subject".into());
    }
    let (runtime, model) = location()?;
    let source = doc
        .assets
        .iter()
        .find(|a| a.id == object.source)
        .ok_or("Footage missing")?;
    if layer.timing != object.timing
        || doc.composition().fps != object.fps
        || media::fingerprint(source).map_err(|e| e.to_string())? != object.fingerprint
    {
        return Err("Analysis source or timing changed".into());
    }
    let token = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
    );
    let directory = std::env::temp_dir().join(format!("afs-roto-{token}"));
    std::fs::create_dir(&directory).map_err(|e| e.to_string())?;
    let _temp = Temp(directory.clone());
    let mut frames = vec![];
    let mut identities = std::collections::BTreeMap::new();
    for f in first..=last {
        if cancel.load(Ordering::Acquire) {
            return Err("Cancelled while decoding".into());
        }
        progress(format!("Decoding {} / {}", f - first + 1, last - first + 1));
        let time =
            crate::tracking::source_time(doc, &object.layer, f).map_err(|e| e.to_string())?;
        let (image, identity) = media::analysis_frame(source, time).map_err(|e| e.to_string())?;
        let path = format!("input-{f}.png");
        image::save_buffer(
            directory.join(&path),
            &image.rgba,
            image.width,
            image.height,
            image::ColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
        let mut input_frame = json!({"frame":f,"path":path});
        if let Some(old) = object.frames.iter().find(|p| p.frame == f) {
            let asset = doc
                .assets
                .iter()
                .find(|a| a.id == old.segmentation)
                .and_then(|a| a.path.as_ref())
                .ok_or("Missing segmentation estimate")?;
            if roto::hash(Path::new(asset)).map_err(|e| e.to_string())? != old.segmentation_hash {
                return Err("Corrupt segmentation estimate".into());
            }
            let name = format!("estimate-{f}.png");
            std::fs::copy(asset, directory.join(&name)).map_err(|e| e.to_string())?;
            input_frame["segmentation"] = json!(name);
        }
        frames.push(input_frame);
        identities.insert(f, identity);
    }
    let refine_only = object
        .strokes
        .iter()
        .rev()
        .find(|s| s.frame == seed)
        .is_some_and(|s| {
            ["unknown", "known_foreground", "known_background"].contains(&s.mode.as_str())
        })
        && frames.iter().all(|f| f.get("segmentation").is_some());
    let external_context = json!({
        "directory": directory,
        "runtime": runtime,
        "model": model,
        "device": device,
        "sourceSize": object.source_size,
        "seed": seed,
        "reverse": reverse,
        "band": object.band,
        "refineOnly": refine_only,
        "frames": frames.clone(),
        "strokes": object.strokes.clone(),
    });
    let external_request = crate::plugin_api::AnalysisJobRequest {
        source_uri: source.path.clone().ok_or("Footage has no readable path")?,
        source_fingerprint: object.fingerprint.clone(),
        start_frame: first,
        end_frame: last + 1,
        frame_rate_num: u32::try_from(doc.composition().fps.num)
            .map_err(|_| "Invalid composition frame rate")?,
        frame_rate_den: u32::try_from(doc.composition().fps.den)
            .map_err(|_| "Invalid composition frame rate")?,
        parameters: Default::default(),
        context: external_context,
    };
    let mut external_job = crate::plugin_api::start_enabled_analysis_job(
        crate::plugin_api::BUILTIN_ROTO_BRUSH_ID,
        external_request,
    )
    .map_err(|e| e.to_string())?;
    let mut guard = None;
    if external_job.is_none() {
        let mutex = WORKER.get_or_init(|| Mutex::new(None));
        let mut worker_guard = mutex.lock().map_err(|e| e.to_string())?;
        if worker_guard.is_none() {
            progress("Initializing offline runtime".into());
            *worker_guard = Some(worker(Some(&cancel))?);
        }
        let request = json!({"version":1,"id":token,"op":"analyze","directory":directory,"model":model,"device":device,"source_size":object.source_size,"seed":seed,"reverse":reverse,"band":object.band,"refine_only":refine_only,"frames":frames,"strokes":object.strokes});
        let request = serde_json::to_string(&request).map_err(|e| e.to_string())?;
        if request.len() > 1024 * 1024 {
            return Err(
                "Brush prompt data exceeds the 1 MiB job budget; simplify strokes or start a new span"
                    .into(),
            );
        }
        let input = &mut worker_guard.as_mut().unwrap().input;
        if writeln!(input, "{request}")
            .and_then(|_| input.flush())
            .is_err()
        {
            *worker_guard = None;
            return Err("Roto worker disconnected".into());
        }
        guard = Some(worker_guard);
    }
    let mut assets = vec![];
    let mut last_response = Instant::now();
    let mut stop = None;
    let mut external_events = std::collections::VecDeque::new();
    let message = loop {
        if cancel.load(Ordering::Acquire) && stop.is_none() {
            if let Some(job) = external_job.as_mut() {
                job.cancel().map_err(|e| e.to_string())?;
            } else {
                let _ = std::fs::write(directory.join("cancel"), b"cancel");
            }
            stop = Some(Instant::now());
        }
        if external_job.is_none()
            && (stop.is_some_and(|s| s.elapsed() > Duration::from_secs(5))
                || last_response.elapsed() > Duration::from_secs(180))
        {
            if let Some(worker_guard) = guard.as_mut() {
                **worker_guard = None;
            }
            break "Worker stopped; completed mattes retained".into();
        }
        let result = if let Some(event) = external_events.pop_front() {
            event
        } else if let Some(job) = external_job.as_mut() {
            match job.poll().map_err(|e| e.to_string())? {
                Some(crate::plugin_api::AnalysisJobEvent::Progress { fraction, message }) => {
                    last_response = Instant::now();
                    progress(format!("{message} · {:.0}%", fraction * 100.));
                    continue;
                }
                Some(crate::plugin_api::AnalysisJobEvent::Result(value)) => {
                    last_response = Instant::now();
                    let returned = value["frames"]
                        .as_array()
                        .ok_or("Roto plugin result has no frame list")?;
                    if returned.len() > frames.len() {
                        return Err("Roto plugin returned too many frame artifacts".into());
                    }
                    let mut seen = std::collections::BTreeSet::new();
                    for frame in returned {
                        let frame_number = frame["frame"]
                            .as_i64()
                            .ok_or("Roto plugin returned an invalid frame number")?;
                        if !identities.contains_key(&frame_number) || !seen.insert(frame_number) {
                            return Err(
                                "Roto plugin returned an out-of-range or duplicate frame".into()
                            );
                        }
                        external_events.push_back(json!({
                            "id": token,
                            "stage": "frame",
                            "frame": frame["frame"],
                            "alpha": frame["alpha"],
                            "segmentation": frame["segmentation"],
                            "size": frame["size"],
                        }));
                    }
                    external_events.push_back(json!({"id": token, "stage": "complete"}));
                    continue;
                }
                Some(crate::plugin_api::AnalysisJobEvent::Failed(error)) => {
                    return Err(format!("{}: {}", error.code, error.message));
                }
                Some(crate::plugin_api::AnalysisJobEvent::Cancelled) => {
                    break "Analysis cancelled; no new mattes were committed".into();
                }
                None => {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
            }
        } else {
            let Some(worker_guard) = guard.as_ref() else {
                return Err("Roto worker state unavailable".into());
            };
            match worker_guard
                .as_ref()
                .unwrap()
                .output
                .recv_timeout(Duration::from_millis(50))
            {
                Ok(v) => v,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => {
                    if let Some(worker_guard) = guard.as_mut() {
                        **worker_guard = None;
                    }
                    break "Worker crashed; completed mattes retained".into();
                }
            }
        };
        last_response = Instant::now();
        if result["id"].as_str() != Some(&token) {
            continue;
        }
        match result["stage"].as_str().unwrap_or("") {
            "frame" => {
                let f = result["frame"].as_i64().ok_or("Invalid worker frame")?;
                let identity = identities
                    .get(&f)
                    .ok_or("Out-of-span worker frame")?
                    .clone();
                if object.frames.iter().any(|p| p.frame == f && p.frozen) {
                    continue;
                }
                let size: [u32; 2] =
                    serde_json::from_value(result["size"].clone()).map_err(|e| e.to_string())?;
                if size.contains(&0) || size.iter().any(|d| *d > 512) {
                    return Err("Invalid worker dimensions".into());
                }
                std::fs::create_dir_all(assets_dir).map_err(|e| e.to_string())?;
                let mut records = vec![];
                for (field, prefix, expected_color) in [
                    ("alpha", "alpha", image::ColorType::L16),
                    ("segmentation", "seg", image::ColorType::L8),
                ] {
                    let filename = result[field].as_str().ok_or("Missing worker asset")?;
                    if filename != format!("{prefix}-{f}.png") {
                        return Err("Invalid worker asset name".into());
                    }
                    let input = directory.join(filename);
                    let metadata = std::fs::symlink_metadata(&input).map_err(|e| e.to_string())?;
                    let scratch = directory.canonicalize().map_err(|e| e.to_string())?;
                    if !metadata.file_type().is_file()
                        || input.canonicalize().map_err(|e| e.to_string())?.parent()
                            != Some(scratch.as_path())
                    {
                        return Err(
                            "Worker matte artifact is not a regular file in job scratch".into()
                        );
                    }
                    if metadata.len() > 2 * 1024 * 1024 {
                        return Err("Worker matte artifact exceeds the 2 MiB size limit".into());
                    }
                    let decoded = image::open(&input).map_err(|e| e.to_string())?;
                    if decoded.dimensions() != (size[0], size[1])
                        || decoded.color() != expected_color
                    {
                        return Err(format!(
                            "Worker {prefix} artifact must be {}x{} with {expected_color:?} pixels",
                            size[0], size[1]
                        ));
                    }
                    let hash = roto::hash(&input).map_err(|e| e.to_string())?;
                    let id = format!("roto-{token}-{prefix}-{f}");
                    let output = assets_dir.join(format!("{id}.png"));
                    let bytes = std::fs::read(input).map_err(|e| e.to_string())?;
                    crate::storage::atomic_write(&output, &bytes, crate::storage::Fault::None)
                        .map_err(|e| e.to_string())?;
                    assets.push(ProjectItem {
                        primitive: None,
                        path_geometry: None,
                        id: id.clone(),
                        name: format!("Roto {prefix} · {f}"),
                        kind: "image".into(),
                        size: [size[0] as f64, size[1] as f64],
                        color_linear: [1.; 4],
                        path: Some(
                            output
                                .canonicalize()
                                .map_err(|e| e.to_string())?
                                .display()
                                .to_string(),
                        ),
                        duration: None,
                        shape: None,
                    });
                    records.push((id, hash));
                }
                object.frames.retain(|p| p.frame != f);
                object.frames.push(Frame {
                    frame: f,
                    identity,
                    alpha: records[0].0.clone(),
                    segmentation: records[1].0.clone(),
                    alpha_hash: records[0].1.clone(),
                    segmentation_hash: records[1].1.clone(),
                    size,
                    revision: object.revision,
                    frozen: false,
                    absent: false,
                });
                progress(format!("Refined frame {f}"));
            }
            "complete" => break "Analysis complete · review and Freeze".into(),
            "error" | "cancelled" => {
                break result["message"]
                    .as_str()
                    .unwrap_or("Analysis stopped")
                    .to_string();
            }
            stage => progress(format!(
                "{stage} · {}",
                if device == "mps" {
                    "MPS GPU · CPU matte refinement"
                } else {
                    device
                }
            )),
        }
    };
    if media::fingerprint(source).map_err(|e| e.to_string())? != object.fingerprint {
        return Err("Source changed during analysis; discarded".into());
    }
    Ok(Completed {
        object,
        assets,
        message,
    })
}
pub fn shutdown() {
    if let Some(cache) = PLAYBACK_PREPARED.get() {
        if let Ok(mut cache) = cache.lock() { *cache = PlaybackPrepared::default(); }
    }
    #[cfg(target_os = "macos")]
    crate::roto_broker::shutdown_warm_owner();
    if let Some(cache) = PREPARED_ROTO_FRAMES.get() {
        if let Ok(mut cache) = cache.lock() {
            cache.clear();
        }
    }
    if let Some(w) = WORKER.get() {
        if let Ok(mut w) = w.try_lock() {
            *w = None;
        }
    }
}

/// An explicit artist-authored absence is a durable zero matte, never a failed prediction.
pub fn mark_absent(
    doc: &Document,
    mut object: Object,
    frame: i64,
    assets_dir: &Path,
) -> R<Completed> {
    if frame < object.first
        || frame > object.last
        || object.frames.iter().any(|f| f.frame == frame && f.frozen)
    {
        return Err("Choose an unfrozen frame in the active span".into());
    }
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == object.layer)
        .ok_or("Layer deleted")?;
    if layer.source.as_deref() != Some(object.source.as_str())
        || doc.composition().id != object.composition
        || layer.timing != object.timing
        || doc.composition().fps != object.fps
    {
        return Err("Roto layer/source binding or timing changed".into());
    }
    let source = doc
        .assets
        .iter()
        .find(|a| a.id == object.source)
        .ok_or("Source missing")?;
    let time =
        crate::tracking::source_time(doc, &object.layer, frame).map_err(|e| e.to_string())?;
    let (_, identity) = prepare_gpu_roto_analysis_frame(source, time, &AtomicBool::new(false))?;
    if identity.fingerprint != object.fingerprint {
        return Err("Roto source changed".into());
    }
    roto::invalidate_forward(&mut object, frame);
    let id = format!(
        "roto-absent-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
    );
    std::fs::create_dir_all(assets_dir).map_err(|e| e.to_string())?;
    let path = assets_dir.join(format!("{id}.png"));
    let scale = (512. / object.source_size[0].max(object.source_size[1]) as f64).min(1.);
    let size = object
        .source_size
        .map(|v| (v as f64 * scale).round().max(1.) as u32);
    let image = image::DynamicImage::ImageLuma16(image::ImageBuffer::from_pixel(
        size[0],
        size[1],
        image::Luma([0u16]),
    ));
    let mut png = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    crate::storage::atomic_write(&path, png.get_ref(), crate::storage::Fault::None)
        .map_err(|e| e.to_string())?;
    let hash = roto::hash(&path).map_err(|e| e.to_string())?;
    object.frames.retain(|f| f.frame != frame);
    object.frames.push(Frame {
        frame,
        identity,
        alpha: id.clone(),
        segmentation: id.clone(),
        alpha_hash: hash.clone(),
        segmentation_hash: hash,
        size,
        revision: object.revision,
        frozen: false,
        absent: true,
    });
    let asset = ProjectItem {
        primitive: None,
        path_geometry: None,
        id,
        name: format!("Authored absence · {frame}"),
        kind: "image".into(),
        size: size.map(|v| v as f64),
        color_linear: [1.; 4],
        path: Some(
            path.canonicalize()
                .map_err(|e| e.to_string())?
                .display()
                .to_string(),
        ),
        duration: None,
        shape: None,
    };
    Ok(Completed {
        object,
        assets: vec![asset],
        message: "Subject absent authored for this frame · review and Freeze".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_roto_analysis_rejects_cpu_before_inspecting_the_source() {
        // Component enablement reads process-wide profile state. Other runtime
        // tests temporarily disable SAM; satisfy this route test's prerequisites
        // in its own profile under the existing shared environment lock.
        let _env_guard = crate::runtime_locations::PROCESS_ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let profile = std::env::temp_dir().join(format!(
            "roto-cpu-route-profile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&profile).unwrap();
        let profile = profile.canonicalize().unwrap();
        std::fs::write(
            profile.join(".aetherflow-local-test-profile"),
            b"AetherFlow local test profile v1\n",
        )
        .unwrap();
        struct RestoreProfile {
            previous: Option<std::ffi::OsString>,
            root: PathBuf,
        }
        impl Drop for RestoreProfile {
            fn drop(&mut self) {
                match &self.previous {
                    Some(value) => std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", value),
                    None => std::env::remove_var("AETHERFLOW_LOCAL_TEST_PROFILE"),
                }
                let _ = std::fs::remove_dir_all(&self.root);
            }
        }
        let _restore = RestoreProfile {
            previous: std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE"),
            root: profile.clone(),
        };
        std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", &profile);
        crate::runtime_locations::set_component_enabled(
            crate::runtime_locations::ComponentId::RotoSamSmall,
            true,
        )
        .unwrap();
        let document = Document {
            active_composition: None,
            format: "aetherflow".into(),
            schema_version: 1,
            required_features: Vec::new(),
            document_id: "route-test".into(),
            assets: Vec::new(),
            compositions: Vec::new(),
            extensions: Default::default(),
        };
        let object = Object {
            version: 1,
            id: "subject".into(),
            name: "subject".into(),
            composition: "missing".into(),
            layer: "missing".into(),
            source: "missing".into(),
            fingerprint: String::new(),
            timing: None,
            fps: crate::document::Time::new(24, 1).unwrap(),
            source_size: [1, 1],
            revision: 0,
            model: "sam2.1_hiera_small".into(),
            backend: roto::Backend::default(),
            enabled: true,
            first: 0,
            last: 0,
            seed: 0,
            band: 6.0,
            strokes: Vec::new(),
            frames: Vec::new(),
            finish: roto::Finish::default(),
        };
        let error = analyze(
            &document,
            object,
            Analysis {
                first: 0,
                last: 0,
                seed: 0,
                reverse: false,
                device: "cpu",
                assets_dir: Path::new("/nonexistent"),
            },
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .err()
        .expect("non-MPS analysis must fail before source access");
        assert!(error.contains("requires the MPS GPU"), "{error}");
    }

    #[test]
    fn disabled_roto_component_refuses_broker_before_gpu_or_source_work() {
        let _env_guard = crate::runtime_locations::PROCESS_ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let profile = std::env::temp_dir().join(format!(
            "roto-disabled-profile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&profile).unwrap();
        let profile = profile.canonicalize().unwrap();
        std::fs::write(
            profile.join(".aetherflow-local-test-profile"),
            b"AetherFlow local test profile v1\n",
        )
        .unwrap();
        let previous_profile = std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE");
        std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", &profile);
        crate::runtime_locations::set_component_enabled(
            crate::runtime_locations::ComponentId::RotoSamSmall,
            false,
        )
        .unwrap();

        let document = Document {
            active_composition: None,
            format: "aetherflow".into(),
            schema_version: 1,
            required_features: Vec::new(),
            document_id: "disabled-roto-test".into(),
            assets: Vec::new(),
            compositions: Vec::new(),
            extensions: Default::default(),
        };
        let object = Object {
            version: 1,
            id: "subject".into(),
            name: "subject".into(),
            composition: "missing".into(),
            layer: "missing".into(),
            source: "missing".into(),
            fingerprint: String::new(),
            timing: None,
            fps: crate::document::Time::new(24, 1).unwrap(),
            source_size: [1, 1],
            revision: 0,
            model: "sam2.1_hiera_small".into(),
            backend: roto::Backend::default(),
            enabled: true,
            first: 0,
            last: 0,
            seed: 0,
            band: 6.0,
            strokes: Vec::new(),
            frames: Vec::new(),
            finish: roto::Finish::default(),
        };
        let error = analyze_brokered(
            &document,
            object,
            Analysis {
                first: 0,
                last: 0,
                seed: 0,
                reverse: false,
                device: "mps",
                assets_dir: Path::new("/nonexistent"),
            },
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .err()
        .expect("disabled Roto must refuse before starting the GPU broker");
        assert!(error.contains("RotoSamSmall is disabled"), "{error}");

        match previous_profile {
            Some(value) => std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", value),
            None => std::env::remove_var("AETHERFLOW_LOCAL_TEST_PROFILE"),
        }
        std::fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn roto_import_requires_selected_available_library_before_reading_or_writing() {
        let _env_guard = crate::runtime_locations::PROCESS_ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let profile = std::env::temp_dir().join(format!(
            "roto-import-library-profile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&profile).unwrap();
        let profile = profile.canonicalize().unwrap();
        std::fs::write(
            profile.join(".aetherflow-local-test-profile"),
            b"AetherFlow local test profile v1\n",
        )
        .unwrap();
        let home = std::env::temp_dir().join(format!(
            "roto-import-library-home-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&home).unwrap();
        let home = home.canonicalize().unwrap();
        let previous_profile = std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE");
        let previous_home = std::env::var_os("HOME");
        std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", &profile);
        std::env::set_var("HOME", &home);

        let no_root = import_model(Path::new("/no-model-package")).unwrap_err();
        assert!(
            no_root.contains("Choose a model library folder"),
            "{no_root}"
        );
        assert!(
            !home
                .join("Library/Application Support/AetherFlow/roto-model")
                .exists(),
            "Roto import without a selected library must not create an internal model folder"
        );

        let library = std::env::temp_dir().join(format!(
            "roto-import-library-root-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&library).unwrap();
        crate::runtime_locations::choose_models_root(&library).unwrap();
        std::fs::remove_dir_all(&library).unwrap();
        let missing_root = import_model(Path::new("/no-model-package")).unwrap_err();
        assert!(
            missing_root.contains("Configured model library is unavailable"),
            "{missing_root}"
        );
        assert!(
            !home
                .join("Library/Application Support/AetherFlow/roto-model")
                .exists(),
            "Roto import to a disconnected library must not fall back internally"
        );

        match previous_profile {
            Some(value) => std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", value),
            None => std::env::remove_var("AETHERFLOW_LOCAL_TEST_PROFILE"),
        }
        match previous_home {
            Some(value) => std::env::set_var("HOME", value),
            None => std::env::remove_var("HOME"),
        }
        let _ = std::fs::remove_dir_all(profile);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    #[ignore = "requires host Metal GPU and FFmpeg; forces raw fallback through the Roto caller"]
    fn production_roto_video_analysis_preserves_forced_fallback_identity_and_pixels() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let requested = crate::document::Time::new(19, 12).unwrap();
        let item = ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.display().to_string()),
            duration: None,
            id: "roto-forced-video".into(),
            name: "Roto forced video".into(),
            kind: "video".into(),
            size: [960.0, 540.0],
            color_linear: [0.0; 4],
        };
        let cancel = AtomicBool::new(false);
        let (prepared, identity) = prepare_gpu_roto_analysis_frame_with_decoder(
            &item,
            requested,
            &cancel,
            media::decode_gpu_video_source_forced_ffmpeg_test,
        )
        .unwrap();
        assert_eq!(identity.requested, requested);
        assert_eq!(identity.fingerprint, media::fingerprint(&item).unwrap());
        assert_eq!(identity.full_size, [960, 540]);
        assert_eq!(identity.analysis_size, [512, 288]);
        assert_eq!(identity.pts, prepared.source.actual_pts);
        assert_eq!((prepared.width, prepared.height), (512, 288));
        let legacy =
            media::legacy_ffmpeg_png_analysis_source_for_test(&path, requested, 1920).unwrap();
        let expected = crate::gpu_analysis::prepare_rgb8_bounded(
            &legacy,
            crate::gpu_analysis::AnalysisSource {
                decode_identity: "legacy-png-roto-oracle".into(),
                requested_time: requested,
                actual_pts: identity.pts,
                full_dimensions: identity.full_size,
                pixel_aspect: identity.pixel_aspect,
                orientation_degrees: 0,
                orientation_applied: true,
                decoder: "ffmpeg-png-oracle".into(),
            },
            512,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(
            (prepared.width, prepared.height),
            (expected.width, expected.height)
        );
        assert!(prepared
            .rgb
            .iter()
            .zip(&expected.rgb)
            .all(|(actual, expected)| actual.abs_diff(*expected) <= 1));
        let distinct = prepared
            .rgb
            .chunks_exact(3)
            .map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect::<std::collections::HashSet<_>>();
        assert!(
            distinct.len() >= 8,
            "Roto analysis returned only {} distinct colors",
            distinct.len()
        );
        assert!(prepare_gpu_roto_analysis_frame_with_decoder(
            &item,
            requested,
            &AtomicBool::new(true),
            media::decode_gpu_video_source_forced_ffmpeg_test,
        )
        .is_err());
    }

    #[test]
    fn playback_span_reuses_exact_cpu_fixture_inputs_beyond_eight_and_retains_published_mattes() {
        // The broker sees 512x288 after reducing a 4K source. Use the same
        // shape with independent synthetic RGB PNGs; cold misses perform real
        // CPU decode, and no installed runtime or GPU is opened.
        let root = std::env::temp_dir().join(format!("afs-playback-span-{}", crate::roto_broker::random_token().unwrap()));
        std::fs::create_dir(&root).unwrap();
        let _cleanup = Temp(root.clone());
        for frame in 0..24 {
            let source = image::RgbImage::from_fn(512,288, |x,y| image::Rgb([
                frame as u8, (x ^ y) as u8, (x * 11 + y * 7 + frame) as u8,
            ]));
            source.save(root.join(format!("{frame}.png"))).unwrap();
        }
        let scope = PlaybackScope {
            session: 7, composition: "synthetic".into(), layer: "layer".into(),
            subject: "subject".into(), generation: "approved-source-generation".into(), fingerprint: "fixture".into(),
        };
        let requested = |frame| crate::document::Time::new(i64::from(frame),24).unwrap();
        let create = |frame| {
            let time = requested(frame);
            let rgb = image::open(root.join(format!("{frame}.png"))).unwrap().into_rgb8().into_raw();
            PreparedFrameCacheEntry { key: scope.generation.clone(), primed_in_viewer: false,
                rgb: crate::gpu_analysis::PreparedAnalysisRgb8 {
                    width:512,height:288,admission_dimensions:[1920,1080],
                    source:crate::gpu_analysis::AnalysisSource {
                        decode_identity:scope.generation.clone(),requested_time:time,actual_pts:time,
                        full_dimensions:[3840,2160],pixel_aspect:1.,orientation_degrees:0,
                        orientation_applied:true,decoder:"synthetic-cpu-test".into(),
                    },
                    rgb,admission_rgba8:vec![],lanczos_rgb_f32:vec![],source_input_bytes:vec![],
                },
                identity:media::FrameIdentity {
                    requested:time,pts:time,full_size:[3840,2160],analysis_size:[512,288],
                    pixel_aspect:1.,fingerprint:scope.fingerprint.clone(),
                },
            }
        };
        let baseline_ref = (0..24).map(create).collect::<Vec<_>>();
        let mut baseline_8: std::collections::VecDeque<(i32, PreparedFrameCacheEntry)> =
            std::collections::VecDeque::new();
        let mut playback = PlaybackPrepared::default();
        playback.bind(&scope);
        let mut passes = Vec::new();
        for improved in [false,true] {
            let started = Instant::now();
            let mut misses = 0;
            let mut submitted = 0;
            for last in [3,7,11,15,19,23] {
                // A clip span is still replayed from the same anchor. Only the
                // normalized input reads/GPU preps are retained.
                for frame in 0..=last {
                    let time = requested(frame);
                    let entry = if improved {
                        if let Some(hit) = playback.get(&scope,time) { hit }
                        else { misses+=1; let entry=create(frame); playback.insert(&scope,entry.clone()); entry }
                    } else if let Some(i) = baseline_8.iter().position(|(ordinal,_)| *ordinal == frame as i32) {
                        let hit = baseline_8.remove(i).unwrap();
                        baseline_8.push_back(hit.clone());
                        hit.1
                    } else {
                        misses+=1;
                        let entry=create(frame);
                        if baseline_8.len() == 8 { baseline_8.pop_front(); }
                        baseline_8.push_back((frame as i32,entry.clone()));
                        entry
                    };
                    assert_eq!(entry.identity,baseline_ref[frame as usize].identity);
                    assert_eq!(entry.rgb.rgb,baseline_ref[frame as usize].rgb.rgb);
                    submitted+=1;
                }
            }
            passes.push((misses,submitted,started.elapsed()));
        }
        assert_eq!(passes[0].0,72);
        assert_eq!(passes[1].0,24);
        assert_eq!(passes[0].1,84);
        assert_eq!(passes[1].1,84);
        let mut replaced=scope.clone();replaced.generation.push_str("-replacement");
        playback.bind(&replaced);
        assert!(playback.get(&scope,requested(4)).is_none());
        playback.insert(&replaced,baseline_ref[4].clone());
        assert!(playback.get(&replaced,requested(4)).is_none());

        let alpha = root.join("published-alpha.png");
        image::ImageBuffer::<image::Luma<u16>, _>::from_fn(512,288,|x,y| image::Luma([(x*111+y*29) as u16]))
            .save(&alpha).unwrap();
        let stored = std::fs::read(&alpha).unwrap();
        let stored_hash = roto::hash(&alpha).unwrap();
        // A real immutable alpha survives playback untouched. Count actual
        // retention decisions made by the production policy, not timing of a GPU mock.
        let mut retained = 0usize;
        let mut previous_end = -1;
        let mut prior_old = 0;
        let mut prior_new = 0;
        let strokes = [roto::Stroke { id:"seed".into(),frame:0,mode:"foreground".into(),radius:4.,
            points:vec![[4.,4.]] }];
        for last in [3,7,11,15,19,23] {
            for index in 0..=previous_end {
                let identity = &baseline_ref[index as usize].identity;
                prior_old += 1;
                if playback_requires_prior(false,index,0,&strokes) { prior_new += 1; }
                let old = roto::Frame { frame:index,identity:identity.clone(),alpha:"prior-alpha".into(),
                    segmentation:"prior-seg".into(),alpha_hash:stored_hash.clone(),segmentation_hash:"test".into(),
                    size:[512,288],revision:12,frozen:false,absent:false };
                if index != 0 && current_playback_matte(&old,12,identity,|| {
                    Ok(roto::hash(&alpha).unwrap()==stored_hash)
                }).unwrap() { retained += 1; }
                let mut stale=identity.clone();stale.fingerprint.push_str("-replaced");
                assert!(!current_playback_matte(&old,12,&stale,|| panic!("stale identity must not reach storage")).unwrap());
                assert!(!current_playback_matte(&old,13,identity,|| panic!("stale revision must not reach storage")).unwrap());
                assert!(!current_playback_matte(&old,12,identity,|| Ok(false)).unwrap());
            }
            previous_end=last;
        }
        assert_eq!(prior_old,60);
        assert_eq!(prior_new,5);
        assert_eq!(retained,55);
        assert_eq!(std::fs::read(&alpha).unwrap(),stored);
        assert_eq!(roto::hash(&alpha).unwrap(),stored_hash);
        eprintln!("CPU exact PNG replay: old/new misses {}→{}, broker frame submissions stay {}, elapsed {:?}→{:?}",
            passes[0].0,passes[1].0,passes[1].1,passes[0].2,passes[1].2);
        eprintln!("normal worker prior preparations {}→{}; {} of {} matte refine/PNG materializations skipped; published alpha hash unchanged",
            prior_old,prior_new,retained,passes[0].1);
    }

    #[test]
    #[ignore = "requires native GPU and exact generated 4K fixture; run only while editor is closed"]
    fn viewer_primes_exact_4k_roto_analysis_without_changing_rgb_or_pts() {
        let path = PathBuf::from(std::env::var_os("AFS_SYNTHETIC_4K_FIXTURE").expect("generated fixture required"));
        let item = ProjectItem {
            path_geometry: None, primitive: None, shape: None,
            path: Some(path.to_string_lossy().into_owned()), duration: None,
            id: "roto-priming-fixture".into(), name: "Synthetic 4K".into(), kind: "video".into(),
            size: [3840., 2160.], color_linear: [0.; 4],
        };
        let cancel = AtomicBool::new(false);
        let fingerprint = media::fingerprint(&item).unwrap();
        let cache = PREPARED_ROTO_FRAMES.get_or_init(|| Mutex::new(Default::default()));
        for frame in 0..3 {
            let time = crate::document::Time::new(frame, 24).unwrap();
            // Hold production media decode/GPU context state equal; this
            // benchmark is prepared analysis RGB, not disk/import/first draw.
            media::decode_gpu_video_source_with_key_cancelable(&path, time, &|| false).unwrap();
            cache.lock().unwrap().clear();
            let started = Instant::now();
            let (reference, actual) = prepare_gpu_roto_analysis_frame(&item, time, &cancel).unwrap();
            let no_prime = started.elapsed();
            assert_eq!(actual.full_size, [3840,2160]);
            assert_eq!(actual.analysis_size, [512,288]);
            assert_eq!(actual.pts, time);
            cache.lock().unwrap().clear();
            let started = Instant::now();
            prime_roto_viewer_analysis_frame(&item, time, &fingerprint, [3840,2160], &cancel);
            let priming = started.elapsed();
            assert!(cache.lock().unwrap().iter().any(|entry| entry.primed_in_viewer));
            let started = Instant::now();
            let (primed, identity) = prepare_gpu_roto_analysis_frame(&item, time, &cancel).unwrap();
            let ready = started.elapsed();
            assert_eq!(primed.rgb, reference.rgb);
            assert_eq!(identity.pts, actual.pts);
            assert_eq!(identity.fingerprint, actual.fingerprint);
            eprintln!("frame {frame}: no_prime={no_prime:?} background={priming:?} ready={ready:?}");
        }
        cache.lock().unwrap().clear();
        cancel.store(true, Ordering::Release);
        prime_roto_viewer_analysis_frame(&item,
            crate::document::Time::new(0,1).unwrap(), &fingerprint, [3840,2160], &cancel);
        assert!(cache.lock().unwrap().is_empty());
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn production_roto_still_analysis_uses_gpu_reduction_and_matches_legacy_bytes() {
        let root = std::env::temp_dir().join(format!(
            "roto-gpu-analysis-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let _owned = Temp(root.clone());
        let path = root.join("analysis.png");
        let rgba = image::RgbaImage::from_fn(1921, 1081, |x, y| {
            image::Rgba([
                ((x * 13 + y * 7) % 256) as u8,
                ((x * 3 + y * 19) % 256) as u8,
                ((x * 31 + y * 5) % 256) as u8,
                if (x + y) % 11 == 0 { 0 } else { 255 },
            ])
        });
        rgba.save(&path).unwrap();
        let item = ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.display().to_string()),
            duration: None,
            id: "roto-analysis-fixture".into(),
            name: "Roto analysis fixture".into(),
            kind: "image".into(),
            size: [1921.0, 1081.0],
            color_linear: [0.0; 4],
        };
        let time = crate::document::Time::new(0, 1).unwrap();
        let cancel = AtomicBool::new(false);
        let (prepared, identity) = prepare_gpu_roto_analysis_frame(&item, time, &cancel).unwrap();
        let (legacy, legacy_identity) = media::analysis_frame(&item, time).unwrap();
        assert_eq!(identity.fingerprint, legacy_identity.fingerprint);
        assert_eq!(identity.full_size, legacy_identity.full_size);
        assert_eq!(identity.pts, legacy_identity.pts);
        let scale = (512.0 / identity.full_size[0].max(identity.full_size[1]) as f64).min(1.0);
        let width = (identity.full_size[0] as f64 * scale).round().max(1.0) as u32;
        let height = (identity.full_size[1] as f64 * scale).round().max(1.0) as u32;
        let legacy_rgba =
            image::RgbaImage::from_raw(legacy.width, legacy.height, legacy.rgba.to_vec()).unwrap();
        let expected = image::imageops::resize(
            &legacy_rgba,
            width,
            height,
            image::imageops::FilterType::Lanczos3,
        )
        .pixels()
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect::<Vec<_>>();
        assert_eq!((prepared.width, prepared.height), (width, height));
        let mismatch_count = prepared
            .rgb
            .iter()
            .zip(&expected)
            .filter(|(actual, expected)| actual != expected)
            .count();
        let max_delta = prepared
            .rgb
            .iter()
            .zip(&expected)
            .map(|(actual, expected)| actual.abs_diff(*expected))
            .max()
            .unwrap_or(0);
        let first = prepared
            .rgb
            .iter()
            .zip(&expected)
            .position(|(actual, expected)| actual != expected)
            .map(|index| (index, prepared.rgb[index], expected[index]));
        assert!(
            max_delta <= 1 && mismatch_count as f64 / expected.len() as f64 <= 1e-5,
            "Roto analysis byte mismatches={mismatch_count}/{} max_delta={max_delta} first={first:?}",
            expected.len()
        );
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn production_roto_prior_luma16_mask_uses_gpu_nearest_resize() {
        let root = std::env::temp_dir().join(format!(
            "roto-gpu-prior-mask-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let _owned = Temp(root.clone());
        let path = root.join("prior-mask.png");
        let mask = image::ImageBuffer::<image::Luma<u16>, _>::from_fn(7, 5, |x, y| {
            image::Luma([((x * 9137 + y * 17411) % 65536) as u16])
        });
        image::DynamicImage::ImageLuma16(mask.clone())
            .save(&path)
            .unwrap();
        let cancel = AtomicBool::new(false);
        let actual = load_prior_mask_gpu(&path, 11, 9, &cancel).unwrap();
        let expected = image::imageops::resize(
            &image::DynamicImage::ImageLuma16(mask).to_luma8(),
            11,
            9,
            image::imageops::FilterType::Nearest,
        )
        .into_raw();
        assert_eq!(actual, expected);
    }

    #[test]
    fn imported_model_removal_preserves_bundle_and_changes_fallback() {
        let root = std::env::temp_dir().join(format!(
            "roto-copies-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let _owned = Temp(root.clone());
        let imported = root.join("personal");
        let bundled = root.join("bundle");
        std::fs::create_dir(&imported).unwrap();
        std::fs::create_dir(&bundled).unwrap();
        std::fs::write(imported.join(MODEL_FILE), b"imported copy").unwrap();
        std::fs::write(bundled.join(MODEL_FILE), b"bundled copy").unwrap();
        std::fs::write(imported.join("keep.txt"), b"unrelated").unwrap();
        let candidates = vec![
            ("Imported", imported.join(MODEL_FILE)),
            ("Bundled", bundled.join(MODEL_FILE)),
        ];
        let before = copies(candidates.clone());
        assert_eq!(before.len(), 2);
        assert!(before[0].active && before[0].removable);
        assert!(!before[1].active && !before[1].removable);
        assert_eq!(before[0].bytes, 13);
        remove_imported_at(&imported).unwrap();
        let after = copies(candidates);
        assert_eq!(after.len(), 1);
        assert!(after[0].active && !after[0].removable);
        assert_eq!(
            std::fs::read(bundled.join(MODEL_FILE)).unwrap(),
            b"bundled copy"
        );
        assert_eq!(
            std::fs::read(imported.join("keep.txt")).unwrap(),
            b"unrelated"
        );
        assert!(remove_imported_at(&imported).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(bundled.join(MODEL_FILE), imported.join(MODEL_FILE))
                .unwrap();
            assert!(remove_imported_at(&imported).is_err());
            assert!(bundled.join(MODEL_FILE).exists());
        }
    }

    #[test]
    fn bound_runtime_manager_model_is_authoritative_and_missing_or_corrupt_fails_closed() {
        let root = std::env::temp_dir().join(format!(
            "roto-bound-model-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let _owned = Temp(root.clone());

        let bound = root.join("runtime-manager-model.pt");
        let file = std::fs::File::create(&bound).unwrap();
        file.set_len(MODEL_BYTES).unwrap();
        let fallback = root.join("bundled-model.pt");
        std::fs::write(&fallback, b"available legacy fallback").unwrap();
        let fallback_candidates = vec![("Bundled", fallback.clone())];

        let selected = model_copies_for_binding(Some(bound.clone()), fallback_candidates.clone());
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].path, bound);
        assert_eq!(selected[0].origin, "Runtime Manager");
        assert!(selected[0].active && !selected[0].removable);
        assert_eq!(selected[0].bytes, MODEL_BYTES);

        let missing = model_copies_for_binding(
            Some(root.join("missing-model.pt")),
            fallback_candidates.clone(),
        );
        assert!(
            missing.is_empty(),
            "a missing explicit binding cannot fall back"
        );

        let corrupt = root.join("corrupt-model.pt");
        std::fs::write(&corrupt, b"wrong checkpoint").unwrap();
        let rejected = model_copies_for_binding(Some(corrupt), fallback_candidates);
        assert!(
            rejected.is_empty(),
            "a wrong-sized explicit binding cannot fall back"
        );

        let legacy = model_copies_for_binding(None, vec![("Bundled", fallback)]);
        assert_eq!(
            legacy.len(),
            1,
            "legacy discovery remains only when unbound"
        );
        assert_eq!(legacy[0].origin, "Bundled");
    }

    #[test]
    #[ignore = "requires packaged runtime and allowlisted checkpoint"]
    fn offline_import_verifies_immutable_bytes_and_rejects_corruption() {
        let root = std::env::temp_dir().join(format!("roto-import-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let _owned = Temp(root.clone());
        let input = root.join("input");
        let destination = root.join("installed");
        std::fs::create_dir(&input).unwrap();
        std::fs::write(input.join("model-manifest.json"), b"{}").unwrap();
        assert!(import_model_at(&input, &destination).is_err());
        assert!(!destination.exists());
        std::fs::write(
            input.join("model-manifest.json"),
            include_bytes!("../native/roto/model-manifest.json"),
        )
        .unwrap();
        let (_, source) = location().unwrap();
        std::fs::copy(&source, input.join("sam2.1_hiera_small.pt")).unwrap();
        import_model_at(&input, &destination).unwrap();
        assert_eq!(
            std::fs::read(&source).unwrap(),
            std::fs::read(destination.join("sam2.1_hiera_small.pt")).unwrap()
        );
        std::fs::write(input.join("sam2.1_hiera_small.pt"), b"corrupt checkpoint").unwrap();
        assert!(import_model_at(&input, &destination).is_err());
        assert_eq!(
            std::fs::metadata(&source).unwrap().len(),
            std::fs::metadata(destination.join("sam2.1_hiera_small.pt"))
                .unwrap()
                .len()
        );
        shutdown();
    }
}
