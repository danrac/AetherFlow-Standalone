//! Registered local models and vision use the same enrolled provider, supervised
//! language jobs and single-agent lease. No cloud or second inference server.
use super::{assistant_runtime::BundledRuntime, Reasoner, ToolSchemaMode};
use crate::{language, vision_review};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
const WORKER_FILES: [(&str, &[u8]); 3] = [
    (
        "agent_qwen.py",
        include_bytes!("../../tools/generation/agent_qwen.py"),
    ),
    (
        "vision_review.py",
        include_bytes!("../../tools/generation/vision_review.py"),
    ),
    (
        "storyboard_prompt.py",
        include_bytes!("../../tools/generation/storyboard_prompt.py"),
    ),
];

/// A macOS app uses the resources beside its own executable. A missing or
/// mismatched bundled worker must never fall back to a build-machine checkout.
fn worker_directory_for(executable: &Path, project: &Path) -> PathBuf {
    if let Some(macos) = executable.parent() {
        if let Some(contents) = macos.parent().filter(|contents| {
            macos.file_name().is_some_and(|part| part == "MacOS")
                && contents.file_name().is_some_and(|part| part == "Contents")
                && contents
                    .parent()
                    .and_then(Path::extension)
                    .is_some_and(|part| part == "app")
        }) {
            return contents.join("Resources/generation");
        }
    }
    project.join("tools/generation")
}

fn worker_directory(project: &Path) -> Result<PathBuf, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let executable = executable
        .canonicalize()
        .map_err(|error| error.to_string())?;
    Ok(worker_directory_for(&executable, project))
}

fn worker_layout_matches(root: &Path) -> bool {
    root.canonicalize().is_ok_and(|resolved| resolved == root)
        && WORKER_FILES.iter().all(|(name, expected)| {
            std::fs::symlink_metadata(root.join(name))
                .is_ok_and(|meta| meta.is_file() && meta.len() == expected.len() as u64)
        })
}

fn verify_workers(root: &Path) -> Result<(), String> {
    if !worker_layout_matches(root)
        || !WORKER_FILES.iter().all(|(name, expected)| {
            std::fs::read(root.join(name)).is_ok_and(|actual| actual == *expected)
        })
    {
        return Err("Local provider source differs from enrolled application source".into());
    }
    Ok(())
}

pub const CREATIVE_MODELS: [&str; 7] = [
    "qwen2.5-coder:7b",
    "qwen3-coder:30b",
    crate::runtime_locations::creative_models::MODEL,
    crate::runtime_locations::creative_models::MISTRAL_MODEL,
    "gemma4:26b",
    "gemma4:12b",
    "qwen3.8:27b",
];
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ColdComparisonArm { Qwen35, Gemma12, Gemma26Qat }
impl ColdComparisonArm {
    pub fn model(self)->&'static str {match self {Self::Qwen35=>"qwen3.5:9b", Self::Gemma12=>"gemma4:12b", Self::Gemma26Qat=>crate::runtime_locations::creative_models::GEMMA_QAT_MODEL}}
    fn leaf(self)->&'static str {match self {Self::Qwen35=>"qwen35-cold",Self::Gemma12=>"gemma12-cold", Self::Gemma26Qat=>"gemma26qat-cold"}}
    fn launch(self)->&'static str {match self {Self::Qwen35=>"--supervise-cold-qwen35",Self::Gemma12=>"--supervise-cold-gemma12", Self::Gemma26Qat=>"--supervise-cold-gemma26qat"}}
    fn manifest(self)->&'static str {match self {
        Self::Qwen35=>crate::runtime_locations::creative_models::MANIFEST_SHA256,
        Self::Gemma12=>"6114515d63c17436a7c0417d82820ac65ad643e2806c5a3c89cb62846436ed0b",
        Self::Gemma26Qat=>crate::runtime_locations::creative_models::GEMMA_QAT_MANIFEST_SHA256}}
    pub fn store(self)->Result<PathBuf,String>{
        if !cfg!(debug_assertions)||option_env!("AFS_PRIVATE_COLD_COMPARISON")!=Some("1") || option_env!("AFS_PRIVATE_COLD_COMPARISON_ARM")!=Some(self.leaf()){
            return Err("Private cold comparison disabled".into());
        }
        let profile = crate::app_profile::local_test_path("ComparisonModels")
            .ok_or("Missing isolated comparison profile")?;
        if self == Self::Gemma26Qat {
            let app = std::env::current_exe().ok().and_then(|path| path.ancestors().nth(3).map(Path::to_path_buf))
                .ok_or("Missing signed isolated test application")?;
            if app.file_name().and_then(|name| name.to_str()) != Some("AetherFlow Gemma QAT Test.app")
                || app.parent().map(|p| p.join("Profile/AetherFlow/ComparisonModels")).as_ref() != Some(&profile)
            {
                return Err("Gemma QAT requires its dedicated test application and profile".into());
            }
        }
        Ok(profile.join(self.leaf()))
    }
}
fn native_vision_model(model: &str) -> bool {
    model == crate::runtime_locations::creative_models::MODEL
        || model == crate::runtime_locations::creative_models::MISTRAL_MODEL
        || model == crate::runtime_locations::creative_models::GEMMA_QAT_MODEL
        || matches!(model, "gemma4:26b" | "gemma4:12b" | "qwen3.8:27b")
}
static ACTIVE: AtomicBool = AtomicBool::new(false);
struct Lease;
impl Drop for Lease {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Release);
    }
}
mod warm_runner {
    use super::ColdComparisonArm;
    use serde::Deserialize;
    use std::{
        io::{BufRead, BufReader, Write},
        path::{Path, PathBuf},
        process::{Child, ChildStdin, Command, Stdio},
        sync::{
            atomic::{AtomicBool, AtomicU64, Ordering},
            mpsc, Mutex,
        },
        thread,
        time::{Duration, Instant},
    };

