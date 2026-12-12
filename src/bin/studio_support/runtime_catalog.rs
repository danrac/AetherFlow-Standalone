//! Read-only, bounded discovery for model and workflow rows in Runtime Manager.
//! Probes only explicit known paths and a small set of sentinel files; no recursive
//! inventory, hashing, loading, selection changes, or downloads occur here.
use eframe::egui;
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const PILOT_ROOT: &str = "/Volumes/FrameFusion_C/AetherFlow-Local-AI";
const OLLAMA_BIN: &str = "/opt/homebrew/bin/ollama";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HostPlatform {
    MacOs,
    Windows,
    Other,
}
impl HostPlatform {
    pub(super) fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Other
        }
    }
}

fn find_ollama_at(
    platform: HostPlatform,
    local: Option<&Path>,
    programs: Option<&Path>,
    paths: &[PathBuf],
) -> PathBuf {
    let mut candidates = Vec::new();
    if platform == HostPlatform::Windows {
        if let Some(local) = local {
            candidates.push(local.join("Programs/Ollama/ollama.exe"));
        }
        if let Some(programs) = programs {
            candidates.push(programs.join("Ollama/ollama.exe"));
        }
    } else if platform == HostPlatform::MacOs {
        candidates.push(PathBuf::from(OLLAMA_BIN));
    }
    let name = if platform == HostPlatform::Windows {
        "ollama.exe"
    } else {
        "ollama"
    };
    candidates.extend(paths.iter().map(|root| root.join(name)));
    candidates
        .iter()
        .find(|path| path.is_file())
        .cloned()
        .unwrap_or_else(|| PathBuf::from(name))
}
fn detected_ollama() -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let programs = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let paths = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    find_ollama_at(
        HostPlatform::current(),
        local.as_deref(),
        programs.as_deref(),
        &paths,
    )
}
fn family_root(root: &Path, name: &str) -> PathBuf {
    let direct = root.join(name);
    if direct.is_dir() {
        direct
    } else {
        root.join("models").join(name)
    }
}
fn detected_ollama_models(platform: HostPlatform) -> Option<PathBuf> {
    if platform != HostPlatform::Windows {
        return None;
    }
    std::env::var_os("OLLAMA_MODELS")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".ollama/models"))
        })
        .filter(|root| root.is_absolute() && root.is_dir())
}

const FLUX_FILES: &[&str] = &[
    "README.md",
    "text_encoder/0.safetensors",
    "text_encoder/1.safetensors",
    "text_encoder/model.safetensors.index.json",
    "tokenizer/chat_template.jinja",
    "transformer/0.safetensors",
    "transformer/1.safetensors",
    "transformer/model.safetensors.index.json",
    "vae/0.safetensors",
    "tokenizer/tokenizer.json",
    "tokenizer/tokenizer_config.json",
    "vae/model.safetensors.index.json",
];
const LTX_FILES: &[&str] = &[
    "source-inventory.json",
    "model_index.json",
    "scheduler/scheduler_config.json",
    "transformer/config.json",
    "transformer/diffusion_pytorch_model.safetensors",
    "vae/config.json",
    "vae/diffusion_pytorch_model.safetensors",
];
const T5_FILES: &[&str] = &[
    "source-inventory.json",
    "text_encoder_2/config.json",
    "text_encoder_2/model.safetensors.index.json",
    "text_encoder_2/model-00001-of-00002.safetensors",
    "text_encoder_2/model-00002-of-00002.safetensors",
    "tokenizer_2/spiece.model",
    "tokenizer_2/tokenizer.json",
    "tokenizer_2/tokenizer_config.json",
];
const RIFE_FILES: &[&str] = &[
    "bin/rife-metal",
    "share/rife-metal/rife-v4.25.rmw",
    "bin/RifeMetal_RifeMetalCore.bundle/BackwardWarp.air",
    "bin/RifeMetal_RifeMetalCore.bundle/default.metallib",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProbeStatus {
    AdapterWired,
    WorkflowPresent,
    FilesDetected,
    FilesIncomplete,
    Unavailable,
}

impl ProbeStatus {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::AdapterWired => "Adapter wired · inference unverified",
            Self::WorkflowPresent => "Workflow present · execution unverified",
            Self::FilesDetected => "Files detected · load unverified",
            Self::FilesIncomplete => "Files incomplete",
            Self::Unavailable => "Unavailable",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RuntimeRow {
    pub(super) name: &'static str,
    pub(super) status: ProbeStatus,
    pub(super) details: Vec<PathBuf>,
}

fn sentinels_present(root: &Path, files: &[&str]) -> bool {
    files.iter().all(|name| {
        let path = root.join(name);
        std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file())
    })
}

fn model_row(
    name: &'static str,
    model_root: &Path,
    files: &[&str],
    adapter_wired: bool,
    adapter_paths: &[PathBuf],
) -> RuntimeRow {
    let present = sentinels_present(model_root, files);
    let exists = std::fs::symlink_metadata(model_root)
        .is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink());
    let status = if present && adapter_wired {
        ProbeStatus::AdapterWired
    } else if present {
        ProbeStatus::FilesDetected
    } else if exists {
        ProbeStatus::FilesIncomplete
    } else {
        ProbeStatus::Unavailable
    };
    let mut details = vec![model_root.to_path_buf()];
    details.extend_from_slice(adapter_paths);
    RuntimeRow {
        name,
        status,
        details,
    }
}

