//! Explicit source-pinned downloads. Model weights remain on their upstream hosts.
use super::*;
use crate::{runtime_download, runtime_locations::InstallProgress};
use std::{
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    time::Duration,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelFile {
    path: String,
    asset: runtime_download::AssetSpec,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    format: u32,
    runtime: runtime_download::AssetSpec,
    runtime_files: Vec<runtime_download::ArchiveFile>,
    whisper: Vec<ModelFile>,
    opus: runtime_download::AssetSpec,
    manifest: Manifest,
}
fn catalog() -> Result<Catalog, String> {
    let source = catalog_source_for(std::env::consts::OS, std::env::consts::ARCH)?;
    let catalog = decode_enrolled_catalog(source)?;
    if catalog.format != 1
        || catalog.runtime_files.is_empty()
        || catalog.whisper.is_empty()
        || !valid_digest(&catalog.runtime.sha256)
    {
        return Err("Caption download catalog is invalid".into());
    }
    let bytes = serde_json::to_vec(&catalog.manifest).map_err(|e| e.to_string())?;
    parse_manifest(&bytes)?;
    Ok(catalog)
}

fn decode_enrolled_catalog(source: &str) -> Result<Catalog, String> {
    serde_json::from_str::<Option<Catalog>>(source)
        .map_err(|_| "Caption download catalog is invalid".to_string())?
        .ok_or_else(|| {
            "A verified caption runtime download is not yet enrolled for this platform".into()
        })
}

fn catalog_source_for(os: &str, arch: &str) -> Result<&'static str, String> {
    match (os, arch) {
        ("macos", "aarch64") => Ok(include_str!("../../native/language/download-catalog.json")),
        ("windows", "x86_64") => Ok(include_str!(
            "../../native/language/download-catalog-windows.json"
        )),
        _ => Err("Caption runtime downloads are not enrolled for this OS/architecture".into()),
    }
}

pub fn automatic_download_available() -> bool {
    catalog().is_ok()
}

/// Fresh grouped installation size; the shared runtime downloads only once.
pub fn automatic_download_bytes() -> Option<u64> {
    let catalog = catalog().ok()?;
    catalog.whisper.iter().try_fold(
        catalog.runtime.bytes.checked_add(catalog.opus.bytes)?,
        |total, file| total.checked_add(file.asset.bytes),
    )
}

