//! Local storyboard pilot controls. Generator subprocesses run away from the UI thread.
use super::*;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::{
    path::Path,
    process::{Command as ProcessCommand, Stdio},
    sync::atomic::AtomicBool,
    sync::atomic::AtomicU64,
    time::{SystemTime, UNIX_EPOCH},
};

const BOARD_DRAFT_EXT: &str = "org.aetherflow.storyboard.board-draft.v1";
const STORYBOARD_EXT: &str = "org.aetherflow.storyboard.v1";
const PILOT_ACTIONS: &[&str] = &["nawa_still", "nawa_tall_toe_place_sneak_v001"];
const MAX_CAPTURE: usize = 2 * 1024 * 1024;

struct Job {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<PathBuf, String>>,
    purpose: &'static str,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    prompt: String,
    destination: String,
    references: Vec<PathBuf>,
    illustrate: bool,
    previous_draft: String,
    message: String,
    completed_path: Option<PathBuf>,
    job: Option<Job>,
}

fn capture_reader<R: std::io::Read + Send + 'static>(
    mut reader: R,
    limit: usize,
) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if n >= limit {
                        kept.clear();
                        kept.extend_from_slice(&buf[n - limit..n]);
                    } else {
                        let overflow = kept.len().saturating_add(n).saturating_sub(limit);
                        if overflow > 0 {
                            kept.drain(..overflow);
                        }
                        kept.extend_from_slice(&buf[..n]);
                    }
                }
            }
        }
        let _ = tx.send(kept);
    });
    rx
}