#[derive(Clone, Debug)]
pub(super) struct LocalModel {
    pub(super) name: String,
    pub(super) status: &'static str,
    pub(super) path: PathBuf,
    pub(super) resolved_path: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub(super) struct LocalStore {
    pub(super) root: PathBuf,
    pub(super) status: &'static str,
    pub(super) models: Vec<LocalModel>,
    pub(super) truncated: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Catalog {
    pub(super) planner_model: RuntimeRow,
    pub(super) planner_workflow: RuntimeRow,
    pub(super) flux: RuntimeRow,
    pub(super) ltx: RuntimeRow,
    pub(super) t5: RuntimeRow,
    pub(super) rife: RuntimeRow,
    pub(super) local_store: LocalStore,
    pub(super) additional_families: Vec<RuntimeRow>,
    pub(super) storyboard_open_available: bool,
}

struct Cache {
    snapshot: Option<Catalog>,
    snapshot_root: Option<PathBuf>,
    loading_root: Option<PathBuf>,
    loading: bool,
}

static CATALOG_CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

fn cache() -> &'static Mutex<Cache> {
    CATALOG_CACHE.get_or_init(|| {
        Mutex::new(Cache {
            snapshot: None,
            snapshot_root: None,
            loading_root: None,
            loading: false,
        })
    })
}

/// Returns the last snapshot and starts a bounded background refresh when absent.
pub(super) fn snapshot(
    ctx: &egui::Context,
    project_root: PathBuf,
    pilot_root: PathBuf,
    store_root: PathBuf,
) -> Option<Catalog> {
    let mut state = cache().lock().unwrap_or_else(|e| e.into_inner());
    let snapshot_matches = state.snapshot_root.as_ref() == Some(&store_root);
    let snapshot = snapshot_matches.then(|| state.snapshot.clone()).flatten();
    if !state.loading && !snapshot_matches {
        state.loading = true;
        state.loading_root = Some(store_root.clone());
        let ctx = ctx.clone();
        drop(state);
        std::thread::spawn(move || {
            let result =
                discover_with_ollama(&project_root, &pilot_root, &store_root, &detected_ollama());
            let mut state = cache().lock().unwrap_or_else(|e| e.into_inner());
            if state.loading_root.as_ref() == Some(&store_root) {
                state.snapshot = Some(result);
                state.snapshot_root = Some(store_root.clone());
                state.loading_root = None;
                state.loading = false;
            }
            drop(state);
            ctx.request_repaint();
        });
        return None;
    }
    snapshot
}

pub(super) fn refresh(
    ctx: &egui::Context,
    project_root: PathBuf,
    pilot_root: PathBuf,
    store_root: PathBuf,
) {
    let mut state = cache().lock().unwrap_or_else(|e| e.into_inner());
    if state.loading {
        return;
    }
    state.loading = true;
    state.loading_root = Some(store_root.clone());
    drop(state);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let result =
            discover_with_ollama(&project_root, &pilot_root, &store_root, &detected_ollama());
        let mut state = cache().lock().unwrap_or_else(|e| e.into_inner());
        if state.loading_root.as_ref() == Some(&store_root) {
            state.snapshot = Some(result);
            state.snapshot_root = Some(store_root.clone());
            state.loading_root = None;
            state.loading = false;
        }
        drop(state);
        ctx.request_repaint();
    });
}

pub(super) fn loading() -> bool {
    cache().lock().unwrap_or_else(|e| e.into_inner()).loading
}

#[cfg(test)]
fn discover_at(project_root: &Path, pilot_root: &Path, store_root: &Path) -> Catalog {
    discover_for_platform(
        project_root,
        pilot_root,
        store_root,
        &store_root.join("ollama"),
        HostPlatform::MacOs,
        None,
    )
}

fn discover_with_ollama(
    project_root: &Path,
    pilot_root: &Path,
    store_root: &Path,
    ollama_bin: &Path,
) -> Catalog {
    let platform = HostPlatform::current();
    discover_for_platform(
        project_root,
        pilot_root,
        store_root,
        ollama_bin,
        platform,
        detected_ollama_models(platform).as_deref(),
    )
}

