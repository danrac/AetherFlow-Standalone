//! Enrolled creative models in the existing selected library. No inference or default promotion.
use super::{canonical_existing, download_model_controlled, install_download_at_controlled};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
};
pub const MODEL: &str = "qwen3.5:9b";
/// Installed compatible runner; 0.30.8 ignores Qwen3.5 non-thinking output constraints.
pub const RUNNER_MACOS: &str = "/Applications/Ollama.app/Contents/Resources/ollama";
pub const MANIFEST_SHA256: &str =
    "56671c2ab9385f9cfcb404638e32cd62d88e3501d44822208363c010179a3c90";
const MANIFEST: &[u8] = include_bytes!("../../native/models/qwen35-9b.json");
pub const RELATIVE_MANIFEST: &str =
    "models/ollama-library/manifests/registry.ollama.ai/library/qwen3.5/9b";
pub const MISTRAL_MODEL: &str = "mistral-small3.2:24b";
pub const MISTRAL_RELATIVE_MANIFEST: &str =
    "models/ollama-library/manifests/registry.ollama.ai/library/mistral-small3.2/24b";
pub const MISTRAL_MANIFEST_SHA256: &str =
    "5a408ab55df5c1b5cf46533c368813b30bf9e4d8fc39263bf2a3338cfa3b895b";
const MISTRAL_MANIFEST: &[u8] = include_bytes!("../../native/models/mistral-small32-24b.json");
pub const GEMMA_QAT_MODEL: &str = "gemma4:26b-a4b-it-qat";
pub const GEMMA_QAT_MANIFEST_SHA256: &str =
    "2dd70431afed94dd3688d790443768c1487ed086b57147ff083851116ae4c4e4";
pub const GEMMA_QAT_RELATIVE_MANIFEST: &str =
    "models/ollama-library/manifests/registry.ollama.ai/library/gemma4/26b-a4b-it-qat";
