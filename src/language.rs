//! Offline, bounded language jobs. Results are proposals until an editor command accepts them.
use crate::{
    caption_runtime,
    captions::{self, Cue, Track},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    sync::{mpsc, Arc, Mutex, OnceLock, RwLock},
};

static RUNTIME_OPERATION_LOCK: OnceLock<RwLock<()>> = OnceLock::new();
static ACTIVE_JOBS: AtomicUsize = AtomicUsize::new(0);
static PACKAGE_STATUS_CACHE: OnceLock<Mutex<Option<caption_runtime::PackageStatus>>> =
    OnceLock::new();
static MANAGED_STATUS_CACHE: OnceLock<Mutex<Option<caption_runtime::ManagedState>>> =
    OnceLock::new();

fn runtime_operation_lock() -> &'static RwLock<()> {
    RUNTIME_OPERATION_LOCK.get_or_init(|| RwLock::new(()))
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Word {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ResultData {
    pub cues: Vec<Cue>,
    pub words: Vec<Word>,
    pub language: String,
    pub model: String,
}
impl ResultData {
    pub fn validate(&self) -> Result<(), String> {
        captions::validate(&Track {
            cues: self.cues.clone(),
            ..Default::default()
        })?;
        if self.cues.is_empty()
            || self.language.len() > 16
            || self.language.is_empty()
            || self.model.len() > 256
            || self.words.len() > 8192
            || self
                .words
                .iter()
                .any(|w| w.text.len() > 4096 || w.end_ms < w.start_ms || w.end_ms > 86400000)
        {
            return Err("Invalid language result".into());
        }
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub cues: Vec<Cue>,
    /// Corrected text supplied to translation, independent of its generated result.
    pub source_cues: Vec<Cue>,
    pub words: Vec<Word>,
    pub model: String,
    pub source_item: Option<String>,
    pub source_start_ms: u64,
    pub source_end_ms: u64,
    pub destination_ms: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Transcribe,
    Translate,
}

impl Operation {
    fn from_request(request: &Value) -> Result<Self, String> {
        match request.get("operation").and_then(Value::as_str) {
            Some("transcribe") => Ok(Self::Transcribe),
            Some("translate") => Ok(Self::Translate),
            _ => Err("Unsupported language operation".into()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RuntimeStatus {
    pub worker_available: bool,
    pub speech_model_available: bool,
    pub speech_helper_available: bool,
    pub transcription_available: bool,
    pub translation_available: bool,
    pub transcription_bytes: u64,
    pub translation_bytes: u64,
}

impl RuntimeStatus {
    pub fn available(self, operation: Operation) -> bool {
        match operation {
            Operation::Transcribe => self.worker_available && self.transcription_available,
            Operation::Translate => self.worker_available && self.translation_available,
        }
    }

    pub fn missing_message(self, operation: Operation) -> Option<&'static str> {
        if !self.worker_available {
            return Some("Caption runtime is unavailable.");
        }
        match operation {
            Operation::Transcribe if !self.speech_model_available => {
                Some("Speech model is unavailable.")
            }
            Operation::Transcribe if !self.speech_helper_available => {
                Some("Speech runtime is incomplete.")
            }
            Operation::Translate if !self.translation_available => {
                Some("Translation model is unavailable.")
            }
            _ => None,
        }
    }
}

fn worker_relative_path() -> &'static str {
    if cfg!(windows) {
        "afs-language/afs-language.exe"
    } else {
        "afs-language/afs-language"
    }
}

fn candidate_roots(executable: &Path, development_root: Option<&std::ffi::OsStr>) -> Vec<PathBuf> {
    let Some(dir) = executable.parent() else {
        return Vec::new();
    };
    let mut roots = vec![dir.join("../Resources/language"), dir.join("language")];
    if let Some(root) = development_root {
        roots.push(PathBuf::from(root).join("out/language-package"));
    }
    roots
}

fn regular_nonempty_size(path: &Path) -> Option<u64> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.file_type().is_file() || metadata.len() == 0 {
        return None;
    }
    File::open(path).ok()?;
    Some(metadata.len())
}

fn executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if !metadata.file_type().is_file() {
        return false;
    }
    if metadata.len() == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    File::open(path).is_ok()
}

fn operation_model_bytes(root: &Path, operation: Operation) -> Option<u64> {
    let files: &[&str] = match operation {
        Operation::Transcribe => &[
            "models/whisper-tiny/config.json",
            "models/whisper-tiny/model.bin",
            "models/whisper-tiny/tokenizer.json",
            "models/whisper-tiny/vocabulary.txt",
        ],
        Operation::Translate => &[
            "models/opus-en-es/config.json",
            "models/opus-en-es/model.bin",
            "models/opus-en-es/shared_vocabulary.json",
            "models/opus-en-es/source.spm",
            "models/opus-en-es/target.spm",
        ],
    };
    let mut bytes = 0u64;
    for relative in files {
        bytes = bytes.checked_add(regular_nonempty_size(&root.join(relative))?)?;
    }
    Some(bytes)
}

fn resolve_runtime(
    roots: &[PathBuf],
    needs_speech_helper: bool,
) -> Option<(PathBuf, PathBuf, RuntimeStatus)> {
    for root in roots {
        let worker = root.join(worker_relative_path());
        if !executable_file(&worker) {
            continue;
        }
        let transcription_bytes = operation_model_bytes(root, Operation::Transcribe);
        let translation_bytes = operation_model_bytes(root, Operation::Translate);
        let speech_helper_available =
            !needs_speech_helper || executable_file(&root.join("afs-movie"));
        let speech_model_available = transcription_bytes.is_some();
        return Some((
            worker,
            root.join("models"),
            RuntimeStatus {
                worker_available: true,
                speech_model_available,
                speech_helper_available,
                transcription_available: speech_model_available && speech_helper_available,
                translation_available: translation_bytes.is_some(),
                transcription_bytes: transcription_bytes.unwrap_or(0),
                translation_bytes: translation_bytes.unwrap_or(0),
            },
        ));
    }
    None
}

fn current_runtime(validate_managed: bool) -> Result<(PathBuf, PathBuf, RuntimeStatus), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let legacy_roots = candidate_roots(
        &exe,
        std::env::var_os("AETHERFLOW_LANGUAGE_DEVELOPMENT_ROOT").as_deref(),
    );
    let (managed, explicitly_bound) = managed_runtime_root_selection()?;
    let roots = if explicitly_bound {
        if !path_exists_or_inaccessible(&managed) {
            return Err("The bound caption package is not available.".into());
        }
        let state = managed_state(&managed, validate_managed)?;
        cache_managed_state(state.clone());
        bound_managed_root(&managed, state)?
    } else if path_exists_or_inaccessible(&managed) {
        let state = managed_state(&managed, validate_managed)?;
        cache_managed_state(state.clone());
        add_managed_root(legacy_roots, managed, state)?
    } else {
        legacy_roots
    };
    resolve_runtime(&roots, cfg!(target_os = "macos"))
        .ok_or_else(|| "Caption runtime is unavailable.".to_string())
}

fn managed_state(
    managed: &Path,
    validate_managed: bool,
) -> Result<caption_runtime::ManagedState, String> {
    if validate_managed {
        Ok(match caption_runtime::managed_info(managed) {
            Ok((_, components)) if components.is_empty() => caption_runtime::ManagedState::Empty,
            Ok((bytes, _)) => caption_runtime::ManagedState::Valid { bytes },
            Err(_) => caption_runtime::ManagedState::Damaged,
        })
    } else {
        cached_managed_state()
            .ok_or_else(|| "Installed caption runtime is being checked.".to_string())
    }
}

fn bound_managed_root(
    managed: &Path,
    state: caption_runtime::ManagedState,
) -> Result<Vec<PathBuf>, String> {
    match state {
        caption_runtime::ManagedState::Valid { .. } | caption_runtime::ManagedState::Empty => {
            Ok(vec![managed.to_path_buf()])
        }
        caption_runtime::ManagedState::Absent => {
            Err("The bound caption package is not available.".into())
        }
        caption_runtime::ManagedState::Damaged
        | caption_runtime::ManagedState::Repairable { .. } => {
            Err("The bound caption package is incomplete.".into())
        }
    }
}

fn add_managed_root(
    mut legacy: Vec<PathBuf>,
    managed: PathBuf,
    state: caption_runtime::ManagedState,
) -> Result<Vec<PathBuf>, String> {
    match state {
        caption_runtime::ManagedState::Valid { .. } => legacy.insert(0, managed),
        caption_runtime::ManagedState::Empty => return Ok(vec![managed]),
        caption_runtime::ManagedState::Absent => {}
        caption_runtime::ManagedState::Damaged
        | caption_runtime::ManagedState::Repairable { .. } => {
            return Err("Installed caption runtime is incomplete.".into());
        }
    }
    Ok(legacy)
}

fn managed_runtime_root_selection() -> Result<(PathBuf, bool), String> {
    let binding = crate::runtime_locations::managed_component_directory(
        crate::runtime_locations::ComponentId::CaptionPackage,
        "captions-runtime",
    )?;
    if let Some(path) = binding {
        return Ok((path, true));
    }
    let local_test = crate::app_profile::local_test_path("captions-runtime");
    select_managed_runtime_root(binding, local_test, || {
        #[cfg(target_os = "macos")]
        let base = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("User profile unavailable")?
            .join("Library/Application Support/AetherFlow");
        #[cfg(target_os = "windows")]
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or("User profile unavailable")?
            .join("AetherFlow");
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
            .ok_or("User profile unavailable")?
            .join("AetherFlow");
        Ok(base.join("captions-runtime"))
    })
}

fn select_managed_runtime_root(
    binding: Option<PathBuf>,
    local_test: Option<PathBuf>,
    fallback: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<(PathBuf, bool), String> {
    if let Some(path) = binding {
        return Ok((path, true));
    }
    if let Some(path) = local_test {
        return Ok((path, false));
    }
    Ok((fallback()?, false))
}

fn managed_runtime_root() -> Result<PathBuf, String> {
    managed_runtime_root_selection().map(|(path, _)| path)
}

fn managed_runtime_root_for_write() -> Result<PathBuf, String> {
    crate::runtime_locations::ensure_models_root()?;
    crate::runtime_locations::library_subdirectory("captions-runtime")?
        .ok_or("Choose a model library folder before installing caption models")?;
    managed_runtime_root()
}

fn payload_paths() -> Result<(PathBuf, PathBuf), String> {
    let exe =
        std::env::current_exe().map_err(|_| "Caption install source is unavailable".to_string())?;
    let dir = exe
        .parent()
        .ok_or("Caption install source is unavailable")?;
    let resources = dir.join("../Resources");
    Ok((
        resources.join("language-install-payload"),
        resources.join("language-install-manifest.json"),
    ))
}

fn path_exists_or_inaccessible(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

fn package_cache() -> &'static Mutex<Option<caption_runtime::PackageStatus>> {
    PACKAGE_STATUS_CACHE.get_or_init(|| Mutex::new(None))
}

fn cached_managed_state() -> Option<caption_runtime::ManagedState> {
    if let Some(state) = MANAGED_STATUS_CACHE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()?
        .clone()
    {
        return Some(state);
    }
    let cache = package_cache().lock().ok()?;
    let status = cache.as_ref()?;
    Some(status.managed.clone())
}

fn cache_managed_state(managed: caption_runtime::ManagedState) {
    if let Ok(mut cache) = MANAGED_STATUS_CACHE.get_or_init(|| Mutex::new(None)).lock() {
        *cache = Some(managed.clone());
    }
    if let Ok(mut cache) = package_cache().lock() {
        if let Some(status) = cache.as_mut() {
            apply_managed_state_to_package(status, managed);
        }
    }
}

fn apply_managed_state_to_package(
    status: &mut caption_runtime::PackageStatus,
    managed: caption_runtime::ManagedState,
) {
    // Runtime resolution is intentionally stricter than the manager's repair
    // assessment. A failed worker/readiness check must not erase the explicit
    // Repair action cached for this package.
    if matches!(
        &status.managed,
        caption_runtime::ManagedState::Repairable { .. }
    ) && matches!(&managed, caption_runtime::ManagedState::Damaged)
    {
        return;
    }
    if matches!(
        &managed,
        caption_runtime::ManagedState::Absent | caption_runtime::ManagedState::Empty
    ) {
        status.installed_components.clear();
    }
    status.managed = managed;
}

/// Returns readiness from the first package root containing an executable worker.
/// Files are checked for presence, readability, and nonzero size; model integrity is not verified.
pub fn runtime_status() -> RuntimeStatus {
    current_runtime(false)
        .map(|(_, _, status)| status)
        .unwrap_or_default()
}

/// Refresh the managed runtime's full manifest checks without touching the
/// embedded install payload. UI callers run this on a worker thread.
pub fn refresh_runtime_status() -> RuntimeStatus {
    let _guard = runtime_operation_lock().read().ok();
    let Ok(managed_root) = managed_runtime_root() else {
        return RuntimeStatus::default();
    };
    {
        let root = managed_root;
        let state = if path_exists_or_inaccessible(&root) {
            match caption_runtime::managed_info(&root) {
                Ok((_, components)) if components.is_empty() => {
                    caption_runtime::ManagedState::Empty
                }
                Ok((bytes, _)) => caption_runtime::ManagedState::Valid { bytes },
                Err(_) => caption_runtime::ManagedState::Damaged,
            }
        } else {
            caption_runtime::ManagedState::Absent
        };
        cache_managed_state(state);
    }
    runtime_status()
}

pub fn location() -> Result<(PathBuf, PathBuf), String> {
    current_runtime(true).map(|(worker, models, _)| (worker, models))
}

fn location_for(operation: Operation) -> Result<(PathBuf, PathBuf), String> {
    crate::runtime_locations::ensure_component_enabled(
        crate::runtime_locations::ComponentId::CaptionPackage,
    )?;
    let (worker, models, status) = current_runtime(true)?;
    if !status.available(operation) {
        return Err(status
            .missing_message(operation)
            .unwrap_or("Caption runtime is unavailable.")
            .into());
    }
    Ok((worker, models))
}

/// Full verification is intentionally cached for the UI. Install/remove and
/// every guarded worker launch perform fresh verification under the operation lock.
pub fn caption_package_status() -> caption_runtime::PackageStatus {
    let _guard = runtime_operation_lock().read().ok();
    if let Ok(cache) = package_cache().lock() {
        if let Some(status) = cache.as_ref() {
            let mut status = status.clone();
            status.busy = ACTIVE_JOBS.load(Ordering::Acquire) > 0;
            return status;
        }
    }
    let payload = payload_paths().ok();
    let payload_present = payload.as_ref().is_some_and(|(root, manifest)| {
        path_exists_or_inaccessible(root) || path_exists_or_inaccessible(manifest)
    });
    let Ok(managed_root) = managed_runtime_root() else {
        return caption_runtime::PackageStatus {
            payload_present,
            payload_available: false,
            managed: caption_runtime::ManagedState::Damaged,
            installed_components: Vec::new(),
            busy: ACTIVE_JOBS.load(Ordering::Acquire) > 0,
        };
    };
    let assessment = caption_runtime::assess_package(
        payload
            .as_ref()
            .map(|(root, manifest)| (root.as_path(), manifest.as_path())),
        Some(&managed_root),
    );
    let status = caption_runtime::PackageStatus {
        payload_present,
        payload_available: assessment.payload_available
            || caption_runtime::automatic_download_available(),
        managed: assessment.managed,
        installed_components: assessment.installed_components,
        busy: ACTIVE_JOBS.load(Ordering::Acquire) > 0,
    };
    if let Ok(mut cache) = package_cache().lock() {
        *cache = Some(status.clone());
    }
    status
}

/// Repair a strictly recognized managed caption root from the bundled,
/// verified package. This is an explicit operation and never affects a worker
/// resolution until the replacement verifies successfully.
pub fn repair_caption_package() -> Result<caption_runtime::RepairOutcome, String> {
    if !cfg!(target_os = "macos") {
        return Err("Caption package repair is supported only on macOS".into());
    }
    let _guard = runtime_operation_lock()
        .write()
        .map_err(|_| "Caption runtime is busy".to_string())?;
    if ACTIVE_JOBS.load(Ordering::Acquire) > 0 {
        return Err("Caption jobs are active".into());
    }
    let destination = managed_runtime_root_for_write()?;
    let (payload, manifest) = payload_paths()?;
    match caption_runtime::repair_managed_at(&payload, &manifest, &destination, false) {
        Ok(outcome) => {
            let managed = caption_runtime::ManagedState::Valid {
                bytes: outcome.bytes,
            };
            set_package_status(caption_runtime::PackageStatus {
                payload_present: true,
                payload_available: true,
                managed: managed.clone(),
                installed_components: outcome.components.clone(),
                busy: false,
            });
            cache_managed_state(managed);
            Ok(outcome)
        }
        Err(error) => {
            invalidate_package_status();
            Err(error)
        }
    }
}

pub fn caption_jobs_active() -> bool {
    ACTIVE_JOBS.load(Ordering::Acquire) > 0
}

pub fn install_caption_package() -> Result<u64, String> {
    if !cfg!(target_os = "macos") {
        return Err("Caption package installation is supported only on macOS".into());
    }
    let _guard = runtime_operation_lock()
        .write()
        .map_err(|_| "Caption runtime is busy".to_string())?;
    if ACTIVE_JOBS.load(Ordering::Acquire) > 0 {
        return Err("Caption jobs are active".into());
    }
    let destination = managed_runtime_root_for_write()?;
    let (payload, manifest) = payload_paths()?;
    match caption_runtime::install_at(&payload, &manifest, &destination, false) {
        Ok(bytes) => {
            set_package_status(caption_runtime::PackageStatus {
                payload_present: true,
                payload_available: true,
                managed: caption_runtime::ManagedState::Valid { bytes },
                installed_components: vec![
                    caption_runtime::CaptionComponent::Transcribe,
                    caption_runtime::CaptionComponent::Translate,
                ],
                busy: false,
            });
            cache_managed_state(caption_runtime::ManagedState::Valid { bytes });
            Ok(bytes)
        }
        Err(error) => {
            invalidate_package_status();
            Err(error)
        }
    }
}

pub fn remove_caption_package() -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("Caption package removal is supported only on macOS".into());
    }
    let _guard = runtime_operation_lock()
        .write()
        .map_err(|_| "Caption runtime is busy".to_string())?;
    if ACTIVE_JOBS.load(Ordering::Acquire) > 0 {
        return Err("Caption jobs are active".into());
    }
    let destination = managed_runtime_root()?;
    match caption_runtime::remove_at(&destination, false) {
        Ok(()) => {
            let (payload_present, payload_available) = package_cache()
                .lock()
                .ok()
                .and_then(|cache| {
                    cache
                        .as_ref()
                        .map(|status| (status.payload_present, status.payload_available))
                })
                .unwrap_or((false, false));
            set_package_status(caption_runtime::PackageStatus {
                payload_present,
                payload_available,
                managed: caption_runtime::ManagedState::Absent,
                installed_components: Vec::new(),
                busy: false,
            });
            cache_managed_state(caption_runtime::ManagedState::Absent);
            Ok(())
        }
        Err(error) => {
            invalidate_package_status();
            Err(error)
        }
    }
}

