//! Authored generation requests and retained results; inference never runs in evaluation.
use crate::{document::Document, editor, workflows as wf};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
};
type R<T> = Result<T, String>;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub asset: String,
    pub prompt: String,
    pub seed: u32,
    pub provider: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub prompt: String,
    pub seed: u32,
    pub width: u32,
    pub height: u32,
    pub versions: Vec<Version>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            prompt: String::new(),
            seed: 42,
            width: 512,
            height: 512,
            versions: vec![],
        }
    }
}
impl Settings {
    pub fn valid(&self) -> bool {
        self.prompt.len() <= 4096
            && self.width >= 128
            && self.height >= 128
            && self.width <= 1024
            && self.height <= 1024
            && self.width.is_multiple_of(16)
            && self.height.is_multiple_of(16)
            && self.versions.len() <= 64
            && self.versions.iter().all(|v| {
                !v.asset.is_empty()
                    && v.prompt.len() <= 4096
                    && !v.provider.is_empty()
                    && v.provider.len() <= 256
            })
    }
}
fn selection_path() -> R<PathBuf> {
    if let Some(path) = crate::app_profile::local_test_path("generation-package.json") {
        return Ok(path);
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"))
    };
    Ok(base
        .ok_or("User profile unavailable")?
        .join("AetherFlow/generation-package.json"))
}

const MAX_WORKER_BYTES: u64 = 256 * 1024 * 1024;
const FLUX_NODE_WORKER: &[u8] = include_bytes!("../tools/generation/flux_node_worker.py");
const FLUX_NODE_ADAPTERS: [(&str, &[u8]); 3] = [
    (
        "storyboard_flux.py",
        include_bytes!("../tools/generation/storyboard_flux.py"),
    ),
    (
        "lineart_pilot.py",
        include_bytes!("../tools/generation/lineart_pilot.py"),
    ),
    (
        "flux_image_output.py",
        include_bytes!("../tools/generation/flux_image_output.py"),
    ),
];
const FLUX_NODE_NETWORK_PROFILE: &str = "(version 1) (allow default) (deny network*)";
const FLUX_NODE_SHAPES: [(u32, u32); 2] = [(128, 128), (512, 512)];
pub(crate) const QUALIFIED_FLUX_NODE_SOURCE_DIGESTS: [(&str, &str); 4] = [
    (
        "flux_node_worker.py",
        "91d9e7180fc29a8894531e5befacaf579e9d318b11d2259fb241747ff433b489",
    ),
    (
        "storyboard_flux.py",
        "b473026aedd982ce81775beb270af0665567d17828117e6d330e7adce9ed9d7d",
    ),
    (
        "lineart_pilot.py",
        "9b4fbb029450c7c22e7b06884d8b5c16d6491aa31e0041c9a861037c10153079",
    ),
    (
        "flux_image_output.py",
        "f04d44e452d9f4bf13547d4fb7b4653231af17fb6febe9801aa606db37039f83",
    ),
];

pub(crate) fn hex_digest(bytes: &[u8]) -> String {
    crate::particle_bake::sha256(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn valid_digest(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    })
}