struct EnrolledModel {
    id: &'static str,
    repository: &'static str,
    tag: &'static str,
    relative_manifest: &'static str,
    manifest: &'static [u8],
    digest: &'static str,
    max_blob_bytes: u64,
}
fn model_spec(model: &str) -> Result<EnrolledModel, String> {
    match model {
        MODEL => Ok(EnrolledModel {
            id: MODEL,
            repository: "qwen3.5",
            tag: "9b",
            relative_manifest: RELATIVE_MANIFEST,
            manifest: MANIFEST,
            digest: MANIFEST_SHA256,
            max_blob_bytes: 6 * 1024 * 1024 * 1024,
        }),
        MISTRAL_MODEL => Ok(EnrolledModel {
            id: MISTRAL_MODEL,
            repository: "mistral-small3.2",
            tag: "24b",
            relative_manifest: MISTRAL_RELATIVE_MANIFEST,
            manifest: MISTRAL_MANIFEST,
            digest: MISTRAL_MANIFEST_SHA256,
            max_blob_bytes: 16 * 1024 * 1024 * 1024,
        }),
        GEMMA_QAT_MODEL if cfg!(debug_assertions)
            && option_env!("AFS_PRIVATE_COLD_COMPARISON_ARM") == Some("gemma26qat-cold") =>
        {
            Ok(EnrolledModel {
                id: GEMMA_QAT_MODEL,
                repository: "gemma4",
                tag: "26b-a4b-it-qat",
                relative_manifest: GEMMA_QAT_RELATIVE_MANIFEST,
                manifest: include_bytes!("../../native/models/gemma4-26b-a4b-it-qat.json"),
                digest: GEMMA_QAT_MANIFEST_SHA256,
                max_blob_bytes: 16 * 1024 * 1024 * 1024,
            })
        }
        "gemma4:26b" => Ok(EnrolledModel {
            id: "gemma4:26b",
            repository: "gemma4",
            tag: "26b",
            relative_manifest:
                "models/ollama-library/manifests/registry.ollama.ai/library/gemma4/26b",
            manifest: include_bytes!("../../native/models/gemma4-26b.json"),
            digest: "001e5dafc3c77684c2307ebc6ab8e336e10c9b18eca52acf547d72fc83c3ca8c",
            max_blob_bytes: 20 * 1024 * 1024 * 1024,
        }),
        "gemma4:12b" => Ok(EnrolledModel {
            id: "gemma4:12b",
            repository: "gemma4",
            tag: "12b",
            relative_manifest:
                "models/ollama-library/manifests/registry.ollama.ai/library/gemma4/12b",
            manifest: include_bytes!("../../native/models/gemma4-12b.json"),
            digest: "6114515d63c17436a7c0417d82820ac65ad643e2806c5a3c89cb62846436ed0b",
            max_blob_bytes: 20 * 1024 * 1024 * 1024,
        }),
        "qwen3.8:27b" => Ok(EnrolledModel {
            id: "qwen3.8:27b",
            repository: "qwen3.8",
            tag: "27b",
            relative_manifest:
                "models/ollama-library/manifests/registry.ollama.ai/library/qwen3.8/27b",
            manifest: include_bytes!("../../native/models/qwen3.8-27b.json"),
            digest: "aaee06c39dcf2437cde036998d960e1fc1494b8191be7cc9657d01e509097813",
            max_blob_bytes: 20 * 1024 * 1024 * 1024,
        }),
        _ => Err(
            "Unregistered creative model; only application-enrolled manifests may be installed"
                .into(),
        ),
    }
}
static INSTALL: Mutex<()> = Mutex::new(());
fn directory(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let path = parent.join(name);
    match fs::create_dir(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.to_string()),
    }
    if canonical_existing(&path, true)? != path {
        return Err("Creative model folders must not be redirected".into());
    }
    Ok(path)
}
fn enrolled(spec: &EnrolledModel) -> Result<Value, String> {
    if crate::particle_bake::hex(&crate::particle_bake::sha256(spec.manifest)) != spec.digest {
        return Err("Embedded creative model manifest checksum differs".into());
    }
    serde_json::from_slice(spec.manifest).map_err(|e| e.to_string())
}
fn records(manifest: &Value, max_blob_bytes: u64) -> Result<Vec<(String, u64)>, String> {
    let mut records = Vec::new();
    let layers = manifest["layers"]
        .as_array()
        .ok_or("Invalid enrolled model layers")?;
    for item in std::iter::once(&manifest["config"]).chain(layers) {
        let digest = item["digest"]
            .as_str()
            .and_then(|v| v.strip_prefix("sha256:"))
            .ok_or("Invalid enrolled digest")?;
        let size = item["size"].as_u64().ok_or("Invalid enrolled file size")?;
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || size > max_blob_bytes
        {
            return Err("Invalid enrolled artifact bound".into());
        }
        records.push((digest.into(), size));
    }
    Ok(records)
}
/// Size and disk estimate for the one compact-design model currently enrolled
/// in Creative Assistant. This reads metadata only and never creates a library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssistantInstallOffer {
    pub library: PathBuf,
    pub artifact_bytes: u64,
    pub download_bytes: u64,
    pub available_bytes: u64,
    pub required_bytes: u64,
    pub manifest_present: bool,
}

pub(crate) fn offline_default_eligible(bundled_runtime: bool, manifest: bool, missing_bytes: u64) -> bool {
    bundled_runtime && manifest && missing_bytes == 0
}

#[test]
fn offline_default_requires_runtime_and_complete_existing_weights() {
    assert!(offline_default_eligible(true, true, 0));
    assert!(!offline_default_eligible(false, true, 0));
    assert!(!offline_default_eligible(true, false, 0));
    assert!(!offline_default_eligible(true, true, 1));
}

