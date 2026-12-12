//! SDK-first, explicit application update controls. Model installers are separate.
use super::*;
use aetherflow_headless::software_update::{ExitGuards, Snapshot, SoftwareUpdater, UpdateState};
use std::ffi::OsString;

// Keep the earlier manual/Sparkle contract regressions without starting a second
// production checker or retaining its release-selection rules in the product.
#[cfg(test)]
#[allow(dead_code)]
#[path = "release_updates_legacy.rs"]
mod legacy;

#[derive(Default)]
pub struct SoftwareUpdateUi {
    controller: Option<SoftwareUpdater>,
    pub open: bool,
    last_notice: Option<String>,
    message: Option<String>,
    discard_approval: Option<(u64, u64)>,
}
impl SoftwareUpdateUi {
    fn ensure(&mut self, ctx: &egui::Context) {
        if self.controller.is_none() {
            let context = ctx.clone();
            self.controller = Some(SoftwareUpdater::new(Arc::new(move || {
                context.request_repaint()
            })));
        }
    }
    fn snapshot(&self) -> Snapshot {
        self.controller
            .as_ref()
            .map(SoftwareUpdater::snapshot)
            .unwrap_or_else(|| Snapshot {
                state: UpdateState::Idle,
                current_version: APP_VERSION.into(),
                available_version: None,
                progress_percent: 0,
                detail: String::new(),
                release_url: aetherflow_headless::software_update::RELEASE_URL.into(),
                requires_bootstrap: false,
            })
    }
    fn approve_discard(&mut self, session: u64, revision: u64) {
        self.discard_approval = Some((session, revision));
    }
    fn take_discard(&mut self, session: u64, revision: u64) -> bool {
        self.discard_approval.take() == Some((session, revision))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UpdateChoice {
    Check,
    Download,
    Install,
    ViewRelease,
    Later,
    Skip,
}

fn update_controls(
    ui: &mut egui::Ui,
    snapshot: &Snapshot,
    install_block: Option<&str>,
) -> Option<UpdateChoice> {
    ui.heading("AetherFlow updates");
    ui.label(format!("Installed version: {}", snapshot.current_version));
    if let Some(version) = &snapshot.available_version {
        ui.strong(format!("Available version: {version}"));
    }
    if !snapshot.detail.is_empty() {
        ui.label(&snapshot.detail);
    }
    let mut choice = None;
    match snapshot.state {
        UpdateState::Checking => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking for updates…");
            });
        }
        UpdateState::Downloading => {
            ui.add(
                egui::ProgressBar::new(f32::from(snapshot.progress_percent) / 100.)
                    .show_percentage(),
            );
            ui.small("Downloading and verifying. Installation starts only after you choose Install and restart.");
        }
        UpdateState::Available
            if !snapshot.requires_bootstrap && ui.button("Download update").clicked() =>
        {
            choice = Some(UpdateChoice::Download);
        }
        UpdateState::ReadyToRestart if !snapshot.requires_bootstrap => {
            ui.small("Models and preferences stay in their existing folders. Unsaved project changes are handled before closing.");
            if ui
                .add_enabled(
                    install_block.is_none(),
                    egui::Button::new("Install and restart"),
                )
                .clicked()
            {
                choice = Some(UpdateChoice::Install);
            }
            if let Some(reason) = install_block {
                ui.weak(reason);
            }
        }
        UpdateState::WaitingForExit => {
            ui.label("Closing AetherFlow to install and reopen…");
        }
        _ => {}
    }
    if snapshot.requires_bootstrap {
        ui.label("This copy needs a one-time installation of the update-enabled package from GitHub Releases. Existing portable ZIP copies keep the manual download workflow.");
    }
    if !matches!(
        snapshot.state,
        UpdateState::Checking
            | UpdateState::Downloading
            | UpdateState::WaitingForExit
            | UpdateState::ReadyToRestart
    ) && ui.button("Check for updates").clicked()
    {
        choice = Some(UpdateChoice::Check);
    }
    if snapshot.state != UpdateState::WaitingForExit {
        ui.horizontal_wrapped(|ui| {
            if ui.button("View releases").clicked() {
                choice = Some(UpdateChoice::ViewRelease);
            }
            if ui.button("Later").clicked() {
                choice = Some(UpdateChoice::Later);
            }
            if snapshot.state == UpdateState::Available && ui.button("Skip this version").clicked()
            {
                choice = Some(UpdateChoice::Skip);
            }
        });
    }
    choice
}