fn discover_for_platform(
    project_root: &Path,
    pilot_root: &Path,
    store_root: &Path,
    ollama_bin: &Path,
    platform: HostPlatform,
    ollama_models: Option<&Path>,
) -> Catalog {
    let scripts = project_root.join("tools/generation");
    let python = project_root.join(if platform == HostPlatform::Windows {
        ".tooling/generation/venv/Scripts/python.exe"
    } else {
        ".tooling/generation/venv/bin/python"
    });
    let workflow_available = platform == HostPlatform::MacOs
        && python.is_file()
        && scripts.join("storyboard_workflow.py").is_file()
        && pilot_root.join("pilots/sugi-nawa").is_dir();
    let planner_workflow = RuntimeRow {
        name: "Local storyboard workflow",
        status: if workflow_available {
            ProbeStatus::WorkflowPresent
        } else {
            ProbeStatus::Unavailable
        },
        details: vec![scripts.join("storyboard_workflow.py"), python],
    };

    let local_qwen = family_root(pilot_root, "ollama-storyboard");
    let qwen_root = if local_qwen.is_dir() {
        local_qwen
    } else {
        ollama_models.map(Path::to_path_buf).unwrap_or(local_qwen)
    };
    let qwen_manifest = qwen_root.join("manifests/registry.ollama.ai/library/qwen2.5-coder/7b");
    let qwen_files_present = ollama_model_files_present(&qwen_root, &qwen_manifest);
    let qwen_adapter = workflow_available
        && scripts.join("storyboard_prompt.py").is_file()
        && ollama_bin.is_file();
    let qwen_status = if qwen_files_present && qwen_adapter {
        ProbeStatus::AdapterWired
    } else if qwen_files_present {
        ProbeStatus::FilesDetected
    } else if qwen_root.is_dir() {
        ProbeStatus::FilesIncomplete
    } else {
        ProbeStatus::Unavailable
    };
    let planner_model = RuntimeRow {
        name: "Qwen2.5-Coder 7B · Storyboard planning",
        status: qwen_status,
        details: vec![qwen_root, qwen_manifest, ollama_bin.to_path_buf()],
    };

    let flux_runtime = pilot_root.join(if platform == HostPlatform::Windows {
        "runtime/flux2-klein-4b/Scripts/python.exe"
    } else {
        "runtime/flux2-klein-4b/bin/python"
    });
    let flux_adapter = scripts.join("storyboard_flux.py");
    let flux = model_row(
        "FLUX.2 Klein 4B · Storyboard illustrations",
        &family_root(pilot_root, "flux2-klein-4b-4bit"),
        FLUX_FILES,
        workflow_available && flux_runtime.is_file() && flux_adapter.is_file(),
        &[flux_adapter, flux_runtime],
    );

    let ltx_adapter = scripts.join("storyboard_ltx.py");
    let ltx = model_row(
        "LTX-Video 2B · Storyboard motion",
        &family_root(pilot_root, "ltx-video-2b-0.9.5"),
        LTX_FILES,
        workflow_available
            && ltx_adapter.is_file()
            && sentinels_present(
                &family_root(pilot_root, "t5-v1_1-xxl-bf16-from-kontext"),
                T5_FILES,
            ),
        &[ltx_adapter],
    );

    let t5_adapter = scripts.join("storyboard_ltx.py");
    let t5 = model_row(
        "T5 XXL · LTX prompt encoder",
        &family_root(pilot_root, "t5-v1_1-xxl-bf16-from-kontext"),
        T5_FILES,
        workflow_available && t5_adapter.is_file(),
        &[t5_adapter],
    );

    let rife_adapter = scripts.join("storyboard_rife.py");
    let rife = model_row(
        "RIFE Metal · Frame interpolation",
        &family_root(pilot_root, "rife-metal-0.1.8"),
        RIFE_FILES,
        workflow_available && rife_adapter.is_file(),
        &[rife_adapter],
    );

    Catalog {
        planner_model,
        planner_workflow,
        flux,
        ltx,
        t5,
        rife,
        local_store: discover_local_store_at(store_root),
        additional_families: additional_family_rows(pilot_root),
        storyboard_open_available: platform == HostPlatform::MacOs && workflow_available,
    }
}