pub fn install_caption_component(
    component: caption_runtime::CaptionComponent,
) -> Result<u64, String> {
    install_caption_component_with_progress(component, Arc::new(AtomicBool::new(false)), |_| {})
}

pub fn install_caption_component_with_progress(
    component: caption_runtime::CaptionComponent,
    cancel: Arc<AtomicBool>,
    progress: impl Fn(crate::runtime_locations::InstallProgress),
) -> Result<u64, String> {
    if !cfg!(target_os = "macos") {
        return Err("Caption package installation is supported only on macOS".into());
    }
    let _guard = runtime_operation_lock()
        .write()
        .map_err(|_| "Caption runtime is busy".to_string())?;
    if ACTIVE_JOBS.load(Ordering::Acquire) > 0 {
        return Err("Caption jobs are active".into());
    }
    let destination = managed_runtime_root_for_write()?;
    crate::runtime_download::check_cancel(&cancel)?;
    let (payload, manifest) = payload_paths()?;
    let downloaded;
    let bundled = payload.is_dir() && manifest.is_file();
    let result = if bundled {
        progress(crate::runtime_locations::InstallProgress {
            phase: "Installing bundled caption component".into(),
            bytes_done: 0,
            bytes_total: None,
        });
        caption_runtime::install_component_at(&payload, &manifest, &destination, component, false)
    } else {
        downloaded = caption_runtime::prepare_downloaded_component_source(
            component,
            &destination,
            &cancel,
            &progress,
        )?;
        progress(crate::runtime_locations::InstallProgress {
            phase: "Installing verified caption component".into(),
            bytes_done: 0,
            bytes_total: None,
        });
        caption_runtime::install_downloaded_component_at(
            &downloaded.payload,
            &downloaded.manifest,
            &destination,
            component,
            false,
            &cancel,
        )
    };
    match result {
        Ok((bytes, installed_components)) => {
            let managed = caption_runtime::ManagedState::Valid { bytes };
            set_package_status(caption_runtime::PackageStatus {
                payload_present: bundled,
                payload_available: true,
                managed: managed.clone(),
                installed_components,
                busy: false,
            });
            cache_managed_state(managed);
            drop(_guard);
            crate::runtime_locations::bind_component(
                crate::runtime_locations::ComponentId::CaptionPackage,
                &destination,
            )?;
            crate::runtime_locations::set_component_enabled(
                crate::runtime_locations::ComponentId::CaptionPackage,
                true,
            )?;
            crate::runtime_locations::verify_component(
                crate::runtime_locations::ComponentId::CaptionPackage,
            )?;
            Ok(bytes)
        }
        Err(error) => {
            invalidate_package_status();
            Err(error)
        }
    }
}