    static SLOT: Mutex<Option<Runner>> = Mutex::new(None);
    static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);

    #[derive(Deserialize)]
    struct Binding {
        pid: u32,
        port: u16,
    }

    #[derive(PartialEq, Eq)]
    struct Enrollment {
        python: PathBuf,
        worker: PathBuf,
        store: PathBuf,
        ollama: PathBuf,
        cold: Option<ColdComparisonArm>,
    }

    struct Runner {
        child: Child,
        input: Option<ChildStdin>,
        binding: Binding,
        startup_error: Option<String>,
        enrollment: Enrollment,
        request: u64,
    }

    pub(super) fn request_id() -> u64 {
        NEXT_REQUEST.fetch_add(1, Ordering::Relaxed)
    }

    fn wait_for_exit(child: &mut Child) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(8);
        while child.try_wait().map_err(|e| e.to_string())?.is_none() {
            if Instant::now() >= deadline {
                // Keep the slot retired rather than opening a second server
                // while an earlier supervisor may still own its model child.
                return Err("The previous local model supervisor has not exited".into());
            }
            thread::sleep(Duration::from_millis(25));
        }
        Ok(())
    }

    pub(super) fn retire() -> Result<(), String> {
        let mut slot = SLOT
            .lock()
            .map_err(|_| "Local model supervisor state is unavailable")?;
        close_slot(&mut slot)
    }

    fn close_slot(slot: &mut Option<Runner>) -> Result<(), String> {
        if let Some(runner) = slot.as_mut() {
            runner.input.take();
            wait_for_exit(&mut runner.child)?;
        }
        *slot = None;
        Ok(())
    }

    fn start(enrollment: Enrollment, request: u64, cancel: &AtomicBool) -> Result<Runner, String> {
        let mut child = Command::new(&enrollment.python)
            .args(["-I", "-B"])
            .arg(&enrollment.worker)
            .arg(enrollment.cold.map_or("--supervise-runner",ColdComparisonArm::launch))
            .arg(&enrollment.store)
            .arg(&enrollment.ollama)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not start the local model supervisor: {e}"))?;
        let mut input = child.stdin.take();
        let output = child
            .stdout
            .take()
            .ok_or("Local model supervisor omitted its binding pipe")?;
        let (tx, rx) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut line = String::new();
            use std::io::Read;
            let result = BufReader::new(output)
                .take(256)
                .read_line(&mut line)
                .map_err(|e| e.to_string())
                .and_then(|n| {
                    if n == 0 || !line.ends_with('\n') {
                        return Err("The local model supervisor did not enroll its listener".into());
                    }
                    serde_json::from_str::<Binding>(&line)
                        .map_err(|_| "Invalid local model supervisor binding".into())
                });
            let _ = tx.send(result);
        });
        let deadline = Instant::now() + Duration::from_secs(19);
        let result = loop {
            if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
                break Err("Local model supervisor startup cancelled or timed out".into());
            }
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(result) => break result,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    break Err("Local model supervisor disconnected".into())
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        };
        let binding = match result {
            Ok(binding) if binding.pid > 1 && binding.port >= 1024 => binding,
            failure => {
                input.take();
                // Retain the retiring child; a later request must wait for its exit.
                return Ok(Runner {
                    child,
                    input: None,
                    binding: Binding { pid: 0, port: 0 },
                    startup_error: Some(
                        failure
                            .err()
                            .unwrap_or_else(|| "Invalid local model supervisor binding".into()),
                    ),
                    enrollment,
                    request,
                });
            }
        };
        Ok(Runner {
            child,
            input,
            binding,
            startup_error: None,
            enrollment,
            request,
        })
    }

    pub(super) fn bind(
        request: u64,
        python: &Path,
        worker: &Path,
        store: &Path,
        ollama: &Path,
        cold: Option<ColdComparisonArm>,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let enrollment = Enrollment {
            python: python.canonicalize().map_err(|e| e.to_string())?,
            worker: worker.to_owned(),
            store: store.to_owned(),
            ollama: ollama.canonicalize().map_err(|e| e.to_string())?,
            cold,
        };
        let mut slot = SLOT
            .lock()
            .map_err(|_| "Local model supervisor state is unavailable")?;
        let reusable = if let Some(runner) = slot.as_mut() {
            cold.is_none() && runner.enrollment == enrollment
                && runner.input.is_some()
                && runner
                    .child
                    .try_wait()
                    .map_err(|e| e.to_string())?
                    .is_none()
        } else {
            false
        };
        if !reusable {
            close_slot(&mut slot)?;
            if cancel.load(Ordering::Acquire) {
                return Err("Cancelled".into());
            }
            *slot = Some(start(enrollment, request, cancel)?);
        }
        let runner = slot
            .as_mut()
            .ok_or("Local model supervisor is unavailable")?;
        runner.request = request;
        if cancel.load(Ordering::Acquire) {
            runner.input.take();
            return Err("Cancelled".into());
        }
        if let Some(error) = &runner.startup_error {
            return Err(error.clone());
        }
        let input = runner
            .input
            .as_mut()
            .ok_or("The private local model runner could not be started")?;
        if input.write_all(b"busy\n").is_err() {
            runner.input.take();
            return Err("Local model supervisor did not accept the request".into());
        }
        Ok(format!("{}:{}", runner.binding.pid, runner.binding.port))
    }

    pub(super) fn finish(request: u64, success: bool) {
        // Never wait for another launch on the Studio thread.
        thread::spawn(move || {
            if let Ok(mut slot) = SLOT.lock() {
                if let Some(runner) = slot.as_mut().filter(|runner| runner.request == request) {
                    if !success || runner.enrollment.cold.is_some()
                        || runner
                            .input
                            .as_mut()
                            .is_none_or(|input| input.write_all(b"idle\n").is_err())
                    {
                        runner.input.take();
                    }
                }
            }
        });
    }
}