fn additional_family_rows(root: &Path) -> Vec<RuntimeRow> {
    let specs: &[(&str, &str, &[&str])] = &[
        (
            "Z-Image Turbo · image generation",
            "z-image-turbo",
            &[
                "model_index.json",
                "transformer/config.json",
                "vae/config.json",
            ],
        ),
        (
            "Qwen3 · Z-Image text encoder",
            "z-image-turbo",
            &[
                "text_encoder/config.json",
                "text_encoder/model.safetensors.index.json",
            ],
        ),
        (
            "HDRI · prompt panorama research model",
            "hdri",
            &["model.pt"],
        ),
        (
            "WAN 2.1 VACE 1.3B · video",
            "wan2.1-vace-1.3b-pilot",
            &[
                "vace-fp16/split_files/diffusion_models/wan2.1_vace_1.3B_fp16.safetensors",
                "umt5/umt5-xxl-encoder-Q4_K_M.gguf",
                "vae/split_files/vae/wan_2.1_vae.safetensors",
            ],
        ),
        (
            "WAN FastMetal 5B · video",
            "fastmetal-5b-qad-pilot",
            &[
                "mlx_dit.safetensors",
                "mlx_dit.json",
                "vae/config.json",
                "vae/diffusion_pytorch_model.safetensors",
            ],
        ),
        (
            "One-to-All 1.3B · video",
            "one-to-all-1.3b-v1-pilot",
            &[
                "model.safetensors.index.json",
                "model-00001-of-00002.safetensors",
                "model-00002-of-00002.safetensors",
            ],
        ),
        (
            "SDXL · inpainting pilot",
            "sdxl-inpaint-0.1-fp16",
            &["model_index.json"],
        ),
        (
            "SD 1.5 · line art pilot",
            "sd15-lineart-pilot",
            &["model_index.json"],
        ),
    ];
    specs
        .iter()
        .map(|(name, directory, files)| {
            model_row(name, &family_root(root, directory), files, false, &[])
        })
        .collect()
}

pub(super) fn cached_for(root: &Path) -> Option<Catalog> {
    let state = cache().lock().unwrap_or_else(|error| error.into_inner());
    (state.snapshot_root.as_deref() == Some(root))
        .then(|| state.snapshot.clone())
        .flatten()
}

fn ollama_model_files_present(model_root: &Path, manifest: &Path) -> bool {
    const MAX_MANIFEST_BYTES: u64 = 16 * 1024;
    const MAX_BLOBS: usize = 64;
    let Ok(manifest_meta) = std::fs::symlink_metadata(manifest) else {
        return false;
    };
    if !manifest_meta.is_file()
        || manifest_meta.file_type().is_symlink()
        || manifest_meta.len() == 0
        || manifest_meta.len() > MAX_MANIFEST_BYTES
    {
        return false;
    }
    let Ok(bytes) = std::fs::read(manifest) else {
        return false;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return false;
    };
    let Some(config) = value.get("config") else {
        return false;
    };
    let Some(layers) = value.get("layers").and_then(serde_json::Value::as_array) else {
        return false;
    };
    if layers.is_empty() || layers.len() > MAX_BLOBS {
        return false;
    }
    std::iter::once(config).chain(layers).all(|item| {
        let Some(digest) = item.get("digest").and_then(serde_json::Value::as_str) else {
            return false;
        };
        let Some(hex) = digest.strip_prefix("sha256:") else {
            return false;
        };
        if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return false;
        }
        let Some(size) = item.get("size").and_then(serde_json::Value::as_u64) else {
            return false;
        };
        let path = model_root.join("blobs").join(format!("sha256-{hex}"));
        std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == size)
    })
}

const MAX_LOCAL_MODELS: usize = 128;

fn friendly_model_name(raw: &str) -> String {
    match raw {
        "flux2-klein-4b-4bit" => "FLUX.2 Klein 4B (MLX)".into(),
        "ltx-video-2b-0.9.5" => "LTX-Video 2B".into(),
        "t5-v1_1-xxl-bf16-from-kontext" => "T5 XXL · Kontext".into(),
        "rife-metal-0.1.8" => "RIFE Metal 4.25".into(),
        "sdxl-inpaint-0.1-fp16" => "SDXL Inpainting".into(),
        "sd15-lineart-pilot" => "SD 1.5 Line Art".into(),
        "wan2.1-vace-1.3b-pilot" => "Wan 2.1 VACE 1.3B".into(),
        "ollama-storyboard" => "Ollama Storyboard".into(),
        other => other.replace(['-', '_'], " "),
    }
}