pub fn remove_caption_component(
    component: caption_runtime::CaptionComponent,
) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("Caption package removal is supported only on macOS".into());
    }
    let _guard = runtime_operation_lock()
        .write()
        .map_err(|_| "Caption runtime is busy".to_string())?;
    if ACTIVE_JOBS.load(Ordering::Acquire) > 0 {
        return Err("Caption jobs are active".into());
    }
    let destination = managed_runtime_root()?;
    let cached_payload = package_cache()
        .lock()
        .ok()
        .and_then(|cache| {
            cache
                .as_ref()
                .map(|status| (status.payload_present, status.payload_available))
        })
        .unwrap_or((false, false));
    match caption_runtime::remove_component_at(&destination, component, false) {
        Ok((bytes, installed_components)) => {
            let has_components = !installed_components.is_empty();
            let managed = if installed_components.is_empty() {
                caption_runtime::ManagedState::Empty
            } else {
                caption_runtime::ManagedState::Valid { bytes }
            };
            set_package_status(caption_runtime::PackageStatus {
                payload_present: cached_payload.0,
                payload_available: cached_payload.1,
                managed: managed.clone(),
                installed_components,
                busy: false,
            });
            cache_managed_state(managed);
            drop(_guard);
            crate::runtime_locations::bind_component(
                crate::runtime_locations::ComponentId::CaptionPackage,
                &destination,
            )?;
            if has_components {
                crate::runtime_locations::verify_component(
                    crate::runtime_locations::ComponentId::CaptionPackage,
                )?;
            }
            Ok(())
        }
        Err(error) => {
            invalidate_package_status();
            Err(error)
        }
    }
}