fn terminate_process_group(child: &mut std::process::Child) {
    let group = -(child.id() as i32);
    unsafe {
        libc::kill(group, libc::SIGTERM);
    }
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        let _ = child.try_wait();
        let group_alive = unsafe { libc::kill(group, 0) == 0 };
        if !group_alive {
            let _ = child.wait();
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    unsafe {
        libc::kill(group, libc::SIGKILL);
    }
    let _ = child.wait();
}

fn run_process(
    python: PathBuf,
    script: PathBuf,
    args: Vec<String>,
    expected_name: &'static str,
    pilot_root: PathBuf,
    library_root: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
) -> Result<PathBuf, String> {
    let mut command = ProcessCommand::new(python);
    command
        .arg("-B")
        .arg(script)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(root) = library_root {
        command.env("AETHERFLOW_MODEL_LIBRARY_ROOT", root);
    } else {
        command.env_remove("AETHERFLOW_MODEL_LIBRARY_ROOT");
    }
    command.process_group(0);
    let mut child = command
        .spawn()
        .map_err(|e| format!("Could not start storyboard workflow: {e}"))?;
    let out_rx = capture_reader(
        child.stdout.take().ok_or("Missing workflow stdout")?,
        MAX_CAPTURE,
    );
    let err_rx = capture_reader(
        child.stderr.take().ok_or("Missing workflow stderr")?,
        MAX_CAPTURE,
    );
    let start = Instant::now();
    loop {
        if cancel.load(Ordering::Acquire) {
            terminate_process_group(&mut child);
            return Err("Cancelled; workflow cleanup was requested".into());
        }
        if start.elapsed() > Duration::from_secs(30 * 60) {
            terminate_process_group(&mut child);
            return Err("Storyboard workflow timed out; cleanup was requested".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let error_bytes = err_rx
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap_or_default();
                let stderr = String::from_utf8_lossy(&error_bytes);
                let output_bytes = out_rx
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap_or_default();
                let stdout = String::from_utf8_lossy(&output_bytes);
                if !status.success() {
                    let details: String = stderr.trim().chars().take(2000).collect();
                    return Err(if details.is_empty() {
                        format!("Worker exited with {status}")
                    } else {
                        details
                    });
                }
                let last_line = stdout
                    .lines()
                    .rev()
                    .find(|line| !line.trim().is_empty())
                    .ok_or_else(|| {
                        "Workflow completed without reporting a project path".to_owned()
                    })?
                    .trim();
                let reported = PathBuf::from(last_line);
                let resolved = reported
                    .canonicalize()
                    .map_err(|e| format!("Reported output is unavailable: {e}"))?;
                let root = pilot_root
                    .canonicalize()
                    .map_err(|e| format!("Nawa pilot folder is unavailable: {e}"))?;
                if !resolved.starts_with(&root)
                    || resolved.file_name().and_then(|s| s.to_str()) != Some(expected_name)
                {
                    return Err("Workflow reported a project outside the Nawa pilot folder or with an unexpected filename".into());
                }
                if !resolved.is_file() {
                    return Err("Reported workflow project is not a regular file".into());
                }
                return Ok(resolved);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => {
                terminate_process_group(&mut child);
                return Err(format!("Could not check storyboard workflow: {e}"));
            }
        }
    }
}

impl State {
    pub(super) fn is_running(&self) -> bool {
        self.job.is_some()
    }
}

impl Studio {
    fn storyboard_paths() -> Result<(PathBuf, PathBuf, PathBuf, Option<PathBuf>), String> {
        let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let library = aetherflow_headless::runtime_locations::library_root()?;
        let pilot = if let Some(root) = &library {
            let canonical = root
                .canonicalize()
                .map_err(|_| "Configured model library is unavailable; reconnect its volume")?;
            if canonical != *root || !root.is_dir() {
                return Err("Configured model library is redirected or unavailable".into());
            }
            root.join("pilots/sugi-nawa")
        } else {
            PathBuf::from("/Volumes/FrameFusion_C/AetherFlow-Local-AI/pilots/sugi-nawa")
        };
        let runtime = project.join(".tooling/generation/venv/bin/python");
        Ok((project, pilot, runtime, library))
    }

    fn default_storyboard_destination(&mut self) {
        if self.storyboard.destination.is_empty() {
            static SEQUENCE: AtomicU64 = AtomicU64::new(1);
            let (_, pilot, _, _) = match Self::storyboard_paths() {
                Ok(paths) => paths,
                Err(error) => {
                    self.storyboard.message = error;
                    return;
                }
            };
            let tick = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed);
            self.storyboard.destination = pilot
                .join(format!("Storyboard-{tick}-{seq}"))
                .display()
                .to_string();
        }
    }

    fn storyboard_start(&mut self, ctx: &egui::Context, args: Vec<String>, purpose: &'static str) {
        if self.storyboard.job.is_some() {
            return;
        }
        let (project, pilot_root, python, library_root) = match Self::storyboard_paths() {
            Ok(paths) => paths,
            Err(error) => {
                self.storyboard.message = error;
                return;
            }
        };
        if let Err(error) = std::fs::create_dir_all(&pilot_root) {
            self.storyboard.message =
                format!("Could not prepare the configured pilot folder: {error}");
            return;
        }
        if let Some(root) = &library_root {
            let Ok(root_meta) = std::fs::symlink_metadata(root) else {
                self.storyboard.message =
                    "Configured model library is unavailable; reconnect its volume".into();
                return;
            };
            let Ok(pilot_meta) = std::fs::symlink_metadata(&pilot_root) else {
                self.storyboard.message = "Could not prepare the configured pilot folder".into();
                return;
            };
            if !root_meta.is_dir()
                || root_meta.file_type().is_symlink()
                || !pilot_meta.is_dir()
                || pilot_meta.file_type().is_symlink()
                || pilot_root.canonicalize().ok().as_deref() != Some(pilot_root.as_path())
                || root_meta.dev() != pilot_meta.dev()
            {
                self.storyboard.message =
                    "Pilot output must remain on the configured model-library volume".into();
                return;
            }
        }
        if !python.is_file() {
            self.storyboard.message =
                format!("Pinned pilot Python is unavailable: {}", python.display());
            return;
        }
        let (script_name, expected_name) = match purpose {
            "plan" => ("storyboard_workflow.py", "Storyboard.afp"),
            "motion" => ("storyboard_workflow.py", "Animation.afp"),
            _ => ("storyboard_pilot.py", "Animation.afp"),
        };
        let script = project.join("tools/generation").join(script_name);
        if !script.is_file() {
            self.storyboard.message =
                format!("Storyboard workflow is not installed: {}", script.display());
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let (tx, rx) = mpsc::channel();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let result = run_process(
                python,
                script,
                args,
                expected_name,
                pilot_root,
                library_root,
                worker_cancel,
            );
            let _ = tx.send(result);
            context.request_repaint();
        });
        self.storyboard.job = Some(Job {
            cancel,
            rx,
            purpose,
        });
        self.storyboard.completed_path = None;
        self.storyboard.message = match purpose {
            "plan" => "Planning storyboard and staging references…".into(),
            "motion" => "Generating a motion draft for the selected shot…".into(),
            "animation" => "Generating selected Nawa shot; other shots will be reused…".into(),
            _ => "Generating the Nawa animation…".into(),
        };
    }

    pub(super) fn poll_storyboard(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.storyboard.job else {
            return;
        };
        ctx.request_repaint_after(Duration::from_millis(100));
        let result = match job.rx.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Storyboard worker disconnected".into()),
        };
        let job = self.storyboard.job.take().unwrap();
        match result {
            Ok(path) => {
                if job.purpose == "plan" {
                    self.storyboard.destination.clear();
                }
                self.storyboard.message = format!("{} ready: {}", job.purpose, path.display());
                self.storyboard.completed_path = Some(path);
            }
            Err(error) => self.storyboard.message = format!("{} failed: {error}", job.purpose),
        }
    }

    fn supported_nawa_shots(&self) -> Option<Vec<(String, Vec<String>)>> {
        let doc = &self.session.snapshot().document;
        let meta = doc.extensions.get(STORYBOARD_EXT)?.as_object()?;
        let comp_id = meta.get("compositionId")?.as_str()?;
        if meta.get("version")?.as_u64()? != 1
            || doc.composition().id != comp_id
            || comp_id != "storyboard"
        {
            return None;
        }
        let shots = meta.get("shots")?.as_array()?;
        if shots.is_empty()
            || shots.iter().any(|shot| {
                !shot
                    .get("action")
                    .and_then(|v| v.as_str())
                    .is_some_and(|action| PILOT_ACTIONS.contains(&action))
            })
        {
            return None;
        }
        shots
            .iter()
            .map(|shot| {
                Some((
                    shot.get("id")?.as_str()?.to_owned(),
                    shot.get("layers")?
                        .as_array()?
                        .iter()
                        .map(|value| value.as_str().map(str::to_owned))
                        .collect::<Option<Vec<_>>>()?,
                ))
            })
            .collect()
    }

    fn selected_nawa_shot(&self) -> Option<String> {
        let selection: std::collections::BTreeSet<_> = self.selected_ids().into_iter().collect();
        if selection.is_empty() {
            return None;
        }
        let matches: Vec<_> = self
            .supported_nawa_shots()?
            .into_iter()
            .filter(|(_, layers)| {
                selection
                    .iter()
                    .all(|id| layers.iter().any(|layer| layer == id))
            })
            .map(|(id, _)| id)
            .collect();
        (matches.len() == 1).then(|| matches[0].clone())
    }

    fn selected_illustrated_shot(&self) -> Option<String> {
        if self.session.dirty() || self.inspector_field_dirty || !Path::new(&self.path).is_file() {
            return None;
        }
        let doc = self.session.snapshot().document;
        let meta = doc.extensions.get(BOARD_DRAFT_EXT)?;
        if meta.get("version")?.as_u64()? != 1
            || doc.composition().id != meta.get("compositionId")?.as_str()?
        {
            return None;
        }
        let selected = self.selected_ids();
        if selected.len() != 1 {
            return None;
        }
        meta.get("shots")?.as_array()?.iter().find_map(|shot| {
            let layer = shot.get("layerId")?.as_str()?;
            if !selected.contains(layer) || shot.get("placeholder")?.as_bool()? {
                return None;
            }
            Some(shot.get("id")?.as_str()?.to_owned())
        })
    }

    fn can_animate_nawa(&self) -> bool {
        self.supported_nawa_shots().is_some()
            && !self.session.dirty()
            && !self.inspector_field_dirty
            && Path::new(&self.path).is_file()
    }

    pub(super) fn storyboard_ui(&mut self, ctx: &egui::Context) {
        if !self.storyboard.open {
            return;
        }
        self.default_storyboard_destination();
        let mut open = true;
        egui::Window::new("Storyboard Pilot").open(&mut open).default_width(540.0).show(ctx, |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.storyboard.prompt).desired_rows(4).hint_text("Describe the shots you want to storyboard"));
            ui.horizontal(|ui| {
                ui.label("PNG references (up to 2)");
                if self.storyboard.references.len() < 2 && ui.button("Add PNG…").clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("PNG image", &["png"]).pick_file() {
                        self.storyboard.references.push(path);
                    }
                }
                for index in (0..self.storyboard.references.len()).rev() {
                    ui.small(self.storyboard.references[index].file_name().unwrap_or_default().to_string_lossy());
                    if ui.small_button("×").clicked() { self.storyboard.references.remove(index); }
                }
            });
            ui.checkbox(&mut self.storyboard.illustrate, "Illustrate panels with FLUX.2");
            let running = self.storyboard.job.is_some();
            let selected_shot = self.selected_nawa_shot();
            ui.horizontal(|ui| {
                if ui.add_enabled(!running && !self.storyboard.prompt.trim().is_empty(), egui::Button::new("Plan storyboard")).clicked() {
                    let mut args = vec!["plan".into(), self.storyboard.destination.clone(), "--prompt".into(), self.storyboard.prompt.clone()];
                    for reference in &self.storyboard.references {
                        args.push("--reference".into()); args.push(reference.display().to_string());
                    }
                    if self.storyboard.illustrate { args.push("--illustrate".into()); }
                    self.storyboard_start(ctx, args, "plan");
                }
                let clean = self.can_animate_nawa();
                let previous = !self.storyboard.previous_draft.trim().is_empty() && Path::new(&self.storyboard.previous_draft).is_dir();
                if clean {
                    if ui.add_enabled(!running && selected_shot.is_some() && previous, egui::Button::new("Animate selected shot")).clicked() {
                        let mut args = vec!["animate".into(), self.path.clone(), "--shot".into(), selected_shot.clone().unwrap()];
                        args.extend(["--previous".into(), self.storyboard.previous_draft.clone()]);
                        self.storyboard_start(ctx, args, "animation");
                    }
                    if ui.add_enabled(!running, egui::Button::new("Animate all shots")).clicked() {
                        self.storyboard_start(ctx, vec!["animate".into(), self.path.clone()], "all-shots");
                    }
                }
                if let Some(shot) = self.selected_illustrated_shot() {
                    if ui.add_enabled(!running, egui::Button::new("Animate selected shot")).clicked() {
                        self.storyboard_start(ctx, vec!["animate".into(), self.path.clone(), "--shot".into(), shot], "motion");
                    }
                }
                if running && ui.button("Cancel").clicked() {
                    if let Some(job) = &self.storyboard.job { job.cancel.store(true, Ordering::Release); }
                }
            });
            if self.can_animate_nawa() {
                ui.horizontal(|ui| {
                    ui.label("Previous draft");
                    ui.text_edit_singleline(&mut self.storyboard.previous_draft);
                    if ui.button("Choose…##previous_storyboard_draft").clicked() {
                        if let Some(path) = rfd::FileDialog::new().set_title("Choose a prior Nawa draft folder").pick_folder() {
                            self.storyboard.previous_draft = path.to_string_lossy().into();
                        }
                    }
                });
                if selected_shot.is_none() { ui.small("Select only layer(s) from one shot to enable selected-shot rendering."); }
            } else if !running && self.selected_illustrated_shot().is_none() {
                ui.small("Save the storyboard and select an illustrated panel to draft motion. Up to 33 frames.");
            }
            ui.label(&self.storyboard.message);
            if let Some(path) = self.storyboard.completed_path.clone() {
                if ui.button("Open result in AetherFlow…").clicked() {
                    self.action(Action::Open(path), ctx);
                }
            }
        });
        self.storyboard.open = open;
    }
}