fn discover_local_store_at(root: &Path) -> LocalStore {
    let root = root.to_path_buf();
    if root.as_os_str().is_empty() {
        return LocalStore {
            root,
            status: "Choose a Standalone library folder",
            models: Vec::new(),
            truncated: false,
        };
    }
    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(_) => {
            let exists = std::fs::symlink_metadata(&root).is_ok();
            return LocalStore {
                root,
                status: if exists {
                    "Store inaccessible"
                } else {
                    "Store not found"
                },
                models: Vec::new(),
                truncated: false,
            };
        }
    };
    drop(entries);

    // Library folders may be organized around managed models, CEP imports, or
    // an app-support export. Scan those known model containers rather than
    // presenting cache/runtime containers as if they were model packages.
    let known_layouts = ["models", "cep-shared-models", "app-support-models"];
    let mut scan_roots: Vec<PathBuf> = known_layouts
        .iter()
        .map(|name| root.join(name))
        .filter(|path| {
            std::fs::symlink_metadata(path)
                .is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink())
        })
        .collect();
    let hf_leaf = root.join("huggingface/hub");
    let imported_hf_cache = root.join("cache/imported-huggingface-hub");
    let imported_torch_checkpoints = root.join("cache/imported-torch-hub/checkpoints");
    let cache_roots = [hf_leaf, imported_hf_cache.clone()]
        .into_iter()
        .filter(|path| is_real_directory(path))
        .collect::<Vec<_>>();
    let has_torch_checkpoints = is_real_directory(&imported_torch_checkpoints);
    let reserved_containers = ["cache", "runtime", "assets", "huggingface"]
        .iter()
        .any(|name| is_real_directory(&root.join(name)));
    let has_known_layout = !scan_roots.is_empty()
        || !cache_roots.is_empty()
        || has_torch_checkpoints
        || reserved_containers;
    if !has_known_layout {
        scan_roots.push(root.clone());
    }
    let mut models = Vec::new();
    let mut examined = 0;
    let mut truncated = false;
    for scan_root in scan_roots {
        if examined >= MAX_LOCAL_MODELS {
            truncated = true;
            break;
        }
        let Ok(entries) = std::fs::read_dir(&scan_root) else {
            continue;
        };
        for entry in entries {
            if examined >= MAX_LOCAL_MODELS {
                truncated = true;
                break;
            }
            examined += 1;
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == ".DS_Store" {
                continue;
            }
            let (status, resolved_path) = if file_type.is_symlink() {
                match std::fs::metadata(&path) {
                    Ok(metadata) if metadata.is_dir() => (
                        "Detected · not configured in Standalone",
                        std::fs::canonicalize(&path).ok(),
                    ),
                    Ok(_) => continue,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        ("Broken symlink", std::fs::read_link(&path).ok())
                    }
                    Err(_) => (
                        "Symlink target inaccessible",
                        std::fs::read_link(&path).ok(),
                    ),
                }
            } else if file_type.is_dir() {
                ("Detected · not configured in Standalone", None)
            } else {
                continue;
            };
            models.push(LocalModel {
                name: friendly_model_name(&name),
                status,
                path,
                resolved_path,
            });
        }
    }
    for cache_root in cache_roots {
        scan_huggingface_cache(&cache_root, &mut models, &mut examined, &mut truncated);
    }
    if has_torch_checkpoints {
        scan_torch_checkpoints(
            &imported_torch_checkpoints,
            &mut models,
            &mut examined,
            &mut truncated,
        );
    }
    models.sort_by_key(|model| model.name.to_lowercase());
    LocalStore {
        root,
        status: "Store scanned · adapter status not implied",
        models,
        truncated,
    }
}

fn is_real_directory(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink())
}

fn scan_huggingface_cache(
    cache_root: &Path,
    models: &mut Vec<LocalModel>,
    examined: &mut usize,
    truncated: &mut bool,
) {
    let Ok(repositories) = std::fs::read_dir(cache_root) else {
        return;
    };
    for repository in repositories {
        if *examined >= MAX_LOCAL_MODELS {
            *truncated = true;
            break;
        }
        *examined += 1;
        let Ok(repository) = repository else { continue };
        let repository_path = repository.path();
        if !repository.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }

        // Inspect immediate blob metadata only. Empty cache refs and empty
        // repository placeholders are omitted; weight contents are never read.
        let Ok(blobs) = std::fs::read_dir(repository_path.join("blobs")) else {
            continue;
        };
        let mut has_payload = false;
        for blob in blobs {
            if *examined >= MAX_LOCAL_MODELS {
                *truncated = true;
                break;
            }
            *examined += 1;
            let Ok(blob) = blob else { continue };
            if std::fs::symlink_metadata(blob.path())
                .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
            {
                has_payload = true;
            }
        }
        if has_payload {
            let raw_name = repository.file_name().to_string_lossy().into_owned();
            let name = raw_name
                .strip_prefix("models--")
                .unwrap_or(&raw_name)
                .replace("--", "/");
            models.push(LocalModel {
                name: friendly_model_name(&name),
                status: "Cached weight files detected · not configured in Standalone",
                path: repository_path,
                resolved_path: None,
            });
        }
        if *truncated {
            break;
        }
    }
}

fn scan_torch_checkpoints(
    checkpoint_root: &Path,
    models: &mut Vec<LocalModel>,
    examined: &mut usize,
    truncated: &mut bool,
) {
    let Ok(checkpoints) = std::fs::read_dir(checkpoint_root) else {
        return;
    };
    for checkpoint in checkpoints {
        if *examined >= MAX_LOCAL_MODELS {
            *truncated = true;
            break;
        }
        *examined += 1;
        let Ok(checkpoint) = checkpoint else { continue };
        let path = checkpoint.path();
        if std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() > 0) {
            models.push(LocalModel {
                name: friendly_model_name(&checkpoint.file_name().to_string_lossy()),
                status: "Cached weight file detected · not configured in Standalone",
                path,
                resolved_path: None,
            });
        }
    }
}