struct Launched {
    job: language::Job,
    frame_evidence: Option<Value>,
    visual_observation: Option<Value>,
}
struct Pending {
    rx: mpsc::Receiver<Result<Launched, String>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
pub struct LocalQwen {
    model: &'static str,
    comparison: Option<ColdComparisonArm>,
    native_tools: bool,
    progressive_tools: bool,
    project: PathBuf,
    store: PathBuf,
    scratch: PathBuf,
    python: PathBuf,
    pending: Option<Pending>,
    job: Option<language::Job>,
    lease: Option<Lease>,
    started: Option<Instant>,
    warm_request: Option<u64>,
    receipt: Value,
    visual: bool,
    frame_evidence: Option<Value>,
    pending_visual_observation: Option<Value>,
    visual_observation: Option<Value>,
}
impl Drop for LocalQwen {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl LocalQwen {
    pub fn new(project: PathBuf, store: PathBuf, scratch: PathBuf) -> Self {
        Self {
            python: project.join(".tooling/generation/venv/bin/python"),
            model: CREATIVE_MODELS[0],
            comparison: None,
            native_tools: false,
            progressive_tools: false,
            project,
            store,
            scratch,
            pending: None,
            job: None,
            lease: None,
            started: None,
            warm_request: None,
            receipt: Value::Null,
            visual: false,
            frame_evidence: None,
            pending_visual_observation: None,
            visual_observation: None,
        }
    }
    /// Trusted host runtime binding; never derived from a model response or project content.
    pub fn with_python(mut self, python: PathBuf) -> Result<Self, String> {
        let python = python.canonicalize().map_err(|e| e.to_string())?;
        if !python.is_file() {
            return Err("Local Python runtime is unavailable".into());
        }
        self.python = python;
        Ok(self)
    }
    /// Host-selected schema delivery policy; validation and grants are unchanged.
    pub fn with_progressive_tools(mut self, enabled: bool) -> Self {
        self.progressive_tools = enabled;
        self
    }
    /// Capability enrollment is separate from file presence and memory admission.
    pub fn supports_compact_design(model: &str) -> bool {
        model == "qwen3.5:9b"
    }
    /// Cheap setup check only. Every launch independently checks exact bytes.
    pub fn worker_files_present(project: &Path) -> bool {
        worker_directory(project).is_ok_and(|root| worker_layout_matches(&root))
    }
    pub fn qwen_warm_test_store() -> Result<PathBuf,String> {
        if !cfg!(debug_assertions) || option_env!("AFS_PRIVATE_QWEN_WARM_BASELINE")!=Some("1") {
            return Err("Private warm Qwen workbench is unavailable".into());
        }
        let existing=ColdComparisonArm::Gemma26Qat.store()?;
        Ok(existing.with_file_name("qwen35-warm"))
    }
    pub fn installed(&self) -> bool {
        Self::worker_files_present(&self.project)
            && Self::available_with_python(&self.python, &self.store, self.model)
    }
    /// Host selection only. Manifest availability does not establish inference readiness.
    pub fn with_model(mut self, model: &str) -> Result<Self, String> {
        if self.comparison.is_some_and(|arm|arm.model()!=model){return Err("Isolated comparison model is immutable".into());}
        self.model = *CREATIVE_MODELS
            .iter()
            .find(|id| **id == model)
            .ok_or("Unregistered local creative model")?;
        if self.native_tools && !matches!(self.model, "gemma4:26b" | "gemma4:12b" | "qwen3.8:27b") {
            return Err("Native tool trial is not enrolled for this model".into());
        }
        Ok(self)
    }
    /// Studio calls this only with a validated private companion ticket. The
    /// model, store and supervisor mode are derived from its finite arm.
    pub fn with_cold_comparison(mut self,arm:ColdComparisonArm)->Result<Self,String>{
        let store=arm.store()?;
        if self.store!=store || !Self::bundled_default_available(){
            return Err("Isolated comparison runtime or library mismatch".into());
        }
        self.model=arm.model();
        self.comparison=Some(arm);
        self.native_tools=false;
        Ok(self)
    }
    /// Experimental host-selected transport, never a model argument or permission.
    pub fn with_native_tools(mut self, enabled: bool) -> Result<Self, String> {
        if enabled && (self.comparison.is_some() || !matches!(self.model, "gemma4:26b" | "gemma4:12b" | "qwen3.8:27b")) {
            return Err("Native tool trial is not enrolled for this model".into());
        }
        self.native_tools = enabled;
        Ok(self)
    }
    pub fn available(project: &Path, store: &Path) -> bool {
        Self::available_model(project, store, CREATIVE_MODELS[0])
    }
    pub fn available_model(project: &Path, store: &Path, model: &str) -> bool {
        Self::worker_files_present(project)
            && Self::available_with_python(
                &project.join(".tooling/generation/venv/bin/python"),
                store,
                model,
            )
    }
    pub fn runtime_present(project: &Path, python: &Path, model: &str) -> bool {
        if !Self::worker_files_present(project) {
            return false;
        }
        if let Some(runtime) = BundledRuntime::locate() {
            return runtime.present();
        }
        python.is_file() && Self::development_runner(model).is_file()
    }

    /// Automatic setup is restricted to a verified bundled runtime; never
    /// fall back to a development toolchain or an installed system runner.
    pub fn prepare_bundled_default(
        project: &Path, control: &crate::runtime_locations::creative_models::AssistantInstallControl,
    ) -> Result<Option<PathBuf>, String> {
        use crate::runtime_locations::creative_models as models;
        let Some(runtime) = BundledRuntime::locate().filter(BundledRuntime::present) else {
            return Ok(None);
        };
        let offer = models::assistant_install_offer()?;
        if !models::offline_default_eligible(true, offer.manifest_present, offer.download_bytes) {
            return Ok(None);
        }
        verify_workers(&worker_directory(project)?)?;
        runtime.verify(control.cancellation())?;
        models::verify_existing_default(&offer.library, control).map(Some)
    }

    pub fn bundled_default_available() -> bool {
        BundledRuntime::locate().is_some_and(|runtime| runtime.present())
    }

    /// Run before approving any model transfer or performing offline verification.
    /// The enrolled bundled files are checked on a Runtime Manager worker.
    pub fn verify_setup_runtime(project: &Path, python: &Path, model: &str, cancel: &AtomicBool) -> Result<(), String> {
        verify_workers(&worker_directory(project)?)?;
        if let Some(runtime) = BundledRuntime::locate() {
            return runtime.verify(cancel);
        }
        if !Self::runtime_present(project, python, model) {
            return Err("The development Python and local Ollama runner are unavailable".into());
        }
        Ok(())
    }

    fn development_runner(model: &str) -> &Path {
        Path::new(
            if native_vision_model(model) || model == "qwen3-coder:30b" {
                crate::runtime_locations::creative_models::RUNNER_MACOS
            } else {
                "/opt/homebrew/bin/ollama"
            },
        )
    }

