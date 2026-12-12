//! Explicit, profile-scoped bindings for installed model components.
//!
//! The default model library lives in per-user application data. Explicit model
//! installation downloads, verifies and binds supported models. Choosing a root
//! or binding existing files never moves bytes. Model and runtime readiness differ.

use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, OnceLock},
};

const FORMAT: &str = "aetherflow.runtime-locations";
const VERSION: u32 = 2;
const READABLE_VERSIONS: [u32; 2] = [1, VERSION];
const CONFIG_NAME: &str = "runtime-locations.json";
const MAX_CONFIG_BYTES: u64 = 8 * 1024 * 1024;
/// Jobs need this much currently available memory; installation rejects Macs
/// whose total physical memory cannot possibly satisfy the same job guard.
pub const FLUX_MIN_AVAILABLE_MEMORY_BYTES: u64 = 10 * 1024 * 1024 * 1024;
pub const FLUX_REQUIREMENTS: &str =
    "Apple silicon · macOS 26.2+ · 10 GiB available memory (16 GB system RAM recommended)";
const QUALIFIED_FLUX_MODEL_DIGEST: &str =
    "a359788d232a30a242f73bd4573a7a4bc4a31e8aab1a8c8a1478d2f47e318434";
const QUALIFIED_MFLUX_RUNTIME_DIGEST: &str =
    "364aa1495392a884a3c176675d2d8a0f520b1829957a09d7f3435e70a752c90a";

/// Tests that redirect process-wide profile variables share this lock across
/// modules so the two-thread validation run cannot cross-route fixtures.
#[cfg(test)]
pub(crate) static PROCESS_ENV_TEST_LOCK: Mutex<()> = Mutex::new(());

#[path = "runtime_locations/flux_install.rs"]
mod flux_install;

/// Whether this build has a platform-compatible source-pinned automatic
/// installer. This is download availability, not inference qualification.
pub fn automatic_install_available(id: ComponentId) -> bool {
    match id {
        ComponentId::RotoSamSmall => true,
        ComponentId::CaptionPackage => crate::caption_runtime::automatic_download_available(),
        ComponentId::ZImageModel => false,
        ComponentId::Flux2KleinModel | ComponentId::MfluxRuntime => {
            cfg!(all(target_os = "macos", target_arch = "aarch64"))
                && flux_install::qualified_runtime_digest().is_some()
        }
    }
}

/// Source-embedded qualification evidence from actual offline MLX Metal jobs.
/// These records only qualify the exact model/runtime/adapter inventory above.
pub const FLUX_NODE_QUALIFICATIONS: [FluxNodeQualification; 2] = [
    FluxNodeQualification {
        width: 128,
        height: 128,
        seed: 1707,
        steps: 4,
        prompt: "A quiet geometric landscape study in muted natural colors",
        output_sha256: "3dc74060f6665663cbc0e39df8f96540705a69d695be56d6677ba1f2cb227560",
        peak_mlx_bytes: 4_659_273_556,
    },
    FluxNodeQualification {
        width: 512,
        height: 512,
        seed: 1707,
        steps: 4,
        prompt: "A quiet geometric landscape study in muted natural colors",
        output_sha256: "bba112bb9dafb817e23edf4462032bdd310fb30a61918779d6201878741507e9",
        peak_mlx_bytes: 4_772_858_708,
    },
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FluxNodeQualification {
    pub width: u32,
    pub height: u32,
    pub seed: u64,
    pub steps: u32,
    pub prompt: &'static str,
    pub output_sha256: &'static str,
    pub peak_mlx_bytes: u64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum ComponentId {
    Flux2KleinModel,
    MfluxRuntime,
    ZImageModel,
    CaptionPackage,
    RotoSamSmall,
}

impl ComponentId {
    const ALL: [Self; 5] = [
        Self::Flux2KleinModel,
        Self::MfluxRuntime,
        Self::ZImageModel,
        Self::CaptionPackage,
        Self::RotoSamSmall,
    ];
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ImageProvider {
    #[default]
    LegacySelectedPackage,
    Flux2Klein,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ComponentStatus {
    Missing,
    Detected,
    Verified,
    Qualified,
    RuntimeMissing,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub format: String,
    pub version: u32,
    pub models_root: Option<PathBuf>,
    #[serde(default)]
    pub backup_root: Option<PathBuf>,
    pub bindings: BTreeMap<ComponentId, PathBuf>,
    #[serde(default)]
    disabled_components: BTreeSet<ComponentId>,
    #[serde(default)]
    pub image_provider: ImageProvider,
    #[serde(default)]
    verification_receipts: BTreeMap<ComponentId, VerificationReceipt>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            models_root: None,
            backup_root: None,
            bindings: BTreeMap::new(),
            disabled_components: BTreeSet::new(),
            image_provider: ImageProvider::LegacySelectedPackage,
            verification_receipts: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct VerificationReceipt {
    path: PathBuf,
    component_digest: String,
    file_stamps: Vec<FileStamp>,
    #[serde(default)]
    caption_components: Vec<crate::caption_runtime::CaptionComponent>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct FileStamp {
    relative_path: String,
    bytes: u64,
    #[serde(default)]
    kind: String,
    modified_nanos: Option<u128>,
    device: Option<u64>,
    inode: Option<u64>,
    changed_nanos: Option<i128>,
}

type CachedConfig = Option<(PathBuf, Option<FileStamp>, Arc<Config>)>;
static CONFIG_CACHE: OnceLock<Mutex<CachedConfig>> = OnceLock::new();

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct ComponentResolution {
    pub id: ComponentId,
    pub path: Option<PathBuf>,
    pub status: ComponentStatus,
    pub bytes: Option<u64>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Snapshot {
    pub models_root: Option<PathBuf>,
    pub image_provider: ImageProvider,
    pub components: Vec<ComponentResolution>,
    pub caption_transcribe: ComponentStatus,
    pub caption_translate: ComponentStatus,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResolvedImageProvider {
    LegacySelectedPackage {
        package_root: PathBuf,
        worker: PathBuf,
        models: PathBuf,
    },
    Flux2Klein {
        model_root: PathBuf,
        venv_root: PathBuf,
        python: PathBuf,
    },
}

/// Exact production settings location for diagnostic/acceptance receipts.
#[doc(hidden)]
pub fn configuration_path() -> Result<PathBuf, String> {
    config_path()
}

fn config_path() -> Result<PathBuf, String> {
    if let Some(profile) = std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE") {
        let root = PathBuf::from(profile);
        validate_profile_root(&root)?;
        return Ok(root.join("AetherFlow").join(CONFIG_NAME));
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|path| PathBuf::from(path).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|path| PathBuf::from(path).join(".local/share"))
            })
    };
    Ok(base
        .ok_or("User application data directory unavailable")?
        .join("AetherFlow")
        .join(CONFIG_NAME))
}

fn validate_profile_root(root: &Path) -> Result<(), String> {
    const MARKER: &[u8] = b"AetherFlow local test profile v1\n";
    if !root.is_absolute()
        || root
            .components()
            .any(|part| part == std::path::Component::ParentDir)
    {
        return Err("local test profile must be absolute and normalized".into());
    }
    if root.canonicalize().map_err(|error| error.to_string())? != root {
        return Err("local test profile must not contain symlinked path components".into());
    }
    if fs::read(root.join(".aetherflow-local-test-profile"))
        .map_err(|_| "local test profile marker is unavailable")?
        != MARKER
    {
        return Err("local test profile marker is invalid".into());
    }
    Ok(())
}

fn load_at(path: &Path) -> Result<Config, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(error) => return Err(format!("Could not inspect runtime locations: {error}")),
    };
    if !metadata.file_type().is_file() || metadata.len() > MAX_CONFIG_BYTES {
        return Err("Runtime locations file is invalid or oversized".into());
    }
    let bytes =
        fs::read(path).map_err(|error| format!("Could not read runtime locations: {error}"))?;
    if bytes.len() as u64 != metadata.len() || bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err("Runtime locations file changed while reading".into());
    }
    let config: Config = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Invalid runtime locations file: {error}"))?;
    validate_config(&config)?;
    Ok(config)
}

fn cached_config() -> Result<Arc<Config>, String> {
    let path = config_path()?;
    let stamp = match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            Some(stamp_for(&path, ".")?)
        }
        Ok(_) => return Err("Runtime locations file is invalid".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("Could not inspect runtime locations: {error}")),
    };
    let cache = CONFIG_CACHE.get_or_init(|| Mutex::new(None));
    if let Some((cached_path, cached_stamp, config)) = cache
        .lock()
        .map_err(|_| "Runtime locations cache is unavailable")?
        .as_ref()
    {
        if *cached_path == path && *cached_stamp == stamp {
            return Ok(Arc::clone(config));
        }
    }
    let config = Arc::new(load_at(&path)?);
    *cache
        .lock()
        .map_err(|_| "Runtime locations cache is unavailable")? =
        Some((path, stamp, Arc::clone(&config)));
    Ok(config)
}

fn validate_config(config: &Config) -> Result<(), String> {
    if config.format != FORMAT || !READABLE_VERSIONS.contains(&config.version) {
        return Err("Unsupported runtime locations format".into());
    }
    if config
        .bindings
        .keys()
        .any(|id| !ComponentId::ALL.contains(id))
        || config
            .verification_receipts
            .keys()
            .any(|id| !ComponentId::ALL.contains(id))
    {
        return Err("Runtime locations contains an unsupported component".into());
    }
    for (id, path) in &config.bindings {
        if !path.is_absolute()
            || path
                .components()
                .any(|part| part == std::path::Component::ParentDir)
        {
            return Err(format!("Invalid canonical path for {id:?}"));
        }
    }
    if let Some(root) = &config.models_root {
        if !root.is_absolute()
            || root
                .components()
                .any(|part| part == std::path::Component::ParentDir)
        {
            return Err("Invalid canonical models root".into());
        }
    }
    if let Some(root) = &config.backup_root {
        if !root.is_absolute()
            || root
                .components()
                .any(|part| part == std::path::Component::ParentDir)
        {
            return Err("Invalid canonical model backup root".into());
        }
    }
    if config.version == 1
        && (!config.disabled_components.is_empty() || config.backup_root.is_some())
    {
        return Err("Version 1 runtime locations contains version 2 settings".into());
    }
    Ok(())
}