pub fn assistant_install_offer() -> Result<AssistantInstallOffer, String> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err("Creative Assistant model setup is enrolled on Apple Silicon Macs".into());
    }
    let configured = super::library_root()?;
    let library = match configured {
        Some(path) => canonical_existing(&path, true)
            .map_err(|error| format!("The configured model library is unavailable. {error}"))?,
        None => super::default_models_root()?,
    };
    let disk = library
        .ancestors()
        .find(|path| path.is_dir())
        .ok_or("No existing folder on the model library volume")?;
    let spec = model_spec(MODEL)?;
    let files = records(&enrolled(&spec)?, spec.max_blob_bytes)?;
    let blobs = library.join("models/ollama-library/blobs");
    let mut download_bytes = 0;
    for (hash, size) in &files {
        let path = blobs.join(format!("sha256-{hash}"));
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() && meta.len() == *size => {}
            Ok(_) => {
                return Err(format!(
                    "An incompatible model file already exists at {}. Choose a clean library or repair this file before retrying.",
                    path.display()
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => download_bytes += *size,
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(AssistantInstallOffer {
        manifest_present: fs::symlink_metadata(library.join(spec.relative_manifest))
            .is_ok_and(|meta| meta.is_file()),
        artifact_bytes: files.iter().map(|(_, size)| size).sum(),
        available_bytes: crate::model_library::available_bytes(disk)?,
        required_bytes: download_bytes + 2 * 1024 * 1024 * 1024,
        download_bytes,
        library,
    })
}

/// The Runtime Manager worker owns installation. The panel can request
/// cancellation and read the number of bytes already verified and published.
#[derive(Default)]
pub struct AssistantInstallControl {
    cancelled: AtomicBool,
    verified: AtomicU64,
}

impl AssistantInstallControl {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub fn cancellation(&self) -> &AtomicBool {
        &self.cancelled
    }

    pub fn verified_bytes(&self) -> u64 {
        self.verified.load(Ordering::Acquire)
    }
}

/// Recheck the disclosed destination before an explicitly approved install.
/// Strict read-only admission of the existing pinned assistant files.
pub(crate) fn verify_existing_default(library: &Path, control: &AssistantInstallControl) -> Result<PathBuf,String> {
    verify_comparison_assets(library,MODEL,&control.cancelled)
}
pub(crate) fn verify_comparison_assets(library:&Path,model:&str,cancel:&AtomicBool)->Result<PathBuf,String>{
    let root = canonical_existing(library,true)?;
    let spec=model_spec(model)?;
    let manifest=canonical_existing(&root.join(spec.relative_manifest),false)?;
    if manifest!=root.join(spec.relative_manifest) {return Err("Assistant manifest is redirected".into())}
    super::verify_download_controlled(&manifest,spec.manifest.len() as u64,spec.digest,cancel)?;
    for (sha,len) in records(&enrolled(&spec)?,spec.max_blob_bytes)? {
        let expected=root.join("models/ollama-library/blobs").join(format!("sha256-{sha}"));
        let verified=canonical_existing(&expected,false)?;
        if verified!=expected {return Err("Assistant model file is redirected".into())}
        super::verify_download_controlled(&verified,len,&sha,cancel)?;
    }
    Ok(root)
}

pub fn install_assistant_model(
    approved_library: &Path,
    control: &AssistantInstallControl,
    allow_download: bool,
) -> Result<super::Snapshot, String> {
    if control.is_cancelled() {
        return Err("Model setup cancelled".into());
    }
    let offer = assistant_install_offer()?;
    if offer.library != approved_library {
        return Err(
            "The model library changed. Review the new destination before downloading.".into(),
        );
    }
    if !allow_download && (!offer.manifest_present || offer.download_bytes > 0) {
        return Err(
            "This installation is incomplete. Review Download & Use for the selected library."
                .into(),
        );
    }
    if allow_download && offer.available_bytes < offer.required_bytes {
        return Err("The model needs space for its download plus a 2 GiB reserve.".into());
    }
    let library = super::ensure_models_root()?;
    if canonical_existing(approved_library, true)? != library {
        return Err(
            "The model library changed during setup. Review its destination and retry.".into(),
        );
    }
    install_model_controlled(&library, MODEL, control, allow_download)?;
    let snapshot = super::snapshot()?;
    if snapshot.models_root.as_ref() != Some(&library) {
        return Err("The selected model library changed during setup. Verify the current library before using it.".into());
    }
    Ok(snapshot)
}

/// Operator-selected library only. UI calls this on its existing background operation queue.
/// Publication reuses the Runtime Manager's verified, no-overwrite atomic installer.
pub fn install_at(library: &Path) -> Result<Value, String> {
    install_model_at(library, MODEL)
}
/// Same verified installer and selected-library layout; the model identifier
/// selects compiled, pinned metadata and cannot supply a URL or manifest path.
pub fn install_model_at(library: &Path, model: &str) -> Result<Value, String> {
    install_model_controlled(library, model, &AssistantInstallControl::default(), true)
}

fn install_model_controlled(
    library: &Path,
    model: &str,
    control: &AssistantInstallControl,
    allow_download: bool,
) -> Result<Value, String> {
    let spec = model_spec(model)?;
    let _guard = INSTALL
        .try_lock()
        .map_err(|_| "A creative model installation is already running")?;
    let library = canonical_existing(library, true)?;
    let manifest = enrolled(&spec)?;
    let records = records(&manifest, spec.max_blob_bytes)?;
    let models = directory(&library, "models")?;
    let store = directory(&models, "ollama-library")?;
    let blobs = directory(&store, "blobs")?;
    let missing = records
        .iter()
        .filter(|(hash, _)| !blobs.join(format!("sha256-{hash}")).exists())
        .map(|(_, size)| *size)
        .sum::<u64>();
    if allow_download
        && crate::model_library::available_bytes(&store)? < missing + 2 * 1024 * 1024 * 1024
    {
        return Err("Creative model installation needs download space plus2GiB reserve".into());
    }
    // Retain the historical shared lock name for compatibility with older installers.
    let lock = store.join(".qwen35-install.lock");
    let token = uuid::Uuid::new_v4().to_string();
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .and_then(|mut file| {
            use std::io::Write;
            file.write_all(token.as_bytes())
        })
        .map_err(|e| {
            format!("Cannot reserve creative installation (another install or retained lock): {e}")
        })?;
    struct Lock(PathBuf, String);
    impl Drop for Lock {
        fn drop(&mut self) {
            if fs::read_to_string(&self.0).ok().as_deref() == Some(&self.1) {
                let _ = fs::remove_file(&self.0);
            }
        }
    }
    let _lock = Lock(lock, token);
    for (hash, size) in &records {
        if canonical_existing(&store, true)? != store {
            return Err("Model store changed during installation".into());
        }
        let destination = blobs.join(format!("sha256-{hash}"));
        if allow_download {
            install_download_at_controlled(
                &destination,
                *size,
                hash,
                &control.cancelled,
                |stage| {
                    download_model_controlled(
                        &format!(
                            "https://registry.ollama.ai/v2/library/{}/blobs/sha256:{hash}",
                            spec.repository
                        ),
                        stage,
                        *size,
                        &control.cancelled,
                    )
                },
            )?;
        } else {
            super::verify_download_controlled(&destination, *size, hash, &control.cancelled)
                .map_err(|error| format!(
                    "Local verification failed for {hash}: {error}. Choose a library with valid pinned files or use a clean library for Download & Use."
                ))?;
        }
        control.verified.fetch_add(*size, Ordering::Release);
    }
    let mut target = store.clone();
    for name in [
        "manifests",
        "registry.ollama.ai",
        "library",
        spec.repository,
    ] {
        target = directory(&target, name)?;
    }
    install_download_at_controlled(
        &target.join(spec.tag),
        spec.manifest.len() as u64,
        spec.digest,
        &control.cancelled,
        |stage| fs::write(stage, spec.manifest).map_err(|e| e.to_string()),
    )?;
    Ok(
        json!({"model":spec.id,"libraryRoot":library,"store":store,"manifest":library.join(spec.relative_manifest),"manifestSha256":spec.digest,"artifactBytes":records.iter().map(|(_,size)|size).sum::<u64>(),"integrity":"all published blobs verified against pinned SHA256/size; existing files never overwritten","inference":"not established by installation"}),
    )
}
pub fn install_configured() -> Result<super::Snapshot, String> {
    install_configured_model(MODEL)
}
pub fn install_configured_model(model: &str) -> Result<super::Snapshot, String> {
    model_spec(model)?;
    let root =
        super::library_root()?.ok_or("Choose a model library folder in Runtime Manager first")?;
    install_model_at(&root, model)?;
    super::snapshot()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_enrolls_one_gguf_model_and_projector() {
        let spec = model_spec(MODEL).unwrap();
        let m = enrolled(&spec).unwrap();
        assert_eq!(m["runner"], "llamacpp");
        assert_eq!(m["format"], "gguf");
        let r = records(&m, spec.max_blob_bytes).unwrap();
        assert_eq!(r.len(), 6);
        assert_eq!(r.iter().map(|(_, s)| s).sum::<u64>(), 6_550_825_550);
    }
    #[test]
    fn mistral_is_pinned_and_unknown_models_cannot_choose_download_sources() {
        let spec = model_spec(MISTRAL_MODEL).unwrap();
        let m = enrolled(&spec).unwrap();
        let files = records(&m, spec.max_blob_bytes).unwrap();
        assert_eq!(files.len(), 6);
        assert_eq!(
            files.iter().map(|(_, bytes)| bytes).sum::<u64>(),
            15_177_384_862
        );
        assert!(records(&m, 6 * 1024 * 1024 * 1024).is_err());
        for model in [
            "mistral-small3.2:latest",
            "../model",
            "https://example.invalid/model",
            "unknown:24b",
        ] {
            assert!(model_spec(model).is_err());
        }
    }
    #[test]
    fn candidate_packages_pin_projectors_and_exact_admission_totals() {
        for (id, expected_bytes) in [
            ("gemma4:26b", 18_731_025_629u64),
            ("gemma4:12b", 8_021_618_941),
            ("qwen3.8:27b", 17_741_872_154),
        ] {
            let spec = model_spec(id).unwrap();
            let manifest = enrolled(&spec).unwrap();
            let files = records(&manifest, spec.max_blob_bytes).unwrap();
            assert_eq!(
                files.iter().map(|(_, size)| size).sum::<u64>(),
                expected_bytes
            );
            assert_eq!(
                manifest["layers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|layer| layer["mediaType"] == "application/vnd.ollama.image.projector")
                    .count(),
                1
            );
            assert!(records(&manifest, 1024).is_err());
        }
    }
    #[test]
    fn malformed_pinned_artifact_records_remain_bounded() {
        let spec = model_spec(MISTRAL_MODEL).unwrap();
        let mut m = enrolled(&spec).unwrap();
        m["layers"][0]["size"] = json!(spec.max_blob_bytes + 1);
        assert!(records(&m, spec.max_blob_bytes).is_err());
        m["layers"][0]["size"] = json!(1);
        m["layers"][0]["digest"] = json!("sha256:../blob");
        assert!(records(&m, spec.max_blob_bytes).is_err());
    }
    #[test]
    fn offline_verification_refuses_missing_files_without_staging_a_download() {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("afs-model-offline-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let control = AssistantInstallControl::default();
        let result = install_model_controlled(&root, MODEL, &control, false);
        let stage = root.join("models/ollama-library/blobs");
        let staged = fs::read_dir(stage).unwrap().count();
        fs::remove_dir_all(root).unwrap();
        assert!(result.unwrap_err().contains("Local verification failed"));
        assert_eq!(control.verified_bytes(), 0);
        assert_eq!(staged, 0);
    }

    #[test]
    fn directory_rejects_symlink_without_writing_target() {
        let root = std::env::temp_dir().join(format!("afs-model-pin-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let target = root.join("target");
        fs::create_dir(&target).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, root.join("models")).unwrap();
            assert!(directory(&root, "models").is_err());
            assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
#[path="creative_model_comparison_fixture.rs"]
mod creative_model_comparison_fixture;