    fn available_with_python(python: &Path, store: &Path, model: &str) -> bool {
        let relative = match model {
            "qwen2.5-coder:7b" => {
                "models/ollama-storyboard/manifests/registry.ollama.ai/library/qwen2.5-coder/7b"
            }
            "qwen3-coder:30b" => {
                "models/ollama-library/manifests/registry.ollama.ai/library/qwen3-coder/30b"
            }
            "qwen3.5:9b" => crate::runtime_locations::creative_models::RELATIVE_MANIFEST,
            "mistral-small3.2:24b" => {
                crate::runtime_locations::creative_models::MISTRAL_RELATIVE_MANIFEST
            }
            crate::runtime_locations::creative_models::GEMMA_QAT_MODEL if cfg!(debug_assertions)
                && option_env!("AFS_PRIVATE_COLD_COMPARISON_ARM") == Some("gemma26qat-cold") =>
                    crate::runtime_locations::creative_models::GEMMA_QAT_RELATIVE_MANIFEST,
            "gemma4:26b" => "models/ollama-library/manifests/registry.ollama.ai/library/gemma4/26b",
            "gemma4:12b" => "models/ollama-library/manifests/registry.ollama.ai/library/gemma4/12b",
            "qwen3.8:27b" => {
                "models/ollama-library/manifests/registry.ollama.ai/library/qwen3.8/27b"
            }
            _ => return false,
        };
        cfg!(target_os = "macos")
            && BundledRuntime::locate().map_or_else(
                || python.is_file() && Self::development_runner(model).is_file(),
                |runtime| runtime.present(),
            )
            && store.join(relative).is_file()
    }
    fn clear_request(&mut self) {
        self.pending = None;
        self.job = None;
        self.started = None;
        self.frame_evidence = None;
        self.pending_visual_observation = None;
    }
    fn launch(
        &mut self,
        mut request: Value,
        review: Option<vision_review::Request>,
    ) -> Result<(), String> {
        if self.pending.is_some() || self.job.is_some() {
            return Err("Local inference request already running".into());
        }
        if !cfg!(target_os = "macos") {
            return Err("Native local inference requires the enrolled macOS offline runner; Windows provider is not qualified".into());
        }
        if self.lease.is_none() {
            ACTIVE
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .map_err(|_| "Another native agent holds the local runner")?;
            self.lease = Some(Lease);
        }
        self.visual = review.is_some();
        // Each native visual-analysis phase is image-only working context.
        // Previous observations must not be reattached to language/design.
        if review.as_ref().is_some_and(|r|r.general.is_some() || r.reference.is_some()) { self.visual_observation=None; }
        if !self.visual && native_vision_model(self.model) {
            if let Some(observation) = &self.visual_observation {
                if !bind_visual_observation(&mut request, observation)? {
                    self.visual_observation = None;
                }
            }
        }
        let file_probe = request["prompt"]
            .as_str()
            .and_then(|prompt| serde_json::from_str::<Value>(prompt).ok())
            .is_some_and(|prompt| prompt["reportContract"] == "localModelPreflightV1");
        let model = self.model;
        // Non-release diagnostics only. The Studio unit-test executable links
        // this library normally, so cfg(test) alone cannot enable this.
        let inert_scope_replay = if std::env::var("AF_STAGED_DIRECT_INERT_WIRE").as_deref()==Ok("sealed") {
            if !cfg!(debug_assertions) || option_env!("AFS_TEST_INERT_SCOPE_REPLAY")!=Some("1")
                || self.visual || crate::app_profile::local_test_path("assistant-latency").is_none()
                || !std::env::current_exe().ok().and_then(|exe|exe.ancestors().nth(3).map(Path::to_path_buf))
                    .is_some_and(|app| app.file_name().and_then(|name|name.to_str())==Some("AetherFlow Headless Native Test.app"))
            {
                return Err("AF_TEST_INERT_SCOPE_GATE_CLOSED".into());
            }
            true
        } else { false };
        let comparison=self.comparison;
        // Only this signed isolated build can discover its own explicitly
        // started worker lease. No process-wide setting or alternate endpoint.
        let external_warm=cfg!(debug_assertions)
            && option_env!("AFS_PRIVATE_GEMMA_WARM_TEST")==Some("1")
            && comparison==Some(ColdComparisonArm::Gemma26Qat)
            && ColdComparisonArm::Gemma26Qat.store().ok().as_ref()==Some(&self.store)
            && std::fs::symlink_metadata(self.store.join("gemma-warm-test-v1.json")).is_ok()
            && !file_probe && !inert_scope_replay;
        self.warm_request = ((comparison.is_some() || model == crate::runtime_locations::creative_models::MODEL)
            && !external_warm && !file_probe && !inert_scope_replay)
            .then(warm_runner::request_id);
        let warm_request = self.warm_request;
        let script = if inert_scope_replay {
            "agent_qwen_scope_replay.py"
        } else if self.visual {
            "vision_review.py"
        } else {
            "agent_qwen.py"
        };
        let native_tools = self.native_tools;
        let project = self.project.clone();
        let python = self.python.clone();
        let store = self.store.clone();
        let scratch = self.scratch.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let workers = worker_directory(&project)?;
                verify_workers(&workers)?;
                if store.canonicalize().map_err(|e| e.to_string())? != store || !store.is_dir() {
                    return Err("Model store must be an available canonical directory".into());
                }
                if worker_cancel.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                let bundled = BundledRuntime::locate();
                if let Some(runtime) = &bundled {
                    runtime.verify(&worker_cancel)?;
                }
                #[cfg(debug_assertions)]
                if inert_scope_replay {
                    if bundled.is_none() || std::fs::read(workers.join(script)).ok().as_deref()
                        != Some(include_bytes!("../../tools/generation/agent_qwen_scope_replay.py")) {
                        return Err("AF_TEST_INERT_SCOPE_WIRE_UNSEALED".into());
                    }
                }
                let qwen_warm_baseline=model==crate::runtime_locations::creative_models::MODEL
                    && comparison.is_none() && Self::qwen_warm_test_store().ok().as_ref()==Some(&store);
                if comparison.is_some() || qwen_warm_baseline {
                    if bundled.is_none(){return Err("Signed bundled model runtime required".into());}
                    crate::runtime_locations::creative_models::verify_comparison_assets(&store,model,&worker_cancel)?;
                }
                let python = bundled
                    .as_ref()
                    .map(BundledRuntime::python)
                    .unwrap_or(python);
                let ollama = bundled.as_ref().map(BundledRuntime::ollama);
                let (payload, frames, visual_observation) = if let Some(review) = review {
                    let (payload, frames) = review.render_payload(&worker_cancel)?;
                    // The analysis mode emits only structured critique and provenance.
                    let observation = if payload["visionMode"]=="analysis-v1" || payload["visionMode"]==crate::reference_analysis::MODE {None} else {
                        capture_visual_observation(model,review.general.is_some(),&payload,&frames)
                    };
                    (payload, Some(frames), observation)
                } else {
                    (request, None, None)
                };
                if worker_cancel.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                let warm_binding = if external_warm {
                    warm_runner::retire()?;
                    Some("private-warm-lease".into())
                } else if let Some(id) = warm_request {
                    let runner = ollama
                        .as_deref()
                        .unwrap_or_else(|| Self::development_runner(model));
                    Some(warm_runner::bind(
                        id,
                        &python,
                        &workers.join("storyboard_prompt.py"),
                        &store,
                        runner,
                        comparison,
                        &worker_cancel,
                    )?)
                } else {
                    if !file_probe && !inert_scope_replay && model != crate::runtime_locations::creative_models::MODEL {
                        warm_runner::retire()?;
                    }
                    None
                };
                if worker_cancel.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                let spawn_worker=if payload["visionMode"]=="analysis-v1" || payload["visionMode"]==crate::reference_analysis::MODE {
                    language::Job::spawn_visual_analysis_with_env
                } else {language::Job::spawn_with_env};
                let job = spawn_worker(
                    &python,
                    &[
                        PathBuf::from("-I"),
                        PathBuf::from("-B"),
                        workers.join(script),
                        store,
                        scratch,
                    ],
                    &payload,
                    &[
                        (
                            "AETHERFLOW_CREATIVE_WARM_RUNNER",
                            warm_binding.as_ref().filter(|_|comparison.is_none()).map(std::ffi::OsString::from),
                        ),
                        ("AETHERFLOW_CREATIVE_COLD_BINDING",comparison.and_then(|_|warm_binding).map(std::ffi::OsString::from)),
                        ("AETHERFLOW_GEMMA_WARM_TEST",external_warm.then(||std::ffi::OsString::from("1"))),
                        ("AETHERFLOW_QWEN_WARM_BASELINE",qwen_warm_baseline.then(||std::ffi::OsString::from("1"))),
                        ("AETHERFLOW_CREATIVE_COLD_MANIFEST",comparison.map(|arm|arm.manifest().into())),
                        (
                            "AETHERFLOW_CREATIVE_OLLAMA",
                            ollama.map(PathBuf::into_os_string),
                        ),
                        (
                            "AETHERFLOW_CREATIVE_MODEL",
                            Some(std::ffi::OsString::from(model)),
                        ),
                        (
                            "AETHERFLOW_CREATIVE_TOOL_TRANSPORT",
                            Some(std::ffi::OsString::from(if native_tools {
                                "native"
                            } else {
                                "json"
                            })),
                        ),
                    ],
                )?;
                if worker_cancel.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                Ok(Launched {
                    job,
                    frame_evidence: frames,
                    visual_observation,
                })
            })();
            let _ = tx.send(result);
        });
        self.pending = Some(Pending { rx, cancel });
        self.started = Some(Instant::now());
        Ok(())
    }
}
impl Reasoner for LocalQwen {
    fn supports_native_work_order_branches(&self) -> bool {
        self.model == crate::runtime_locations::creative_models::MODEL && self.comparison.is_none()
    }
    fn tool_schema_mode(&self) -> ToolSchemaMode {
        if self.progressive_tools {
            ToolSchemaMode::Progressive
        } else if self.model == crate::runtime_locations::creative_models::MODEL
            || self.native_tools
        {
            ToolSchemaMode::AtomicCreative
        } else {
            ToolSchemaMode::Progressive
        }
    }