/// Temporary source is private and removed on success, cancellation, or failure.
/// Only the small model-free runtime archive is retained as a verified cache.
pub struct PreparedSource {
    root: PathBuf,
    pub payload: PathBuf,
    pub manifest: PathBuf,
}
impl Drop for PreparedSource {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn prepare_downloaded_component_source(
    component: CaptionComponent,
    destination: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(InstallProgress),
) -> Result<PreparedSource, String> {
    prepare_downloaded_components_source(&[component], destination, cancel, progress)
}

pub(super) fn current_manifest() -> Result<Manifest, String> {
    normalize_manifest(catalog()?.manifest)
}

pub(super) fn prepare_downloaded_components_source(
    components: &[CaptionComponent],
    destination: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(InstallProgress),
) -> Result<PreparedSource, String> {
    runtime_download::check_cancel(cancel)?;
    let catalog = catalog()?;
    let parent = destination.parent().ok_or("Invalid caption destination")?;
    create_private_parent(parent)?;
    let root = create_sibling_directory(destination, "download")?;
    let prepared = PreparedSource {
        payload: root.join("payload"),
        manifest: root.join("source-manifest.json"),
        root,
    };
    let cache = parent.join(".caption-runtime-downloads-v1");
    create_private_parent(&cache)?;
    let archive = cache.join(format!("caption-runtime-{}.tar.gz", catalog.runtime.sha256));
    runtime_download::fetch_verified_asset(&catalog.runtime, &archive, cancel, &progress)?;
    let runtime = prepared.root.join("runtime");
    runtime_download::extract_verified_tar(
        &archive,
        &runtime,
        &catalog.runtime_files,
        cancel,
        &progress,
    )?;
    // The archive and every extracted byte are pinned above; additionally
    // validate the final installed signing/notarization envelope before using it.
    #[cfg(target_os = "macos")]
    {
        let signed_app = runtime.join("afs-language/AetherFlowCaptionRuntime.app");
        let signature = runtime_download::run_bounded_command(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--strict", "--deep", "--check-notarization"])
                .arg(&signed_app),
            cancel,
            Duration::from_secs(60),
            64 * 1024,
        )?;
        if !signature.status.success() {
            return Err("Downloaded caption runtime signature or notarization is invalid".into());
        }
    }
    // Windows assets are independently SHA-enrolled; they are not Apple-signed
    // bundles. Signing qualification must be stated in their release metadata.
    fs::create_dir(&prepared.payload).map_err(|e| e.to_string())?;
    set_mode(&prepared.payload, 0o700)?;
    let selected = manifest_for_components(&catalog.manifest, components)?;
    let runtime_paths: std::collections::BTreeSet<_> = catalog
        .runtime_files
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    for entry in &selected.entries {
        runtime_download::check_cancel(cancel)?;
        if entry.kind == "dir" || runtime_paths.contains(entry.path.as_str()) {
            copy_entry(&runtime, &prepared.payload, entry)?;
        }
    }
    for component in components {
        match component {
            CaptionComponent::Transcribe => {
                for file in &catalog.whisper {
                    validate_relative_path(&file.path)?;
                    if !file.path.starts_with("models/whisper-tiny/") {
                        return Err("Speech download path is not enrolled".into());
                    }
                    runtime_download::fetch_verified_asset(
                        &file.asset,
                        &prepared.payload.join(&file.path),
                        cancel,
                        &progress,
                    )?;
                    let entry = selected
                        .entries
                        .iter()
                        .find(|entry| entry.path == file.path)
                        .ok_or("Speech file is missing from the component manifest")?;
                    set_mode(&prepared.payload.join(&file.path), entry.mode)?;
                }
            }
            CaptionComponent::Translate => {
                let source = prepared.root.join("opus-source.zip");
                runtime_download::fetch_verified_asset(&catalog.opus, &source, cancel, &progress)?;
                // The initial directory pass made the destination's final path;
                // conversion runs separately so it can require a completely new output.
                let models = prepared.root.join("converted-models");
                fs::create_dir(&models).map_err(|e| e.to_string())?;
                let converted = models.join("models");
                fs::create_dir(&converted).map_err(|e| e.to_string())?;
                run_converter(
                    &runtime.join(if cfg!(windows) {
                        "afs-language/afs-language.exe"
                    } else {
                        "afs-language/afs-language"
                    }),
                    &source,
                    &converted.join("opus-en-es"),
                    cancel,
                    &progress,
                )?;
                for entry in selected.entries.iter().filter(|entry| {
                    entry.owner == Some(EntryOwner::Translate) && entry.kind == "file"
                }) {
                    runtime_download::check_cancel(cancel)?;
                    copy_entry(&models, &prepared.payload, entry)?;
                }
            }
        }
    }
    runtime_download::check_cancel(cancel)?;
    progress(InstallProgress {
        phase: "Verifying caption component".into(),
        bytes_done: 0,
        bytes_total: None,
    });
    verify_tree(&prepared.payload, &selected, false)?;
    let manifest_bytes = serde_json::to_vec(&catalog.manifest).map_err(|e| e.to_string())?;
    write_new(&prepared.manifest, &manifest_bytes, 0o600)?;
    Ok(prepared)
}

fn run_converter(
    worker: &Path,
    source: &Path,
    output: &Path,
    cancel: &AtomicBool,
    progress: &impl Fn(InstallProgress),
) -> Result<(), String> {
    progress(InstallProgress {
        phase: "Preparing English to Spanish model".into(),
        bytes_done: 0,
        bytes_total: None,
    });
    let mut command = Command::new(worker);
    command
        .arg("--prepare-opus")
        .arg(source)
        .arg(output)
        .env("HF_HUB_OFFLINE", "1")
        .env("TRANSFORMERS_OFFLINE", "1")
        .env_remove("PYTHONPATH")
        .env_remove("VIRTUAL_ENV")
        .stdin(Stdio::null());
    let result = runtime_download::run_bounded_command(
        &mut command,
        cancel,
        Duration::from_secs(600),
        64 * 1024,
    )?;
    if result.status.success() {
        Ok(())
    } else {
        Err("Bundled translation preparation failed; no installation was changed".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_selection_never_reuses_mac_runtime_for_windows_or_unknown_targets() {
        assert_ne!(
            catalog_source_for("windows", "x86_64").unwrap(),
            catalog_source_for("macos", "aarch64").unwrap()
        );
        assert!(catalog_source_for("windows", "aarch64").is_err());
        assert!(catalog_source_for("linux", "x86_64").is_err());
        assert!(decode_enrolled_catalog("null")
            .err()
            .unwrap()
            .contains("not yet enrolled"));
        assert!(decode_enrolled_catalog("{}").is_err());
    }

    #[test]
    #[ignore = "requires the explicit frozen caption worker and enrolled upstream OPUS archive"]
    fn real_owned_converter_matches_enrolled_outputs() {
        let worker = PathBuf::from(
            std::env::var_os("AETHERFLOW_CAPTION_TEST_WORKER").expect("explicit frozen worker"),
        );
        let source = PathBuf::from(
            std::env::var_os("AETHERFLOW_CAPTION_TEST_OPUS_ZIP")
                .expect("explicit upstream archive"),
        );
        let root = std::env::temp_dir().join(format!(
            "aetherflow-caption-converter-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir(&root).unwrap();
        set_mode(&root, 0o700).unwrap();
        let output = root.join("converted");
        let cancel = AtomicBool::new(false);
        run_converter(&worker, &source, &output, &cancel, &|_| {}).unwrap();
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../native/language/opus-output.json")).unwrap();
        let expected = expected.as_object().unwrap();
        assert_eq!(fs::read_dir(&output).unwrap().count(), expected.len());
        for (name, record) in expected {
            runtime_download::verify_file(
                &output.join(name),
                record["bytes"].as_u64().unwrap(),
                record["sha256"].as_str().unwrap(),
                &cancel,
            )
            .unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }
}