fn set_package_status(status: caption_runtime::PackageStatus) {
    if let Ok(mut cache) = package_cache().lock() {
        *cache = Some(status);
    }
}

fn invalidate_package_status() {
    if let Ok(mut cache) = package_cache().lock() {
        *cache = None;
    }
    if let Ok(mut cache) = MANAGED_STATUS_CACHE.get_or_init(|| Mutex::new(None)).lock() {
        *cache = None;
    }
}
pub struct Job {
    child: Child,
    rx: mpsc::Receiver<Value>,
    registered: bool,
}
impl Drop for Job {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            let _ = Command::new("/bin/kill")
                .args(["-KILL", "--", &format!("-{}", self.child.id())])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if self.registered {
            ACTIVE_JOBS.fetch_sub(1, Ordering::AcqRel);
        }
    }
}
impl Job {
    pub fn start(request: &Value) -> Result<Self, String> {
        let _guard = runtime_operation_lock()
            .try_read()
            .map_err(|_| "Caption runtime is busy".to_string())?;
        let operation = Operation::from_request(request)?;
        if operation == Operation::Transcribe {
            let a = request["start_ms"].as_u64().ok_or("Invalid source start")?;
            let b = request["end_ms"].as_u64().ok_or("Invalid source end")?;
            let d = request["destination_ms"]
                .as_u64()
                .ok_or("Invalid destination time")?;
            if b <= a || b > 86400000 || b - a > 120000 || d > 86400000 - (b - a) {
                return Err("Choose a source range of 1–120,000 ms within one day".into());
            }
        }
        let (worker, models) = location_for(operation)?;
        let mut job = Self::spawn_locked(&worker, &[models], request, &[])?;
        // Only caption jobs borrow the installed caption runtime. Generic
        // generation workers use the same transport but own separate models.
        ACTIVE_JOBS.fetch_add(1, Ordering::AcqRel);
        job.registered = true;
        Ok(job)
    }
    pub fn spawn(
        worker: &std::path::Path,
        arguments: &[PathBuf],
        request: &Value,
    ) -> Result<Self, String> {
        let _guard = runtime_operation_lock()
            .try_read()
            .map_err(|_| "Caption runtime is busy".to_string())?;
        Self::spawn_locked(worker, arguments, request, &[])
    }