    fn start(&mut self, request: Value) -> Result<(), String> {
        self.launch(request, None)
    }
    fn supports_reference_analysis(&self) -> bool { native_vision_model(self.model) }
    fn start_review(&mut self, request: &vision_review::Request) -> Result<(), String> {
        self.launch(Value::Null, Some(request.clone()))
    }
    fn poll(&mut self) -> Option<Result<Value, String>> {
        // The 9B thinking HTTP bound is 180s plus bounded admission/startup/
        // teardown. The enclosing Run still owns the unchanged total deadline.
        let response_seconds = if self.visual {
            360
        } else if native_vision_model(self.model) || self.model == "qwen3-coder:30b" {
            225
        } else {
            120
        };
        if self
            .started
            .is_some_and(|t| t.elapsed() > Duration::from_secs(response_seconds))
        {
            self.cancel();
            return Some(Err("Local inference timed out".into()));
        }
        if let Some(pending) = &self.pending {
            match pending.rx.try_recv() {
                Ok(Ok(launched)) => {
                    self.pending = None;
                    self.job = Some(launched.job);
                    self.frame_evidence = launched.frame_evidence;
                    self.pending_visual_observation = launched.visual_observation;
                }
                Ok(Err(e)) => {
                    self.cancel();
                    return Some(Err(e));
                }
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(_) => {
                    self.cancel();
                    return Some(Err("Local inference launch disconnected".into()));
                }
            }
        }
        let mut value = self.job.as_mut()?.poll()?;
        let frames = self.frame_evidence.take();
        let observation = self.pending_visual_observation.take();
        self.clear_request();
        if let Some(id) = self.warm_request.take() {
            let valid = value.get("error").is_none()
                && if self.visual {
                    value["visualReview"].is_array()
                } else {
                    value["action"].is_object()
                };
            warm_runner::finish(id, valid);
        }
        self.receipt = value["receipt"].clone();
        if let Some(e) = value["error"].as_str() {
            return Some(Err(e.into()));
        }
        if let Some(arm)=self.comparison {
            // Local host provenance. Effective server context is recorded only
            // from independently checked runtime evidence, not inferred here.
            self.receipt["coldComparison"]=json!({"arm":arm.leaf(),"model":arm.model(),
                "manifestSha256":arm.manifest(),"supervisedColdWorker":true});
        }
        if self.visual {
            if !value["visualReview"].is_array() {
                return Some(Err("Vision worker omitted critiques".into()));
            }
            self.visual_observation = observation;
            value["frameEvidence"] = frames.unwrap_or(Value::Null);
            Some(Ok(value))
        } else if !value["action"].is_object() {
            Some(Err("Qwen worker omitted structured action".into()))
        } else {
            Some(Ok(value["action"].clone()))
        }
    }
    fn cancel(&mut self) {
        self.clear_request();
        if let Some(id) = self.warm_request.take() {
            warm_runner::finish(id, false);
        }
        self.visual_observation = None;
        self.lease = None;
    }
    fn receipt(&self) -> Value {
        self.receipt.clone()
    }
}