fn save_at(path: &Path, config: &Config) -> Result<(), String> {
    let mut config = config.clone();
    config.version = VERSION;
    validate_config(&config)?;
    let parent = path
        .parent()
        .ok_or("Runtime locations path has no parent")?;
    reject_settings_redirection(parent)?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create runtime settings directory: {error}"))?;
    let parent = validated_settings_directory(parent)?;
    let path = parent.join(
        path.file_name()
            .ok_or("Runtime settings filename is missing")?,
    );
    let bytes = serde_json::to_vec(&config).map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err("Runtime locations file exceeds its size limit".into());
    }
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("Could not create runtime settings transaction: {error}"))?;
    let result = (|| {
        file.write_all(&bytes).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);
        fs::rename(&temporary, &path).map_err(|error| error.to_string())?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Windows canonicalization adds a verbatim prefix to ordinary drive paths.
/// Validate the directory's actual type and ancestors before accepting that
/// spelling change, then build both transaction names in the resolved parent.
fn validated_settings_directory(parent: &Path) -> Result<PathBuf, String> {
    if !parent.is_absolute()
        || parent
            .components()
            .any(|part| part == std::path::Component::ParentDir)
    {
        return Err("Runtime settings directory must be absolute and normalized".into());
    }
    reject_settings_redirection(parent)?;
    let canonical = parent.canonicalize().map_err(|error| error.to_string())?;
    #[cfg(not(windows))]
    if canonical != parent {
        return Err("Runtime settings directory must be canonical".into());
    }
    Ok(canonical)
}

fn reject_settings_redirection(parent: &Path) -> Result<(), String> {
    for ancestor in parent.ancestors() {
        let metadata = match fs::symlink_metadata(ancestor) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.to_string()),
        };
        #[cfg(windows)]
        let redirected = {
            use std::os::windows::fs::MetadataExt;
            metadata.file_attributes() & 0x400 != 0
        };
        #[cfg(not(windows))]
        let redirected = metadata.file_type().is_symlink();
        if !metadata.is_dir() || redirected {
            return Err("Runtime settings directory cannot contain links or junctions".into());
        }
    }
    Ok(())
}

fn canonical_existing(path: &Path, want_directory: bool) -> Result<PathBuf, String> {
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("Selected path is unavailable: {error}"))?;
    let metadata = fs::metadata(&canonical).map_err(|error| error.to_string())?;
    if (want_directory && !metadata.is_dir()) || (!want_directory && !metadata.is_file()) {
        return Err("Selected path has the wrong file type".into());
    }
    Ok(canonical)
}

fn clear_receipt(config: &mut Config, id: ComponentId) {
    config.verification_receipts.remove(&id);
}

pub fn snapshot() -> Result<Snapshot, String> {
    let config = load_at(&config_path()?)?;
    let mut view = snapshot_for(&config)?;
    view.models_root = Some(effective_models_root(&config)?);
    Ok(view)
}

/// Return the application-level provider choice without scanning or hashing
/// model trees. Safe for small UI labels; readiness comes from `snapshot`.
pub fn selected_image_provider() -> Result<ImageProvider, String> {
    Ok(cached_config()?.image_provider)
}

/// Resolve the explicitly bound component path for runtime launchers.
/// Invalid profile/config state is an error; callers must not fall back globally.
pub fn component_binding(id: ComponentId) -> Result<Option<PathBuf>, String> {
    Ok(cached_config()?.bindings.get(&id).cloned())
}

pub fn bindings_snapshot() -> Result<BTreeMap<ComponentId, PathBuf>, String> {
    Ok(cached_config()?.bindings.clone())
}

fn snapshot_for(config: &Config) -> Result<Snapshot, String> {
    let receipt_current = config
        .verification_receipts
        .iter()
        .map(|(id, receipt)| {
            (
                *id,
                receipt.path == *config.bindings.get(id).unwrap_or(&receipt.path)
                    && receipt_is_current(&receipt.path, &receipt.file_stamps),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut components = Vec::with_capacity(ComponentId::ALL.len());
    for id in ComponentId::ALL {
        let path = config.bindings.get(&id).cloned();
        let (status, bytes, detail) = match path.as_ref() {
            None => (
                ComponentStatus::Missing,
                None,
                "No component path is bound".into(),
            ),
            Some(path) => component_status(
                config,
                id,
                path,
                receipt_current.get(&id).copied().unwrap_or(false),
                receipt_current
                    .get(&ComponentId::MfluxRuntime)
                    .copied()
                    .unwrap_or(false),
            ),
        };
        components.push(ComponentResolution {
            id,
            path,
            status,
            bytes,
            detail,
        });
    }
    let transcribe =
        caption_component_status(config, crate::caption_runtime::CaptionComponent::Transcribe);
    let translate =
        caption_component_status(config, crate::caption_runtime::CaptionComponent::Translate);
    Ok(Snapshot {
        models_root: config.models_root.clone(),
        image_provider: config.image_provider,
        components,
        caption_transcribe: transcribe,
        caption_translate: translate,
    })
}

fn component_status(
    config: &Config,
    id: ComponentId,
    path: &Path,
    receipt_current: bool,
    runtime_receipt_current: bool,
) -> (ComponentStatus, Option<u64>, String) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return (
            ComponentStatus::Missing,
            None,
            "Bound component path is not available".into(),
        );
    };
    let want_directory = id != ComponentId::RotoSamSmall;
    if metadata.file_type().is_symlink()
        || (want_directory && !metadata.is_dir())
        || (!want_directory && !metadata.is_file())
    {
        return (
            ComponentStatus::Detected,
            Some(metadata.len()),
            "Bound path has an unexpected file type".into(),
        );
    }
    if id == ComponentId::CaptionPackage && caption_is_explicitly_empty(path) {
        return (
            ComponentStatus::Missing,
            Some(0),
            "Optional caption components were removed".into(),
        );
    }
    let bytes = if metadata.is_file() {
        Some(metadata.len())
    } else {
        directory_bytes(path)
    };
    let receipt = config.verification_receipts.get(&id);
    if let Some(receipt) = receipt {
        if receipt.path == path && receipt_current {
            if id == ComponentId::Flux2KleinModel
                && flux_qualification_is_current(config, path, true, runtime_receipt_current)
            {
                return (
                    ComponentStatus::Qualified,
                    bytes,
                    "Qualified by exact 128×128 and 512×512 MLX Metal receipts for the pinned model, runtime, and adapter sources".into(),
                );
            }
            return (
                ComponentStatus::Verified,
                bytes,
                format!("Verified content digest {}", receipt.component_digest),
            );
        }
    }
    if id == ComponentId::MfluxRuntime && !mflux_runtime_shape(path) {
        return (
            ComponentStatus::RuntimeMissing,
            bytes,
            "Expected MFLUX virtual environment launcher or pyvenv.cfg is missing".into(),
        );
    }
    if id == ComponentId::Flux2KleinModel && flux_model_sentinels(path) {
        return (
            ComponentStatus::Detected,
            bytes,
            "Pinned FLUX files found; run background verification before use".into(),
        );
    }
    if id == ComponentId::RotoSamSmall && !metadata.len().eq(&184_416_285) {
        return (
            ComponentStatus::Detected,
            bytes,
            "SAM 2.1 small checkpoint size differs from the enrolled manifest".into(),
        );
    }
    (
        ComponentStatus::Detected,
        bytes,
        "Files detected; content hashes have not been verified".into(),
    )
}

fn directory_bytes(path: &Path) -> Option<u64> {
    let _ = path;
    // A shallow directory sum is not a complete package size. Only show bytes
    // from a verified inventory receipt, which covers its exact enrolled files.
    None
}

fn flux_qualification_is_current(
    config: &Config,
    model_path: &Path,
    model_receipt_current: bool,
    runtime_receipt_current: bool,
) -> bool {
    let Some(model_receipt) = config
        .verification_receipts
        .get(&ComponentId::Flux2KleinModel)
    else {
        return false;
    };
    let Some(runtime_path) = config.bindings.get(&ComponentId::MfluxRuntime) else {
        return false;
    };
    let Some(runtime_receipt) = config.verification_receipts.get(&ComponentId::MfluxRuntime) else {
        return false;
    };
    model_receipt.path == model_path
        && model_receipt.component_digest == QUALIFIED_FLUX_MODEL_DIGEST
        && model_receipt_current
        && runtime_receipt.path == *runtime_path
        && qualified_mflux_digest(&runtime_receipt.component_digest)
        && runtime_receipt_current
        && crate::generation::flux_node_sources_match_qualification()
        && FLUX_NODE_QUALIFICATIONS.len() == 2
}

fn qualified_mflux_digest(digest: &str) -> bool {
    digest == QUALIFIED_MFLUX_RUNTIME_DIGEST
        || flux_install::qualified_runtime_digest().is_some_and(|expected| digest == expected)
}

pub(crate) fn mflux_runtime_launcher(root: &Path) -> PathBuf {
    let frozen = root.join("AetherFlowFluxRuntime.app/Contents/MacOS/afs-flux-runtime");
    if frozen.is_file() {
        frozen
    } else {
        root.join("bin/python")
    }
}

fn mflux_runtime_shape(path: &Path) -> bool {
    path.join("pyvenv.cfg").is_file()
        && mflux_runtime_launcher(path)
            .metadata()
            .is_ok_and(|m| m.is_file())
}

fn flux_model_sentinels(path: &Path) -> bool {
    [
        "text_encoder/0.safetensors",
        "text_encoder/1.safetensors",
        "transformer/0.safetensors",
        "transformer/1.safetensors",
        "vae/0.safetensors",
        "tokenizer/tokenizer.json",
    ]
    .iter()
    .all(|relative| path.join(relative).is_file())
}

fn receipt_is_current(path: &Path, stamps: &[FileStamp]) -> bool {
    if stamps.is_empty() {
        return false;
    }
    stamps.iter().all(|stamp| {
        let relative = Path::new(&stamp.relative_path);
        let root_stamp = stamp.relative_path == ".";
        if !root_stamp
            && relative
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return false;
        }
        let mut parent = path.to_path_buf();
        for component in relative.components().take(if root_stamp {
            0
        } else {
            relative.components().count().saturating_sub(1)
        }) {
            parent.push(component);
            if !fs::symlink_metadata(&parent)
                .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
            {
                return false;
            }
        }
        let file = if root_stamp {
            path.to_path_buf()
        } else {
            path.join(&stamp.relative_path)
        };
        let Ok(metadata) = fs::symlink_metadata(&file) else {
            return false;
        };
        if metadata.file_type().is_symlink()
            || metadata.len() != stamp.bytes
            || (stamp.kind == "dir" && !metadata.is_dir())
            || (stamp.kind != "dir" && !metadata.is_file())
        {
            return false;
        }
        let modified_nanos = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos());
        if modified_nanos != stamp.modified_nanos {
            return false;
        }
        let (device, inode, changed_nanos) = metadata_identity(&metadata);
        device == stamp.device && inode == stamp.inode && changed_nanos == stamp.changed_nanos
    })
}