    /// Spawn an enrolled worker with a small explicit set of environment
    /// overrides. This lets model workers receive a selected library root
    /// without mutating the Studio process environment.
    pub fn spawn_with_env(
        worker: &std::path::Path,
        arguments: &[PathBuf],
        request: &Value,
        environment: &[(&str, Option<std::ffi::OsString>)],
    ) -> Result<Self, String> {
        let _guard = runtime_operation_lock()
            .try_read()
            .map_err(|_| "Caption runtime is busy".to_string())?;
        Self::spawn_locked(worker, arguments, request, environment)
    }

    fn spawn_locked(
        worker: &std::path::Path,
        arguments: &[PathBuf],
        request: &Value,
        environment: &[(&str, Option<std::ffi::OsString>)],
    ) -> Result<Self, String> {
        let mut command = Command::new(worker);
        command
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (name, value) in environment {
            if let Some(value) = value {
                command.env(name, value);
            } else {
                command.env_remove(name);
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let result = (|| {
            let mut input = child.stdin.take().ok_or("Missing worker input")?;
            let data = serde_json::to_vec(request).map_err(|e| e.to_string())?;
            if data.len() > 1048576 {
                return Err("Language request too large".into());
            }
            input
                .write_all(&data)
                .and_then(|_| input.write_all(b"\n"))
                .map_err(|e| e.to_string())
        })();
        if let Err(e) = result {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        let output = child.stdout.take().ok_or("Missing worker output")?;
        let (tx, rx) = mpsc::sync_channel(8);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = String::new();
                match reader.by_ref().take(1048577).read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) if line.len() <= 1048576 => {
                        let value = serde_json::from_str(&line).unwrap_or_else(
                            |_| serde_json::json!({"error":"Invalid language worker response"}),
                        );
                        if tx.send(value).is_err() {
                            break;
                        }
                    }
                    _ => {
                        let _ =
                            tx.send(serde_json::json!({"error":"Language response exceeds limit"}));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            child,
            rx,
            registered: false,
        })
    }
    pub fn poll(&mut self) -> Option<Value> {
        match self.rx.try_recv() {
            Ok(v) => Some(v),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(serde_json::json!({"error":"Language worker exited without a result"})),
        }
    }
}

#[cfg(test)]
mod runtime_tests {
    use super::*;
    use std::{
        ffi::OsStr,
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    static ROOT_ID: AtomicUsize = AtomicUsize::new(0);

    fn fixture_root(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "language-readiness-{name}-{}-{}",
            std::process::id(),
            ROOT_ID.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn worker(root: &Path) {
        let path = root.join(worker_relative_path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"fixture worker").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn files(root: &Path, operation: Operation) {
        let files: &[&str] = match operation {
            Operation::Transcribe => &[
                "models/whisper-tiny/config.json",
                "models/whisper-tiny/model.bin",
                "models/whisper-tiny/tokenizer.json",
                "models/whisper-tiny/vocabulary.txt",
            ],
            Operation::Translate => &[
                "models/opus-en-es/config.json",
                "models/opus-en-es/model.bin",
                "models/opus-en-es/shared_vocabulary.json",
                "models/opus-en-es/source.spm",
                "models/opus-en-es/target.spm",
            ],
        };
        for file in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"fixture model data").unwrap();
        }
    }

    #[test]
    fn worker_environment_override_is_scoped_and_can_remove_stale_roots() {
        let args = [
            PathBuf::from("-c"),
            PathBuf::from(
                "printf '{\"library\":\"%s\"}\\n' \"${AETHERFLOW_MODEL_LIBRARY_ROOT-unset}\"",
            ),
        ];
        let mut configured = Job::spawn_with_env(
            Path::new("/bin/sh"),
            &args,
            &serde_json::json!({"probe": true}),
            &[(
                "AETHERFLOW_MODEL_LIBRARY_ROOT",
                Some(OsStr::new("/selected/model/library").to_owned()),
            )],
        )
        .unwrap();
        let configured_event = poll_job(&mut configured);
        assert_eq!(configured_event["library"], "/selected/model/library");

        let mut cleared = Job::spawn_with_env(
            Path::new("/bin/sh"),
            &args,
            &serde_json::json!({"probe": true}),
            &[("AETHERFLOW_MODEL_LIBRARY_ROOT", None)],
        )
        .unwrap();
        let cleared_event = poll_job(&mut cleared);
        assert_eq!(cleared_event["library"], "unset");
    }

    fn poll_job(job: &mut Job) -> Value {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Some(event) = job.poll() {
                return event;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "worker probe timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn remove(root: &Path) {
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn caption_readiness_is_operation_specific_and_requires_nonempty_components() {
        let root = fixture_root("partial");
        worker(&root);
        let status = resolve_runtime(std::slice::from_ref(&root), false)
            .unwrap()
            .2;
        assert!(status.worker_available);
        assert!(!status.available(Operation::Transcribe));
        assert!(!status.available(Operation::Translate));
        assert_eq!(
            status.missing_message(Operation::Transcribe),
            Some("Speech model is unavailable.")
        );

        files(&root, Operation::Transcribe);
        let status = resolve_runtime(std::slice::from_ref(&root), false)
            .unwrap()
            .2;
        assert!(status.available(Operation::Transcribe));
        assert!(!status.available(Operation::Translate));
        assert!(status.transcription_bytes > 0);

        files(&root, Operation::Translate);
        let status = resolve_runtime(std::slice::from_ref(&root), false)
            .unwrap()
            .2;
        assert!(status.available(Operation::Transcribe));
        assert!(status.available(Operation::Translate));
        assert!(status.translation_bytes > 0);

        fs::write(root.join("models/opus-en-es/source.spm"), []).unwrap();
        let status = resolve_runtime(std::slice::from_ref(&root), false)
            .unwrap()
            .2;
        assert!(status.available(Operation::Transcribe));
        assert!(!status.available(Operation::Translate));
        assert_eq!(status.translation_bytes, 0);
        remove(&root);
    }

    #[test]
    fn speech_helper_is_required_only_for_transcription_when_requested() {
        let root = fixture_root("helper");
        worker(&root);
        files(&root, Operation::Transcribe);
        files(&root, Operation::Translate);
        let status = resolve_runtime(std::slice::from_ref(&root), true)
            .unwrap()
            .2;
        assert!(!status.available(Operation::Transcribe));
        assert!(status.available(Operation::Translate));
        assert_eq!(
            status.missing_message(Operation::Transcribe),
            Some("Speech runtime is incomplete.")
        );
        let helper = root.join("afs-movie");
        fs::write(&helper, b"fixture helper").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let status = resolve_runtime(std::slice::from_ref(&root), true)
            .unwrap()
            .2;
        assert!(status.available(Operation::Transcribe));
        assert!(status.available(Operation::Translate));
        remove(&root);
    }

    #[test]
    fn readiness_keeps_package_root_precedence_and_never_combines_roots() {
        let first = fixture_root("precedence-first");
        let second = fixture_root("precedence-second");
        worker(&first);
        worker(&second);
        files(&second, Operation::Transcribe);
        files(&second, Operation::Translate);
        let resolved = resolve_runtime(&[first.clone(), second.clone()], false).unwrap();
        assert_eq!(resolved.0, first.join(worker_relative_path()));
        assert!(!resolved.2.available(Operation::Transcribe));
        assert!(!resolved.2.available(Operation::Translate));

        let executable = Path::new("/Applications/AetherFlow.app/Contents/MacOS/studio");
        let dev = OsStr::new("/development/checkout");
        assert_eq!(
            candidate_roots(executable, Some(dev)),
            vec![
                PathBuf::from("/Applications/AetherFlow.app/Contents/MacOS/../Resources/language"),
                PathBuf::from("/Applications/AetherFlow.app/Contents/MacOS/language"),
                PathBuf::from("/development/checkout/out/language-package"),
            ]
        );
        remove(&first);
        remove(&second);
    }

    #[test]
    fn installed_caption_root_has_whole_package_precedence_and_damage_fails_closed() {
        let bundled = PathBuf::from("/app/Contents/Resources/language");
        let development = PathBuf::from("/checkout/out/language-package");
        let managed = PathBuf::from("/user-support/AetherFlow/captions-runtime");
        let roots = add_managed_root(
            vec![bundled.clone(), development.clone()],
            managed.clone(),
            caption_runtime::ManagedState::Valid { bytes: 300 },
        )
        .unwrap();
        assert_eq!(
            roots,
            vec![managed.clone(), bundled.clone(), development.clone()]
        );
        assert_eq!(
            add_managed_root(
                vec![bundled.clone()],
                development.clone(),
                caption_runtime::ManagedState::Absent
            )
            .unwrap(),
            vec![bundled.clone()],
        );
        assert_eq!(
            add_managed_root(
                vec![PathBuf::from("/bundled"), PathBuf::from("/development")],
                managed.clone(),
                caption_runtime::ManagedState::Empty,
            )
            .unwrap(),
            vec![managed.clone()],
            "an explicit empty receipt must suppress bundled and development fallback"
        );
        assert!(add_managed_root(
            vec![development],
            managed.clone(),
            caption_runtime::ManagedState::Damaged
        )
        .is_err());
        assert!(add_managed_root(
            vec![bundled.clone()],
            managed,
            caption_runtime::ManagedState::Repairable {
                bytes: 120,
                components: vec![caption_runtime::CaptionComponent::Transcribe],
            }
        )
        .is_err());
    }

    #[test]
    fn bound_caption_root_is_authoritative_for_runtime_resolution() {
        let bound = fixture_root("explicit-bound");
        let fallback = fixture_root("explicit-fallback");
        worker(&bound);
        worker(&fallback);
        files(&bound, Operation::Transcribe);
        files(&fallback, Operation::Translate);

        let (selected, explicitly_bound) = select_managed_runtime_root(
            Some(bound.clone()),
            Some(fixture_root("local-test")),
            || panic!("a bound CaptionPackage should not require a profile fallback path"),
        )
        .unwrap();
        assert_eq!(selected, bound);
        assert!(explicitly_bound);
        let roots = bound_managed_root(
            &selected,
            caption_runtime::ManagedState::Valid { bytes: 300 },
        )
        .unwrap();
        assert_eq!(roots, vec![selected.clone()]);
        let resolved = resolve_runtime(&roots, false).expect("bound runtime worker resolves");
        assert_eq!(resolved.0, selected.join(worker_relative_path()));
        assert!(resolved.2.available(Operation::Transcribe));
        assert!(!resolved.2.available(Operation::Translate));

        let missing = fixture_root("explicit-missing");
        assert!(bound_managed_root(&missing, caption_runtime::ManagedState::Absent).is_err());
        assert!(
            resolve_runtime(std::slice::from_ref(&fallback), false)
                .unwrap()
                .2
                .available(Operation::Translate),
            "the test fallback must be viable so refusal proves the bound path stays authoritative"
        );
        assert!(bound_managed_root(&selected, caption_runtime::ManagedState::Damaged).is_err());
        assert_eq!(
            bound_managed_root(&selected, caption_runtime::ManagedState::Empty).unwrap(),
            vec![selected],
            "an explicit empty receipt remains authoritative and cannot mix in fallback files"
        );
        remove(&bound);
        remove(&fallback);
        remove(&fixture_root("local-test"));
    }

    #[test]
    fn missing_configured_caption_library_never_selects_home_install_path() {
        let _env_guard = crate::runtime_locations::PROCESS_ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let profile = fixture_root("missing-library-profile");
        std::fs::create_dir_all(&profile).unwrap();
        let profile = profile.canonicalize().unwrap();
        std::fs::write(
            profile.join(".aetherflow-local-test-profile"),
            b"AetherFlow local test profile v1\n",
        )
        .unwrap();
        let home = fixture_root("missing-library-home");
        std::fs::create_dir_all(&home).unwrap();
        let home = home.canonicalize().unwrap();
        let library = fixture_root("missing-library-root");
        std::fs::create_dir_all(&library).unwrap();
        let previous_profile = std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE");
        let previous_home = std::env::var_os("HOME");
        std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", &profile);
        std::env::set_var("HOME", &home);
        crate::runtime_locations::choose_models_root(&library).unwrap();
        remove(&library);

        let resolved = managed_runtime_root();
        assert!(resolved.is_err());
        if cfg!(target_os = "macos") {
            for result in [
                repair_caption_package().map(|_| ()),
                install_caption_package().map(|_| ()),
                install_caption_component(caption_runtime::CaptionComponent::Transcribe)
                    .map(|_| ()),
            ] {
                assert!(
                    result
                        .unwrap_err()
                        .contains("Configured model library is unavailable"),
                    "caption writes must refuse an unavailable selected library before payload access"
                );
            }
        }
        assert!(
            !home
                .join("Library/Application Support/AetherFlow/captions-runtime")
                .exists(),
            "an unavailable configured library must not select an internal install path"
        );

        match previous_profile {
            Some(value) => std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", value),
            None => std::env::remove_var("AETHERFLOW_LOCAL_TEST_PROFILE"),
        }
        match previous_home {
            Some(value) => std::env::set_var("HOME", value),
            None => std::env::remove_var("HOME"),
        }
        remove(&profile);
        remove(&home);
    }

    #[test]
    fn caption_install_defaults_to_library_and_cancel_never_creates_package() {
        if !cfg!(target_os = "macos") {
            return;
        }
        let _env_guard = crate::runtime_locations::PROCESS_ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let profile = fixture_root("caption-write-profile");
        fs::create_dir_all(&profile).unwrap();
        let profile = profile.canonicalize().unwrap();
        fs::write(
            profile.join(".aetherflow-local-test-profile"),
            b"AetherFlow local test profile v1\n",
        )
        .unwrap();
        let home = fixture_root("caption-write-home");
        fs::create_dir_all(&home).unwrap();
        let home = home.canonicalize().unwrap();
        let previous_profile = std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE");
        let previous_home = std::env::var_os("HOME");
        std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", &profile);
        std::env::set_var("HOME", &home);

        let destination = managed_runtime_root_for_write().unwrap();
        assert_eq!(
            destination,
            profile.join("AetherFlow/Models/captions-runtime")
        );
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let result = install_caption_component_with_progress(
            caption_runtime::CaptionComponent::Transcribe,
            cancelled,
            |_| panic!("cancelled install must not download"),
        );
        assert!(result.unwrap_err().contains("cancelled"));
        assert!(
            !destination.exists(),
            "cancelled install must not publish a package"
        );
        assert!(
            !home
                .join("Library/Application Support/AetherFlow/captions-runtime")
                .exists(),
            "default caption writes must use the model library, never an internal fallback"
        );

        match previous_profile {
            Some(value) => std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", value),
            None => std::env::remove_var("AETHERFLOW_LOCAL_TEST_PROFILE"),
        }
        match previous_home {
            Some(value) => std::env::set_var("HOME", value),
            None => std::env::remove_var("HOME"),
        }
        remove(&profile);
        remove(&home);
    }

    #[test]
    fn repairable_package_cache_survives_strict_runtime_damage_but_never_resolves() {
        let components = vec![caption_runtime::CaptionComponent::Transcribe];
        let mut status = caption_runtime::PackageStatus {
            payload_present: true,
            payload_available: true,
            managed: caption_runtime::ManagedState::Repairable {
                bytes: 100,
                components: components.clone(),
            },
            installed_components: components.clone(),
            busy: false,
        };

        apply_managed_state_to_package(&mut status, caption_runtime::ManagedState::Damaged);
        assert!(status.can_repair());
        assert!(!status.can_install());
        assert!(!status.can_install_component(caption_runtime::CaptionComponent::Translate));
        assert!(!status.can_remove());
        assert!(!status.can_remove_component(caption_runtime::CaptionComponent::Transcribe));
        assert!(add_managed_root(
            vec![PathBuf::from("/bundled")],
            PathBuf::from("/managed"),
            status.managed.clone()
        )
        .is_err());
        assert_eq!(status.installed_components, components);

        apply_managed_state_to_package(
            &mut status,
            caption_runtime::ManagedState::Valid { bytes: 90 },
        );
        assert!(matches!(
            status.managed,
            caption_runtime::ManagedState::Valid { bytes: 90 }
        ));
    }

    #[test]
    fn empty_managed_receipt_suppresses_legacy_runtime_readiness() {
        let legacy = fixture_root("empty-receipt-legacy");
        worker(&legacy);
        files(&legacy, Operation::Transcribe);
        let managed = legacy.with_extension("managed-receipt");
        let roots = add_managed_root(
            vec![legacy.clone()],
            managed,
            caption_runtime::ManagedState::Empty,
        )
        .unwrap();
        assert_eq!(roots.len(), 1);
        assert!(resolve_runtime(&roots, false).is_none());
        remove(&legacy);
    }

    #[test]
    fn readiness_rejects_nonfiles_and_unknown_operations() {
        let root = fixture_root("invalid");
        worker(&root);
        files(&root, Operation::Transcribe);
        fs::remove_file(root.join("models/whisper-tiny/tokenizer.json")).unwrap();
        fs::create_dir(root.join("models/whisper-tiny/tokenizer.json")).unwrap();
        let status = resolve_runtime(std::slice::from_ref(&root), false)
            .unwrap()
            .2;
        assert!(!status.available(Operation::Transcribe));
        assert!(Operation::from_request(&serde_json::json!({"operation":"download"})).is_err());
        assert!(resolve_runtime(&[], false).is_none());
        remove(&root);

        let empty = fixture_root("empty-worker");
        let path = empty.join(worker_relative_path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, []).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(resolve_runtime(std::slice::from_ref(&empty), false).is_none());
        remove(&empty);
    }

    #[test]
    #[ignore = "requires the explicitly built offline language package"]
    fn real_packaged_job_and_cancellation() {
        let request = serde_json::json!({"version":1,"operation":"translate","language":"en","cues":[{"id":"cue-1","start_ms":0,"end_ms":1000,"text":"Hello world"}]});
        let mut job = Job::start(&request).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            assert!(std::time::Instant::now() < deadline, "Inference timed out");
            if let Some(event) = job.poll() {
                assert!(event.get("error").is_none(), "{event}");
                if let Some(result) = event.get("result") {
                    let result: ResultData = serde_json::from_value(result.clone()).unwrap();
                    result.validate().unwrap();
                    assert!(result.cues[0].text.to_lowercase().contains("hola"));
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        drop(job);
        let job = Job::start(&request).unwrap();
        let pid = job.child.id();
        drop(job);
        #[cfg(unix)]
        assert!(!Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success());
    }
    #[test]
    #[ignore = "requires an explicitly marked isolated profile containing a verified downloaded caption package"]
    fn real_downloaded_caption_component_removal_refreshes_receipts() {
        use crate::runtime_locations::{self, ComponentId, ComponentStatus};
        crate::app_profile::validate_startup().unwrap();
        let profile = PathBuf::from(
            std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").expect("explicit test profile"),
        );
        let destination = profile.join("AetherFlow/Models/captions-runtime");
        assert_eq!(
            caption_runtime::managed_components(&destination).unwrap(),
            vec![
                caption_runtime::CaptionComponent::Transcribe,
                caption_runtime::CaptionComponent::Translate
            ]
        );
        runtime_locations::bind_component(ComponentId::CaptionPackage, &destination).unwrap();
        runtime_locations::verify_component(ComponentId::CaptionPackage).unwrap();
        remove_caption_component(caption_runtime::CaptionComponent::Transcribe).unwrap();
        let snapshot = runtime_locations::snapshot().unwrap();
        assert_eq!(snapshot.caption_transcribe, ComponentStatus::Missing);
        assert_eq!(snapshot.caption_translate, ComponentStatus::Verified);
        assert!(!runtime_status().transcription_available);
        assert!(runtime_status().translation_available);
        remove_caption_component(caption_runtime::CaptionComponent::Translate).unwrap();
        let snapshot = runtime_locations::snapshot().unwrap();
        assert_eq!(snapshot.caption_transcribe, ComponentStatus::Missing);
        assert_eq!(snapshot.caption_translate, ComponentStatus::Missing);
        assert_eq!(
            caption_runtime::managed_state(&destination),
            caption_runtime::ManagedState::Empty
        );
        assert!(!runtime_status().transcription_available);
        assert!(!runtime_status().translation_available);
        assert_eq!(
            fs::read_dir(&destination).unwrap().count(),
            1,
            "only empty ownership receipt remains"
        );
    }
}
