//! Explicit, resumable FLUX + private-runtime provisioning. No model bytes ship
//! in the app or our runtime archive; models come directly from pinned upstream.
use super::*;
use crate::runtime_download::{self, ArchiveFile, AssetSpec};
use std::sync::atomic::AtomicBool;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Distribution {
    format: String,
    version: u32,
    runtime_identity_sha256: String,
    asset: AssetSpec,
    files: Vec<ArchiveFile>,
}

fn distribution() -> Result<Distribution, String> {
    let value: Distribution = serde_json::from_str(include_str!(
        "../../native/runtime-distribution/flux-runtime.json"
    ))
    .map_err(|e| e.to_string())?;
    if value.format != "aetherflow.runtime-distribution"
        || value.version != 1
        || value.runtime_identity_sha256.len() != 64
        || value.files.is_empty()
    {
        return Err("This build has no qualified downloadable FLUX runtime enrolled".into());
    }
    Ok(value)
}
pub(super) fn qualified_runtime_digest() -> Option<String> {
    distribution().ok().map(|d| d.runtime_identity_sha256)
}

pub(super) fn download_bytes(id: ComponentId) -> Option<u64> {
    static BYTES: OnceLock<Option<(u64, u64)>> = OnceLock::new();
    let (runtime, model) = BYTES
        .get_or_init(|| {
            let runtime = distribution().ok()?.asset.bytes;
            let files: Vec<AssetSpec> = serde_json::from_str(include_str!(
                "../../native/runtime-distribution/flux-model.json"
            ))
            .ok()?;
            Some((runtime, files.iter().map(|f| f.bytes).sum()))
        })
        .as_ref()?;
    Some(if id == ComponentId::MfluxRuntime {
        *runtime
    } else {
        *runtime + *model
    })
}

fn progress_phase(progress: &impl Fn(InstallProgress), phase: &str) {
    progress(InstallProgress {
        phase: phase.into(),
        bytes_done: 0,
        bytes_total: None,
    });
}