fn stamp_for(path: &Path, relative_path: &str) -> Result<FileStamp, String> {
    let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    let modified_nanos = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos());
    let (device, inode, changed_nanos) = metadata_identity(&metadata);
    Ok(FileStamp {
        relative_path: relative_path.to_owned(),
        bytes: metadata.len(),
        kind: if metadata.is_dir() { "dir" } else { "file" }.into(),
        modified_nanos,
        device,
        inode,
        changed_nanos,
    })
}

fn stamps_from_worker(
    root: &Path,
    value: &serde_json::Value,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Vec<FileStamp>, String> {
    let files = value
        .get("files")
        .and_then(serde_json::Value::as_array)
        .filter(|files| !files.is_empty() && files.len() <= 32768)
        .ok_or("Verifier returned an invalid bounded file inventory")?;
    let mut stamps = Vec::with_capacity(files.len() + 16);
    let mut directories = std::collections::BTreeSet::new();
    for row in files {
        crate::runtime_download::check_cancel(cancel)?;
        let relative = row
            .get("path")
            .and_then(serde_json::Value::as_str)
            .ok_or("Verifier inventory path is missing")?;
        let relative_path = Path::new(relative);
        if relative_path.as_os_str().is_empty()
            || relative_path
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err("Verifier returned an unsafe inventory path".into());
        }
        let path = root.join(relative_path);
        let metadata = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || row.get("bytes").and_then(serde_json::Value::as_u64) != Some(metadata.len())
        {
            return Err("Verified component changed before receipt enrollment".into());
        }
        for parent in relative_path
            .parent()
            .into_iter()
            .flat_map(Path::ancestors)
            .take_while(|parent| !parent.as_os_str().is_empty())
        {
            directories.insert(parent.to_path_buf());
        }
        stamps.push(stamp_for(&path, relative)?);
    }
    for relative in directories {
        crate::runtime_download::check_cancel(cancel)?;
        let path = root.join(&relative);
        let metadata = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err("Verified component directory changed before receipt enrollment".into());
        }
        stamps.push(stamp_for(
            &path,
            relative.to_str().ok_or("Invalid inventory path")?,
        )?);
    }
    stamps.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(stamps)
}

fn run_flux_verifier_with_cancel(
    python: &Path,
    worker: &Path,
    args: &[&str],
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<serde_json::Value, String> {
    crate::runtime_download::check_cancel(cancel)?;
    if !python.is_file() {
        return Err("The bound MFLUX runtime or verified FLUX worker is unavailable".into());
    }
    crate::generation::verify_flux_node_sources(worker)?;
    let output = crate::runtime_download::run_bounded_command(
        Command::new("/usr/bin/sandbox-exec")
            .arg("-p")
            .arg("(version 1) (allow default) (deny network*)")
            .arg(python)
            .args(["-I", "-B"])
            .arg(worker)
            .args(args),
        cancel,
        std::time::Duration::from_secs(30 * 60),
        8 * 1024 * 1024,
    )?;
    if !output.status.success() {
        return Err(format!(
            "FLUX verification failed: {}",
            String::from_utf8_lossy(&output.stderr)
                .trim()
                .chars()
                .take(1024)
                .collect::<String>()
        ));
    }
    let value: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "FLUX verifier returned invalid JSON")?;
    value.get("verified").cloned().ok_or_else(|| {
        value
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or("FLUX verification did not complete")
            .to_owned()
    })
}

/// Verify one explicitly bound component. Call from a background task: model
/// hashing and the signed SAM capability check may take several seconds.
pub fn verify_component(id: ComponentId) -> Result<Snapshot, String> {
    verify_component_with_cancel(id, &std::sync::atomic::AtomicBool::new(false))
}