fn read_package_manifest(root: &Path) -> R<serde_json::Value> {
    use std::io::Read;
    let path = root.join("package.json");
    let path_meta =
        std::fs::symlink_metadata(&path).map_err(|_| "Choose an AetherFlow generation package")?;
    if path_meta.file_type().is_symlink() || !path_meta.is_file() || path_meta.len() > 8192 {
        return Err("Invalid package manifest".into());
    }
    let path_identity = file_identity(&path_meta)?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let mut file = options
        .open(&path)
        .map_err(|_| "Could not open package manifest safely")?;
    let opened = file.metadata().map_err(|e| e.to_string())?;
    if file_identity(&opened)? != path_identity {
        return Err("Package manifest changed while opening".into());
    }
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    file.by_ref()
        .take(8193)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != opened.len() || bytes.len() > 8192 {
        return Err("Package manifest changed while reading".into());
    }
    let after = file.metadata().map_err(|e| e.to_string())?;
    if file_identity(&after)? != path_identity {
        return Err("Package manifest changed while reading".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

fn expected_operation_digest(manifest: &serde_json::Value, kind: &str) -> R<String> {
    let operation = manifest
        .get("operations")
        .and_then(|operations| operations.get(kind))
        .ok_or("Generation operation is not accepted by this package")?;
    if operation.get("accepted") != Some(&serde_json::Value::Bool(true))
        || operation.get("gpu_required") != Some(&serde_json::Value::Bool(true))
    {
        return Err("Generation operation is not GPU-accepted".into());
    }
    if kind == "image_generate" && !has_exact_validated_image_shapes(operation) {
        return Err("Image operation has no exact validated GPU shape contract".into());
    }
    if !valid_digest(
        manifest
            .get("adapter_source_sha256")
            .and_then(|v| v.as_str()),
    ) {
        return Err("Generation package source provenance is invalid".into());
    }
    let digest = manifest
        .get("worker_sha256")
        .and_then(|v| v.as_str())
        .ok_or("Generation package worker digest is missing")?;
    if !valid_digest(Some(digest)) {
        return Err("Generation package worker digest is invalid".into());
    }
    let backends = operation
        .get("backends")
        .and_then(|value| value.as_array())
        .ok_or("Generation operation GPU backends are missing")?;
    let required_backend = if kind == "image_generate" || cfg!(target_os = "macos") {
        "mps"
    } else {
        "cuda"
    };
    if kind == "image_generate" && !cfg!(target_os = "macos") {
        return Err("image generation requires the MPS runtime on macOS".into());
    }
    if !backends
        .iter()
        .any(|value| value.as_str() == Some(required_backend))
    {
        return Err("Generation operation has no accepted GPU backend on this platform".into());
    }
    Ok(digest.to_owned())
}

fn has_exact_validated_image_shapes(operation: &serde_json::Value) -> bool {
    let Some(shapes) = operation
        .get("validated_shapes")
        .and_then(|value| value.as_array())
    else {
        return false;
    };
    let mut parsed = Vec::with_capacity(shapes.len());
    for shape in shapes {
        let Some(object) = shape.as_object() else {
            return false;
        };
        if object.len() != 2 {
            return false;
        }
        let (Some(width), Some(height)) = (
            object.get("width").and_then(|value| value.as_u64()),
            object.get("height").and_then(|value| value.as_u64()),
        ) else {
            return false;
        };
        parsed.push((width, height));
    }
    parsed.sort_unstable();
    parsed == vec![(128_u64, 128_u64), (512_u64, 512_u64)]
}

fn image_shape_validated(manifest: &serde_json::Value, width: u32, height: u32) -> bool {
    manifest
        .get("operations")
        .and_then(|operations| operations.get("image_generate"))
        .filter(|operation| has_exact_validated_image_shapes(operation))
        .and_then(|operation| operation.get("validated_shapes"))
        .and_then(|value| value.as_array())
        .is_some_and(|shapes| {
            shapes.iter().any(|shape| {
                shape.get("width").and_then(|value| value.as_u64()) == Some(width as u64)
                    && shape.get("height").and_then(|value| value.as_u64()) == Some(height as u64)
            })
        })
}

/// Cheap capability summary for Runtime Manager. This does not hash or launch the worker.
pub fn operation_available(root: &Path, kind: &str) -> bool {
    read_package_manifest(root)
        .ok()
        .and_then(|manifest| expected_operation_digest(&manifest, kind).ok())
        .is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
    len: u64,
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
}

fn file_identity(metadata: &std::fs::Metadata) -> R<FileIdentity> {
    if !metadata.is_file() {
        return Err("Generation worker is not a regular file".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(FileIdentity {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            dev: metadata.dev(),
            ino: metadata.ino(),
        })
    }
    #[cfg(not(unix))]
    {
        Ok(FileIdentity {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

fn verify_worker_digest(path: &Path, expected: &str) -> R<FileIdentity> {
    use std::io::Read;
    let path_before = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if path_before.file_type().is_symlink() {
        return Err("Generation worker must not be a symlink".into());
    }
    let before = file_identity(&path_before)?;
    if before.len == 0 || before.len > MAX_WORKER_BYTES {
        return Err("Generation worker size is invalid".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let file = options
        .open(path)
        .map_err(|_| "Could not open generation worker safely")?;
    let opened = file_identity(&file.metadata().map_err(|e| e.to_string())?)?;
    if opened != before {
        return Err("Generation worker changed while opening".into());
    }
    let mut bytes = Vec::with_capacity(before.len as usize);
    (&file)
        .take(MAX_WORKER_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let after_handle = file_identity(&file.metadata().map_err(|e| e.to_string())?)?;
    let after_path = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if after_handle != before
        || file_identity(&after_path)? != before
        || bytes.len() as u64 != before.len
    {
        return Err("Generation worker changed while verifying".into());
    }
    if hex_digest(&bytes) != expected {
        return Err("Generation worker digest does not match package".into());
    }
    Ok(before)
}

pub(crate) fn verify_flux_node_sources(worker: &Path) -> R<()> {
    let directory = worker
        .parent()
        .ok_or("FLUX worker directory is unavailable")?;
    verify_worker_digest(worker, &hex_digest(FLUX_NODE_WORKER))?;
    for (name, bytes) in FLUX_NODE_ADAPTERS {
        verify_worker_digest(&directory.join(name), &hex_digest(bytes))?;
    }
    Ok(())
}

pub(crate) fn flux_node_sources_match_qualification() -> bool {
    if !flux_node_embedded_sources_match_qualification() {
        return false;
    }
    let Ok(worker) = flux_node_worker_location() else {
        return false;
    };
    let Some(directory) = worker.parent() else {
        return false;
    };
    let embedded =
        std::iter::once(("flux_node_worker.py", FLUX_NODE_WORKER)).chain(FLUX_NODE_ADAPTERS);
    for ((name, bytes), (qualified_name, qualified_digest)) in
        embedded.zip(QUALIFIED_FLUX_NODE_SOURCE_DIGESTS)
    {
        if name != qualified_name || hex_digest(bytes) != qualified_digest {
            return false;
        }
        let path = if name == "flux_node_worker.py" {
            worker.clone()
        } else {
            directory.join(name)
        };
        if verify_worker_digest(&path, qualified_digest).is_err() {
            return false;
        }
    }
    true
}

pub(crate) fn flux_node_embedded_sources_match_qualification() -> bool {
    std::iter::once(("flux_node_worker.py", FLUX_NODE_WORKER))
        .chain(FLUX_NODE_ADAPTERS)
        .zip(QUALIFIED_FLUX_NODE_SOURCE_DIGESTS)
        .all(|((name, bytes), (qualified_name, qualified_digest))| {
            name == qualified_name && hex_digest(bytes) == qualified_digest
        })
}

fn spawn_if_not_cancelled(
    cancelled: &AtomicBool,
    spawn: impl FnOnce() -> R<crate::language::Job>,
) -> R<crate::language::Job> {
    if cancelled.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    spawn()
}

enum JobState {
    Pending(Receiver<R<crate::language::Job>>),
    Running(crate::language::Job),
}

pub struct Job {
    state: JobState,
    cancelled: Arc<AtomicBool>,
}

impl Job {
    fn pending(
        worker: PathBuf,
        models: PathBuf,
        directory: PathBuf,
        request: serde_json::Value,
        expected_digest: String,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let thread_cancelled = Arc::clone(&cancelled);
        std::thread::spawn(move || {
            let result = (|| {
                if thread_cancelled.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                let verified_identity = verify_worker_digest(&worker, &expected_digest)?;
                if thread_cancelled.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                let current_path = std::fs::symlink_metadata(&worker).map_err(|e| e.to_string())?;
                if file_identity(&current_path)? != verified_identity {
                    return Err("Generation worker changed before launch".into());
                }
                spawn_if_not_cancelled(&thread_cancelled, || {
                    crate::language::Job::spawn(&worker, &[models, directory], &request)
                })
            })();
            // A dropped receiver causes an already-spawned Job to be dropped here,
            // which kills/reaps the child through language::Job::Drop.
            let _ = tx.send(result);
        });
        Self {
            state: JobState::Pending(rx),
            cancelled,
        }
    }

    fn pending_flux(
        python: PathBuf,
        worker: PathBuf,
        model_root: PathBuf,
        directory: PathBuf,
        request: serde_json::Value,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let thread_cancelled = Arc::clone(&cancelled);
        std::thread::spawn(move || {
            let result = (|| {
                if thread_cancelled.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                let expected_digest = hex_digest(FLUX_NODE_WORKER);
                let verified_identity = verify_worker_digest(&worker, &expected_digest)?;
                let worker_directory = worker
                    .parent()
                    .ok_or("FLUX worker directory is unavailable")?;
                let mut adapter_identities = Vec::with_capacity(FLUX_NODE_ADAPTERS.len());
                for (name, source) in FLUX_NODE_ADAPTERS {
                    let path = worker_directory.join(name);
                    let identity = verify_worker_digest(&path, &hex_digest(source))?;
                    adapter_identities.push((path, identity));
                }
                let model_canonical = model_root
                    .canonicalize()
                    .map_err(|_| "Bind an available canonical FLUX model directory")?;
                if model_canonical != model_root || !model_root.is_dir() {
                    return Err("The bound FLUX model path changed before launch".into());
                }
                let venv_root = python
                    .parent()
                    .and_then(Path::parent)
                    .ok_or("Bound MFLUX environment path is invalid")?;
                if venv_root.canonicalize().map_err(|e| e.to_string())? != venv_root
                    || !venv_root.join("pyvenv.cfg").is_file()
                    || !python.metadata().is_ok_and(|metadata| metadata.is_file())
                {
                    return Err("The bound MFLUX virtual environment is unavailable".into());
                }
                crate::runtime_locations::validate_flux_job_binding(&model_root, venv_root)?;
                if !FLUX_NODE_SHAPES.contains(&(
                    request["width"].as_u64().unwrap_or_default() as u32,
                    request["height"].as_u64().unwrap_or_default() as u32,
                )) {
                    return Err(
                        "FLUX supports only its explicitly qualified 128×128 and 512×512 shapes"
                            .into(),
                    );
                }
                let current_path = std::fs::symlink_metadata(&worker).map_err(|e| e.to_string())?;
                if file_identity(&current_path)? != verified_identity {
                    return Err("FLUX adapter changed before launch".into());
                }
                for (path, identity) in &adapter_identities {
                    let current_path =
                        std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
                    if file_identity(&current_path)? != *identity {
                        return Err("FLUX adapter source changed before launch".into());
                    }
                }
                if thread_cancelled.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                let sandbox = Path::new("/usr/bin/sandbox-exec");
                if !sandbox.is_file() {
                    return Err("The required network-denied worker sandbox is unavailable".into());
                }
                // Validate a configured library in the pending worker, then
                // pass it explicitly to the pilot adapter. Never let an
                // inherited stale environment silently select another root.
                let _ = crate::runtime_locations::library_subdirectory("models")?;
                let library_root =
                    crate::runtime_locations::library_root()?.map(|path| path.into_os_string());
                let environment = [("AETHERFLOW_MODEL_LIBRARY_ROOT", library_root)];
                let arguments = [
                    PathBuf::from("-p"),
                    PathBuf::from(FLUX_NODE_NETWORK_PROFILE),
                    python,
                    PathBuf::from("-I"),
                    PathBuf::from("-B"),
                    worker,
                    PathBuf::from("--node-request"),
                    model_root,
                    directory.clone(),
                ];
                spawn_if_not_cancelled(&thread_cancelled, || {
                    crate::language::Job::spawn_with_env(
                        sandbox,
                        &arguments,
                        &request,
                        &environment,
                    )
                })
            })();
            let _ = tx.send(result);
        });
        Self {
            state: JobState::Pending(rx),
            cancelled,
        }
    }

    pub fn from_running(job: crate::language::Job) -> Self {
        Self {
            state: JobState::Running(job),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn poll(&mut self) -> Option<serde_json::Value> {
        let pending = match &self.state {
            JobState::Pending(receiver) => Some(receiver.try_recv()),
            JobState::Running(_) => None,
        };
        if let Some(result) = pending {
            match result {
                Ok(Ok(job)) => self.state = JobState::Running(job),
                Ok(Err(error)) => return Some(serde_json::json!({"error": error})),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    return Some(serde_json::json!({"error": "Generation admission stopped"}));
                }
            }
        }
        match &mut self.state {
            JobState::Running(job) => job.poll(),
            JobState::Pending(_) => None,
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

pub fn package(root: &Path) -> R<(PathBuf, PathBuf)> {
    let v = read_package_manifest(root)?;
    if v["format"] != "aetherflow.generation-runtime" || v["version"] != 1 {
        return Err("Unsupported generation package".into());
    }
    let platform = if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    if v["platform"] != platform {
        return Err("Generation package is for another platform".into());
    }
    let worker = root.join(if cfg!(windows) {
        "afs-generation/afs-generation.exe"
    } else {
        "afs-generation/afs-generation"
    });
    if !std::fs::metadata(&worker).is_ok_and(|metadata| metadata.is_file()) {
        return Err("Generation worker missing for this platform".into());
    }
    Ok((worker, root.join("models")))
}
pub fn location() -> R<(PathBuf, PathBuf)> {
    if let Ok(bytes) = std::fs::read(selection_path()?) {
        if bytes.len() < 8192 {
            if let Ok(path) = serde_json::from_slice::<PathBuf>(&bytes) {
                return package(&path);
            }
        }
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let parent = exe.parent().ok_or("Application path unavailable")?;
    for root in [
        parent.join("../Resources/generation"),
        parent.join("generation"),
    ] {
        if let Ok(p) = package(&root) {
            return Ok(p);
        }
    }
    if let Some(root) = std::env::var_os("AETHERFLOW_GENERATION_DEVELOPMENT_ROOT") {
        return package(&PathBuf::from(root).join("out/generation-package"));
    }
    Err("Select the standalone generation package in Runtime Manager".into())
}
pub fn select(root: &Path) -> R<()> {
    package(root)?;
    let dest = selection_path()?;
    std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
    let tmp = dest.with_extension("tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec(&root.canonicalize().map_err(|e| e.to_string())?).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(tmp, dest).map_err(|e| e.to_string())
}
/// Installed byte count from the bounded manifest; no model weights read on the UI thread.
pub fn model_bytes(root: &Path) -> Option<u64> {
    if std::fs::metadata(root.join("files.json")).ok()?.len() > 1_048_576 {
        return None;
    }
    let files: std::collections::BTreeMap<String, String> =
        serde_json::from_slice(&std::fs::read(root.join("files.json")).ok()?).ok()?;
    if files.len() > 4096 {
        return None;
    }
    files.keys().try_fold(0u64, |sum, name| {
        if Path::new(name)
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return None;
        }
        sum.checked_add(std::fs::metadata(root.join(name)).ok()?.len())
    })
}
pub fn start(kind: &str, settings: &Settings, directory: &Path) -> R<Job> {
    if kind == "image_generate" {
        return match crate::runtime_locations::resolve_image_provider()? {
            crate::runtime_locations::ResolvedImageProvider::LegacySelectedPackage {
                package_root,
                ..
            } => start_in_package(&package_root, kind, settings, directory),
            crate::runtime_locations::ResolvedImageProvider::Flux2Klein {
                model_root,
                python,
                ..
            } => start_flux_node(settings, directory, model_root, python),
        };
    }
    let (worker, _) = location()?;
    let root = worker
        .parent()
        .and_then(Path::parent)
        .ok_or("Generation package root unavailable")?;
    start_in_package(root, kind, settings, directory)
}

pub fn runtime_provider_label() -> R<String> {
    match crate::runtime_locations::selected_image_provider()? {
        crate::runtime_locations::ImageProvider::LegacySelectedPackage => {
            let (worker, _) = location()?;
            let root = worker
                .parent()
                .and_then(Path::parent)
                .ok_or("Generation package root unavailable")?;
            if operation_available(root, "image_generate") {
                Ok("selected legacy generation package".into())
            } else {
                Ok("selected legacy package · Image Generator is not accepted; choose a qualified provider in Runtime Manager".into())
            }
        }
        crate::runtime_locations::ImageProvider::Flux2Klein => {
            Ok("FLUX.2 Klein · MLX Metal · verified before each job".into())
        }
    }
}

pub(crate) fn flux_node_worker_location() -> R<PathBuf> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let parent = executable.parent().ok_or("Application path unavailable")?;
    let bundled = parent.join("../Resources/generation/flux_node_worker.py");
    if let Ok(path) = bundled.canonicalize() {
        if path.is_file() {
            return Ok(path);
        }
    }
    if let Some(root) = std::env::var_os("AETHERFLOW_GENERATION_DEVELOPMENT_ROOT") {
        let source = PathBuf::from(root).join("tools/generation/flux_node_worker.py");
        if source.canonicalize().is_ok_and(|path| path == source) && source.is_file() {
            return Ok(source);
        }
    }
    Err("The verified FLUX Image Generator worker is not bundled".into())
}

fn start_flux_node(
    settings: &Settings,
    directory: &Path,
    model_root: PathBuf,
    python: PathBuf,
) -> R<Job> {
    if !settings.valid() || settings.prompt.trim().is_empty() {
        return Err("Enter a prompt and valid image dimensions".into());
    }
    if !FLUX_NODE_SHAPES.contains(&(settings.width, settings.height)) {
        return Err(
            "FLUX supports only its explicitly qualified 128×128 and 512×512 shapes".into(),
        );
    }
    if directory.exists() || directory.is_symlink() {
        return Err("Choose a new generation scratch directory".into());
    }
    let worker = flux_node_worker_location()?;
    Ok(Job::pending_flux(
        python,
        worker,
        model_root,
        directory.to_path_buf(),
        serde_json::json!({"version":1,"kind":"image_generate","prompt":settings.prompt,"seed":settings.seed,"width":settings.width,"height":settings.height}),
    ))
}

/// Start one accepted operation from an already selected package root. Runtime
/// uses `start`; this entrypoint also lets isolated lifecycle tests exercise the
/// same manifest, worker digest, model path, cancellation, and launch checks.
pub fn start_in_package(root: &Path, kind: &str, settings: &Settings, directory: &Path) -> R<Job> {
    if !settings.valid()
        || settings.prompt.trim().is_empty()
        || !["image_generate", "hdri_generate"].contains(&kind)
    {
        return Err("Enter a prompt and valid image dimensions".into());
    }
    let (worker, models) = package(root)?;
    let manifest = read_package_manifest(root)?;
    let expected_digest = expected_operation_digest(&manifest, kind)?;
    if kind == "image_generate"
        && !image_shape_validated(&manifest, settings.width, settings.height)
    {
        return Err("This image package supports only its explicitly validated dimensions; saved settings were not changed".into());
    }
    let model = if kind == "image_generate" {
        "z-image-turbo/model_index.json"
    } else {
        "hdri/model.pt"
    };
    if !models.join(model).is_file() {
        return Err(format!(
            "Model missing: {model}. Update the installed generation package."
        ));
    }
    Ok(Job::pending(
        worker,
        models,
        directory.to_path_buf(),
        serde_json::json!({"version":1,"kind":kind,"prompt":settings.prompt,"seed":settings.seed,"width":settings.width,"height":settings.height}),
        expected_digest,
    ))
}
/// Called only after the UI verifies the captured session/revision. One normal edit owns all changes.
pub fn accept(
    doc: &Document,
    workflow: &str,
    node: &str,
    file: &Path,
    directory: &Path,
    provider: &str,
) -> R<Document> {
    let mut next = doc.clone();
    let mut book = wf::read(doc)?;
    let n = book
        .workflows
        .iter_mut()
        .find(|w| w.id == workflow)
        .and_then(|w| w.nodes.iter_mut().find(|n| n.id == node))
        .ok_or("Generator was removed")?;
    let s = n.generation.as_mut().ok_or("Not a generator")?;
    if s.versions.len() >= 64 {
        return Err("Generator version limit reached (64)".into());
    }
    let expected = match n.kind.as_str() {
        "image_generate" => "png",
        "hdri_generate" => "exr",
        _ => return Err("Not a generator".into()),
    };
    if file.extension().and_then(|v| v.to_str()) != Some(expected)
        || file.is_symlink()
        || provider.is_empty()
        || provider.len() > 256
    {
        return Err("Invalid generator output format or provenance".into());
    }
    let id = editor::unique_layer_id(&next);
    let mut item = crate::media::import(file, directory, id.clone()).map_err(|e| e.to_string())?;
    if item.kind != "image" {
        return Err("Generator must return an image".into());
    }
    item.name = format!("{} · version {}", n.name, s.versions.len() + 1);
    n.item = Some(id.clone());
    n.item_name = item.name.clone();
    n.item_kind = "image".into();
    s.versions.push(Version {
        asset: id,
        prompt: s.prompt.clone(),
        seed: s.seed,
        provider: provider.into(),
    });
    next.assets.push(item);
    editor::feature(&mut next, "project-items.v1");
    editor::feature(&mut next, "media-sources.v1");
    wf::store(&mut next, &book)?;
    next.validate().map_err(|e| e.to_string())?;
    Ok(next)
}

#[cfg(test)]
mod admission_v3_tests {
    use super::*;

    fn accepted_manifest() -> serde_json::Value {
        serde_json::json!({
            "format": "aetherflow.generation-runtime",
            "version": 1,
            "platform": if cfg!(target_os = "macos") { "darwin" } else if cfg!(windows) { "win32" } else { "linux" },
            "adapter_source_sha256": "a".repeat(64),
            "worker_sha256": "b".repeat(64),
            "operations": {
                "hdri_generate": { "accepted": true, "gpu_required": true, "backends": [if cfg!(target_os = "macos") { "mps" } else { "cuda" }] },
                "image_generate": { "accepted": false, "gpu_required": true, "backends": [] }
            }
        })
    }

    #[test]
    fn per_operation_acceptance_does_not_conflate_image_and_hdri() {
        let manifest = accepted_manifest();
        assert_eq!(
            expected_operation_digest(&manifest, "hdri_generate").unwrap(),
            "b".repeat(64)
        );
        assert!(expected_operation_digest(&manifest, "image_generate").is_err());
        assert!(expected_operation_digest(&manifest, "unknown").is_err());
        let mut malformed = manifest.clone();
        malformed["operations"]["hdri_generate"]["gpu_required"] = serde_json::json!(false);
        assert!(expected_operation_digest(&malformed, "hdri_generate").is_err());
        let mut wrong_backend = manifest;
        wrong_backend["operations"]["hdri_generate"]["backends"] = serde_json::json!(["cpu"]);
        assert!(expected_operation_digest(&wrong_backend, "hdri_generate").is_err());
        let mut missing_digest = accepted_manifest();
        missing_digest
            .as_object_mut()
            .unwrap()
            .remove("worker_sha256");
        assert!(expected_operation_digest(&missing_digest, "hdri_generate").is_err());
        let mut malformed_digest = accepted_manifest();
        malformed_digest["worker_sha256"] = serde_json::json!("B".repeat(64));
        assert!(expected_operation_digest(&malformed_digest, "hdri_generate").is_err());
    }

    #[test]
    fn image_manifest_requires_exact_shapes_and_keeps_hdri_independent() {
        let mut manifest = accepted_manifest();
        let image_shapes = serde_json::json!([
            {"width":128,"height":128},
            {"width":512,"height":512}
        ]);
        manifest["operations"]["image_generate"] = serde_json::json!({
            "accepted": true,
            "gpu_required": true,
            "backends": ["mps"],
            "validated_shapes": image_shapes
        });
        assert_eq!(
            expected_operation_digest(&manifest, "hdri_generate").unwrap(),
            "b".repeat(64)
        );
        assert_eq!(
            expected_operation_digest(&manifest, "image_generate").is_ok(),
            cfg!(target_os = "macos")
        );
        assert!(image_shape_validated(&manifest, 128, 128));
        assert!(image_shape_validated(&manifest, 512, 512));
        for unsupported in [(256, 256), (128, 512), (1024, 1024)] {
            assert!(!image_shape_validated(
                &manifest,
                unsupported.0,
                unsupported.1
            ));
        }

        let mut missing = manifest.clone();
        missing["operations"]["image_generate"]
            .as_object_mut()
            .unwrap()
            .remove("validated_shapes");
        assert!(expected_operation_digest(&missing, "image_generate").is_err());
        let mut extra = manifest.clone();
        extra["operations"]["image_generate"]["validated_shapes"][0]["width"] =
            serde_json::json!(256);
        assert!(expected_operation_digest(&extra, "image_generate").is_err());
        let mut duplicate = manifest;
        duplicate["operations"]["image_generate"]["validated_shapes"][1] =
            serde_json::json!({"width":128,"height":128});
        assert!(expected_operation_digest(&duplicate, "image_generate").is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn unsupported_image_shape_refuses_before_worker_launch_or_output_creation() {
        let root = std::env::temp_dir().join(format!(
            "afs-generation-shape-refusal-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let worker_dir = root.join("afs-generation");
        std::fs::create_dir_all(&worker_dir).unwrap();
        let worker = worker_dir.join("afs-generation");
        let marker = root.join("worker-started");
        let worker_bytes = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
        std::fs::write(&worker, worker_bytes.as_bytes()).unwrap();
        let platform = if cfg!(target_os = "macos") {
            "darwin"
        } else if cfg!(windows) {
            "win32"
        } else {
            "linux"
        };
        let manifest = serde_json::json!({
            "format":"aetherflow.generation-runtime", "version":1, "platform":platform,
            "adapter_source_sha256":"a".repeat(64),
            "worker_sha256":hex_digest(worker_bytes.as_bytes()),
            "operations":{
                "image_generate":{"accepted":true,"gpu_required":true,"backends":["mps"],
                    "validated_shapes":[{"width":128,"height":128},{"width":512,"height":512}]}
            }
        });
        std::fs::write(
            root.join("package.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        let settings = Settings {
            prompt: "shape refusal".into(),
            seed: 1,
            width: 256,
            height: 256,
            versions: vec![],
        };
        let output = root.join("output-must-not-be-created");
        let error = start_in_package(&root, "image_generate", &settings, &output)
            .err()
            .expect("unsupported image shape must be refused");
        assert!(error.contains("explicitly validated dimensions"), "{error}");
        assert!(!output.exists());
        assert!(!marker.exists(), "worker launched before shape refusal");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn worker_digest_is_bounded_regular_and_matches_open_file_bytes() {
        let root = std::env::temp_dir().join(format!(
            "afs-generation-admission-v3-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("worker");
        let bytes = b"synthetic worker bytes";
        std::fs::write(&path, bytes).unwrap();
        assert!(verify_worker_digest(&path, &hex_digest(bytes)).is_ok());
        assert!(verify_worker_digest(&path, &"0".repeat(64)).is_err());
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_WORKER_BYTES + 1)
            .unwrap();
        assert!(verify_worker_digest(&path, &hex_digest(bytes)).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let link = root.join("worker-link");
            symlink(&path, &link).unwrap();
            assert!(verify_worker_digest(&link, &hex_digest(bytes)).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn dropping_pending_admission_kills_a_child_that_raced_with_cancel() {
        use std::{os::unix::fs::PermissionsExt, time::Duration};
        let root = std::env::temp_dir().join(format!(
            "afs-generation-pending-v3-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let worker = root.join("worker.sh");
        let started = root.join("started");
        let started_tmp = root.join("started.tmp");
        std::fs::write(
            &worker,
            format!(
                r#"#!/bin/sh
read request
/bin/sleep 30 &
child=$!
printf '%s %s\n' "$$" "$child" > '{}'
/bin/mv '{}' '{}'
wait "$child"
"#,
                started_tmp.display(),
                started_tmp.display(),
                started.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&worker, std::fs::Permissions::from_mode(0o700)).unwrap();
        let bytes = std::fs::read(&worker).unwrap();
        let job = Job::pending(
            worker,
            root.clone(),
            root.clone(),
            serde_json::json!({}),
            hex_digest(&bytes),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !started.exists() {
            assert!(std::time::Instant::now() < deadline, "worker did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        let pids: Vec<i32> = std::fs::read_to_string(&started)
            .unwrap()
            .split_whitespace()
            .map(|value| value.parse().unwrap())
            .collect();
        assert_eq!(pids.len(), 2);
        assert_ne!(pids[0], pids[1]);
        for pid in &pids {
            assert_eq!(
                unsafe { libc::kill(*pid, 0) },
                0,
                "recorded process was not alive before drop"
            );
        }
        // Do not poll: keep the receiver unread while the worker is admitted and
        // prove that dropping the Pending wrapper disposes the queued child job.
        drop(job);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let alive = pids.iter().any(|pid| unsafe { libc::kill(*pid, 0) } == 0);
            if !alive {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "pending-job drop left a worker/process-group child alive: {pids:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancellation_between_verification_and_spawn_refuses_without_child() {
        let cancelled = AtomicBool::new(true);
        let spawned = std::sync::atomic::AtomicUsize::new(0);
        let result = spawn_if_not_cancelled(&cancelled, || {
            spawned.fetch_add(1, Ordering::SeqCst);
            Err("must not execute".into())
        });
        assert!(result.is_err());
        assert_eq!(spawned.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn authored_generation_json_contract_is_unchanged() {
        let settings = Settings::default();
        let value = serde_json::to_value(&settings).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 5);
        let version = Version {
            asset: "asset".into(),
            prompt: "prompt".into(),
            seed: 7,
            provider: "provider".into(),
        };
        let version_value = serde_json::to_value(&version).unwrap();
        assert_eq!(version_value.as_object().unwrap().len(), 4);
        assert_eq!(
            serde_json::from_value::<Version>(version_value).unwrap(),
            version
        );
    }
}