pub(super) fn pilot_root(configured_root: Option<PathBuf>) -> PathBuf {
    configured_root.unwrap_or_else(|| {
        if cfg!(target_os = "windows") {
            std::env::var_os("LOCALAPPDATA")
                .map(|p| PathBuf::from(p).join("AetherFlow/Models"))
                .unwrap_or_default()
        } else {
            PathBuf::from(PILOT_ROOT)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn windows_ollama_discovery_uses_exe_paths_without_launching() {
        let (project, _, store) = fixture();
        let local = store.join("Local AppData");
        let programs = store.join("Program Files");
        let path = store.join("Tools");
        put(&path, "ollama.exe");
        assert_eq!(
            find_ollama_at(
                HostPlatform::Windows,
                Some(&local),
                Some(&programs),
                std::slice::from_ref(&path)
            ),
            path.join("ollama.exe")
        );
        put(&local, "Programs/Ollama/ollama.exe");
        assert_eq!(
            find_ollama_at(
                HostPlatform::Windows,
                Some(&local),
                Some(&programs),
                &[path]
            ),
            local.join("Programs/Ollama/ollama.exe")
        );
        assert_eq!(
            find_ollama_at(HostPlatform::Windows, None, None, &[]),
            PathBuf::from("ollama.exe")
        );
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
    }

    #[test]
    fn windows_files_never_enable_the_macos_storyboard_consumer() {
        let (project, pilot, store) = fixture();
        put(&project, ".tooling/generation/venv/Scripts/python.exe");
        for name in [
            "storyboard_workflow.py",
            "storyboard_prompt.py",
            "storyboard_flux.py",
        ] {
            put(&project, &format!("tools/generation/{name}"));
        }
        std::fs::create_dir_all(pilot.join("pilots/sugi-nawa")).unwrap();
        let ollama = store.join("Programs/Ollama/ollama.exe");
        put(&store, "Programs/Ollama/ollama.exe");
        let models = store.join("external-ollama-models");
        let digest = "a".repeat(64);
        put(&models, &format!("blobs/sha256-{digest}"));
        let manifest = models.join("manifests/registry.ollama.ai/library/qwen2.5-coder/7b");
        std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        std::fs::write(&manifest, serde_json::to_vec(&serde_json::json!({"config":{"digest":format!("sha256:{digest}"),"size":8},"layers":[{"digest":format!("sha256:{digest}"),"size":8}]})).unwrap()).unwrap();
        for file in FLUX_FILES {
            put(&family_root(&pilot, "flux2-klein-4b-4bit"), file);
        }
        let catalog = discover_for_platform(
            &project,
            &pilot,
            &store,
            &ollama,
            HostPlatform::Windows,
            Some(&models),
        );
        assert_eq!(catalog.planner_model.status, ProbeStatus::FilesDetected);
        assert!(!catalog.storyboard_open_available);
        assert_eq!(catalog.flux.status, ProbeStatus::FilesDetected);
        assert!(catalog.planner_model.details.contains(&models));
        assert!(catalog
            .planner_workflow
            .details
            .iter()
            .any(|p| p.ends_with("Scripts/python.exe")));
        assert!(catalog
            .additional_families
            .iter()
            .any(|r| r.name.starts_with("Qwen3")));
        assert!(catalog
            .additional_families
            .iter()
            .all(|r| r.status != ProbeStatus::AdapterWired));
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
    }

    fn put(root: &Path, relative: &str) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"sentinel").unwrap();
    }

    fn fixture() -> (PathBuf, PathBuf, PathBuf) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let base = std::env::temp_dir().join(format!(
            "afs-runtime-catalog-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let project = base.join("project");
        let pilot = base.join("pilot");
        let store = base.join("models");
        (project, pilot, store)
    }

    #[test]
    fn missing_and_incomplete_paths_are_distinguished() {
        let (project, pilot, store) = fixture();
        let catalog = discover_at(&project, &pilot, &store);
        assert_eq!(catalog.flux.status, ProbeStatus::Unavailable);
        std::fs::create_dir_all(pilot.join("models/flux2-klein-4b-4bit")).unwrap();
        let catalog = discover_at(&project, &pilot, &store);
        assert_eq!(catalog.flux.status, ProbeStatus::FilesIncomplete);
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
    }

    #[test]
    fn bounded_sentinels_report_detected_files_without_claiming_inference() {
        let (project, pilot, store) = fixture();
        let flux = pilot.join("models/flux2-klein-4b-4bit");
        for file in FLUX_FILES {
            put(&flux, file);
        }
        let catalog = discover_at(&project, &pilot, &store);
        assert_eq!(catalog.flux.status, ProbeStatus::FilesDetected);
        assert!(catalog.flux.status.label().contains("load unverified"));
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
    }

    #[test]
    fn adapters_require_expected_local_workflow_files() {
        let (project, pilot, store) = fixture();
        for file in FLUX_FILES {
            put(&pilot.join("models/flux2-klein-4b-4bit"), file);
        }
        let runtime = pilot.join("runtime/flux2-klein-4b/bin/python");
        std::fs::create_dir_all(runtime.parent().unwrap()).unwrap();
        std::fs::write(&runtime, b"interpreter sentinel").unwrap();
        let scripts = project.join("tools/generation");
        for script in ["storyboard_workflow.py", "storyboard_flux.py"] {
            put(&scripts, script);
        }
        let python = project.join(".tooling/generation/venv/bin/python");
        std::fs::create_dir_all(python.parent().unwrap()).unwrap();
        std::fs::write(python, b"interpreter sentinel").unwrap();
        std::fs::create_dir_all(pilot.join("pilots/sugi-nawa")).unwrap();
        let catalog = discover_at(&project, &pilot, &store);
        assert_eq!(
            catalog.planner_workflow.status,
            ProbeStatus::WorkflowPresent
        );
        assert_eq!(catalog.flux.status, ProbeStatus::AdapterWired);
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
    }

    #[test]
    fn qwen_adapter_requires_workflow_ollama_and_all_manifest_blobs() {
        let (project, pilot, store) = fixture();
        let scripts = project.join("tools/generation");
        for script in ["storyboard_workflow.py", "storyboard_prompt.py"] {
            put(&scripts, script);
        }
        let python = project.join(".tooling/generation/venv/bin/python");
        std::fs::create_dir_all(python.parent().unwrap()).unwrap();
        std::fs::write(&python, b"python").unwrap();
        std::fs::create_dir_all(pilot.join("pilots/sugi-nawa")).unwrap();
        let ollama = store.join("ollama");
        std::fs::create_dir_all(ollama.parent().unwrap()).unwrap();
        std::fs::write(&ollama, b"ollama").unwrap();

        let qwen = pilot.join("models/ollama-storyboard");
        let manifest = qwen.join("manifests/registry.ollama.ai/library/qwen2.5-coder/7b");
        let config_hex = "a".repeat(64);
        let layer_hex = "b".repeat(64);
        for hex in [&config_hex, &layer_hex] {
            let blob = qwen.join("blobs").join(format!("sha256-{hex}"));
            std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
            std::fs::write(blob, b"blob").unwrap();
        }
        let content = serde_json::json!({
            "config": {"digest": format!("sha256:{config_hex}"), "size": 4},
            "layers": [{"digest": format!("sha256:{layer_hex}"), "size": 4}]
        });
        std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        std::fs::write(&manifest, serde_json::to_vec(&content).unwrap()).unwrap();

        let catalog = discover_at(&project, &pilot, &store);
        assert_eq!(catalog.planner_model.status, ProbeStatus::AdapterWired);
        assert!(catalog
            .planner_model
            .status
            .label()
            .contains("inference unverified"));
        std::fs::remove_file(qwen.join("blobs").join(format!("sha256-{layer_hex}"))).unwrap();
        let catalog = discover_at(&project, &pilot, &store);
        assert_eq!(catalog.planner_model.status, ProbeStatus::FilesIncomplete);
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
    }

    #[test]
    fn shared_store_scan_is_top_level_capped_and_filters_metadata() {
        let (project, pilot, store) = fixture();
        std::fs::create_dir_all(&store).unwrap();
        for index in 0..140 {
            std::fs::create_dir(store.join(format!("model-{index:03}"))).unwrap();
        }
        std::fs::write(store.join(".DS_Store"), b"metadata").unwrap();
        let result = discover_local_store_at(&store);
        assert!(result.models.len() <= MAX_LOCAL_MODELS);
        assert!(result.truncated);
        assert!(result
            .models
            .iter()
            .all(|model| !model.name.contains("DS Store")));
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
        let _ = pilot;
    }

    #[test]
    fn shared_store_non_directory_root_is_reported_inaccessible() {
        let (project, pilot, store) = fixture();
        std::fs::create_dir_all(store.parent().unwrap()).unwrap();
        std::fs::write(&store, b"not a directory").unwrap();
        let result = discover_local_store_at(&store);
        assert_eq!(result.status, "Store inaccessible");
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
        let _ = pilot;
    }

    #[test]
    fn explicit_models_root_drives_the_local_store_catalog() {
        let (project, pilot, store) = fixture();
        let selected_root = store.parent().unwrap().join("selected-models");
        std::fs::create_dir_all(selected_root.join("Local Model A")).unwrap();
        let catalog = discover_at(&project, &pilot, &selected_root);
        assert_eq!(catalog.local_store.root, selected_root);
        assert!(catalog
            .local_store
            .models
            .iter()
            .any(|model| model.name == "Local Model A"));
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
    }

    #[test]
    fn common_library_scan_reads_known_model_containers_with_one_global_cap() {
        let (project, pilot, store) = fixture();
        std::fs::create_dir_all(store.join("models")).unwrap();
        std::fs::create_dir_all(store.join("cep-shared-models")).unwrap();
        std::fs::create_dir_all(store.join("app-support-models")).unwrap();
        std::fs::create_dir_all(store.join("cache")).unwrap();
        std::fs::create_dir_all(store.join("runtime")).unwrap();
        std::fs::create_dir_all(store.join("assets")).unwrap();
        std::fs::create_dir(store.join("models/FLUX-package")).unwrap();
        std::fs::create_dir(store.join("cep-shared-models/Caption-package")).unwrap();
        std::fs::create_dir(store.join("app-support-models/SAM-package")).unwrap();
        let result = discover_local_store_at(&store);
        let names = result
            .models
            .iter()
            .map(|model| model.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names.len(), 3);
        assert!(names.contains(&"FLUX package"));
        assert!(names.contains(&"Caption package"));
        assert!(names.contains(&"SAM package"));
        assert!(names.iter().all(|name| {
            !["models", "cache", "runtime", "assets", "cep shared models"].contains(name)
        }));

        for index in 0..90 {
            std::fs::create_dir(store.join(format!("models/model-{index:03}"))).unwrap();
            std::fs::create_dir(store.join(format!("cep-shared-models/extra-{index:03}"))).unwrap();
        }
        let capped = discover_local_store_at(&store);
        assert_eq!(capped.models.len(), MAX_LOCAL_MODELS);
        assert!(
            capped.truncated,
            "the cap applies across all known containers"
        );
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
        let _ = pilot;
    }

    #[test]
    fn imported_cache_rows_require_nonempty_payload_metadata() {
        let (project, pilot, store) = fixture();
        let hf = store.join("cache/imported-huggingface-hub");
        for index in 0..29 {
            let repository = hf.join(format!("models--fixture--repo-{index:02}"));
            std::fs::create_dir_all(repository.join("refs")).unwrap();
            std::fs::write(repository.join("refs/main"), b"").unwrap();
            if index < 2 {
                std::fs::create_dir_all(repository.join("blobs")).unwrap();
                std::fs::write(repository.join("blobs/payload"), b"weights").unwrap();
            }
        }
        let checkpoints = store.join("cache/imported-torch-hub/checkpoints");
        std::fs::create_dir_all(&checkpoints).unwrap();
        for name in ["resnet50.pth", "vgg16.pth", "densenet.pth"] {
            std::fs::write(checkpoints.join(name), b"weights").unwrap();
        }

        let catalog = discover_local_store_at(&store);
        assert_eq!(catalog.models.len(), 5);
        assert_eq!(
            catalog
                .models
                .iter()
                .filter(|model| model.status.contains("Cached weight"))
                .count(),
            5
        );
        assert!(catalog
            .models
            .iter()
            .all(|model| { !model.status.contains("Ready") && !model.name.contains("cache") }));
        assert!(catalog
            .models
            .iter()
            .any(|model| model.name == "resnet50.pth"));
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
        let _ = pilot;
    }

    #[test]
    fn configured_common_root_takes_precedence_for_pilot_paths() {
        let configured = PathBuf::from("/Volumes/FrameFusion_C/Standalone-Library");
        assert_eq!(pilot_root(Some(configured.clone())), configured);
        if cfg!(target_os = "windows") {
            assert_ne!(pilot_root(None), PathBuf::from(PILOT_ROOT));
        } else {
            assert_eq!(pilot_root(None), PathBuf::from(PILOT_ROOT));
        }
    }

    #[test]
    fn absent_selected_root_never_scans_the_current_directory() {
        let result = discover_local_store_at(Path::new(""));
        assert!(result.root.as_os_str().is_empty());
        assert_eq!(result.status, "Choose a Standalone library folder");
        assert!(result.models.is_empty());
        assert!(!result.truncated);
    }

    #[cfg(unix)]
    #[test]
    fn shared_store_resolves_directory_symlinks_and_labels_broken_links() {
        use std::os::unix::fs::symlink;
        let (project, pilot, store) = fixture();
        let target = store.parent().unwrap().join("outside-model");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::create_dir_all(&store).unwrap();
        symlink(&target, store.join("linked-model")).unwrap();
        symlink(store.join("missing-target"), store.join("broken-model")).unwrap();
        let result = discover_local_store_at(&store);
        let linked = result
            .models
            .iter()
            .find(|row| row.name == "linked model")
            .unwrap();
        assert_eq!(linked.status, "Detected · not configured in Standalone");
        let resolved_target = target.canonicalize().unwrap();
        assert_eq!(
            linked.resolved_path.as_deref(),
            Some(resolved_target.as_path())
        );
        assert!(result
            .models
            .iter()
            .any(|row| row.status == "Broken symlink"));
        let _ = std::fs::remove_dir_all(project.parent().unwrap());
        let _ = pilot;
    }
}