pub fn verify_component_with_cancel(
    id: ComponentId,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Snapshot, String> {
    crate::runtime_download::check_cancel(cancel)?;
    let path = config_path()?;
    let mut config = load_at(&path)?;
    let bound = config
        .bindings
        .get(&id)
        .cloned()
        .ok_or_else(|| format!("Bind {id:?} before verifying it"))?;
    let mut caption_components = Vec::new();
    let (component_digest, file_stamps) = match id {
        ComponentId::Flux2KleinModel | ComponentId::MfluxRuntime => {
            let runtime_root = config
                .bindings
                .get(&ComponentId::MfluxRuntime)
                .ok_or("Bind the MFLUX virtual environment first")?;
            if !mflux_runtime_shape(runtime_root) {
                return Err("The bound MFLUX virtual environment is incomplete".into());
            }
            let python = mflux_runtime_launcher(runtime_root);
            let worker = crate::generation::flux_node_worker_location()?;
            let result = if id == ComponentId::Flux2KleinModel {
                run_flux_verifier_with_cancel(
                    &python,
                    &worker,
                    &[
                        "--verify-model",
                        bound.to_str().ok_or("Invalid FLUX model path")?,
                    ],
                    cancel,
                )?
            } else {
                run_flux_verifier_with_cancel(
                    &python,
                    &worker,
                    &[
                        "--verify-runtime",
                        runtime_root.to_str().ok_or("Invalid MFLUX path")?,
                    ],
                    cancel,
                )?
            };
            let digest_key = if id == ComponentId::Flux2KleinModel {
                "model_inventory_sha256"
            } else {
                "runtime_identity_sha256"
            };
            let digest = result
                .get(digest_key)
                .and_then(serde_json::Value::as_str)
                .filter(|value| {
                    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
                .ok_or("Verifier omitted its pinned identity digest")?
                .to_owned();
            if id == ComponentId::Flux2KleinModel
                && (result.get("model").and_then(serde_json::Value::as_str)
                    != Some("mlx-community/flux2-klein-4b-4bit")
                    || result.get("revision").and_then(serde_json::Value::as_str)
                        != Some("860e87183ceb29e39627c0612ebd66d8ea66e68c"))
            {
                return Err(
                    "Bound model identity differs from the enrolled FLUX.2 Klein revision".into(),
                );
            }
            if id == ComponentId::MfluxRuntime
                && (result
                    .pointer("/versions/mflux")
                    .and_then(serde_json::Value::as_str)
                    != Some("0.24.0")
                    || result
                        .pointer("/versions/mlx")
                        .and_then(serde_json::Value::as_str)
                        != Some("0.32.5"))
            {
                return Err(
                    "Bound MFLUX runtime versions differ from the enrolled environment".into(),
                );
            }
            (digest, stamps_from_worker(&bound, &result, cancel)?)
        }
        ComponentId::CaptionPackage => {
            let (bytes, components) = crate::caption_runtime::managed_info(&bound)?;
            if components.is_empty() || bytes == 0 {
                return Err("The bound caption package has no installed components".into());
            }
            caption_components = components;
            let stamps = stamp_tree(&bound)?;
            let digest_input = serde_json::to_vec(&stamps).map_err(|error| error.to_string())?;
            (
                crate::particle_bake::hex(&crate::particle_bake::sha256(&digest_input)),
                stamps,
            )
        }
        ComponentId::RotoSamSmall => {
            const EXPECTED_BYTES: u64 = 184_416_285;
            const EXPECTED_SHA256: &str =
                "6d1aa6f30de5c92224f8172114de081d104bbd23dd9dc5c58996f0cad5dc4d38";
            // Model-file verification is independent of platform helper
            // readiness. The Roto broker probes and revalidates its executable
            // separately before any inference job can start.
            let before = stamp_for(&bound, ".")?;
            if before.kind != "file" || before.bytes != EXPECTED_BYTES {
                return Err(
                    "SAM 2.1 small checkpoint size differs from the enrolled manifest".into(),
                );
            }
            let digest = crate::runtime_download::hash_file(&bound, cancel)?;
            if digest != EXPECTED_SHA256 || stamp_for(&bound, ".")? != before {
                return Err(
                    "SAM 2.1 small checkpoint hash differs from the enrolled manifest".into(),
                );
            }
            (digest, vec![stamp_for(&bound, ".")?])
        }
        ComponentId::ZImageModel => {
            return Err("No pinned Z-Image model verifier is enrolled; the legacy package remains authoritative".into());
        }
    };
    crate::runtime_download::check_cancel(cancel)?;
    config.verification_receipts.insert(
        id,
        VerificationReceipt {
            path: bound,
            component_digest,
            file_stamps,
            caption_components,
        },
    );
    save_at(&path, &config)?;
    snapshot_for(&config)
}

fn stamp_tree(root: &Path) -> Result<Vec<FileStamp>, String> {
    fn walk(root: &Path, dir: &Path, found: &mut Vec<FileStamp>) -> Result<(), String> {
        for entry in fs::read_dir(dir).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let metadata = fs::symlink_metadata(entry.path()).map_err(|error| error.to_string())?;
            if metadata.file_type().is_symlink() {
                return Err("Caption package contains a symlink".into());
            }
            let relative = entry
                .path()
                .strip_prefix(root)
                .map_err(|error| error.to_string())?
                .to_str()
                .ok_or("Invalid caption package path")?
                .to_owned();
            if metadata.is_dir() {
                found.push(stamp_for(&entry.path(), &relative)?);
                walk(root, &entry.path(), found)?;
            } else if metadata.is_file() {
                found.push(stamp_for(&entry.path(), &relative)?);
            } else {
                return Err("Caption package contains an unsupported file type".into());
            }
            if found.len() > 4096 {
                return Err("Caption package exceeds the Runtime Manager inventory bound".into());
            }
        }
        Ok(())
    }
    let mut found = vec![stamp_for(root, ".")?];
    walk(root, root, &mut found)?;
    found.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(found)
}

#[cfg(unix)]
fn metadata_identity(metadata: &fs::Metadata) -> (Option<u64>, Option<u64>, Option<i128>) {
    use std::os::unix::fs::MetadataExt;
    let changed = i128::from(metadata.ctime())
        .checked_mul(1_000_000_000)
        .and_then(|value| value.checked_add(i128::from(metadata.ctime_nsec())));
    (Some(metadata.dev()), Some(metadata.ino()), changed)
}

#[cfg(not(unix))]
fn metadata_identity(_: &fs::Metadata) -> (Option<u64>, Option<u64>, Option<i128>) {
    (None, None, None)
}

fn caption_is_explicitly_empty(root: &Path) -> bool {
    let Ok(entries) = fs::read_dir(root) else {
        return false;
    };
    let entries = entries.take(2).collect::<Result<Vec<_>, _>>();
    let Ok(entries) = entries else {
        return false;
    };
    entries.len() == 1
        && entries[0].file_name() == "install-manifest.json"
        && crate::caption_runtime::managed_state(root)
            == crate::caption_runtime::ManagedState::Empty
}

fn caption_component_status(
    config: &Config,
    component: crate::caption_runtime::CaptionComponent,
) -> ComponentStatus {
    let Some(root) = config.bindings.get(&ComponentId::CaptionPackage) else {
        return ComponentStatus::Missing;
    };
    if !root.is_dir() || caption_is_explicitly_empty(root) {
        return ComponentStatus::Missing;
    }
    let Some(receipt) = config
        .verification_receipts
        .get(&ComponentId::CaptionPackage)
        .filter(|receipt| receipt.path == *root && receipt_is_current(root, &receipt.file_stamps))
    else {
        return ComponentStatus::Detected;
    };
    if receipt.caption_components.contains(&component) {
        ComponentStatus::Verified
    } else {
        ComponentStatus::Missing
    }
}

#[derive(Clone, Debug)]
pub struct InstallProgress {
    pub phase: String,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
}

/// Maximum first-install transfer; already verified cached files are reused.
pub fn install_download_bytes(id: ComponentId) -> Option<u64> {
    match id {
        ComponentId::RotoSamSmall => Some(184_416_285),
        ComponentId::CaptionPackage => crate::caption_runtime::automatic_download_bytes(),
        ComponentId::Flux2KleinModel | ComponentId::MfluxRuntime => {
            flux_install::download_bytes(id)
        }
        _ => None,
    }
}

/// Download one enrolled model after an explicit Runtime Manager action. This
/// installs model bytes only; the matching signed GPU helper must ship with the
/// app separately. Run on a background thread, never during project loading.
pub fn install_model(id: ComponentId) -> Result<Snapshot, String> {
    install_model_with_progress(
        id,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        |_| {},
    )
}

pub fn install_model_with_progress(
    id: ComponentId,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    progress: impl Fn(InstallProgress),
) -> Result<Snapshot, String> {
    static INSTALL: Mutex<()> = Mutex::new(());
    let _guard = INSTALL
        .try_lock()
        .map_err(|_| "A model installation is already running")?;
    crate::runtime_download::check_cancel(&cancel)?;
    match id {
        ComponentId::Flux2KleinModel | ComponentId::MfluxRuntime => {
            return flux_install::install(id, &cancel, &progress)
        }
        ComponentId::CaptionPackage => {
            for component in [
                crate::caption_runtime::CaptionComponent::Transcribe,
                crate::caption_runtime::CaptionComponent::Translate,
            ] {
                crate::runtime_download::check_cancel(&cancel)?;
                let state = snapshot()?;
                let installed = match component {
                    crate::caption_runtime::CaptionComponent::Transcribe => {
                        state.caption_transcribe == ComponentStatus::Verified
                    }
                    crate::caption_runtime::CaptionComponent::Translate => {
                        state.caption_translate == ComponentStatus::Verified
                    }
                };
                let current_package = if installed {
                    cached_config()?
                        .bindings
                        .get(&ComponentId::CaptionPackage)
                        .map(|root| crate::caption_runtime::managed_matches_current_catalog(root))
                        .transpose()?
                        .unwrap_or(false)
                } else {
                    false
                };
                if current_package {
                    // Rehash the managed payload before trusting a resumable
                    // group install; stale/unknown components are never skipped.
                    verify_component_with_cancel(ComponentId::CaptionPackage, &cancel)?;
                    continue;
                }
                crate::language::install_caption_component_with_progress(
                    component,
                    Arc::clone(&cancel),
                    &progress,
                )?;
            }
            return snapshot();
        }
        ComponentId::RotoSamSmall => {}
        _ => return Err("Automatic installation is not enrolled for this component".into()),
    }
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../native/roto/model-manifest.json"))
            .map_err(|e| e.to_string())?;
    let url = manifest["checkpoint_url"]
        .as_str()
        .ok_or("Model download URL is missing")?;
    let digest = manifest["sha256"]
        .as_str()
        .ok_or("Model checksum is missing")?;
    let root = ensure_models_root()?;
    let directory = root.join("roto-model");
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    if canonical_existing(&directory, true)? != directory {
        return Err("Model installation folder must not contain symlinks".into());
    }
    let destination = directory.join("sam2.1_hiera_small.pt");
    install_download_at(&destination, 184_416_285, digest, |stage| {
        crate::runtime_download::fetch_verified_asset(
            &crate::runtime_download::AssetSpec {
                name: "SAM 2.1 small".into(),
                url: url.into(),
                bytes: 184_416_285,
                sha256: digest.into(),
            },
            stage,
            &cancel,
            &progress,
        )
    })?;
    crate::runtime_download::check_cancel(&cancel)?;
    // Reload after the network operation to preserve settings changed meanwhile.
    let settings = config_path()?;
    let mut config = load_at(&settings)?;
    require_configured_library_available(&config)?;
    if config.models_root.as_ref() != Some(&root) {
        return Err("Model library changed during installation; installed files were preserved, select them from the current library".into());
    }
    config.bindings.insert(id, destination.clone());
    config.disabled_components.remove(&id);
    config.verification_receipts.insert(
        id,
        VerificationReceipt {
            path: destination.clone(),
            component_digest: digest.to_owned(),
            file_stamps: vec![stamp_for(&destination, ".")?],
            caption_components: Vec::new(),
        },
    );
    save_at(&settings, &config)?;
    snapshot_for(&config)
}

fn verify_download(path: &Path, bytes: u64, digest: &str) -> Result<(), String> {
    let before = stamp_for(path, ".")?;
    if before.kind != "file" || before.bytes != bytes {
        return Err("Downloaded model size differs from the enrolled manifest".into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let mut file = options.open(path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file()
        || metadata_identity(&metadata) != (before.device, before.inode, before.changed_nanos)
    {
        return Err("Downloaded model changed during verification".into());
    }
    let mut content = Vec::new();
    Read::by_ref(&mut file)
        .take(bytes + 1)
        .read_to_end(&mut content)
        .map_err(|e| e.to_string())?;
    if content.len() as u64 != bytes
        || crate::particle_bake::hex(&crate::particle_bake::sha256(&content)) != digest
        || stamp_for(path, ".")? != before
    {
        return Err("Downloaded model checksum differs from the enrolled manifest".into());
    }
    Ok(())
}

/// Open only the enrolled model after verification; callers transmit the open
/// descriptor bytes so path replacement cannot redirect the sandbox worker.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn verified_roto_model_file(path: &Path) -> Result<fs::File, String> {
    let before = stamp_for(path, ".")?;
    verify_download(
        path,
        184_416_285,
        "6d1aa6f30de5c92224f8172114de081d104bbd23dd9dc5c58996f0cad5dc4d38",
    )?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let file = options.open(path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file()
        || metadata.len() != 184_416_285
        || metadata_identity(&metadata) != (before.device, before.inode, before.changed_nanos)
        || stamp_for(path, ".")? != before
    {
        return Err("Roto checkpoint changed during launch".into());
    }
    Ok(file)
}

fn install_download_at(
    destination: &Path,
    bytes: u64,
    digest: &str,
    download: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    match fs::symlink_metadata(destination) {
        Ok(_) => return verify_download(destination, bytes, digest),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    let parent = destination
        .parent()
        .ok_or("Model destination has no parent")?;
    let stage = parent.join(format!(".download-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&stage).map_err(|e| e.to_string())?;
    struct Stage(PathBuf);
    impl Drop for Stage {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _stage = Stage(stage.clone());
    let temporary = stage.join("checkpoint.part");
    download(&temporary)?;
    verify_download(&temporary, bytes, digest)?;
    // A hard link publishes the complete verified file atomically and refuses
    // to replace an existing file, including one created during the download.
    fs::hard_link(&temporary, destination)
        .map_err(|e| format!("Could not publish model without replacing existing data: {e}"))?;
    Ok(())
}

pub fn choose_models_root(path: &Path) -> Result<Snapshot, String> {
    let root = canonical_existing(path, true)?;
    let path = config_path()?;
    let mut config = load_at(&path)?;
    if config
        .backup_root
        .as_ref()
        .is_some_and(|backup| root.starts_with(backup) || backup.starts_with(&root))
    {
        return Err("Model library and backup folder must be disjoint".into());
    }
    config.models_root = Some(root);
    save_at(&path, &config)?;
    snapshot_for(&config)
}

/// Set the optional destination for an explicit library backup. This does not
/// create the destination or copy any model data.
pub fn choose_backup_root(path: &Path) -> Result<Snapshot, String> {
    let root = canonical_existing(path, true)?;
    let path = config_path()?;
    let mut config = load_at(&path)?;
    if config
        .models_root
        .as_ref()
        .is_some_and(|library| root.starts_with(library) || library.starts_with(&root))
    {
        return Err("Backup folder and model library must be disjoint".into());
    }
    config.backup_root = Some(root);
    save_at(&path, &config)?;
    snapshot_for(&config)
}

pub fn backup_root() -> Result<Option<PathBuf>, String> {
    Ok(cached_config()?.backup_root.clone())
}

/// Suggested storage is outside the application bundle, survives app updates,
/// and needs no administrator access. Resolving this path creates no files.
pub fn default_models_root() -> Result<PathBuf, String> {
    // Keep configuration and existing explicit bindings in their original
    // location. Large model files belong in local storage, not a roaming
    // Windows user profile. Marked test profiles remain entirely isolated.
    if cfg!(windows) && std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").is_none() {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or("Windows local application data directory unavailable")?;
        let root = base.join("AetherFlow/Models");
        if !root.is_absolute()
            || root
                .components()
                .any(|p| p == std::path::Component::ParentDir)
        {
            return Err("Local application data directory must be absolute and normalized".into());
        }
        return Ok(root);
    }
    let settings = config_path()?;
    let root = settings
        .parent()
        .ok_or("Application data directory unavailable")?
        .join("Models");
    if !root.is_absolute()
        || root
            .components()
            .any(|p| p == std::path::Component::ParentDir)
    {
        return Err("Application data directory must be absolute and normalized".into());
    }
    Ok(root)
}

fn effective_models_root(config: &Config) -> Result<PathBuf, String> {
    config
        .models_root
        .clone()
        .map(Ok)
        .unwrap_or_else(default_models_root)
}

/// Create and select the default only during an explicit install/import action.
/// A disconnected custom library is never replaced with an internal fallback.
pub fn ensure_models_root() -> Result<PathBuf, String> {
    let path = config_path()?;
    let mut config = load_at(&path)?;
    require_configured_library_available(&config)?;
    if let Some(root) = config.models_root {
        return Ok(root);
    }
    let root = default_models_root()?;
    fs::create_dir_all(&root).map_err(|e| format!("Could not create the model library: {e}"))?;
    let root = canonical_existing(&root, true)?;
    if config
        .backup_root
        .as_ref()
        .is_some_and(|backup| root.starts_with(backup) || backup.starts_with(&root))
    {
        return Err("Model library and backup folder must be disjoint".into());
    }
    config.models_root = Some(root.clone());
    save_at(&path, &config)?;
    Ok(root)
}

pub fn library_root() -> Result<Option<PathBuf>, String> {
    Ok(cached_config()?.models_root.clone())
}

pub fn component_enabled(id: ComponentId) -> Result<bool, String> {
    let config = cached_config()?;
    Ok(component_enabled_in(config.as_ref(), id))
}

fn component_enabled_in(config: &Config, id: ComponentId) -> bool {
    !config.disabled_components.contains(&id)
}

/// Disable only blocks new work. Existing jobs retain their process/resource
/// lifetime and report busy until the worker exits.
pub fn set_component_enabled(id: ComponentId, enabled: bool) -> Result<Snapshot, String> {
    let path = config_path()?;
    let mut config = load_at(&path)?;
    set_component_enabled_for_config(&mut config, id, enabled)?;
    save_at(&path, &config)?;
    snapshot_for(&config)
}

fn set_component_enabled_for_config(
    config: &mut Config,
    id: ComponentId,
    enabled: bool,
) -> Result<(), String> {
    if id == ComponentId::ZImageModel {
        return Err("Z-Image is controlled by its accepted legacy generation package".into());
    }
    if enabled {
        config.disabled_components.remove(&id);
    } else {
        config.disabled_components.insert(id);
    }
    Ok(())
}

/// Resolve a bound directory or a managed child of the chosen library. A
/// configured but unavailable library is an error; it never falls back to the
/// internal application-support folder.
pub fn managed_component_directory(
    id: ComponentId,
    child: &str,
) -> Result<Option<PathBuf>, String> {
    let config = cached_config()?;
    require_configured_library_available(&config)?;
    if let Some(path) = config.bindings.get(&id) {
        return Ok(Some(path.clone()));
    }
    let Some(root) = config.models_root.as_ref() else {
        return Ok(None);
    };
    if child.is_empty()
        || Path::new(child)
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Err("Invalid managed component directory".into());
    }
    Ok(Some(root.join(child)))
}

/// Resolve a library-owned subdirectory for explicit imports or bounded job
/// scratch. With no library configured, callers retain their legacy default.
pub fn library_subdirectory(child: &str) -> Result<Option<PathBuf>, String> {
    let config = cached_config()?;
    library_subdirectory_for(&config, child)
}

fn library_subdirectory_for(config: &Config, child: &str) -> Result<Option<PathBuf>, String> {
    require_configured_library_available(config)?;
    let Some(root) = config.models_root.as_ref() else {
        return Ok(None);
    };
    let child = Path::new(child);
    if child.as_os_str().is_empty()
        || child
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Err("Invalid model library subdirectory".into());
    }
    Ok(Some(root.join(child)))
}

fn require_configured_library_available(config: &Config) -> Result<(), String> {
    if let Some(root) = config.models_root.as_ref() {
        let canonical = root.canonicalize().map_err(|_| {
            "Configured model library is unavailable; reconnect its volume".to_string()
        })?;
        if canonical != *root || !root.is_dir() {
            return Err("Configured model library is unavailable; reconnect its volume".into());
        }
    }
    Ok(())
}

/// Return an existing library-owned scratch parent, or the historical system
/// temp directory when no library has been selected. A configured but missing
/// library is always an error.
pub fn generation_scratch_root() -> Result<PathBuf, String> {
    if let Some(root) = library_subdirectory(".aetherflow/cache/jobs")? {
        fs::create_dir_all(&root)
            .map_err(|_| "Could not create scratch in the configured model library".to_string())?;
        let canonical = root.canonicalize().map_err(|error| error.to_string())?;
        if canonical != root {
            return Err("Model-library scratch path must not contain symlinks".into());
        }
        Ok(root)
    } else {
        Ok(std::env::temp_dir())
    }
}

pub fn ensure_component_enabled(id: ComponentId) -> Result<(), String> {
    let config = cached_config()?;
    ensure_component_enabled_in(config.as_ref(), id)
}

fn ensure_component_enabled_in(config: &Config, id: ComponentId) -> Result<(), String> {
    if component_enabled_in(config, id) {
        Ok(())
    } else {
        Err(format!("{id:?} is disabled in the model library"))
    }
}

pub fn bind_component(id: ComponentId, path: &Path) -> Result<Snapshot, String> {
    let directory = id != ComponentId::RotoSamSmall;
    let canonical = canonical_existing(path, directory)?;
    ensure_models_root()?;
    let config_path = config_path()?;
    let mut config = load_at(&config_path)?;
    config.bindings.insert(id, canonical);
    clear_receipt(&mut config, id);
    save_at(&config_path, &config)?;
    snapshot_for(&config)
}

pub fn unbind_component(id: ComponentId) -> Result<Snapshot, String> {
    let path = config_path()?;
    let mut config = load_at(&path)?;
    config.bindings.remove(&id);
    clear_receipt(&mut config, id);
    save_at(&path, &config)?;
    snapshot_for(&config)
}

pub fn select_image_provider(provider: ImageProvider) -> Result<Snapshot, String> {
    let path = config_path()?;
    let mut config = load_at(&path)?;
    if provider == ImageProvider::Flux2Klein {
        ensure_flux_binding_for_selection(&config)?;
    }
    config.image_provider = provider;
    save_at(&path, &config)?;
    snapshot_for(&config)
}

fn ensure_flux_binding(config: &Config) -> Result<(PathBuf, PathBuf), String> {
    require_configured_library_available(config)?;
    let model = config
        .bindings
        .get(&ComponentId::Flux2KleinModel)
        .ok_or("Bind the verified FLUX.2 Klein model first")?;
    let runtime = config
        .bindings
        .get(&ComponentId::MfluxRuntime)
        .ok_or("Bind the pinned MFLUX runtime first")?;
    if config
        .disabled_components
        .contains(&ComponentId::Flux2KleinModel)
        || config
            .disabled_components
            .contains(&ComponentId::MfluxRuntime)
    {
        return Err("FLUX.2 Klein is disabled in the model library".into());
    }
    if !flux_model_sentinels(model) {
        return Err("The selected FLUX model is incomplete".into());
    }
    if !mflux_runtime_shape(runtime) {
        return Err("The selected MFLUX runtime is incomplete".into());
    }
    let model_receipt_current = config
        .verification_receipts
        .get(&ComponentId::Flux2KleinModel)
        .is_some_and(|receipt| {
            receipt.path == *model && receipt_is_current(model, &receipt.file_stamps)
        });
    let runtime_receipt_current = config
        .verification_receipts
        .get(&ComponentId::MfluxRuntime)
        .is_some_and(|receipt| {
            receipt.path == *runtime && receipt_is_current(runtime, &receipt.file_stamps)
        });
    if !flux_qualification_is_current(
        config,
        model,
        model_receipt_current,
        runtime_receipt_current,
    ) {
        return Err("FLUX is verified as present, but its pinned 128×128 and 512×512 MLX Metal qualification is missing or stale. Verify both bound components and use the enrolled adapter sources before selecting it.".into());
    }
    Ok((model.clone(), runtime.clone()))
}

fn ensure_flux_binding_for_selection(config: &Config) -> Result<(PathBuf, PathBuf), String> {
    require_configured_library_available(config)?;
    let model = config
        .bindings
        .get(&ComponentId::Flux2KleinModel)
        .ok_or("Bind the verified FLUX.2 Klein model first")?;
    let runtime = config
        .bindings
        .get(&ComponentId::MfluxRuntime)
        .ok_or("Bind the pinned MFLUX runtime first")?;
    if config
        .disabled_components
        .contains(&ComponentId::Flux2KleinModel)
        || config
            .disabled_components
            .contains(&ComponentId::MfluxRuntime)
    {
        return Err("FLUX.2 Klein is disabled in the model library".into());
    }
    if !flux_qualification_receipts_match(config, model, runtime) {
        return Err("FLUX is not enrolled as qualified for the bound model, runtime, and adapter sources. Verify both bound components and use the enrolled adapter sources before selecting it.".into());
    }
    Ok((model.clone(), runtime.clone()))
}

fn flux_qualification_receipts_match(
    config: &Config,
    model_path: &Path,
    runtime_path: &Path,
) -> bool {
    let Some(model_receipt) = config
        .verification_receipts
        .get(&ComponentId::Flux2KleinModel)
    else {
        return false;
    };
    let Some(runtime_receipt) = config.verification_receipts.get(&ComponentId::MfluxRuntime) else {
        return false;
    };
    model_receipt.path == model_path
        && model_receipt.component_digest == QUALIFIED_FLUX_MODEL_DIGEST
        && runtime_receipt.path == runtime_path
        && qualified_mflux_digest(&runtime_receipt.component_digest)
        && crate::generation::flux_node_embedded_sources_match_qualification()
}

/// Recheck the selected provider and its full file-stamp receipts from the
/// background generation-admission worker before the inference process starts.
pub(crate) fn validate_flux_job_binding(
    model_path: &Path,
    runtime_path: &Path,
) -> Result<(), String> {
    let config = load_at(&config_path()?)?;
    if config.image_provider != ImageProvider::Flux2Klein
        || config.bindings.get(&ComponentId::Flux2KleinModel) != Some(&model_path.to_path_buf())
        || config.bindings.get(&ComponentId::MfluxRuntime) != Some(&runtime_path.to_path_buf())
    {
        return Err(
            "Selected FLUX provider or bound component paths changed before generation".into(),
        );
    }
    ensure_flux_binding(&config).map(|_| ())
}

pub fn resolve_image_provider() -> Result<ResolvedImageProvider, String> {
    let config = load_at(&config_path()?)?;
    match config.image_provider {
        ImageProvider::LegacySelectedPackage => {
            let (worker, models) = crate::generation::location()?;
            let package_root = worker
                .parent()
                .and_then(Path::parent)
                .ok_or("Generation package root unavailable")?
                .to_path_buf();
            Ok(ResolvedImageProvider::LegacySelectedPackage {
                package_root,
                worker,
                models,
            })
        }
        ImageProvider::Flux2Klein => {
            let (model_root, venv_root) = ensure_flux_binding_for_selection(&config)?;
            let python = mflux_runtime_launcher(&venv_root);
            Ok(ResolvedImageProvider::Flux2Klein {
                model_root,
                venv_root,
                python,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn settings_first_run_and_repeated_save_preserve_spaced_library_and_binding() {
        let dir = root("windows-settings-persistence");
        #[cfg(windows)]
        let ordinary = PathBuf::from(
            dir.to_str()
                .unwrap()
                .strip_prefix(r"\\?\")
                .unwrap_or(dir.to_str().unwrap()),
        );
        #[cfg(not(windows))]
        let ordinary = dir.clone();
        let settings = ordinary.join("new profile/AetherFlow/runtime-locations.json");
        let first = dir.join("Models with spaces");
        let second = dir.join("Another model library");
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();
        let checkpoint = second.join("sam2.1_hiera_small.pt");
        fs::write(&checkpoint, b"binding fixture; not inference evidence").unwrap();
        let mut config = Config {
            models_root: Some(first.canonicalize().unwrap()),
            ..Config::default()
        };
        save_at(&settings, &config).unwrap();
        assert_eq!(load_at(&settings).unwrap().models_root, config.models_root);
        config.models_root = Some(second.canonicalize().unwrap());
        config.bindings.insert(
            ComponentId::RotoSamSmall,
            checkpoint.canonicalize().unwrap(),
        );
        save_at(&settings, &config).unwrap();
        let reopened = load_at(&settings).unwrap();
        assert_eq!(reopened.models_root, config.models_root);
        assert_eq!(reopened.bindings, config.bindings);
        assert_eq!(fs::read_dir(settings.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn settings_refuse_redirected_owned_directory_without_touching_target() {
        let dir = root("redirected-settings");
        let target = dir.join("target");
        fs::create_dir(&target).unwrap();
        std::os::unix::fs::symlink(&target, dir.join("AetherFlow")).unwrap();
        assert!(save_at(
            &dir.join("AetherFlow/runtime-locations.json"),
            &Config::default()
        )
        .is_err());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn settings_refuse_windows_junction_without_writing_its_target() {
        let dir = root("junction-settings");
        let target = dir.join("target");
        let link = dir.join("AetherFlow");
        fs::create_dir(&target).unwrap();
        let status = Command::new("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "could not create task-owned junction fixture"
        );
        assert!(save_at(&link.join("runtime-locations.json"), &Config::default()).is_err());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        fs::remove_dir(&link).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    fn root(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "afs-runtime-locations-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        path.canonicalize().unwrap()
    }

    #[test]
    fn download_publication_checks_bytes_hash_and_preserves_existing_files() {
        let dir = root("model-download");
        let destination = dir.join("checkpoint.pt");
        let contents = b"verified checkpoint fixture";
        let digest = crate::particle_bake::hex(&crate::particle_bake::sha256(contents));
        install_download_at(&destination, contents.len() as u64, &digest, |path| {
            fs::write(path, contents).map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(fs::read(&destination).unwrap(), contents);
        install_download_at(&destination, contents.len() as u64, &digest, |_| {
            panic!("a verified existing file must not download again")
        })
        .unwrap();
        fs::write(&destination, b"personal data").unwrap();
        assert!(
            install_download_at(&destination, contents.len() as u64, &digest, |_| {
                panic!("an existing damaged file must never be overwritten")
            })
            .is_err()
        );
        assert_eq!(fs::read(&destination).unwrap(), b"personal data");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_or_corrupt_download_never_publishes_or_leaves_partial_files() {
        let dir = root("bad-model-download");
        let destination = dir.join("checkpoint.pt");
        let digest = crate::particle_bake::hex(&crate::particle_bake::sha256(b"good"));
        for (bytes, expected) in [
            (b"bad!".as_slice(), "checksum"),
            (b"truncated".as_slice(), "size"),
        ] {
            assert!(install_download_at(&destination, 4, &digest, |path| {
                fs::write(path, bytes).map_err(|e| e.to_string())
            })
            .unwrap_err()
            .contains(expected));
            assert!(!destination.exists());
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        }
        assert!(install_download_at(&destination, 4, &digest, |path| {
            fs::write(path, b"pa").unwrap();
            Err("connection lost".into())
        })
        .unwrap_err()
        .contains("connection lost"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn download_publish_refuses_a_destination_created_during_transfer() {
        let dir = root("model-download-collision");
        let destination = dir.join("checkpoint.pt");
        let digest = crate::particle_bake::hex(&crate::particle_bake::sha256(b"good"));
        assert!(install_download_at(&destination, 4, &digest, |path| {
            fs::write(path, b"good").unwrap();
            fs::write(&destination, b"another installation").unwrap();
            Ok(())
        })
        .is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"another installation");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn default_library_is_profile_scoped_and_created_only_on_explicit_action() {
        let _env_guard = PROCESS_ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let profile = root("default-model-library");
        fs::write(
            profile.join(".aetherflow-local-test-profile"),
            b"AetherFlow local test profile v1\n",
        )
        .unwrap();
        let previous = std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE");
        std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", &profile);
        let default = profile.join("AetherFlow/Models");
        assert_eq!(default_models_root().unwrap(), default);
        assert_eq!(snapshot().unwrap().models_root, Some(default.clone()));
        assert!(!default.exists());
        assert_eq!(ensure_models_root().unwrap(), default);
        assert!(default.is_dir());
        assert_eq!(library_root().unwrap(), Some(default));
        let custom = profile.join("external");
        fs::create_dir(&custom).unwrap();
        choose_models_root(&custom).unwrap();
        fs::remove_dir(&custom).unwrap();
        assert!(ensure_models_root().unwrap_err().contains("reconnect"));
        match previous {
            Some(value) => std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", value),
            None => std::env::remove_var("AETHERFLOW_LOCAL_TEST_PROFILE"),
        }
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    #[ignore = "downloads all official pinned FLUX model files using the app downloader into a marked isolated profile"]
    fn official_flux_model_download_and_cancellation() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let _guard = PROCESS_ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").is_some());
        let library = ensure_models_root().unwrap();
        let cache = library.join(".aetherflow/downloads/flux2-klein-4b-v1/model");
        let files: Vec<crate::runtime_download::AssetSpec> = serde_json::from_str(include_str!(
            "../native/runtime-distribution/flux-model.json"
        ))
        .unwrap();
        let cancelled = AtomicBool::new(false);
        let cancel_file = library.join("cancel-fixture.bin");
        let large = files.iter().find(|f| f.bytes > 2_000_000_000).unwrap();
        let result = crate::runtime_download::fetch_verified_asset(
            large,
            &cancel_file,
            &cancelled,
            |progress| {
                if progress.bytes_done > 64 * 1024 {
                    cancelled.store(true, Ordering::Release);
                }
            },
        );
        assert!(result.unwrap_err().contains("cancelled"));
        assert!(!cancel_file.exists());
        assert!(!fs::read_dir(&library)
            .unwrap()
            .filter_map(Result::ok)
            .any(|f| f
                .file_name()
                .to_string_lossy()
                .starts_with("cancel-fixture.part")));
        let active = AtomicBool::new(false);
        for file in &files {
            let destination = cache.join(&file.name);
            fs::create_dir_all(destination.parent().unwrap()).unwrap();
            eprintln!(
                "Downloading pinned FLUX file {} ({} bytes)",
                file.name, file.bytes
            );
            crate::runtime_download::fetch_verified_asset(file, &destination, &active, |_| {})
                .unwrap();
        }
        let total: u64 = files.iter().map(|f| f.bytes).sum();
        println!(
            "{}",
            serde_json::json!({"phase":"official_flux_model_download","files":files.len(),"bytes":total,"cancellation_clean":true,"model_cache":cache})
        );
    }

    #[test]
    #[ignore = "downloads the public frozen runtime and pinned 4.3 GiB FLUX model into an explicitly marked isolated profile"]
    fn official_flux_download_installs_private_runtime_model_and_selects_provider() {
        let _guard = PROCESS_ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").is_some());
        let view = install_model_with_progress(
            ComponentId::Flux2KleinModel,
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
            |p| eprintln!("{} {}/{:?}", p.phase, p.bytes_done, p.bytes_total),
        )
        .unwrap();
        assert_eq!(view.image_provider, ImageProvider::Flux2Klein);
        assert_eq!(
            view.components
                .iter()
                .find(|c| c.id == ComponentId::Flux2KleinModel)
                .unwrap()
                .status,
            ComponentStatus::Qualified
        );
        let ResolvedImageProvider::Flux2Klein { python, .. } = resolve_image_provider().unwrap()
        else {
            panic!("private FLUX provider selected")
        };
        assert!(python
            .to_string_lossy()
            .contains("AetherFlowFluxRuntime.app"));
    }

    #[test]
    #[ignore = "downloads the official 184 MB checkpoint into an explicitly supplied marked local-test profile"]
    fn official_sam_download_installs_verifies_and_binds() {
        let _env_guard = PROCESS_ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(
            std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").is_some(),
            "Supply an isolated, marked local-test profile"
        );
        let snapshot = install_model(ComponentId::RotoSamSmall)
            .expect("official HTTPS download, hash verification and auto-binding");
        let component = snapshot
            .components
            .iter()
            .find(|row| row.id == ComponentId::RotoSamSmall)
            .unwrap();
        assert_eq!(component.status, ComponentStatus::Verified);
        let expected = snapshot
            .models_root
            .unwrap()
            .join("roto-model/sam2.1_hiera_small.pt");
        assert_eq!(component.path, Some(expected.clone()));
        assert_eq!(
            component_binding(ComponentId::RotoSamSmall).unwrap(),
            Some(expected.clone())
        );
        assert_eq!(
            verified_roto_model_file(&expected)
                .unwrap()
                .metadata()
                .unwrap()
                .len(),
            184_416_285
        );
    }

    #[cfg(unix)]
    #[test]
    fn explicit_empty_caption_receipt_is_missing_without_losing_binding() {
        use std::os::unix::fs::PermissionsExt;
        let directory = root("removed-caption");
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
        let manifest = directory.join("install-manifest.json");
        fs::write(&manifest,serde_json::to_vec(&serde_json::json!({"format":2,"package":"aetherflow-caption-runtime","target_os":std::env::consts::OS,"target_arch":std::env::consts::ARCH,"components":[],"entries":[]})).unwrap()).unwrap();
        fs::set_permissions(&manifest, fs::Permissions::from_mode(0o600)).unwrap();
        let mut config = Config::default();
        config
            .bindings
            .insert(ComponentId::CaptionPackage, directory.clone());
        let view = snapshot_for(&config).unwrap();
        assert_eq!(view.caption_transcribe, ComponentStatus::Missing);
        assert_eq!(view.caption_translate, ComponentStatus::Missing);
        assert_eq!(
            view.components
                .iter()
                .find(|c| c.id == ComponentId::CaptionPackage)
                .unwrap()
                .status,
            ComponentStatus::Missing
        );
        assert_eq!(
            config.bindings.get(&ComponentId::CaptionPackage),
            Some(&directory)
        );
        fs::write(directory.join("unknown"), b"preserve").unwrap();
        assert!(!caption_is_explicitly_empty(&directory));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn default_is_legacy_and_empty_roots_are_not_auto_bound() {
        let config = Config::default();
        assert_eq!(config.image_provider, ImageProvider::LegacySelectedPackage);
        let view = snapshot_for(&config).unwrap();
        assert_eq!(view.components.len(), ComponentId::ALL.len());
        assert!(view
            .components
            .iter()
            .all(|component| component.status == ComponentStatus::Missing));
    }

    #[test]
    fn malformed_or_wrong_version_settings_fail_closed() {
        let dir = root("malformed");
        let path = dir.join(CONFIG_NAME);
        fs::write(
            &path,
            br#"{"format":"other","version":1,"models_root":null,"bindings":{}}"#,
        )
        .unwrap();
        assert!(load_at(&path)
            .unwrap_err()
            .contains("Unsupported runtime locations"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn root_choice_does_not_bind_detected_components() {
        let dir = root("root-only");
        fs::create_dir_all(dir.join("flux2-klein-4b-4bit")).unwrap();
        let config_path = dir.join("settings.json");
        let config = Config {
            models_root: Some(dir.clone()),
            ..Config::default()
        };
        save_at(&config_path, &config).unwrap();
        let loaded = load_at(&config_path).unwrap();
        assert_eq!(loaded.models_root, Some(dir.clone()));
        assert!(loaded.bindings.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn version_one_config_reads_without_mutation_and_upgrades_only_on_explicit_save() {
        let dir = root("version-one");
        let path = dir.join("runtime-locations.json");
        let original = serde_json::json!({
            "format": FORMAT,
            "version": 1,
            "models_root": dir,
            "bindings": {},
            "image_provider": "legacy_selected_package",
            "verification_receipts": {}
        });
        let original_bytes = serde_json::to_vec(&original).unwrap();
        fs::write(&path, &original_bytes).unwrap();
        let mut config = load_at(&path).unwrap();
        assert_eq!(config.version, 1);
        assert_eq!(config.backup_root, None);
        assert!(config.disabled_components.is_empty());
        assert_eq!(fs::read(&path).unwrap(), original_bytes);

        config.backup_root = Some(dir.clone());
        config
            .disabled_components
            .insert(ComponentId::CaptionPackage);
        save_at(&path, &config).unwrap();
        let written: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(written["version"], 2);
        assert_eq!(written["backup_root"], serde_json::json!(dir));
        assert_eq!(
            written["disabled_components"],
            serde_json::json!(["caption_package"])
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn component_enablement_defaults_on_and_disable_refuses_jobs() {
        let mut config = Config::default();
        assert!(component_enabled_in(&config, ComponentId::Flux2KleinModel));
        assert!(ensure_component_enabled_in(&config, ComponentId::CaptionPackage).is_ok());
        config
            .disabled_components
            .insert(ComponentId::CaptionPackage);
        assert!(!component_enabled_in(&config, ComponentId::CaptionPackage));
        assert!(
            ensure_component_enabled_in(&config, ComponentId::CaptionPackage)
                .unwrap_err()
                .contains("disabled")
        );
        assert!(
            set_component_enabled_for_config(&mut config, ComponentId::ZImageModel, false).is_err()
        );
    }

    #[test]
    fn unavailable_configured_library_never_falls_back_to_internal_directory() {
        let dir = root("offline-library");
        let library = dir.join("library");
        fs::create_dir(&library).unwrap();
        let config = Config {
            models_root: Some(library.clone()),
            ..Config::default()
        };
        assert_eq!(
            library_subdirectory_for(&config, "captions-runtime").unwrap(),
            Some(library.join("captions-runtime"))
        );
        fs::remove_dir_all(&library).unwrap();
        assert!(library_subdirectory_for(&config, "captions-runtime")
            .unwrap_err()
            .contains("reconnect"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn removed_bindings_are_missing_and_do_not_rebind_after_remount() {
        let dir = root("disappeared");
        let models = dir.join("models");
        let package = dir.join("caption-package");
        fs::create_dir_all(&models).unwrap();
        fs::create_dir_all(&package).unwrap();
        let mut config = Config {
            models_root: Some(models),
            ..Config::default()
        };
        config
            .bindings
            .insert(ComponentId::CaptionPackage, package.clone());
        assert_eq!(
            component_status(&config, ComponentId::CaptionPackage, &package, false, false).0,
            ComponentStatus::Detected
        );
        fs::remove_dir_all(&package).unwrap();
        assert_eq!(
            component_status(&config, ComponentId::CaptionPackage, &package, false, false).0,
            ComponentStatus::Missing
        );
        fs::create_dir_all(&package).unwrap();
        assert_eq!(
            component_status(&config, ComponentId::CaptionPackage, &package, false, false).0,
            ComponentStatus::Detected
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mflux_binding_keeps_venv_directory_context() {
        let dir = root("venv");
        fs::write(
            dir.join("pyvenv.cfg"),
            "home = /Library/Frameworks/Python.framework\n",
        )
        .unwrap();
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::write(dir.join("bin/python"), "test launcher").unwrap();
        assert!(mflux_runtime_shape(&dir));
        assert_eq!(
            dir.join("bin/python").parent().unwrap().parent().unwrap(),
            dir
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_profile_marker_fails_closed_without_a_global_fallback() {
        let dir = root("invalid-marker");
        assert!(validate_profile_root(&dir).unwrap_err().contains("marker"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn verification_receipt_invalidates_after_same_size_file_replacement() {
        let dir = root("receipt-invalidation");
        let path = dir.join("component.bin");
        fs::write(&path, b"first").unwrap();
        let original = stamp_for(&path, "component.bin").unwrap();
        assert!(receipt_is_current(&dir, std::slice::from_ref(&original)));
        let replacement = dir.join("replacement.bin");
        fs::write(&replacement, b"other").unwrap();
        fs::rename(replacement, &path).unwrap();
        assert!(!receipt_is_current(&dir, std::slice::from_ref(&original)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn caption_component_status_tracks_receipt_membership_without_implying_other_component() {
        let dir = root("caption-receipt-membership");
        fs::write(dir.join("transcribe-model.bin"), b"verified fixture").unwrap();
        let stamps = stamp_tree(&dir).unwrap();
        let mut config = Config::default();
        config
            .bindings
            .insert(ComponentId::CaptionPackage, dir.clone());
        config.verification_receipts.insert(
            ComponentId::CaptionPackage,
            VerificationReceipt {
                path: dir.clone(),
                component_digest: "a".repeat(64),
                file_stamps: stamps,
                caption_components: vec![crate::caption_runtime::CaptionComponent::Transcribe],
            },
        );
        let view = snapshot_for(&config).unwrap();
        assert_eq!(view.caption_transcribe, ComponentStatus::Verified);
        assert_eq!(view.caption_translate, ComponentStatus::Missing);

        fs::write(dir.join("additional-unverified.bin"), b"changed inventory").unwrap();
        let changed = snapshot_for(&config).unwrap();
        assert_eq!(changed.caption_transcribe, ComponentStatus::Detected);
        assert_eq!(changed.caption_translate, ComponentStatus::Detected);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn flux_selection_rejects_detected_and_unqualified_model_receipts() {
        let dir = root("flux-not-qualified");
        let model = dir.join("model");
        let runtime = dir.join("runtime");
        for relative in [
            "text_encoder/0.safetensors",
            "text_encoder/1.safetensors",
            "transformer/0.safetensors",
            "transformer/1.safetensors",
            "vae/0.safetensors",
            "tokenizer/tokenizer.json",
        ] {
            let path = model.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"detected only").unwrap();
        }
        fs::create_dir_all(&runtime).unwrap();
        fs::write(runtime.join("pyvenv.cfg"), "home = fixture\n").unwrap();
        fs::create_dir_all(runtime.join("bin")).unwrap();
        fs::write(runtime.join("bin/python"), b"fixture launcher").unwrap();
        let mut config = Config {
            models_root: Some(dir.clone()),
            ..Config::default()
        };
        config
            .bindings
            .insert(ComponentId::Flux2KleinModel, model.clone());
        config
            .bindings
            .insert(ComponentId::MfluxRuntime, runtime.clone());
        assert!(ensure_flux_binding(&config)
            .unwrap_err()
            .contains("qualification is missing or stale"));

        for (id, path) in [
            (ComponentId::Flux2KleinModel, &model),
            (ComponentId::MfluxRuntime, &runtime),
        ] {
            config.verification_receipts.insert(
                id,
                VerificationReceipt {
                    path: path.clone(),
                    component_digest: "0".repeat(64),
                    file_stamps: stamp_tree(path).unwrap(),
                    caption_components: Vec::new(),
                },
            );
        }
        assert!(ensure_flux_binding(&config)
            .unwrap_err()
            .contains("qualification is missing or stale"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires the existing pinned FrameFusion_C MFLUX runtime and FLUX model"]
    fn pinned_flux_verify_saves_bounded_receipts_for_real_bindings() {
        let _env_guard = PROCESS_ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let profile = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("out/local-test/runtime-connect-review-20261207/verified-profile");
        fs::create_dir_all(&profile).unwrap();
        fs::write(
            profile.join(".aetherflow-local-test-profile"),
            b"AetherFlow local test profile v1\n",
        )
        .unwrap();
        std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", &profile);
        std::env::set_var(
            "AETHERFLOW_GENERATION_DEVELOPMENT_ROOT",
            env!("CARGO_MANIFEST_DIR"),
        );
        let models = PathBuf::from("/Volumes/FrameFusion_C/AetherFlow-Local-AI/models");
        let flux = models.join("flux2-klein-4b-4bit");
        let runtime =
            PathBuf::from("/Volumes/FrameFusion_C/AetherFlow-Local-AI/runtime/flux2-klein-4b");
        choose_models_root(&models).unwrap();
        bind_component(ComponentId::Flux2KleinModel, &flux).unwrap();
        bind_component(ComponentId::MfluxRuntime, &runtime).unwrap();
        let mut phase = std::time::Instant::now();
        let runtime_snapshot = verify_component(ComponentId::MfluxRuntime).unwrap();
        eprintln!("phase mflux runtime verify: {:?}", phase.elapsed());
        assert_eq!(
            runtime_snapshot
                .components
                .iter()
                .find(|component| component.id == ComponentId::MfluxRuntime)
                .unwrap()
                .status,
            ComponentStatus::Verified
        );
        phase = std::time::Instant::now();
        let model_snapshot = verify_component(ComponentId::Flux2KleinModel).unwrap();
        eprintln!("phase FLUX model verify: {:?}", phase.elapsed());
        assert_eq!(
            model_snapshot
                .components
                .iter()
                .find(|component| component.id == ComponentId::Flux2KleinModel)
                .unwrap()
                .status,
            ComponentStatus::Qualified
        );
        let resources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
            "out/local-test/perf-optimized-2026-10-06/output/AetherFlow Studio Local Test.app/Contents/Resources",
        );
        let caption_payload = resources.join("language-install-payload");
        let caption_manifest = resources.join("language-install-manifest.json");
        let caption_root = profile.join("AetherFlow/captions-runtime");
        phase = std::time::Instant::now();
        let already_installed =
            crate::caption_runtime::managed_info(&caption_root).is_ok_and(|(_, components)| {
                components.contains(&crate::caption_runtime::CaptionComponent::Transcribe)
                    && components.contains(&crate::caption_runtime::CaptionComponent::Translate)
            });
        if !already_installed {
            crate::caption_runtime::install_at(
                &caption_payload,
                &caption_manifest,
                &caption_root,
                false,
            )
            .unwrap();
        }
        eprintln!("phase caption install: {:?}", phase.elapsed());
        bind_component(ComponentId::CaptionPackage, &caption_root).unwrap();
        phase = std::time::Instant::now();
        let captions = verify_component(ComponentId::CaptionPackage).unwrap();
        eprintln!("phase caption verify: {:?}", phase.elapsed());
        assert_eq!(captions.caption_transcribe, ComponentStatus::Verified);
        assert_eq!(captions.caption_translate, ComponentStatus::Verified);

        let sam =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".tooling/roto/sam2.1_hiera_small.pt");
        bind_component(ComponentId::RotoSamSmall, &sam).unwrap();
        let config_bytes = fs::metadata(config_path().unwrap()).unwrap().len();
        assert!(
            config_bytes <= MAX_CONFIG_BYTES,
            "receipt config is {config_bytes} bytes"
        );
        phase = std::time::Instant::now();
        let reloaded = snapshot().unwrap();
        eprintln!("phase final snapshot: {:?}", phase.elapsed());
        assert_eq!(
            reloaded
                .components
                .iter()
                .find(|component| component.id == ComponentId::Flux2KleinModel)
                .unwrap()
                .status,
            ComponentStatus::Qualified
        );
        for id in [
            ComponentId::Flux2KleinModel,
            ComponentId::MfluxRuntime,
            ComponentId::CaptionPackage,
            ComponentId::RotoSamSmall,
        ] {
            assert_eq!(
                reloaded
                    .components
                    .iter()
                    .find(|component| component.id == id)
                    .unwrap()
                    .status,
                if id == ComponentId::RotoSamSmall {
                    ComponentStatus::Detected
                } else if id == ComponentId::Flux2KleinModel {
                    ComponentStatus::Qualified
                } else {
                    ComponentStatus::Verified
                }
            );
        }
        phase = std::time::Instant::now();
        let selected = select_image_provider(ImageProvider::Flux2Klein).unwrap();
        eprintln!("phase select provider: {:?}", phase.elapsed());
        assert_eq!(selected.image_provider, ImageProvider::Flux2Klein);
        phase = std::time::Instant::now();
        assert!(matches!(
            resolve_image_provider().unwrap(),
            ResolvedImageProvider::Flux2Klein { .. }
        ));
        eprintln!("phase resolve provider: {:?}", phase.elapsed());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires the prepared verified Runtime Manager test profile and pinned FLUX MLX Metal runtime"]
    fn selected_flux_provider_starts_and_accepts_real_image_generator_result() {
        let _env_guard = PROCESS_ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let review_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("out/local-test/runtime-connect-review-20261207");
        let source_profile = review_root.join("verified-profile");
        let profile = review_root.join(format!(
            "selected-provider-profile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(profile.join("AetherFlow")).unwrap();
        fs::write(
            profile.join(".aetherflow-local-test-profile"),
            b"AetherFlow local test profile v1\n",
        )
        .unwrap();
        fs::copy(
            source_profile.join("AetherFlow").join(CONFIG_NAME),
            profile.join("AetherFlow").join(CONFIG_NAME),
        )
        .unwrap();
        std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", &profile);
        std::env::set_var(
            "AETHERFLOW_GENERATION_DEVELOPMENT_ROOT",
            env!("CARGO_MANIFEST_DIR"),
        );
        let initial = load_at(&config_path().unwrap()).unwrap();
        assert_eq!(initial.image_provider, ImageProvider::Flux2Klein);
        let (model_root, runtime_root) = ensure_flux_binding_for_selection(&initial).unwrap();

        let mut settings = crate::generation::Settings {
            conditioning_png: None,
            original_inputs: None,
            video_workflow: None,
            motion: None,
            reference_subject_bbox: None,
            reference_pose_mode: crate::generation::ReferencePoseMode::Automatic,
            reference_pose: None,
            prompt: "A quiet geometric landscape study in muted natural colors".into(),
            seed: 1707,
            width: 128,
            height: 128,
            versions: Vec::new(),
            video: None,
        };
        let run_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "out/local-test/runtime-connect-review-20261207/selected-provider-run-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&run_root).unwrap();
        let mut doc = crate::editor::demo();
        crate::editor::feature(&mut doc, "generation-nodes.v1");
        let node = crate::workflows::Node {
            material: None,
            generation: Some(settings.clone()),
            maps: None,
            id: "qualified-flux-node".into(),
            name: "Image Generator".into(),
            kind: "image_generate".into(),
            position: [0.0, 0.0],
            item: None,
            item_name: String::new(),
            item_kind: String::new(),
            object_layer: None,
            effect: None,
            inputs: Vec::new(),
            timeline_inputs: Vec::new(),
            mode: "normal".into(),
            segments: Vec::new(),
            sequence_audio: false,
            overlap_frames: 0,
            sequencer_slots: Vec::new(),
            instance: crate::workflows::Instance::default(),
            caption_style: None,
            caption_key: String::new(),
        };
        let book = crate::workflows::Book {
            version: 1,
            workflows: vec![crate::workflows::Workflow {
                id: "qualified-flux-workflow".into(),
                name: "Qualified FLUX Image Generator".into(),
                width: 128,
                height: 128,
                fps: 24,
                frames: 1,
                nodes: vec![node],
            }],
        };
        crate::workflows::store(&mut doc, &book).unwrap();

        for (width, height, output_label, expected_sha256) in [
            (
                128,
                128,
                "selected-provider-128-gpu-final",
                "3dc74060f6665663cbc0e39df8f96540705a69d695be56d6677ba1f2cb227560",
            ),
            (
                512,
                512,
                "selected-provider-512-gpu-final",
                "bba112bb9dafb817e23edf4462032bdd310fb30a61918779d6201878741507e9",
            ),
        ] {
            settings.width = width;
            settings.height = height;
            let mut book = crate::workflows::read(&doc).unwrap();
            let node = &mut book.workflows[0].nodes[0];
            let mut next_settings = node.generation.clone().unwrap();
            next_settings.width = width;
            next_settings.height = height;
            node.generation = Some(next_settings.clone());
            settings = next_settings;
            crate::workflows::store(&mut doc, &book).unwrap();

            let output = run_root.join(output_label);
            assert!(!output.exists());
            let phase = std::time::Instant::now();
            let mut job = crate::generation::start("image_generate", &settings, &output).unwrap();
            let start_elapsed = phase.elapsed();
            eprintln!("phase generation::start {width}×{height}: {start_elapsed:?}");
            assert!(start_elapsed < std::time::Duration::from_millis(500));
            let phase = std::time::Instant::now();
            let worker_event = loop {
                if let Some(event) = job.poll() {
                    if event.get("progress").is_some() {
                        continue;
                    }
                    break event;
                }
                assert!(
                    phase.elapsed() < std::time::Duration::from_secs(600),
                    "selected-provider generation did not finish within ten minutes"
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
            };
            eprintln!(
                "phase selected-provider generation worker {width}×{height}: {:?}",
                phase.elapsed()
            );
            assert!(worker_event.get("error").is_none(), "{worker_event}");
            let worker_result = &worker_event["result"];
            assert_eq!(worker_result["backend"], "mlx-metal");
            assert_eq!(
                worker_result["image_output_conversion"],
                "mlx-metal-imageutil-to-pil"
            );
            assert_eq!(worker_result["image_util_to_pil_calls"], 1);
            assert_eq!(worker_result["cpu_image_conversion_forbidden"], true);
            assert_eq!(
                worker_result["model_inventory_sha256"],
                QUALIFIED_FLUX_MODEL_DIGEST
            );
            assert_eq!(
                worker_result["runtime_identity_sha256"],
                QUALIFIED_MFLUX_RUNTIME_DIGEST
            );
            let adapter_sha = &worker_result["adapter_sha256"];
            for (name, digest) in crate::generation::QUALIFIED_FLUX_NODE_SOURCE_DIGESTS {
                assert_eq!(adapter_sha[name], digest);
            }
            let provider = worker_result["provider"].as_str().unwrap();
            let generated_file = output.join(worker_result["file"].as_str().unwrap());
            assert!(generated_file.is_file());
            let generated_sha = crate::generation::hex_digest(
                &fs::read(&generated_file).expect("read generated PNG for receipt comparison"),
            );
            assert_eq!(generated_sha, expected_sha256);
            doc = crate::generation::accept(
                &doc,
                "qualified-flux-workflow",
                "qualified-flux-node",
                &generated_file,
                &output,
                provider,
            )
            .unwrap();
            let accepted_book = crate::workflows::read(&doc).unwrap();
            let accepted_node = &accepted_book.workflows[0].nodes[0];
            let versions = &accepted_node.generation.as_ref().unwrap().versions;
            assert_eq!(versions.len(), if width == 128 { 1 } else { 2 });
            assert_eq!(versions.last().unwrap().provider, provider);
            assert!(provider.contains(&format!("shape={width}x{height}")));
        }
        let saved = doc.serialize().unwrap();
        let reopened = crate::document::Document::parse(&saved).unwrap();
        let saved_book = crate::workflows::read(&reopened).unwrap();
        assert_eq!(
            saved_book.workflows[0].nodes[0]
                .generation
                .as_ref()
                .unwrap()
                .versions
                .len(),
            2
        );
        assert_eq!(model_root, initial.bindings[&ComponentId::Flux2KleinModel]);
        assert_eq!(runtime_root, initial.bindings[&ComponentId::MfluxRuntime]);
    }
}