// Actual PNG subsets retain their immutable frame/dimension/hash bindings. No resampling,
// synthesis or CPU pixel operation is performed by this transport policy.
fn select_preview_images(observation: &Value, indices: &[usize]) -> Option<Value> {
    let mut selected = observation.clone();
    for key in ["frames", "dimensions", "pngSha256", "images"] {
        let values = observation[key].as_array()?;
        selected[key] = Value::Array(
            indices
                .iter()
                .map(|index| values.get(*index).cloned())
                .collect::<Option<Vec<_>>>()?,
        );
    }
    Some(selected)
}
fn temporal_preview_indices(origin: &Value) -> Option<Vec<usize>> {
    let frames: Vec<_> = origin["frames"]
        .as_array()?
        .iter()
        .map(Value::as_i64)
        .collect::<Option<_>>()?;
    if frames.len() <= 3 {
        return Some((0..frames.len()).collect());
    }
    let count = origin["frameCount"]
        .as_i64()
        .unwrap_or(frames.iter().max()?.saturating_add(1));
    let last = count.saturating_sub(1);
    let middle = last / 2;
    let first_index = frames.iter().enumerate().min_by_key(|(_, frame)| *frame)?.0;
    let last_index = frames.iter().enumerate().max_by_key(|(_, frame)| *frame)?.0;
    let middle_index = frames
        .iter()
        .enumerate()
        .filter(|(_, frame)| **frame >= last / 3 && **frame <= 2 * (last / 3))
        .min_by_key(|(_, frame)| frame.abs_diff(middle))
        .map_or(frames.len() / 2, |(index, _)| index);
    let mut indices = vec![first_index, middle_index, last_index];
    indices.sort_by_key(|index| frames[*index]);
    indices.dedup();
    Some(indices)
}
// This bounded resource is captured from the actual GPU payload, not a model
// path or caption. The complete larger vision-role transport remains separate.
fn capture_visual_observation(
    model: &str,
    general: bool,
    payload: &Value,
    frames: &Value,
) -> Option<Value> {
    if !native_vision_model(model) || !general {
        return None;
    }
    let origin = frames.as_array()?.first()?;
    origin["sessionId"].as_u64()?;
    origin["revision"].as_u64()?;
    origin["previewId"].as_u64()?;
    let mut observation = json!({"available":true,"compositionId":origin["compositionId"],"sessionId":origin["sessionId"],"revision":origin["revision"],"previewId":origin["previewId"],"frames":origin["frames"],"dimensions":origin["dimensions"],"pngSha256":origin["pngSha256"],"images":payload["cases"][0]["images"]});
    observation = select_preview_images(&observation, &temporal_preview_indices(origin)?)?;
    let dimensions_fit = origin["dimensions"].as_array().is_some_and(|dims| {
        !dims.is_empty()
            && dims.iter().all(|d| {
                d.as_array().is_some_and(|p| {
                    p.len() == 2
                        && p.iter()
                            .all(|v| v.as_u64().is_some_and(|n| (1..=1024).contains(&n)))
                })
            })
    });
    if !dimensions_fit || serde_json::to_vec(&observation).ok()?.len() > 78 * 1024 {
        observation.as_object_mut()?.remove("images");
        observation["available"] = json!(false);
        observation["reason"] = json!("Native images exceed the bounded planner preview transport. Request reduced-resolution design.review frames using a larger divisor; no pixels are attached to this turn.");
    }
    Some(observation)
}
fn bind_visual_observation(request: &mut Value, observation: &Value) -> Result<bool, String> {
    let context: Value = serde_json::from_str(
        request["prompt"]
            .as_str()
            .ok_or("Invalid native language context")?,
    )
    .map_err(|e| e.to_string())?;
    let state = &context["executionState"];
    let same = [
        ("sessionId", "sessionId"),
        ("revision", "documentRevision"),
        ("previewId", "preparedPreviewId"),
    ]
    .iter()
    .all(|(origin, current)| {
        observation[*origin]
            .as_u64()
            .is_some_and(|value| state[*current].as_u64() == Some(value))
    });
    if !same {
        return Ok(false);
    }
    request["visualObservation"] = observation.clone();
    if serde_json::to_vec(request)
        .map_err(|e| e.to_string())?
        .len()
        > 120 * 1024
    {
        let count = observation["images"].as_array().map_or(0, Vec::len);
        if count > 2 {
            if let Some(smaller) = select_preview_images(observation, &[count / 2, count - 1]) {
                request["visualObservation"] = smaller;
                if serde_json::to_vec(request)
                    .map_err(|e| e.to_string())?
                    .len()
                    <= 120 * 1024
                {
                    return Ok(true);
                }
            }
        }
        let mut unavailable = observation.clone();
        unavailable
            .as_object_mut()
            .ok_or("Invalid native image metadata")?
            .remove("images");
        unavailable["available"] = json!(false);
        unavailable["reason"] = json!("The current language request leaves insufficient space for native image bytes. Request a smaller preview or use the actual advisory report; no pixels are attached.");
        request["visualObservation"] = unavailable;
    }
    Ok(true)
}

