use super::*;
use aetherflow_headless::{capabilities, scripting};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
struct Job {
    origin: aetherflow_headless::session::Snapshot,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<aetherflow_headless::Result<scripting::Proposal>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
#[derive(Default)]
pub struct State {
    pub open: bool,
    path: String,
    job: Option<Job>,
    pending: Option<(capabilities::PreparedEdit, String)>,
    message: String,
    details: String,
}
impl Studio {
    fn start_script(&mut self, ctx: &egui::Context) {
        if self.scripts.job.is_some() || !self.flush_fields() {
            return;
        }
        self.scripts.pending = None;
        self.save_preferences();
        let origin = self.session.snapshot();
        let input = serde_json::to_vec(&serde_json::json!({
            "version":1,"revision":origin.revision,"document":origin.document,
            "selection":{"layers":self.selected_ids(),"projectItem":self.project_selection},
            "compositionId":origin.document.composition().id,"frame":self.frame,
            "capabilities":capabilities::registry()
        }))
        .unwrap();
        let python = PathBuf::from(self.ux.prefs.python_executable.trim());
        let script = PathBuf::from(&self.scripts.path);
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let (tx, rx) = mpsc::channel();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let result = scripting::run(
                &python,
                &script,
                input,
                worker_cancel,
                Duration::from_secs(60),
            );
            let _ = tx.send(result);
            context.request_repaint();
        });
        self.scripts.job = Some(Job { origin, cancel, rx });
        self.scripts.message =
            "Running · project edits remain available; changes invalidate this result".into();
    }
    pub(super) fn poll_script(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.scripts.job else {
            return;
        };
        ctx.request_repaint_after(Duration::from_millis(100));
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(aetherflow_headless::error(
                "SCRIPT_PROCESS",
                "script",
                "Worker disconnected",
            )),
        };
        let job = self.scripts.job.take().unwrap();
        if job.cancel.load(Ordering::Relaxed) {
            self.scripts.message = "Cancelled · no document changes".into();
            return;
        }
        match result.and_then(|proposal| {
            self.scripts.details = serde_json::to_string_pretty(&proposal.commands).unwrap();
            scripting::prepare(&self.session, &job.origin, &proposal)
                .map(|edit| (edit, proposal.label))
        }) {
            Ok((edit, label)) => {
                let summary = edit.summary();
                self.scripts.message = format!(
                    "{} · {} commands · {} changed layers · {} removed layers",
                    label,
                    summary["commands"],
                    summary["changedLayers"].as_array().map_or(0, Vec::len),
                    summary["removedLayers"].as_array().map_or(0, Vec::len)
                );
                self.scripts.pending = Some((edit, label));
            }
            Err(e) => self.scripts.message = e.to_string(),
        }
    }
    fn apply_script(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let Some((edit, label)) = self.scripts.pending.take() else {
            return;
        };
        match capabilities::commit_named(&mut self.session, edit, &label) {
            Ok(_) => {
                self.ensure_selection();
                self.sync_pen();
                self.fields_for = None;
                self.playing = false;
                self.frame = self
                    .frame
                    .min(editor::timeline_frames(&self.session.snapshot().document).unwrap() - 1);
                self.edit_started = Some(Instant::now());
                self.scripts.message = format!("Applied: {label} · one undo action");
                self.status = self.scripts.message.clone();
            }
            Err(e) => self.scripts.message = e.to_string(),
        }
    }
    pub(super) fn scripts_ui(&mut self, ctx: &egui::Context) {
        if !self.scripts.open {
            return;
        }
        let mut open = true;
        egui::Window::new("Scripts").open(&mut open).default_width(480.).show(ctx, |ui| {
            if ui.button("Agent Manager…").clicked() { self.agent_manager.open = true; }
            if ui.button("External Assistants…").clicked() { self.open_external_assistant_settings(); }
            ui.label("Run trusted Python against the open project");
            ui.small("Python can access files and the network. External side effects cannot be undone. Project files never run scripts automatically.");
            ui.horizontal(|ui| {
                ui.label("Python");
                ui.text_edit_singleline(&mut self.ux.prefs.python_executable);
                if ui.button("Choose…").clicked() {
                    if let Some(path) = rfd::FileDialog::new().set_title("Choose Python executable").pick_file() {
                        self.ux.prefs.python_executable = path.to_string_lossy().into();
                        self.save_preferences();
                    }
                }
            });
            if ui.button("Choose Script…").clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("Python", &["py"]).pick_file() {
                    self.scripts.path = path.to_string_lossy().into();
                    self.scripts.pending = None;
                }
            }
            ui.small(&self.scripts.path);
            ui.horizontal(|ui| {
                if ui.add_enabled(self.scripts.job.is_none() && !self.scripts.path.is_empty(), egui::Button::new("Run & Preview")).clicked() { self.start_script(ctx); }
                if ui.add_enabled(self.scripts.job.is_some(), egui::Button::new("Stop")).clicked() {
                    if let Some(job) = &self.scripts.job { job.cancel.store(true, Ordering::Relaxed); }
                }
                if ui.add_enabled(self.scripts.pending.is_some(), egui::Button::new("Apply Edit")).clicked() { self.apply_script(); }
                if ui.add_enabled(self.scripts.pending.is_some(), egui::Button::new("Discard")).clicked() { self.scripts.pending = None; self.scripts.message = "Discarded · no document changes".into(); }
            });
            ui.label(&self.scripts.message);
            if let Some((edit, _)) = &self.scripts.pending {
                ui.collapsing("Edit details", |ui| { ui.label(serde_json::to_string_pretty(&edit.summary()).unwrap());
                    egui::ScrollArea::vertical().max_height(220.).show(ui, |ui| { ui.monospace(&self.scripts.details); }); });
            }
            ui.small("60-second limit · standard Python 3 required · no packages installed by AetherFlow");
        });
        self.scripts.open = open;
        if !open {
            if let Some(job) = &self.scripts.job {
                job.cancel.store(true, Ordering::Relaxed);
            }
            self.scripts.pending = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn script_commits_to_open_editor_and_stale_preview_is_rejected() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        s.dispatch("scripts", &ctx);
        assert!(s.scripts.open);
        let before = s.session.snapshot();
        let id = before.document.composition().layers[0].id.clone();
        let proposal = scripting::Proposal {
            version: 1,
            label: "Script rename".into(),
            commands: vec![Command::Name {
                layer: id.clone(),
                value: "Live editor".into(),
            }],
        };
        let edit = scripting::prepare(&s.session, &before, &proposal).unwrap();
        s.scripts.pending = Some((edit, proposal.label.clone()));
        s.apply_script();
        assert_eq!(
            s.session.snapshot().document.composition().layers[0].name,
            "Live editor"
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before.document);
        let edit = scripting::prepare(&s.session, &s.session.snapshot(), &proposal).unwrap();
        s.scripts.pending = Some((edit, proposal.label));
        s.session
            .apply(
                s.session.revision(),
                &[Command::Name {
                    layer: id,
                    value: "Newer edit".into(),
                }],
            )
            .unwrap();
        s.apply_script();
        assert!(s.scripts.message.contains("REVISION_CONFLICT"));
        assert_eq!(
            s.session.snapshot().document.composition().layers[0].name,
            "Newer edit"
        );
    }
}
