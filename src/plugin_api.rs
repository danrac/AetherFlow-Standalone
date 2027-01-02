//! Versioned effect-plugin metadata and startup registry.
//!
//! Scanning manifests is metadata-only: loading a project or package never
//! executes plugin code. The version-one worker adapter is invoked explicitly
//! by a host caller; the manifest contract is shared by Studio, renderer
//! adapters, and future long-running analysis workers.
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    thread,
    time::Duration,
};

pub const API_VERSION: u32 = 1;
pub const MANIFEST_FILE: &str = "aetherflow-effect.json";
pub const GPU_EFFECT_KIND: &str = "gpu.compute.wgsl.v1";
pub const GPU_PARTICLE_RENDER_KIND: &str = "gpu.render.particles.v1";
pub const GPU_EFFECT_ABI: &str = "rgba32f-effect.v1";
pub const GPU_PARTICLE_ABI: &str = "rgba32f-particles.v1";
pub const GPU_PARTICLE_PIXEL_CENTER_CLIP_CAPABILITY: &str = "particle-pixel-center-clip.v1";
pub const MAX_GPU_SHADER_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuEffectWorkerStats {
    /// Process spawn operations that returned a live worker handle.
    pub successful_starts: u64,
    /// Worker frame requests that returned a complete image response.
    pub successful_requests: u64,
}

#[cfg(test)]
static EXTERNAL_RUNTIME_TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) fn external_runtime_test_guard() -> std::sync::MutexGuard<'static, ()> {
    EXTERNAL_RUNTIME_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

static CPU_EFFECT_WORKER_STARTS: AtomicU64 = AtomicU64::new(0);
static CPU_EFFECT_WORKER_REQUESTS: AtomicU64 = AtomicU64::new(0);

pub fn cpu_effect_worker_stats() -> CpuEffectWorkerStats {
    CpuEffectWorkerStats {
        successful_starts: CPU_EFFECT_WORKER_STARTS.load(Ordering::Relaxed),
        successful_requests: CPU_EFFECT_WORKER_REQUESTS.load(Ordering::Relaxed),
    }
}

pub fn reset_cpu_effect_worker_stats() {
    CPU_EFFECT_WORKER_STARTS.store(0, Ordering::Relaxed);
    CPU_EFFECT_WORKER_REQUESTS.store(0, Ordering::Relaxed);
}
pub const BUILTIN_COLOR_GAIN_ID: &str = "studio.aetherflow.color-gain";
pub const BUILTIN_INVERT_ID: &str = "studio.aetherflow.invert";
pub const BUILTIN_EXPOSURE_ID: &str = "studio.aetherflow.exposure";
pub const BUILTIN_GRAYSCALE_ID: &str = "studio.aetherflow.grayscale";
pub const BUILTIN_CONTRAST_ID: &str = "studio.aetherflow.contrast";
pub const BUILTIN_SATURATION_ID: &str = "studio.aetherflow.saturation";
pub const BUILTIN_HUE_ID: &str = "studio.aetherflow.hue";
pub const BUILTIN_LEVELS_ID: &str = "studio.aetherflow.levels";
pub const BUILTIN_HUE_SATURATION_ID: &str = "studio.aetherflow.hue-saturation";
pub const BUILTIN_TINT_ID: &str = "studio.aetherflow.tint";
pub const BUILTIN_CURVES_ID: &str = "studio.aetherflow.curves";
pub const BUILTIN_ROTO_BRUSH_ID: &str = "com.aetherflow.builtin.roto-brush";
pub const BUILTIN_DIRECTIONAL_BLUR_ID: &str = "com.aetherflow.builtin.directional-blur";
pub const BUILTIN_DROP_SHADOW_ID: &str = "com.aetherflow.builtin.drop-shadow";
pub const PLUGIN_SANDBOX_POLICY_RESOURCE: &str = "plugin-execution-policy";
pub const SANDBOX_HELPER_APP_NAME: &str = "AetherFlowPluginSandbox.app";

/// Immutable process-wide policy selected at Studio startup. The legacy mode
/// deliberately remains available for development bundles without the
/// separately signed macOS helper; it is not OS confinement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginExecutionPolicy {
    LegacyUnrestricted,
    MacOsSandboxRequired,
}

static PLUGIN_EXECUTION_POLICY: OnceLock<PluginExecutionPolicy> = OnceLock::new();

/// Initialize the execution policy exactly once, before Studio configures its
/// plugin registry. Changing it requires a process restart so persistent
/// workers and their caches cannot outlive a policy transition.
pub fn initialize_plugin_execution_policy(
    policy: PluginExecutionPolicy,
) -> Result<(), RegistryError> {
    if let Some(existing) = PLUGIN_EXECUTION_POLICY.get() {
        return if *existing == policy {
            Ok(())
        } else {
            Err(RegistryError::Worker(
                "plug-in execution policy is immutable until restart".into(),
            ))
        };
    }
    match PLUGIN_EXECUTION_POLICY.set(policy) {
        Ok(()) => Ok(()),
        Err(_) if PLUGIN_EXECUTION_POLICY.get() == Some(&policy) => Ok(()),
        Err(_) => Err(RegistryError::Worker(
            "plug-in execution policy is immutable until restart".into(),
        )),
    }
}

pub fn plugin_execution_policy() -> PluginExecutionPolicy {
    PLUGIN_EXECUTION_POLICY
        .get()
        .copied()
        .unwrap_or(PluginExecutionPolicy::LegacyUnrestricted)
}

fn freeze_plugin_execution_policy() -> PluginExecutionPolicy {
    *PLUGIN_EXECUTION_POLICY.get_or_init(|| PluginExecutionPolicy::LegacyUnrestricted)
}

pub fn plugin_execution_policy_label() -> &'static str {
    match plugin_execution_policy() {
        PluginExecutionPolicy::LegacyUnrestricted => "Legacy plug-ins: no OS sandbox",
        PluginExecutionPolicy::MacOsSandboxRequired => "Plug-ins: macOS App Sandbox required",
    }
}

/// Parse the explicit launch switch and signed bundle policy marker. A strict
/// packaged policy cannot be downgraded by a command-line argument.
pub fn requested_plugin_execution_policy(
    args: &[std::ffi::OsString],
    packaged_required: bool,
) -> Result<PluginExecutionPolicy, RegistryError> {
    let mut explicit = None;
    for arg in args {
        let requested = match arg.to_str() {
            Some("--plugin-sandbox=required") => Some(PluginExecutionPolicy::MacOsSandboxRequired),
            Some("--plugin-sandbox=legacy") if !packaged_required => {
                Some(PluginExecutionPolicy::LegacyUnrestricted)
            }
            Some("--plugin-sandbox=legacy") => continue,
            Some(value) if value.starts_with("--plugin-sandbox=") => {
                return Err(RegistryError::Worker(
                    "unknown --plugin-sandbox policy; use required or legacy".into(),
                ));
            }
            _ => None,
        };
        if let Some(requested) = requested {
            if explicit.is_some_and(|previous| previous != requested) {
                return Err(RegistryError::Worker(
                    "conflicting plug-in sandbox policies were requested".into(),
                ));
            }
            explicit = Some(requested);
        }
    }
    Ok(if packaged_required {
        PluginExecutionPolicy::MacOsSandboxRequired
    } else {
        explicit.unwrap_or(PluginExecutionPolicy::LegacyUnrestricted)
    })
}

pub fn packaged_plugin_policy_required(executable: &Path) -> Result<bool, RegistryError> {
    let contents = executable.parent().and_then(Path::parent).ok_or_else(|| {
        RegistryError::Worker("Studio executable is outside its app bundle".into())
    })?;
    let marker = contents
        .join("Resources")
        .join(PLUGIN_SANDBOX_POLICY_RESOURCE);
    let policy = match fs::read_to_string(marker) {
        Ok(policy) => policy,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => {
            return Err(RegistryError::Worker(
                "could not read the packaged plug-in execution policy".into(),
            ));
        }
    };
    match policy.trim() {
        "macos-app-sandbox-required" => Ok(true),
        _ => Err(RegistryError::Worker(
            "unknown packaged plug-in execution policy".into(),
        )),
    }
}

/// Select and freeze the executable's packaged plug-in policy before any
/// process entrypoint configures the registry or reads user preferences.
pub fn initialize_plugin_execution_policy_for_process(
    args: &[std::ffi::OsString],
) -> Result<PluginExecutionPolicy, RegistryError> {
    let executable = std::env::current_exe().map_err(|error| {
        RegistryError::Worker(format!(
            "could not locate executable for plug-in policy: {error}"
        ))
    })?;
    let packaged_required = packaged_plugin_policy_required(&executable)?;
    let policy = requested_plugin_execution_policy(args, packaged_required)?;
    initialize_plugin_execution_policy(policy)?;
    Ok(policy)
}
const MIGRATED_LEGACY_IDS: &[&str] = &[
    "exposure",
    "grayscale",
    "contrast",
    "saturation",
    "hue",
    "tint",
    "curves",
];

/// External worker IDs that can replace a legacy project effect without
/// changing the serialized effect kind. The legacy host path remains the
/// fallback until the worker is explicitly trusted.
pub fn external_replacement_for_legacy_effect(id: &str) -> Option<&'static str> {
    match id {
        // Color plugins use namespaced IDs for new projects. Existing projects
        // keep their short legacy IDs, but can opt into the same external
        // implementation without rewriting their serialized document.
        "invert" => Some(BUILTIN_INVERT_ID),
        "exposure" => Some(BUILTIN_EXPOSURE_ID),
        "grayscale" => Some(BUILTIN_GRAYSCALE_ID),
        "contrast" => Some(BUILTIN_CONTRAST_ID),
        "saturation" => Some(BUILTIN_SATURATION_ID),
        "hue" => Some(BUILTIN_HUE_ID),
        "tint" => Some(BUILTIN_TINT_ID),
        "curves" => Some(BUILTIN_CURVES_ID),
        "blur" => Some("com.aetherflow.builtin.blur"),
        "glow" => Some("com.aetherflow.builtin.glow"),
        "gradient" => Some("com.aetherflow.builtin.gradient"),
        "turbulence_noise" => Some("com.aetherflow.builtin.turbulence-noise"),
        "voronoi" => Some("com.aetherflow.builtin.voronoi-noise"),
        "particles" => Some("com.aetherflow.builtin.particles"),
        "wave" => Some("com.aetherflow.builtin.wave-distort"),
        "turbulence_distort" => Some("com.aetherflow.builtin.turbulence-distort"),
        "fractal_distort" => Some("com.aetherflow.builtin.fractal-distort"),
        "chroma_key" => Some("com.aetherflow.builtin.chroma-key"),
        "luma_key" => Some("com.aetherflow.builtin.luma-key"),
        _ => None,
    }
}

pub fn external_replacement_is_enabled_for_legacy_effect(id: &str) -> bool {
    let Some(replacement) = external_replacement_for_legacy_effect(id) else {
        return false;
    };
    external_runtime()
        .lock()
        .is_ok_and(|runtime| runtime.enabled.contains(replacement))
}

pub fn has_bundled_legacy_adapter(id: &str) -> bool {
    MIGRATED_LEGACY_IDS.contains(&id)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EffectPluginManifest {
    pub api_version: u32,
    /// Reverse-DNS identifier. Project files store this value, never a display name.
    pub id: String,
    /// Plugin package version, independent of the API version.
    pub version: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub inputs: Vec<PortSchema>,
    pub outputs: Vec<PortSchema>,
    pub parameters: Vec<ParameterSchema>,
    pub preconditions: Vec<String>,
    pub side_effects: Vec<String>,
    pub permissions: Vec<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub undo_behavior: String,
    pub implementation: ImplementationDescriptor,
    /// Declarative GPU compute entry point. Bindings and dispatch policy stay
    /// host-owned; this package supplies only bounded WGSL and its entry name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<GpuEffectDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GpuEffectDescriptor {
    pub shader_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_point: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workgroup_size: Option<[u32; 3]>,
    pub abi: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertex_entry_point: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fragment_entry_point: Option<String>,
}

impl GpuEffectDescriptor {
    /// The fixed-order compute passes. Older single-pass manifests omit this
    /// field and use `entryPoint` as their only pass.
    pub fn pass_entry_points(&self) -> Vec<&str> {
        if self.passes.is_empty() {
            self.entry_point.as_deref().into_iter().collect()
        } else {
            self.passes.iter().map(String::as_str).collect()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PortSchema {
    pub id: String,
    pub value_type: String,
    pub description: String,
    pub units: String,
    pub coordinate_space: String,
    pub time_domain: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ParameterSchema {
    pub id: String,
    pub name: String,
    pub value_type: String,
    pub description: String,
    pub units: String,
    pub default: serde_json::Value,
    pub minimum: Option<serde_json::Value>,
    pub maximum: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ImplementationDescriptor {
    /// Versioned binary stdio protocol. The worker is run only when the host
    /// explicitly invokes it; scanning a package never starts this command.
    pub kind: String,
    pub version: u32,
    /// Executable name or absolute path. No shell is involved.
    pub command: String,
    /// Static arguments; relative file arguments resolve inside the package.
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkerRequest {
    pub width: u32,
    pub height: u32,
    pub time_num: i64,
    pub time_den: i64,
    /// True when scene-linear values above 1.0 must be preserved.
    pub hdr: bool,
    pub params: BTreeMap<String, f64>,
    pub pixels: Vec<[f32; 4]>,
    /// Optional host-resolved particle positions (Curve emitters, frozen bake,
    /// or v2 birth snapshots). They are appended as a bounded binary tail after RGBA;
    /// project paths and animation tracks never cross the worker boundary.
    pub baked_particle_positions: Option<Vec<[f64; 2]>>,
    /// Optional, host-resolved premultiplied linear sprite image. Raw paths and
    /// asset identifiers stay on the host side.
    pub particle_sprite: Option<WorkerSprite>,
    /// Host-resolved precomposition frames and per-particle frame choices.
    /// `baked_particle_positions` must be present and aligned with indices.
    pub particle_sprite_atlas: Option<WorkerSpriteAtlas>,
    /// Host-derived stable appearance values aligned with particle positions.
    pub particle_appearance: Option<Vec<crate::document::ParticleAppearanceSample>>,
    /// New six-float resolved values are sent only for explicit over-life
    /// effects and require `particle-over-life-input.v1`.
    pub particle_over_life_appearance:
        Option<Vec<crate::document::ParticleResolvedAppearanceSample>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkerSprite {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[f32; 4]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkerSpriteAtlas {
    pub frames: Vec<WorkerSprite>,
    pub particle_positions: Vec<[f64; 2]>,
    pub particle_frame_indices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerFailure {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WorkerResult {
    Image(Vec<[f32; 4]>),
    Error(WorkerFailure),
}

const MAX_WORKER_HEADER_BYTES: usize = 1024 * 1024;
// Bound both input and output buffers for an external image worker to 64 MiB.
const MAX_WORKER_PIXELS: usize = 4 * 1024 * 1024;
const MAX_WORKER_IMAGE_BYTES: usize = MAX_WORKER_PIXELS * 16;
const WORKER_RESPONSE_CHUNK_BYTES: usize = 64 * 1024;
const MAX_BAKED_PARTICLE_POSITIONS: usize = 100_000;
const MAX_PARTICLE_APPEARANCE_BYTES: usize = MAX_BAKED_PARTICLE_POSITIONS * 20;
const MAX_PARTICLE_OVER_LIFE_BYTES: usize = MAX_BAKED_PARTICLE_POSITIONS * 24;
const MAX_PARTICLE_SPRITE_PIXELS: usize = 1024 * 1024;
const MAX_PARTICLE_SPRITE_FRAMES: usize = 64;
const DEFAULT_WORKER_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_WORKER_ARGS: usize = 32;
const MAX_WORKER_ARGUMENT_BYTES: usize = 4096;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkerHeader<'a> {
    protocol: &'static str,
    width: u32,
    height: u32,
    time_num: i64,
    time_den: i64,
    hdr: bool,
    params: &'a BTreeMap<String, f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    baked_particle_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    particle_sprite: Option<WorkerSpriteHeader>,
    #[serde(skip_serializing_if = "Option::is_none")]
    particle_sprite_atlas: Option<WorkerSpriteAtlasHeader>,
    #[serde(skip_serializing_if = "Option::is_none")]
    particle_appearance_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    particle_over_life_appearance_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    particle_over_life_appearance_version: Option<u8>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkerSpriteHeader {
    width: u32,
    height: u32,
    pixel_count: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkerSpriteAtlasHeader {
    width: u32,
    height: u32,
    frame_count: u32,
    total_pixel_count: u32,
    particle_index_count: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct WorkerResponseHeader {
    protocol: String,
    ok: bool,
    #[serde(default)]
    error: Option<WorkerFailure>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RegisteredPlugin {
    pub manifest_path: PathBuf,
    pub manifest: EffectPluginManifest,
}

#[derive(Debug, Clone)]
struct SandboxBundlePaths {
    app: PathBuf,
    helper: PathBuf,
    python: PathBuf,
    resources: PathBuf,
}

fn sandbox_bundle_paths_from_executable(
    executable: &Path,
) -> Result<SandboxBundlePaths, RegistryError> {
    let contents = executable.parent().and_then(Path::parent).ok_or_else(|| {
        RegistryError::Worker("Studio executable is outside its app bundle".into())
    })?;
    let app = contents.join("Helpers").join(SANDBOX_HELPER_APP_NAME);
    let helper_contents = app.join("Contents");
    Ok(SandboxBundlePaths {
        helper: helper_contents.join("MacOS/afs-plugin-sandbox"),
        python: helper_contents.join(
            "Frameworks/Python.framework/Versions/3.14/Resources/Python.app/Contents/MacOS/Python",
        ),
        resources: helper_contents.join("Resources"),
        app,
    })
}

// A fresh frozen GPU helper contains thousands of sealed runtime files; cold
// disk verification can exceed five seconds. Keep a finite launch bound while
// allowing the first verification after installation to finish.
const SANDBOX_CODESIGN_TIMEOUT: Duration = Duration::from_secs(30);
const SANDBOX_CODESIGN_OUTPUT_LIMIT: usize = 1024 * 1024;

pub(crate) fn run_bounded_output(
    command: &mut Command,
) -> Result<std::process::Output, RegistryError> {
    use std::process::Output;

    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| RegistryError::Worker(format!("verify sandbox signature: {error}")))?;
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let stdout_reader = thread::spawn(move || read_bounded_stream(stdout));
    let stderr_reader = thread::spawn(move || read_bounded_stream(stderr));
    let deadline = std::time::Instant::now() + SANDBOX_CODESIGN_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if std::time::Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(RegistryError::Worker(
                    "sandbox signature verification timed out".into(),
                ));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(RegistryError::Worker(format!(
                    "verify sandbox signature: {error}"
                )));
            }
        }
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| RegistryError::Worker("signature output reader failed".into()))??;
    let stderr = stderr_reader
        .join()
        .map_err(|_| RegistryError::Worker("signature output reader failed".into()))??;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn read_bounded_stream(mut stream: impl Read) -> Result<Vec<u8>, RegistryError> {
    let mut captured = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut exceeded = false;
    loop {
        let count = stream
            .read(&mut buffer)
            .map_err(|_| RegistryError::Worker("signature output could not be read".into()))?;
        if count == 0 {
            break;
        }
        if !exceeded {
            if captured.len().saturating_add(count) > SANDBOX_CODESIGN_OUTPUT_LIMIT {
                exceeded = true;
            } else {
                captured.extend_from_slice(&buffer[..count]);
            }
        }
    }
    if exceeded {
        Err(RegistryError::Worker(
            "signature verification output exceeded its limit".into(),
        ))
    } else {
        Ok(captured)
    }
}

fn parse_entitlements_xml(xml: &str) -> Result<BTreeMap<String, bool>, RegistryError> {
    let plist_start = xml
        .find("<plist version=\"1.0\">")
        .ok_or_else(|| RegistryError::Worker("sandbox entitlements are malformed".into()))?;
    let after_start = &xml[plist_start + "<plist version=\"1.0\">".len()..];
    let dict_start = after_start
        .find("<dict>")
        .ok_or_else(|| RegistryError::Worker("sandbox entitlements are malformed".into()))?;
    let after_dict = &after_start[dict_start + "<dict>".len()..];
    let dict_end = after_dict
        .find("</dict>")
        .ok_or_else(|| RegistryError::Worker("sandbox entitlements are malformed".into()))?;
    let after_close = after_dict[dict_end + "</dict>".len()..].trim_start();
    let after_plist = after_close
        .strip_prefix("</plist>")
        .ok_or_else(|| RegistryError::Worker("sandbox entitlements are malformed".into()))?;
    if !after_plist.trim().is_empty() {
        return Err(RegistryError::Worker(
            "sandbox entitlements are malformed".into(),
        ));
    }
    let mut rest = after_dict[..dict_end].trim();
    let mut result = BTreeMap::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let after_key = rest
            .strip_prefix("<key>")
            .ok_or_else(|| RegistryError::Worker("sandbox entitlements are malformed".into()))?;
        let (key, after_key) = after_key
            .split_once("</key>")
            .ok_or_else(|| RegistryError::Worker("sandbox entitlements are malformed".into()))?;
        if key.is_empty()
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte))
        {
            return Err(RegistryError::Worker(
                "sandbox entitlements are malformed".into(),
            ));
        }
        let value = after_key.trim_start();
        let (enabled, tail) = if let Some(tail) = value.strip_prefix("<true/>") {
            (true, tail)
        } else if let Some(tail) = value.strip_prefix("<false/>") {
            (false, tail)
        } else {
            return Err(RegistryError::Worker(
                "sandbox entitlements contain an unsupported value".into(),
            ));
        };
        if result.insert(key.to_owned(), enabled).is_some() {
            return Err(RegistryError::Worker(
                "sandbox entitlements contain duplicate keys".into(),
            ));
        }
        rest = tail;
    }
    Ok(result)
}

pub(crate) fn validate_entitlements_output(
    stdout: &[u8],
    expected: &[&str],
) -> Result<(), RegistryError> {
    let parsed = parse_entitlements_xml(&String::from_utf8_lossy(stdout))?;
    let mut actual: Vec<_> = parsed.keys().map(String::as_str).collect();
    actual.sort_unstable();
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    if actual != expected
        || parsed.values().any(|value| !value)
        || !parsed
            .get("com.apple.security.app-sandbox")
            .copied()
            .unwrap_or(false)
        || (expected.contains(&"com.apple.security.inherit")
            && !parsed
                .get("com.apple.security.inherit")
                .copied()
                .unwrap_or(false))
    {
        return Err(RegistryError::Worker(
            "sandbox entitlement set is invalid".into(),
        ));
    }
    Ok(())
}

fn verify_signed_entitlements(path: &Path, expected: &[&str]) -> Result<(), RegistryError> {
    let display = run_bounded_output(
        Command::new("/usr/bin/codesign")
            .args(["--display", "--entitlements", ":-"])
            .arg(path),
    )?;
    if !display.status.success() {
        return Err(RegistryError::Worker(format!(
            "required sandbox signature is unavailable for {}",
            path.display()
        )));
    }
    validate_entitlements_output(&display.stdout, expected).map_err(|_| {
        RegistryError::Worker(format!(
            "sandbox entitlement set is invalid for {}",
            path.display()
        ))
    })
}

fn verify_sandbox_bundle(paths: &SandboxBundlePaths) -> Result<(), RegistryError> {
    if !paths.app.is_dir() || !paths.helper.is_file() || !paths.python.is_file() {
        return Err(RegistryError::Worker(
            "required macOS App Sandbox helper or bundled Python runtime is missing".into(),
        ));
    }
    for signed_code in [&paths.app, &paths.helper, &paths.python] {
        let verify = run_bounded_output(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--strict"])
                .arg(signed_code),
        )?;
        if !verify.status.success() {
            return Err(RegistryError::Worker(format!(
                "required macOS App Sandbox signature is invalid for {}",
                signed_code.display()
            )));
        }
    }
    verify_signed_entitlements(&paths.helper, &["com.apple.security.app-sandbox"])?;
    verify_signed_entitlements(
        &paths.python,
        &[
            "com.apple.security.app-sandbox",
            "com.apple.security.inherit",
        ],
    )?;
    Ok(())
}

fn verified_sandbox_bundle() -> Result<SandboxBundlePaths, RegistryError> {
    // Revalidate on every new worker spawn. Persistent workers are verified
    // once when started; a later restart always checks current signatures.
    let executable = std::env::current_exe()
        .map_err(|error| RegistryError::Worker(format!("locate Studio executable: {error}")))?;
    let paths = sandbox_bundle_paths_from_executable(&executable)?;
    verify_sandbox_bundle(&paths)?;
    Ok(paths)
}

/// Resolve the signed Studio app's own resource directory once per process.
/// GPU WGSL packages ship beside Studio under `Contents/Resources/Effects`;
/// worker scripts and Python remain in the separately signed helper bundle.
fn verified_gpu_host_resources() -> Result<PathBuf, RegistryError> {
    static VERIFIED: std::sync::OnceLock<std::result::Result<PathBuf, String>> =
        std::sync::OnceLock::new();
    VERIFIED
        .get_or_init(|| {
            let executable = std::env::current_exe()
                .map_err(|error| format!("locate Studio executable: {error}"))?;
            let contents = executable
                .parent()
                .and_then(Path::parent)
                .ok_or_else(|| "Studio executable is outside its app bundle".to_owned())?;
            let app = contents
                .parent()
                .ok_or_else(|| "Studio app bundle path is invalid".to_owned())?;
            let resources = contents.join("Resources");
            let app_metadata = fs::symlink_metadata(app)
                .map_err(|_| "signed Studio app bundle is unavailable".to_owned())?;
            let resources_metadata = fs::symlink_metadata(&resources)
                .map_err(|_| "Studio app resources are unavailable".to_owned())?;
            if !app_metadata.file_type().is_dir()
                || !resources_metadata.file_type().is_dir()
                || resources_metadata.file_type().is_symlink()
            {
                return Err("Studio app resources are not plain bundle directories".into());
            }
            let verify = run_bounded_output(
                Command::new("/usr/bin/codesign")
                    .args(["--verify", "--deep", "--strict"])
                    .arg(app),
            )
            .map_err(|error| error.to_string())?;
            if !verify.status.success() {
                return Err("signed Studio app bundle verification failed".into());
            }
            Ok(resources)
        })
        .clone()
        .map_err(RegistryError::Worker)
}

fn enrolled_gpu_bundle_bytes(
    resources: &Path,
    enrolled: EnrolledGpuEffect,
) -> Result<(Vec<u8>, Vec<u8>), RegistryError> {
    let effects = resources.join("Effects");
    let package = effects.join(enrolled.folder);
    for directory in [&effects, &package] {
        let metadata = fs::symlink_metadata(directory)
            .map_err(|_| RegistryError::Worker("GPU package resource is unavailable".into()))?;
        if !metadata.file_type().is_dir() || metadata.file_type().is_symlink() {
            return Err(RegistryError::Worker(
                "GPU package resource directory must be a plain directory".into(),
            ));
        }
    }
    let manifest =
        read_plain_package_file(&package.join(MANIFEST_FILE), MAX_WORKER_HEADER_BYTES as u64)?;
    let shader =
        read_plain_package_file(&package.join(enrolled.shader_name), MAX_GPU_SHADER_BYTES)?;
    Ok((manifest, shader))
}

fn verify_enrolled_gpu_bundle_assets(
    installed_manifest: &str,
    installed_shader: &str,
    host_resources: &Path,
    enrolled: EnrolledGpuEffect,
    shader_path: &str,
) -> Result<(), RegistryError> {
    let (bundle_manifest, bundle_shader) = enrolled_gpu_bundle_bytes(host_resources, enrolled)?;
    if installed_manifest != enrolled.manifest
        || installed_shader != enrolled.shader
        || bundle_manifest != enrolled.manifest.as_bytes()
        || bundle_shader != enrolled.shader.as_bytes()
        || shader_path != enrolled.shader_name
    {
        return Err(RegistryError::Worker(
            "GPU package does not match its enrolled signed manifest and shader".into(),
        ));
    }
    Ok(())
}

fn read_enrolled_file(path: &Path, max_bytes: u64) -> Result<String, RegistryError> {
    let metadata = fs::metadata(path)
        .map_err(|_| RegistryError::Worker("enrolled worker resource is unavailable".into()))?;
    if !metadata.is_file() || metadata.len() > max_bytes {
        return Err(RegistryError::Worker(
            "enrolled worker resource exceeds the host size limit".into(),
        ));
    }
    fs::read_to_string(path)
        .map_err(|_| RegistryError::Worker("enrolled worker resource is invalid UTF-8".into()))
}

#[derive(Clone, Copy)]
struct EnrolledFrameWorker {
    id: &'static str,
    folder: &'static str,
    manifest: &'static str,
    script_name: &'static str,
    script: &'static str,
}

static ENROLLED_FRAME_WORKERS: &[EnrolledFrameWorker] =
    include!(concat!(env!("OUT_DIR"), "/enrolled_frame_workers.rs"));

#[derive(Clone, Copy)]
struct EnrolledGpuEffect {
    id: &'static str,
    folder: &'static str,
    shader_name: &'static str,
    manifest: &'static str,
    shader: &'static str,
}

static ENROLLED_GPU_EFFECTS: &[EnrolledGpuEffect] =
    include!(concat!(env!("OUT_DIR"), "/enrolled_gpu_effects.rs"));

fn enrolled_gpu_effect(id: &str) -> Option<EnrolledGpuEffect> {
    ENROLLED_GPU_EFFECTS
        .iter()
        .find(|effect| effect.id == id)
        .copied()
}

pub(crate) fn matches_shipped_gpu_effect(plugin: &RegisteredPlugin, shader: &str) -> bool {
    let id = &plugin.manifest.id;
    enrolled_gpu_effect(id).is_some_and(|enrolled| enrolled.shader == shader)
        && shipped_gpu_effect_manifest(id) == Some(&plugin.manifest)
}

/// Resolve and validate a GPU package's bounded WGSL source. Strict builds
/// accept only the exact manifest and shader bytes embedded in the app bundle;
/// developer builds can load trusted packages from a plain package directory.
pub fn load_gpu_effect_shader(plugin: &RegisteredPlugin) -> Result<String, RegistryError> {
    load_gpu_effect_shader_with_admission_hook(plugin, || {})
}

fn load_gpu_effect_shader_with_admission_hook(
    plugin: &RegisteredPlugin,
    after_admission: impl FnOnce(),
) -> Result<String, RegistryError> {
    plugin.manifest.validate()?;
    if !matches!(
        plugin.manifest.implementation.kind.as_str(),
        GPU_EFFECT_KIND | GPU_PARTICLE_RENDER_KIND
    ) {
        return Err(RegistryError::Worker(
            "plugin does not declare a supported GPU effect implementation".into(),
        ));
    }
    let descriptor =
        plugin.manifest.gpu.as_ref().ok_or_else(|| {
            RegistryError::InvalidManifest("GPU shader descriptor is missing".into())
        })?;
    let admission_generation = {
        let runtime = external_runtime()
            .lock()
            .map_err(|_| RegistryError::Worker("external effect registry is unavailable".into()))?;
        if !runtime.enabled.contains(&plugin.manifest.id) {
            return Err(RegistryError::Worker(format!(
                "GPU effect {} is not explicitly enabled",
                plugin.manifest.id
            )));
        }
        let registered = runtime
            .registry
            .get(&plugin.manifest.id)
            .ok_or_else(|| RegistryError::Worker("GPU effect is no longer installed".into()))?;
        if registered != plugin {
            return Err(RegistryError::Worker(
                "GPU package changed after it was registered".into(),
            ));
        }
        if let Some(shader) = runtime.gpu_shader_snapshots.get(&plugin.manifest.id) {
            return Ok(shader.clone());
        }
        runtime.generation
    };
    let package = plugin
        .manifest_path
        .parent()
        .ok_or_else(|| RegistryError::Worker("plug-in package path is invalid".into()))?;
    let package_metadata = fs::symlink_metadata(package)
        .map_err(|_| RegistryError::Worker("GPU package directory is unavailable".into()))?;
    if !package_metadata.file_type().is_dir() {
        return Err(RegistryError::Worker(
            "GPU package directory must be a plain directory".into(),
        ));
    }
    let manifest_bytes =
        read_plain_package_file(&plugin.manifest_path, MAX_WORKER_HEADER_BYTES as u64)?;
    let shader_path = package.join(&descriptor.shader_path);
    let shader_bytes = read_plain_package_file(&shader_path, MAX_GPU_SHADER_BYTES)?;
    let manifest_text = String::from_utf8(manifest_bytes)
        .map_err(|_| RegistryError::Worker("GPU package manifest is not UTF-8".into()))?;
    let shader = String::from_utf8(shader_bytes)
        .map_err(|_| RegistryError::Worker("GPU shader is not valid UTF-8".into()))?;

    if freeze_plugin_execution_policy() == PluginExecutionPolicy::MacOsSandboxRequired {
        let enrolled = enrolled_gpu_effect(&plugin.manifest.id).ok_or_else(|| {
            RegistryError::Worker(
                "GPU package is not enrolled in the signed Studio application".into(),
            )
        })?;
        let host_resources = verified_gpu_host_resources()?;
        verify_enrolled_gpu_bundle_assets(
            &manifest_text,
            &shader,
            &host_resources,
            enrolled,
            &descriptor.shader_path,
        )?;
    }
    after_admission();
    let mut runtime = external_runtime()
        .lock()
        .map_err(|_| RegistryError::Worker("external effect registry is unavailable".into()))?;
    if runtime.generation != admission_generation
        || !runtime.enabled.contains(&plugin.manifest.id)
        || runtime.registry.get(&plugin.manifest.id) != Some(plugin)
    {
        return Err(RegistryError::Worker(
            "GPU package changed while its shader was being admitted".into(),
        ));
    }
    runtime
        .gpu_shader_snapshots
        .insert(plugin.manifest.id.clone(), shader.clone());
    Ok(shader)
}

fn read_plain_package_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>, RegistryError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| RegistryError::Worker("GPU package resource is unavailable".into()))?;
    if !metadata.file_type().is_file() || metadata.len() > max_bytes {
        return Err(RegistryError::Worker(
            "GPU package resource is not a bounded plain file".into(),
        ));
    }
    fs::read(path).map_err(|_| RegistryError::Worker("GPU package resource cannot be read".into()))
}

fn enrolled_frame_worker(id: &str) -> Option<EnrolledFrameWorker> {
    ENROLLED_FRAME_WORKERS
        .iter()
        .find(|worker| worker.id == id)
        .copied()
}

fn verify_enrolled_frame_worker(
    plugin: &RegisteredPlugin,
    resources: &Path,
) -> Result<EnrolledFrameWorker, RegistryError> {
    let enrolled = enrolled_frame_worker(&plugin.manifest.id).ok_or_else(|| {
        RegistryError::Worker(format!(
            "{} is not enrolled for macOS App Sandbox frame execution",
            plugin.manifest.id
        ))
    })?;
    let package = plugin
        .manifest_path
        .parent()
        .ok_or_else(|| RegistryError::Worker("plug-in package path is invalid".into()))?;
    let manifest = read_enrolled_file(&plugin.manifest_path, MAX_WORKER_HEADER_BYTES as u64)?;
    let source = read_enrolled_file(
        &package.join(enrolled.script_name),
        MAX_WORKER_HEADER_BYTES as u64,
    )?;
    let staged = read_enrolled_file(
        &resources
            .join("Effects")
            .join(enrolled.folder)
            .join(enrolled.script_name),
        MAX_WORKER_HEADER_BYTES as u64,
    )?;
    if manifest != enrolled.manifest || source != enrolled.script || staged != enrolled.script {
        return Err(RegistryError::Worker(
            "plug-in package does not match its enrolled signed worker identity".into(),
        ));
    }
    Ok(enrolled)
}

/// Input to a long-running analysis plugin such as camera solving or roto.
/// Source URIs are passed only after the user explicitly enables the package;
/// workers must declare the corresponding media permissions in their manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AnalysisJobRequest {
    pub source_uri: String,
    pub source_fingerprint: String,
    pub start_frame: i64,
    /// Exclusive end frame, matching the editor's timeline ranges.
    pub end_frame: i64,
    pub frame_rate_num: u32,
    pub frame_rate_den: u32,
    #[serde(default)]
    pub parameters: BTreeMap<String, serde_json::Value>,
    /// Effect-specific, locally supplied context such as an immutable
    /// document snapshot. Returned edits remain subject to host validation.
    #[serde(default)]
    pub context: serde_json::Value,
}

/// Events returned by `worker.job.stdio.v1`. Result values remain opaque to
/// the API layer and are validated by the effect-specific host adapter.
#[derive(Debug, Clone, PartialEq)]
pub enum AnalysisJobEvent {
    Progress { fraction: f64, message: String },
    Result(serde_json::Value),
    Failed(WorkerFailure),
    Cancelled,
}

/// A running trusted analysis worker. `poll` is non-blocking so Studio can
/// keep repainting; `cancel` requests cooperative cancellation then kills a
/// worker that ignores it after a bounded grace period.
pub struct AnalysisJob {
    job_id: String,
    child: WorkerProcess,
    input: Option<std::process::ChildStdin>,
    events: Option<mpsc::Receiver<Result<AnalysisJobEvent, RegistryError>>>,
    reader: Option<thread::JoinHandle<()>>,
    started: std::time::Instant,
    cancel_started: Option<std::time::Instant>,
    complete: bool,
}

const MAX_JOB_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_JOB_REQUEST_BYTES: usize = 64 * 1024 * 1024;
const MAX_JOB_SECONDS: Duration = Duration::from_secs(60 * 60);
const JOB_CANCEL_GRACE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectPluginRegistry {
    plugins: BTreeMap<String, RegisteredPlugin>,
}

enum PersistentWorkerCommand {
    Process { packet: Vec<u8>, pixel_count: usize },
}

/// A single persistent external worker process. Calls are serialized so a
/// worker cannot mix frame bytes or responses between concurrent requests.
pub struct PersistentEffectWorker {
    plugin: RegisteredPlugin,
    requests: Option<mpsc::SyncSender<PersistentWorkerCommand>>,
    responses: mpsc::Receiver<Result<WorkerResult, RegistryError>>,
    child: Arc<Mutex<WorkerProcess>>,
    actor: Option<thread::JoinHandle<()>>,
    request_timeout: Duration,
    failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    Io(String),
    Parse(String),
    Worker(String),
    UnsupportedApi(u32),
    InvalidManifest(String),
    DuplicateId(String),
}

impl std::fmt::Display for RegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(message) => write!(f, "plugin registry I/O: {message}"),
            Self::Parse(message) => write!(f, "plugin manifest parse: {message}"),
            Self::Worker(message) => write!(f, "effect worker: {message}"),
            Self::UnsupportedApi(version) => write!(
                f,
                "plugin API version {version} is unsupported (host supports {API_VERSION})"
            ),
            Self::InvalidManifest(message) => write!(f, "invalid plugin manifest: {message}"),
            Self::DuplicateId(id) => write!(f, "duplicate effect plugin id: {id}"),
        }
    }
}

impl std::error::Error for RegistryError {}

impl EffectPluginManifest {
    pub fn validate(&self) -> Result<(), RegistryError> {
        if self.api_version != API_VERSION {
            return Err(RegistryError::UnsupportedApi(self.api_version));
        }
        if !valid_reverse_dns(&self.id) {
            return Err(RegistryError::InvalidManifest(
                "id must be a reverse-DNS identifier with at least two components".into(),
            ));
        }
        for (field, value) in [
            ("version", &self.version),
            ("name", &self.name),
            ("category", &self.category),
            ("description", &self.description),
            ("undoBehavior", &self.undo_behavior),
            ("implementation.kind", &self.implementation.kind),
        ] {
            if value.trim().is_empty() {
                return Err(RegistryError::InvalidManifest(format!(
                    "{field} cannot be empty"
                )));
            }
        }
        if self.implementation.version == 0 {
            return Err(RegistryError::InvalidManifest(
                "implementation.version must be positive".into(),
            ));
        }
        if !matches!(
            self.implementation.kind.as_str(),
            "worker.stdio.v1"
                | "worker.stdio.persistent.v1"
                | "worker.job.stdio.v1"
                | "host.builtin.image.v1"
                | GPU_EFFECT_KIND
                | GPU_PARTICLE_RENDER_KIND
        ) {
            return Err(RegistryError::InvalidManifest(format!(
                "unsupported implementation kind {}",
                self.implementation.kind
            )));
        }
        let is_gpu_compute = self.implementation.kind == GPU_EFFECT_KIND;
        let is_gpu_particle = self.implementation.kind == GPU_PARTICLE_RENDER_KIND;
        if is_gpu_compute || is_gpu_particle {
            if self.implementation.version != 1
                || !self.implementation.command.is_empty()
                || !self.implementation.args.is_empty()
            {
                return Err(RegistryError::InvalidManifest(
                    "GPU effects cannot declare a process command or arguments".into(),
                ));
            }
            if self.parameters.len() > 256
                || self
                    .parameters
                    .iter()
                    .any(|parameter| !matches!(parameter.value_type.as_str(), "number" | "integer"))
            {
                return Err(RegistryError::InvalidManifest(
                    "GPU effect parameters must be at most 256 numeric values".into(),
                ));
            }
            let descriptor = self.gpu.as_ref().ok_or_else(|| {
                RegistryError::InvalidManifest(
                    "GPU effects must declare a GPU shader descriptor".into(),
                )
            })?;
            if !valid_gpu_shader_path(&descriptor.shader_path) {
                return Err(RegistryError::InvalidManifest(
                    "GPU shader path is invalid".into(),
                ));
            }
            if is_gpu_compute {
                if descriptor.abi != GPU_EFFECT_ABI
                    || descriptor.workgroup_size != Some([8, 8, 1])
                    || descriptor
                        .entry_point
                        .as_deref()
                        .is_none_or(|name| !valid_wgsl_identifier(name))
                    || descriptor.vertex_entry_point.is_some()
                    || descriptor.fragment_entry_point.is_some()
                    || descriptor.passes.len() > 8
                    || descriptor
                        .passes
                        .iter()
                        .any(|pass| !valid_wgsl_identifier(pass))
                {
                    return Err(RegistryError::InvalidManifest(
                        "GPU compute descriptor must use rgba32f-effect.v1 and an 8x8x1 workgroup"
                            .into(),
                    ));
                }
            } else if descriptor.abi != GPU_PARTICLE_ABI
                || descriptor.entry_point.is_some()
                || descriptor.workgroup_size.is_some()
                || !descriptor.passes.is_empty()
                || descriptor
                    .vertex_entry_point
                    .as_deref()
                    .is_none_or(|name| !valid_wgsl_identifier(name))
                || descriptor
                    .fragment_entry_point
                    .as_deref()
                    .is_none_or(|name| !valid_wgsl_identifier(name))
            {
                return Err(RegistryError::InvalidManifest(
                    "GPU particle render descriptor must use rgba32f-particles.v1 vertex and fragment entries".into(),
                ));
            }
        } else if self.gpu.is_some() {
            return Err(RegistryError::InvalidManifest(
                "only supported GPU implementations may declare a GPU shader".into(),
            ));
        }
        if !is_gpu_compute && !is_gpu_particle && self.implementation.command.trim().is_empty() {
            return Err(RegistryError::InvalidManifest(
                "implementation.command or built-in adapter ID cannot be empty".into(),
            ));
        }
        if self.implementation.kind == "host.builtin.image.v1"
            && !self.implementation.args.is_empty()
        {
            return Err(RegistryError::InvalidManifest(
                "host built-in adapters do not accept executable arguments".into(),
            ));
        }
        validate_ids("input", self.inputs.iter().map(|port| &port.id))?;
        validate_ids("output", self.outputs.iter().map(|port| &port.id))?;
        validate_ids("parameter", self.parameters.iter().map(|param| &param.id))?;
        if self.capabilities.iter().any(|capability| {
            !matches!(
                capability.as_str(),
                "particle-position-input.v1"
                    | "particle-sprite-input.v1"
                    | "particle-precomp-sprite.v1"
                    | "particle-appearance-input.v1"
                    | "particle-over-life-input.v1"
                    | "camera.gpu-artifacts.v1"
                    | GPU_PARTICLE_PIXEL_CENTER_CLIP_CAPABILITY
            ) || (capability == GPU_PARTICLE_PIXEL_CENTER_CLIP_CAPABILITY && !is_gpu_particle)
        }) {
            return Err(RegistryError::InvalidManifest(
                "manifest declares an unsupported capability".into(),
            ));
        }
        for port in self.inputs.iter().chain(&self.outputs) {
            if port.value_type.trim().is_empty()
                || port.description.trim().is_empty()
                || port.units.trim().is_empty()
                || port.coordinate_space.trim().is_empty()
                || port.time_domain.trim().is_empty()
            {
                return Err(RegistryError::InvalidManifest(format!(
                    "port {} must describe type, units, coordinates and time domain",
                    port.id
                )));
            }
        }
        for parameter in &self.parameters {
            if parameter.name.trim().is_empty()
                || parameter.value_type.trim().is_empty()
                || parameter.description.trim().is_empty()
                || parameter.units.trim().is_empty()
                || parameter.default.is_null()
            {
                return Err(RegistryError::InvalidManifest(format!(
                    "parameter {} has incomplete schema metadata",
                    parameter.id
                )));
            }
            validate_parameter_value(parameter)?;
        }
        Ok(())
    }
}

/// Keep v1 schemas small and predictable. A UI can render these without
/// guessing how a plugin-specific JSON value should be edited.
fn validate_parameter_value(parameter: &ParameterSchema) -> Result<(), RegistryError> {
    let invalid = |reason: &str| {
        RegistryError::InvalidManifest(format!("parameter {} {reason}", parameter.id))
    };
    let numeric = |value: &serde_json::Value| value.as_f64().filter(|number| number.is_finite());
    match parameter.value_type.as_str() {
        "number" | "integer" => {
            let Some(default) = numeric(&parameter.default) else {
                return Err(invalid("must have a finite numeric default"));
            };
            if parameter.value_type == "integer" && default.fract() != 0.0 {
                return Err(invalid("must have an integer default"));
            }
            let minimum = match &parameter.minimum {
                Some(value) => Some(
                    numeric(value)
                        .ok_or_else(|| invalid("minimum must be a finite number when provided"))?,
                ),
                None => None,
            };
            let maximum = match &parameter.maximum {
                Some(value) => Some(
                    numeric(value)
                        .ok_or_else(|| invalid("maximum must be a finite number when provided"))?,
                ),
                None => None,
            };
            if parameter.value_type == "integer"
                && (minimum.is_some_and(|value| value.fract() != 0.0)
                    || maximum.is_some_and(|value| value.fract() != 0.0))
            {
                return Err(invalid("integer bounds must be whole numbers"));
            }
            if matches!((minimum, maximum), (Some(low), Some(high)) if low > high) {
                return Err(invalid("minimum cannot exceed maximum"));
            }
            if minimum.is_some_and(|value| default < value)
                || maximum.is_some_and(|value| default > value)
            {
                return Err(invalid("default must be inside its declared bounds"));
            }
        }
        "boolean" if parameter.default.is_boolean() => {
            if parameter.minimum.is_some() || parameter.maximum.is_some() {
                return Err(invalid("boolean values cannot declare numeric bounds"));
            }
        }
        "string" | "enum" if parameter.default.is_string() => {
            if parameter.minimum.is_some() || parameter.maximum.is_some() {
                return Err(invalid("string values cannot declare numeric bounds"));
            }
        }
        "vector2" | "vector3" | "vector4" | "color.rgba" => {
            let expected = match parameter.value_type.as_str() {
                "vector2" => 2,
                "vector3" => 3,
                "vector4" | "color.rgba" => 4,
                _ => unreachable!(),
            };
            let valid_vector = |value: &serde_json::Value| {
                value.as_array().is_some_and(|values| {
                    values.len() == expected
                        && values.iter().all(|component| numeric(component).is_some())
                })
            };
            if !valid_vector(&parameter.default)
                || parameter
                    .minimum
                    .as_ref()
                    .is_some_and(|value| !valid_vector(value))
                || parameter
                    .maximum
                    .as_ref()
                    .is_some_and(|value| !valid_vector(value))
            {
                return Err(invalid(
                    "default and bounds must be finite vectors of the declared size",
                ));
            }
            if let (Some(default), Some(minimum)) = (
                parameter.default.as_array(),
                parameter
                    .minimum
                    .as_ref()
                    .and_then(serde_json::Value::as_array),
            ) {
                if default.iter().zip(minimum).any(|(value, bound)| {
                    numeric(value)
                        .zip(numeric(bound))
                        .is_some_and(|(value, bound)| value < bound)
                }) {
                    return Err(invalid("default vector must be inside its minimum bounds"));
                }
            }
            if let (Some(default), Some(maximum)) = (
                parameter.default.as_array(),
                parameter
                    .maximum
                    .as_ref()
                    .and_then(serde_json::Value::as_array),
            ) {
                if default.iter().zip(maximum).any(|(value, bound)| {
                    numeric(value)
                        .zip(numeric(bound))
                        .is_some_and(|(value, bound)| value > bound)
                }) {
                    return Err(invalid("default vector must be inside its maximum bounds"));
                }
            }
        }
        _ => {
            return Err(invalid(
                "uses an unsupported v1 valueType or mismatched default",
            ));
        }
    }
    Ok(())
}

impl EffectPluginRegistry {
    /// Registry of host-owned effects whose schemas are still declared through
    /// the same versioned plugin contract used by external packages.
    pub fn with_bundled_effects() -> Result<Self, RegistryError> {
        let mut registry = Self::default();
        for (manifest, relative_path, id, adapter) in [
            (
                include_str!("../examples/plugins/builtin-color-gain/aetherflow-effect.json"),
                "<bundled>/builtin-color-gain/aetherflow-effect.json",
                BUILTIN_COLOR_GAIN_ID,
                "channel_gain",
            ),
            (
                include_str!("../examples/plugins/builtin-invert/aetherflow-effect.json"),
                "<bundled>/builtin-invert/aetherflow-effect.json",
                BUILTIN_INVERT_ID,
                "invert",
            ),
            (
                include_str!("../examples/plugins/builtin-exposure/aetherflow-effect.json"),
                "<bundled>/builtin-exposure/aetherflow-effect.json",
                BUILTIN_EXPOSURE_ID,
                "exposure",
            ),
            (
                include_str!("../examples/plugins/builtin-grayscale/aetherflow-effect.json"),
                "<bundled>/builtin-grayscale/aetherflow-effect.json",
                BUILTIN_GRAYSCALE_ID,
                "grayscale",
            ),
            (
                include_str!("../examples/plugins/builtin-contrast/aetherflow-effect.json"),
                "<bundled>/builtin-contrast/aetherflow-effect.json",
                BUILTIN_CONTRAST_ID,
                "contrast",
            ),
            (
                include_str!("../examples/plugins/builtin-saturation/aetherflow-effect.json"),
                "<bundled>/builtin-saturation/aetherflow-effect.json",
                BUILTIN_SATURATION_ID,
                "saturation",
            ),
            (
                include_str!("../examples/plugins/builtin-hue/aetherflow-effect.json"),
                "<bundled>/builtin-hue/aetherflow-effect.json",
                BUILTIN_HUE_ID,
                "hue",
            ),
            (
                include_str!("../examples/plugins/builtin-tint/aetherflow-effect.json"),
                "<bundled>/builtin-tint/aetherflow-effect.json",
                BUILTIN_TINT_ID,
                "tint",
            ),
            (
                include_str!("../examples/plugins/builtin-curves/aetherflow-effect.json"),
                "<bundled>/builtin-curves/aetherflow-effect.json",
                BUILTIN_CURVES_ID,
                "curves",
            ),
        ] {
            let manifest: EffectPluginManifest = serde_json::from_str(manifest)
                .map_err(|error| RegistryError::Parse(error.to_string()))?;
            manifest.validate()?;
            if manifest.id != id
                || manifest.implementation.kind != "host.builtin.image.v1"
                || manifest.implementation.command != adapter
            {
                return Err(RegistryError::InvalidManifest(format!(
                    "bundled {id} manifest does not match its host adapter"
                )));
            }
            registry.plugins.insert(
                manifest.id.clone(),
                RegisteredPlugin {
                    manifest_path: PathBuf::from(relative_path),
                    manifest,
                },
            );
        }
        Ok(registry)
    }

    pub fn bundled() -> Result<&'static Self, RegistryError> {
        static REGISTRY: OnceLock<Result<EffectPluginRegistry, RegistryError>> = OnceLock::new();
        match REGISTRY.get_or_init(Self::with_bundled_effects) {
            Ok(registry) => Ok(registry),
            Err(error) => Err(error.clone()),
        }
    }

    /// Read direct child plugin packages from a user-selected directory.
    /// Symlinks and non-directories are ignored; plugin contents remain data.
    pub fn load_directory(directory: impl AsRef<Path>) -> Result<Self, RegistryError> {
        let directory = directory.as_ref();
        let entries = fs::read_dir(directory)
            .map_err(|error| RegistryError::Io(format!("{}: {error}", directory.display())))?;
        let mut paths = entries
            .filter_map(Result::ok)
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                !name.starts_with(BUNDLED_EFFECT_STAGE_PREFIX)
                    && !name.starts_with(BUNDLED_EFFECT_BACKUP_PREFIX)
                    && !name.starts_with(".aetherflow-ledger-stage-")
            })
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && !path.is_symlink())
            .map(|path| path.join(MANIFEST_FILE))
            .filter(|path| path.is_file())
            .collect::<Vec<_>>();
        paths.sort();

        let mut registry = Self::default();
        for path in paths {
            registry.register_manifest(&path)?;
        }
        Ok(registry)
    }

    /// Read packages from ordered directories. Earlier directories shadow
    /// later ones by package ID, allowing the user's installed copy to take
    /// precedence over the application bundle without modifying either tree.
    pub fn load_overlay_directories(directories: &[PathBuf]) -> Result<Self, RegistryError> {
        let mut registry = Self::default();
        for directory in directories {
            if !directory.exists() {
                continue;
            }
            let overlay = Self::load_directory(directory)?;
            registry.overlay(overlay);
        }
        Ok(registry)
    }

    /// Read explicitly listed package directories, preserving their order.
    /// This is used for the compile-time development catalog, which contains
    /// legacy host-adapter examples that must not shadow canonical GPU assets.
    pub fn load_overlay_packages(packages: &[PathBuf]) -> Result<Self, RegistryError> {
        let mut registry = Self::default();
        for package in packages {
            let path = package.join(MANIFEST_FILE);
            if !path.is_file() {
                continue;
            }
            let mut one = Self::default();
            one.register_manifest(path)?;
            registry.overlay(one);
        }
        Ok(registry)
    }

    fn overlay(&mut self, other: Self) {
        for (id, plugin) in other.plugins {
            self.plugins.entry(id).or_insert(plugin);
        }
    }

    pub fn register_manifest(&mut self, path: impl AsRef<Path>) -> Result<(), RegistryError> {
        let path = path.as_ref();
        let bytes = fs::read(path)
            .map_err(|error| RegistryError::Io(format!("{}: {error}", path.display())))?;
        let manifest: EffectPluginManifest = serde_json::from_slice(&bytes)
            .map_err(|error| RegistryError::Parse(format!("{}: {error}", path.display())))?;
        manifest.validate()?;
        if self.plugins.contains_key(&manifest.id) {
            return Err(RegistryError::DuplicateId(manifest.id));
        }
        self.plugins.insert(
            manifest.id.clone(),
            RegisteredPlugin {
                manifest_path: path.to_path_buf(),
                manifest,
            },
        );
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&RegisteredPlugin> {
        self.plugins.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &RegisteredPlugin> {
        self.plugins.values()
    }
}

pub fn bundled_manifest(id: &str) -> Option<&'static EffectPluginManifest> {
    EffectPluginRegistry::bundled()
        .ok()?
        .get(id)
        .map(|plugin| &plugin.manifest)
}

#[derive(Default)]
struct ExternalEffectRuntime {
    generation: u64,
    registry: EffectPluginRegistry,
    enabled: BTreeSet<String>,
    workers: BTreeMap<String, Arc<Mutex<PersistentEffectWorker>>>,
    python_executable: Option<PathBuf>,
    gpu_shader_snapshots: BTreeMap<String, String>,
}

fn enabled_runtime_needs_sandbox_bundle(
    registry: &EffectPluginRegistry,
    enabled: &BTreeSet<String>,
) -> bool {
    enabled.iter().any(|id| {
        registry.get(id).is_some_and(|plugin| {
            !matches!(
                plugin.manifest.implementation.kind.as_str(),
                GPU_EFFECT_KIND | GPU_PARTICLE_RENDER_KIND
            )
        })
    })
}

fn external_runtime() -> &'static Mutex<ExternalEffectRuntime> {
    static RUNTIME: OnceLock<Mutex<ExternalEffectRuntime>> = OnceLock::new();
    RUNTIME.get_or_init(|| Mutex::new(ExternalEffectRuntime::default()))
}

/// Scan a package directory and apply the explicit user trust list. Scanning
/// only reads manifests; worker processes are started lazily on first render.
pub fn configure_external_effects(
    directory: impl AsRef<Path>,
    enabled: BTreeSet<String>,
) -> Result<Vec<RegisteredPlugin>, RegistryError> {
    configure_external_effects_with_python(directory, enabled, None)
}

/// Configure the discovered packages and explicit trust list, plus an
/// optional user-selected Python interpreter for packages that declare the
/// conventional `python3` launcher. No executable is started by this call.
pub fn configure_external_effects_with_python(
    directory: impl AsRef<Path>,
    enabled: BTreeSet<String>,
    python_executable: Option<&Path>,
) -> Result<Vec<RegisteredPlugin>, RegistryError> {
    let registry = EffectPluginRegistry::load_directory(directory)?;
    if freeze_plugin_execution_policy() == PluginExecutionPolicy::MacOsSandboxRequired
        && enabled_runtime_needs_sandbox_bundle(&registry, &enabled)
    {
        // GPU packages use signed host-app resources and do not need the
        // Python worker helper. Verify that helper only when an enabled
        // package can actually launch a worker.
        verified_sandbox_bundle()?;
    }
    let available: Vec<_> = registry.iter().cloned().collect();
    let mut runtime = external_runtime()
        .lock()
        .map_err(|_| RegistryError::Worker("external effect registry is unavailable".into()))?;
    runtime.enabled = enabled;
    runtime.generation = runtime.generation.wrapping_add(1);
    runtime.workers.clear();
    runtime.gpu_shader_snapshots.clear();
    runtime.registry = registry;
    runtime.python_executable = python_executable.map(Path::to_path_buf);
    Ok(available)
}

/// Configure the headless runtime from the current user's saved effect
/// preferences and application-bundled packages. This reads preferences and
/// package metadata only; it does not install packages, edit preferences, or
/// start workers. Verified shipped stock is always available; explicit enabled IDs remain
/// the third-party trust decision. Modified stock cannot inherit legacy trust.
pub fn configure_external_effects_from_user_preferences(
) -> Result<Vec<RegisteredPlugin>, RegistryError> {
    crate::app_profile::validate_startup()
        .map_err(|message| RegistryError::Io(format!("invalid local test profile: {message}")))?;
    let preference_path = user_effect_preferences_path().ok_or_else(|| {
        RegistryError::Io("application configuration directory is unavailable".into())
    })?;
    let bundled_directory = bundled_effect_package_directory();
    let development_packages = if bundled_directory.is_none() {
        development_effect_package_directories()
    } else {
        Vec::new()
    };
    let startup = load_external_effect_startup(
        &preference_path,
        bundled_directory.as_deref(),
        &development_packages,
        std::env::var_os("AETHERFLOW_EFFECTS_BUNDLE").is_none(),
    )?;
    let available: Vec<_> = startup.registry.iter().cloned().collect();
    if freeze_plugin_execution_policy() == PluginExecutionPolicy::MacOsSandboxRequired
        && enabled_runtime_needs_sandbox_bundle(&startup.registry, &startup.enabled)
    {
        verified_sandbox_bundle()?;
    }
    let mut runtime = external_runtime()
        .lock()
        .map_err(|_| RegistryError::Worker("external effect registry is unavailable".into()))?;
    runtime.enabled = startup.enabled;
    runtime.generation = runtime.generation.wrapping_add(1);
    runtime.workers.clear();
    runtime.gpu_shader_snapshots.clear();
    runtime.registry = startup.registry;
    runtime.python_executable = startup.python_executable;
    Ok(available)
}

struct ExternalEffectStartup {
    registry: EffectPluginRegistry,
    enabled: BTreeSet<String>,
    python_executable: Option<PathBuf>,
}

fn load_external_effect_startup(
    preference_path: &Path,
    bundled_directory: Option<&Path>,
    development_packages: &[PathBuf],
    auto_enable_stock: bool,
) -> Result<ExternalEffectStartup, RegistryError> {
    let preferences = match fs::read(preference_path) {
        Ok(bytes) => {
            if bytes.len() > 4 * 1024 * 1024 {
                return Err(RegistryError::Parse(format!(
                    "{}: preferences exceed the 4 MiB limit",
                    preference_path.display()
                )));
            }
            serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|error| {
                RegistryError::Parse(format!("{}: {error}", preference_path.display()))
            })?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(error) => {
            return Err(RegistryError::Io(format!(
                "{}: {error}",
                preference_path.display()
            )));
        }
    };
    let object = preferences.as_object().ok_or_else(|| {
        RegistryError::Parse(format!(
            "{}: preferences root must be an object",
            preference_path.display()
        ))
    })?;
    let mut enabled = match object.get("enabled_effect_plugins") {
        None => BTreeSet::new(),
        Some(value) => value
            .as_array()
            .ok_or_else(|| {
                RegistryError::Parse("enabled_effect_plugins preference must be an array".into())
            })?
            .iter()
            .map(|value| {
                value.as_str().map(str::to_owned).ok_or_else(|| {
                    RegistryError::Parse("enabled_effect_plugins entries must be strings".into())
                })
            })
            .collect::<Result<BTreeSet<_>, _>>()?,
    };
    let configured_directory = match object.get("effect_plugin_directory") {
        Some(value) => {
            let value = value.as_str().ok_or_else(|| {
                RegistryError::Parse("effect_plugin_directory preference must be a string".into())
            })?;
            if value.trim().is_empty() {
                preference_path
                    .parent()
                    .map(|parent| parent.join("Effects"))
            } else {
                Some(PathBuf::from(value))
            }
        }
        None => preference_path
            .parent()
            .map(|parent| parent.join("Effects")),
    };
    let python = match object.get("python_executable") {
        Some(value) => {
            let value = value.as_str().ok_or_else(|| {
                RegistryError::Parse("python_executable preference must be a string".into())
            })?;
            (!value.trim().is_empty()).then(|| PathBuf::from(value))
        }
        None => None,
    };
    let mut directories = Vec::new();
    if let Some(directory)=configured_directory{
        if effect_destination_is_protected(&directory,bundled_directory)?{
            // Headless remains strictly read-only. Use the same managed root as
            // Studio when safe and the independent verified shipped overlay.
            if let Some(managed)=preference_path.parent().map(|p|p.join("Effects")){
                if !effect_destination_is_protected(&managed,bundled_directory)?{directories.push(managed);}
            }
        }else{directories.push(directory);}
    }
    if let Some(directory) = bundled_directory {
        if !directories.iter().any(|entry| entry == directory) {
            directories.push(directory.to_path_buf());
        }
    }
    let mut registry = EffectPluginRegistry::load_overlay_directories(&directories)?;
    registry.overlay(EffectPluginRegistry::load_overlay_packages(
        development_packages,
    )?);
    // Native packaged resources may supply built-ins, but an explicit
    // environment/development override is never an automatic trust source.
    if auto_enable_stock {
        if let Some(directory)=bundled_directory {
            let stock=EffectPluginRegistry::load_directory(directory)?;
            for shipped in stock.iter() {
                let id=&shipped.manifest.id;
                if !matches!(shipped.manifest.implementation.kind.as_str(),
                    "worker.stdio.persistent.v1" | "worker.job.stdio.v1" | GPU_EFFECT_KIND | GPU_PARTICLE_RENDER_KIND) {continue;}
                // Match the actual selected registry package, not merely its
                // claimed ID or a separate installed directory's good copy.
                let exact=match registry.get(id) {
                    Some(selected)=>package_trees_match(
                        shipped.manifest_path.parent().ok_or_else(||RegistryError::Io("Invalid bundled manifest path".into()))?,
                        selected.manifest_path.parent().ok_or_else(||RegistryError::Io("Invalid installed manifest path".into()))?,
                    )?,
                    None=>false,
                };
                if exact {enabled.insert(id.clone());}
                else {enabled.remove(id);}
            }
        }
    }
    Ok(ExternalEffectStartup {
        registry,
        enabled,
        python_executable: python,
    })
}

fn user_effect_preferences_path() -> Option<PathBuf> {
    if let Some(path) = crate::app_profile::local_test_path("preferences.json") {
        Some(path)
    } else if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|path| path.join("AetherFlow/preferences.json"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|path| path.join("Library/Application Support/AetherFlow/preferences.json"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|path| PathBuf::from(path).join(".config")))
            .map(|path| path.join("AetherFlow/preferences.json"))
    }
}

fn bundled_effect_package_directory() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("AETHERFLOW_EFFECTS_BUNDLE").map(PathBuf::from) {
        return Some(path);
    }
    if let Ok(executable) = std::env::current_exe() {
        if let Some(parent) = executable.parent() {
            if let Some(path) = [
                parent.join("../Resources/Effects"),
                parent.join("Resources/Effects"),
                parent.join("Effects"),
            ]
            .into_iter()
            .find(|path| path.is_dir())
            {
                return Some(path);
            }
        }
    }
    None
}

fn development_effect_package_directories() -> Vec<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
    if !root.is_dir() {
        return Vec::new();
    }
    let mut packages = ENROLLED_GPU_EFFECTS
        .iter()
        .map(|effect| root.join(effect.folder))
        .collect::<Vec<_>>();
    packages.extend([root.join("camera-solver-job"), root.join("roto-brush")]);
    packages
}

fn sandbox_worker_command(plugin: &RegisteredPlugin) -> Result<Command, RegistryError> {
    let paths = verified_sandbox_bundle()?;
    let enrolled = verify_enrolled_frame_worker(plugin, &paths.resources)?;
    let mut command = Command::new(&paths.helper);
    command.arg(enrolled.id).env_clear();
    Ok(command)
}

const BUNDLED_EFFECT_OWNERSHIP_FILE: &str = ".aetherflow-bundled-effects-v1.json";
const BUNDLED_EFFECT_STAGE_PREFIX: &str = ".aetherflow-stage-";
const BUNDLED_EFFECT_BACKUP_PREFIX: &str = ".aetherflow-backup-";
const MAX_BUNDLED_OWNERSHIP_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PACKAGE_TREE_ENTRIES: usize = 16_384;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BundledEffectOwnershipRecord {
    directory: String,
    #[serde(default)]
    tree_sha256: String,
    #[serde(default)]
    pending_tree_sha256: Option<String>,
    #[serde(default)]
    previous_tree_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BundledEffectOwnershipLedger {
    schema_version: u32,
    packages: BTreeMap<String, BundledEffectOwnershipRecord>,
}

impl Default for BundledEffectOwnershipLedger {
    fn default() -> Self {
        Self {
            schema_version: 1,
            packages: BTreeMap::new(),
        }
    }
}

/// Result of refreshing the user's discoverable effect packages from the
/// current application bundle. The operation never changes enabled plug-in
/// preferences; caller-owned preferences remain the sole enable/disable source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BundledEffectPackageSync {
    pub installed: Vec<String>,
    pub updated: Vec<String>,
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BundledEffectSyncFailpoint {
    None,
    AfterBackupRename,
    BeforeLedgerCommit,
}

#[derive(Debug, Clone)]
struct DiscoveredInstalledPackage {
    directory: String,
    path: PathBuf,
    tree_sha256: String,
}

/// Canonical target even when final directory has not yet been created. Never
/// create a path while deciding if it belongs to immutable app resources.
fn prospective_effect_destination(path:&Path)->Result<PathBuf,RegistryError>{
    if path.as_os_str().is_empty(){return Err(RegistryError::Io("Effect directory is empty".into()));}
    let absolute=if path.is_absolute(){path.to_path_buf()}else{std::env::current_dir().map_err(|e|RegistryError::Io(e.to_string()))?.join(path)};
    let mut missing=Vec::new();let mut current=absolute.as_path();
    let existing=loop{match fs::canonicalize(current){
        Ok(value)=>break value,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{
            // Existing dangling aliases must not be treated as prospective files.
            if fs::symlink_metadata(current).is_ok(){return Err(RegistryError::Io("Cannot resolve effect directory alias".into()));}
            let name=current.file_name().ok_or_else(||RegistryError::Io("Cannot resolve effect directory".into()))?;
            if name==".."||name=="."{return Err(RegistryError::Io("Cannot resolve effect directory traversal".into()));}
            missing.push(name.to_os_string());current=current.parent().ok_or_else(||RegistryError::Io("Cannot resolve effect directory parent".into()))?;
        }
        Err(e)=>return Err(RegistryError::Io(format!("Resolve Effects directory: {e}"))),
    }};
    Ok(missing.into_iter().rev().fold(existing,|p,n|p.join(n)))
}
/// App bundles and the bundle source tree are never writable effect roots.
/// Covers a symlink alias, missing descendant, exact same path or ancestor.
/// Other legitimate custom effect directories are not reclassified.
pub fn effect_destination_is_protected(destination:&Path,bundled:Option<&Path>)->Result<bool,RegistryError>{
    let target=prospective_effect_destination(destination)?;
    if target.components().any(|c|c.as_os_str().to_string_lossy().to_ascii_lowercase().ends_with(".app")){return Ok(true);}
    if let Some(source)=bundled{let source=prospective_effect_destination(source)?;if target.starts_with(&source)||source.starts_with(&target){return Ok(true);}}
    Ok(false)
}
fn reject_protected_effect_destination(destination:&Path,bundled:Option<&Path>)->Result<(),RegistryError>{
    if effect_destination_is_protected(destination,bundled)?{return Err(RegistryError::Io("Signed application resources and bundled effect source are read-only; choose a writable Effects directory".into()));}Ok(())
}

/// Refresh bundled packages while preserving packages the user changed or
/// installed independently. Previously copied bundles are owned only when
/// their bytes match the local ownership ledger or an exact historic shipped
/// tree hash. An edited or unrecognized package is left in place and reported
/// as a conflict.
pub fn synchronize_bundled_effect_packages(
    bundled_directory: impl AsRef<Path>,
    destination: impl AsRef<Path>,
) -> Result<BundledEffectPackageSync, RegistryError> {
    synchronize_bundled_effect_packages_with_failpoint(
        bundled_directory.as_ref(),
        destination.as_ref(),
        BundledEffectSyncFailpoint::None,
        &historic_bundled_effect_hashes(),
    )
}

/// Progress is emitted after reading, validating and hashing each shipped
/// package, before its existing installation is reconciled.
pub fn synchronize_bundled_effect_packages_with_progress(
    bundled_directory: impl AsRef<Path>,
    destination: impl AsRef<Path>,
    mut progress: impl FnMut(&str),
) -> Result<BundledEffectPackageSync, RegistryError> {
    synchronize_bundled_effect_packages_reporting(
        bundled_directory.as_ref(), destination.as_ref(), BundledEffectSyncFailpoint::None,
        &historic_bundled_effect_hashes(), &mut progress,
    )
}

/// Explicitly restore one shipped package after preserving the current user
/// copy in a sibling `Effect Package Backups` folder. This is intentionally
/// separate from startup synchronization so customized packages are never
/// replaced without a user action.
pub fn restore_bundled_effect_package(
    bundled_directory: impl AsRef<Path>,
    destination: impl AsRef<Path>,
    plugin_id: &str,
) -> Result<PathBuf, RegistryError> {
    let bundled_directory = bundled_directory.as_ref();
    reject_protected_effect_destination(destination.as_ref(),Some(bundled_directory))?;
    let destination = fs::canonicalize(destination.as_ref())
        .map_err(|error| RegistryError::Io(format!("resolve Effects directory: {error}")))?;
    reject_protected_effect_destination(&destination,Some(bundled_directory))?;
    let installed = discover_installed_effect_packages(&destination)?;
    let current = installed.get(plugin_id).ok_or_else(|| {
        RegistryError::Worker(format!("no installed package found for {plugin_id}"))
    })?;
    if current.len() != 1 {
        return Err(RegistryError::Worker(format!(
            "multiple installed packages use plug-in ID {plugin_id}; resolve the duplicate before restoring"
        )));
    }
    let current = &current[0];

    let mut bundled = None;
    for entry in fs::read_dir(bundled_directory)
        .map_err(|error| RegistryError::Io(format!("read bundled Effects: {error}")))?
    {
        let entry = entry.map_err(|error| RegistryError::Io(error.to_string()))?;
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| RegistryError::Io(error.to_string()))?;
        if !metadata.file_type().is_dir() {
            continue;
        }
        let path = entry.path();
        let bytes = fs::read(path.join(MANIFEST_FILE)).map_err(|error| {
            RegistryError::Worker(format!("read bundled package manifest: {error}"))
        })?;
        let manifest: EffectPluginManifest = serde_json::from_slice(&bytes)
            .map_err(|error| RegistryError::Parse(error.to_string()))?;
        manifest.validate()?;
        if manifest.id == plugin_id {
            if bundled.is_some() {
                return Err(RegistryError::Worker(format!(
                    "multiple bundled packages use plug-in ID {plugin_id}"
                )));
            }
            bundled = Some((path, entry.file_name().to_string_lossy().into_owned()));
        }
    }
    let (source, directory) = bundled.ok_or_else(|| {
        RegistryError::Worker(format!("no bundled package found for {plugin_id}"))
    })?;
    if !valid_package_directory_name(&directory) {
        return Err(RegistryError::InvalidManifest(
            "bundled package directory name is invalid".into(),
        ));
    }
    let bundle_hash = hash_effect_package_tree(&source)?;
    let target = destination.join(&directory);
    if current.path != target && path_entry_exists(&target)? {
        return Err(RegistryError::Worker(format!(
            "cannot restore {plugin_id}: destination {} already exists",
            target.display()
        )));
    }
    let ledger_path = destination.join(BUNDLED_EFFECT_OWNERSHIP_FILE);
    let mut ledger = read_bundled_effect_ownership_ledger(&ledger_path)?;

    let backup_root = destination
        .parent()
        .unwrap_or(&destination)
        .join("Effect Package Backups");
    fs::create_dir_all(&backup_root)
        .map_err(|error| RegistryError::Worker(format!("create package backup folder: {error}")))?;
    let backup = unique_effect_package_path(&backup_root, "", &current.directory);
    copy_and_verify_bundled_effect_tree(&current.path, &backup, &current.tree_sha256)?;

    let stage = unique_effect_package_path(&destination, BUNDLED_EFFECT_STAGE_PREFIX, &directory);
    if let Err(error) = copy_and_verify_bundled_effect_tree(&source, &stage, &bundle_hash) {
        let _ = fs::remove_dir_all(&backup);
        return Err(error);
    }
    let rollback =
        unique_effect_package_path(&destination, BUNDLED_EFFECT_BACKUP_PREFIX, &directory);
    if let Err(error) = fs::rename(&current.path, &rollback) {
        let _ = fs::remove_dir_all(&stage);
        let _ = fs::remove_dir_all(&backup);
        return Err(RegistryError::Worker(format!(
            "stage package for restore: {error}"
        )));
    }
    if let Err(error) = fs::rename(&stage, &target) {
        let rollback_error = fs::rename(&rollback, &current.path);
        let _ = fs::remove_dir_all(&stage);
        if let Err(rollback_error) = rollback_error {
            return Err(RegistryError::Worker(format!(
                "restore failed ({error}); original package remains at {}: {rollback_error}",
                rollback.display()
            )));
        }
        let _ = fs::remove_dir_all(&backup);
        return Err(RegistryError::Worker(format!(
            "install restored package: {error}"
        )));
    }

    ledger.packages.insert(
        plugin_id.to_owned(),
        BundledEffectOwnershipRecord {
            directory: directory.clone(),
            tree_sha256: bundle_hash.clone(),
            pending_tree_sha256: None,
            previous_tree_sha256: None,
        },
    );
    if let Err(error) = write_bundled_effect_ownership_ledger(&ledger_path, &ledger) {
        let rollback_new =
            if hash_effect_package_tree(&target).ok().as_deref() == Some(&bundle_hash) {
                fs::remove_dir_all(&target)
            } else {
                Err(std::io::Error::other(
                    "restored package changed during rollback",
                ))
            };
        let rollback_old = fs::rename(&rollback, &current.path);
        if let Err(rollback_error) = rollback_new {
            return Err(RegistryError::Worker(format!(
                "ownership update failed ({error}); restored package preserved at {} and original at {} because replacement rollback failed: {rollback_error}",
                target.display(),
                rollback.display()
            )));
        }
        if let Err(rollback_error) = rollback_old {
            return Err(RegistryError::Worker(format!(
                "ownership update failed ({error}); original package preserved at {}: {rollback_error}",
                rollback.display()
            )));
        }
        let _ = fs::remove_dir_all(&backup);
        return Err(error);
    }
    if let Err(error) = fs::remove_dir_all(&rollback) {
        // The visible backup is already durable; leave the hidden transaction
        // directory rather than undoing a successful restore without need.
        return Err(RegistryError::Worker(format!(
            "package restored and user copy backed up at {}, but cleanup remains at {}: {error}",
            backup.display(),
            rollback.display()
        )));
    }
    Ok(backup)
}

fn synchronize_bundled_effect_packages_with_failpoint(
    bundled_directory: &Path,
    destination: &Path,
    failpoint: BundledEffectSyncFailpoint,
    historic_hashes: &BTreeMap<(String, String), BTreeSet<String>>,
) -> Result<BundledEffectPackageSync, RegistryError> {
    synchronize_bundled_effect_packages_reporting(bundled_directory,destination,failpoint,historic_hashes, &mut |_| {})
}
fn synchronize_bundled_effect_packages_reporting(
    bundled_directory: &Path,
    destination: &Path,
    failpoint: BundledEffectSyncFailpoint,
    historic_hashes: &BTreeMap<(String, String), BTreeSet<String>>,
    progress: &mut dyn FnMut(&str),
) -> Result<BundledEffectPackageSync, RegistryError> {
    if !bundled_directory.is_dir() {
        return Ok(BundledEffectPackageSync::default());
    }
    reject_protected_effect_destination(destination,Some(bundled_directory))?;
    fs::create_dir_all(destination)
        .map_err(|error| RegistryError::Worker(format!("create Effects directory: {error}")))?;
    let destination = fs::canonicalize(destination)
        .map_err(|error| RegistryError::Worker(format!("resolve Effects directory: {error}")))?;
    reject_protected_effect_destination(&destination,Some(bundled_directory))?;
    let ledger_path = destination.join(BUNDLED_EFFECT_OWNERSHIP_FILE);
    let mut ledger = read_bundled_effect_ownership_ledger(&ledger_path)?;
    let mut installed_by_id = discover_installed_effect_packages(&destination)?;
    let mut packages = fs::read_dir(bundled_directory)
        .map_err(|error| RegistryError::Worker(format!("read bundled Effects: {error}")))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| RegistryError::Worker(format!("list bundled Effects: {error}")))?;
    packages.sort_by_key(|entry| entry.file_name());
    let mut report = BundledEffectPackageSync::default();

    for entry in packages {
        let source = entry.path();
        let source_metadata = fs::symlink_metadata(&source)
            .map_err(|error| RegistryError::Worker(format!("inspect bundled package: {error}")))?;
        if !source_metadata.file_type().is_dir() {
            continue;
        }
        let manifest_path = source.join(MANIFEST_FILE);
        let manifest_bytes = fs::read(&manifest_path).map_err(|error| {
            RegistryError::Worker(format!("read bundled package manifest: {error}"))
        })?;
        if manifest_bytes.len() > 1024 * 1024 {
            return Err(RegistryError::Worker(
                "bundled effect manifest exceeds the 1 MiB limit".into(),
            ));
        }
        let manifest: EffectPluginManifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|error| RegistryError::Parse(error.to_string()))?;
        manifest.validate()?;
        let directory = entry.file_name().to_string_lossy().into_owned();
        if !valid_package_directory_name(&directory) {
            report.conflicts.push(manifest.id.clone());
            continue;
        }
        let bundle_hash = hash_effect_package_tree(&source)?;
        progress(&manifest.id);
        let historical_hashes = historic_hashes.get(&(directory.clone(), manifest.id.clone()));
        let previous_record = ledger.packages.get(&manifest.id).cloned();
        // A process may stop after copying an exact shipped stage but before
        // its first ledger write. Recover only a byte-identical pristine first
        // install, never a changed/unrecognized package or existing target.
        let target = destination.join(&directory);
        let stage = destination.join(format!("{BUNDLED_EFFECT_STAGE_PREFIX}{directory}"));
        let backup = destination.join(format!("{BUNDLED_EFFECT_BACKUP_PREFIX}{directory}"));
        if previous_record.is_none()
            && installed_by_id.get(&manifest.id).is_none_or(Vec::is_empty)
            && !path_entry_exists(&target)? && !path_entry_exists(&backup)?
            && path_entry_exists(&stage)?
            && hash_effect_package_tree(&stage).is_ok_and(|hash|hash==bundle_hash)
        {
            // Journal before rename, exactly like a new package. Subsequent
            // interruption follows the established pending-hash recovery.
            let mut pending=ledger.clone();
            pending.packages.insert(manifest.id.clone(),BundledEffectOwnershipRecord{
                directory:directory.clone(),tree_sha256:String::new(),pending_tree_sha256:Some(bundle_hash.clone()),previous_tree_sha256:None,
            });
            write_bundled_effect_ownership_ledger(&ledger_path,&pending)?;
            fs::rename(&stage,&target).map_err(|e|RegistryError::Worker(format!("install verified interrupted stock stage: {e}")))?;
            let mut committed=pending;
            let record=committed.packages.get_mut(&manifest.id).expect("pending stock record");
            record.tree_sha256=bundle_hash.clone();record.pending_tree_sha256=None;
            write_bundled_effect_ownership_ledger(&ledger_path,&committed)?;
            ledger=committed;
            report.installed.push(manifest.id.clone());
            installed_by_id=discover_installed_effect_packages(&destination)?;
            installed_by_id.remove(&manifest.id);
            continue;
        }
        match recover_bundled_effect_interruption(
            &destination,
            &directory,
            &manifest.id,
            previous_record.as_ref(),
            historical_hashes,
            &mut ledger,
            &ledger_path,
        )? {
            InterruptedEffectRecovery::Conflict => {
                report.conflicts.push(manifest.id);
                continue;
            }
            InterruptedEffectRecovery::Recovered => {
                installed_by_id = discover_installed_effect_packages(&destination)?;
            }
            InterruptedEffectRecovery::None => {}
        }
        let same_id = installed_by_id.remove(&manifest.id).unwrap_or_default();
        let target = destination.join(&directory);

        if same_id.len() > 1 {
            report.conflicts.push(manifest.id);
            continue;
        }

        let current = same_id.into_iter().next();
        let Some(current) = current else {
            if path_entry_exists(&target)? {
                report.conflicts.push(manifest.id);
                continue;
            }
            let temp = destination.join(format!("{BUNDLED_EFFECT_STAGE_PREFIX}{directory}"));
            if path_entry_exists(&temp)? {
                report.conflicts.push(manifest.id);
                continue;
            }
            copy_and_verify_bundled_effect_tree(&source, &temp, &bundle_hash)?;
            let mut pending_ledger = ledger.clone();
            pending_ledger.packages.insert(
                manifest.id.clone(),
                BundledEffectOwnershipRecord {
                    directory: directory.clone(),
                    tree_sha256: String::new(),
                    pending_tree_sha256: Some(bundle_hash.clone()),
                    previous_tree_sha256: None,
                },
            );
            if let Err(error) = write_bundled_effect_ownership_ledger(&ledger_path, &pending_ledger)
            {
                let _ = fs::remove_dir_all(&temp);
                return Err(error);
            }
            if let Err(error) = fs::rename(&temp, &target) {
                let _ = fs::remove_dir_all(&temp);
                let rollback = write_bundled_effect_ownership_ledger(&ledger_path, &ledger);
                if let Err(rollback) = rollback {
                    return Err(RegistryError::Worker(format!(
                        "package install failed ({error}); ownership ledger recovery also failed: {rollback}"
                    )));
                }
                return Err(RegistryError::Worker(format!(
                    "install bundled effect package: {error}"
                )));
            }
            if failpoint == BundledEffectSyncFailpoint::BeforeLedgerCommit {
                return Err(RegistryError::Worker(
                    "simulated bundled package install interruption".into(),
                ));
            }
            let mut next_ledger = ledger.clone();
            next_ledger.packages.insert(
                manifest.id.clone(),
                BundledEffectOwnershipRecord {
                    directory: directory.clone(),
                    tree_sha256: bundle_hash.clone(),
                    pending_tree_sha256: None,
                    previous_tree_sha256: None,
                },
            );
            if let Err(error) = write_bundled_effect_ownership_ledger(&ledger_path, &next_ledger) {
                let remove = fs::remove_dir_all(&target);
                let rollback = write_bundled_effect_ownership_ledger(&ledger_path, &ledger);
                if let Err(remove) = remove {
                    return Err(RegistryError::Worker(format!(
                        "ownership commit failed ({error}); failed to remove newly installed package: {remove}"
                    )));
                }
                if let Err(rollback) = rollback {
                    return Err(RegistryError::Worker(format!(
                        "ownership commit failed ({error}); failed to restore ledger: {rollback}"
                    )));
                }
                return Err(error);
            }
            ledger = next_ledger;
            installed_by_id.insert(
                manifest.id.clone(),
                vec![DiscoveredInstalledPackage {
                    directory,
                    path: target,
                    tree_sha256: bundle_hash,
                }],
            );
            report.installed.push(manifest.id);
            continue;
        };

        if current.tree_sha256 == bundle_hash {
            let mut next_ledger = ledger.clone();
            next_ledger.packages.insert(
                manifest.id.clone(),
                BundledEffectOwnershipRecord {
                    directory: current.directory,
                    tree_sha256: bundle_hash,
                    pending_tree_sha256: None,
                    previous_tree_sha256: None,
                },
            );
            if next_ledger != ledger {
                write_bundled_effect_ownership_ledger(&ledger_path, &next_ledger)?;
                ledger = next_ledger;
            }
            continue;
        }

        let prior_record = ledger.packages.get(&manifest.id);
        let explicitly_owned = prior_record.is_some_and(|record| {
            record.directory == current.directory && record.tree_sha256 == current.tree_sha256
        });
        let historic_shipped = historic_hashes
            .get(&(current.directory.clone(), manifest.id.clone()))
            .is_some_and(|hashes| hashes.contains(&current.tree_sha256));
        if !explicitly_owned && !historic_shipped {
            report.conflicts.push(manifest.id);
            continue;
        }
        if current.path != target && path_entry_exists(&target)? {
            report.conflicts.push(manifest.id);
            continue;
        }

        let backup = destination.join(format!("{BUNDLED_EFFECT_BACKUP_PREFIX}{directory}"));
        let stage = destination.join(format!("{BUNDLED_EFFECT_STAGE_PREFIX}{directory}"));
        if path_entry_exists(&backup)? || path_entry_exists(&stage)? {
            report.conflicts.push(manifest.id);
            continue;
        }
        copy_and_verify_bundled_effect_tree(&source, &stage, &bundle_hash)?;
        let mut pending_ledger = ledger.clone();
        pending_ledger.packages.insert(
            manifest.id.clone(),
            BundledEffectOwnershipRecord {
                directory: directory.clone(),
                tree_sha256: current.tree_sha256.clone(),
                pending_tree_sha256: Some(bundle_hash.clone()),
                previous_tree_sha256: None,
            },
        );
        if let Err(error) = write_bundled_effect_ownership_ledger(&ledger_path, &pending_ledger) {
            let _ = fs::remove_dir_all(&stage);
            return Err(error);
        }
        if let Err(error) = fs::rename(&current.path, &backup) {
            let _ = fs::remove_dir_all(&stage);
            let rollback = write_bundled_effect_ownership_ledger(&ledger_path, &ledger);
            if let Err(rollback) = rollback {
                return Err(RegistryError::Worker(format!(
                    "could not stage previous package ({error}); could not restore ownership ledger: {rollback}"
                )));
            }
            return Err(RegistryError::Worker(format!(
                "stage previous bundled effect: {error}"
            )));
        }
        if failpoint == BundledEffectSyncFailpoint::AfterBackupRename {
            return Err(RegistryError::Worker(
                "simulated bundled package upgrade interruption".into(),
            ));
        }
        if let Err(error) = fs::rename(&stage, &target) {
            let rollback_package = fs::rename(&backup, &current.path);
            let rollback_ledger = write_bundled_effect_ownership_ledger(&ledger_path, &ledger);
            if let Err(rollback) = rollback_package {
                return Err(RegistryError::Worker(format!(
                    "updated package install failed ({error}); prior package is preserved at {} because rollback failed: {rollback}",
                    backup.display()
                )));
            }
            let _ = fs::remove_dir_all(&stage);
            if let Err(rollback) = rollback_ledger {
                return Err(RegistryError::Worker(format!(
                    "updated package install failed ({error}); prior package restored but ownership ledger rollback failed: {rollback}"
                )));
            }
            return Err(RegistryError::Worker(format!(
                "install updated bundled effect: {error}"
            )));
        }
        let mut next_ledger = ledger.clone();
        next_ledger.packages.insert(
            manifest.id.clone(),
            BundledEffectOwnershipRecord {
                directory: directory.clone(),
                tree_sha256: bundle_hash,
                pending_tree_sha256: None,
                previous_tree_sha256: Some(current.tree_sha256.clone()),
            },
        );
        if failpoint == BundledEffectSyncFailpoint::BeforeLedgerCommit {
            return Err(RegistryError::Worker(
                "simulated bundled package ledger interruption".into(),
            ));
        }
        if let Err(error) = write_bundled_effect_ownership_ledger(&ledger_path, &next_ledger) {
            let rollback_package = rollback_bundled_effect_replacement(
                &target,
                &backup,
                &current.path,
                next_ledger.packages[&manifest.id].tree_sha256.as_str(),
            );
            let rollback_ledger = write_bundled_effect_ownership_ledger(&ledger_path, &ledger);
            if let Err(rollback) = rollback_package {
                return Err(RegistryError::Worker(format!(
                    "ownership commit failed ({error}); prior package preserved at {} but rollback failed: {rollback}",
                    backup.display()
                )));
            }
            if let Err(rollback) = rollback_ledger {
                return Err(RegistryError::Worker(format!(
                    "ownership commit failed ({error}); package restored but ledger rollback failed: {rollback}"
                )));
            }
            return Err(error);
        }
        let backup_removed = if let Err(error) = fs::remove_dir_all(&backup) {
            report.conflicts.push(format!(
                "{} (updated; prior package backup remains at {}: {error})",
                manifest.id,
                backup.display()
            ));
            false
        } else {
            true
        };
        ledger = next_ledger;
        if backup_removed {
            finish_effect_backup_cleanup(
                &destination,
                &manifest.id,
                &directory,
                &mut ledger,
                &ledger_path,
            )?;
        }
        report.updated.push(manifest.id);
    }
    report.installed.sort();
    report.updated.sort();
    report.conflicts.sort();
    Ok(report)
}

fn read_bundled_effect_ownership_ledger(
    path: &Path,
) -> Result<BundledEffectOwnershipLedger, RegistryError> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(BundledEffectOwnershipLedger::default())
        }
        Err(error) => Err(RegistryError::Io(format!("{}: {error}", path.display()))),
        Ok(metadata) if metadata.file_type().is_file() => {
            if metadata.len() > MAX_BUNDLED_OWNERSHIP_BYTES {
                return Err(RegistryError::InvalidManifest(
                    "bundled effect ownership ledger exceeds its size limit".into(),
                ));
            }
            let bytes = fs::read(path).map_err(|error| RegistryError::Io(error.to_string()))?;
            let ledger: BundledEffectOwnershipLedger =
                serde_json::from_slice(&bytes).map_err(|error| {
                    RegistryError::InvalidManifest(format!("invalid ownership ledger: {error}"))
                })?;
            if ledger.schema_version != 1 {
                return Err(RegistryError::InvalidManifest(
                    "unsupported bundled effect ownership ledger version".into(),
                ));
            }
            for (id, record) in &ledger.packages {
                if !valid_plugin_id(id)
                    || !valid_package_directory_name(&record.directory)
                    || (!record.tree_sha256.is_empty() && !valid_sha256_hex(&record.tree_sha256))
                    || record
                        .pending_tree_sha256
                        .as_ref()
                        .is_some_and(|hash| !valid_sha256_hex(hash))
                    || record
                        .previous_tree_sha256
                        .as_ref()
                        .is_some_and(|hash| !valid_sha256_hex(hash))
                    || (record.tree_sha256.is_empty() && record.pending_tree_sha256.is_none())
                {
                    return Err(RegistryError::InvalidManifest(
                        "invalid bundled effect ownership record".into(),
                    ));
                }
            }
            Ok(ledger)
        }
        Ok(_) => Err(RegistryError::InvalidManifest(
            "bundled effect ownership ledger must be a regular file".into(),
        )),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InterruptedEffectRecovery {
    None,
    Recovered,
    Conflict,
}

fn recover_bundled_effect_interruption(
    destination: &Path,
    directory: &str,
    id: &str,
    record: Option<&BundledEffectOwnershipRecord>,
    historical_hashes: Option<&BTreeSet<String>>,
    ledger: &mut BundledEffectOwnershipLedger,
    ledger_path: &Path,
) -> Result<InterruptedEffectRecovery, RegistryError> {
    let target = destination.join(directory);
    let backup = destination.join(format!("{BUNDLED_EFFECT_BACKUP_PREFIX}{directory}"));
    let stage = destination.join(format!("{BUNDLED_EFFECT_STAGE_PREFIX}{directory}"));
    let has_backup = path_entry_exists(&backup)?;
    let has_stage = path_entry_exists(&stage)?;
    let pending_hash = record.and_then(|record| record.pending_tree_sha256.as_deref());
    let previous_hash = record.and_then(|record| record.previous_tree_sha256.as_deref());

    if !has_backup && !has_stage && pending_hash.is_none() && previous_hash.is_none() {
        return Ok(InterruptedEffectRecovery::None);
    }
    let Some(record) = record else {
        return Ok(InterruptedEffectRecovery::Conflict);
    };
    if record.directory != directory {
        return Ok(InterruptedEffectRecovery::Conflict);
    }

    let target_hash = if path_entry_exists(&target)? {
        match hash_effect_package_tree(&target) {
            Ok(hash) => Some(hash),
            Err(_) => return Ok(InterruptedEffectRecovery::Conflict),
        }
    } else {
        None
    };
    let backup_hash = if has_backup {
        match hash_effect_package_tree(&backup) {
            Ok(hash) => Some(hash),
            Err(_) => return Ok(InterruptedEffectRecovery::Conflict),
        }
    } else {
        None
    };
    let stage_hash = if has_stage {
        match hash_effect_package_tree(&stage) {
            Ok(hash) => Some(hash),
            Err(_) => return Ok(InterruptedEffectRecovery::Conflict),
        }
    } else {
        None
    };

    if let Some(pending_hash) = pending_hash {
        let old_hash = (!record.tree_sha256.is_empty()).then_some(record.tree_sha256.as_str());
        let backup_is_previous = backup_hash.as_deref().is_some_and(|hash| {
            Some(hash) == old_hash || historical_hashes.is_some_and(|set| set.contains(hash))
        });

        if target_hash.as_deref() == Some(pending_hash) {
            if has_backup && !backup_is_previous {
                return Ok(InterruptedEffectRecovery::Conflict);
            }
            let mut committed = ledger.clone();
            committed.packages.insert(
                id.to_owned(),
                BundledEffectOwnershipRecord {
                    directory: directory.to_owned(),
                    tree_sha256: pending_hash.to_owned(),
                    pending_tree_sha256: None,
                    previous_tree_sha256: backup_hash.clone(),
                },
            );
            write_bundled_effect_ownership_ledger(ledger_path, &committed)?;
            *ledger = committed;
            if has_backup {
                fs::remove_dir_all(&backup).map_err(|error| {
                    RegistryError::Worker(format!(
                        "updated effect is owned but prior package backup remains at {}: {error}",
                        backup.display()
                    ))
                })?;
            }
            finish_effect_backup_cleanup(destination, id, directory, ledger, ledger_path)?;
            return Ok(InterruptedEffectRecovery::Recovered);
        }

        if target_hash.as_deref() == old_hash && !has_backup {
            if has_stage {
                if stage_hash.as_deref() != Some(pending_hash) {
                    return Ok(InterruptedEffectRecovery::Conflict);
                }
                fs::remove_dir_all(&stage).map_err(|error| {
                    RegistryError::Worker(format!("remove verified staged update: {error}"))
                })?;
            }
            let mut rolled_back = ledger.clone();
            if old_hash.is_some() {
                let restored = rolled_back.packages.get_mut(id).expect("record exists");
                restored.pending_tree_sha256 = None;
                restored.previous_tree_sha256 = None;
            } else {
                rolled_back.packages.remove(id);
            }
            write_bundled_effect_ownership_ledger(ledger_path, &rolled_back)?;
            *ledger = rolled_back;
            return Ok(InterruptedEffectRecovery::Recovered);
        }

        if target_hash.is_none() && backup_is_previous {
            fs::rename(&backup, &target).map_err(|error| {
                RegistryError::Worker(format!(
                    "restore interrupted package from {}: {error}",
                    backup.display()
                ))
            })?;
            if has_stage {
                if stage_hash.as_deref() != Some(pending_hash) {
                    return Err(RegistryError::Worker(format!(
                        "prior package restored, but unrecognized staged package remains at {}",
                        stage.display()
                    )));
                }
                fs::remove_dir_all(&stage).map_err(|error| {
                    RegistryError::Worker(format!("remove verified staged update: {error}"))
                })?;
            }
            let mut rolled_back = ledger.clone();
            let restored = rolled_back.packages.get_mut(id).expect("record exists");
            restored.pending_tree_sha256 = None;
            restored.previous_tree_sha256 = None;
            write_bundled_effect_ownership_ledger(ledger_path, &rolled_back)?;
            *ledger = rolled_back;
            return Ok(InterruptedEffectRecovery::Recovered);
        }

        if target_hash.is_none()
            && old_hash.is_none()
            && stage_hash.as_deref() == Some(pending_hash)
        {
            fs::rename(&stage, &target).map_err(|error| {
                RegistryError::Worker(format!("finish interrupted first install: {error}"))
            })?;
            let mut committed = ledger.clone();
            committed.packages.insert(
                id.to_owned(),
                BundledEffectOwnershipRecord {
                    directory: directory.to_owned(),
                    tree_sha256: pending_hash.to_owned(),
                    pending_tree_sha256: None,
                    previous_tree_sha256: None,
                },
            );
            write_bundled_effect_ownership_ledger(ledger_path, &committed)?;
            *ledger = committed;
            return Ok(InterruptedEffectRecovery::Recovered);
        }
        return Ok(InterruptedEffectRecovery::Conflict);
    }

    if previous_hash.is_some() {
        if target_hash.as_deref() != Some(record.tree_sha256.as_str()) {
            return Ok(InterruptedEffectRecovery::Conflict);
        }
        if has_backup {
            if backup_hash.as_deref() != previous_hash {
                return Ok(InterruptedEffectRecovery::Conflict);
            }
            fs::remove_dir_all(&backup).map_err(|error| {
                RegistryError::Worker(format!("remove verified old effect backup: {error}"))
            })?;
        }
        finish_effect_backup_cleanup(destination, id, directory, ledger, ledger_path)?;
        return Ok(InterruptedEffectRecovery::Recovered);
    }

    Ok(InterruptedEffectRecovery::Conflict)
}

fn finish_effect_backup_cleanup(
    _destination: &Path,
    id: &str,
    _directory: &str,
    ledger: &mut BundledEffectOwnershipLedger,
    ledger_path: &Path,
) -> Result<(), RegistryError> {
    if ledger
        .packages
        .get(id)
        .is_some_and(|record| record.previous_tree_sha256.is_some())
    {
        let mut finished = ledger.clone();
        if let Some(record) = finished.packages.get_mut(id) {
            record.previous_tree_sha256 = None;
        }
        write_bundled_effect_ownership_ledger(ledger_path, &finished)?;
        *ledger = finished;
    }
    Ok(())
}

fn write_bundled_effect_ownership_ledger(
    path: &Path,
    ledger: &BundledEffectOwnershipLedger,
) -> Result<(), RegistryError> {
    let parent = path
        .parent()
        .ok_or_else(|| RegistryError::Io("ownership ledger has no parent".into()))?;
    let bytes = serde_json::to_vec_pretty(ledger)
        .map_err(|error| RegistryError::InvalidManifest(error.to_string()))?;
    if bytes.len() as u64 > MAX_BUNDLED_OWNERSHIP_BYTES {
        return Err(RegistryError::InvalidManifest(
            "bundled effect ownership ledger exceeds its size limit".into(),
        ));
    }
    let temporary = unique_effect_package_path(parent, ".aetherflow-ledger-stage-", "ledger");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| RegistryError::Worker(format!("create ownership ledger temp: {error}")))?;
    if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
        let _ = fs::remove_file(&temporary);
        return Err(RegistryError::Worker(format!(
            "write ownership ledger: {error}"
        )));
    }
    drop(file);
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(RegistryError::Worker(format!(
            "commit ownership ledger: {error}"
        )));
    }
    if let Ok(directory) = fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    Ok(())
}

fn discover_installed_effect_packages(
    directory: &Path,
) -> Result<BTreeMap<String, Vec<DiscoveredInstalledPackage>>, RegistryError> {
    let mut found: BTreeMap<String, Vec<DiscoveredInstalledPackage>> = BTreeMap::new();
    for entry in fs::read_dir(directory)
        .map_err(|error| RegistryError::Io(format!("{}: {error}", directory.display())))?
    {
        let entry = entry.map_err(|error| RegistryError::Io(error.to_string()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(BUNDLED_EFFECT_STAGE_PREFIX)
            || name.starts_with(BUNDLED_EFFECT_BACKUP_PREFIX)
            || name.starts_with(".aetherflow-ledger-stage-")
        {
            continue;
        }
        let path = entry.path();
        let metadata =
            fs::symlink_metadata(&path).map_err(|error| RegistryError::Io(error.to_string()))?;
        if !metadata.file_type().is_dir() {
            continue;
        }
        let manifest_path = path.join(MANIFEST_FILE);
        let Ok(manifest_bytes) = fs::read(&manifest_path) else {
            continue;
        };
        if manifest_bytes.len() > 1024 * 1024 {
            continue;
        }
        let Ok(manifest) = serde_json::from_slice::<EffectPluginManifest>(&manifest_bytes) else {
            continue;
        };
        if manifest.validate().is_err() {
            continue;
        }
        match hash_effect_package_tree(&path) {
            Ok(tree_sha256) => {
                found
                    .entry(manifest.id)
                    .or_default()
                    .push(DiscoveredInstalledPackage {
                        directory: name,
                        path,
                        tree_sha256,
                    })
            }
            Err(_) => found
                .entry(manifest.id)
                .or_default()
                .push(DiscoveredInstalledPackage {
                    directory: name,
                    path,
                    tree_sha256: String::new(),
                }),
        }
    }
    Ok(found)
}

fn hash_effect_package_tree(root: &Path) -> Result<String, RegistryError> {
    let root_metadata = fs::symlink_metadata(root)
        .map_err(|error| RegistryError::Io(format!("{}: {error}", root.display())))?;
    if !root_metadata.file_type().is_dir() {
        return Err(RegistryError::InvalidManifest(
            "effect package root must be a real directory".into(),
        ));
    }
    let mut entries = Vec::new();
    let mut pending = vec![PathBuf::new()];
    let mut total_bytes = 0_u64;
    while let Some(relative) = pending.pop() {
        let path = root.join(&relative);
        let mut children = fs::read_dir(&path)
            .map_err(|error| RegistryError::Io(format!("{}: {error}", path.display())))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| RegistryError::Io(error.to_string()))?;
        children.sort_by_key(|entry| entry.file_name());
        for child in children {
            let child_relative = relative.join(child.file_name());
            let child_path = child.path();
            let metadata = fs::symlink_metadata(&child_path)
                .map_err(|error| RegistryError::Io(error.to_string()))?;
            if metadata.file_type().is_symlink() {
                return Err(RegistryError::InvalidManifest(
                    "effect package tree cannot contain symlinks".into(),
                ));
            }
            if metadata.file_type().is_dir() {
                entries.push((child_relative.clone(), true, 0_u64));
                pending.push(child_relative);
            } else if metadata.file_type().is_file() {
                total_bytes = total_bytes.saturating_add(metadata.len());
                if total_bytes > 128 * 1024 * 1024 {
                    return Err(RegistryError::InvalidManifest(
                        "effect package tree exceeds the 128 MiB limit".into(),
                    ));
                }
                entries.push((child_relative, false, metadata.len()));
            } else {
                return Err(RegistryError::InvalidManifest(
                    "effect package tree contains a special file".into(),
                ));
            }
            if entries.len() > MAX_PACKAGE_TREE_ENTRIES {
                return Err(RegistryError::InvalidManifest(
                    "effect package tree contains too many entries".into(),
                ));
            }
        }
    }
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let mut bytes =
        Vec::with_capacity(total_bytes.min(128 * 1024 * 1024) as usize + entries.len() * 16);
    for (relative, is_directory, length) in entries {
        let name = relative
            .to_str()
            .ok_or_else(|| {
                RegistryError::InvalidManifest("effect package path is not valid UTF-8".into())
            })?
            .replace('\\', "/");
        let name_bytes = name.as_bytes();
        bytes.push(if is_directory { b'D' } else { b'F' });
        bytes.extend_from_slice(&(name_bytes.len() as u32).to_be_bytes());
        bytes.extend_from_slice(name_bytes);
        if is_directory {
            bytes.extend_from_slice(&0_u64.to_be_bytes());
        } else {
            bytes.extend_from_slice(&length.to_be_bytes());
            let mut file = fs::File::open(root.join(relative))
                .map_err(|error| RegistryError::Io(error.to_string()))?;
            file.read_to_end(&mut bytes)
                .map_err(|error| RegistryError::Io(error.to_string()))?;
        }
    }
    Ok(hex_digest(crate::particle_bake::sha256(&bytes)))
}

fn hex_digest(value: [u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(64);
    for byte in value {
        result.push(HEX[(byte >> 4) as usize] as char);
        result.push(HEX[(byte & 15) as usize] as char);
    }
    result
}

fn valid_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_plugin_id(value: &str) -> bool {
    value.len() <= 160
        && value.contains('.')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn valid_gpu_shader_path(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value.starts_with('.')
        && value.ends_with(".wgsl")
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn valid_wgsl_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().enumerate().all(|(index, byte)| {
            if index == 0 {
                byte.is_ascii_alphabetic() || byte == b'_'
            } else {
                byte.is_ascii_alphanumeric() || byte == b'_'
            }
        })
}

fn valid_package_directory_name(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value.len() <= 255
        && !value.starts_with('.')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn path_entry_exists(path: &Path) -> Result<bool, RegistryError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(RegistryError::Io(format!("{}: {error}", path.display()))),
    }
}

fn rollback_bundled_effect_replacement(
    target: &Path,
    backup: &Path,
    previous_path: &Path,
    expected_new_hash: &str,
) -> Result<(), RegistryError> {
    if path_entry_exists(target)? {
        let current_hash = hash_effect_package_tree(target)?;
        if current_hash != expected_new_hash {
            return Err(RegistryError::Worker(format!(
                "updated package at {} changed during rollback; preserving it and backup at {}",
                target.display(),
                backup.display()
            )));
        }
        fs::remove_dir_all(target).map_err(|error| {
            RegistryError::Worker(format!(
                "remove staged replacement during rollback: {error}"
            ))
        })?;
    }
    fs::rename(backup, previous_path).map_err(|error| {
        RegistryError::Worker(format!(
            "restore previous package from {} to {}: {error}",
            backup.display(),
            previous_path.display()
        ))
    })
}

fn unique_effect_package_path(parent: &Path, prefix: &str, name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    parent.join(format!("{prefix}{name}-{}-{nanos}", std::process::id()))
}

fn copy_and_verify_bundled_effect_tree(
    source: &Path,
    destination: &Path,
    expected_hash: &str,
) -> Result<(), RegistryError> {
    fs::create_dir(destination).map_err(|error| {
        RegistryError::Worker(format!("create staged package directory: {error}"))
    })?;
    let mut copied_bytes = 0_u64;
    if let Err(error) = copy_package_tree(source, destination, &mut copied_bytes) {
        let _ = fs::remove_dir_all(destination);
        return Err(error);
    }
    match hash_effect_package_tree(destination) {
        Ok(actual) if actual == expected_hash => Ok(()),
        Ok(_) => {
            let _ = fs::remove_dir_all(destination);
            Err(RegistryError::Worker(
                "staged bundled effect hash mismatch".into(),
            ))
        }
        Err(error) => {
            let _ = fs::remove_dir_all(destination);
            Err(error)
        }
    }
}

fn historic_bundled_effect_hashes() -> BTreeMap<(String, String), BTreeSet<String>> {
    [
        // Exact signed R53 edge-distance Voronoi package, before cell fill.
        ("external-builtin-voronoi","com.aetherflow.builtin.voronoi-noise","090f2830bb077e25f91441150d8027edc6348131715d70610a1d5252d859ac4c"),
        // Exact original nearest-point Voronoi package shipped in Review 52.
        ("external-builtin-voronoi","com.aetherflow.builtin.voronoi-noise","80c22b86a441339b05905b1330492bcd265bf7c1f7a9a91b291312c16a5c0762"),
        // Full package-tree digests generated from prior bundled app payloads
        // 1.02.15 through 1.02.21. The entries below were byte-identical in
        // each of those seven captured payloads. Directory is part of the key
        // so renamed packages are only recognized at their historical path.
        (
            "camera-solver-job",
            "com.aetherflow.builtin.camera-tracker",
            "9165f968305b0eae35c0c0eb024747a682b25f9c3992a54fb22a3ab5968c468c",
        ),
        (
            "external-builtin-gradient",
            "com.aetherflow.builtin.gradient",
            "b28412680abb4bcfda96d9a53fc071c4d4546d61678fa823541983a16b33949f",
        ),
        (
            "external-builtin-glow",
            "com.aetherflow.builtin.glow",
            "2d62542eef257114aeda928acf82f37353bfd273ee3bde3617e0bbe44a305923",
        ),
        (
            "external-builtin-particles",
            "com.aetherflow.builtin.particles",
            "53629632977abeb8d389397f1fa462858f0cb877cc4fd2c5b111f7cadb7176f8",
        ),
        (
            "external-builtin-turbulence",
            "com.aetherflow.builtin.turbulence-noise",
            "51cf8e4d9e0afe8d7785793c375f9fad2653198671a584a9abecffdc6810ae54",
        ),
        (
            "external-builtin-voronoi",
            "com.aetherflow.builtin.voronoi-noise",
            "351ab8440bf2886b9875de9aa4b97df53beb26a8883d4568d5343547c6ee5b1b",
        ),
        // These exact trees are present in the immutable 1.02.21 captured
        // Effects folder. Their workers were subsequently optimized, so the
        // current bundle has different hashes; recognize only these captured
        // versions as managed upgrade sources.
        (
            "external-builtin-wave",
            "com.aetherflow.builtin.wave-distort",
            "785596cbc39f8ed0dd62496b257a8a360960170ce6f3eebae59676e0c39196bd",
        ),
        (
            "external-hue",
            "studio.aetherflow.hue",
            "ac1ca417c4cfa91f51609a9b153b5db145026519fbaee3c33b259e49b0be98fa",
        ),
        (
            "external-color-gain",
            "studio.aetherflow.color-gain",
            "b1963cf550341dc768bc83451cb24553913b054f5bd82829ed0944a6d91d025a",
        ),
        (
            "external-contrast",
            "studio.aetherflow.contrast",
            "96f0811fce7bb052f231e5df3ec4594f7575fc60becd14176d59cb3ae017331d",
        ),
        (
            "external-curves",
            "studio.aetherflow.curves",
            "51dd3c50ac41f8c50f59ded371ac08dbcde2ec109199897996feba4a614acc27",
        ),
        (
            "external-grayscale",
            "studio.aetherflow.grayscale",
            "a6de149b33375a23b130dd56e39bd76e0a0428ea8a07d553e3c8a8251904e8c5",
        ),
        (
            "external-invert",
            "studio.aetherflow.invert",
            "9b5ed59fc455586d8b064c9068889c37e343dbcd3eba4a6b9d210077f93e4bd9",
        ),
        (
            "external-tint",
            "studio.aetherflow.tint",
            "1bce9bdcefe7e22474353ae516d7e81d62532b4a5f08fa7ffa37077fce9e0da4",
        ),
        // Exact package trees captured immediately before the Levels and
        // Hue/Saturation GPU migration. Only these unmodified trees are
        // eligible for the managed bundle upgrade; customized trees conflict.
        (
            "external-levels",
            "studio.aetherflow.levels",
            "4f4cf5bacc9b2ba0a8f23b2fa33ba329d8f4284ce7acaf5f417bb85e563feadd",
        ),
        (
            "external-hue-saturation",
            "studio.aetherflow.hue-saturation",
            "19e405fc5835ebae466ae1e15defc99afced6f06ec371579cd4d1e478533b4a7",
        ),
        // Current CPU package trees captured before the initial WGSL package
        // migration. Sets retain older release hashes above as well.
        (
            "channel-gain",
            "studio.example.channel-gain",
            "9998c1f0a0531bbdaa83b80ee24b19ee4bfa4680a35986667938ba0e12136e6b",
        ),
        (
            "channel-gain-persistent",
            "studio.example.channel-gain-persistent",
            "1774541e86368032a038151fac600bf2c2f45178e02f989efe2cb15696e4fd84",
        ),
        (
            "external-color-gain",
            "studio.aetherflow.color-gain",
            "b1963cf550341dc768bc83451cb24553913b054f5bd82829ed0944a6d91d025a",
        ),
        (
            "external-exposure",
            "studio.aetherflow.exposure",
            "34037ee71a557cd6b108100181bfb99c94ee975dac2aa9e8e676333139b6156b",
        ),
        (
            "external-grayscale",
            "studio.aetherflow.grayscale",
            "a6de149b33375a23b130dd56e39bd76e0a0428ea8a07d553e3c8a8251904e8c5",
        ),
        (
            "external-invert",
            "studio.aetherflow.invert",
            "9b5ed59fc455586d8b064c9068889c37e343dbcd3eba4a6b9d210077f93e4bd9",
        ),
        (
            "external-contrast",
            "studio.aetherflow.contrast",
            "96f0811fce7bb052f231e5df3ec4594f7575fc60becd14176d59cb3ae017331d",
        ),
        (
            "external-saturation",
            "studio.aetherflow.saturation",
            "48981f5e365e897b6b4bfd4176a4282b07ab7fea6446ab9fffd5f9a450792905",
        ),
        (
            "external-hue",
            "studio.aetherflow.hue",
            "0af4fce698b2389c2fa0c612e48dcec8c30cc5c284c4f3986c26d9ff617e7d20",
        ),
        (
            "external-tint",
            "studio.aetherflow.tint",
            "1bce9bdcefe7e22474353ae516d7e81d62532b4a5f08fa7ffa37077fce9e0da4",
        ),
        (
            "external-curves",
            "studio.aetherflow.curves",
            "8f515913a6a0815869bcf591853aba744889496f35844c57c7b868ab52f1ebb3",
        ),
        (
            "external-box-blur",
            "com.aetherflow.example.box-blur",
            "f0bd00607c4536652be7c19f3c0a0de7c5ea28b05bbcdd816dd06da46f1d1d31",
        ),
        (
            "external-builtin-blur",
            "com.aetherflow.builtin.blur",
            "e8413ebe342fe2d913d1a2637732dda98b5a2ef8ba33458f5ecdcb2c82aa15c8",
        ),
        (
            "external-builtin-chroma-key",
            "com.aetherflow.builtin.chroma-key",
            "c1ec5eb2a03714b16a984a56e87b9c626a33c3b55568496fb7212481cde48f0f",
        ),
        (
            "external-builtin-fractal_distort",
            "com.aetherflow.builtin.fractal-distort",
            "104bab946941186c49b7881a8a46da9a4b8ba4988f9e38df7fb3c5ba93ba5df3",
        ),
        (
            "external-builtin-glow",
            "com.aetherflow.builtin.glow",
            "eb87786484891ac7f530070a821677a9e3939c27b4036f5c1bd4d57c14e56ee2",
        ),
        (
            "external-builtin-gradient",
            "com.aetherflow.builtin.gradient",
            "adb37acd3fd9a62c8238625fc92b107ea16bf63c3e31e0b46af90cbdc15bd295",
        ),
        (
            "external-builtin-gradient",
            "com.aetherflow.builtin.gradient",
            "126bed3aad2b2575a37ce14ad2249cdf320407543381b7d4b13a511c48d1549c",
        ),
        (
            "external-builtin-luma-key",
            "com.aetherflow.builtin.luma-key",
            "3aa6bf256fa012a86374dc2991aa36f1387db1ac3f1c571f644b243a610f0b3c",
        ),
        (
            "external-builtin-particles",
            "com.aetherflow.builtin.particles",
            "cf162fd8f5387bfa4ac1c437c806f425964b673fef6c48f44619c5de2852c750",
        ),
        (
            "external-builtin-turbulence",
            "com.aetherflow.builtin.turbulence-noise",
            "ff1fcf62d0ef24b43b8ea2b88ea28dc416e2471856a2a23127843e9fc3975899",
        ),
        (
            "external-builtin-turbulence_distort",
            "com.aetherflow.builtin.turbulence-distort",
            "cb497d14dc04b6e57dfd671fd28d5850cded145fda455924b8a8c695a25f3431",
        ),
        (
            "external-builtin-voronoi",
            "com.aetherflow.builtin.voronoi-noise",
            "29225243cf8531b846a9209958f4c154bf2348f465ff9f3f919cf2e98a9232eb",
        ),
        (
            "external-builtin-wave",
            "com.aetherflow.builtin.wave-distort",
            "10f99f21f22e58dbfcd98a10494e22e3f47d55de895d92ff4523c93b0839a821",
        ),
        (
            "roto-brush",
            "com.aetherflow.builtin.roto-brush",
            "d09e98077fdb6a3d6936f2452dc0bf714c5d039aa878551fb9af50cfc5486578",
        ),
    ]
    .into_iter()
    .fold(BTreeMap::new(), |mut hashes, (directory, id, hash)| {
        hashes
            .entry((directory.to_owned(), id.to_owned()))
            .or_insert_with(BTreeSet::new)
            .insert(hash.to_owned());
        hashes
    })
}

/// Copy bundled packages into the user's discoverable Effects folder without
/// enabling or executing them. Existing user package directories are never
/// overwritten; callers still require explicit trust before workers run.
pub fn install_missing_effect_packages(
    bundled_directory: impl AsRef<Path>,
    destination: impl AsRef<Path>,
) -> Result<Vec<String>, RegistryError> {
    let bundled_directory = bundled_directory.as_ref();
    let destination = destination.as_ref();
    if !bundled_directory.is_dir() {
        return Ok(Vec::new());
    }
    fs::create_dir_all(destination)
        .map_err(|error| RegistryError::Worker(format!("create Effects directory: {error}")))?;
    let mut installed_ids = BTreeSet::new();
    for entry in fs::read_dir(destination)
        .map_err(|error| RegistryError::Worker(format!("read Effects directory: {error}")))?
    {
        let entry =
            entry.map_err(|error| RegistryError::Worker(format!("read Effects entry: {error}")))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(BUNDLED_EFFECT_STAGE_PREFIX)
            || name.starts_with(BUNDLED_EFFECT_BACKUP_PREFIX)
            || name.starts_with(".aetherflow-ledger-stage-")
        {
            continue;
        }
        let manifest_path = entry.path().join(MANIFEST_FILE);
        if let Ok(bytes) = fs::read(manifest_path) {
            if let Ok(manifest) = serde_json::from_slice::<EffectPluginManifest>(&bytes) {
                installed_ids.insert(manifest.id);
            }
        }
    }
    let mut packages = fs::read_dir(bundled_directory)
        .map_err(|error| RegistryError::Worker(format!("read bundled Effects: {error}")))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| RegistryError::Worker(format!("list bundled Effects: {error}")))?;
    packages.sort_by_key(|entry| entry.file_name());
    let mut installed = Vec::new();
    for entry in packages {
        let source = entry.path();
        let metadata = fs::symlink_metadata(&source)
            .map_err(|error| RegistryError::Worker(format!("inspect bundled package: {error}")))?;
        if !metadata.file_type().is_dir() {
            continue;
        }
        let manifest_path = source.join(MANIFEST_FILE);
        let manifest_bytes = fs::read(&manifest_path).map_err(|error| {
            RegistryError::Worker(format!("read bundled package manifest: {error}"))
        })?;
        if manifest_bytes.len() > 1024 * 1024 {
            return Err(RegistryError::Worker(
                "bundled effect manifest exceeds the 1 MiB limit".into(),
            ));
        }
        let manifest: EffectPluginManifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|error| RegistryError::Parse(error.to_string()))?;
        manifest.validate()?;
        if installed_ids.contains(&manifest.id) {
            continue;
        }
        let name = entry.file_name();
        let target = destination.join(&name);
        if target.exists() {
            continue;
        }
        let temporary = destination.join(format!(
            ".install-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir(&temporary).map_err(|error| {
            RegistryError::Worker(format!("create temporary package directory: {error}"))
        })?;
        let mut copied_bytes = 0;
        let copied = copy_package_tree(&source, &temporary, &mut copied_bytes);
        if let Err(error) = copied {
            let _ = fs::remove_dir_all(&temporary);
            return Err(error);
        }
        if let Err(error) = fs::rename(&temporary, &target) {
            let _ = fs::remove_dir_all(&temporary);
            if target.exists() {
                continue;
            }
            return Err(RegistryError::Worker(format!(
                "install bundled effect package: {error}"
            )));
        }
        installed_ids.insert(manifest.id.clone());
        installed.push(manifest.id);
    }
    Ok(installed)
}

/// Return IDs whose installed package bytes still match the application-bundled
/// copy exactly. Studio uses this provenance check for first-launch defaults;
/// a third-party package that merely claims an AetherFlow ID is never treated
/// as a bundled package. This only reads package metadata and files.
pub fn bundled_effect_package_ids_exact_match(
    bundled_directory: impl AsRef<Path>,
    installed_directory: impl AsRef<Path>,
) -> Result<BTreeSet<String>, RegistryError> {
    bundled_effect_package_ids_exact_match_with_progress(
        bundled_directory, installed_directory, |_| {},
    )
}

/// Report an ID only after the shipped package, installed bytes and manifest
/// have passed the same exact-match checks as the trust-default path.
pub fn bundled_effect_package_ids_exact_match_with_progress(
    bundled_directory: impl AsRef<Path>,
    installed_directory: impl AsRef<Path>,
    mut verified: impl FnMut(&str),
) -> Result<BTreeSet<String>, RegistryError> {
    let bundled_directory = bundled_directory.as_ref();
    let installed_directory = installed_directory.as_ref();
    let entries = fs::read_dir(bundled_directory)
        .map_err(|error| RegistryError::Io(format!("{}: {error}", bundled_directory.display())))?;
    let mut packages = entries
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| RegistryError::Io(error.to_string()))?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| {
            fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_dir())
        })
        .collect::<Vec<_>>();
    packages.sort();

    let mut ids = BTreeSet::new();
    for bundled in packages {
        let Some(name) = bundled.file_name() else {
            continue;
        };
        let installed = installed_directory.join(name);
        if !package_trees_match(&bundled, &installed)? {
            continue;
        }
        let manifest_path = bundled.join(MANIFEST_FILE);
        let Ok(bytes) = fs::read(manifest_path) else {
            continue;
        };
        let manifest: EffectPluginManifest = serde_json::from_slice(&bytes)
            .map_err(|error| RegistryError::Parse(error.to_string()))?;
        manifest.validate()?;
        if matches!(
            manifest.implementation.kind.as_str(),
            "worker.stdio.persistent.v1"
                | "worker.job.stdio.v1"
                | GPU_EFFECT_KIND
                | GPU_PARTICLE_RENDER_KIND
        ) {
            if ids.insert(manifest.id.clone()) {
                verified(&manifest.id);
            }
        }
    }
    Ok(ids)
}

fn package_trees_match(left: &Path, right: &Path) -> Result<bool, RegistryError> {
    match fs::symlink_metadata(left) {
        Ok(metadata) if metadata.file_type().is_dir() => (),
        _ => return Ok(false),
    }
    match fs::symlink_metadata(right) {
        Ok(metadata) if metadata.file_type().is_dir() => (),
        _ => return Ok(false),
    }
    let mut pending = vec![(left.to_path_buf(), right.to_path_buf())];
    while let Some((left, right)) = pending.pop() {
        let mut left_entries = fs::read_dir(&left)
            .map_err(|error| RegistryError::Io(format!("{}: {error}", left.display())))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| RegistryError::Io(error.to_string()))?;
        let mut right_entries = fs::read_dir(&right)
            .map_err(|error| RegistryError::Io(format!("{}: {error}", right.display())))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| RegistryError::Io(error.to_string()))?;
        left_entries.sort_by_key(|entry| entry.file_name());
        right_entries.sort_by_key(|entry| entry.file_name());
        if left_entries.len() != right_entries.len()
            || left_entries
                .iter()
                .zip(&right_entries)
                .any(|(left, right)| left.file_name() != right.file_name())
        {
            return Ok(false);
        }
        for (left, right) in left_entries.iter().zip(&right_entries) {
            let left_path = left.path();
            let right_path = right.path();
            let left_type = fs::symlink_metadata(&left_path)
                .map_err(|error| RegistryError::Io(error.to_string()))?
                .file_type();
            let right_type = fs::symlink_metadata(&right_path)
                .map_err(|error| RegistryError::Io(error.to_string()))?
                .file_type();
            if left_type.is_symlink() || right_type.is_symlink() {
                return Ok(false);
            }
            if left_type.is_dir() && right_type.is_dir() {
                pending.push((left_path, right_path));
                continue;
            }
            if !left_type.is_file()
                || !right_type.is_file()
                || !files_match(&left_path, &right_path)?
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn files_match(left: &Path, right: &Path) -> Result<bool, RegistryError> {
    let left_file = fs::File::open(left).map_err(|error| RegistryError::Io(error.to_string()))?;
    let right_file = fs::File::open(right).map_err(|error| RegistryError::Io(error.to_string()))?;
    let mut left = BufReader::new(left_file);
    let mut right = BufReader::new(right_file);
    let mut left_buffer = [0_u8; 8192];
    let mut right_buffer = [0_u8; 8192];
    loop {
        let left_count = left
            .read(&mut left_buffer)
            .map_err(|error| RegistryError::Io(error.to_string()))?;
        let right_count = right
            .read(&mut right_buffer)
            .map_err(|error| RegistryError::Io(error.to_string()))?;
        if left_count != right_count || left_buffer[..left_count] != right_buffer[..right_count] {
            return Ok(false);
        }
        if left_count == 0 {
            return Ok(true);
        }
    }
}

fn copy_package_tree(
    source: &Path,
    destination: &Path,
    bytes: &mut u64,
) -> Result<(), RegistryError> {
    for entry in fs::read_dir(source)
        .map_err(|error| RegistryError::Worker(format!("read package directory: {error}")))?
    {
        let entry =
            entry.map_err(|error| RegistryError::Worker(format!("read package entry: {error}")))?;
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| RegistryError::Worker(format!("inspect package entry: {error}")))?;
        let output = destination.join(entry.file_name());
        if metadata.file_type().is_dir() {
            fs::create_dir(&output)
                .map_err(|error| RegistryError::Worker(format!("copy package folder: {error}")))?;
            copy_package_tree(&entry.path(), &output, bytes)?;
        } else if metadata.file_type().is_file() {
            *bytes = bytes.saturating_add(metadata.len());
            if *bytes > 128 * 1024 * 1024 {
                return Err(RegistryError::Worker(
                    "bundled effect package exceeds the 128 MiB install limit".into(),
                ));
            }
            fs::copy(entry.path(), output)
                .map_err(|error| RegistryError::Worker(format!("copy package file: {error}")))?;
        } else {
            return Err(RegistryError::Worker(
                "bundled effect packages cannot contain symlinks or special files".into(),
            ));
        }
    }
    Ok(())
}

/// Snapshot metadata for the Preferences package manager. This function never
/// starts or contacts plugin processes.
pub fn external_effect_plugins() -> Vec<(RegisteredPlugin, bool)> {
    external_runtime()
        .lock()
        .map(|runtime| {
            runtime
                .registry
                .iter()
                .map(|plugin| {
                    (
                        plugin.clone(),
                        runtime.enabled.contains(&plugin.manifest.id),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Resolve one registered package without cloning the entire Plugin Manager catalog.
pub(crate) fn external_effect_plugin(id: &str) -> Option<(RegisteredPlugin, bool)> {
    let runtime = external_runtime().lock().ok()?;
    let plugin = runtime.registry.get(id)?;
    Some((plugin.clone(), runtime.enabled.contains(id)))
}

pub(crate) fn external_effect_implementation_is_gpu(id: &str) -> Option<bool> {
    let runtime = external_runtime().lock().ok()?;
    runtime
        .registry
        .get(id)
        .filter(|plugin| plugin.manifest.implementation.kind != "worker.job.stdio.v1")
        .map(|plugin| plugin.manifest.implementation.kind == GPU_EFFECT_KIND)
}

pub fn external_effect_manifest(id: &str) -> Option<EffectPluginManifest> {
    external_runtime()
        .lock()
        .ok()?
        .registry
        .get(id)
        .filter(|plugin| plugin.manifest.implementation.kind != "worker.job.stdio.v1")
        .map(|plugin| plugin.manifest.clone())
}

/// Return the shipped manifest for a GPU package, even when the package is
/// currently absent or disabled. Legacy serialized effect names resolve to
/// their namespaced replacement ID. This exposes schema only; it does not
/// install, trust, enable, or load shader source.
/// Exact generated enrollment IDs; catalog discovery never trusts installed package names.
pub fn shipped_gpu_effect_ids() -> impl Iterator<Item=&'static str> { ENROLLED_GPU_EFFECTS.iter().map(|effect|effect.id) }

pub fn shipped_gpu_effect_manifest(id: &str) -> Option<&'static EffectPluginManifest> {
    static MANIFESTS: OnceLock<BTreeMap<&'static str, EffectPluginManifest>> = OnceLock::new();
    let package_id = external_replacement_for_legacy_effect(id).unwrap_or(id);
    let manifests = MANIFESTS.get_or_init(|| {
        ENROLLED_GPU_EFFECTS
            .iter()
            .map(|effect| {
                let manifest: EffectPluginManifest = serde_json::from_str(effect.manifest)
                    .expect("enrolled GPU manifest is valid JSON");
                manifest
                    .validate()
                    .expect("enrolled GPU manifest passes schema validation");
                (effect.id, manifest)
            })
            .collect()
    });
    manifests.get(package_id)
}

/// Whether an installed external effect package is explicitly enabled by the
/// current Preferences trust list.
pub fn external_effect_generation()->Option<u64>{
    external_runtime().lock().ok().map(|runtime|runtime.generation)
}
pub fn external_effect_is_enabled(id: &str) -> bool {
    external_runtime()
        .lock()
        .is_ok_and(|runtime| runtime.registry.get(id).is_some() && runtime.enabled.contains(id))
}

/// Schemas for these first-party effects remain available when their package
/// is absent. This supports project validation and defaults; rendering still
/// requires the installed, enabled package.
pub fn shipped_external_effect_manifest(id: &str) -> Option<&'static EffectPluginManifest> {
    static LEVELS: OnceLock<EffectPluginManifest> = OnceLock::new();
    static HUE_SATURATION: OnceLock<EffectPluginManifest> = OnceLock::new();
    match id {
        crate::effects::GRADIENT_PACKAGE_ID | "com.aetherflow.builtin.voronoi-noise" => shipped_gpu_effect_manifest(id),
        crate::effects::UNMULT_ID
        | crate::effects::ROUGHEN_EDGES_ID
        | crate::effects::REPEAT_TILE_ID
        | crate::effects::FILL_ID
        | crate::effects::CHANNEL_MIXER_ID
        | crate::effects::SHARPEN_ID
        | crate::effects::GAUSSIAN_BLUR_ID
        | crate::effects::FAST_BOX_BLUR_ID
        | crate::effects::FRACTAL_NOISE_ID
        | crate::effects::POSTERIZE_ID
        | crate::effects::THRESHOLD_ID
        | crate::effects::BRIGHTNESS_CONTRAST_ID
        | crate::effects::VIBRANCE_ID
        | crate::effects::BLACK_WHITE_ID
        | crate::effects::TRITONE_ID
        | crate::effects::SHIFT_CHANNELS_ID
        | crate::effects::COLOR_BALANCE_ID
        | crate::effects::CHANNEL_THRESHOLD_ID
        | crate::effects::RGB_THRESHOLD_ID
        | crate::effects::GAUSSIAN_BLUR_LEGACY_ID
        | crate::effects::PAGE_CURL_ID
        | crate::effects::PALETTE_MAP_ID
        | crate::effects::GLASS_RELIEF_ID
        | crate::effects::PLASTIC_SHADING_ID
        | crate::effects::RAINFALL_ID
        | crate::effects::SNOWFALL_ID
        | crate::effects::WATER_RIPPLES_ID
        | crate::effects::WAVE_WORLD_ID
        | crate::effects::BUBBLES_ID
        | crate::effects::STARFIELD_ID
        | crate::effects::SURFACE_FIBERS_ID
        | crate::effects::CARD_WIPE_ID
        | crate::effects::CYLINDER_WRAP_ID
        | crate::effects::SPHERE_WRAP_ID
        | crate::effects::BEZIER_WARP_ID
        | crate::effects::ORGANIC_DISPLACEMENT_ID
        | crate::effects::DETAIL_UPSCALE_ID
        | crate::effects::COLOR_PROFILE_CONVERTER_ID
        | crate::effects::SCREEN_KEY_ID
        | crate::effects::TIMECODE_OVERLAY_ID
        | crate::effects::NUMBERS_OVERLAY_ID
        | crate::effects::WRITE_ON_ID
        | crate::effects::PAINT_BEADS_ID
        | crate::effects::PIXEL_SCATTER_ID
        | crate::effects::BALL_GRID_ID
        | crate::effects::SURFACE_SPOTLIGHT_ID
        | crate::effects::BASIC_3D_ID
        | crate::effects::COLOR_GRADING_ID
        | crate::effects::ADD_GRAIN_ID
        | crate::effects::REMOVE_GRAIN_ID
        | crate::effects::VR_BLUR_ID
        | crate::effects::VR_DENOISE_ID
        | crate::effects::VR_GLOW_ID
        | crate::effects::VR_FRACTAL_NOISE_ID
        | crate::effects::VR_COLOR_GRADIENTS_ID
        | crate::effects::VR_DIGITAL_GLITCH_ID
        | crate::effects::VR_PLANE_TO_SPHERE_ID
        | crate::effects::VR_SPHERE_TO_PLANE_ID
        | crate::effects::VR_CONVERTER_ID
        | crate::effects::BEVEL_ALPHA_ID
        | crate::effects::BEVEL_EDGES_ID
        | crate::effects::RADIAL_SHADOW_ID
        | crate::effects::CARTOON_ID
        | crate::effects::BRUSH_STROKES_ID
        | crate::effects::VR_ROTATE_SPHERE_ID
        | crate::effects::VR_SHARPEN_ID
        | crate::effects::VR_CHROMATIC_ABERRATIONS_ID
        | crate::effects::WARP_ID
        | crate::effects::ADVANCED_LIGHTNING_ID
        | crate::effects::WARP_DISSOLVE_ID
        | crate::effects::CINEON_CONVERTER_ID
        | crate::effects::BLOCK_REVEAL_ID
        | crate::effects::LUMINANCE_IMAGE_WIPE_ID
        | crate::effects::SERRATED_WIPE_ID
        | crate::effects::TWIST_WIPE_ID
        | crate::effects::GLASS_WIPE_ID
        | crate::effects::AUTO_LEVELS_ID
        | crate::effects::AUTO_CONTRAST_ID
        | crate::effects::AUTO_COLOR_ID
        | crate::effects::EQUALIZE_ID
        | crate::effects::CURL_NOISE_ID
        | crate::effects::HEXAGONAL_TILES_ID
        | crate::effects::FILM_BURN_ID
        | crate::effects::MEDIAN_LEGACY_ID
        | crate::effects::LINE_REMOVAL_ID
        | crate::effects::REFINE_SOFT_MATTE_ID
        | crate::effects::REFINE_HARD_MATTE_ID
        | crate::effects::SOURCE_COMPOSITE_ID
        | crate::effects::COLOR_KEY_ID
        | crate::effects::KEY_CLEANER_ID
        | crate::effects::COLOR_RANGE_ID
        | crate::effects::COLOR_DIFFERENCE_KEY_ID
        | crate::effects::SPILL_SUPPRESSOR_ID
        | crate::effects::ADVANCED_SPILL_SUPPRESSOR_ID
        | crate::effects::EXTRACT_ID
        | crate::effects::LINEAR_COLOR_KEY_ID
        | crate::effects::VARIABLE_RADIAL_BLUR_ID
        | crate::effects::CAMERA_LENS_BLUR_ID
        | crate::effects::SELECTIVE_COLOR_ID
        | crate::effects::COLORAMA_ID
        | crate::effects::WAVE_WARP_ID
        | crate::effects::EYEDROPPER_FILL_ID
        | crate::effects::RADIO_WAVES_ID
        | crate::effects::PERSPECTIVE_PIN_ID
        | crate::effects::WOVEN_THREADS_ID
        | crate::effects::FRACTAL_ID
        | crate::effects::DUAL_LENS_WARP_ID
        | crate::effects::LIGHT_RAYS_ID
        | crate::effects::RADIAL_LIGHT_BURST_ID
        | crate::effects::LENS_FLARE_ID
        | crate::effects::CELL_PATTERN_ID
        | crate::effects::FLEXIBLE_BEND_ID
        | crate::effects::TWO_POINT_BEND_ID
        | crate::effects::DIRECTIONAL_SMEAR_ID
        | crate::effects::SPLIT_WARP_ID
        | crate::effects::DUAL_SPLIT_WARP_ID
        | crate::effects::COLOR_NEUTRALIZER_ID
        | crate::effects::SHADOW_HIGHLIGHT_ID
        | crate::effects::CHANNEL_BLUR_ID
        | crate::effects::CROSS_BLUR_ID
        | crate::effects::BILATERAL_BLUR_ID
        | crate::effects::SMART_BLUR_ID
        | crate::effects::TWIRL_LEGACY_ID
        | crate::effects::SLANT_ID
        | crate::effects::REDUCE_INTERLACE_FLICKER_ID
        | crate::effects::FAST_RADIAL_BLUR_ID
        | crate::effects::PULSED_RIPPLE_ID
        | crate::effects::TRANSFORM_EFFECT_ID
        | crate::effects::CORNER_PIN_ID
        | crate::effects::OPTICS_COMPENSATION_ID
        | crate::effects::TILE_GRID_ID
        | crate::effects::MAGNIFY_ID
        | crate::effects::CHANGE_TO_COLOR_ID
        | crate::effects::LEVELS_INDIVIDUAL_ID
        | crate::effects::OCIO_CDL_TRANSFORM_ID
        | crate::effects::BROADCAST_COLORS_ID
        | crate::effects::CHANGE_COLOR_ID
        | crate::effects::MATTE_CHOKER_ID
        | crate::effects::LIGHT_SWEEP_ID
        | crate::effects::LENS_DISTORTION_ID
        | crate::effects::SCALED_TILES_ID
        | crate::effects::BEAM_ID
        | crate::effects::RIPPLE_ID
        | crate::effects::FOUR_COLOR_GRADIENT_ID
        | crate::effects::ELLIPSE_ID
        | crate::effects::CHECKERBOARD_ID
        | crate::effects::GRID_ID
        | crate::effects::CIRCLE_ID
        | crate::effects::TWIRL_ID
        | crate::effects::SPHERIZE_ID
        | crate::effects::BULGE_ID
        | crate::effects::OFFSET_ID
        | crate::effects::POLAR_COORDINATES_ID
        | crate::effects::MIRROR_ID
        | crate::effects::HDR_COMPANDER_ID
        | crate::effects::HDR_HIGHLIGHT_COMPRESSION_ID
        | crate::effects::OUT_OF_RANGE_DISPLAY_ID
        | crate::effects::SCALE_WIPE_ID
        | crate::effects::RADIAL_SCALE_WIPE_ID
        | crate::effects::LIGHT_WIPE_ID
        | crate::effects::NOISE_HLS_ID
        | crate::effects::NOISE_HLS_AUTO_ID
        | crate::effects::CHANNEL_COMBINER_ID
        | crate::effects::NOISE_ALPHA_ID
        | crate::effects::MEDIAN_ID
        | crate::effects::DUST_SCRATCHES_ID
        | crate::effects::BLOCK_DISSOLVE_ID
        | crate::effects::IRIS_WIPE_ID
        | crate::effects::GRID_WIPE_ID
        | crate::effects::LINE_SWEEP_ID
        | crate::effects::MULTI_TONE_TINT_ID
        | crate::effects::CONVOLUTION_KERNEL_ID
        | crate::effects::MOSAIC_ID
        | crate::effects::SIMPLE_CHOKER_ID
        | crate::effects::CHANNEL_OFFSET_ID
        | crate::effects::LEAVE_COLOR_ID
        | crate::effects::VIDEO_LIMITER_ID
        | crate::effects::RADIAL_BLUR_ID
        | crate::effects::KALEIDOSCOPE_ID
        | crate::effects::UNSHARP_MASK_ID
        | crate::effects::MINIMAX_ID
        | crate::effects::COLOR_EMBOSS_ID
        | crate::effects::VIGNETTE_ID
        | crate::effects::SCATTER_ID
        | crate::effects::STROBE_LIGHT_ID
        | crate::effects::ARITHMETIC_ID
        | crate::effects::REMOVE_COLOR_MATTING_ID
        | crate::effects::GAMMA_PEDESTAL_GAIN_ID
        | crate::effects::PHOTO_FILTER_ID
        | crate::effects::FIND_EDGES_ID
        | crate::effects::NOISE_ID
        | crate::effects::COLOR_BALANCE_HLS_ID
        | crate::effects::EMBOSS_ID
        | crate::effects::SOLID_COMPOSITE_ID
        | crate::effects::LINEAR_WIPE_ID
        | crate::effects::RADIAL_WIPE_ID
        | crate::effects::VENETIAN_BLINDS_ID => shipped_gpu_effect_manifest(id),
        BUILTIN_LEVELS_ID => Some(LEVELS.get_or_init(|| {
            serde_json::from_str(include_str!(
                "../examples/plugins/external-levels/aetherflow-effect.json"
            ))
            .expect("shipped Levels manifest is valid")
        })),
        BUILTIN_HUE_SATURATION_ID => Some(HUE_SATURATION.get_or_init(|| {
            serde_json::from_str(include_str!(
                "../examples/plugins/external-hue-saturation/aetherflow-effect.json"
            ))
            .expect("shipped Hue/Saturation manifest is valid")
        })),
        BUILTIN_DIRECTIONAL_BLUR_ID | BUILTIN_DROP_SHADOW_ID => shipped_gpu_effect_manifest(id),
        _ => None,
    }
}

pub fn supports_external_image_worker(plugin: &RegisteredPlugin) -> bool {
    let manifest = &plugin.manifest;
    manifest.implementation.kind == "worker.stdio.persistent.v1"
        && manifest.inputs.len() == 1
        && manifest.outputs.len() == 1
        && manifest.inputs.iter().chain(&manifest.outputs).all(|port| {
            port.value_type == "image.rgba32f.premultiplied"
                && port.coordinate_space == "top-left pixel-edge origin"
        })
        && manifest
            .parameters
            .iter()
            .all(|parameter| matches!(parameter.value_type.as_str(), "number" | "integer"))
}

/// Job workers need explicit media-read consent because the request includes
/// the selected source URI. They are not interchangeable with frame workers.
pub fn supports_external_analysis_job(plugin: &RegisteredPlugin) -> bool {
    plugin.manifest.implementation.kind == "worker.job.stdio.v1"
        && plugin.manifest.implementation.version == 1
        && plugin
            .manifest
            .permissions
            .iter()
            .any(|permission| permission == "media.read")
}

/// Whether a registered package has a structurally valid, present GPU image
/// implementation. This is deliberately separate from the worker SDK checks:
/// GPU packages do not declare or launch a process. Shader source is only
/// loaded/validated by the renderer after the user has explicitly enabled it.
pub fn supports_external_gpu_image_effect(plugin: &RegisteredPlugin) -> bool {
    let manifest = &plugin.manifest;
    if manifest.validate().is_err()
        || !matches!(
            manifest.implementation.kind.as_str(),
            GPU_EFFECT_KIND | GPU_PARTICLE_RENDER_KIND
        )
    {
        return false;
    }
    let Some(descriptor) = manifest.gpu.as_ref() else {
        return false;
    };
    let Some(package_directory) = plugin.manifest_path.parent() else {
        return false;
    };
    let shader_path = package_directory.join(&descriptor.shader_path);
    let Ok(metadata) = fs::symlink_metadata(shader_path) else {
        return false;
    };
    metadata.file_type().is_file() && metadata.len() > 0 && metadata.len() <= MAX_GPU_SHADER_BYTES
}

/// Resolve a declared executable without launching it. This is safe to use
/// while scanning untrusted packages because it only inspects PATH and file
/// metadata; package code is never run. A present path is not a sandbox or a
/// guarantee that the executable can start successfully.
pub fn resolve_worker_executable(command: &str) -> Option<PathBuf> {
    if command.trim().is_empty() || command.as_bytes().contains(&0) {
        return None;
    }
    let candidate = Path::new(command);
    if candidate.components().count() > 1 || candidate.is_absolute() {
        return is_executable_file(candidate).then(|| candidate.to_path_buf());
    }
    let path = std::env::var_os("PATH")?;
    resolve_worker_executable_in_path(command, &path)
}

fn resolve_worker_executable_in_path(command: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|directory| directory.join(command))
        .find(|candidate| is_executable_file(candidate))
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn worker_command(command: &str, python_executable: Option<&Path>) -> std::ffi::OsString {
    if command == "python3" {
        if let Some(python_executable) =
            python_executable.filter(|path| !path.as_os_str().is_empty())
        {
            return python_executable.as_os_str().to_os_string();
        }
    }
    command.into()
}

fn plugin_worker_command(
    plugin: &RegisteredPlugin,
    python_executable: Option<&Path>,
) -> Result<Command, RegistryError> {
    if freeze_plugin_execution_policy() == PluginExecutionPolicy::MacOsSandboxRequired {
        return sandbox_worker_command(plugin);
    }
    let implementation = &plugin.manifest.implementation;
    let package_dir = plugin
        .manifest_path
        .parent()
        .ok_or_else(|| RegistryError::Worker("manifest has no package directory".into()))?;
    let mut command = Command::new(worker_command(&implementation.command, python_executable));
    command.args(&implementation.args).current_dir(package_dir);
    Ok(command)
}

/// Give each Unix plugin worker its own process group so timeout, cancellation,
/// protocol failure, and normal completion can clean up descendants as well as
/// the direct child. This is lifecycle cleanup, not an OS sandbox.
pub(crate) fn configure_worker_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = command;
}

/// Owns one worker child and, on Unix, its dedicated process group. Unix exit
/// checks use waitid(WNOWAIT), so the leader remains unreaped until cleanup has
/// signalled its group; this prevents its PID/PGID from being recycled between
/// observing exit and killpg. Cleanup is idempotent, including Drop.
pub(crate) struct WorkerProcess {
    pub(crate) child: Child,
    #[cfg(unix)]
    process_group: libc::pid_t,
    cleanup_started: bool,
    cleanup_errno: Option<i32>,
}

impl WorkerProcess {
    pub(crate) fn new(child: Child) -> Self {
        Self {
            #[cfg(unix)]
            process_group: child.id() as libc::pid_t,
            child,
            cleanup_started: false,
            cleanup_errno: None,
        }
    }

    pub(crate) fn id(&self) -> u32 {
        self.child.id()
    }

    /// Observe exit without reaping on Unix. Reaping early could release the
    /// process ID while later cleanup still uses it as a process-group ID.
    pub(crate) fn has_exited(&mut self) -> std::io::Result<bool> {
        #[cfg(unix)]
        {
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            let result = unsafe {
                libc::waitid(
                    libc::P_PID,
                    self.process_group as libc::id_t,
                    &mut info,
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                )
            };
            if result == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(unsafe { info.si_pid() } != 0)
        }
        #[cfg(not(unix))]
        {
            Ok(self.child.try_wait()?.is_some())
        }
    }

    pub(crate) fn terminate(&mut self) -> std::io::Result<std::process::ExitStatus> {
        if !self.cleanup_started {
            self.cleanup_started = true;
            #[cfg(unix)]
            if self.process_group > 0 {
                loop {
                    let result = unsafe { libc::killpg(self.process_group, libc::SIGKILL) };
                    if result == 0 {
                        break;
                    }
                    let error = std::io::Error::last_os_error();
                    if error.raw_os_error() == Some(libc::EINTR) {
                        continue;
                    }
                    if error.raw_os_error() == Some(libc::ESRCH) {
                        break;
                    }
                    // Darwin reports EPERM when only the exited, unreaped
                    // leader remains in its former group. Same-UID live group
                    // members make killpg succeed; descendants that change
                    // credentials or leave the group remain outside this
                    // best-effort lifecycle cleanup.
                    #[cfg(target_os = "macos")]
                    if error.raw_os_error() == Some(libc::EPERM)
                        && self.has_exited().unwrap_or(false)
                    {
                        break;
                    }
                    self.cleanup_errno = Some(error.raw_os_error().unwrap_or(-1));
                    break;
                }
            }
            let _ = self.child.kill();
        }
        let status = self.child.wait()?;
        if let Some(errno) = self.cleanup_errno {
            return Err(std::io::Error::other(format!(
                "plugin worker process-group cleanup failed (killpg errno {errno})"
            )));
        }
        Ok(status)
    }
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        let _ = self.terminate();
    }
}

/// Windows retains direct-child cleanup; Job Objects would be needed for
/// equivalent descendant semantics there.
fn terminate_worker_process_group(
    child: &mut WorkerProcess,
) -> std::io::Result<std::process::ExitStatus> {
    child.terminate()
}

/// Start a job only after the package has been explicitly enabled by the user.
/// Discovering a manifest or opening a project can never start plugin code.
pub fn start_enabled_analysis_job(
    id: &str,
    request: AnalysisJobRequest,
) -> Result<Option<AnalysisJob>, RegistryError> {
    if freeze_plugin_execution_policy() == PluginExecutionPolicy::MacOsSandboxRequired {
        return Err(RegistryError::Worker(
            "analysis plug-ins are not yet supported in required App Sandbox mode".into(),
        ));
    }
    let (plugin, python_executable) = {
        let runtime = external_runtime()
            .lock()
            .map_err(|_| RegistryError::Worker("external effect registry is unavailable".into()))?;
        if !runtime.enabled.contains(id) {
            return Ok(None);
        }
        (
            runtime.registry.get(id).cloned().ok_or_else(|| {
                RegistryError::Worker(format!("enabled analysis plugin {id} is not installed"))
            })?,
            runtime.python_executable.clone(),
        )
    };
    if !supports_external_analysis_job(&plugin) {
        return Err(RegistryError::Worker(format!(
            "{} does not declare analysis-job worker v1 and media.read permission",
            plugin.manifest.name
        )));
    }
    AnalysisJob::start_with_python(&plugin, request, python_executable.as_deref()).map(Some)
}

impl AnalysisJob {
    pub fn start(
        plugin: &RegisteredPlugin,
        request: AnalysisJobRequest,
    ) -> Result<Self, RegistryError> {
        Self::start_with_python(plugin, request, None)
    }

    fn start_with_python(
        plugin: &RegisteredPlugin,
        request: AnalysisJobRequest,
        python_executable: Option<&Path>,
    ) -> Result<Self, RegistryError> {
        if freeze_plugin_execution_policy() == PluginExecutionPolicy::MacOsSandboxRequired {
            return Err(RegistryError::Worker(
                "analysis plug-ins are not yet supported in required App Sandbox mode".into(),
            ));
        }
        plugin.manifest.validate()?;
        if !supports_external_analysis_job(plugin) {
            return Err(RegistryError::Worker(
                "plugin does not declare analysis-job worker v1 and media.read permission".into(),
            ));
        }
        let implementation = &plugin.manifest.implementation;
        if implementation.args.len() > MAX_WORKER_ARGS
            || implementation.args.iter().any(|argument| {
                argument.len() > MAX_WORKER_ARGUMENT_BYTES || argument.as_bytes().contains(&0)
            })
        {
            return Err(RegistryError::Worker(
                "analysis worker arguments exceed host limits".into(),
            ));
        }
        if request.source_uri.trim().is_empty()
            || request.source_uri.len() > 16 * 1024
            || request.source_uri.as_bytes().contains(&0)
            || request.source_fingerprint.trim().is_empty()
            || request.source_fingerprint.len() > 4096
            || request.start_frame < 0
            || request.end_frame < request.start_frame
            || request.frame_rate_num == 0
            || request.frame_rate_den == 0
        {
            return Err(RegistryError::Worker(
                "invalid analysis-job source or frame range".into(),
            ));
        }
        validate_analysis_job_parameters(plugin, &request.parameters)?;
        let job_id = format!(
            "{}-{}-{}",
            plugin.manifest.id,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let envelope = serde_json::json!({
            "protocol": "aetherflow.analysis-job.v1",
            "type": "start",
            "jobId": job_id,
            "effectId": plugin.manifest.id,
            "sourceUri": request.source_uri,
            "sourceFingerprint": request.source_fingerprint,
            "startFrame": request.start_frame,
            "endFrameExclusive": request.end_frame,
            "frameRate": {"num": request.frame_rate_num, "den": request.frame_rate_den},
            "parameters": request.parameters,
            "context": request.context,
        });
        let bytes = serde_json::to_vec(&envelope)
            .map_err(|error| RegistryError::Worker(format!("encode analysis request: {error}")))?;
        if bytes.len() > MAX_JOB_REQUEST_BYTES {
            return Err(RegistryError::Worker(
                "analysis request exceeds 64 MiB".into(),
            ));
        }
        let mut command = plugin_worker_command(plugin, python_executable)?;
        configure_worker_process_group(&mut command);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child =
            WorkerProcess::new(command.spawn().map_err(|error| {
                RegistryError::Worker(format!("start analysis worker: {error}"))
            })?);
        let mut input = child
            .child
            .stdin
            .take()
            .ok_or_else(|| RegistryError::Worker("analysis worker stdin unavailable".into()))?;
        let stdout =
            child.child.stdout.take().ok_or_else(|| {
                RegistryError::Worker("analysis worker stdout unavailable".into())
            })?;
        if let Err(error) = input
            .write_all(&bytes)
            .and_then(|_| input.write_all(b"\n"))
            .and_then(|_| input.flush())
        {
            let _ = terminate_worker_process_group(&mut child);
            return Err(RegistryError::Worker(format!(
                "send analysis request: {error}"
            )));
        }
        let (event_tx, events) = mpsc::sync_channel(8);
        let expected_job_id = job_id.clone();
        let reader = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = Vec::new();
                let read = reader
                    .by_ref()
                    .take(MAX_JOB_MESSAGE_BYTES as u64 + 1)
                    .read_until(b'\n', &mut line);
                let event = match read {
                    Ok(0) => break,
                    Ok(size) if size > MAX_JOB_MESSAGE_BYTES => Err(RegistryError::Worker(
                        "analysis worker event exceeds 16 MiB".into(),
                    )),
                    Ok(_) => parse_analysis_job_event(&line, &expected_job_id),
                    Err(error) => Err(RegistryError::Worker(format!(
                        "read analysis event: {error}"
                    ))),
                };
                let terminal = matches!(
                    event,
                    Ok(AnalysisJobEvent::Result(_)
                        | AnalysisJobEvent::Failed(_)
                        | AnalysisJobEvent::Cancelled)
                );
                if event_tx.send(event).is_err() || terminal {
                    break;
                }
            }
        });
        Ok(Self {
            job_id,
            child,
            input: Some(input),
            events: Some(events),
            reader: Some(reader),
            started: std::time::Instant::now(),
            cancel_started: None,
            complete: false,
        })
    }

    pub fn id(&self) -> &str {
        &self.job_id
    }

    pub fn cancel(&mut self) -> Result<(), RegistryError> {
        if self.complete || self.cancel_started.is_some() {
            return Ok(());
        }
        let message = serde_json::json!({
            "protocol": "aetherflow.analysis-job.v1",
            "type": "cancel",
            "jobId": self.job_id,
        });
        let bytes = serde_json::to_vec(&message)
            .map_err(|error| RegistryError::Worker(format!("encode cancel request: {error}")))?;
        let input = self
            .input
            .as_mut()
            .ok_or_else(|| RegistryError::Worker("analysis worker is closed".into()))?;
        input
            .write_all(&bytes)
            .and_then(|_| input.write_all(b"\n"))
            .and_then(|_| input.flush())
            .map_err(|error| {
                RegistryError::Worker(format!("send analysis cancellation: {error}"))
            })?;
        self.cancel_started = Some(std::time::Instant::now());
        Ok(())
    }

    /// Poll without blocking the UI thread. Non-responsive cancellation is
    /// forcefully stopped after a short grace period; all terminal events reap.
    pub fn poll(&mut self) -> Result<Option<AnalysisJobEvent>, RegistryError> {
        if self.complete {
            return Ok(None);
        }
        let event = match self
            .events
            .as_ref()
            .ok_or_else(|| RegistryError::Worker("analysis event stream is closed".into()))?
            .try_recv()
        {
            Ok(Ok(event)) => Some(event),
            Ok(Err(error)) => {
                self.stop();
                return Err(error);
            }
            // Check the leader even while the pipe reader is blocked. A
            // descendant may have inherited stdout after the worker exited,
            // keeping the event channel connected forever.
            Err(mpsc::TryRecvError::Disconnected | mpsc::TryRecvError::Empty) => {
                if self
                    .child
                    .has_exited()
                    .map_err(|error| RegistryError::Worker(error.to_string()))?
                {
                    let status = terminate_worker_process_group(&mut self.child);
                    self.stop();
                    let status =
                        status.map_err(|error| RegistryError::Worker(error.to_string()))?;
                    return Err(RegistryError::Worker(format!(
                        "analysis worker exited ({status}) without a terminal result"
                    )));
                }
                None
            }
        };
        if event.as_ref().is_some_and(|event| {
            matches!(
                event,
                AnalysisJobEvent::Result(_)
                    | AnalysisJobEvent::Failed(_)
                    | AnalysisJobEvent::Cancelled
            )
        }) {
            self.stop();
            return Ok(event);
        }
        if self.started.elapsed() > MAX_JOB_SECONDS {
            self.stop();
            return Err(RegistryError::Worker(
                "analysis worker exceeded the one-hour job limit".into(),
            ));
        }
        if self
            .cancel_started
            .is_some_and(|started| started.elapsed() > JOB_CANCEL_GRACE)
        {
            self.stop();
            return Err(RegistryError::Worker(
                "analysis worker ignored cancellation and was terminated".into(),
            ));
        }
        Ok(event)
    }

    fn stop(&mut self) {
        if self.complete {
            return;
        }
        self.complete = true;
        self.input.take();
        // Closing the receiver first releases a stdout reader blocked on the
        // bounded channel if the job is dropped before queued progress drains.
        self.events.take();
        let cleanup_succeeded = terminate_worker_process_group(&mut self.child).is_ok();
        if let Some(reader) = self.reader.take() {
            if cleanup_succeeded {
                let _ = reader.join();
            }
        }
    }
}

impl Drop for AnalysisJob {
    fn drop(&mut self) {
        self.stop();
    }
}

fn parse_analysis_job_event(bytes: &[u8], job_id: &str) -> Result<AnalysisJobEvent, RegistryError> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| RegistryError::Worker(format!("invalid analysis event JSON: {error}")))?;
    if value.get("protocol").and_then(serde_json::Value::as_str)
        != Some("aetherflow.analysis-job.v1")
        || value.get("jobId").and_then(serde_json::Value::as_str) != Some(job_id)
    {
        return Err(RegistryError::Worker(
            "analysis event protocol or job ID mismatch".into(),
        ));
    }
    match value.get("type").and_then(serde_json::Value::as_str) {
        Some("progress") => {
            let fraction = value
                .get("fraction")
                .and_then(serde_json::Value::as_f64)
                .filter(|fraction| fraction.is_finite() && (0.0..=1.0).contains(fraction))
                .ok_or_else(|| {
                    RegistryError::Worker("analysis progress must be finite and within 0..1".into())
                })?;
            let message = value
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if message.len() > 4096 {
                return Err(RegistryError::Worker(
                    "analysis progress message exceeds 4 KiB".into(),
                ));
            }
            Ok(AnalysisJobEvent::Progress {
                fraction,
                message: message.to_owned(),
            })
        }
        Some("result") => value
            .get("value")
            .cloned()
            .map(AnalysisJobEvent::Result)
            .ok_or_else(|| RegistryError::Worker("analysis result is missing its value".into())),
        Some("error") => {
            serde_json::from_value(value.get("error").cloned().ok_or_else(|| {
                RegistryError::Worker("analysis error is missing its detail".into())
            })?)
            .map(AnalysisJobEvent::Failed)
            .map_err(|error| RegistryError::Worker(format!("invalid analysis error: {error}")))
        }
        Some("cancelled") => Ok(AnalysisJobEvent::Cancelled),
        _ => Err(RegistryError::Worker("unknown analysis event type".into())),
    }
}

/// Execute one explicitly enabled external effect through its persistent
/// worker. A project reference alone can never enable or start the package.
pub fn apply_enabled_external_image_effect(
    id: &str,
    image: &mut crate::render::Image,
    params: BTreeMap<String, f64>,
) -> Result<bool, RegistryError> {
    apply_enabled_external_image_effect_with_precision(id, image, params, false)
}

pub fn apply_enabled_external_image_effect_with_precision(
    id: &str,
    image: &mut crate::render::Image,
    params: BTreeMap<String, f64>,
    hdr: bool,
) -> Result<bool, RegistryError> {
    apply_enabled_external_image_effect_with_particle_positions(id, image, params, hdr, None)
}

pub fn apply_enabled_external_image_effect_with_particle_positions(
    id: &str,
    image: &mut crate::render::Image,
    params: BTreeMap<String, f64>,
    hdr: bool,
    baked_particle_positions: Option<Vec<[f64; 2]>>,
) -> Result<bool, RegistryError> {
    apply_enabled_external_image_effect_with_particle_payload(
        id,
        image,
        params,
        hdr,
        baked_particle_positions,
        None,
        None,
    )
}

pub(crate) fn apply_enabled_external_image_effect_with_particle_payload(
    id: &str,
    image: &mut crate::render::Image,
    params: BTreeMap<String, f64>,
    hdr: bool,
    baked_particle_positions: Option<Vec<[f64; 2]>>,
    particle_sprite: Option<WorkerSprite>,
    particle_sprite_atlas: Option<WorkerSpriteAtlas>,
) -> Result<bool, RegistryError> {
    apply_enabled_external_image_effect_with_particle_payload_and_appearance(
        id,
        image,
        params,
        hdr,
        baked_particle_positions,
        particle_sprite,
        particle_sprite_atlas,
        None,
        None,
    )
}

// Keep optional, versioned worker capabilities explicit at this adapter
// boundary; grouping them would obscure which payloads are present on wire.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_enabled_external_image_effect_with_particle_payload_and_appearance(
    id: &str,
    image: &mut crate::render::Image,
    params: BTreeMap<String, f64>,
    hdr: bool,
    baked_particle_positions: Option<Vec<[f64; 2]>>,
    particle_sprite: Option<WorkerSprite>,
    particle_sprite_atlas: Option<WorkerSpriteAtlas>,
    particle_appearance: Option<Vec<crate::document::ParticleAppearanceSample>>,
    particle_over_life_appearance: Option<Vec<crate::document::ParticleResolvedAppearanceSample>>,
) -> Result<bool, RegistryError> {
    let worker = {
        let mut runtime = external_runtime()
            .lock()
            .map_err(|_| RegistryError::Worker("external effect registry is unavailable".into()))?;
        if !runtime.enabled.contains(id) {
            return Ok(false);
        }
        let plugin = runtime.registry.get(id).cloned().ok_or_else(|| {
            RegistryError::Worker(format!("enabled effect {id} is not installed"))
        })?;
        validate_particle_appearance_capability(&plugin, particle_appearance.as_deref())?;
        validate_particle_appearance(
            particle_appearance.as_deref(),
            baked_particle_positions.as_deref(),
        )?;
        validate_particle_over_life_capability(&plugin, particle_over_life_appearance.as_deref())?;
        validate_particle_over_life_appearance(
            particle_over_life_appearance.as_deref(),
            baked_particle_positions.as_deref(),
        )?;
        if !supports_external_image_worker(&plugin) {
            return Err(RegistryError::Worker(format!(
                "{} does not match the supported persistent RGBA image-worker contract",
                plugin.manifest.name
            )));
        }
        if !runtime.workers.contains_key(id) {
            let worker = PersistentEffectWorker::start_with_python(
                &plugin,
                DEFAULT_WORKER_TIMEOUT,
                runtime.python_executable.as_deref(),
            )?;
            runtime
                .workers
                .insert(id.to_string(), Arc::new(Mutex::new(worker)));
        }
        Arc::clone(runtime.workers.get(id).expect("worker inserted above"))
    };
    let mut worker = worker
        .lock()
        .map_err(|_| RegistryError::Worker("external effect worker is unavailable".into()))?;
    apply_external_image_effect_with_worker_particle_payload(
        &mut worker,
        image,
        params,
        hdr,
        baked_particle_positions,
        particle_sprite,
        particle_sprite_atlas,
        particle_appearance,
        particle_over_life_appearance,
    )?;
    Ok(true)
}

/// Invoke one effect worker for one frame. This function executes the declared
/// command with the current user's permissions; callers must gate it on their
/// plugin trust/permission policy. Registry discovery itself never executes it.
///
/// V1 uses a 4-byte little-endian JSON-header length, a JSON header, then raw
/// little-endian premultiplied-linear RGBA32F bytes. The response uses a framed
/// JSON status followed by exactly one output image on success.
pub fn run_effect_worker(
    plugin: &RegisteredPlugin,
    request: &WorkerRequest,
) -> Result<WorkerResult, RegistryError> {
    run_effect_worker_with_timeout(plugin, request, DEFAULT_WORKER_TIMEOUT)
}

/// Run an external worker with a hard wall-clock deadline. A timeout kills the
/// child and refuses partial output. Callers must still gate execution on the
/// application's plugin trust policy.
pub fn run_effect_worker_with_timeout(
    plugin: &RegisteredPlugin,
    request: &WorkerRequest,
    timeout: Duration,
) -> Result<WorkerResult, RegistryError> {
    plugin.manifest.validate()?;
    if plugin.manifest.implementation.kind != "worker.stdio.v1" {
        return Err(RegistryError::Worker(
            "plugin does not declare an external stdio worker".into(),
        ));
    }
    let pixel_count = (request.width as usize)
        .checked_mul(request.height as usize)
        .filter(|count| *count > 0 && *count <= MAX_WORKER_PIXELS)
        .ok_or_else(|| RegistryError::Worker("image dimensions exceed worker limits".into()))?;
    if request.pixels.len() != pixel_count {
        return Err(RegistryError::Worker(
            "pixel buffer length does not match image dimensions".into(),
        ));
    }
    if request.time_den <= 0
        || request
            .pixels
            .iter()
            .flatten()
            .any(|value| !value.is_finite())
    {
        return Err(RegistryError::Worker(
            "time, parameters and image channels must be finite and valid".into(),
        ));
    }
    validate_baked_particle_positions(request.baked_particle_positions.as_deref())?;
    validate_particle_position_capability(plugin, request.baked_particle_positions.as_deref())?;
    validate_particle_appearance_capability(plugin, request.particle_appearance.as_deref())?;
    validate_particle_appearance(
        request.particle_appearance.as_deref(),
        request.baked_particle_positions.as_deref(),
    )?;
    validate_particle_over_life_capability(
        plugin,
        request.particle_over_life_appearance.as_deref(),
    )?;
    validate_particle_over_life_appearance(
        request.particle_over_life_appearance.as_deref(),
        request.baked_particle_positions.as_deref(),
    )?;
    if request.particle_appearance.is_some() && request.particle_over_life_appearance.is_some() {
        return Err(RegistryError::Worker(
            "static and over-life appearance payloads cannot be combined".into(),
        ));
    }
    validate_sprite_capability(
        plugin,
        request.particle_sprite.as_ref(),
        request.particle_sprite_atlas.is_some(),
    )?;
    let particle_sprite = validated_particle_sprite(request.particle_sprite.as_ref())?;
    let particle_sprite_atlas = validated_particle_sprite_atlas(
        request.particle_sprite_atlas.as_ref(),
        request.baked_particle_positions.as_deref(),
    )?;
    let implementation = &plugin.manifest.implementation;
    if implementation.kind != "worker.stdio.v1" || implementation.version != 1 {
        return Err(RegistryError::InvalidManifest(
            "host has no adapter for this worker protocol version".into(),
        ));
    }
    let params = validate_worker_parameters(plugin, &request.params)?;
    if implementation.args.len() > MAX_WORKER_ARGS
        || implementation.args.iter().any(|argument| {
            argument.len() > MAX_WORKER_ARGUMENT_BYTES || argument.as_bytes().contains(&0)
        })
    {
        return Err(RegistryError::Worker(
            "worker arguments exceed the declared host limits".into(),
        ));
    }
    let header = serde_json::to_vec(&WorkerHeader {
        protocol: "aetherflow.effect-worker.v1",
        width: request.width,
        height: request.height,
        time_num: request.time_num,
        time_den: request.time_den,
        hdr: request.hdr,
        params: &params,
        baked_particle_count: request
            .baked_particle_positions
            .as_ref()
            .map(|positions| positions.len() as u32),
        particle_sprite,
        particle_sprite_atlas,
        particle_appearance_count: request
            .particle_appearance
            .as_ref()
            .map(|samples| samples.len() as u32),
        particle_over_life_appearance_count: request
            .particle_over_life_appearance
            .as_ref()
            .map(|samples| samples.len() as u32),
        particle_over_life_appearance_version: request
            .particle_over_life_appearance
            .as_ref()
            .map(|_| 1),
    })
    .map_err(|error| RegistryError::Worker(format!("encode request header: {error}")))?;
    if header.len() > MAX_WORKER_HEADER_BYTES {
        return Err(RegistryError::Worker("request header is too large".into()));
    }

    let position_bytes = request
        .baked_particle_positions
        .as_ref()
        .map_or(0, |positions| positions.len() * 16);
    let sprite_bytes = request
        .particle_sprite
        .as_ref()
        .map_or(0, |sprite| sprite.pixels.len() * 16);
    let atlas_bytes = particle_sprite_atlas_bytes(request.particle_sprite_atlas.as_ref());
    let packet_bytes = 4usize
        .checked_add(header.len())
        .and_then(|size| size.checked_add(pixel_count * 16))
        .and_then(|size| size.checked_add(position_bytes))
        .and_then(|size| size.checked_add(sprite_bytes))
        .and_then(|size| size.checked_add(atlas_bytes))
        .and_then(|size| {
            size.checked_add(particle_appearance_bytes(
                request.particle_appearance.as_deref(),
            ))
        })
        .and_then(|size| {
            size.checked_add(particle_over_life_bytes(
                request.particle_over_life_appearance.as_deref(),
            ))
        })
        .filter(|size| *size <= 80 * 1024 * 1024)
        .ok_or_else(|| {
            RegistryError::Worker("request exceeds the 80 MiB transport limit".into())
        })?;
    let mut packet = Vec::with_capacity(packet_bytes);
    packet.extend_from_slice(&(header.len() as u32).to_le_bytes());
    packet.extend_from_slice(&header);
    for pixel in &request.pixels {
        for channel in pixel {
            packet.extend_from_slice(&channel.to_le_bytes());
        }
    }
    if let Some(positions) = &request.baked_particle_positions {
        for [x, y] in positions {
            packet.extend_from_slice(&x.to_le_bytes());
            packet.extend_from_slice(&y.to_le_bytes());
        }
    }
    append_particle_sprite(&mut packet, request.particle_sprite.as_ref());
    append_particle_sprite_atlas(&mut packet, request.particle_sprite_atlas.as_ref());
    append_particle_appearance(&mut packet, request.particle_appearance.as_deref());
    append_particle_over_life_appearance(
        &mut packet,
        request.particle_over_life_appearance.as_deref(),
    );

    let mut command = plugin_worker_command(plugin, None)?;
    configure_worker_process_group(&mut command);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = WorkerProcess::new(
        command
            .spawn()
            .map_err(|error| RegistryError::Worker(format!("start plugin worker: {error}")))?,
    );
    let stdin = child
        .child
        .stdin
        .take()
        .ok_or_else(|| RegistryError::Worker("worker stdin unavailable".into()))?;
    let stdout = child
        .child
        .stdout
        .take()
        .ok_or_else(|| RegistryError::Worker("worker stdout unavailable".into()))?;
    CPU_EFFECT_WORKER_STARTS.fetch_add(1, Ordering::Relaxed);
    let (sender, receiver) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        let result = exchange_worker_packet(stdin, stdout, packet, pixel_count);
        let _ = sender.send(result);
    });
    let result = match receiver.recv_timeout(timeout) {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => {
            if terminate_worker_process_group(&mut child).is_ok() {
                let _ = worker.join();
            }
            return Err(error);
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            if terminate_worker_process_group(&mut child).is_ok() {
                let _ = worker.join();
            }
            return Err(RegistryError::Worker(format!(
                "worker exceeded the {:.1}s execution limit",
                timeout.as_secs_f64()
            )));
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            if terminate_worker_process_group(&mut child).is_ok() {
                let _ = worker.join();
            }
            return Err(RegistryError::Worker(
                "worker protocol thread terminated unexpectedly".into(),
            ));
        }
    };
    // A successful protocol exchange does not authorize a worker to leave
    // background descendants running. EOF has already completed the reader;
    // terminate the dedicated group before joining/reaping the worker.
    let status = terminate_worker_process_group(&mut child)
        .map_err(|error| RegistryError::Worker(format!("wait for worker: {error}")))?;
    worker
        .join()
        .map_err(|_| RegistryError::Worker("worker protocol thread panicked".into()))?;
    if !status.success() {
        return Err(RegistryError::Worker(format!(
            "worker exited with status {status}"
        )));
    }
    if matches!(&result, WorkerResult::Image(_)) {
        CPU_EFFECT_WORKER_REQUESTS.fetch_add(1, Ordering::Relaxed);
    }
    Ok(result)
}

fn exchange_worker_packet(
    mut stdin: impl Write,
    mut stdout: impl Read,
    packet: Vec<u8>,
    pixel_count: usize,
) -> Result<WorkerResult, RegistryError> {
    stdin
        .write_all(&packet)
        .map_err(|error| RegistryError::Worker(format!("write worker request: {error}")))?;
    drop(stdin);
    read_worker_response(
        &mut stdout,
        pixel_count,
        "aetherflow.effect-worker.v1",
        true,
    )
}

fn exchange_persistent_worker_packet(
    stdin: &mut impl Write,
    stdout: &mut impl Read,
    packet: Vec<u8>,
    pixel_count: usize,
) -> Result<WorkerResult, RegistryError> {
    stdin
        .write_all(&packet)
        .map_err(|error| RegistryError::Worker(format!("write worker request: {error}")))?;
    stdin
        .flush()
        .map_err(|error| RegistryError::Worker(format!("flush worker request: {error}")))?;
    read_worker_response(
        stdout,
        pixel_count,
        "aetherflow.effect-worker.persistent.v1",
        false,
    )
}

fn read_worker_response(
    stdout: &mut impl Read,
    pixel_count: usize,
    expected_protocol: &str,
    require_eof: bool,
) -> Result<WorkerResult, RegistryError> {
    let response_header_len = read_u32(stdout)? as usize;
    if response_header_len == 0 || response_header_len > MAX_WORKER_HEADER_BYTES {
        return Err(RegistryError::Worker(
            "worker returned an invalid response header length".into(),
        ));
    }
    let mut response_bytes = vec![0; response_header_len];
    stdout
        .read_exact(&mut response_bytes)
        .map_err(|error| RegistryError::Worker(format!("read worker response header: {error}")))?;
    let response: WorkerResponseHeader = serde_json::from_slice(&response_bytes)
        .map_err(|error| RegistryError::Worker(format!("decode worker response: {error}")))?;
    if response.protocol != expected_protocol {
        return Err(RegistryError::Worker(
            "worker protocol identifier mismatch".into(),
        ));
    }
    let result = if response.ok {
        if response.error.is_some() {
            return Err(RegistryError::Worker(
                "worker marked response successful but included an error".into(),
            ));
        }
        let image_bytes = pixel_count
            .checked_mul(16)
            .filter(|bytes| {
                pixel_count > 0
                    && pixel_count <= MAX_WORKER_PIXELS
                    && *bytes <= MAX_WORKER_IMAGE_BYTES
            })
            .ok_or_else(|| {
                RegistryError::Worker("worker image dimensions exceed pixel limits".into())
            })?;
        let mut pixels = Vec::with_capacity(image_bytes / 16);
        let mut chunk = vec![0; WORKER_RESPONSE_CHUNK_BYTES];
        let mut remaining_pixels = pixel_count;
        while remaining_pixels > 0 {
            let chunk_pixels = remaining_pixels.min(chunk.len() / 16);
            let chunk_bytes = chunk_pixels * 16;
            stdout
                .read_exact(&mut chunk[..chunk_bytes])
                .map_err(|error| RegistryError::Worker(format!("read worker image: {error}")))?;
            for bytes in chunk[..chunk_bytes].chunks_exact(16) {
                let pixel = [
                    f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
                    f32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
                    f32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
                    f32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
                ];
                if pixel.iter().any(|value| !value.is_finite()) {
                    return Err(RegistryError::Worker(
                        "worker returned a non-finite channel".into(),
                    ));
                }
                pixels.push(pixel);
            }
            remaining_pixels -= chunk_pixels;
        }
        if require_eof {
            let mut trailing = [0; 1];
            if stdout.read(&mut trailing).unwrap_or(0) != 0 {
                return Err(RegistryError::Worker(
                    "worker returned trailing bytes after its image".into(),
                ));
            }
        }
        WorkerResult::Image(pixels)
    } else {
        let Some(error) = response.error else {
            return Err(RegistryError::Worker(
                "worker failure response did not include a structured error".into(),
            ));
        };
        WorkerResult::Error(error)
    };
    Ok(result)
}

fn validate_baked_particle_positions(positions: Option<&[[f64; 2]]>) -> Result<(), RegistryError> {
    if positions.is_some_and(|positions| {
        positions.len() > MAX_BAKED_PARTICLE_POSITIONS
            || positions
                .iter()
                .flatten()
                .any(|value| !value.is_finite() || value.abs() > 1_000_000_000.0)
    }) {
        return Err(RegistryError::Worker(
            "baked particle positions exceed protocol limits".into(),
        ));
    }
    Ok(())
}

fn validated_particle_sprite(
    sprite: Option<&WorkerSprite>,
) -> Result<Option<WorkerSpriteHeader>, RegistryError> {
    let Some(sprite) = sprite else {
        return Ok(None);
    };
    let count = (sprite.width as usize)
        .checked_mul(sprite.height as usize)
        .filter(|count| *count > 0 && *count <= MAX_PARTICLE_SPRITE_PIXELS)
        .ok_or_else(|| RegistryError::Worker("particle sprite dimensions exceed limits".into()))?;
    if sprite.pixels.len() != count
        || sprite
            .pixels
            .iter()
            .flatten()
            .any(|channel| !channel.is_finite())
        || sprite
            .pixels
            .iter()
            .any(|pixel| !(0.0..=1.0).contains(&pixel[3]))
    {
        return Err(RegistryError::Worker(
            "particle sprite pixels are invalid".into(),
        ));
    }
    Ok(Some(WorkerSpriteHeader {
        width: sprite.width,
        height: sprite.height,
        pixel_count: count as u32,
    }))
}

fn validated_particle_sprite_atlas(
    atlas: Option<&WorkerSpriteAtlas>,
    positions: Option<&[[f64; 2]]>,
) -> Result<Option<WorkerSpriteAtlasHeader>, RegistryError> {
    let Some(atlas) = atlas else {
        return Ok(None);
    };
    let positions = positions.ok_or_else(|| {
        RegistryError::Worker("particle sprite atlas requires host particle positions".into())
    })?;
    if atlas.frames.is_empty() {
        if positions.is_empty() && atlas.particle_frame_indices.is_empty() {
            return Ok(Some(WorkerSpriteAtlasHeader {
                width: 0,
                height: 0,
                frame_count: 0,
                total_pixel_count: 0,
                particle_index_count: 0,
            }));
        }
        return Err(RegistryError::Worker(
            "particle sprite atlas frame count is invalid".into(),
        ));
    }
    if atlas.frames.len() > MAX_PARTICLE_SPRITE_FRAMES {
        return Err(RegistryError::Worker(
            "particle sprite atlas frame count is invalid".into(),
        ));
    }
    let mut total_pixels = 0usize;
    let dimensions = (atlas.frames[0].width, atlas.frames[0].height);
    for frame in &atlas.frames {
        let count = (frame.width as usize)
            .checked_mul(frame.height as usize)
            .filter(|count| {
                *count > 0 && frame.width == dimensions.0 && frame.height == dimensions.1
            })
            .ok_or_else(|| {
                RegistryError::Worker("particle sprite atlas dimensions are invalid".into())
            })?;
        total_pixels = total_pixels.checked_add(count).ok_or_else(|| {
            RegistryError::Worker("particle sprite atlas exceeds pixel limits".into())
        })?;
        if frame.pixels.len() != count
            || frame
                .pixels
                .iter()
                .flatten()
                .any(|channel| !channel.is_finite())
            || frame
                .pixels
                .iter()
                .any(|pixel| !(0.0..=1.0).contains(&pixel[3]))
        {
            return Err(RegistryError::Worker(
                "particle sprite atlas pixels are invalid".into(),
            ));
        }
    }
    if total_pixels > MAX_PARTICLE_SPRITE_PIXELS
        || positions.len() != atlas.particle_frame_indices.len()
        || positions.len() > MAX_BAKED_PARTICLE_POSITIONS
        || atlas
            .particle_frame_indices
            .iter()
            .any(|index| *index as usize >= atlas.frames.len())
        || atlas.frames.len() > u32::MAX as usize
        || total_pixels > u32::MAX as usize
        || positions.len() > u32::MAX as usize
    {
        return Err(RegistryError::Worker(
            "particle sprite atlas indices or aggregate dimensions exceed limits".into(),
        ));
    }
    Ok(Some(WorkerSpriteAtlasHeader {
        width: dimensions.0,
        height: dimensions.1,
        frame_count: atlas.frames.len() as u32,
        total_pixel_count: total_pixels as u32,
        particle_index_count: positions.len() as u32,
    }))
}

fn particle_sprite_atlas_bytes(atlas: Option<&WorkerSpriteAtlas>) -> usize {
    atlas.map_or(0, |atlas| {
        atlas
            .frames
            .iter()
            .map(|frame| frame.pixels.len() * 16)
            .sum::<usize>()
            + atlas.particle_frame_indices.len() * 4
    })
}

fn validate_sprite_capability(
    plugin: &RegisteredPlugin,
    sprite: Option<&WorkerSprite>,
    has_atlas: bool,
) -> Result<(), RegistryError> {
    if sprite.is_some()
        && !plugin
            .manifest
            .capabilities
            .iter()
            .any(|capability| capability == "particle-sprite-input.v1")
    {
        return Err(RegistryError::Worker(
            "worker manifest does not declare particle-sprite-input.v1".into(),
        ));
    }
    if has_atlas
        && !plugin
            .manifest
            .capabilities
            .iter()
            .any(|capability| capability == "particle-precomp-sprite.v1")
    {
        return Err(RegistryError::Worker(
            "worker manifest does not declare particle-precomp-sprite.v1".into(),
        ));
    }
    Ok(())
}

fn validate_particle_position_capability(
    plugin: &RegisteredPlugin,
    positions: Option<&[[f64; 2]]>,
) -> Result<(), RegistryError> {
    if positions.is_some()
        && !plugin
            .manifest
            .capabilities
            .iter()
            .any(|capability| capability == "particle-position-input.v1")
    {
        return Err(RegistryError::Worker(
            "worker manifest does not declare particle-position-input.v1".into(),
        ));
    }
    Ok(())
}

fn validate_particle_appearance_capability(
    plugin: &RegisteredPlugin,
    appearance: Option<&[crate::document::ParticleAppearanceSample]>,
) -> Result<(), RegistryError> {
    if appearance.is_some()
        && !plugin
            .manifest
            .capabilities
            .iter()
            .any(|capability| capability == "particle-appearance-input.v1")
    {
        return Err(RegistryError::Worker(
            "worker manifest does not declare particle-appearance-input.v1".into(),
        ));
    }
    Ok(())
}

fn validate_particle_over_life_capability(
    plugin: &RegisteredPlugin,
    appearance: Option<&[crate::document::ParticleResolvedAppearanceSample]>,
) -> Result<(), RegistryError> {
    if appearance.is_some()
        && !plugin
            .manifest
            .capabilities
            .iter()
            .any(|capability| capability == "particle-over-life-input.v1")
    {
        return Err(RegistryError::Worker(
            "worker manifest does not declare particle-over-life-input.v1".into(),
        ));
    }
    Ok(())
}

fn validate_particle_over_life_appearance(
    appearance: Option<&[crate::document::ParticleResolvedAppearanceSample]>,
    positions: Option<&[[f64; 2]]>,
) -> Result<(), RegistryError> {
    let Some(samples) = appearance else {
        return Ok(());
    };
    if positions.is_none_or(|positions| positions.len() != samples.len())
        || samples.len() > MAX_BAKED_PARTICLE_POSITIONS
        || samples.iter().any(|sample| {
            !sample.size_multiplier.is_finite()
                || !(0.0..=16.0).contains(&sample.size_multiplier)
                || !sample.rotation_degrees.is_finite()
                || !(-360.0..=360.0).contains(&sample.rotation_degrees)
                || sample
                    .color_multiplier
                    .iter()
                    .any(|value| !value.is_finite() || !(0.0..=16.0).contains(value))
                || !sample.opacity.is_finite()
                || !(0.0..=1.0).contains(&sample.opacity)
        })
        || particle_over_life_bytes(Some(samples)) > MAX_PARTICLE_OVER_LIFE_BYTES
    {
        return Err(RegistryError::Worker(
            "particle over-life payload is invalid or does not match positions".into(),
        ));
    }
    Ok(())
}

fn particle_over_life_bytes(
    samples: Option<&[crate::document::ParticleResolvedAppearanceSample]>,
) -> usize {
    samples.map_or(0, |samples| samples.len().saturating_mul(24))
}

fn append_particle_over_life_appearance(
    packet: &mut Vec<u8>,
    samples: Option<&[crate::document::ParticleResolvedAppearanceSample]>,
) {
    if let Some(samples) = samples {
        for sample in samples {
            for value in [
                sample.size_multiplier,
                sample.rotation_degrees,
                sample.color_multiplier[0],
                sample.color_multiplier[1],
                sample.color_multiplier[2],
                sample.opacity,
            ] {
                packet.extend_from_slice(&(value as f32).to_le_bytes());
            }
        }
    }
}

fn validate_particle_appearance(
    appearance: Option<&[crate::document::ParticleAppearanceSample]>,
    positions: Option<&[[f64; 2]]>,
) -> Result<(), RegistryError> {
    let Some(appearance) = appearance else {
        return Ok(());
    };
    if positions.is_none_or(|positions| positions.len() != appearance.len())
        || appearance.len() > MAX_BAKED_PARTICLE_POSITIONS
        || appearance.iter().any(|sample| {
            !sample.size_multiplier.is_finite()
                || !(0.0..=4.0).contains(&sample.size_multiplier)
                || !sample.rotation_degrees.is_finite()
                || !(-360.0..=360.0).contains(&sample.rotation_degrees)
                || sample
                    .color_multiplier
                    .iter()
                    .any(|channel| !channel.is_finite() || !(0.0..=4.0).contains(channel))
        })
        || particle_appearance_bytes(Some(appearance)) > MAX_PARTICLE_APPEARANCE_BYTES
    {
        return Err(RegistryError::Worker(
            "particle appearance payload is invalid or does not match positions".into(),
        ));
    }
    Ok(())
}

fn particle_appearance_bytes(
    appearance: Option<&[crate::document::ParticleAppearanceSample]>,
) -> usize {
    appearance.map_or(0, |samples| samples.len().saturating_mul(20))
}

fn append_particle_appearance(
    packet: &mut Vec<u8>,
    appearance: Option<&[crate::document::ParticleAppearanceSample]>,
) {
    if let Some(samples) = appearance {
        for sample in samples {
            for value in [
                sample.size_multiplier,
                sample.rotation_degrees,
                sample.color_multiplier[0],
                sample.color_multiplier[1],
                sample.color_multiplier[2],
            ] {
                packet.extend_from_slice(&(value as f32).to_le_bytes());
            }
        }
    }
}

fn append_particle_sprite(packet: &mut Vec<u8>, sprite: Option<&WorkerSprite>) {
    if let Some(sprite) = sprite {
        for pixel in &sprite.pixels {
            for channel in pixel {
                packet.extend_from_slice(&channel.to_le_bytes());
            }
        }
    }
}

fn append_particle_sprite_atlas(packet: &mut Vec<u8>, atlas: Option<&WorkerSpriteAtlas>) {
    if let Some(atlas) = atlas {
        for frame in &atlas.frames {
            for pixel in &frame.pixels {
                for channel in pixel {
                    packet.extend_from_slice(&channel.to_le_bytes());
                }
            }
        }
        for index in &atlas.particle_frame_indices {
            packet.extend_from_slice(&index.to_le_bytes());
        }
    }
}

pub(crate) fn validate_worker_parameters(
    plugin: &RegisteredPlugin,
    provided: &BTreeMap<String, f64>,
) -> Result<BTreeMap<String, f64>, RegistryError> {
    for id in provided.keys() {
        if !plugin
            .manifest
            .parameters
            .iter()
            .any(|parameter| &parameter.id == id)
        {
            return Err(RegistryError::Worker(format!(
                "parameter {id} is not declared by the plugin manifest"
            )));
        }
    }
    let mut resolved = BTreeMap::new();
    for parameter in &plugin.manifest.parameters {
        if !matches!(parameter.value_type.as_str(), "number" | "integer") {
            return Err(RegistryError::Worker(format!(
                "image worker does not support {} parameter {}",
                parameter.value_type, parameter.id
            )));
        }
        let value = provided
            .get(&parameter.id)
            .copied()
            .or_else(|| parameter.default.as_f64())
            .ok_or_else(|| {
                RegistryError::Worker(format!(
                    "parameter {} has no numeric default or supplied value",
                    parameter.id
                ))
            })?;
        let minimum = parameter
            .minimum
            .as_ref()
            .and_then(serde_json::Value::as_f64);
        let maximum = parameter
            .maximum
            .as_ref()
            .and_then(serde_json::Value::as_f64);
        if !value.is_finite()
            || (parameter.value_type == "integer" && value.fract() != 0.)
            || minimum.is_some_and(|bound| value < bound)
            || maximum.is_some_and(|bound| value > bound)
        {
            return Err(RegistryError::Worker(format!(
                "parameter {} is outside its manifest schema",
                parameter.id
            )));
        }
        resolved.insert(parameter.id.clone(), value);
    }
    Ok(resolved)
}

fn validate_analysis_job_parameters(
    plugin: &RegisteredPlugin,
    provided: &BTreeMap<String, serde_json::Value>,
) -> Result<(), RegistryError> {
    for (id, value) in provided {
        let parameter = plugin
            .manifest
            .parameters
            .iter()
            .find(|parameter| parameter.id == *id)
            .ok_or_else(|| {
                RegistryError::Worker(format!(
                    "analysis parameter {id} is not declared by the plugin manifest"
                ))
            })?;
        let numeric = value.as_f64().filter(|number| number.is_finite());
        let minimum = parameter
            .minimum
            .as_ref()
            .and_then(serde_json::Value::as_f64);
        let maximum = parameter
            .maximum
            .as_ref()
            .and_then(serde_json::Value::as_f64);
        let valid = match parameter.value_type.as_str() {
            "number" => numeric.is_some_and(|number| {
                minimum.is_none_or(|bound| number >= bound)
                    && maximum.is_none_or(|bound| number <= bound)
            }),
            "integer" => numeric.is_some_and(|number| {
                number.fract() == 0.
                    && minimum.is_none_or(|bound| number >= bound)
                    && maximum.is_none_or(|bound| number <= bound)
            }),
            "boolean" => value.is_boolean(),
            "string" | "enum" => value.as_str().is_some(),
            "vector2" | "vector3" | "vector4" | "color.rgba" => {
                let expected = match parameter.value_type.as_str() {
                    "vector2" => 2,
                    "vector3" => 3,
                    _ => 4,
                };
                value.as_array().is_some_and(|items| {
                    items.len() == expected
                        && items
                            .iter()
                            .all(|item| item.as_f64().is_some_and(f64::is_finite))
                })
            }
            _ => false,
        };
        if !valid {
            return Err(RegistryError::Worker(format!(
                "analysis parameter {id} does not match its manifest schema"
            )));
        }
    }
    Ok(())
}

impl PersistentEffectWorker {
    /// Start one explicitly selected persistent worker. Discovery alone never
    /// starts plugins; the host must choose this operation after its trust flow.
    pub fn start(
        plugin: &RegisteredPlugin,
        request_timeout: Duration,
    ) -> Result<Self, RegistryError> {
        Self::start_with_python(plugin, request_timeout, None)
    }

    fn start_with_python(
        plugin: &RegisteredPlugin,
        request_timeout: Duration,
        python_executable: Option<&Path>,
    ) -> Result<Self, RegistryError> {
        plugin.manifest.validate()?;
        let implementation = &plugin.manifest.implementation;
        if implementation.kind != "worker.stdio.persistent.v1" || implementation.version != 1 {
            return Err(RegistryError::Worker(
                "plugin does not declare persistent stdio worker v1".into(),
            ));
        }
        if implementation.args.len() > MAX_WORKER_ARGS
            || implementation.args.iter().any(|argument| {
                argument.len() > MAX_WORKER_ARGUMENT_BYTES || argument.as_bytes().contains(&0)
            })
        {
            return Err(RegistryError::Worker(
                "worker arguments exceed the declared host limits".into(),
            ));
        }
        let mut command = plugin_worker_command(plugin, python_executable)?;
        configure_worker_process_group(&mut command);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut process = WorkerProcess::new(
            command
                .spawn()
                .map_err(|error| RegistryError::Worker(format!("start plugin worker: {error}")))?,
        );
        let stdin = process
            .child
            .stdin
            .take()
            .ok_or_else(|| RegistryError::Worker("worker stdin unavailable".into()))?;
        let stdout = process
            .child
            .stdout
            .take()
            .ok_or_else(|| RegistryError::Worker("worker stdout unavailable".into()))?;
        let child = Arc::new(Mutex::new(process));
        let worker_child = Arc::clone(&child);
        let (request_tx, request_rx) = mpsc::sync_channel(1);
        let (response_tx, response_rx) = mpsc::sync_channel(1);
        let actor = thread::spawn(move || {
            let mut stdin = stdin;
            let mut stdout = stdout;
            while let Ok(PersistentWorkerCommand::Process {
                packet,
                pixel_count,
            }) = request_rx.recv()
            {
                let result =
                    exchange_persistent_worker_packet(&mut stdin, &mut stdout, packet, pixel_count);
                let failed = result.is_err() || matches!(&result, Ok(WorkerResult::Error(_)));
                if response_tx.send(result).is_err() || failed {
                    break;
                }
            }
            drop(stdin);
            drop(stdout);
            // Close the worker group when the actor leaves its request loop.
            if let Ok(mut child) = worker_child.lock() {
                let _ = terminate_worker_process_group(&mut child);
            }
        });
        CPU_EFFECT_WORKER_STARTS.fetch_add(1, Ordering::Relaxed);
        Ok(Self {
            plugin: plugin.clone(),
            requests: Some(request_tx),
            responses: response_rx,
            child,
            actor: Some(actor),
            request_timeout,
            failed: false,
        })
    }

    /// Send one frame through the same process. Requests are serialized and
    /// each frame has its own deadline.
    pub fn process(&mut self, request: &WorkerRequest) -> Result<WorkerResult, RegistryError> {
        if self.failed {
            return Err(RegistryError::Worker(format!(
                "worker {} is no longer available",
                self.plugin.manifest.id
            )));
        }
        let (packet, pixel_count) = persistent_request_packet(&self.plugin, request)?;
        let sent = self
            .requests
            .as_ref()
            .ok_or_else(|| RegistryError::Worker("worker session is closed".into()))?
            .send(PersistentWorkerCommand::Process {
                packet,
                pixel_count,
            });
        if sent.is_err() {
            self.stop();
            return Err(RegistryError::Worker("worker process has exited".into()));
        }
        match self.responses.recv_timeout(self.request_timeout) {
            Ok(Ok(result @ WorkerResult::Image(_))) => {
                CPU_EFFECT_WORKER_REQUESTS.fetch_add(1, Ordering::Relaxed);
                Ok(result)
            }
            Ok(Ok(result @ WorkerResult::Error(_))) => {
                self.stop();
                Ok(result)
            }
            Ok(Err(error)) => {
                self.stop();
                Err(error)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.stop();
                Err(RegistryError::Worker(format!(
                    "worker exceeded the {:.1}s request limit",
                    self.request_timeout.as_secs_f64()
                )))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.stop();
                Err(RegistryError::Worker("worker process has exited".into()))
            }
        }
    }

    pub fn process_id(&self) -> Option<u32> {
        self.child.lock().ok().map(|child| child.id())
    }

    /// Stop and reap this worker. Drop performs the same cleanup.
    pub fn stop(&mut self) {
        self.failed = true;
        self.requests.take();
        let cleanup_succeeded = self
            .child
            .lock()
            .map(|mut child| terminate_worker_process_group(&mut child).is_ok())
            .unwrap_or(false);
        if let Some(actor) = self.actor.take() {
            if cleanup_succeeded {
                let _ = actor.join();
            }
        }
    }
}

impl Drop for PersistentEffectWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn persistent_request_packet(
    plugin: &RegisteredPlugin,
    request: &WorkerRequest,
) -> Result<(Vec<u8>, usize), RegistryError> {
    let pixel_count = (request.width as usize)
        .checked_mul(request.height as usize)
        .filter(|count| *count > 0 && *count <= MAX_WORKER_PIXELS)
        .ok_or_else(|| RegistryError::Worker("image dimensions exceed worker limits".into()))?;
    if request.pixels.len() != pixel_count
        || request.time_den <= 0
        || request
            .pixels
            .iter()
            .flatten()
            .any(|value| !value.is_finite())
    {
        return Err(RegistryError::Worker(
            "worker frame dimensions, time or channels are invalid".into(),
        ));
    }
    validate_baked_particle_positions(request.baked_particle_positions.as_deref())?;
    validate_particle_appearance_capability(plugin, request.particle_appearance.as_deref())?;
    validate_particle_appearance(
        request.particle_appearance.as_deref(),
        request.baked_particle_positions.as_deref(),
    )?;
    validate_particle_over_life_capability(
        plugin,
        request.particle_over_life_appearance.as_deref(),
    )?;
    validate_particle_over_life_appearance(
        request.particle_over_life_appearance.as_deref(),
        request.baked_particle_positions.as_deref(),
    )?;
    if request.particle_appearance.is_some() && request.particle_over_life_appearance.is_some() {
        return Err(RegistryError::Worker(
            "static and over-life appearance payloads cannot be combined".into(),
        ));
    }
    validate_sprite_capability(
        plugin,
        request.particle_sprite.as_ref(),
        request.particle_sprite_atlas.is_some(),
    )?;
    let particle_sprite = validated_particle_sprite(request.particle_sprite.as_ref())?;
    let particle_sprite_atlas = validated_particle_sprite_atlas(
        request.particle_sprite_atlas.as_ref(),
        request.baked_particle_positions.as_deref(),
    )?;
    let params = validate_worker_parameters(plugin, &request.params)?;
    let header = serde_json::to_vec(&WorkerHeader {
        protocol: "aetherflow.effect-worker.persistent.v1",
        width: request.width,
        height: request.height,
        time_num: request.time_num,
        time_den: request.time_den,
        hdr: request.hdr,
        params: &params,
        baked_particle_count: request
            .baked_particle_positions
            .as_ref()
            .map(|positions| positions.len() as u32),
        particle_sprite,
        particle_sprite_atlas,
        particle_appearance_count: request
            .particle_appearance
            .as_ref()
            .map(|samples| samples.len() as u32),
        particle_over_life_appearance_count: request
            .particle_over_life_appearance
            .as_ref()
            .map(|samples| samples.len() as u32),
        particle_over_life_appearance_version: request
            .particle_over_life_appearance
            .as_ref()
            .map(|_| 1),
    })
    .map_err(|error| RegistryError::Worker(format!("encode request header: {error}")))?;
    if header.len() > MAX_WORKER_HEADER_BYTES {
        return Err(RegistryError::Worker("request header is too large".into()));
    }
    let position_bytes = request
        .baked_particle_positions
        .as_ref()
        .map_or(0, |positions| positions.len() * 16);
    let sprite_bytes = request
        .particle_sprite
        .as_ref()
        .map_or(0, |sprite| sprite.pixels.len() * 16);
    let atlas_bytes = particle_sprite_atlas_bytes(request.particle_sprite_atlas.as_ref());
    let appearance_bytes = particle_appearance_bytes(request.particle_appearance.as_deref());
    let over_life_bytes =
        particle_over_life_bytes(request.particle_over_life_appearance.as_deref());
    let packet_bytes = 4usize
        .checked_add(header.len())
        .and_then(|size| size.checked_add(pixel_count * 16))
        .and_then(|size| size.checked_add(position_bytes))
        .and_then(|size| size.checked_add(sprite_bytes))
        .and_then(|size| size.checked_add(atlas_bytes))
        .and_then(|size| size.checked_add(appearance_bytes))
        .and_then(|size| size.checked_add(over_life_bytes))
        .filter(|size| *size <= 80 * 1024 * 1024)
        .ok_or_else(|| {
            RegistryError::Worker("request exceeds the 80 MiB transport limit".into())
        })?;
    let mut packet = Vec::with_capacity(packet_bytes);
    packet.extend_from_slice(&(header.len() as u32).to_le_bytes());
    packet.extend_from_slice(&header);
    for pixel in &request.pixels {
        for channel in pixel {
            packet.extend_from_slice(&channel.to_le_bytes());
        }
    }
    if let Some(positions) = &request.baked_particle_positions {
        for [x, y] in positions {
            packet.extend_from_slice(&x.to_le_bytes());
            packet.extend_from_slice(&y.to_le_bytes());
        }
    }
    append_particle_sprite(&mut packet, request.particle_sprite.as_ref());
    append_particle_sprite_atlas(&mut packet, request.particle_sprite_atlas.as_ref());
    append_particle_appearance(&mut packet, request.particle_appearance.as_deref());
    append_particle_over_life_appearance(
        &mut packet,
        request.particle_over_life_appearance.as_deref(),
    );
    Ok((packet, pixel_count))
}

/// Apply a registered external image plugin to the renderer's actual image
/// type. The v1 worker contract is deliberately restricted to premultiplied
/// linear color RGBA until texture-data and matte ports have their own types.
pub fn apply_external_image_effect(
    plugin: &RegisteredPlugin,
    image: &mut crate::render::Image,
    params: BTreeMap<String, f64>,
) -> Result<(), RegistryError> {
    apply_external_image_effect_precision(plugin, image, params, false)
}

pub fn apply_external_image_effect_precision(
    plugin: &RegisteredPlugin,
    image: &mut crate::render::Image,
    params: BTreeMap<String, f64>,
    hdr: bool,
) -> Result<(), RegistryError> {
    let request = external_image_request(plugin, image, params, hdr, None, None, None, None, None)?;
    apply_worker_result(image, run_effect_worker(plugin, &request)?)
}

/// Apply the same typed image adapter through a persistent worker session.
pub fn apply_external_image_effect_with_worker(
    worker: &mut PersistentEffectWorker,
    image: &mut crate::render::Image,
    params: BTreeMap<String, f64>,
) -> Result<(), RegistryError> {
    apply_external_image_effect_with_worker_precision(worker, image, params, false)
}

pub fn apply_external_image_effect_with_worker_precision(
    worker: &mut PersistentEffectWorker,
    image: &mut crate::render::Image,
    params: BTreeMap<String, f64>,
    hdr: bool,
) -> Result<(), RegistryError> {
    apply_external_image_effect_with_worker_particle_positions(worker, image, params, hdr, None)
}

pub fn apply_external_image_effect_with_worker_particle_positions(
    worker: &mut PersistentEffectWorker,
    image: &mut crate::render::Image,
    params: BTreeMap<String, f64>,
    hdr: bool,
    baked_particle_positions: Option<Vec<[f64; 2]>>,
) -> Result<(), RegistryError> {
    apply_external_image_effect_with_worker_particle_payload(
        worker,
        image,
        params,
        hdr,
        baked_particle_positions,
        None,
        None,
        None,
        None,
    )
}

// This adapter forwards the independently optional protocol payloads without
// collapsing their validation or serialization boundaries.
#[allow(clippy::too_many_arguments)]
fn apply_external_image_effect_with_worker_particle_payload(
    worker: &mut PersistentEffectWorker,
    image: &mut crate::render::Image,
    params: BTreeMap<String, f64>,
    hdr: bool,
    baked_particle_positions: Option<Vec<[f64; 2]>>,
    particle_sprite: Option<WorkerSprite>,
    particle_sprite_atlas: Option<WorkerSpriteAtlas>,
    particle_appearance: Option<Vec<crate::document::ParticleAppearanceSample>>,
    particle_over_life_appearance: Option<Vec<crate::document::ParticleResolvedAppearanceSample>>,
) -> Result<(), RegistryError> {
    let request = external_image_request(
        &worker.plugin,
        image,
        params,
        hdr,
        baked_particle_positions,
        particle_sprite,
        particle_sprite_atlas,
        particle_appearance,
        particle_over_life_appearance,
    )?;
    apply_worker_result(image, worker.process(&request)?)
}

// Request construction keeps the separate capability payloads explicit so
// each can be validated before packet allocation.
#[allow(clippy::too_many_arguments)]
fn external_image_request(
    plugin: &RegisteredPlugin,
    image: &crate::render::Image,
    params: BTreeMap<String, f64>,
    hdr: bool,
    baked_particle_positions: Option<Vec<[f64; 2]>>,
    particle_sprite: Option<WorkerSprite>,
    particle_sprite_atlas: Option<WorkerSpriteAtlas>,
    particle_appearance: Option<Vec<crate::document::ParticleAppearanceSample>>,
    particle_over_life_appearance: Option<Vec<crate::document::ParticleResolvedAppearanceSample>>,
) -> Result<WorkerRequest, RegistryError> {
    if particle_sprite.is_some() && particle_sprite_atlas.is_some() {
        return Err(RegistryError::Worker(
            "image sprite and precomposition atlas cannot be submitted together".into(),
        ));
    }
    validate_sprite_capability(
        plugin,
        particle_sprite.as_ref(),
        particle_sprite_atlas.is_some(),
    )?;
    validate_particle_appearance_capability(plugin, particle_appearance.as_deref())?;
    validate_particle_appearance(
        particle_appearance.as_deref(),
        baked_particle_positions.as_deref(),
    )?;
    validate_particle_over_life_capability(plugin, particle_over_life_appearance.as_deref())?;
    validate_particle_over_life_appearance(
        particle_over_life_appearance.as_deref(),
        baked_particle_positions.as_deref(),
    )?;
    if particle_appearance.is_some() && particle_over_life_appearance.is_some() {
        return Err(RegistryError::Worker(
            "static and over-life appearance payloads cannot be combined".into(),
        ));
    }
    if !image.role.is_color() {
        return Err(RegistryError::Worker(
            "image workers currently accept color images only".into(),
        ));
    }
    let color_image = |port: &PortSchema| {
        port.value_type == "image.rgba32f.premultiplied"
            && port.coordinate_space == "top-left pixel-edge origin"
    };
    if plugin.manifest.inputs.len() != 1
        || plugin.manifest.outputs.len() != 1
        || !color_image(&plugin.manifest.inputs[0])
        || !color_image(&plugin.manifest.outputs[0])
    {
        return Err(RegistryError::Worker(
            "image worker requires one premultiplied color image input and output".into(),
        ));
    }
    Ok(WorkerRequest {
        width: image.width,
        height: image.height,
        time_num: image.time.num,
        time_den: image.time.den,
        hdr,
        params,
        pixels: image.pixels.clone(),
        baked_particle_positions,
        particle_sprite,
        particle_sprite_atlas,
        particle_appearance,
        particle_over_life_appearance,
    })
}

fn apply_worker_result(
    image: &mut crate::render::Image,
    result: WorkerResult,
) -> Result<(), RegistryError> {
    match result {
        WorkerResult::Image(pixels) if pixels.len() == image.pixels.len() => {
            image.pixels = pixels;
            Ok(())
        }
        WorkerResult::Image(_) => Err(RegistryError::Worker(
            "worker output dimensions do not match its input".into(),
        )),
        WorkerResult::Error(error) => Err(RegistryError::Worker(format!(
            "{}: {}",
            error.code, error.message
        ))),
    }
}

/// Execute a declared host-owned image adapter. This is not arbitrary plugin
/// code: the manifest selects a compiled allowlisted implementation.
pub fn apply_bundled_image_effect(
    plugin_id: &str,
    image: &mut crate::render::Image,
    amount: f64,
    hdr: bool,
) -> Result<(), RegistryError> {
    apply_bundled_image_effect_with_params(plugin_id, image, amount, &BTreeMap::new(), hdr)
}

pub fn apply_bundled_image_effect_with_params(
    plugin_id: &str,
    image: &mut crate::render::Image,
    amount: f64,
    params: &BTreeMap<String, f64>,
    hdr: bool,
) -> Result<(), RegistryError> {
    let plugin = checked_bundled_effect(plugin_id, amount, params)?;
    let params = resolved_plugin_parameters(plugin, params);
    if !image.role.is_color() {
        return Err(RegistryError::InvalidManifest(format!(
            "{} requires a color image",
            plugin.manifest.name
        )));
    }
    match plugin.manifest.implementation.command.as_str() {
        "channel_gain" => {
            for pixel in &mut image.pixels {
                apply_channel_gain_pixel(pixel, amount, hdr);
            }
            Ok(())
        }
        "invert" => {
            for pixel in &mut image.pixels {
                let alpha = pixel[3];
                for channel in &mut pixel[..3] {
                    let inverted = alpha - *channel;
                    *channel = (*channel * (1. - amount as f32) + inverted * amount as f32)
                        .clamp(0., alpha);
                }
            }
            Ok(())
        }
        "exposure" | "grayscale" | "contrast" | "saturation" | "hue" | "tint" | "curves" => {
            for pixel in &mut image.pixels {
                apply_builtin_color_pixel(
                    plugin.manifest.implementation.command.as_str(),
                    pixel,
                    amount,
                    &params,
                    hdr,
                );
            }
            Ok(())
        }
        adapter => Err(RegistryError::InvalidManifest(format!(
            "unknown bundled image adapter {adapter}"
        ))),
    }
}

pub fn apply_bundled_pixel_effect(
    plugin_id: &str,
    color: &mut [f64; 4],
    amount: f64,
    hdr: bool,
) -> Result<(), RegistryError> {
    apply_bundled_pixel_effect_with_params(plugin_id, color, amount, &BTreeMap::new(), hdr)
}

pub fn apply_bundled_pixel_effect_with_params(
    plugin_id: &str,
    color: &mut [f64; 4],
    amount: f64,
    params: &BTreeMap<String, f64>,
    hdr: bool,
) -> Result<(), RegistryError> {
    let plugin = checked_bundled_effect(plugin_id, amount, params)?;
    let params = resolved_plugin_parameters(plugin, params);
    match plugin.manifest.implementation.command.as_str() {
        "channel_gain" => {
            for channel in &mut color[..3] {
                let gained = *channel * amount;
                *channel = if hdr { gained } else { gained.clamp(0.0, 1.0) };
            }
            Ok(())
        }
        "invert" => {
            for channel in &mut color[..3] {
                *channel = *channel * (1. - amount) + (1. - *channel) * amount;
                if !hdr {
                    *channel = channel.clamp(0., 1.);
                }
            }
            Ok(())
        }
        "exposure" | "grayscale" | "contrast" | "saturation" | "hue" | "tint" | "curves" => {
            let mut rgba = color.map(|channel| channel as f32);
            apply_builtin_color_pixel(
                plugin.manifest.implementation.command.as_str(),
                &mut rgba,
                amount,
                &params,
                hdr,
            );
            *color = rgba.map(f64::from);
            Ok(())
        }
        adapter => Err(RegistryError::InvalidManifest(format!(
            "unknown bundled pixel adapter {adapter}"
        ))),
    }
}

fn checked_bundled_effect(
    plugin_id: &str,
    amount: f64,
    params: &BTreeMap<String, f64>,
) -> Result<&'static RegisteredPlugin, RegistryError> {
    let plugin = EffectPluginRegistry::bundled()?
        .get(plugin_id)
        .ok_or_else(|| {
            RegistryError::InvalidManifest(format!("unknown bundled effect {plugin_id}"))
        })?;
    let parameter = plugin
        .manifest
        .parameters
        .iter()
        .find(|parameter| parameter.id == "amount")
        .ok_or_else(|| {
            RegistryError::InvalidManifest(format!("{} has no amount schema", plugin.manifest.name))
        })?;
    let minimum = parameter
        .minimum
        .as_ref()
        .and_then(serde_json::Value::as_f64);
    let maximum = parameter
        .maximum
        .as_ref()
        .and_then(serde_json::Value::as_f64);
    let supported_adapter = matches!(
        (plugin_id, plugin.manifest.implementation.command.as_str()),
        (BUILTIN_COLOR_GAIN_ID, "channel_gain")
            | (BUILTIN_INVERT_ID, "invert")
            | (BUILTIN_EXPOSURE_ID, "exposure")
            | (BUILTIN_GRAYSCALE_ID, "grayscale")
            | (BUILTIN_CONTRAST_ID, "contrast")
            | (BUILTIN_SATURATION_ID, "saturation")
            | (BUILTIN_HUE_ID, "hue")
            | (BUILTIN_TINT_ID, "tint")
            | (BUILTIN_CURVES_ID, "curves")
    );
    let parameters_valid = params.iter().all(|(id, value)| {
        plugin
            .manifest
            .parameters
            .iter()
            .find(|parameter| parameter.id == *id && parameter.id != "amount")
            .and_then(|parameter| {
                Some((
                    parameter.minimum.as_ref()?.as_f64()?,
                    parameter.maximum.as_ref()?.as_f64()?,
                ))
            })
            .is_some_and(|(minimum, maximum)| {
                value.is_finite() && (minimum..=maximum).contains(value)
            })
    });
    if plugin.manifest.implementation.kind != "host.builtin.image.v1"
        || !supported_adapter
        || !parameters_valid
        || !amount.is_finite()
        || !matches!((minimum, maximum), (Some(minimum), Some(maximum)) if minimum <= amount && amount <= maximum)
    {
        return Err(RegistryError::InvalidManifest(format!(
            "{} amount is outside its manifest bounds",
            plugin.manifest.name
        )));
    }
    Ok(plugin)
}

fn resolved_plugin_parameters(
    plugin: &RegisteredPlugin,
    provided: &BTreeMap<String, f64>,
) -> BTreeMap<String, f64> {
    plugin
        .manifest
        .parameters
        .iter()
        .filter(|parameter| parameter.id != "amount")
        .filter_map(|parameter| {
            let value = provided
                .get(&parameter.id)
                .copied()
                .or_else(|| parameter.default.as_f64())?;
            Some((parameter.id.clone(), value))
        })
        .collect()
}

fn apply_channel_gain_pixel(pixel: &mut [f32; 4], amount: f64, hdr: bool) {
    let alpha = pixel[3];
    for channel in &mut pixel[..3] {
        let gained = *channel * amount as f32;
        *channel = if hdr {
            gained
        } else {
            gained.clamp(0.0, alpha)
        };
    }
}

/// Shared, alpha-safe color operations for bundled manifest adapters.
/// Pixel inputs are premultiplied, so all operations use alpha-scaled limits.
fn apply_builtin_color_pixel(
    command: &str,
    color: &mut [f32; 4],
    amount: f64,
    params: &BTreeMap<String, f64>,
    hdr: bool,
) {
    let amount = amount as f32;
    let alpha = color[3];
    let bound = |value: f32| if hdr { value } else { value.clamp(0., alpha) };
    let param = |id: &str| params.get(id).copied().unwrap_or(0.) as f32;
    match command {
        "exposure" => {
            let multiplier = 2f32.powf(amount);
            for channel in &mut color[..3] {
                *channel = bound(*channel * multiplier);
            }
        }
        "grayscale" => {
            let y = color[0] * 0.2126 + color[1] * 0.7152 + color[2] * 0.0722;
            for channel in &mut color[..3] {
                *channel = *channel * (1. - amount) + y * amount;
            }
        }
        "contrast" => {
            let midpoint = alpha * 0.5;
            for channel in &mut color[..3] {
                *channel = bound((*channel - midpoint) * amount + midpoint);
            }
        }
        "saturation" => {
            let y = color[0] * 0.2126 + color[1] * 0.7152 + color[2] * 0.0722;
            for channel in &mut color[..3] {
                *channel = bound(y + (*channel - y) * amount);
            }
        }
        "hue" => {
            let angle = amount.to_radians();
            let (sin, cos) = angle.sin_cos();
            let u = 1. / 3f32.sqrt();
            let old = *color;
            let dot = (old[0] + old[1] + old[2]) * u;
            for i in 0..3 {
                let next = old[i] * cos
                    + (old[(i + 2) % 3] * u - old[(i + 1) % 3] * u) * sin
                    + u * dot * (1. - cos);
                color[i] = bound(next);
            }
        }
        "tint" => {
            let y = color[0] * 0.2126 + color[1] * 0.7152 + color[2] * 0.0722;
            for (i, (black, white)) in [
                ("blackR", "whiteR"),
                ("blackG", "whiteG"),
                ("blackB", "whiteB"),
            ]
            .into_iter()
            .enumerate()
            {
                let black = param(black) * alpha;
                let white = param(white) * alpha;
                let mapped = black + (white - black) * (y / alpha.max(f32::EPSILON));
                color[i] = bound(color[i] * (1. - amount) + mapped * amount);
            }
        }
        "curves" => {
            let extended = ["master", "red", "green", "blue", "alpha"]
                .into_iter()
                .any(|channel| param(&format!("curve_{channel}_count")) > 0.);
            if extended {
                let mut rgba = color.map(f64::from);
                let effect = crate::document::Effect {
                    id: None,
                    animation: BTreeMap::new(),
                    expressions: Default::default(),
                    simulation_bake: None,
                    sprite_source: None,
                    curve_emitter: None,
                    emitter_source: None,
                    particle_appearance: None,
                    particle_over_life: None, rain_inputs:Default::default(),
                    params: params.clone(),
                    kind: "studio.aetherflow.curves".into(),
                    enabled: true,
                    amount: f64::from(amount),
                };
                crate::effects::apply_curves_premultiplied(&effect, &mut rgba, hdr);
                *color = rgba.map(|value| value as f32);
            } else {
                // Preserve the existing legacy path and its f32 arithmetic exactly.
                let values = ["black", "shadow", "mid", "light", "white"].map(param);
                for channel in &mut color[..3] {
                    let x = (*channel / alpha.max(f32::EPSILON)).clamp(0., 1.) * 4.;
                    let segment = (x.floor() as usize).min(3);
                    let curve = values[segment]
                        + (values[segment + 1] - values[segment]) * (x - segment as f32);
                    let mapped = curve * alpha;
                    *channel = bound(*channel * (1. - amount) + mapped * amount);
                }
            }
        }
        _ => {}
    }
}

fn read_u32(reader: &mut impl Read) -> Result<u32, RegistryError> {
    let mut bytes = [0; 4];
    reader
        .read_exact(&mut bytes)
        .map_err(|error| RegistryError::Worker(format!("read worker frame: {error}")))?;
    Ok(u32::from_le_bytes(bytes))
}

fn valid_reverse_dns(id: &str) -> bool {
    let mut components = id.split('.');
    let valid_component = |component: &str| {
        !component.is_empty()
            && component
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            && component
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_alphanumeric())
    };
    components.next().is_some_and(valid_component)
        && components.next().is_some_and(valid_component)
        && components.all(valid_component)
}

fn validate_ids<'a>(
    kind: &str,
    ids: impl Iterator<Item = &'a String>,
) -> Result<(), RegistryError> {
    let mut seen = std::collections::BTreeSet::new();
    for id in ids {
        if id.is_empty()
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            || !id
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_alphanumeric())
        {
            return Err(RegistryError::InvalidManifest(format!(
                "{kind} id {id:?} must use ASCII letters, digits, _ or -"
            )));
        }
        if !seen.insert(id) {
            return Err(RegistryError::InvalidManifest(format!(
                "duplicate {kind} id {id}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_camera_gpu_artifact_capability_is_accepted_by_manifest_registry() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/camera-solver-job")
            .join(MANIFEST_FILE);
        let mut registry = EffectPluginRegistry::default();
        registry.register_manifest(path).unwrap();
        let plugin = registry
            .get("com.aetherflow.builtin.camera-tracker")
            .unwrap();
        assert!(plugin
            .manifest
            .capabilities
            .iter()
            .any(|capability| { capability == "camera.gpu-artifacts.v1" }));
    }

    #[test]
    fn packaged_plugin_policy_cannot_be_downgraded_but_development_defaults_legacy() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-plugin-policy-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let resources = root.join("Contents/Resources");
        let executable = root.join("Contents/MacOS/afs-bridge");
        fs::create_dir_all(&resources).unwrap();
        fs::create_dir_all(executable.parent().unwrap()).unwrap();
        fs::write(
            resources.join(PLUGIN_SANDBOX_POLICY_RESOURCE),
            "macos-app-sandbox-required\n",
        )
        .unwrap();

        assert!(packaged_plugin_policy_required(&executable).unwrap());
        assert_eq!(
            requested_plugin_execution_policy(
                &[std::ffi::OsString::from("--plugin-sandbox=legacy")],
                true,
            )
            .unwrap(),
            PluginExecutionPolicy::MacOsSandboxRequired
        );
        assert_eq!(
            requested_plugin_execution_policy(&[], false).unwrap(),
            PluginExecutionPolicy::LegacyUnrestricted
        );
        assert_eq!(
            requested_plugin_execution_policy(
                &[std::ffi::OsString::from("--plugin-sandbox=legacy")],
                false,
            )
            .unwrap(),
            PluginExecutionPolicy::LegacyUnrestricted
        );
        assert!(requested_plugin_execution_policy(
            &[std::ffi::OsString::from("--plugin-sandbox=unknown")],
            false,
        )
        .is_err());

        fs::remove_dir_all(root).unwrap();
    }

    struct ReadCounter<R> {
        inner: R,
        calls: usize,
        max_read: usize,
    }

    impl<R: Read> Read for ReadCounter<R> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.calls += 1;
            let length = buffer.len().min(self.max_read);
            self.inner.read(&mut buffer[..length])
        }
    }

    fn image_response(protocol: &str, pixels: &[u8]) -> Vec<u8> {
        let header = serde_json::to_vec(&serde_json::json!({
            "protocol": protocol,
            "ok": true,
        }))
        .unwrap();
        let mut frame = Vec::with_capacity(4 + header.len() + pixels.len());
        frame.extend_from_slice(&(header.len() as u32).to_le_bytes());
        frame.extend_from_slice(&header);
        frame.extend_from_slice(pixels);
        frame
    }

    #[test]
    fn response_reader_uses_bounded_chunk_reads_for_full_preview_frame() {
        let pixel_count = 640 * 360;
        let mut payload = vec![0; pixel_count * 16];
        for (index, value) in [0.25_f32, -0.5, 1.5, 0.75].into_iter().enumerate() {
            payload[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let last = (pixel_count - 1) * 16;
        for (index, value) in [9.0_f32, 8.0, 7.0, 6.0].into_iter().enumerate() {
            payload[last + index * 4..last + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let frame = image_response("aetherflow.effect-worker.persistent.v1", &payload);
        let mut reader = ReadCounter {
            inner: std::io::Cursor::new(frame),
            calls: 0,
            max_read: usize::MAX,
        };

        let WorkerResult::Image(pixels) = read_worker_response(
            &mut reader,
            pixel_count,
            "aetherflow.effect-worker.persistent.v1",
            false,
        )
        .unwrap() else {
            panic!("expected image response");
        };
        assert_eq!(pixels[0], [0.25, -0.5, 1.5, 0.75]);
        assert_eq!(pixels[1], [0.0; 4]);
        assert_eq!(pixels[pixel_count - 1], [9.0, 8.0, 7.0, 6.0]);
        let payload_reads = pixel_count.div_ceil(WORKER_RESPONSE_CHUNK_BYTES / 16);
        assert!(reader.calls <= payload_reads + 3, "{} reads", reader.calls);
        assert!(reader.calls < pixel_count * 4);
    }

    #[test]
    fn response_reader_handles_short_reads_truncation_and_nonfinite_pixels() {
        let values = [0.1_f32, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
        let payload: Vec<_> = values.into_iter().flat_map(f32::to_le_bytes).collect();
        let frame = image_response("aetherflow.effect-worker.persistent.v1", &payload);
        let mut reader = ReadCounter {
            inner: std::io::Cursor::new(frame.clone()),
            calls: 0,
            max_read: 3,
        };
        assert_eq!(
            read_worker_response(
                &mut reader,
                2,
                "aetherflow.effect-worker.persistent.v1",
                false,
            )
            .unwrap(),
            WorkerResult::Image(vec![[0.1, 0.2, 0.3, 0.4], [0.5, 0.6, 0.7, 0.8]])
        );
        assert!(reader.calls > 3);

        let mut truncated = frame.clone();
        truncated.pop();
        assert!(read_worker_response(
            &mut std::io::Cursor::new(truncated),
            2,
            "aetherflow.effect-worker.persistent.v1",
            false,
        )
        .unwrap_err()
        .to_string()
        .contains("read worker image"));

        let mut nonfinite = payload;
        nonfinite[4..8].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(read_worker_response(
            &mut std::io::Cursor::new(image_response(
                "aetherflow.effect-worker.persistent.v1",
                &nonfinite,
            )),
            2,
            "aetherflow.effect-worker.persistent.v1",
            false,
        )
        .unwrap_err()
        .to_string()
        .contains("non-finite channel"));
    }

    #[test]
    fn response_reader_preserves_persistent_boundaries_and_one_shot_eof() {
        let first_payload = [1.0_f32, 2.0, 3.0, 4.0]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>();
        let second_payload = [5.0_f32, 6.0, 7.0, 8.0]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>();
        let mut stream = image_response("aetherflow.effect-worker.persistent.v1", &first_payload);
        stream.extend(image_response(
            "aetherflow.effect-worker.persistent.v1",
            &second_payload,
        ));
        let mut reader = std::io::Cursor::new(stream);
        assert_eq!(
            read_worker_response(
                &mut reader,
                1,
                "aetherflow.effect-worker.persistent.v1",
                false,
            )
            .unwrap(),
            WorkerResult::Image(vec![[1.0, 2.0, 3.0, 4.0]])
        );
        assert_eq!(
            read_worker_response(
                &mut reader,
                1,
                "aetherflow.effect-worker.persistent.v1",
                false,
            )
            .unwrap(),
            WorkerResult::Image(vec![[5.0, 6.0, 7.0, 8.0]])
        );

        let mut one_shot = image_response("aetherflow.effect-worker.v1", &first_payload);
        assert_eq!(
            read_worker_response(
                &mut std::io::Cursor::new(one_shot.clone()),
                1,
                "aetherflow.effect-worker.v1",
                true,
            )
            .unwrap(),
            WorkerResult::Image(vec![[1.0, 2.0, 3.0, 4.0]])
        );
        one_shot.push(0);
        assert!(read_worker_response(
            &mut std::io::Cursor::new(one_shot),
            1,
            "aetherflow.effect-worker.v1",
            true,
        )
        .unwrap_err()
        .to_string()
        .contains("trailing bytes"));
    }

    #[test]
    fn response_reader_preserves_structured_errors_and_rejects_bad_headers() {
        let error_header = serde_json::to_vec(&serde_json::json!({
            "protocol": "aetherflow.effect-worker.persistent.v1",
            "ok": false,
            "error": {"code": "FAILED", "message": "fixture failure"},
        }))
        .unwrap();
        let mut error_frame = Vec::new();
        error_frame.extend_from_slice(&(error_header.len() as u32).to_le_bytes());
        error_frame.extend_from_slice(&error_header);
        assert_eq!(
            read_worker_response(
                &mut std::io::Cursor::new(error_frame),
                1,
                "aetherflow.effect-worker.persistent.v1",
                false,
            )
            .unwrap(),
            WorkerResult::Error(WorkerFailure {
                code: "FAILED".into(),
                message: "fixture failure".into(),
            })
        );

        let mut bad_protocol = image_response("wrong.protocol", &[0; 16]);
        assert!(read_worker_response(
            &mut std::io::Cursor::new(std::mem::take(&mut bad_protocol)),
            1,
            "aetherflow.effect-worker.persistent.v1",
            false,
        )
        .unwrap_err()
        .to_string()
        .contains("protocol identifier mismatch"));

        let malformed = [0_u8; 4];
        assert!(read_worker_response(
            &mut std::io::Cursor::new(malformed),
            1,
            "aetherflow.effect-worker.persistent.v1",
            false,
        )
        .unwrap_err()
        .to_string()
        .contains("invalid response header length"));

        assert!(read_worker_response(
            &mut std::io::Cursor::new(image_response(
                "aetherflow.effect-worker.persistent.v1",
                &[],
            )),
            MAX_WORKER_PIXELS + 1,
            "aetherflow.effect-worker.persistent.v1",
            false,
        )
        .unwrap_err()
        .to_string()
        .contains("pixel limits"));
    }

    #[test]
    fn particle_sprite_transport_requires_manifest_capability_and_is_bounded() {
        let sprite = WorkerSprite {
            width: 2,
            height: 1,
            pixels: vec![[0.5, 0.0, 0.0, 0.5], [0.0, 0.25, 0.5, 0.5]],
        };
        let mut plugin = RegisteredPlugin {
            manifest_path: PathBuf::new(),
            manifest: example_manifest(),
        };
        assert!(validate_sprite_capability(&plugin, Some(&sprite), false).is_err());
        plugin
            .manifest
            .capabilities
            .push("particle-sprite-input.v1".into());
        let request = WorkerRequest {
            width: 1,
            height: 1,
            time_num: 0,
            time_den: 1,
            hdr: false,
            params: [("gain".to_owned(), 1.0)].into_iter().collect(),
            pixels: vec![[0.0; 4]],
            baked_particle_positions: None,
            particle_sprite: Some(sprite.clone()),
            particle_sprite_atlas: None,
            particle_appearance: None,
            particle_over_life_appearance: None,
        };
        let (packet, pixel_count) = persistent_request_packet(&plugin, &request).unwrap();
        assert_eq!(pixel_count, 1);
        let header_size = u32::from_le_bytes(packet[..4].try_into().unwrap()) as usize;
        let header: serde_json::Value =
            serde_json::from_slice(&packet[4..4 + header_size]).unwrap();
        assert_eq!(header["particleSprite"]["width"], 2);
        assert_eq!(header["particleSprite"]["height"], 1);
        assert_eq!(header["particleSprite"]["pixelCount"], 2);
        let tail = &packet[4 + header_size + 16..];
        let values: Vec<f32> = tail
            .chunks_exact(4)
            .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
            .collect();
        assert_eq!(
            values,
            sprite.pixels.into_iter().flatten().collect::<Vec<_>>()
        );

        let oversized = WorkerSprite {
            width: 1025,
            height: 1024,
            pixels: vec![],
        };
        assert!(validated_particle_sprite(Some(&oversized)).is_err());
    }

    #[test]
    fn over_life_transport_is_versioned_six_float_and_requires_capability() {
        let mut plugin = RegisteredPlugin {
            manifest_path: PathBuf::new(),
            manifest: example_manifest(),
        };
        let request = WorkerRequest {
            width: 1,
            height: 1,
            time_num: 0,
            time_den: 1,
            hdr: false,
            params: [("gain".into(), 1.0)].into_iter().collect(),
            pixels: vec![[0.0; 4]],
            baked_particle_positions: Some(vec![[0.5, 0.5]]),
            particle_sprite: None,
            particle_sprite_atlas: None,
            particle_appearance: None,
            particle_over_life_appearance: Some(vec![
                crate::document::ParticleResolvedAppearanceSample {
                    size_multiplier: 2.0,
                    rotation_degrees: 15.0,
                    color_multiplier: [1.0, 0.5, 2.0],
                    opacity: 0.25,
                },
            ]),
        };
        assert!(persistent_request_packet(&plugin, &request)
            .unwrap_err()
            .to_string()
            .contains("particle-over-life-input.v1"));
        plugin
            .manifest
            .capabilities
            .push("particle-position-input.v1".into());
        plugin
            .manifest
            .capabilities
            .push("particle-over-life-input.v1".into());
        let (packet, _) = persistent_request_packet(&plugin, &request).unwrap();
        let header_size = u32::from_le_bytes(packet[..4].try_into().unwrap()) as usize;
        let header: serde_json::Value =
            serde_json::from_slice(&packet[4..4 + header_size]).unwrap();
        assert_eq!(header["particleOverLifeAppearanceCount"], 1);
        assert_eq!(header["particleOverLifeAppearanceVersion"], 1);
        let payload_start = 4 + header_size + 16 + 16;
        assert_eq!(packet.len() - payload_start, 24);
        assert_eq!(
            f32::from_le_bytes(packet[payload_start..payload_start + 4].try_into().unwrap()),
            2.0
        );
        assert_eq!(
            f32::from_le_bytes(
                packet[payload_start + 20..payload_start + 24]
                    .try_into()
                    .unwrap()
            ),
            0.25
        );
    }

    #[test]
    fn particle_over_life_worker_matches_native_host_pixels() {
        let _runtime_lock = external_runtime_test_lock();
        let root = std::env::temp_dir().join(format!(
            "afs-over-life-worker-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let package = root.join("external-builtin-particles");
        fs::create_dir_all(&package).unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/external-builtin-particles");
        fs::copy(source.join(MANIFEST_FILE), package.join(MANIFEST_FILE)).unwrap();
        fs::copy(
            source.join("generator_worker.py"),
            package.join("generator_worker.py"),
        )
        .unwrap();
        declare_test_only_cpu_reference_worker(&package, "generator_worker.py", Some("particles"));
        let id = "com.aetherflow.builtin.particles";
        configure_external_effects(&root, [id.to_owned()].into_iter().collect()).unwrap();
        let mut effect = crate::effects::default_effect("particles");
        for (key, value) in [
            ("particle_system_version", 1.0),
            ("emitter_shape", 3.0),
            ("emission_mode", 1.0),
            ("burst_count", 2.0),
            ("burst_time", 0.0),
            ("seed", 1.0),
            ("lifetime", 2.0),
            ("velocity_x", 0.0),
            ("velocity_y", 0.0),
            ("sprite_size", 1.5),
        ] {
            effect.params.insert(key.into(), value);
        }
        effect.emitter_source = Some(crate::document::ParticleEmitterSource {
            source_layer_id: "test-image-source".into(),
            sampling: crate::document::ParticleEmitterSampling::AlphaWeighted,
            precomp_frame: None,
        });
        effect.particle_over_life = Some(crate::document::ParticleOverLifeV1 {
            size: Some(vec![[0.0, 1.0], [1.0, 2.0]]),
            opacity: Some(vec![[0.0, 1.0], [1.0, 0.5]]),
            red: Some(vec![[0.0, 1.0], [1.0, 0.5]]),
            green: None,
            blue: None,
        });
        let positions = vec![[2.5, 3.5], [8.5, 3.5], [5.5, 9.5]];
        let samples = vec![
            crate::document::ParticleResolvedAppearanceSample {
                size_multiplier: 1.0,
                rotation_degrees: 0.0,
                color_multiplier: [1.0, 1.0, 1.0],
                opacity: 1.0,
            },
            crate::document::ParticleResolvedAppearanceSample {
                size_multiplier: 2.0,
                rotation_degrees: 45.0,
                color_multiplier: [0.5, 1.0, 1.0],
                opacity: 0.0,
            },
            crate::document::ParticleResolvedAppearanceSample {
                size_multiplier: 0.75,
                rotation_degrees: -30.0,
                color_multiplier: [1.0, 0.5, 1.0],
                opacity: 0.5,
            },
        ];
        let make_image = || crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 12,
            height: 12,
            time: crate::document::Time::new(1, 1).unwrap(),
            pixels: vec![[0.0; 4]; 144],
        };
        let mut host = make_image();
        crate::effects::apply_particle_system_with_resolved_over_life_appearance(
            &mut host,
            &effect,
            &effect,
            None,
            None,
            Some(&positions),
            None,
            Some(&samples),
        )
        .unwrap();
        let mut external = make_image();
        let mut params = effect.params.clone();
        params.insert("amount".into(), effect.amount);
        assert!(
            apply_enabled_external_image_effect_with_particle_payload_and_appearance(
                id,
                &mut external,
                params,
                false,
                Some(positions),
                None,
                None,
                None,
                Some(samples),
            )
            .unwrap()
        );
        for (pixel_index, (actual_pixel, expected_pixel)) in
            external.pixels.iter().zip(&host.pixels).enumerate()
        {
            for (channel, (actual, expected)) in actual_pixel.iter().zip(expected_pixel).enumerate()
            {
                assert!(
                    (actual - expected).abs() < 2e-6,
                    "pixel ({}, {}), channel {channel}: {actual} != {expected}",
                    pixel_index % external.width as usize,
                    pixel_index / external.width as usize,
                );
            }
        }
        configure_external_effects(&root, BTreeSet::new()).unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn particle_position_transport_requires_explicit_capability() {
        let positions = [[1.0, 2.0], [3.5, 4.25]];
        let mut plugin = RegisteredPlugin {
            manifest_path: PathBuf::new(),
            manifest: example_manifest(),
        };
        assert!(validate_particle_position_capability(&plugin, Some(&positions)).is_err());
        assert!(validate_particle_position_capability(&plugin, None).is_ok());
        plugin
            .manifest
            .capabilities
            .push("particle-position-input.v1".into());
        assert!(validate_particle_position_capability(&plugin, Some(&positions)).is_ok());
        assert!(validate_baked_particle_positions(Some(&positions)).is_ok());
        assert!(validate_baked_particle_positions(Some(&[[f64::NAN, 0.0]])).is_err());
        assert!(validate_baked_particle_positions(Some(&[[1.0e12, 0.0]])).is_err());
    }

    #[test]
    fn particle_sprite_atlas_is_bounded_and_requires_brokered_positions() {
        let frame = |color| WorkerSprite {
            width: 1,
            height: 1,
            pixels: vec![color],
        };
        let atlas = WorkerSpriteAtlas {
            frames: vec![frame([0.5, 0.0, 0.0, 0.5]), frame([0.0, 0.5, 0.0, 0.5])],
            particle_positions: vec![[1.0, 2.0], [3.0, 4.0]],
            particle_frame_indices: vec![1, 0],
        };
        let header = validated_particle_sprite_atlas(Some(&atlas), Some(&atlas.particle_positions))
            .unwrap()
            .unwrap();
        assert_eq!(header.frame_count, 2);
        assert_eq!(header.total_pixel_count, 2);
        assert_eq!(header.particle_index_count, 2);
        let mut packet = Vec::new();
        append_particle_sprite_atlas(&mut packet, Some(&atlas));
        assert_eq!(packet.len(), 2 * 16 + 2 * 4);
        assert!(validated_particle_sprite_atlas(Some(&atlas), None).is_err());
        let mut malformed = atlas.clone();
        malformed.particle_frame_indices[1] = 2;
        assert!(validated_particle_sprite_atlas(
            Some(&malformed),
            Some(&malformed.particle_positions)
        )
        .is_err());
        let mut too_many = atlas;
        too_many.frames = (0..MAX_PARTICLE_SPRITE_FRAMES + 1)
            .map(|_| frame([0.0, 0.0, 0.0, 0.0]))
            .collect();
        too_many.particle_frame_indices = vec![0, 0];
        assert!(validated_particle_sprite_atlas(
            Some(&too_many),
            Some(&too_many.particle_positions)
        )
        .is_err());
    }

    #[test]
    fn persistent_worker_packet_carries_precomp_atlas_after_brokered_positions() {
        let pixel = |color| WorkerSprite {
            width: 1,
            height: 1,
            pixels: vec![color],
        };
        let atlas = WorkerSpriteAtlas {
            frames: vec![pixel([0.5, 0.0, 0.0, 0.5]), pixel([0.0, 0.5, 0.0, 0.5])],
            particle_positions: vec![[1.0, 2.0], [3.0, 4.0]],
            particle_frame_indices: vec![1, 0],
        };
        let mut plugin = RegisteredPlugin {
            manifest_path: PathBuf::new(),
            manifest: example_manifest(),
        };
        plugin
            .manifest
            .capabilities
            .push("particle-precomp-sprite.v1".into());
        let request = WorkerRequest {
            width: 1,
            height: 1,
            time_num: 0,
            time_den: 1,
            hdr: false,
            params: [("gain".into(), 1.0)].into_iter().collect(),
            pixels: vec![[0.0; 4]],
            baked_particle_positions: Some(atlas.particle_positions.clone()),
            particle_sprite: None,
            particle_sprite_atlas: Some(atlas),
            particle_appearance: None,
            particle_over_life_appearance: None,
        };
        let (packet, _) = persistent_request_packet(&plugin, &request).unwrap();
        let header_size = u32::from_le_bytes(packet[..4].try_into().unwrap()) as usize;
        let header: serde_json::Value =
            serde_json::from_slice(&packet[4..4 + header_size]).unwrap();
        assert_eq!(header["particleSpriteAtlas"]["frameCount"], 2);
        assert_eq!(header["particleSpriteAtlas"]["particleIndexCount"], 2);
        let tail = &packet[4 + header_size + 16 + 32..];
        assert_eq!(&tail[32..], &[1, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn codesign_entitlement_parser_uses_stdout_and_requires_exact_true_keys() {
        // `codesign --display --entitlements :-` writes this plist to stdout;
        // its stderr contains ordinary identity diagnostics instead.
        let stdout = br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>com.apple.security.app-sandbox</key><true/>
<key>com.apple.security.inherit</key><true/>
</dict></plist>
"#;
        let stderr = b"Executable=/tmp/helper\n";
        assert!(validate_entitlements_output(
            stdout,
            &[
                "com.apple.security.app-sandbox",
                "com.apple.security.inherit"
            ]
        )
        .is_ok());
        assert!(validate_entitlements_output(
            stderr,
            &[
                "com.apple.security.app-sandbox",
                "com.apple.security.inherit"
            ]
        )
        .is_err());
        let extra_key = br#"<plist version="1.0"><dict>
<key>com.apple.security.app-sandbox</key><true/>
<key>com.apple.security.network.client</key><false/>
</dict></plist>"#;
        assert!(
            validate_entitlements_output(extra_key, &["com.apple.security.app-sandbox"]).is_err()
        );
    }

    #[test]
    fn python_runtime_resolution_checks_path_without_running_package_code() {
        let directory = std::env::temp_dir().join(format!(
            "aetherflow-worker-runtime-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let marker = directory.join("was-run");
        let executable = directory.join("python3");
        fs::write(
            &executable,
            format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = std::env::join_paths([&directory]).unwrap();
        assert_eq!(
            resolve_worker_executable_in_path("python3", &path),
            Some(executable)
        );
        assert!(
            !marker.exists(),
            "runtime detection must not execute packages"
        );
        assert_eq!(
            worker_command("python3", Some(Path::new("/custom/python3"))),
            "/custom/python3"
        );
        assert_eq!(
            worker_command("native-filter", Some(Path::new("/custom/python3"))),
            "native-filter"
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn roto_brush_package_is_a_trusted_analysis_job_contract() {
        let manifest: EffectPluginManifest = serde_json::from_str(include_str!(
            "../examples/plugins/roto-brush/aetherflow-effect.json"
        ))
        .unwrap();
        manifest.validate().unwrap();
        assert_eq!(manifest.id, BUILTIN_ROTO_BRUSH_ID);
        assert!(supports_external_analysis_job(&RegisteredPlugin {
            manifest_path: PathBuf::from("roto-brush/aetherflow-effect.json"),
            manifest,
        }));
    }

    #[test]
    fn bundled_packages_install_without_overwriting_or_enabling_user_code() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-plugin-install-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let source = root.join("bundled");
        let destination = root.join("user-effects");
        let package = source.join("channel-gain");
        fs::create_dir_all(&package).unwrap();
        fs::write(
            package.join(MANIFEST_FILE),
            serde_json::to_vec(&example_manifest()).unwrap(),
        )
        .unwrap();
        fs::write(
            package.join("gain_worker.py"),
            b"must not execute during install",
        )
        .unwrap();

        assert_eq!(
            install_missing_effect_packages(&source, &destination).unwrap(),
            vec!["studio.example.channel-gain"]
        );
        let installed_worker = destination.join("channel-gain/gain_worker.py");
        assert_eq!(
            fs::read_to_string(&installed_worker).unwrap(),
            "must not execute during install"
        );
        fs::write(&installed_worker, "user edit").unwrap();
        assert!(install_missing_effect_packages(&source, &destination)
            .unwrap()
            .is_empty());
        assert_eq!(fs::read_to_string(installed_worker).unwrap(), "user edit");
        assert!(EffectPluginRegistry::load_directory(&destination).is_ok());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn first_party_package_defaults_require_an_exact_bundled_copy() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-plugin-provenance-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let bundled = root.join("bundle");
        let installed = root.join("installed");
        let package = bundled.join("official-effect");
        fs::create_dir_all(&package).unwrap();
        let mut bundled_manifest = example_manifest();
        bundled_manifest.implementation.kind = "worker.stdio.persistent.v1".into();
        fs::write(
            package.join(MANIFEST_FILE),
            serde_json::to_vec(&bundled_manifest).unwrap(),
        )
        .unwrap();
        fs::write(package.join("worker.py"), b"first-party bytes").unwrap();
        install_missing_effect_packages(&bundled, &installed).unwrap();

        assert_eq!(
            bundled_effect_package_ids_exact_match(&bundled, &installed).unwrap(),
            ["studio.example.channel-gain".to_owned()]
                .into_iter()
                .collect()
        );

        let third_party = installed.join("third-party");
        fs::create_dir_all(&third_party).unwrap();
        let mut third_party_manifest = example_manifest();
        third_party_manifest.id = "studio.example.channel-gain".into();
        fs::write(
            third_party.join(MANIFEST_FILE),
            serde_json::to_vec(&third_party_manifest).unwrap(),
        )
        .unwrap();
        fs::write(third_party.join("worker.py"), b"different package").unwrap();
        assert_eq!(
            bundled_effect_package_ids_exact_match(&bundled, &installed).unwrap(),
            ["studio.example.channel-gain".to_owned()]
                .into_iter()
                .collect()
        );

        fs::write(
            installed.join("official-effect/worker.py"),
            b"user-modified code",
        )
        .unwrap();
        assert!(bundled_effect_package_ids_exact_match(&bundled, &installed)
            .unwrap()
            .is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn gpu_bundle_defaults_require_exact_valid_gpu_package_bytes() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-gpu-plugin-provenance-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let bundled = root.join("bundle");
        let installed = root.join("installed");
        let package = bundled.join("external-builtin-blur");
        fs::create_dir_all(&package).unwrap();
        fs::write(
            package.join(MANIFEST_FILE),
            include_bytes!("../examples/plugins/external-builtin-blur/aetherflow-effect.json"),
        )
        .unwrap();
        fs::write(
            package.join("blur.wgsl"),
            include_bytes!("../examples/plugins/external-builtin-blur/blur.wgsl"),
        )
        .unwrap();
        install_missing_effect_packages(&bundled, &installed).unwrap();

        let manifest: EffectPluginManifest =
            serde_json::from_slice(&fs::read(package.join(MANIFEST_FILE)).unwrap()).unwrap();
        let plugin = RegisteredPlugin {
            manifest_path: installed.join("external-builtin-blur").join(MANIFEST_FILE),
            manifest: manifest.clone(),
        };
        assert!(supports_external_gpu_image_effect(&plugin));
        assert!(!supports_external_image_worker(&plugin));
        assert_eq!(
            bundled_effect_package_ids_exact_match(&bundled, &installed).unwrap(),
            [manifest.id.clone()].into_iter().collect()
        );

        fs::remove_file(installed.join("external-builtin-blur/blur.wgsl")).unwrap();
        assert!(!supports_external_gpu_image_effect(&plugin));
        assert!(bundled_effect_package_ids_exact_match(&bundled, &installed)
            .unwrap()
            .is_empty());

        let mut invalid = plugin;
        invalid.manifest.gpu.as_mut().unwrap().shader_path = "../outside.wgsl".into();
        assert!(!supports_external_gpu_image_effect(&invalid));
        let _ = fs::remove_dir_all(root);
    }
    fn external_runtime_test_lock() -> std::sync::MutexGuard<'static, ()> {
        super::external_runtime_test_guard()
    }

    fn one_shot_cpu_oracle_package(label: &str) -> (PathBuf, RegisteredPlugin) {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-one-shot-cpu-oracle-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let mut manifest = example_manifest();
        manifest.implementation.kind = "worker.stdio.v1".into();
        manifest.implementation.command = "python3".into();
        manifest.implementation.args = vec!["gain_worker.py".into()];
        fs::write(
            root.join(MANIFEST_FILE),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        fs::write(
            root.join("gain_worker.py"),
            concat!(
                "import json,struct,sys\n",
                "data=sys.stdin.buffer.read()\n",
                "n=struct.unpack_from('<I',data)[0]\n",
                "header=json.loads(data[4:4+n])\n",
                "pixels=bytearray(data[4+n:])\n",
                "gain=float(header['params'].get('gain',1.0))\n",
                "for offset in range(0,len(pixels),16):\n",
                " r,g,b,a=struct.unpack_from('<4f',pixels,offset)\n",
                " struct.pack_into('<4f',pixels,offset,r*gain,g*gain,b*gain,a)\n",
                "response=json.dumps({'protocol':'aetherflow.effect-worker.v1','ok':True},separators=(',',':')).encode()\n",
                "out=sys.stdout.buffer; out.write(struct.pack('<I',len(response))+response+pixels); out.flush()\n",
            ),
        )
        .unwrap();
        let mut registry = EffectPluginRegistry::default();
        registry
            .register_manifest(root.join(MANIFEST_FILE))
            .unwrap();
        (root, registry.get(&manifest.id).unwrap().clone())
    }

    fn declare_test_only_cpu_reference_worker(
        package: &Path,
        worker_script: &str,
        mode: Option<&str>,
    ) {
        let manifest_path = package.join(MANIFEST_FILE);
        let mut manifest: EffectPluginManifest =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        manifest.implementation.kind = "worker.stdio.persistent.v1".into();
        manifest
            .capabilities
            .retain(|capability| capability != GPU_PARTICLE_PIXEL_CENTER_CLIP_CAPABILITY);
        manifest.implementation.version = 1;
        manifest.implementation.command = "python3".into();
        manifest.implementation.args = std::iter::once(worker_script.to_owned())
            .chain(mode.map(str::to_owned))
            .collect();
        manifest.gpu = None;
        fs::write(manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    }

    fn example_manifest() -> EffectPluginManifest {
        EffectPluginManifest {
            api_version: API_VERSION,
            id: "studio.example.channel-gain".into(),
            version: "0.1.0".into(),
            name: "Channel Gain Example".into(),
            category: "Color".into(),
            description: "Applies a configurable gain to linear image channels.".into(),
            inputs: vec![PortSchema {
                id: "image".into(),
                value_type: "image.rgba32f.premultiplied".into(),
                description: "Premultiplied linear RGBA image.".into(),
                units: "pixels".into(),
                coordinate_space: "top-left pixel-edge origin".into(),
                time_domain: "composition rational seconds".into(),
            }],
            outputs: vec![PortSchema {
                id: "image".into(),
                value_type: "image.rgba32f.premultiplied".into(),
                description: "Processed premultiplied linear RGBA image.".into(),
                units: "pixels".into(),
                coordinate_space: "top-left pixel-edge origin".into(),
                time_domain: "composition rational seconds".into(),
            }],
            parameters: vec![ParameterSchema {
                id: "gain".into(),
                name: "Gain".into(),
                value_type: "number".into(),
                description: "Multiplier applied to RGB; alpha is preserved.".into(),
                units: "ratio".into(),
                default: serde_json::json!(1),
                minimum: Some(serde_json::json!(0)),
                maximum: Some(serde_json::json!(4)),
            }],
            preconditions: vec!["input image must be non-empty".into()],
            side_effects: vec![],
            permissions: vec!["render.image.read".into(), "render.image.write".into()],
            capabilities: vec![],
            undo_behavior: "parameter edits use one validated document command".into(),
            implementation: ImplementationDescriptor {
                kind: "worker.stdio.v1".into(),
                version: 1,
                command: "python3".into(),
                args: vec!["gain_worker.py".into()],
            },
            gpu: None,
        }
    }

    #[cfg(unix)]
    fn assert_process_is_gone(pid_file: &Path) {
        let pid: libc::pid_t = fs::read_to_string(pid_file)
            .expect("descendant pid was recorded")
            .trim()
            .parse()
            .expect("descendant pid is numeric");
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            let result = unsafe { libc::kill(pid, 0) };
            if result == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "descendant process {pid} remained alive after group cleanup"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    #[test]
    fn worker_group_cleanup_is_owned_and_idempotent() {
        use std::os::unix::process::CommandExt;

        let mut command = Command::new("/bin/sleep");
        command.arg("30").process_group(0);
        let child = command.spawn().unwrap();
        let pid = child.id();
        assert_eq!(
            unsafe { libc::getpgid(pid as libc::pid_t) },
            pid as libc::pid_t
        );
        assert_ne!(unsafe { libc::getpgrp() }, pid as libc::pid_t);
        let mut worker = WorkerProcess::new(child);
        let first = worker.terminate().unwrap();
        let second = worker.terminate().unwrap();
        assert_eq!(
            first, second,
            "repeated cleanup should reuse the reaped status"
        );
        assert!(worker.cleanup_started);
    }

    #[test]
    fn rejects_incompatible_api_and_ambiguous_schemas() {
        let mut manifest = example_manifest();
        assert!(manifest.validate().is_ok());
        manifest.api_version += 1;
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::UnsupportedApi(_))
        ));

        let mut manifest = example_manifest();
        manifest.outputs[0].time_domain.clear();
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::InvalidManifest(_))
        ));
    }

    #[test]
    fn rejects_duplicate_parameter_ids_and_non_namespaced_plugin_ids() {
        let mut manifest = example_manifest();
        manifest.parameters.push(manifest.parameters[0].clone());
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::InvalidManifest(_))
        ));

        let mut manifest = example_manifest();
        manifest.id = "invert".into();
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::InvalidManifest(_))
        ));
    }

    #[test]
    fn gpu_manifest_declares_only_bounded_wgsl_compute_resources() {
        let mut manifest = example_manifest();
        manifest.implementation.kind = GPU_EFFECT_KIND.into();
        manifest.implementation.command.clear();
        manifest.implementation.args.clear();
        manifest.gpu = Some(GpuEffectDescriptor {
            shader_path: "channel_gain.wgsl".into(),
            entry_point: Some("main".into()),
            workgroup_size: Some([8, 8, 1]),
            abi: GPU_EFFECT_ABI.into(),
            passes: Vec::new(),
            vertex_entry_point: None,
            fragment_entry_point: None,
        });
        assert!(manifest.validate().is_ok());
        assert_eq!(manifest.gpu.as_ref().unwrap().pass_entry_points(), ["main"]);
        manifest.gpu.as_mut().unwrap().passes = vec!["main".into(), "main".into()];
        assert!(manifest.validate().is_ok());

        manifest.implementation.command = "python3".into();
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::InvalidManifest(_))
        ));
        manifest.implementation.command.clear();
        manifest.gpu.as_mut().unwrap().shader_path = "../outside.wgsl".into();
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::InvalidManifest(_))
        ));
        manifest.gpu.as_mut().unwrap().shader_path = "channel_gain.wgsl".into();
        manifest.gpu.as_mut().unwrap().passes = vec!["main".into(); 9];
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::InvalidManifest(_))
        ));
    }

    #[test]
    fn shipped_gpu_manifest_lookup_is_read_only_and_resolves_legacy_aliases() {
        let levels = shipped_gpu_effect_manifest(BUILTIN_LEVELS_ID).unwrap();
        assert_eq!(levels.id, BUILTIN_LEVELS_ID);
        assert_eq!(levels.implementation.kind, GPU_EFFECT_KIND);

        let legacy_hue = shipped_gpu_effect_manifest("hue").unwrap();
        assert_eq!(legacy_hue.id, BUILTIN_HUE_ID);
        assert_eq!(legacy_hue.implementation.kind, GPU_EFFECT_KIND);

        let particles = shipped_gpu_effect_manifest("particles").unwrap();
        assert_eq!(particles.id, "com.aetherflow.builtin.particles");
        assert_eq!(particles.implementation.kind, GPU_PARTICLE_RENDER_KIND);
        assert!(particles
            .capabilities
            .iter()
            .any(|capability| { capability == GPU_PARTICLE_PIXEL_CENTER_CLIP_CAPABILITY }));
        assert!(shipped_gpu_effect_manifest("not-a-shipped-effect").is_none());
    }

    #[test]
    fn particle_gpu_manifest_requires_its_separate_render_abi() {
        let mut manifest = example_manifest();
        manifest.implementation.kind = GPU_PARTICLE_RENDER_KIND.into();
        manifest.implementation.command.clear();
        manifest.implementation.args.clear();
        manifest.gpu = Some(GpuEffectDescriptor {
            shader_path: "particles.wgsl".into(),
            entry_point: None,
            workgroup_size: None,
            abi: GPU_PARTICLE_ABI.into(),
            passes: Vec::new(),
            vertex_entry_point: Some("vs_main".into()),
            fragment_entry_point: Some("fs_main".into()),
        });
        // Older particle manifests remain valid without the optional clip
        // extension; adding it explicitly opts the package into that shader ABI.
        assert!(manifest.validate().is_ok());
        manifest
            .capabilities
            .push(GPU_PARTICLE_PIXEL_CENTER_CLIP_CAPABILITY.into());
        assert!(manifest.validate().is_ok());
        let mut compute_manifest = example_manifest();
        compute_manifest.implementation.kind = GPU_EFFECT_KIND.into();
        compute_manifest.implementation.command.clear();
        compute_manifest.implementation.args.clear();
        compute_manifest.gpu = Some(GpuEffectDescriptor {
            shader_path: "channel_gain.wgsl".into(),
            entry_point: Some("main".into()),
            workgroup_size: Some([8, 8, 1]),
            abi: GPU_EFFECT_ABI.into(),
            passes: Vec::new(),
            vertex_entry_point: None,
            fragment_entry_point: None,
        });
        assert!(compute_manifest.validate().is_ok());
        compute_manifest
            .capabilities
            .push(GPU_PARTICLE_PIXEL_CENTER_CLIP_CAPABILITY.into());
        assert!(matches!(
            compute_manifest.validate(),
            Err(RegistryError::InvalidManifest(message))
                if message.contains("unsupported capability")
        ));
        manifest.implementation.kind = GPU_PARTICLE_RENDER_KIND.into();
        manifest.gpu.as_mut().unwrap().workgroup_size = Some([8, 8, 1]);
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::InvalidManifest(_))
        ));
        manifest.gpu.as_mut().unwrap().workgroup_size = None;
        manifest.gpu.as_mut().unwrap().vertex_entry_point = None;
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::InvalidManifest(_))
        ));
    }

    #[test]
    fn gpu_shader_loader_accepts_only_bounded_plain_package_files() {
        let _guard = external_runtime_test_lock();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-gpu-package-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let package = root.join("channel-gain");
        fs::create_dir_all(&package).unwrap();
        let manifest_path = package.join(MANIFEST_FILE);
        let shader = "@compute @workgroup_size(8, 8, 1) fn main() {}";
        let mut manifest = example_manifest();
        manifest.implementation.kind = GPU_EFFECT_KIND.into();
        manifest.implementation.command.clear();
        manifest.implementation.args.clear();
        manifest.gpu = Some(GpuEffectDescriptor {
            shader_path: "channel_gain.wgsl".into(),
            entry_point: Some("main".into()),
            workgroup_size: Some([8, 8, 1]),
            abi: GPU_EFFECT_ABI.into(),
            passes: Vec::new(),
            vertex_entry_point: None,
            fragment_entry_point: None,
        });
        fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        fs::write(package.join("channel_gain.wgsl"), shader).unwrap();
        let plugins =
            configure_external_effects(&root, [manifest.id.clone()].into_iter().collect()).unwrap();
        let plugin = plugins.first().unwrap();
        assert_eq!(load_gpu_effect_shader(plugin).unwrap(), shader);

        fs::remove_file(package.join("channel_gain.wgsl")).unwrap();
        fs::write(
            package.join("channel_gain.wgsl"),
            vec![b'x'; MAX_GPU_SHADER_BYTES as usize + 1],
        )
        .unwrap();
        // A configured snapshot remains stable across effect invocations;
        // registry reconfiguration invalidates it and rechecks package bytes.
        assert_eq!(load_gpu_effect_shader(plugin).unwrap(), shader);
        configure_external_effects(&root, [plugin.manifest.id.clone()].into_iter().collect())
            .unwrap();
        assert!(load_gpu_effect_shader(plugin).is_err());
        configure_external_effects(&root, BTreeSet::new()).unwrap();
        assert!(load_gpu_effect_shader(plugin).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn gpu_shader_admission_does_not_publish_across_concurrent_reconfiguration() {
        let _guard = external_runtime_test_lock();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-gpu-cache-epoch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let package = root.join("channel-gain");
        fs::create_dir_all(&package).unwrap();
        let old_shader = "@compute @workgroup_size(8, 8, 1) fn main() {}";
        let new_shader = "@compute @workgroup_size(8, 8, 1) fn main() { let changed = 1u; }";
        let mut manifest = example_manifest();
        manifest.implementation.kind = GPU_EFFECT_KIND.into();
        manifest.implementation.command.clear();
        manifest.implementation.args.clear();
        manifest.gpu = Some(GpuEffectDescriptor {
            shader_path: "channel_gain.wgsl".into(),
            entry_point: Some("main".into()),
            workgroup_size: Some([8, 8, 1]),
            abi: GPU_EFFECT_ABI.into(),
            passes: Vec::new(),
            vertex_entry_point: None,
            fragment_entry_point: None,
        });
        fs::write(
            package.join(MANIFEST_FILE),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        fs::write(package.join("channel_gain.wgsl"), old_shader).unwrap();
        let plugins =
            configure_external_effects(&root, [manifest.id.clone()].into_iter().collect()).unwrap();
        let plugin = plugins.first().unwrap().clone();

        let admitted = std::sync::Arc::new(std::sync::Barrier::new(2));
        let resume = std::sync::Arc::new(std::sync::Barrier::new(2));
        let worker_admitted = admitted.clone();
        let worker_resume = resume.clone();
        let thread = std::thread::spawn(move || {
            load_gpu_effect_shader_with_admission_hook(&plugin, || {
                worker_admitted.wait();
                worker_resume.wait();
            })
        });

        admitted.wait();
        fs::write(package.join("channel_gain.wgsl"), new_shader).unwrap();
        let current =
            configure_external_effects(&root, [manifest.id.clone()].into_iter().collect()).unwrap();
        resume.wait();
        let stale = thread.join().unwrap().unwrap_err();
        assert!(stale
            .to_string()
            .contains("changed while its shader was being admitted"));
        assert_eq!(
            load_gpu_effect_shader(current.first().unwrap()).unwrap(),
            new_shader
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn strict_gpu_assets_come_from_main_app_resources_not_worker_bundle() {
        let enrolled = enrolled_gpu_effect("com.aetherflow.builtin.turbulence-noise").unwrap();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-gpu-bundle-origin-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let main_resources = root.join("Studio.app/Contents/Resources");
        let worker_resources = root.join("PluginSandbox.app/Contents/Resources");
        let main_package = main_resources.join("Effects").join(enrolled.folder);
        let worker_package = worker_resources.join("Effects").join(enrolled.folder);
        fs::create_dir_all(&main_package).unwrap();
        fs::create_dir_all(&worker_package).unwrap();
        fs::write(main_package.join(MANIFEST_FILE), enrolled.manifest).unwrap();
        fs::write(main_package.join(enrolled.shader_name), enrolled.shader).unwrap();
        // Deliberately different helper-side bytes catch accidental use of
        // worker resources as GPU host-package provenance.
        fs::write(worker_package.join(MANIFEST_FILE), b"worker-only manifest").unwrap();
        fs::write(
            worker_package.join(enrolled.shader_name),
            b"worker-only shader",
        )
        .unwrap();

        verify_enrolled_gpu_bundle_assets(
            enrolled.manifest,
            enrolled.shader,
            &main_resources,
            enrolled,
            enrolled.shader_name,
        )
        .unwrap();
        assert!(verify_enrolled_gpu_bundle_assets(
            enrolled.manifest,
            enrolled.shader,
            &worker_resources,
            enrolled,
            enrolled.shader_name,
        )
        .is_err());
        fs::remove_dir_all(&worker_resources).unwrap();
        verify_enrolled_gpu_bundle_assets(
            enrolled.manifest,
            enrolled.shader,
            &main_resources,
            enrolled,
            enrolled.shader_name,
        )
        .unwrap();
        assert!(verify_enrolled_gpu_bundle_assets(
            enrolled.manifest,
            "tampered installed shader",
            &main_resources,
            enrolled,
            enrolled.shader_name,
        )
        .is_err());

        fs::write(main_package.join(enrolled.shader_name), b"tampered shader").unwrap();
        assert!(verify_enrolled_gpu_bundle_assets(
            enrolled.manifest,
            enrolled.shader,
            &main_resources,
            enrolled,
            enrolled.shader_name,
        )
        .is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn gpu_only_registry_does_not_require_the_python_worker_bundle() {
        let mut manifest = example_manifest();
        manifest.implementation.kind = GPU_EFFECT_KIND.into();
        let id = manifest.id.clone();
        let mut registry = EffectPluginRegistry::default();
        registry.plugins.insert(
            id.clone(),
            RegisteredPlugin {
                manifest_path: PathBuf::from("main-app/Effects/test/manifest.json"),
                manifest,
            },
        );
        let enabled = [id.clone()].into_iter().collect();
        assert!(!enabled_runtime_needs_sandbox_bundle(&registry, &enabled));

        registry
            .plugins
            .get_mut(&id)
            .unwrap()
            .manifest
            .implementation
            .kind = "persistent-worker.v1".into();
        assert!(enabled_runtime_needs_sandbox_bundle(&registry, &enabled));
    }

    #[test]
    fn staged_main_app_gpu_resources_match_enrolled_bytes_when_supplied() {
        let Some(resources) = std::env::var_os("AETHERFLOW_LOCAL_TEST_APP_RESOURCES") else {
            return;
        };
        let resources = PathBuf::from(resources);
        for enrolled in ENROLLED_GPU_EFFECTS {
            let (manifest, shader) = enrolled_gpu_bundle_bytes(&resources, *enrolled).unwrap();
            assert_eq!(
                manifest,
                enrolled.manifest.as_bytes(),
                "{} manifest",
                enrolled.id
            );
            assert_eq!(shader, enrolled.shader.as_bytes(), "{} shader", enrolled.id);
        }
    }

    #[test]
    fn bundled_color_gain_is_manifest_backed_and_has_a_host_adapter() {
        let registry = EffectPluginRegistry::bundled().unwrap();
        let plugin = registry.get(BUILTIN_COLOR_GAIN_ID).unwrap();
        assert_eq!(plugin.manifest.implementation.kind, "host.builtin.image.v1");
        assert_eq!(plugin.manifest.parameters[0].id, "amount");
        assert_eq!(plugin.manifest.parameters[0].default, serde_json::json!(1));
        assert_eq!(
            plugin.manifest.parameters[0].minimum,
            Some(serde_json::json!(0))
        );
        assert_eq!(
            plugin.manifest.parameters[0].maximum,
            Some(serde_json::json!(4))
        );

        let mut image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 1,
            height: 1,
            time: crate::document::Time::new(0, 1).unwrap(),
            pixels: vec![[0.1, 0.2, 0.3, 0.5]],
        };
        apply_bundled_image_effect(BUILTIN_COLOR_GAIN_ID, &mut image, 2.0, false).unwrap();
        assert_eq!(image.pixels, vec![[0.2, 0.4, 0.5, 0.5]]);
    }

    #[test]
    fn bundled_color_gain_pixel_adapter_uses_straight_rgb() {
        let mut color = [0.4, 0.3, 0.2, 0.25];
        apply_bundled_pixel_effect(BUILTIN_COLOR_GAIN_ID, &mut color, 2.0, false).unwrap();
        assert_eq!(color, [0.8, 0.6, 0.4, 0.25]);
    }

    #[test]
    fn bundled_invert_adapter_preserves_alpha_and_uses_manifest_bounds() {
        let plugin = EffectPluginRegistry::bundled()
            .unwrap()
            .get(BUILTIN_INVERT_ID)
            .unwrap();
        assert_eq!(plugin.manifest.name, "Invert");
        assert_eq!(plugin.manifest.implementation.command, "invert");

        let mut image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 1,
            height: 1,
            time: crate::document::Time::new(0, 1).unwrap(),
            pixels: vec![[0.1, 0.2, 0.3, 0.5]],
        };
        apply_bundled_image_effect(BUILTIN_INVERT_ID, &mut image, 1.0, false).unwrap();
        for (actual, expected) in image.pixels[0].iter().zip([0.4, 0.3, 0.2, 0.5]) {
            assert!((actual - expected).abs() < 1e-6);
        }

        let mut color = [0.2, 0.3, 0.4, 0.25];
        apply_bundled_pixel_effect(BUILTIN_INVERT_ID, &mut color, 1.0, false).unwrap();
        assert_eq!(color, [0.8, 0.7, 0.6, 0.25]);
        assert!(apply_bundled_pixel_effect(BUILTIN_INVERT_ID, &mut color, 1.01, false).is_err());
    }

    #[test]
    fn parameter_defaults_and_bounds_must_match_their_declared_types() {
        let mut manifest = example_manifest();
        manifest.parameters[0].default = serde_json::json!(5.0);
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::InvalidManifest(_))
        ));

        let mut manifest = example_manifest();
        manifest.parameters[0].minimum = Some(serde_json::json!(3));
        manifest.parameters[0].maximum = Some(serde_json::json!(2));
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::InvalidManifest(_))
        ));

        let mut manifest = example_manifest();
        manifest.parameters[0].value_type = "boolean".into();
        assert!(matches!(
            manifest.validate(),
            Err(RegistryError::InvalidManifest(_))
        ));
    }

    #[test]
    fn registry_loads_manifests_without_executing_implementations() {
        let directory =
            std::env::temp_dir().join(format!("aetherflow-plugin-registry-{}", std::process::id()));
        let package = directory.join("channel-gain");
        fs::create_dir_all(&package).unwrap();
        let manifest = example_manifest();
        fs::write(
            package.join(MANIFEST_FILE),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let registry = EffectPluginRegistry::load_directory(&directory).unwrap();
        assert_eq!(registry.iter().count(), 1);
        assert_eq!(registry.get(&manifest.id).unwrap().manifest, manifest);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn registry_overlay_keeps_user_package_ahead_of_bundled_copy() {
        let root =
            std::env::temp_dir().join(format!("aetherflow-plugin-overlay-{}", std::process::id()));
        let user_package = root.join("user/channel-gain");
        let bundled_package = root.join("bundle/channel-gain");
        fs::create_dir_all(&user_package).unwrap();
        fs::create_dir_all(&bundled_package).unwrap();
        let manifest = serde_json::to_vec_pretty(&example_manifest()).unwrap();
        fs::write(user_package.join(MANIFEST_FILE), &manifest).unwrap();
        fs::write(bundled_package.join(MANIFEST_FILE), &manifest).unwrap();

        let registry = EffectPluginRegistry::load_overlay_directories(&[
            root.join("user"),
            root.join("bundle"),
        ])
        .unwrap();
        assert_eq!(registry.iter().count(), 1);
        assert_eq!(
            registry
                .get("studio.example.channel-gain")
                .unwrap()
                .manifest_path,
            user_package.join(MANIFEST_FILE)
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn development_catalog_includes_only_canonical_shipped_gpu_and_analysis_packages() {
        let packages = development_effect_package_directories();
        let registry = EffectPluginRegistry::load_overlay_packages(&packages).unwrap();
        assert_eq!(registry.iter().count(), ENROLLED_GPU_EFFECTS.len() + 2);
        for enrolled in ENROLLED_GPU_EFFECTS {
            assert!(
                registry.get(enrolled.id).is_some(),
                "missing {}",
                enrolled.id
            );
        }
        assert!(registry
            .get("com.aetherflow.builtin.camera-tracker")
            .is_some());
        assert!(registry.get("com.aetherflow.builtin.roto-brush").is_some());
        let color_gain = registry.get("studio.aetherflow.color-gain").unwrap();
        assert!(color_gain
            .manifest_path
            .ends_with("examples/plugins/external-color-gain/aetherflow-effect.json"));
    }

    #[test]
    fn injected_headless_startup_preserves_trust_and_user_shader_bytes() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-headless-startup-{}",
            std::process::id()
        ));
        let user_root = root.join("user-effects");
        let bundle_root = root.join("bundle-effects");
        let preference_path = root.join("preferences.json");
        let enrolled = ENROLLED_GPU_EFFECTS
            .iter()
            .find(|effect| effect.id == "studio.aetherflow.color-gain")
            .unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins")
            .join(enrolled.folder);
        let user_package = user_root.join(enrolled.folder);
        let bundle_package = bundle_root.join(enrolled.folder);
        fs::create_dir_all(&user_package).unwrap();
        fs::create_dir_all(&bundle_package).unwrap();
        let manifest_source = source.join(MANIFEST_FILE);
        let shader_source = source.join(enrolled.shader_name);
        for package in [&user_package, &bundle_package] {
            fs::copy(&manifest_source, package.join(MANIFEST_FILE)).unwrap();
            fs::copy(&shader_source, package.join(enrolled.shader_name)).unwrap();
        }
        let user_shader = user_package.join(enrolled.shader_name);
        let mut edited_shader = fs::read(&user_shader).unwrap();
        edited_shader.extend_from_slice(b"\n// preserved local edit\n");
        fs::write(&user_shader, &edited_shader).unwrap();
        let preference_bytes = serde_json::to_vec(&serde_json::json!({
            "effect_plugin_directory": user_root,
            "enabled_effect_plugins": ["studio.aetherflow.color-gain"],
            "python_executable": "/selected/python"
        }))
        .unwrap();
        fs::write(&preference_path, &preference_bytes).unwrap();

        let startup =
            load_external_effect_startup(&preference_path, Some(&bundle_root), &[], false).unwrap();
        assert_eq!(
            startup.enabled,
            ["studio.aetherflow.color-gain".to_owned()]
                .into_iter()
                .collect()
        );
        assert!(!startup.enabled.contains("studio.aetherflow.levels"));
        assert_eq!(
            startup.python_executable.as_deref(),
            Some(Path::new("/selected/python"))
        );
        assert_eq!(
            startup
                .registry
                .get("studio.aetherflow.color-gain")
                .unwrap()
                .manifest_path,
            user_package.join(MANIFEST_FILE)
        );
        assert_eq!(fs::read(&user_shader).unwrap(), edited_shader);
        assert_eq!(fs::read(&preference_path).unwrap(), preference_bytes);
        // The packaged trust policy never treats an old auto-enrolled ID as
        // authorization for edited same-ID bytes. External mode above retains
        // its explicit development behavior; no source or preferences changed.
        let packaged=load_external_effect_startup(&preference_path,Some(&bundle_root),&[],true).unwrap();
        assert!(!packaged.enabled.contains("studio.aetherflow.color-gain"));
        assert_eq!(fs::read(&user_shader).unwrap(),edited_shader);
        fs::copy(&shader_source,&user_shader).unwrap();
        let preferences=serde_json::to_vec(&serde_json::json!({
            "effect_plugin_directory":user_root,
            "enabled_effect_plugins":["developer.custom.effect"],
            "bundled_effect_defaults_initialized":true
        })).unwrap();
        fs::write(&preference_path,&preferences).unwrap();
        let packaged=load_external_effect_startup(&preference_path,Some(&bundle_root),&[],true).unwrap();
        assert_eq!(packaged.enabled,BTreeSet::from(["studio.aetherflow.color-gain".into(),"developer.custom.effect".into()]));
        assert_eq!(fs::read(&preference_path).unwrap(),preferences);
        let override_only=load_external_effect_startup(&preference_path,Some(&bundle_root),&[],false).unwrap();
        assert_eq!(override_only.enabled,BTreeSet::from(["developer.custom.effect".into()]));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn external_worker_roundtrips_an_image_with_the_declared_api() {
        let (package_root, plugin) = one_shot_cpu_oracle_package("image-roundtrip");
        let request = WorkerRequest {
            width: 2,
            height: 1,
            time_num: 1,
            time_den: 24,
            hdr: false,
            params: [("gain".to_owned(), 2.0)].into_iter().collect(),
            pixels: vec![[0.1, 0.2, 0.3, 0.5], [0.0, 0.4, 0.2, 1.0]],
            baked_particle_positions: None,
            particle_sprite: None,
            particle_sprite_atlas: None,
            particle_appearance: None,
            particle_over_life_appearance: None,
        };
        let WorkerResult::Image(image) = run_effect_worker(&plugin, &request).unwrap() else {
            panic!("example worker should return an image");
        };
        assert_eq!(image, vec![[0.2, 0.4, 0.6, 0.5], [0.0, 0.8, 0.4, 1.0]]);

        let mut default_request = request.clone();
        default_request.params.clear();
        let WorkerResult::Image(default_image) =
            run_effect_worker(&plugin, &default_request).unwrap()
        else {
            panic!("example worker should return an image with manifest defaults");
        };
        assert_eq!(default_image, request.pixels);

        let mut invalid_request = request;
        invalid_request.params.insert("gain".into(), 5.0);
        assert!(run_effect_worker(&plugin, &invalid_request)
            .unwrap_err()
            .to_string()
            .contains("outside its manifest schema"));
        let _ = fs::remove_dir_all(package_root);
    }

    #[test]
    fn external_worker_processes_the_renderer_image_type_and_preserves_metadata() {
        let (package_root, plugin) = one_shot_cpu_oracle_package("renderer-image");
        let mut image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 1,
            height: 1,
            time: crate::document::Time::new(7, 24).unwrap(),
            pixels: vec![[0.1, 0.2, 0.3, 0.5]],
        };
        apply_external_image_effect(
            &plugin,
            &mut image,
            [("gain".to_owned(), 2.0)].into_iter().collect(),
        )
        .unwrap();
        assert_eq!(image.role, crate::render::ImageRole::Color);
        assert_eq!(image.time, crate::document::Time::new(7, 24).unwrap());
        assert_eq!(image.pixels, vec![[0.2, 0.4, 0.6, 0.5]]);
        let _ = fs::remove_dir_all(package_root);
    }

    #[test]
    fn persistent_worker_reuses_one_process_for_sequential_frames() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-persistent-worker-oracle-{}",
            std::process::id()
        ));
        let package = root.join("channel-gain-persistent");
        fs::create_dir_all(&package).unwrap();
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/channel-gain-persistent");
        for name in [MANIFEST_FILE, "gain_worker.py"] {
            fs::copy(source.join(name), package.join(name)).unwrap();
        }
        let mut registry = EffectPluginRegistry::default();
        declare_test_only_cpu_reference_worker(&package, "gain_worker.py", None);
        registry
            .register_manifest(package.join(MANIFEST_FILE))
            .unwrap();
        let plugin = registry
            .get("studio.example.channel-gain-persistent")
            .unwrap();
        let mut worker = PersistentEffectWorker::start(plugin, Duration::from_secs(2)).unwrap();
        let process_id = worker.process_id().unwrap();
        let mut first_image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 1,
            height: 1,
            time: crate::document::Time::new(0, 24).unwrap(),
            pixels: vec![[0.1, 0.2, 0.3, 0.5]],
        };
        apply_external_image_effect_with_worker(
            &mut worker,
            &mut first_image,
            [("gain".to_owned(), 2.0)].into_iter().collect(),
        )
        .unwrap();
        assert_eq!(first_image.pixels, vec![[0.2, 0.4, 0.6, 0.5]]);
        assert_eq!(first_image.time, crate::document::Time::new(0, 24).unwrap());
        let make_request = |time_num, pixel| WorkerRequest {
            width: 1,
            height: 1,
            time_num,
            time_den: 24,
            hdr: false,
            params: [("gain".to_owned(), 2.0)].into_iter().collect(),
            pixels: vec![pixel],
            baked_particle_positions: None,
            particle_sprite: None,
            particle_sprite_atlas: None,
            particle_appearance: None,
            particle_over_life_appearance: None,
        };
        let WorkerResult::Image(second) = worker
            .process(&make_request(1, [0.2, 0.1, 0.4, 0.5]))
            .unwrap()
        else {
            panic!("persistent worker should return the second image");
        };
        assert_eq!(second, vec![[0.4, 0.2, 0.8, 0.5]]);
        assert_eq!(worker.process_id(), Some(process_id));
        worker.stop();
        assert!(worker.process(&make_request(2, [0.; 4])).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn analysis_job_worker_reports_progress_results_and_cancellation() {
        let _runtime_lock = external_runtime_test_lock();
        let package =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/analysis-job-example");
        let mut registry = EffectPluginRegistry::default();
        registry
            .register_manifest(package.join(MANIFEST_FILE))
            .unwrap();
        let plugin = registry.get("studio.example.analysis-job").unwrap();
        assert!(supports_external_analysis_job(plugin));
        let request = |wait_for_cancel| AnalysisJobRequest {
            source_uri: "file:///sample.mov".into(),
            source_fingerprint: "sha256:test-fixture".into(),
            start_frame: 12,
            end_frame: 36,
            frame_rate_num: 24,
            frame_rate_den: 1,
            parameters: [("waitForCancel".into(), serde_json::json!(wait_for_cancel))]
                .into_iter()
                .collect(),
            context: serde_json::json!({"sample": true}),
        };
        let package_root = std::env::temp_dir().join(format!(
            "aetherflow-analysis-job-plugin-{}",
            std::process::id()
        ));
        let installed = package_root.join("analysis-job");
        fs::create_dir_all(&installed).unwrap();
        for file in [MANIFEST_FILE, "analysis_worker.py"] {
            fs::copy(package.join(file), installed.join(file)).unwrap();
        }
        configure_external_effects(&package_root, BTreeSet::new()).unwrap();
        assert!(external_effect_manifest("studio.example.analysis-job").is_none());
        assert!(
            start_enabled_analysis_job("studio.example.analysis-job", request(false))
                .unwrap()
                .is_none()
        );
        let python = resolve_worker_executable("python3").expect("Python 3 on test PATH");
        configure_external_effects_with_python(
            &package_root,
            ["studio.example.analysis-job".to_owned()]
                .into_iter()
                .collect(),
            Some(&python),
        )
        .unwrap();
        let mut trusted = start_enabled_analysis_job("studio.example.analysis-job", request(true))
            .unwrap()
            .expect("trusted job package starts");
        assert!(trusted.poll().is_ok());
        trusted.cancel().unwrap();
        let mut trust_cancelled = false;
        for _ in 0..100 {
            if matches!(trusted.poll().unwrap(), Some(AnalysisJobEvent::Cancelled)) {
                trust_cancelled = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(trust_cancelled);
        configure_external_effects(&package_root, BTreeSet::new()).unwrap();
        fs::remove_dir_all(package_root).unwrap();

        let mut job = AnalysisJob::start(plugin, request(false)).unwrap();
        let mut saw_progress = false;
        let mut result = None;
        for _ in 0..100 {
            if let Some(event) = job.poll().unwrap() {
                match event {
                    AnalysisJobEvent::Progress { fraction, .. } => {
                        assert!((0.0..=1.0).contains(&fraction));
                        saw_progress = true;
                    }
                    AnalysisJobEvent::Result(value) => {
                        result = Some(value);
                        break;
                    }
                    other => panic!("unexpected analysis event: {other:?}"),
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(saw_progress);
        let result = result.unwrap();
        assert_eq!(result["sourceFingerprint"], "sha256:test-fixture");
        assert_eq!(result["context"]["sample"], true);
        assert!(job.poll().unwrap().is_none());

        let mut job = AnalysisJob::start(plugin, request(true)).unwrap();
        for _ in 0..100 {
            if matches!(job.poll().unwrap(), Some(AnalysisJobEvent::Progress { .. })) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        job.cancel().unwrap();
        let mut cancelled = false;
        for _ in 0..100 {
            if matches!(job.poll().unwrap(), Some(AnalysisJobEvent::Cancelled)) {
                cancelled = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(cancelled, "worker acknowledged cooperative cancellation");
    }

    #[test]
    fn analysis_job_protocol_rejects_wrong_job_and_invalid_progress() {
        let wrong_id = serde_json::json!({
            "protocol": "aetherflow.analysis-job.v1", "jobId": "wrong",
            "type": "progress", "fraction": 0.5
        });
        assert!(
            parse_analysis_job_event(&serde_json::to_vec(&wrong_id).unwrap(), "expected").is_err()
        );
        let invalid_progress = serde_json::json!({
            "protocol": "aetherflow.analysis-job.v1", "jobId": "expected",
            "type": "progress", "fraction": 1.5
        });
        assert!(parse_analysis_job_event(
            &serde_json::to_vec(&invalid_progress).unwrap(),
            "expected"
        )
        .is_err());
    }

    #[test]
    fn studio_external_cpu_effect_requires_enable_and_gpu_renderer_refuses() {
        let _runtime_lock = external_runtime_test_lock();
        let package_root = std::env::temp_dir().join(format!(
            "aetherflow-studio-plugin-integration-{}",
            std::process::id()
        ));
        let package = package_root.join("gain");
        fs::create_dir_all(&package).unwrap();
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/external-color-gain");
        for name in [MANIFEST_FILE, "color_worker.py"] {
            fs::copy(source.join(name), package.join(name)).unwrap();
        }
        declare_test_only_cpu_reference_worker(&package, "color_worker.py", Some("color_gain"));
        let manifest: EffectPluginManifest =
            serde_json::from_slice(&fs::read(package.join(MANIFEST_FILE)).unwrap()).unwrap();
        let id = manifest.id.clone();
        let plugins = configure_external_effects(&package_root, BTreeSet::new()).unwrap();
        assert_eq!(plugins.len(), 1);
        assert!(supports_external_image_worker(&plugins[0]));
        assert!(external_effect_plugins()
            .iter()
            .all(|(_, enabled)| !enabled));

        let mut effect = crate::effects::default_effect(&id);
        effect.amount = 2.;
        assert!(crate::effects::valid(&effect));
        let mut image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 1,
            height: 1,
            time: crate::document::Time::new(1, 24).unwrap(),
            pixels: vec![[0.1, 0.2, 0.3, 0.5]],
        };
        let original_image = image.clone();
        let mut host_reference = image.clone();
        apply_bundled_image_effect_with_params(
            &id,
            &mut host_reference,
            effect.amount,
            &effect.params,
            false,
        )
        .unwrap();
        crate::effects::try_apply_precision(&mut image, std::slice::from_ref(&effect), false)
            .unwrap();
        assert_eq!(image.pixels, host_reference.pixels);

        let mut document = crate::editor::demo();
        document.composition_mut().width = 16;
        document.composition_mut().height = 16;
        crate::editor::feature(&mut document, "color-effects.v1");
        crate::editor::feature(&mut document, "image-effects.v1");
        document.composition_mut().layers[0]
            .effects
            .push(effect.clone());
        document.validate().unwrap();
        let original_document = serde_json::to_vec(&document).unwrap();
        assert!(crate::render::at_frame(&document, 0).is_err());
        assert_eq!(serde_json::to_vec(&document).unwrap(), original_document);

        configure_external_effects(&package_root, [id.clone()].into_iter().collect()).unwrap();
        image = original_image;
        crate::effects::try_apply_precision(&mut image, &[effect], false).unwrap();
        assert_eq!(image.pixels, vec![[0.2, 0.4, 0.5, 0.5]]);
        assert_eq!(image.time, crate::document::Time::new(1, 24).unwrap());
        let enabled_frame_error = crate::render::at_frame(&document, 0).unwrap_err();
        assert!(
            enabled_frame_error
                .to_string()
                .contains("GPU_IMPLEMENTATION_REQUIRED"),
            "an enabled CPU oracle package must remain outside the production frame renderer: {enabled_frame_error}"
        );
        let reopened = serde_json::from_slice::<crate::document::Document>(
            &serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
        assert!(crate::render::at_frame(&reopened, 0)
            .unwrap_err()
            .to_string()
            .contains("GPU_IMPLEMENTATION_REQUIRED"));
        assert_eq!(serde_json::to_vec(&document).unwrap(), original_document);

        let empty = package_root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        configure_external_effects(&empty, BTreeSet::new()).unwrap();
        fs::remove_dir_all(package_root).unwrap();
    }

    #[test]
    fn external_box_blur_matches_independent_impulse_reference() {
        let _runtime_lock = external_runtime_test_lock();
        let package_root = std::env::temp_dir().join(format!(
            "aetherflow-external-blur-test-{}",
            std::process::id()
        ));
        let package = package_root.join("external-box-blur");
        fs::create_dir_all(&package).unwrap();
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/external-builtin-blur");
        for name in [MANIFEST_FILE, "blur_worker.py"] {
            fs::copy(source.join(name), package.join(name)).unwrap();
        }
        declare_test_only_cpu_reference_worker(&package, "blur_worker.py", None);
        let manifest: EffectPluginManifest =
            serde_json::from_slice(&fs::read(package.join(MANIFEST_FILE)).unwrap()).unwrap();
        let id = manifest.id.clone();
        configure_external_effects(&package_root, [id.clone()].into_iter().collect()).unwrap();

        let mut effect = crate::effects::default_effect("blur");
        effect.amount = 1.;
        assert!(crate::effects::valid(&effect));
        let mut pixels = vec![[0.; 4]; 25];
        pixels[12] = [1.; 4];
        let mut image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 5,
            height: 5,
            time: crate::document::Time::new(0, 24).unwrap(),
            pixels,
        };
        crate::effects::try_apply_precision(&mut image, &[effect], false).unwrap();
        for y in 0..5 {
            for x in 0..5 {
                let expected = if (1..=3).contains(&x) && (1..=3).contains(&y) {
                    1. / 9.
                } else {
                    0.
                };
                for channel in 0..4 {
                    assert!(
                        (image.pixels[y * 5 + x][channel] - expected).abs() < 1e-6,
                        "external blur mismatch at ({x},{y}) channel {channel}: {:?}",
                        image.pixels[y * 5 + x]
                    );
                }
            }
        }

        let empty = package_root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        configure_external_effects(&empty, BTreeSet::new()).unwrap();
        fs::remove_dir_all(package_root).unwrap();
    }

    #[test]
    fn external_blur_replacement_preserves_legacy_effect_id_and_pixels() {
        let _runtime_lock = external_runtime_test_lock();
        let package_root = std::env::temp_dir().join(format!(
            "aetherflow-external-blur-migration-{}",
            std::process::id()
        ));
        let package = package_root.join("blur");
        fs::create_dir_all(&package).unwrap();
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/external-builtin-blur");
        for name in [MANIFEST_FILE, "blur_worker.py"] {
            fs::copy(source.join(name), package.join(name)).unwrap();
        }
        declare_test_only_cpu_reference_worker(&package, "blur_worker.py", None);
        let manifest: EffectPluginManifest =
            serde_json::from_slice(&fs::read(package.join(MANIFEST_FILE)).unwrap()).unwrap();
        let external_id = manifest.id.clone();
        assert_eq!(
            external_replacement_for_legacy_effect("blur"),
            Some(external_id.as_str())
        );

        let input = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 5,
            height: 5,
            time: crate::document::Time::new(4, 24).unwrap(),
            pixels: {
                let mut pixels = vec![[0.; 4]; 25];
                pixels[12] = [1.; 4];
                pixels
            },
        };
        let mut effect = crate::effects::default_effect("blur");
        effect.amount = 1.0;
        assert_eq!(effect.kind, "blur");

        configure_external_effects(&package_root, BTreeSet::new()).unwrap();
        let mut expected = input.clone();
        crate::effects::try_apply_precision(&mut expected, std::slice::from_ref(&effect), false)
            .unwrap();
        let mut untrusted = input.clone();
        crate::effects::try_apply_precision(&mut untrusted, std::slice::from_ref(&effect), false)
            .unwrap();
        assert_eq!(untrusted.pixels, expected.pixels);

        configure_external_effects(&package_root, [external_id].into_iter().collect()).unwrap();
        let mut actual = input;
        crate::effects::try_apply_precision(&mut actual, &[effect.clone()], false).unwrap();
        assert_eq!(actual.pixels, expected.pixels);
        let saved: crate::document::Effect =
            serde_json::from_slice(&serde_json::to_vec(&effect).unwrap()).unwrap();
        assert_eq!(saved.kind, "blur");

        let empty = package_root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        configure_external_effects(&empty, BTreeSet::new()).unwrap();
        fs::remove_dir_all(package_root).unwrap();
    }

    #[test]
    fn external_glow_replacement_preserves_legacy_effect_id_and_pixels() {
        let _runtime_lock = external_runtime_test_lock();
        let package_root = std::env::temp_dir().join(format!(
            "aetherflow-external-glow-migration-{}",
            std::process::id()
        ));
        let package = package_root.join("glow");
        fs::create_dir_all(&package).unwrap();
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/external-builtin-glow");
        for name in [MANIFEST_FILE, "glow_worker.py"] {
            fs::copy(source.join(name), package.join(name)).unwrap();
        }
        declare_test_only_cpu_reference_worker(&package, "glow_worker.py", None);
        let manifest: EffectPluginManifest =
            serde_json::from_slice(&fs::read(package.join(MANIFEST_FILE)).unwrap()).unwrap();
        let external_id = manifest.id.clone();
        assert_eq!(
            external_replacement_for_legacy_effect("glow"),
            Some(external_id.as_str())
        );

        let input = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 5,
            height: 5,
            time: crate::document::Time::new(4, 24).unwrap(),
            pixels: {
                let mut pixels = vec![[0.; 4]; 25];
                pixels[12] = [0.5; 4];
                pixels
            },
        };
        let mut effect = crate::effects::default_effect("glow");
        effect.amount = 0.8;
        effect.params.insert("radius".into(), 1.0);
        effect.params.insert("threshold".into(), 0.3);
        assert_eq!(effect.kind, "glow");

        configure_external_effects(&package_root, BTreeSet::new()).unwrap();
        let mut expected = input.clone();
        crate::effects::try_apply_precision(&mut expected, std::slice::from_ref(&effect), false)
            .unwrap();
        configure_external_effects(&package_root, [external_id].into_iter().collect()).unwrap();
        let mut actual = input;
        crate::effects::try_apply_precision(&mut actual, &[effect.clone()], false).unwrap();
        for (actual, reference) in actual
            .pixels
            .iter()
            .flatten()
            .zip(expected.pixels.iter().flatten())
        {
            assert!(
                (actual - reference).abs() < 1e-6,
                "external glow {actual} != {reference}"
            );
        }
        let saved: crate::document::Effect =
            serde_json::from_slice(&serde_json::to_vec(&effect).unwrap()).unwrap();
        assert_eq!(saved.kind, "glow");

        let empty = package_root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        configure_external_effects(&empty, BTreeSet::new()).unwrap();
        fs::remove_dir_all(package_root).unwrap();
    }

    #[test]
    fn external_generator_workers_match_legacy_outputs_at_rational_time() {
        let _runtime_lock = external_runtime_test_lock();
        let package_root = std::env::temp_dir().join(format!(
            "aetherflow-external-generator-migration-{}",
            std::process::id()
        ));
        for (folder, files) in [
            (
                "external-builtin-gradient",
                [MANIFEST_FILE, "generator_worker.py"],
            ),
            (
                "external-builtin-turbulence",
                [MANIFEST_FILE, "generator_worker.py"],
            ),
            (
                "external-builtin-voronoi",
                [MANIFEST_FILE, "generator_worker.py"],
            ),
            (
                "external-builtin-particles",
                [MANIFEST_FILE, "generator_worker.py"],
            ),
            (
                "external-builtin-wave",
                [MANIFEST_FILE, "distort_worker.py"],
            ),
            (
                "external-builtin-turbulence_distort",
                [MANIFEST_FILE, "distort_worker.py"],
            ),
            (
                "external-builtin-fractal_distort",
                [MANIFEST_FILE, "distort_worker.py"],
            ),
        ] {
            let source = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("examples/plugins")
                .join(folder);
            let package = package_root.join(folder);
            fs::create_dir_all(&package).unwrap();
            for name in files {
                fs::copy(source.join(name), package.join(name)).unwrap();
            }
            let (worker, mode) = if folder == "external-builtin-wave" {
                ("distort_worker.py", "wave")
            } else if folder == "external-builtin-turbulence_distort" {
                ("distort_worker.py", "turbulence_distort")
            } else if folder == "external-builtin-fractal_distort" {
                ("distort_worker.py", "fractal_distort")
            } else {
                let mode = folder.trim_start_matches("external-builtin-");
                let mode = if mode == "turbulence" {
                    "turbulence_noise"
                } else {
                    mode
                };
                ("generator_worker.py", mode)
            };
            declare_test_only_cpu_reference_worker(&package, worker, Some(mode));
        }
        let plugins = configure_external_effects(&package_root, BTreeSet::new()).unwrap();
        assert_eq!(plugins.len(), 7);

        for (legacy_id, external_id) in [
            ("gradient", "com.aetherflow.builtin.gradient"),
            (
                "turbulence_noise",
                "com.aetherflow.builtin.turbulence-noise",
            ),
            ("voronoi", "com.aetherflow.builtin.voronoi-noise"),
            ("particles", "com.aetherflow.builtin.particles"),
            ("wave", "com.aetherflow.builtin.wave-distort"),
            (
                "turbulence_distort",
                "com.aetherflow.builtin.turbulence-distort",
            ),
            ("fractal_distort", "com.aetherflow.builtin.fractal-distort"),
        ] {
            assert_eq!(
                external_replacement_for_legacy_effect(legacy_id),
                Some(external_id)
            );
            let mut effect = crate::effects::default_effect(legacy_id);
            effect.amount = 0.7;
            if legacy_id == "gradient" {
                effect.params.insert("angle".into(), 37.0);
                effect.params.insert("redA".into(), 0.05);
                effect.params.insert("greenA".into(), 0.1);
                effect.params.insert("blueA".into(), 0.25);
                effect.params.insert("redB".into(), 0.95);
                effect.params.insert("greenB".into(), 0.65);
                effect.params.insert("blueB".into(), 0.8);
            } else if legacy_id == "turbulence_noise" || legacy_id == "voronoi" {
                effect.params.insert("seed".into(), 37.0);
                effect.params.insert("speed".into(), 0.45);
                effect.params.insert("scale".into(), 12.0);
            } else if legacy_id == "particles" {
                effect.amount = 17.0;
                effect.params.insert("seed".into(), 37.0);
                effect.params.insert("speed".into(), 35.0);
                effect.params.insert("size".into(), 2.5);
            } else {
                effect.amount = 1.7;
                effect.params.insert("seed".into(), 37.0);
                effect.params.insert("speed".into(), 0.45);
                effect.params.insert("scale".into(), 3.2);
            }
            let input = crate::render::Image {
                role: crate::render::ImageRole::Color,
                width: 7,
                height: 5,
                time: crate::document::Time::new(7, 24).unwrap(),
                pixels: if legacy_id.contains("distort") || legacy_id == "wave" {
                    (0..5)
                        .flat_map(|y| {
                            (0..7).map(move |x| {
                                [
                                    0.03 * x as f32,
                                    0.04 * y as f32,
                                    0.01 * (x + y) as f32,
                                    0.75,
                                ]
                            })
                        })
                        .collect()
                } else {
                    vec![[0.1, 0.2, 0.3, 0.5]; 35]
                },
            };
            let mut expected = input.clone();
            crate::effects::try_apply_precision(
                &mut expected,
                std::slice::from_ref(&effect),
                false,
            )
            .unwrap();
            configure_external_effects(
                &package_root,
                [external_id.to_owned()].into_iter().collect(),
            )
            .unwrap();
            let mut actual = input.clone();
            crate::effects::try_apply_precision(&mut actual, std::slice::from_ref(&effect), false)
                .unwrap();
            for (actual, reference) in actual
                .pixels
                .iter()
                .flatten()
                .zip(expected.pixels.iter().flatten())
            {
                assert!(
                    (actual - reference).abs() < 2e-6,
                    "{legacy_id}: external {actual} != host {reference}"
                );
            }
            if legacy_id == "particles" {
                let mut system = effect.clone();
                for (key, value) in [
                    ("particle_system_version", 1.0),
                    ("emitter_shape", 1.0),
                    ("emitter_x", 0.0),
                    ("emitter_y", 0.0),
                    ("emitter_width", 4.0),
                    ("emitter_height", 2.0),
                    ("emission_mode", 1.0),
                    ("burst_count", 7.0),
                    ("burst_time", 0.0),
                    ("lifetime", 2.0),
                    ("velocity_x", 3.0),
                    ("velocity_y", -2.0),
                    ("sprite_size", 1.5),
                ] {
                    system.params.insert(key.into(), value);
                }
                let mut system_reference = input.clone();
                crate::effects::apply_particle_system(&mut system_reference, &system).unwrap();
                let mut system_external = input.clone();
                crate::effects::try_apply_precision(
                    &mut system_external,
                    std::slice::from_ref(&system),
                    false,
                )
                .unwrap();
                for (external, reference) in system_external
                    .pixels
                    .iter()
                    .flatten()
                    .zip(system_reference.pixels.iter().flatten())
                {
                    assert!(
                        (external - reference).abs() < 2e-6,
                        "particle system external worker {external} != host {reference}"
                    );
                }

                let mut animated_rate = system.clone();
                for (key, value) in [
                    ("particle_system_version", 2.0),
                    ("emitter_shape", 0.0),
                    ("emission_mode", 0.0),
                    ("rate", 2.0),
                    ("start_time", 0.0),
                    ("end_time", 2.0),
                    ("lifetime", 2.0),
                    ("velocity_x", 0.0),
                    ("velocity_y", 0.0),
                    ("sprite_size", 1.5),
                ] {
                    animated_rate.params.insert(key.into(), value);
                }
                animated_rate.animation.insert(
                    "rate".into(),
                    crate::document::Track {
                        property: "rate".into(),
                        interpolation: "linear".into(),
                        keys: vec![
                            crate::document::Key {
                                tangents: None,
                                time: crate::document::Time::new(0, 1).unwrap(),
                                value: serde_json::json!(2.0),
                            },
                            crate::document::Key {
                                tangents: None,
                                time: crate::document::Time::new(2, 1).unwrap(),
                                value: serde_json::json!(4.0),
                            },
                        ],
                    },
                );
                let mut rate_input = input.clone();
                rate_input.time = crate::document::Time::new(1, 1).unwrap();
                let mut rate_host = rate_input.clone();
                crate::effects::apply_particle_system(&mut rate_host, &animated_rate).unwrap();
                let mut rate_worker = rate_input;
                crate::effects::try_apply_precision(
                    &mut rate_worker,
                    std::slice::from_ref(&animated_rate),
                    false,
                )
                .unwrap();
                for (external, reference) in rate_worker
                    .pixels
                    .iter()
                    .flatten()
                    .zip(rate_host.pixels.iter().flatten())
                {
                    assert!(
                        (external - reference).abs() < 2e-6,
                        "animated rate worker {external} != host {reference}"
                    );
                }

                // Curve births are resolved by the host and reach the worker
                // only as a bounded position array. The same positions must
                // produce identical host and external frames; a missing array
                // is rejected instead of silently reverting to point emission.
                system.params.insert("emitter_shape".into(), 2.0);
                system.curve_emitter = Some(crate::document::ParticleCurveEmitter {
                    source_layer_id: "host-resolved-path".into(),
                    distribution: crate::document::ParticleCurveDistribution::Even,
                    start_percent: 0.0,
                    end_percent: 100.0,
                    tangent_speed: 0.0,
                });
                let curve_positions = vec![[1.5, 1.5], [3.5, 2.5], [5.5, 3.5]];
                let mut curve_reference = input.clone();
                crate::effects::apply_particle_system_with_resolved_positions(
                    &mut curve_reference,
                    &system,
                    &system,
                    None,
                    None,
                    Some(&curve_positions),
                )
                .unwrap();
                let mut curve_external = input.clone();
                apply_enabled_external_image_effect_with_particle_positions(
                    external_id,
                    &mut curve_external,
                    system.params.clone(),
                    false,
                    Some(curve_positions.clone()),
                )
                .unwrap();
                for (external, reference) in curve_external
                    .pixels
                    .iter()
                    .flatten()
                    .zip(curve_reference.pixels.iter().flatten())
                {
                    assert!(
                        (external - reference).abs() < 2e-6,
                        "Curve position worker {external} != host {reference}"
                    );
                }
                let mut missing_curve_positions = input.clone();
                assert!(apply_enabled_external_image_effect_with_particle_positions(
                    external_id,
                    &mut missing_curve_positions,
                    system.params.clone(),
                    false,
                    None,
                )
                .is_err());
                // The deliberately invalid request shuts down the persistent
                // worker; reconfigure to give later parity checks a fresh one.
                configure_external_effects(
                    &package_root,
                    [external_id.to_owned()].into_iter().collect(),
                )
                .unwrap();

                // Image-emitter sampling uses the same opaque, host-resolved
                // position payload; the worker receives no source path.
                system.curve_emitter = None;
                system.emitter_source = Some(crate::document::ParticleEmitterSource {
                    source_layer_id: "host-resolved-image".into(),
                    sampling: crate::document::ParticleEmitterSampling::AlphaWeighted,
                    precomp_frame: None,
                });
                system.params.insert("emitter_shape".into(), 3.0);
                let image_positions = vec![[0.5, 0.5], [2.5, 1.5], [4.5, 2.5]];
                let mut image_reference = input.clone();
                crate::effects::apply_particle_system_with_resolved_positions(
                    &mut image_reference,
                    &system,
                    &system,
                    None,
                    None,
                    Some(&image_positions),
                )
                .unwrap();
                let mut image_external = input.clone();
                apply_enabled_external_image_effect_with_particle_positions(
                    external_id,
                    &mut image_external,
                    system.params.clone(),
                    false,
                    Some(image_positions.clone()),
                )
                .unwrap();
                for (external, reference) in image_external
                    .pixels
                    .iter()
                    .flatten()
                    .zip(image_reference.pixels.iter().flatten())
                {
                    assert!(
                        (external - reference).abs() < 2e-6,
                        "Image emitter position worker {external} != host {reference}"
                    );
                }
                let mut missing_image_positions = input.clone();
                assert!(apply_enabled_external_image_effect_with_particle_positions(
                    external_id,
                    &mut missing_image_positions,
                    system.params.clone(),
                    false,
                    None,
                )
                .is_err());
                configure_external_effects(
                    &package_root,
                    [external_id.to_owned()].into_iter().collect(),
                )
                .unwrap();

                // Precomposition emitter pixels are resolved by the host at
                // each birth time. The worker receives only the bounded
                // position list, and out-of-order frame queries remain stable.
                let mut precomp_doc: crate::document::Document = serde_json::from_str(
                    include_str!("../examples/particle-system-v1-demo.aetherflow.json"),
                )
                .unwrap();
                precomp_doc.required_features.extend([
                    "particle-image-emitter.v1".into(),
                    "particle-precomp-emitter.v1".into(),
                    "composition-instances.v1".into(),
                ]);
                let main = precomp_doc.compositions[0].clone();
                let mut source_comp = main.clone();
                source_comp.id = "worker-precomp-source".into();
                source_comp.name = "Worker Precomp Source".into();
                source_comp.layers.clear();
                source_comp.layer_order.clear();
                let mut source_solid = main.layers[0].clone();
                source_solid.id = "worker-precomp-solid".into();
                source_solid.kind = "solid".into();
                source_solid.effects.clear();
                source_solid.color_linear = [0.8, 0.4, 0.2, 1.0];
                source_comp.layer_order.push(source_solid.id.clone());
                source_comp.layers.push(source_solid);
                precomp_doc.compositions.push(source_comp);
                let composition = &mut precomp_doc.compositions[0];
                let mut source_layer = composition.layers[0].clone();
                source_layer.id = "worker-precomp-layer".into();
                source_layer.name = "Worker Precomp".into();
                source_layer.kind = "solid".into();
                source_layer.source = Some("worker-precomp-source".into());
                source_layer.visible = false;
                source_layer.effects.clear();
                composition.layer_order.push(source_layer.id.clone());
                composition.layers.push(source_layer);
                let mut precomp_system = system.clone();
                precomp_system.curve_emitter = None;
                precomp_system.emitter_source = Some(crate::document::ParticleEmitterSource {
                    source_layer_id: "worker-precomp-layer".into(),
                    sampling: crate::document::ParticleEmitterSampling::AlphaWeighted,
                    precomp_frame: Some(crate::document::ParticleEmitterFramePolicy::Fixed {
                        frame: 0,
                    }),
                });
                precomp_system.params.insert("emitter_shape".into(), 3.0);
                let positions = crate::particle_emitter::positions_at(
                    &precomp_doc,
                    "solid-blue",
                    &precomp_system,
                    input.width,
                    input.height,
                    input.time,
                )
                .unwrap();
                assert!(!positions.is_empty());
                let later_positions = crate::particle_emitter::positions_at(
                    &precomp_doc,
                    "solid-blue",
                    &precomp_system,
                    input.width,
                    input.height,
                    crate::document::Time::new(11, 24).unwrap(),
                )
                .unwrap();
                let repeated_positions = crate::particle_emitter::positions_at(
                    &precomp_doc,
                    "solid-blue",
                    &precomp_system,
                    input.width,
                    input.height,
                    input.time,
                )
                .unwrap();
                assert_eq!(positions, repeated_positions);
                assert_ne!(later_positions, repeated_positions);
                let mut precomp_reference = input.clone();
                crate::effects::try_apply_precision_with_resolved_particle_payload(
                    &mut precomp_reference,
                    std::slice::from_ref(&precomp_system),
                    false,
                    None,
                    None,
                    Some(&positions),
                    None,
                )
                .unwrap();
                let mut precomp_external = input.clone();
                apply_enabled_external_image_effect_with_particle_positions(
                    external_id,
                    &mut precomp_external,
                    precomp_system.params.clone(),
                    false,
                    Some(positions),
                )
                .unwrap();
                for (external, reference) in precomp_external
                    .pixels
                    .iter()
                    .flatten()
                    .zip(precomp_reference.pixels.iter().flatten())
                {
                    assert!(
                        (external - reference).abs() < 2e-6,
                        "Precomposition emitter worker {external} != host {reference}"
                    );
                }

                // Literal image-pixel bursts also resolve entirely on the
                // host. The exact eligible count overrides the authored burst
                // count, then the same positions cross the worker protocol.
                let pixel_path = package_root.join("literal-particle-source.png");
                let mut pixel_image = image::RgbaImage::new(2, 1);
                pixel_image.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
                pixel_image.put_pixel(1, 0, image::Rgba([0, 255, 0, 64]));
                pixel_image.save(&pixel_path).unwrap();
                precomp_doc.assets.push(crate::document::ProjectItem {
                    path_geometry: None,
                    primitive: None,
                    shape: None,
                    path: Some(pixel_path.to_string_lossy().into_owned()),
                    duration: None,
                    id: "literal-particle-image".into(),
                    name: "Literal Particle Image".into(),
                    kind: "image".into(),
                    size: [2.0, 1.0],
                    color_linear: [1.0; 4],
                });
                let composition = &mut precomp_doc.compositions[0];
                let mut image_layer = composition.layers[0].clone();
                image_layer.id = "worker-literal-image-layer".into();
                image_layer.name = "Worker Literal Image".into();
                image_layer.source = Some("literal-particle-image".into());
                image_layer.size = [2.0, 1.0];
                image_layer.visible = false;
                image_layer.effects.clear();
                composition.layer_order.push(image_layer.id.clone());
                composition.layers.push(image_layer);
                let mut literal_system = precomp_system.clone();
                literal_system.emitter_source = Some(crate::document::ParticleEmitterSource {
                    source_layer_id: "worker-literal-image-layer".into(),
                    sampling: crate::document::ParticleEmitterSampling::OnePerEligiblePixel {
                        alpha_threshold: 0.1,
                    },
                    precomp_frame: None,
                });
                literal_system.params.insert("burst_count".into(), 1.0);
                let literal_positions = crate::particle_emitter::positions_at(
                    &precomp_doc,
                    "solid-blue",
                    &literal_system,
                    input.width,
                    input.height,
                    input.time,
                )
                .unwrap();
                assert_eq!(literal_positions.len(), 2);
                let mut literal_reference = input.clone();
                crate::effects::try_apply_precision_with_resolved_particle_payload(
                    &mut literal_reference,
                    std::slice::from_ref(&literal_system),
                    false,
                    None,
                    None,
                    Some(&literal_positions),
                    None,
                )
                .unwrap();
                let mut literal_external = input.clone();
                apply_enabled_external_image_effect_with_particle_positions(
                    external_id,
                    &mut literal_external,
                    literal_system.params.clone(),
                    false,
                    Some(literal_positions),
                )
                .unwrap();
                for (external, reference) in literal_external
                    .pixels
                    .iter()
                    .flatten()
                    .zip(literal_reference.pixels.iter().flatten())
                {
                    assert!(
                        (external - reference).abs() < 2e-6,
                        "Literal per-pixel worker {external} != host {reference}"
                    );
                }

                // Independently exercise partial dots composited over an
                // opaque dot. A host/worker parity check alone would preserve
                // a shared source-over bug.
                system.curve_emitter = None;
                // Restore the explicit point-emitter fixture after the image
                // source cases above; a bound image source requires resolved
                // host positions and is intentionally not silently ignored.
                system.emitter_source = None;
                for (key, value) in [
                    ("emitter_shape", 0.0),
                    ("emitter_x", 0.0),
                    ("emitter_y", 0.0),
                    ("emission_mode", 0.0),
                    ("rate", 1.0),
                    ("start_time", 0.0),
                    ("end_time", 3.0),
                    ("burst_count", 0.0),
                    ("lifetime", 5.0),
                    ("velocity_x", 0.5),
                    ("velocity_y", 0.0),
                    ("sprite_size", 1.5),
                ] {
                    system.params.insert(key.into(), value);
                }
                let mut overlap_input = input.clone();
                overlap_input.time = crate::document::Time::new(2, 1).unwrap();
                let mut overlap_reference = overlap_input.clone();
                crate::effects::apply_particle_system(&mut overlap_reference, &system).unwrap();
                let mut overlap_external = overlap_input;
                crate::effects::try_apply_precision(
                    &mut overlap_external,
                    std::slice::from_ref(&system),
                    false,
                )
                .unwrap();
                for (external, reference) in overlap_external
                    .pixels
                    .iter()
                    .flatten()
                    .zip(overlap_reference.pixels.iter().flatten())
                {
                    assert!(
                        (external - reference).abs() < 2e-6,
                        "overlapping particle worker {external} != host {reference}"
                    );
                }
                assert_eq!(
                    overlap_reference.pixels[2 * 7 + 5],
                    [1.0; 4],
                    "opaque source coverage must remain opaque after later partial dots"
                );

                for (key, value) in [
                    ("rate", 1000.0),
                    ("start_time", 0.0),
                    ("end_time", 201.0),
                    ("lifetime", 0.001),
                    ("velocity_x", 0.0),
                    ("velocity_y", 0.0),
                ] {
                    system.params.insert(key.into(), value);
                }
                let mut long_shot_input = input.clone();
                long_shot_input.time = crate::document::Time::new(200, 1).unwrap();
                let mut long_shot_reference = long_shot_input.clone();
                crate::effects::apply_particle_system(&mut long_shot_reference, &system).unwrap();
                let mut long_shot_external = long_shot_input;
                crate::effects::try_apply_precision(
                    &mut long_shot_external,
                    std::slice::from_ref(&system),
                    false,
                )
                .unwrap();
                for (external, reference) in long_shot_external
                    .pixels
                    .iter()
                    .flatten()
                    .zip(long_shot_reference.pixels.iter().flatten())
                {
                    assert!(
                        (external - reference).abs() < 2e-6,
                        "long-shot particle worker {external} != host {reference}"
                    );
                }
            }
            let mut repeated = input;
            crate::effects::try_apply_precision(&mut repeated, &[effect.clone()], false).unwrap();
            assert_eq!(
                actual.pixels, repeated.pixels,
                "{legacy_id} worker is not deterministic"
            );
            let reopened: crate::document::Effect =
                serde_json::from_slice(&serde_json::to_vec(&effect).unwrap()).unwrap();
            assert_eq!(reopened.kind, legacy_id);
        }

        let empty = package_root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        configure_external_effects(&empty, BTreeSet::new()).unwrap();
        fs::remove_dir_all(package_root).unwrap();
    }

    #[test]
    fn gpu_keyer_packages_refuse_cpu_worker_dispatch_and_keep_reference_parameters() {
        let _runtime_lock = external_runtime_test_lock();
        let package_root = std::env::temp_dir().join(format!(
            "aetherflow-external-keyer-migration-{}",
            std::process::id()
        ));
        for (folder, worker) in [
            ("external-builtin-chroma-key", "keyer_worker.py"),
            ("external-builtin-luma-key", "keyer_worker.py"),
        ] {
            let source = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("examples/plugins")
                .join(folder);
            let package = package_root.join(folder);
            fs::create_dir_all(&package).unwrap();
            for name in [MANIFEST_FILE, worker] {
                fs::copy(source.join(name), package.join(name)).unwrap();
            }
        }
        assert_eq!(
            configure_external_effects(&package_root, BTreeSet::new())
                .unwrap()
                .len(),
            2
        );
        for (legacy_id, external_id) in [
            ("chroma_key", "com.aetherflow.builtin.chroma-key"),
            ("luma_key", "com.aetherflow.builtin.luma-key"),
        ] {
            let mut effect = crate::effects::default_effect(legacy_id);
            if legacy_id == "chroma_key" {
                for (key, value) in [
                    ("screenR", 0.0),
                    ("screenG", 1.0),
                    ("screenB", 0.0),
                    ("similarity", 0.18),
                    ("softness", 0.22),
                    ("black", 0.08),
                    ("white", 0.92),
                    ("gamma", 1.2),
                    ("grow", 1.0),
                    ("feather", 1.0),
                    ("despill", 0.65),
                    ("balance", 0.7),
                ] {
                    effect.params.insert(key.into(), value);
                }
            } else {
                for (key, value) in [
                    ("lower", 0.08),
                    ("upper", 0.42),
                    ("softness", 0.1),
                    ("invert", 0.0),
                    ("black", 0.05),
                    ("white", 0.95),
                    ("gamma", 1.2),
                    ("grow", 1.0),
                    ("feather", 1.0),
                ] {
                    effect.params.insert(key.into(), value);
                }
            }
            let input = crate::render::Image {
                role: crate::render::ImageRole::Color,
                width: 7,
                height: 5,
                time: crate::document::Time::new(5, 24).unwrap(),
                pixels: (0..5)
                    .flat_map(|y| {
                        (0..7).map(move |x| {
                            if x < 3 {
                                [0.04 + y as f32 * 0.005, 0.65, 0.08, 0.8]
                            } else {
                                [0.58, 0.1 + x as f32 * 0.01, 0.04, 0.8]
                            }
                        })
                    })
                    .collect(),
            };
            let plugins = configure_external_effects(
                &package_root,
                [external_id.to_owned()].into_iter().collect(),
            )
            .unwrap();
            let plugin = plugins
                .iter()
                .find(|plugin| plugin.manifest.id == external_id)
                .expect("GPU keyer package remains discoverable");
            assert_eq!(plugin.manifest.implementation.kind, GPU_EFFECT_KIND);
            let request = external_image_request(
                plugin,
                &input,
                effect.params.clone(),
                false,
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            assert!(matches!(
                run_effect_worker(plugin, &request),
                Err(RegistryError::Worker(_))
            ));
            let mut document = crate::editor::demo();
            document.composition_mut().layers[0]
                .effects
                .push(effect.clone());
            assert!(
                !crate::gpu_chroma::eligible(&document),
                "GPU keyer composite must defer when an external replacement is enabled"
            );
            let reopened: crate::document::Effect =
                serde_json::from_slice(&serde_json::to_vec(&effect).unwrap()).unwrap();
            assert_eq!(reopened.kind, legacy_id);
        }
        let empty = package_root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        configure_external_effects(&empty, BTreeSet::new()).unwrap();
        fs::remove_dir_all(package_root).unwrap();
    }

    #[test]
    #[ignore = "requires native GPU; run from GPU validation"]
    fn gpu_keyer_dispatch_matches_legacy_cpu_matte_on_worker_migration_fixture() {
        let _runtime_lock = external_runtime_test_lock();
        let package_root = std::env::temp_dir().join(format!(
            "aetherflow-gpu-keyer-parity-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for (folder, shader) in [
            ("external-builtin-chroma-key", "chroma_key.wgsl"),
            ("external-builtin-luma-key", "luma_key.wgsl"),
        ] {
            let source = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("examples/plugins")
                .join(folder);
            let package = package_root.join(folder);
            fs::create_dir_all(&package).unwrap();
            for name in [MANIFEST_FILE, shader] {
                fs::copy(source.join(name), package.join(name)).unwrap();
            }
        }

        for (legacy_id, external_id) in [
            ("chroma_key", "com.aetherflow.builtin.chroma-key"),
            ("luma_key", "com.aetherflow.builtin.luma-key"),
        ] {
            configure_external_effects(
                &package_root,
                [external_id.to_owned()].into_iter().collect(),
            )
            .unwrap();
            let mut effect = crate::effects::default_effect(legacy_id);
            if legacy_id == "chroma_key" {
                for (key, value) in [
                    ("screenR", 0.0),
                    ("screenG", 1.0),
                    ("screenB", 0.0),
                    ("similarity", 0.18),
                    ("softness", 0.22),
                    ("black", 0.08),
                    ("white", 0.92),
                    ("gamma", 1.2),
                    ("grow", 1.0),
                    ("feather", 1.0),
                    ("despill", 0.65),
                    ("balance", 0.7),
                ] {
                    effect.params.insert(key.into(), value);
                }
            } else {
                for (key, value) in [
                    ("lower", 0.08),
                    ("upper", 0.42),
                    ("softness", 0.1),
                    ("invert", 0.0),
                    ("black", 0.05),
                    ("white", 0.95),
                    ("gamma", 1.2),
                    ("grow", 1.0),
                    ("feather", 1.0),
                ] {
                    effect.params.insert(key.into(), value);
                }
            }
            let input = crate::render::Image {
                role: crate::render::ImageRole::Color,
                width: 7,
                height: 5,
                time: crate::document::Time::new(5, 24).unwrap(),
                pixels: (0..5)
                    .flat_map(|y| {
                        (0..7).map(move |x| {
                            if x < 3 {
                                [0.04 + y as f32 * 0.005, 0.65, 0.08, 0.8]
                            } else {
                                [0.58, 0.1 + x as f32 * 0.01, 0.04, 0.8]
                            }
                        })
                    })
                    .collect(),
            };
            let mut expected = input.clone();
            crate::chroma::apply_cpu(&mut expected, &effect);
            let mut actual = input;
            crate::gpu_effects::apply_effect(&mut actual, &effect, false, 32, &|| false).unwrap();
            for (pixel_index, (actual_pixel, reference_pixel)) in
                actual.pixels.iter().zip(expected.pixels.iter()).enumerate()
            {
                for (channel, (actual, reference)) in
                    actual_pixel.iter().zip(reference_pixel.iter()).enumerate()
                {
                    assert!(
                        (actual - reference).abs() < 8e-5,
                        "{legacy_id}: GPU pixel {pixel_index} channel {channel} {actual} != legacy CPU reference {reference}"
                    );
                }
            }
        }
        let empty = package_root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        configure_external_effects(empty, BTreeSet::new()).unwrap();
        fs::remove_dir_all(package_root).unwrap();
    }

    #[test]
    fn external_color_workers_migrate_legacy_effect_ids_with_host_parity() {
        let _runtime_lock = external_runtime_test_lock();
        let package_root = std::env::temp_dir().join(format!(
            "aetherflow-external-color-migration-{}",
            std::process::id()
        ));
        fs::create_dir_all(&package_root).unwrap();
        let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
        for effect in [
            "color-gain",
            "invert",
            "exposure",
            "grayscale",
            "contrast",
            "saturation",
            "hue",
            "tint",
            "curves",
        ] {
            let source = source_root.join(format!("external-{effect}"));
            let package = package_root.join(effect);
            fs::create_dir_all(&package).unwrap();
            for name in [MANIFEST_FILE, "color_worker.py"] {
                fs::copy(source.join(name), package.join(name)).unwrap();
            }
            let mode = if effect == "color-gain" {
                "color_gain"
            } else {
                effect.strip_prefix("color-").unwrap_or(effect)
            };
            declare_test_only_cpu_reference_worker(&package, "color_worker.py", Some(mode));
        }

        let python = resolve_worker_executable("python3").expect("Python 3 on test PATH");
        let plugins =
            configure_external_effects_with_python(&package_root, BTreeSet::new(), Some(&python))
                .unwrap();
        assert_eq!(plugins.len(), 9);
        let mut expected = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 2,
            height: 1,
            time: crate::document::Time::new(7, 24).unwrap(),
            pixels: vec![[0.08, 0.16, 0.24, 0.4], [0.4, 0.1, 0.05, 0.5]],
        };
        for (id, amount) in [
            (BUILTIN_COLOR_GAIN_ID, 1.5),
            (BUILTIN_INVERT_ID, 0.65),
            (BUILTIN_EXPOSURE_ID, 1.0),
            (BUILTIN_GRAYSCALE_ID, 0.65),
            (BUILTIN_CONTRAST_ID, 2.0),
            (BUILTIN_SATURATION_ID, 1.4),
            (BUILTIN_HUE_ID, 120.0),
            (BUILTIN_TINT_ID, 1.0),
            (BUILTIN_CURVES_ID, 1.0),
        ] {
            let mut effect = crate::effects::default_effect(id);
            effect.amount = amount;
            if id == BUILTIN_TINT_ID {
                effect.params.extend(
                    [
                        ("blackR", 0.05),
                        ("blackG", 0.1),
                        ("blackB", 0.2),
                        ("whiteR", 0.9),
                        ("whiteG", 0.8),
                        ("whiteB", 0.7),
                    ]
                    .into_iter()
                    .map(|(key, value)| (key.to_string(), value)),
                );
            } else if id == BUILTIN_CURVES_ID {
                effect.params.extend(
                    [("shadow", 0.25), ("mid", 1.0), ("light", 0.75)]
                        .into_iter()
                        .map(|(key, value)| (key.to_string(), value)),
                );
            }
            let mut external = expected.clone();
            let mut host = expected.clone();
            crate::effects::try_apply_precision(
                &mut external,
                std::slice::from_ref(&effect),
                false,
            )
            .unwrap();
            apply_bundled_image_effect_with_params(
                id,
                &mut host,
                effect.amount,
                &effect.params,
                false,
            )
            .unwrap();
            assert_eq!(external.pixels, host.pixels, "untrusted {id} host fallback");

            configure_external_effects_with_python(
                &package_root,
                [id.to_owned()].into_iter().collect(),
                Some(&python),
            )
            .unwrap();
            external = expected.clone();
            crate::effects::try_apply_precision(
                &mut external,
                std::slice::from_ref(&effect),
                false,
            )
            .unwrap();
            for (actual, reference) in external
                .pixels
                .iter()
                .flatten()
                .zip(host.pixels.iter().flatten())
            {
                assert!(
                    (actual - reference).abs() < 1e-6,
                    "external {id} output {actual} differs from host reference {reference}"
                );
            }
            assert_eq!(external.time, expected.time);
            expected = host;
        }

        // HDR-eligible adapters must preserve values above one instead of
        // inheriting the SDR clamp from the worker implementation.
        for (id, amount) in [
            (BUILTIN_COLOR_GAIN_ID, 1.5),
            (BUILTIN_INVERT_ID, 0.65),
            (BUILTIN_EXPOSURE_ID, 1.0),
            (BUILTIN_GRAYSCALE_ID, 0.65),
            (BUILTIN_CONTRAST_ID, 2.0),
            (BUILTIN_SATURATION_ID, 1.4),
            (BUILTIN_HUE_ID, 120.0),
            (BUILTIN_TINT_ID, 1.0),
            (BUILTIN_CURVES_ID, 1.0),
        ] {
            configure_external_effects_with_python(
                &package_root,
                [id.to_owned()].into_iter().collect(),
                Some(&python),
            )
            .unwrap();
            let mut effect = crate::effects::default_effect(id);
            effect.amount = amount;
            if id == BUILTIN_TINT_ID {
                effect.params.extend(
                    [
                        ("blackR", 0.05),
                        ("blackG", 0.1),
                        ("blackB", 0.2),
                        ("whiteR", 0.9),
                        ("whiteG", 0.8),
                        ("whiteB", 0.7),
                    ]
                    .into_iter()
                    .map(|(key, value)| (key.to_string(), value)),
                );
            } else if id == BUILTIN_CURVES_ID {
                effect.params.extend(
                    [("shadow", 0.25), ("mid", 1.0), ("light", 0.75)]
                        .into_iter()
                        .map(|(key, value)| (key.to_string(), value)),
                );
            }
            let input = crate::render::Image {
                role: crate::render::ImageRole::Color,
                width: 1,
                height: 1,
                time: crate::document::Time::new(0, 24).unwrap(),
                pixels: vec![[1.4, 0.6, 0.3, 0.8]],
            };
            let mut expected = input.clone();
            apply_bundled_image_effect_with_params(id, &mut expected, amount, &effect.params, true)
                .unwrap();
            let mut actual = input;
            crate::effects::try_apply_precision(&mut actual, &[effect], true).unwrap();
            for (actual, reference) in actual
                .pixels
                .iter()
                .flatten()
                .zip(expected.pixels.iter().flatten())
            {
                assert!(
                    (actual - reference).abs() < 1e-6,
                    "HDR {id}: {actual} != {reference}"
                );
            }
        }

        // Existing documents serialize the short effect IDs. Enabling the
        // corresponding namespaced worker must process those IDs without
        // rewriting the project or changing the host fallback pixels.
        configure_external_effects_with_python(&package_root, BTreeSet::new(), Some(&python))
            .unwrap();
        for (legacy_id, plugin_id, amount) in [
            ("invert", BUILTIN_INVERT_ID, 0.65),
            ("exposure", BUILTIN_EXPOSURE_ID, 1.0),
            ("grayscale", BUILTIN_GRAYSCALE_ID, 0.65),
            ("contrast", BUILTIN_CONTRAST_ID, 2.0),
            ("saturation", BUILTIN_SATURATION_ID, 1.4),
            ("hue", BUILTIN_HUE_ID, 120.0),
            ("tint", BUILTIN_TINT_ID, 1.0),
            ("curves", BUILTIN_CURVES_ID, 1.0),
        ] {
            assert_eq!(
                external_replacement_for_legacy_effect(legacy_id),
                Some(plugin_id)
            );
            let mut effect = crate::effects::default_effect(legacy_id);
            effect.amount = amount;
            if legacy_id == "tint" {
                effect.params.extend(
                    [
                        ("blackR", 0.05),
                        ("blackG", 0.1),
                        ("blackB", 0.2),
                        ("whiteR", 0.9),
                        ("whiteG", 0.8),
                        ("whiteB", 0.7),
                    ]
                    .into_iter()
                    .map(|(key, value)| (key.to_string(), value)),
                );
            } else if legacy_id == "curves" {
                effect.params.extend(
                    [("shadow", 0.25), ("mid", 1.0), ("light", 0.75)]
                        .into_iter()
                        .map(|(key, value)| (key.to_string(), value)),
                );
            }
            let source = crate::render::Image {
                role: crate::render::ImageRole::Color,
                width: 2,
                height: 1,
                time: crate::document::Time::new(11, 24).unwrap(),
                pixels: vec![[0.08, 0.16, 0.24, 0.4], [0.4, 0.1, 0.05, 0.5]],
            };
            let mut host = source.clone();
            crate::effects::try_apply_precision(&mut host, std::slice::from_ref(&effect), false)
                .unwrap();

            configure_external_effects(&package_root, [plugin_id.to_owned()].into_iter().collect())
                .unwrap();
            let mut external = source;
            crate::effects::try_apply_precision(
                &mut external,
                std::slice::from_ref(&effect),
                false,
            )
            .unwrap();
            assert_eq!(effect.kind, legacy_id, "legacy serialization changed");
            assert_eq!(
                external.pixels, host.pixels,
                "legacy worker parity: {legacy_id}"
            );
        }

        let empty = package_root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        configure_external_effects(&empty, BTreeSet::new()).unwrap();
        fs::remove_dir_all(package_root).unwrap();
    }

    #[test]
    fn every_rendered_catalog_effect_has_a_bounded_gpu_host_asset() {
        for (catalog_id, _, _) in crate::effects::CATALOG {
            if matches!(*catalog_id, "camera_tracker" | "roto_brush") {
                continue;
            }
            let package_id =
                external_replacement_for_legacy_effect(catalog_id).unwrap_or(catalog_id);
            assert!(
                enrolled_gpu_effect(package_id).is_some(),
                "rendered catalog effect {catalog_id} has no enrolled GPU package {package_id}"
            );
        }
        let mut ids = BTreeSet::new();
        for enrolled in ENROLLED_GPU_EFFECTS {
            assert!(
                ids.insert(enrolled.id),
                "duplicate GPU asset id {}",
                enrolled.id
            );
            let manifest: EffectPluginManifest = serde_json::from_str(enrolled.manifest).unwrap();
            manifest.validate().unwrap();
            assert_eq!(manifest.id, enrolled.id);
            assert!(matches!(
                manifest.implementation.kind.as_str(),
                GPU_EFFECT_KIND | GPU_PARTICLE_RENDER_KIND
            ));
            let descriptor = manifest.gpu.as_ref().expect("embedded GPU descriptor");
            assert_eq!(descriptor.shader_path, enrolled.shader_name);
            assert!(
                !enrolled.shader.is_empty(),
                "empty WGSL for {}",
                enrolled.id
            );
            assert!(enrolled.shader.len() <= MAX_GPU_SHADER_BYTES as usize);
        }
        assert!(ids.contains(BUILTIN_LEVELS_ID));
        assert!(ids.contains(BUILTIN_HUE_SATURATION_ID));

        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
        for package_id in [
            "com.aetherflow.builtin.camera-tracker",
            BUILTIN_ROTO_BRUSH_ID,
        ] {
            let manifest: EffectPluginManifest = serde_json::from_slice(
                &fs::read(
                    examples
                        .join(if package_id == BUILTIN_ROTO_BRUSH_ID {
                            "roto-brush"
                        } else {
                            "camera-solver-job"
                        })
                        .join(MANIFEST_FILE),
                )
                .unwrap(),
            )
            .unwrap();
            manifest.validate().unwrap();
            assert_eq!(manifest.id, package_id);
            assert!(supports_external_analysis_job(&RegisteredPlugin {
                manifest_path: PathBuf::new(),
                manifest,
            }));
        }
    }

    #[cfg(unix)] // Requires Unix process-group descendant cleanup, not just child termination.
    #[test]
    fn persistent_worker_timeout_terminates_the_child_and_session() {
        let package = std::env::temp_dir().join(format!(
            "aetherflow-persistent-worker-timeout-{}",
            std::process::id()
        ));
        fs::create_dir_all(&package).unwrap();
        let manifest_path = package.join(MANIFEST_FILE);
        let mut manifest = example_manifest();
        manifest.implementation.kind = "worker.stdio.persistent.v1".into();
        let marker = package.join("descendant-survived");
        let started = package.join("descendant-started");
        let pid_file = package.join("descendant.pid");
        let code = concat!(
            "import pathlib,subprocess,sys,time; ",
            "started,marker,pidfile=sys.argv[1:]; ",
            "subprocess.Popen([sys.executable,'-c',\"import os,pathlib,sys,time; ",
            "pathlib.Path(sys.argv[2]).write_text(str(os.getpid())); ",
            "time.sleep(1.5); pathlib.Path(sys.argv[1]).write_text('survived')\",marker,pidfile]); ",
            "pathlib.Path(started).write_text('started'); time.sleep(5)"
        );
        manifest.implementation.args = vec![
            "-c".into(),
            code.into(),
            started.to_string_lossy().into_owned(),
            marker.to_string_lossy().into_owned(),
            pid_file.to_string_lossy().into_owned(),
        ];
        fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let mut registry = EffectPluginRegistry::default();
        registry.register_manifest(&manifest_path).unwrap();
        let plugin = registry.get("studio.example.channel-gain").unwrap();
        let mut worker = PersistentEffectWorker::start(plugin, Duration::from_millis(100)).unwrap();
        let request = WorkerRequest {
            width: 1,
            height: 1,
            time_num: 0,
            time_den: 1,
            hdr: false,
            params: [("gain".into(), 1.)].into_iter().collect(),
            pixels: vec![[0.25; 4]],
            baked_particle_positions: None,
            particle_sprite: None,
            particle_sprite_atlas: None,
            particle_appearance: None,
            particle_over_life_appearance: None,
        };
        let error = worker.process(&request).unwrap_err();
        assert!(error.to_string().contains("request limit"));
        assert!(worker.process(&request).is_err());
        assert!(started.exists(), "worker did not start its descendant");
        assert_process_is_gone(&pid_file);
        assert!(
            !marker.exists(),
            "persistent worker descendant survived timeout cleanup"
        );
        fs::remove_dir_all(package).unwrap();
    }

    #[test]
    fn external_worker_timeout_kills_a_stalled_process() {
        let package =
            std::env::temp_dir().join(format!("aetherflow-plugin-timeout-{}", std::process::id()));
        fs::create_dir_all(&package).unwrap();
        let manifest_path = package.join(MANIFEST_FILE);
        let mut manifest = example_manifest();
        manifest.implementation.args = vec!["-c".into(), "import time; time.sleep(5)".into()];
        fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let mut registry = EffectPluginRegistry::default();
        registry.register_manifest(&manifest_path).unwrap();
        let plugin = registry.get("studio.example.channel-gain").unwrap();
        let request = WorkerRequest {
            width: 1,
            height: 1,
            time_num: 0,
            time_den: 1,
            hdr: false,
            params: BTreeMap::new(),
            pixels: vec![[0.0; 4]],
            baked_particle_positions: None,
            particle_sprite: None,
            particle_sprite_atlas: None,
            particle_appearance: None,
            particle_over_life_appearance: None,
        };
        let start = std::time::Instant::now();
        let error = run_effect_worker_with_timeout(plugin, &request, Duration::from_millis(100))
            .unwrap_err();
        assert!(error.to_string().contains("execution limit"));
        assert!(start.elapsed() < Duration::from_secs(2));
        fs::remove_dir_all(package).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn external_worker_timeout_kills_descendant_holding_stdout() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let package = std::env::temp_dir().join(format!(
            "aetherflow-plugin-descendant-timeout-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&package).unwrap();
        let manifest_path = package.join(MANIFEST_FILE);
        let marker = package.join("descendant-survived");
        let started = package.join("descendant-started");
        let pid_file = package.join("descendant.pid");
        let mut manifest = example_manifest();
        let code = concat!(
            "import pathlib,subprocess,sys,time; ",
            "started,marker,pidfile=sys.argv[1:]; ",
            "subprocess.Popen([sys.executable,'-c',\"import os,pathlib,sys,time; ",
            "pathlib.Path(sys.argv[2]).write_text(str(os.getpid())); ",
            "time.sleep(1.5); pathlib.Path(sys.argv[1]).write_text('survived')\",marker,pidfile]); ",
            "pathlib.Path(started).write_text('started'); time.sleep(30)"
        );
        manifest.implementation.args = vec![
            "-c".into(),
            code.into(),
            started.to_string_lossy().into_owned(),
            marker.to_string_lossy().into_owned(),
            pid_file.to_string_lossy().into_owned(),
        ];
        fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let mut registry = EffectPluginRegistry::default();
        registry.register_manifest(&manifest_path).unwrap();
        let plugin = registry.get("studio.example.channel-gain").unwrap();
        let request = WorkerRequest {
            width: 1,
            height: 1,
            time_num: 0,
            time_den: 1,
            hdr: false,
            params: BTreeMap::new(),
            pixels: vec![[0.0; 4]],
            baked_particle_positions: None,
            particle_sprite: None,
            particle_sprite_atlas: None,
            particle_appearance: None,
            particle_over_life_appearance: None,
        };
        let start = std::time::Instant::now();
        let error = run_effect_worker_with_timeout(plugin, &request, Duration::from_millis(500))
            .unwrap_err();
        assert!(error.to_string().contains("execution limit"));
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(started.exists(), "worker did not start its descendant");
        assert_process_is_gone(&pid_file);
        assert!(
            !marker.exists(),
            "worker descendant holding stdout survived timeout cleanup"
        );
        fs::remove_dir_all(package).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn analysis_exit_cleans_descendant_holding_stdout() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let package = std::env::temp_dir().join(format!(
            "aetherflow-analysis-descendant-exit-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&package).unwrap();
        let manifest_path = package.join(MANIFEST_FILE);
        let marker = package.join("descendant-survived");
        let started = package.join("descendant-started");
        let pid_file = package.join("descendant.pid");
        let code = concat!(
            "import pathlib,subprocess,sys,time; ",
            "started,marker,pidfile=sys.argv[1:]; ",
            "subprocess.Popen([sys.executable,'-c',\"import os,pathlib,sys,time; ",
            "pathlib.Path(sys.argv[2]).write_text(str(os.getpid())); ",
            "time.sleep(1.5); pathlib.Path(sys.argv[1]).write_text('survived')\",marker,pidfile]); ",
            "pathlib.Path(started).write_text('started'); time.sleep(0.1)"
        );
        let mut manifest = example_manifest();
        manifest.implementation.kind = "worker.job.stdio.v1".into();
        manifest.implementation.args = vec![
            "-c".into(),
            code.into(),
            started.to_string_lossy().into_owned(),
            marker.to_string_lossy().into_owned(),
            pid_file.to_string_lossy().into_owned(),
        ];
        manifest.permissions.push("media.read".into());
        fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let mut registry = EffectPluginRegistry::default();
        registry.register_manifest(&manifest_path).unwrap();
        let plugin = registry.get("studio.example.channel-gain").unwrap();
        let request = AnalysisJobRequest {
            source_uri: "file:///sample.mov".into(),
            source_fingerprint: "sha256:test-fixture".into(),
            start_frame: 0,
            end_frame: 1,
            frame_rate_num: 24,
            frame_rate_den: 1,
            parameters: BTreeMap::new(),
            context: serde_json::json!({}),
        };
        let mut job = AnalysisJob::start(plugin, request).unwrap();
        let started_at = std::time::Instant::now();
        let error = loop {
            match job.poll() {
                Err(error) => break error,
                Ok(_) => assert!(started_at.elapsed() < Duration::from_secs(2)),
            }
        };
        assert!(error.to_string().contains("without a terminal result"));
        assert!(
            started.exists(),
            "analysis worker did not start its descendant"
        );
        assert_process_is_gone(&pid_file);
        assert!(
            !marker.exists(),
            "analysis descendant holding stdout survived leader-exit cleanup"
        );
        fs::remove_dir_all(package).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn dropping_analysis_job_does_not_join_reader_blocked_on_full_channel() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let package = std::env::temp_dir().join(format!(
            "aetherflow-analysis-full-channel-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&package).unwrap();
        let manifest_path = package.join(MANIFEST_FILE);
        let marker = package.join("emitted");
        let code = concat!(
            "import json,pathlib,sys,time; ",
            "start=json.loads(sys.stdin.readline()); job=start['jobId']; ",
            "emit=lambda i: print(json.dumps({'protocol':'aetherflow.analysis-job.v1','jobId':job,'type':'progress','fraction':0.5,'message':str(i)}),flush=True); ",
            "[emit(i) for i in range(128)]; ",
            "pathlib.Path(sys.argv[1]).write_text('ready'); time.sleep(30)"
        );
        let mut manifest = example_manifest();
        manifest.implementation.kind = "worker.job.stdio.v1".into();
        manifest.implementation.args = vec![
            "-c".into(),
            code.into(),
            marker.to_string_lossy().into_owned(),
        ];
        manifest.permissions.push("media.read".into());
        fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let mut registry = EffectPluginRegistry::default();
        registry.register_manifest(&manifest_path).unwrap();
        let plugin = registry.get("studio.example.channel-gain").unwrap();
        let request = AnalysisJobRequest {
            source_uri: "file:///sample.mov".into(),
            source_fingerprint: "sha256:test-fixture".into(),
            start_frame: 0,
            end_frame: 1,
            frame_rate_num: 24,
            frame_rate_den: 1,
            parameters: BTreeMap::new(),
            context: serde_json::json!({}),
        };
        let job = AnalysisJob::start(plugin, request).unwrap();
        let worker_group = job.child.id() as libc::pid_t;
        let started = std::time::Instant::now();
        while !marker.exists() {
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "worker did not emit events"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        // Give the pipe reader time to fill its eight-slot channel and block
        // on a subsequent progress event before testing Drop cleanup.
        std::thread::sleep(Duration::from_millis(50));
        let (done, dropped) = mpsc::channel();
        std::thread::spawn(move || {
            drop(job);
            let _ = done.send(());
        });
        if dropped.recv_timeout(Duration::from_secs(2)).is_err() {
            // Keep the regression itself bounded even if cleanup regresses.
            unsafe {
                libc::killpg(worker_group, libc::SIGKILL);
            }
            panic!("dropping a job must release a reader blocked by queued progress");
        }
        fs::remove_dir_all(package).unwrap();
    }

    fn bundled_sync_fixture(label: &str) -> (PathBuf, PathBuf, PathBuf) {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-bundled-sync-{label}-{}-{unique}",
            std::process::id()
        ));
        let bundled = root.join("bundle");
        let installed = root.join("Effects");
        let package = bundled.join("official-effect");
        fs::create_dir_all(&package).unwrap();
        let mut manifest = example_manifest();
        manifest.implementation.kind = "worker.stdio.persistent.v1".into();
        fs::write(
            package.join(MANIFEST_FILE),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        fs::write(package.join("worker.py"), b"bundled version 1").unwrap();
        (root, bundled, installed)
    }

    fn set_bundled_worker(bundled: &Path, bytes: &[u8]) {
        fs::write(bundled.join("official-effect/worker.py"), bytes).unwrap();
    }

    #[test]
    fn bundled_sync_installs_and_updates_owned_tree_without_touching_enable_preferences() {
        let (root, bundled, installed) = bundled_sync_fixture("owned-update");
        let first = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
        assert_eq!(first.installed, ["studio.example.channel-gain"]);
        assert!(first.updated.is_empty());
        let ledger =
            read_bundled_effect_ownership_ledger(&installed.join(BUNDLED_EFFECT_OWNERSHIP_FILE))
                .unwrap();
        let owned_hash = hash_effect_package_tree(&installed.join("official-effect")).unwrap();
        assert_eq!(
            ledger.packages["studio.example.channel-gain"].tree_sha256,
            owned_hash
        );

        // The synchronizer API has no preference handle; it only changes the
        // package payload and ownership ledger.
        set_bundled_worker(&bundled, b"bundled version 2");
        let updated = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
        assert_eq!(updated.updated, ["studio.example.channel-gain"]);
        assert!(updated.conflicts.is_empty());
        assert_eq!(
            fs::read(installed.join("official-effect/worker.py")).unwrap(),
            b"bundled version 2"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn bundled_sync_upgrades_only_exact_historical_or_ledger_owned_bytes() {
        let (root, bundled, installed) = bundled_sync_fixture("provenance");
        let package = installed.join("official-effect");
        fs::create_dir_all(&package).unwrap();
        fs::copy(
            bundled.join("official-effect/aetherflow-effect.json"),
            package.join("aetherflow-effect.json"),
        )
        .unwrap();
        fs::write(package.join("worker.py"), b"verified old official bytes").unwrap();
        let old_hash = hash_effect_package_tree(&package).unwrap();
        let hashes = BTreeMap::from([(
            (
                "official-effect".to_owned(),
                "studio.example.channel-gain".to_owned(),
            ),
            BTreeSet::from([old_hash]),
        )]);
        set_bundled_worker(&bundled, b"new official bytes");
        let result = synchronize_bundled_effect_packages_with_failpoint(
            &bundled,
            &installed,
            BundledEffectSyncFailpoint::None,
            &hashes,
        )
        .unwrap();
        assert_eq!(result.updated, ["studio.example.channel-gain"]);
        assert_eq!(
            fs::read(installed.join("official-effect/worker.py")).unwrap(),
            b"new official bytes"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn captured_v1_02_21_particles_fixture_matches_historic_ownership_hash() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/bundled_effects_v1_02_21/external-builtin-particles");
        let historic_hashes = historic_bundled_effect_hashes();
        let expected = historic_hashes
            .get(&(
                "external-builtin-particles".to_owned(),
                "com.aetherflow.builtin.particles".to_owned(),
            ))
            .unwrap();
        let actual = hash_effect_package_tree(&fixture).unwrap();
        assert!(expected.contains(&actual));
    }

    #[test]
    fn bundled_sync_preserves_edited_and_third_party_packages_as_conflicts() {
        let (root, bundled, installed) = bundled_sync_fixture("preserve-custom");
        synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
        let worker = installed.join("official-effect/worker.py");
        fs::write(&worker, b"user customization").unwrap();
        set_bundled_worker(&bundled, b"new official bytes");
        let result = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
        assert!(result.updated.is_empty());
        assert_eq!(result.conflicts, ["studio.example.channel-gain"]);
        assert_eq!(fs::read(&worker).unwrap(), b"user customization");

        let third_party = installed.join("independent-copy");
        fs::create_dir_all(&third_party).unwrap();
        fs::copy(
            bundled.join("official-effect/aetherflow-effect.json"),
            third_party.join("aetherflow-effect.json"),
        )
        .unwrap();
        fs::write(third_party.join("worker.py"), b"independently installed").unwrap();
        let result = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
        assert_eq!(fs::read(&worker).unwrap(), b"user customization");
        assert_eq!(
            fs::read(third_party.join("worker.py")).unwrap(),
            b"independently installed"
        );
        assert!(result
            .conflicts
            .contains(&"studio.example.channel-gain".into()));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn bundled_sync_recovers_upgrade_interrupted_after_backup_rename() {
        let (root, bundled, installed) = bundled_sync_fixture("recover-backup");
        synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
        set_bundled_worker(&bundled, b"bundled version 2");
        let hashes = historic_bundled_effect_hashes();
        let interrupted = synchronize_bundled_effect_packages_with_failpoint(
            &bundled,
            &installed,
            BundledEffectSyncFailpoint::AfterBackupRename,
            &hashes,
        );
        assert!(interrupted.is_err());
        assert!(!installed.join("official-effect").exists());
        assert!(installed
            .join(".aetherflow-backup-official-effect")
            .is_dir());

        let recovered = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
        assert_eq!(recovered.updated, ["studio.example.channel-gain"]);
        assert_eq!(
            fs::read(installed.join("official-effect/worker.py")).unwrap(),
            b"bundled version 2"
        );
        assert!(!installed
            .join(".aetherflow-backup-official-effect")
            .exists());
        assert!(!installed.join(".aetherflow-stage-official-effect").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn bundled_sync_recovers_install_interrupted_before_ledger_commit() {
        let (root, bundled, installed) = bundled_sync_fixture("recover-first-install");
        let result = synchronize_bundled_effect_packages_with_failpoint(
            &bundled,
            &installed,
            BundledEffectSyncFailpoint::BeforeLedgerCommit,
            &historic_bundled_effect_hashes(),
        );
        assert!(result.is_err());
        assert!(installed.join("official-effect").is_dir());
        let recovered = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
        assert!(recovered.installed.is_empty());
        assert_eq!(
            read_bundled_effect_ownership_ledger(&installed.join(BUNDLED_EFFECT_OWNERSHIP_FILE))
                .unwrap()
                .packages["studio.example.channel-gain"]
                .tree_sha256,
            hash_effect_package_tree(&installed.join("official-effect")).unwrap()
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn explicit_bundled_restore_preserves_custom_copy_in_backup_folder() {
        let (root, bundled, installed) = bundled_sync_fixture("explicit-restore");
        synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
        let worker = installed.join("official-effect/worker.py");
        fs::write(&worker, b"customized by user").unwrap();

        let backup =
            restore_bundled_effect_package(&bundled, &installed, "studio.example.channel-gain")
                .unwrap();
        assert_eq!(fs::read(&worker).unwrap(), b"bundled version 1");
        assert_eq!(
            fs::read(backup.join("worker.py")).unwrap(),
            b"customized by user"
        );
        assert_eq!(
            backup.parent().unwrap().file_name().unwrap(),
            "Effect Package Backups"
        );
        assert_eq!(
            read_bundled_effect_ownership_ledger(&installed.join(BUNDLED_EFFECT_OWNERSHIP_FILE))
                .unwrap()
                .packages["studio.example.channel-gain"]
                .tree_sha256,
            hash_effect_package_tree(&installed.join("official-effect")).unwrap()
        );
        let _ = fs::remove_dir_all(root);
    }
}