impl Studio {
    pub(super) fn initialize_software_updates(&mut self, ctx: &egui::Context) {
        self.software_updates.ensure(ctx);
        if self.ux.prefs.check_updates_on_launch {
            self.check_software_updates(ctx, false);
        }
    }
    pub(super) fn check_software_updates(&mut self, ctx: &egui::Context, show: bool) {
        self.software_updates.ensure(ctx);
        self.software_updates.open |= show;
        let state = self.software_updates.snapshot().state;
        if matches!(
            state,
            UpdateState::Checking
                | UpdateState::Downloading
                | UpdateState::ReadyToRestart
                | UpdateState::WaitingForExit
        ) {
            return;
        }
        self.software_updates.message = self
            .software_updates
            .controller
            .as_mut()
            .and_then(|controller| controller.check_async().err());
    }
    fn update_project_jobs_active(&self) -> bool {
        let active = self.export_job.is_some()
            || self.alpha.queue_running
            || self.particle_bake_job.is_some()
            || self.roto.is_running()
            || self.scripts.is_running()
            || self.tracking.is_running()
            || self.authoring.nodes.workflows.generation.is_running()
            || aetherflow_headless::language::caption_jobs_active();
        #[cfg(target_os = "macos")]
        let active = active || self.storyboard.is_running();
        active
    }
    fn update_install_block(&self) -> Option<&'static str> {
        if self.update_project_jobs_active() {
            Some("Finish or cancel active project/model jobs before installing.")
        } else if self.dialog_open() {
            Some("Close other dialogs before installing.")
        } else {
            None
        }
    }
    pub(super) fn software_updates_window(&mut self, ctx: &egui::Context) {
        let snapshot = self.software_updates.snapshot();
        if snapshot.state == UpdateState::Available
            && !self.dialog_open()
            && snapshot.available_version != self.software_updates.last_notice
            && snapshot.available_version != self.ux.prefs.skipped_update_version
        {
            self.software_updates.open = true;
            self.software_updates.last_notice = snapshot.available_version.clone();
        }
        if !self.software_updates.open {
            return;
        }
        let mut open = true;
        let block = self.update_install_block();
        let mut choice = None;
        egui::Window::new("AetherFlow updates")
            .open(&mut open)
            .default_width(460.)
            .resizable(true)
            .show(ctx, |ui| {
                choice = update_controls(ui, &snapshot, block);
                if let Some(message) = &self.software_updates.message {
                    ui.colored_label(theme::WARNING, message);
                }
            });
        self.software_updates.open = open;
        match choice {
            Some(UpdateChoice::Check) => self.check_software_updates(ctx, true),
            Some(UpdateChoice::Download) => {
                self.software_updates.message = self
                    .software_updates
                    .controller
                    .as_mut()
                    .and_then(|controller| controller.download_async().err());
            }
            Some(UpdateChoice::Install) if self.update_install_block().is_none() => {
                self.action(Action::InstallUpdate, ctx);
            }
            Some(UpdateChoice::Install) => {}
            Some(UpdateChoice::ViewRelease) => {
                ctx.open_url(egui::OpenUrl::new_tab(&snapshot.release_url))
            }
            Some(UpdateChoice::Later) => self.software_updates.open = false,
            Some(UpdateChoice::Skip) => {
                self.ux.prefs.skipped_update_version = snapshot.available_version;
                self.software_updates.open = false;
                self.save_preferences();
            }
            None => {}
        }
    }
    pub(super) fn perform_install_update(&mut self, ctx: &egui::Context) {
        let mut controller = self.software_updates.controller.take();
        self.perform_install_update_with(ctx, |guards, args| {
            controller
                .as_mut()
                .ok_or_else(|| "Update checker unavailable".to_string())?
                .arm_install_after_exit(guards, args)
        });
        self.software_updates.controller = controller;
    }
    fn perform_install_update_with(
        &mut self,
        ctx: &egui::Context,
        mut arm: impl FnMut(ExitGuards, Vec<OsString>) -> Result<(), String>,
    ) {
        let discard = self
            .software_updates
            .take_discard(self.session.session_id(), self.session.revision());
        let guards = ExitGuards {
            unsaved_changes: self.session.dirty() && !discard,
            active_jobs: self.update_project_jobs_active(),
        };
        if guards.unsaved_changes || guards.active_jobs || self.dialog_open() {
            self.software_updates.message = Some(
                if guards.unsaved_changes {
                    "Save or explicitly discard project changes before installing."
                } else if guards.active_jobs {
                    "Finish active project/model jobs before installing."
                } else {
                    "Close other dialogs before installing."
                }
                .into(),
            );
            return;
        }
        let path = PathBuf::from(&self.path);
        let args = if path.is_file() {
            vec![path.into_os_string()]
        } else {
            vec![]
        };
        match arm(guards, args) {
            Ok(()) => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(error) => {
                self.software_updates.message = Some(error);
                self.software_updates.open = true;
            }
        }
    }
    pub(super) fn pending_action_ui(&mut self, ctx: &egui::Context) {
        self.pending_action_ui_with(ctx, Self::perform);
    }
    fn pending_action_ui_with(
        &mut self,
        ctx: &egui::Context,
        mut perform: impl FnMut(&mut Self, Action, &egui::Context),
    ) {
        if let Some(action) = self.pending.clone() {
            egui::Modal::new(egui::Id::new("Unsaved changes")).show(ctx, |ui| {
                ui.heading("Unsaved changes");
                ui.label("Save this composition before continuing?");
                ui.horizontal(|ui| {
                    if ui.button("Save and continue").clicked() && self.save(false) {
                        self.pending = None;
                        perform(self, action.clone(), ctx);
                    }
                    if ui.button("Discard changes").clicked() {
                        self.pending = None;
                        if matches!(action, Action::InstallUpdate) {
                            self.software_updates.approve_discard(
                                self.session.session_id(),
                                self.session.revision(),
                            );
                        }
                        perform(self, action.clone(), ctx);
                    }
                    if ui.button("Cancel").clicked() {
                        self.pending = None;
                        self.software_updates.discard_approval = None;
                    }
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot(state: UpdateState) -> Snapshot {
        Snapshot {
            state,
            current_version: "1.02.36".into(),
            available_version: Some("1.02.37".into()),
            progress_percent: 42,
            detail: String::new(),
            release_url: "https://github.com/danrac/AetherFlow-Standalone/releases".into(),
            requires_bootstrap: false,
        }
    }
    fn frame(
        ctx: &egui::Context,
        snapshot: &Snapshot,
        block: Option<&str>,
        events: Vec<egui::Event>,
    ) -> (Option<UpdateChoice>, Vec<(String, egui::Pos2)>) {
        let mut choice = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640., 500.),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default()
                    .show(root, |ui| choice = update_controls(ui, snapshot, block));
            },
        );
        let labels = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().into(),
                    text.pos + text.galley.rect.center().to_vec2(),
                )),
                _ => None,
            })
            .collect();
        output.textures_delta.clear();
        (choice, labels)
    }
    fn click(
        ctx: &egui::Context,
        snapshot: &Snapshot,
        block: Option<&str>,
        label: &str,
    ) -> Option<UpdateChoice> {
        let (_, labels) = frame(ctx, snapshot, block, vec![]);
        let pos = labels
            .iter()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("missing button {label}"))
            .1;
        frame(
            ctx,
            snapshot,
            block,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        frame(
            ctx,
            snapshot,
            block,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        )
        .0
    }
    #[test]
    fn update_buttons_require_explicit_click_and_respect_install_guards() {
        let ctx = egui::Context::default();
        let available = snapshot(UpdateState::Available);
        assert_eq!(frame(&ctx, &available, None, vec![]).0, None);
        assert_eq!(
            click(&ctx, &available, None, "Download update"),
            Some(UpdateChoice::Download)
        );
        let ready = snapshot(UpdateState::ReadyToRestart);
        assert_eq!(
            click(
                &ctx,
                &ready,
                Some("Active project job"),
                "Install and restart"
            ),
            None
        );
        assert_eq!(
            click(&ctx, &ready, None, "Install and restart"),
            Some(UpdateChoice::Install)
        );
        let mut legacy = available;
        legacy.requires_bootstrap = true;
        let (_, labels) = frame(&ctx, &legacy, None, vec![]);
        assert!(!labels
            .iter()
            .any(|(label, _)| label == "Download update" || label == "Install and restart"));
        assert_eq!(
            click(&ctx, &legacy, None, "View releases"),
            Some(UpdateChoice::ViewRelease)
        );
        let (_, downloading) = frame(&ctx, &snapshot(UpdateState::Downloading), None, vec![]);
        assert!(!downloading
            .iter()
            .any(|(label, _)| label == "Install and restart" || label == "Cancel download"));
    }
    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        Studio::from_parts(tx, rx, std::env::temp_dir())
    }
    #[test]
    fn install_rechecks_dirty_jobs_and_dialogs_before_arming() {
        let ctx = egui::Context::default();
        let mut studio = studio();
        assert!(studio.session.dirty());
        let mut calls = 0;
        studio.perform_install_update_with(&ctx, |_, _| {
            calls += 1;
            Ok(())
        });
        assert_eq!(calls, 0);
        assert!(!studio.allow_close);
        studio
            .software_updates
            .approve_discard(studio.session.session_id(), studio.session.revision());
        studio.perform_install_update_with(&ctx, |guards, _| {
            assert!(!guards.unsaved_changes);
            calls += 1;
            Err("test refusal".into())
        });
        assert_eq!(calls, 1);
        assert!(studio.session.dirty());
        assert!(!studio.allow_close);
        // Explicit discard cannot be replayed after an unsuccessful arm.
        studio.perform_install_update_with(&ctx, |_, _| {
            calls += 1;
            Ok(())
        });
        assert_eq!(calls, 1);
        studio.session.saved(&studio.session.snapshot());
        studio.alpha.queue_running = true;
        studio.perform_install_update_with(&ctx, |_, _| {
            calls += 1;
            Ok(())
        });
        assert_eq!(calls, 1);
        studio.alpha.queue_running = false;
        studio.show_splash = true;
        studio.perform_install_update_with(&ctx, |_, _| {
            calls += 1;
            Ok(())
        });
        assert_eq!(calls, 1);
        studio.show_splash = false;
        studio.perform_install_update_with(&ctx, |guards, args| {
            assert!(!guards.unsaved_changes && !guards.active_jobs);
            assert!(args.is_empty());
            calls += 1;
            Ok(())
        });
        assert_eq!(calls, 2);
        assert!(studio.allow_close);
    }
    #[test]
    fn discard_approval_is_bound_to_one_session_revision() {
        let mut ui = SoftwareUpdateUi::default();
        ui.approve_discard(7, 3);
        assert!(!ui.take_discard(7, 4));
        ui.approve_discard(7, 3);
        assert!(!ui.take_discard(8, 3));
        ui.approve_discard(7, 3);
        assert!(ui.take_discard(7, 3));
        assert!(!ui.take_discard(7, 3));
    }
    #[test]
    fn actual_unsaved_prompt_cancel_and_discard_gate_update_arming() {
        for button in ["Cancel", "Discard changes", "Save and continue"] {
            let ctx = egui::Context::default();
            let mut studio = studio();
            let directory = std::env::temp_dir().join(format!(
                "aetherflow-update-prompt-{}-{}",
                std::process::id(),
                button.replace(' ', "-")
            ));
            if button == "Save and continue" {
                std::fs::create_dir_all(&directory).unwrap();
                let path = directory.join("saved.afp");
                studio.path = path.display().to_string();
                studio.target =
                    Some((studio.path.clone(), storage::SaveTarget::new(path).unwrap()));
            }
            studio.action(Action::InstallUpdate, &ctx);
            assert!(matches!(studio.pending, Some(Action::InstallUpdate)));
            let mut armed = 0;
            let mut draw = |events| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(800., 600.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |_root| {
                        studio.pending_action_ui_with(&ctx, |studio, action, ctx| {
                            assert!(matches!(action, Action::InstallUpdate));
                            studio.perform_install_update_with(ctx, |guards, _| {
                                assert!(!guards.unsaved_changes && !guards.active_jobs);
                                armed += 1;
                                Ok(())
                            });
                        })
                    },
                );
                output.textures_delta.clear();
                output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == button => {
                        Some(text.pos + text.galley.rect.center().to_vec2())
                    }
                    _ => None,
                })
            };
            draw(vec![]);
            let pos = draw(vec![]).expect("actual unsaved prompt button");
            draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ]);
            draw(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }]);
            assert!(studio.pending.is_none());
            assert_eq!(armed, usize::from(button != "Cancel"));
            assert_eq!(studio.allow_close, button != "Cancel");
            assert_eq!(studio.session.dirty(), button != "Save and continue");
            if button == "Save and continue" {
                assert!(PathBuf::from(&studio.path).is_file());
                drop(studio);
                std::fs::remove_dir_all(directory).unwrap();
            }
        }
    }
}