#[cfg(test)]
mod visual_resource_tests {
    use super::*;
    fn origin() -> Value {
        json!({"sessionId":1,"revision":3,"previewId":4,"compositionId":"comp","frames":[0,48,95],"dimensions":[[160,90],[160,90],[160,90]],"pngSha256":["a","b","c"]})
    }
    fn request() -> Value {
        json!({"prompt":json!({"executionState":{"sessionId":1,"documentRevision":3,"preparedPreviewId":4}}).to_string()})
    }
    #[test]
    fn native_pixels_are_bound_to_exact_current_origin_and_never_legacy_models() {
        let payload =
            json!({"cases":[{"images":["actual-native-a","actual-native-b","actual-native-c"]}]});
        let resource =
            capture_visual_observation(CREATIVE_MODELS[2], true, &payload, &json!([origin()]))
                .unwrap();
        assert_eq!(resource["images"], payload["cases"][0]["images"]);
        let mut r = request();
        assert!(bind_visual_observation(&mut r, &resource).unwrap());
        let mistral =
            capture_visual_observation(CREATIVE_MODELS[3], true, &payload, &json!([origin()]))
                .unwrap();
        assert_eq!(mistral, resource);
        assert!(capture_visual_observation(
            CREATIVE_MODELS[3],
            false,
            &payload,
            &json!([origin()])
        )
        .is_none());
        assert_eq!(r["visualObservation"]["previewId"], 4);
        for field in ["sessionId", "revision", "previewId"] {
            let mut stale = resource.clone();
            stale[field] = json!(99);
            let mut r = request();
            let unchanged = r.clone();
            assert!(!bind_visual_observation(&mut r, &stale).unwrap());
            assert_eq!(r, unchanged);
        }
        assert!(
            capture_visual_observation(CREATIVE_MODELS[0], true, &payload, &json!([origin()]))
                .is_none()
        );
        assert!(capture_visual_observation(
            CREATIVE_MODELS[2],
            false,
            &payload,
            &json!([origin()])
        )
        .is_none());
    }
    #[test]
    fn temporal_subsets_preserve_exact_frames_dimensions_hashes_and_pixels() {
        let mut original = origin();
        original["frames"] = json!([0, 5, 23, 48, 72, 95]);
        original["frameCount"] = json!(96);
        original["dimensions"] = json!(vec![[640, 360]; 6]);
        original["pngSha256"] = json!(["a", "b", "c", "d", "e", "f"]);
        let payload =
            json!({"cases":[{"images":["image0","image1","image2","image3","image4","image5"]}]});
        let result =
            capture_visual_observation("gemma4:26b", true, &payload, &json!([original])).unwrap();
        assert_eq!(result["frames"], json!([0, 48, 95]));
        assert_eq!(result["images"], json!(["image0", "image3", "image5"]));
        assert_eq!(result["pngSha256"], json!(["a", "d", "f"]));
        assert_eq!(result["dimensions"], json!(vec![[640, 360]; 3]));
        let invalid = json!({"cases":[{"images":["one-image-with-three-frame-provenance"]}]});
        assert!(
            capture_visual_observation("gemma4:26b", true, &invalid, &json!([origin()])).is_none()
        );
    }
    #[test]
    fn language_packet_budget_uses_two_bound_samples_before_omitting_all_pixels() {
        let payload =
            json!({"cases":[{"images":["a".repeat(20000),"b".repeat(20000),"c".repeat(20000)]}]});
        let resource =
            capture_visual_observation("gemma4:26b", true, &payload, &json!([origin()])).unwrap();
        assert_eq!(resource["available"], true);
        let mut r = request();
        r["system"] = json!("x".repeat(44 * 1024));
        let mut context: Value = serde_json::from_str(r["prompt"].as_str().unwrap()).unwrap();
        context["task"] = json!("x".repeat(24 * 1024));
        r["prompt"] = json!(context.to_string());
        assert!(bind_visual_observation(&mut r, &resource).unwrap());
        assert_eq!(r["visualObservation"]["available"], true);
        assert_eq!(r["visualObservation"]["frames"], json!([48, 95]));
        assert_eq!(
            r["visualObservation"]["images"],
            json!(["b".repeat(20000), "c".repeat(20000)])
        );
        assert!(serde_json::to_vec(&r).unwrap().len() <= 120 * 1024);
    }
    #[test]
    fn oversized_native_pixels_are_explicitly_unavailable_without_retaining_bytes() {
        let payload =
            json!({"cases":[{"images":["x".repeat(30000),"y".repeat(30000),"z".repeat(30000)]}]});
        let resource =
            capture_visual_observation(CREATIVE_MODELS[2], true, &payload, &json!([origin()]))
                .unwrap();
        assert_eq!(resource["available"], false);
        assert!(resource.get("images").is_none());
        assert!(resource["reason"]
            .as_str()
            .unwrap()
            .contains("reduced-resolution"));
        let mut r = request();
        r["system"] = json!("x".repeat(60 * 1024));
        let mut context: Value = serde_json::from_str(r["prompt"].as_str().unwrap()).unwrap();
        context["task"] = json!("x".repeat(62 * 1024));
        r["prompt"] = json!(context.to_string());
        let small = capture_visual_observation(
            CREATIVE_MODELS[2],
            true,
            &json!({"cases":[{"images":["a","b","c"]}]}),
            &json!([origin()]),
        )
        .unwrap();
        assert!(bind_visual_observation(&mut r, &small).unwrap());
        assert_eq!(r["visualObservation"]["available"], false);
        assert!(r["visualObservation"].get("images").is_none());
    }
}

#[cfg(test)]
mod transport_selection_tests {
    use super::*;
    #[test]
    fn candidate_transport_is_an_explicit_host_option_and_cannot_select_other_models() {
        let candidate = LocalQwen::new(
            PathBuf::from("/unused"),
            PathBuf::from("/unused"),
            PathBuf::from("/unused"),
        )
        .with_model("gemma4:26b")
        .unwrap();
        assert_eq!(candidate.tool_schema_mode(), ToolSchemaMode::Progressive);
        let native = candidate.with_native_tools(true).unwrap();
        assert_eq!(native.tool_schema_mode(), ToolSchemaMode::AtomicCreative);
        assert!(native.with_model("qwen2.5-coder:7b").is_err());
        let legacy = LocalQwen::new(
            PathBuf::from("/unused"),
            PathBuf::from("/unused"),
            PathBuf::from("/unused"),
        );
        assert!(legacy.with_native_tools(true).is_err());
    }
}

