//! Distinct Windows CUDA FLUX foundation. These weights are not the Mac MLX
//! model. No downloadable Windows artifact is enrolled by this source yet.
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelSpec {
    pub name: String,
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
}

pub const MODEL_ID: &str = "black-forest-labs/FLUX.2-klein-4B";
pub const MODEL_REVISION: &str = "e7b7dc27f91deacad38e78976d1f2b499d76a294";
pub const MODEL_SUBDIRECTORY: &str = "flux2-klein-4b-cuda";
pub const WORKER_NAME: &str = "afs-flux-cuda.exe";
pub const WORKER_SOURCE: &[u8] = include_bytes!("../tools/generation/flux_cuda_worker.py");
pub const ENTRY_SOURCE: &[u8] = include_bytes!("../tools/generation/flux_cuda_entry.py");
pub const MODEL_CATALOG: &str = include_str!("../native/runtime-distribution/flux-cuda-model.json");

/// Installation must stay disabled until a real Windows CUDA build, complete
/// model acceptance and exact versioned runtime asset have been enrolled.
pub fn automatic_install_unavailable_reason() -> Option<&'static str> {
    Some("The Windows FLUX CUDA runtime has not been GPU-qualified and enrolled in this build")
}

pub fn model_specs() -> Result<Vec<ModelSpec>, String> {
    let files: Vec<ModelSpec> = serde_json::from_str(MODEL_CATALOG).map_err(|e| e.to_string())?;
    if files.len() != 20
        || files.iter().any(|file| {
            !file.url.starts_with(&format!(
                "https://huggingface.co/{MODEL_ID}/resolve/{MODEL_REVISION}/"
            )) || file.bytes == 0
                || file.sha256.len() != 64
                || !file
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
    {
        return Err("Windows FLUX model enrollment is invalid".into());
    }
    Ok(files)
}

/// Validate the shape of captured GPU evidence during source enrollment, not
/// authorization to run arbitrary user-supplied runtime receipts. A native
/// artifact digest still must be pinned separately by the host installer.
pub fn validate_gpu_acceptance(
    receipt: &serde_json::Value,
    expected_worker_sha256: &str,
) -> Result<(), String> {
    let matches = receipt["format"] == "aetherflow.flux-cuda-acceptance.v1"
        && receipt["platform"] == "win32"
        && receipt["qualified"] == true
        && receipt["cuda_required"] == true
        && receipt["cpu_fallback"] == false
        && expected_worker_sha256.len() == 64
        && receipt["worker_sha256"] == expected_worker_sha256
        && receipt["probe"]["quantization_matches"] == true
        && receipt["probe"]["matrix_matches"] == true;
    if !matches {
        return Err("Windows FLUX requires independent native CUDA evidence".into());
    }
    let jobs = receipt["jobs"]
        .as_array()
        .ok_or("Missing CUDA model jobs")?;
    if jobs.len() != 4 {
        return Err("Both supported CUDA shapes need cold and repeat results".into());
    }
    for size in [128, 512] {
        let matching: Vec<_> = jobs
            .iter()
            .filter(|job| job["width"] == size && job["height"] == size)
            .collect();
        if matching.len() != 2
            || !matching.iter().any(|job| job["run"] == "cold")
            || !matching.iter().any(|job| job["run"] == "repeat")
            || matching[0]["png_sha256"] != matching[1]["png_sha256"]
        {
            return Err("CUDA model repeat/shape evidence differs".into());
        }
        for job in matching {
            let result = &job["result"];
            if result["backend"] != "torch-cuda"
                || result["model"] != MODEL_ID
                || result["revision"] != MODEL_REVISION
                || result["cpu_image_conversion_forbidden"] != true
                || result["compute_devices"] != serde_json::json!(["cuda:0"])
                || job["png_sha256"].as_str().is_none_or(|v| v.len() != 64)
            {
                return Err("CUDA result is not the enrolled GPU-only FLUX model".into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_catalog_is_distinct_and_installation_not_claimed_ready() {
        let files = model_specs().unwrap();
        assert!(files
            .iter()
            .any(|f| f.name == "transformer/diffusion_pytorch_model.safetensors"));
        assert!(files.iter().all(|f| !f.url.contains("mlx-community")));
        assert!(automatic_install_unavailable_reason().is_some());
        assert!(
            validate_gpu_acceptance(&serde_json::json!({"qualified":true}), &"a".repeat(64))
                .is_err()
        );
    }
}