pub(super) fn install(
    id: ComponentId,
    cancel: &AtomicBool,
    progress: &impl Fn(InstallProgress),
) -> Result<Snapshot, String> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err("FLUX automatic installation requires an Apple silicon Mac".into());
    }
    let system_version = runtime_download::run_bounded_command(
        Command::new("/usr/bin/sw_vers").arg("-productVersion"),
        cancel,
        std::time::Duration::from_secs(5),
        1024,
    )?;
    let system_version = String::from_utf8_lossy(&system_version.stdout);
    let mut parts = system_version
        .trim()
        .split('.')
        .filter_map(|part| part.parse::<u32>().ok());
    if (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) < (26, 2) {
        return Err(
            "The enrolled FLUX Metal runtime requires macOS 26.2 or newer on Apple silicon".into(),
        );
    }
    if id == ComponentId::Flux2KleinModel {
        let memory = runtime_download::run_bounded_command(
            Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]),
            cancel,
            std::time::Duration::from_secs(5),
            1024,
        )?;
        let bytes = String::from_utf8_lossy(&memory.stdout)
            .trim()
            .parse::<u64>()
            .map_err(|_| "Could not determine memory available on this Mac")?;
        if bytes < FLUX_MIN_AVAILABLE_MEMORY_BYTES {
            return Err("This FLUX model needs at least 10 GiB available memory during generation; this Mac has less total memory".into());
        }
    }
    let enrolled = distribution()?;
    let root = ensure_models_root()?;
    let cache = root.join(".aetherflow/downloads/flux2-klein-4b-v1");
    fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    if canonical_existing(&cache, true)? != cache {
        return Err("Runtime download cache must not contain symlinks".into());
    }
    let runtime_parent = root.join("runtimes");
    fs::create_dir_all(&runtime_parent).map_err(|e| e.to_string())?;
    if canonical_existing(&runtime_parent, true)? != runtime_parent {
        return Err("Runtime directory must not contain symlinks".into());
    }
    let runtime = runtime_parent.join(format!("mflux-0.24.0-{}", &enrolled.asset.sha256[..12]));
    let archive = cache.join(format!("runtime-{}.tar.gz", &enrolled.asset.sha256[..16]));
    if !runtime.exists() {
        runtime_download::fetch_verified_asset(&enrolled.asset, &archive, cancel, progress)?;
        let stage = runtime_parent.join(format!(".install-{}", uuid::Uuid::new_v4()));
        struct Stage(PathBuf);
        impl Drop for Stage {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _stage = Stage(stage.clone());
        runtime_download::extract_verified_tar(
            &archive,
            &stage,
            &enrolled.files,
            cancel,
            progress,
        )?;
        runtime_download::check_cancel(cancel)?;
        fs::rename(&stage, &runtime)
            .map_err(|e| format!("Could not publish the FLUX runtime: {e}"))?;
    }
    let worker = crate::generation::flux_node_worker_location()?;
    let python = mflux_runtime_launcher(&runtime);
    progress_phase(progress, "Verifying the private FLUX Metal runtime");
    runtime_download::check_cancel(cancel)?;
    let runtime_result = run_flux_verifier_with_cancel(
        &python,
        &worker,
        &[
            "--verify-runtime",
            runtime.to_str().ok_or("Invalid runtime path")?,
        ],
        cancel,
    )?;
    if runtime_result["runtime_identity_sha256"].as_str()
        != Some(enrolled.runtime_identity_sha256.as_str())
    {
        return Err("Downloaded FLUX runtime differs from the qualified release inventory".into());
    }
    let runtime_stamps = stamps_from_worker(&runtime, &runtime_result, cancel)?;
    let model = root.join("flux2-klein-4b-4bit");
    let mut model_receipt = None;
    if id == ComponentId::Flux2KleinModel {
        let files: Vec<AssetSpec> = serde_json::from_str(include_str!(
            "../../native/runtime-distribution/flux-model.json"
        ))
        .map_err(|e| e.to_string())?;
        let model_cache = cache.join("model");
        fs::create_dir_all(&model_cache).map_err(|e| e.to_string())?;
        if model.exists() {
            progress_phase(progress, "Verifying the existing FLUX model");
        } else {
            for file in &files {
                runtime_download::check_cancel(cancel)?;
                let destination = model_cache.join(&file.name);
                fs::create_dir_all(destination.parent().ok_or("Model file has no parent")?)
                    .map_err(|e| e.to_string())?;
                if destination
                    .parent()
                    .ok_or("Model file has no parent")?
                    .canonicalize()
                    .map_err(|e| e.to_string())?
                    != destination.parent().unwrap()
                {
                    return Err("Model cache must not contain symlinks".into());
                }
                runtime_download::fetch_verified_asset(file, &destination, cancel, progress)?;
            }
            progress_phase(progress, "Publishing the verified FLUX model");
            let stage = root.join(format!(".flux-model-install-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&stage).map_err(|e| e.to_string())?;
            let result = (|| {
                for file in &files {
                    runtime_download::check_cancel(cancel)?;
                    let destination = stage.join(&file.name);
                    fs::create_dir_all(destination.parent().ok_or("Invalid model file")?)
                        .map_err(|e| e.to_string())?;
                    fs::hard_link(model_cache.join(&file.name), &destination)
                        .map_err(|e| e.to_string())?;
                }
                runtime_download::check_cancel(cancel)?;
                fs::rename(&stage, &model).map_err(|e| e.to_string())?;
                Ok::<(), String>(())
            })();
            if result.is_err() {
                let _ = fs::remove_dir_all(&stage);
            }
            result?;
        }
        runtime_download::check_cancel(cancel)?;
        progress_phase(progress, "Verifying FLUX model checksums");
        let model_result = run_flux_verifier_with_cancel(
            &python,
            &worker,
            &[
                "--verify-model",
                model.to_str().ok_or("Invalid model path")?,
            ],
            cancel,
        )?;
        if model_result["model_inventory_sha256"].as_str() != Some(QUALIFIED_FLUX_MODEL_DIGEST) {
            return Err(
                "Downloaded FLUX model differs from the qualified upstream revision".into(),
            );
        }
        model_receipt = Some(VerificationReceipt {
            path: model.clone(),
            component_digest: QUALIFIED_FLUX_MODEL_DIGEST.into(),
            file_stamps: stamps_from_worker(&model, &model_result, cancel)?,
            caption_components: Vec::new(),
        });
    }
    runtime_download::check_cancel(cancel)?;
    let settings = config_path()?;
    let mut config = load_at(&settings)?;
    require_configured_library_available(&config)?;
    if config.models_root.as_ref() != Some(&root) {
        return Err(
            "Model library changed during installation; verified files were preserved".into(),
        );
    }
    config
        .bindings
        .insert(ComponentId::MfluxRuntime, runtime.clone());
    config.verification_receipts.insert(
        ComponentId::MfluxRuntime,
        VerificationReceipt {
            path: runtime,
            component_digest: enrolled.runtime_identity_sha256,
            file_stamps: runtime_stamps,
            caption_components: Vec::new(),
        },
    );
    config
        .disabled_components
        .remove(&ComponentId::MfluxRuntime);
    if let Some(receipt) = model_receipt {
        config.bindings.insert(ComponentId::Flux2KleinModel, model);
        config
            .verification_receipts
            .insert(ComponentId::Flux2KleinModel, receipt);
        config
            .disabled_components
            .remove(&ComponentId::Flux2KleinModel);
        ensure_flux_binding_for_selection(&config)?;
        config.image_provider = ImageProvider::Flux2Klein;
    }
    save_at(&settings, &config)?;
    progress_phase(progress, "FLUX installation complete");
    snapshot_for(&config)
}