#[cfg(test)]
mod schema_policy_tests {
    use super::*;
    #[test]
    fn progressive_delivery_is_explicit_and_keeps_registered_provider() {
        let provider = LocalQwen::new(PathBuf::new(), PathBuf::new(), PathBuf::new())
            .with_model("qwen3.5:9b")
            .unwrap();
        assert_eq!(provider.tool_schema_mode(), ToolSchemaMode::AtomicCreative);
        let provider = provider.with_progressive_tools(true);
        assert_eq!(provider.tool_schema_mode(), ToolSchemaMode::Progressive);
        assert_eq!(provider.model, "qwen3.5:9b");
    }
}

#[cfg(test)]
mod worker_enrollment_tests {
    use super::*;

    #[test]
    fn child_error_survives_native_async_qwen_framing_and_poll() {
        for reason in [
            "AF_PROVIDER_WIRE: invalid HTTP JSON envelope",
            "AF_PROVIDER_OUTPUT: invalid JSON",
            "AF_PROVIDER_HTTP: timeout",
            "AF_ARTWORK_PROVIDER: resource_guard",
        ] {
            let receipt = serde_json::json!({"action_transport":"native-shape-batch-assets-failure-v1",
                "failurePhase":"role1","batchCalls":2,
                "assetCounters":{"scene":{"eval_count":52},"role0":{"eval_count":34}}});
            let response = serde_json::json!({"error":reason,"receipt":receipt}).to_string();
            let args = ["-c", r#"read -r line; printf '%s\n' "$1"; exit 1"#, "fake-worker", &response]
                .into_iter().map(PathBuf::from).collect::<Vec<_>>();
            let job = language::Job::spawn_with_env(Path::new("/bin/sh"), &args,
                &serde_json::json!({"synthetic":true}), &[]).unwrap();
            let (tx, rx) = mpsc::sync_channel(1);
            tx.send(Ok(Launched {job, frame_evidence: None, visual_observation: None})).unwrap();
            let mut provider = LocalQwen::new(PathBuf::new(), PathBuf::new(), PathBuf::new());
            provider.pending = Some(Pending {rx, cancel: Arc::new(AtomicBool::new(false))});
            provider.started = Some(Instant::now());
            let begin = Instant::now();
            let outcome = loop {
                if let Some(result) = provider.poll() {break result;}
                assert!(begin.elapsed() < Duration::from_secs(3));
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(outcome.unwrap_err(), reason);
            assert_eq!(provider.receipt(),receipt);
            assert_ne!(super::super::scope_transport_failure(reason), "model_transport_other");
        }
    }

    #[test]
    fn signed_app_layout_does_not_select_the_checkout_on_missing_resources() {
        let source = Path::new("/checkout");
        assert_eq!(
            worker_directory_for(
                Path::new("/demo/Studio.app/Contents/MacOS/aetherflow-studio"),
                source
            ),
            Path::new("/demo/Studio.app/Contents/Resources/generation")
        );
        assert_eq!(
            worker_directory_for(
                Path::new("/checkout/target/debug/aetherflow-studio"),
                source
            ),
            source.join("tools/generation")
        );
    }

    #[test]
    fn staged_worker_enrollment_rejects_same_size_modifications() {
        let dir =
            std::env::temp_dir().join(format!("afs-qwen-enrollment-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        for (name, bytes) in WORKER_FILES {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        assert!(verify_workers(&dir).is_ok());
        let (name, bytes) = WORKER_FILES[0];
        let mut altered = bytes.to_vec();
        altered[0] ^= 1;
        std::fs::write(dir.join(name), altered).unwrap();
        assert!(worker_layout_matches(&dir));
        assert!(verify_workers(&dir).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod isolated_comparison_lease_proof {
    //! Inert state transition proof before connecting an authorized opener.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Profile { Qwen35, Gemma12 }
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    struct Enrollment { profile:Profile, manifest:[u8;32], runtime:[u8;32], store:u64 }
    #[derive(Clone,Copy)]
    struct Lease { enrollment:Enrollment, request:u64, live:bool }
    fn elect(previous:Option<Lease>, requested:Enrollment, request:u64,
             unlocked:bool, modal_clear:bool, authorized:bool, cancelled:bool) -> Result<&'static str,&'static str> {
        if !unlocked || !modal_clear || !authorized || cancelled {return Err("admission");}
        if let Some(active)=previous {
            if request<=active.request {return Err("stale");}
            if active.live {
                if active.enrollment==requested && requested.profile==Profile::Qwen35 {return Ok("existing_qwen_lease");}
                return Err("previous_model_not_reaped");
            }
        }
        Ok(match requested.profile {Profile::Qwen35=>"cold_qwen",Profile::Gemma12=>"cold_gemma"})
    }
    #[test]
    fn gemma_comparison_refuses_concurrent_wrong_or_stale_live_lease(){
        let original=Enrollment{profile:Profile::Qwen35,manifest:[1;32],runtime:[2;32],store:1};
        let alternate=Enrollment{profile:Profile::Gemma12,manifest:[3;32],runtime:[2;32],store:2};
        let older=Lease{enrollment:original,request:10,live:true};
        assert_eq!(elect(Some(older),alternate,11,true,true,true,false),Err("previous_model_not_reaped"));
        assert_eq!(elect(Some(older),original,11,true,true,true,false),Ok("existing_qwen_lease"));
        let different_bind=Enrollment{store:2,..original};
        assert_eq!(elect(Some(older),different_bind,11,true,true,true,false),Err("previous_model_not_reaped"));
        assert_eq!(elect(Some(older),alternate,9,true,true,true,false),Err("stale"));
        let reaped=Lease{live:false,..older};
        assert_eq!(elect(Some(reaped),alternate,11,true,true,true,false),Ok("cold_gemma"));
        for (unlocked,modal,auth,cancelled) in [(false,true,true,false),(true,false,true,false),(true,true,false,false),(true,true,true,true)] {
            assert_eq!(elect(Some(reaped),alternate,11,unlocked,modal,auth,cancelled),Err("admission"));
        }
        let alternate_live=Lease{enrollment:alternate,request:11,live:true};
        assert_eq!(elect(Some(alternate_live),alternate,12,true,true,true,false),Err("previous_model_not_reaped"));
    }
}
