use super::*;
type CheckpointResult = (
    u64,
    u64,
    Result<aetherflow_headless::recovery::CheckpointStatus, String>,
);
#[cfg(test)]
type TestWorkerGate = std::sync::Arc<(std::sync::Mutex<(bool, bool)>, std::sync::Condvar)>;

#[derive(Default)]
pub struct State {
    pub enabled: bool,
    last: Option<Instant>,
    identity: Option<(u64, String)>,
    written: Option<(u64, u64)>,
    sequence: u64,
    job: Option<mpsc::Receiver<CheckpointResult>>,
    pub(super) device_loss_target: Option<(u64, u64)>,
    pub(super) device_loss_attempted: Option<(u64, u64)>,
    pub(super) device_loss_acknowledged: Option<(u64, u64)>,
    pub device_loss_message: Option<String>,
    pub message: String,
    #[cfg(test)]
    test_root: Option<std::path::PathBuf>,
    #[cfg(test)]
    test_worker_gate: Option<TestWorkerGate>,
}
impl State {
    pub(super) fn request_device_loss_checkpoint(
        &mut self,
        snapshot: &aetherflow_headless::session::Snapshot,
        automatic_recovery: bool,
        dirty: bool,
    ) {
        if !automatic_recovery {
            self.device_loss_target = None;
            self.device_loss_attempted = None;
            self.device_loss_acknowledged = None;
            self.device_loss_message = Some(
                "Automatic recovery is disabled; no recovery copy was written. Save the project before closing.".into(),
            );
            return;
        }
        if !dirty {
            self.device_loss_target = None;
            self.device_loss_attempted = None;
            self.device_loss_acknowledged = None;
            self.device_loss_message = Some(
                "There were no unsaved edits at the time of device loss; the saved project remains available.".into(),
            );
            return;
        }
        let identity = (snapshot.session_id, snapshot.revision);
        let prior_acknowledgment = self
            .device_loss_acknowledged
            .filter(|(session, _)| *session == identity.0);
        self.device_loss_attempted = None;
        if self.written == Some(identity) {
            self.device_loss_target = None;
            self.device_loss_acknowledged = Some(identity);
            self.device_loss_message = Some(format!(
                "Recovery checkpoint already exists for revision {}.",
                identity.1
            ));
        } else {
            self.device_loss_target = Some(identity);
            self.device_loss_acknowledged = prior_acknowledgment;
            self.device_loss_message = Some(format!(
                "Saving a device-loss recovery checkpoint for revision {}…",
                identity.1
            ));
        }
    }

    pub(super) fn retry_device_loss_checkpoint(&mut self) {
        self.device_loss_attempted = None;
        if let Some((_, revision)) = self.device_loss_target {
            self.device_loss_message = Some(format!(
                "Retrying recovery checkpoint for revision {revision}…"
            ));
        }
    }

    pub(super) fn device_loss_notice(
        &self,
        current: (u64, u64),
        dirty: bool,
        automatic_recovery: bool,
    ) -> Option<String> {
        if !automatic_recovery {
            return Some("Automatic recovery is disabled. Save the project before closing.".into());
        }
        if !dirty {
            return Some("The current project has no unsaved edits.".into());
        }
        if self.device_loss_acknowledged == Some(current) || self.written == Some(current) {
            return Some(format!(
                "The current revision {} has a recovery checkpoint.",
                current.1
            ));
        }
        if let Some((session, acknowledged)) = self.device_loss_acknowledged {
            if session == current.0 && acknowledged != current.1 {
                return Some(format!(
                    "Revision {acknowledged} is checkpointed; current revision {} is not yet checkpointed.",
                    current.1
                ));
            }
        }
        if self.device_loss_target != Some(current) {
            return Some(format!(
                "Current revision {} has no acknowledged recovery checkpoint yet.",
                current.1
            ));
        }
        self.device_loss_message.clone()
    }

    fn record_checkpoint_completion(
        &mut self,
        completed: (u64, u64),
        current: (u64, u64),
        result: &Result<aetherflow_headless::recovery::CheckpointStatus, String>,
    ) {
        if result.is_ok() {
            self.written = Some(completed);
        }
        self.record_device_loss_completion(completed, current, result);
    }

    fn record_device_loss_completion(
        &mut self,
        completed: (u64, u64),
        current: (u64, u64),
        result: &Result<aetherflow_headless::recovery::CheckpointStatus, String>,
    ) {
        if self.device_loss_target != Some(completed) {
            return;
        }
        match result {
            Ok(status) if current == completed => {
                self.device_loss_acknowledged = Some(completed);
                self.device_loss_target = None;
                self.device_loss_attempted = None;
                self.device_loss_message = Some(format!(
                    "Recovery checkpoint acknowledged for revision {} at {}.",
                    completed.1,
                    status.path.display()
                ));
            }
            Ok(_) => {
                self.device_loss_target = Some(current);
                self.device_loss_attempted = None;
                self.device_loss_message = Some(format!(
                    "A newer revision {} exists; saving that revision before closing.",
                    current.1
                ));
            }
            Err(error) => {
                self.device_loss_attempted = Some(completed);
                self.device_loss_message = Some(format!(
                    "Could not checkpoint revision {}: {error}. The current project remains open.",
                    completed.1
                ));
            }
        }
    }
}

impl Studio {
    pub(super) fn poll_recovery(&mut self, ctx: &egui::Context) {
        if !self.recovery.enabled || !self.ux.prefs.automatic_recovery {
            return;
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        if let Some(rx) = &self.recovery.job {
            match rx.try_recv() {
                Ok((session, revision, result)) => {
                    self.recovery.job = None;
                    if session != self.session.snapshot().session_id {
                        return;
                    }
                    match result {
                        Ok(status) => {
                            let result = Ok(status.clone());
                            let current = self.session.snapshot();
                            self.recovery.record_checkpoint_completion(
                                (session, revision),
                                (current.session_id, current.revision),
                                &result,
                            );
                            self.recovery.message = if status.unavailable_bakes == 0 {
                                "Recovery checkpoint saved".into()
                            } else {
                                let message = format!(
                                    "Recovery checkpoint saved · {} particle bake reference(s) unavailable",
                                    status.unavailable_bakes
                                );
                                self.status = format!("Recovery: {message}");
                                message
                            };
                        }
                        Err(e) => {
                            let result = Err(e.clone());
                            let current = self.session.snapshot();
                            self.recovery.record_checkpoint_completion(
                                (session, revision),
                                (current.session_id, current.revision),
                                &result,
                            );
                            self.recovery.message = e.clone();
                            self.status = format!("Recovery: {e}");
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.recovery.job = None;
                    self.recovery.message = "Recovery worker stopped".into();
                    if let Some((_, revision)) = self.recovery.device_loss_target {
                        self.recovery.device_loss_attempted =
                            Some((self.session.session_id(), revision));
                        self.recovery.device_loss_message = Some(
                            "Recovery worker stopped before acknowledging the checkpoint; the current project remains open.".into(),
                        );
                    }
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if self.recovery.device_loss_target.is_some() {
            let snapshot = self.session.snapshot();
            let identity = (snapshot.session_id, snapshot.revision);
            if self.recovery.device_loss_target != Some(identity) {
                self.recovery.device_loss_target = Some(identity);
                self.recovery.device_loss_attempted = None;
                self.recovery.device_loss_message = Some(format!(
                    "Project revision changed; saving current revision {} before closing.",
                    identity.1
                ));
            }
            if self.recovery.device_loss_acknowledged == Some(identity) {
                self.recovery.device_loss_target = None;
                self.recovery.device_loss_message = Some(format!(
                    "Recovery checkpoint acknowledged for revision {}.",
                    identity.1
                ));
                return;
            }
            if !self.session.dirty() {
                self.recovery.device_loss_target = None;
                self.recovery.device_loss_message = Some(
                    "The current project revision is saved; no recovery checkpoint is needed."
                        .into(),
                );
                return;
            }
            if self.recovery.job.is_some() || self.recovery.device_loss_attempted == Some(identity)
            {
                ctx.request_repaint_after(Duration::from_secs(1));
                return;
            }
            #[cfg(test)]
            let test_root = self.recovery.test_root.clone();
            #[cfg(test)]
            let recovery_root = test_root.or_else(aetherflow_headless::recovery::directory);
            #[cfg(not(test))]
            let recovery_root = aetherflow_headless::recovery::directory();
            let Some(root) = recovery_root else {
                self.recovery.device_loss_attempted = Some(identity);
                self.recovery.device_loss_message = Some(
                    "Recovery storage is unavailable; the current project remains open.".into(),
                );
                return;
            };
            if self
                .recovery
                .identity
                .as_ref()
                .is_none_or(|(id, _)| *id != snapshot.session_id)
            {
                let title: String = snapshot
                    .document
                    .composition()
                    .name
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .take(32)
                    .collect();
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                self.recovery.identity = Some((
                    snapshot.session_id,
                    format!("{title}-{}-{}", std::process::id(), snapshot.session_id),
                ));
                let key = self.recovery.identity.as_ref().unwrap().1.clone();
                self.recovery.identity = Some((snapshot.session_id, format!("{key}-{stamp}")));
            }
            let key = self.recovery.identity.as_ref().unwrap().1.clone();
            let sequence = self.recovery.sequence;
            self.recovery.sequence = self.recovery.sequence.wrapping_add(1);
            self.recovery.last = Some(Instant::now());
            self.recovery.device_loss_attempted = Some(identity);
            let (tx, rx) = mpsc::channel();
            let context = ctx.clone();
            #[cfg(test)]
            let test_worker_gate = self.recovery.test_worker_gate.clone();
            std::thread::spawn(move || {
                #[cfg(test)]
                if let Some(gate) = test_worker_gate {
                    let (state, wake) = &*gate;
                    if let Ok(mut state) = state.lock() {
                        state.0 = true;
                        wake.notify_all();
                        let deadline = Instant::now() + Duration::from_secs(5);
                        while !state.1 {
                            let remaining = deadline.saturating_duration_since(Instant::now());
                            if remaining.is_zero() {
                                break;
                            }
                            match wake.wait_timeout(state, remaining) {
                                Ok((next, timeout)) => {
                                    state = next;
                                    if timeout.timed_out() {
                                        break;
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                    }
                }
                let result = aetherflow_headless::recovery::checkpoint_with_status(
                    &root,
                    &key,
                    sequence,
                    &snapshot.document,
                    storage::Fault::None,
                )
                .map_err(|e| e.to_string());
                let _ = tx.send((snapshot.session_id, snapshot.revision, result));
                context.request_repaint();
            });
            self.recovery.job = Some(rx);
            return;
        }
        let elapsed = self
            .recovery
            .last
            .get_or_insert_with(Instant::now)
            .elapsed();
        if self.recovery.job.is_some() || elapsed < Duration::from_secs(30) {
            ctx.request_repaint_after(Duration::from_secs(1));
            return;
        }
        self.recovery.last = Some(Instant::now());
        let snap = self.session.snapshot();
        if !self.session.dirty() || self.recovery.written == Some((snap.session_id, snap.revision))
        {
            return;
        }
        let Some(root) = aetherflow_headless::recovery::directory() else {
            self.status = "Recovery directory unavailable".into();
            return;
        };
        if self
            .recovery
            .identity
            .as_ref()
            .is_none_or(|(id, _)| *id != snap.session_id)
        {
            let title: String = snap
                .document
                .composition()
                .name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .take(32)
                .collect();
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            self.recovery.identity = Some((
                snap.session_id,
                format!("{title}-{}-{stamp}-{}", std::process::id(), snap.session_id),
            ));
        }
        let key = self.recovery.identity.as_ref().unwrap().1.clone();
        let sequence = self.recovery.sequence;
        self.recovery.sequence = self.recovery.sequence.wrapping_add(1);
        let (tx, rx) = mpsc::channel();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let result = aetherflow_headless::recovery::checkpoint_with_status(
                &root,
                &key,
                sequence,
                &snap.document,
                storage::Fault::None,
            )
            .map_err(|e| e.to_string());
            let _ = tx.send((snap.session_id, snap.revision, result));
            context.request_repaint();
        });
        self.recovery.job = Some(rx);
    }
    pub(super) fn recover_project(&mut self, ctx: &egui::Context) {
        let Some(root) = aetherflow_headless::recovery::directory() else {
            return;
        };
        match aetherflow_headless::recovery::files(&root) {
            Ok(files) if files.is_empty() => {
                self.status =
                    "No recovery checkpoints yet · unsaved edits are checkpointed every 30 seconds"
                        .into();
                return;
            }
            Err(e) => {
                self.status = e.to_string();
                return;
            }
            _ => (),
        }
        let Some(path) = rfd::FileDialog::new()
            .set_title("Recover Project · opens an unsaved copy")
            .set_directory(root)
            .add_filter("Recovery project", &["afp"])
            .pick_file()
        else {
            return;
        };
        match aetherflow_headless::recovery::restore(&path) {
            Ok(doc) => self.action(Action::Recovered(Box::new(doc)), ctx),
            Err(e) => self.status = e.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestRecoveryPath(std::path::PathBuf);

    impl Drop for TestRecoveryPath {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
            let _ = std::fs::remove_file(&self.0);
        }
    }

    struct TestWorkerGateRelease(
        std::sync::Arc<(std::sync::Mutex<(bool, bool)>, std::sync::Condvar)>,
    );

    impl TestWorkerGateRelease {
        fn release(&self) {
            let (state, wake) = &*self.0;
            if let Ok(mut state) = state.lock() {
                state.1 = true;
                wake.notify_all();
            }
        }
    }

    impl Drop for TestWorkerGateRelease {
        fn drop(&mut self) {
            self.release();
        }
    }

    fn test_recovery_path(label: &str) -> TestRecoveryPath {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        TestRecoveryPath(
            std::env::temp_dir().join(format!("aetherflow-{label}-{}-{nonce}", std::process::id())),
        )
    }

    fn dirty_studio(root: std::path::PathBuf) -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.ux.prefs.automatic_recovery = true;
        studio.recovery.enabled = true;
        studio.recovery.test_root = Some(root);
        let snapshot = studio.session.snapshot();
        studio
            .session
            .apply(
                snapshot.revision,
                &[aetherflow_headless::session::Command::Name {
                    layer: "solid-red".into(),
                    value: "Unsaved recovery test".into(),
                }],
            )
            .unwrap();
        studio
    }

    fn wait_for_recovery(
        studio: &mut Studio,
        condition: impl Fn(&Studio) -> bool,
        description: &str,
    ) {
        let ctx = egui::Context::default();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !condition(studio) && Instant::now() < deadline {
            studio.poll_recovery(&ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(condition(studio), "timed out waiting for {description}");
    }

    #[test]
    fn device_loss_poll_acknowledges_real_worker_checkpoint_write() {
        let root = test_recovery_path("poll-success");
        let mut studio = dirty_studio(root.0.clone());
        let snapshot = studio.session.snapshot();
        let identity = (snapshot.session_id, snapshot.revision);
        studio.recovery.device_loss_target = Some(identity);

        studio.poll_recovery(&egui::Context::default());
        wait_for_recovery(
            &mut studio,
            |studio| studio.recovery.device_loss_acknowledged == Some(identity),
            "worker checkpoint acknowledgment",
        );

        assert_eq!(studio.recovery.written, Some(identity));
        assert_eq!(
            aetherflow_headless::recovery::files(&root.0).unwrap().len(),
            1
        );
    }

    #[test]
    fn stale_inflight_worker_write_does_not_acknowledge_new_revision() {
        let root = test_recovery_path("poll-stale");
        let mut studio = dirty_studio(root.0.clone());
        let old_snapshot = studio.session.snapshot();
        let old_identity = (old_snapshot.session_id, old_snapshot.revision);
        studio.recovery.device_loss_target = Some(old_identity);
        let gate = std::sync::Arc::new((
            std::sync::Mutex::new((false, false)),
            std::sync::Condvar::new(),
        ));
        let gate_release = TestWorkerGateRelease(gate.clone());
        studio.recovery.test_worker_gate = Some(gate.clone());

        studio.poll_recovery(&egui::Context::default());
        let (state, wake) = &*gate;
        let state = state.lock().unwrap();
        let (state, timeout) = wake
            .wait_timeout_while(state, Duration::from_secs(5), |state| !state.0)
            .unwrap();
        assert!(state.0, "checkpoint worker did not reach its test gate");
        assert!(!timeout.timed_out(), "checkpoint worker gate timed out");

        studio
            .session
            .apply(
                old_snapshot.revision,
                &[aetherflow_headless::session::Command::Name {
                    layer: "solid-red".into(),
                    value: "Newer unsaved recovery test".into(),
                }],
            )
            .unwrap();
        let new_snapshot = studio.session.snapshot();
        let new_identity = (new_snapshot.session_id, new_snapshot.revision);
        assert_ne!(new_identity, old_identity);
        studio.recovery.test_worker_gate = None;
        drop(state);
        gate_release.release();

        wait_for_recovery(
            &mut studio,
            |studio| studio.recovery.written == Some(old_identity),
            "stale checkpoint completion",
        );
        assert_eq!(studio.recovery.device_loss_acknowledged, None);
        assert_eq!(studio.recovery.device_loss_target, Some(new_identity));
        wait_for_recovery(
            &mut studio,
            |studio| studio.recovery.device_loss_acknowledged == Some(new_identity),
            "new-revision checkpoint acknowledgment",
        );
        assert_eq!(
            aetherflow_headless::recovery::files(&root.0).unwrap().len(),
            2
        );
    }

    #[test]
    fn actual_worker_write_failure_is_not_acknowledged() {
        let root = test_recovery_path("poll-failure");
        std::fs::write(&root.0, b"file blocks recovery directory creation").unwrap();
        let mut studio = dirty_studio(root.0.clone());
        let snapshot = studio.session.snapshot();
        let identity = (snapshot.session_id, snapshot.revision);
        studio.recovery.device_loss_target = Some(identity);

        studio.poll_recovery(&egui::Context::default());
        wait_for_recovery(
            &mut studio,
            |studio| {
                studio.recovery.job.is_none()
                    && studio.recovery.device_loss_attempted == Some(identity)
                    && studio
                        .recovery
                        .device_loss_message
                        .as_deref()
                        .is_some_and(|message| message.contains("Could not checkpoint"))
            },
            "completed failed checkpoint worker result",
        );

        assert_eq!(studio.recovery.device_loss_target, Some(identity));
        assert_eq!(studio.recovery.device_loss_acknowledged, None);
        assert!(studio
            .recovery
            .device_loss_message
            .as_deref()
            .is_some_and(|message| message.contains("Could not checkpoint")));
    }

    #[test]
    fn restore_is_unsaved_and_does_not_adopt_checkpoint_as_save_target() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut recovered = editor::blank();
        recovered.composition_mut().name = "Recovered artwork".into();
        let previous = s.session.snapshot();
        s.perform(
            Action::Recovered(Box::new(recovered)),
            &egui::Context::default(),
        );
        assert_ne!(s.session.snapshot().session_id, previous.session_id);
        assert!(s.target.is_none());
        assert!(s.session.dirty());
        assert!(s.path.ends_with("Recovered Project.afp"));
        assert_eq!(
            s.session.snapshot().document.composition().name,
            "Recovered artwork"
        );
    }

    #[test]
    fn device_loss_checkpoint_is_opt_in_and_acknowledges_only_matching_revision() {
        let mut state = State::default();
        let snapshot = aetherflow_headless::session::Snapshot {
            session_id: 42,
            revision: 7,
            document: editor::blank(),
        };
        state.request_device_loss_checkpoint(&snapshot, false, true);
        assert_eq!(state.device_loss_target, None);
        assert!(state
            .device_loss_message
            .as_deref()
            .unwrap()
            .contains("disabled"));

        state.request_device_loss_checkpoint(&snapshot, true, true);
        assert_eq!(state.device_loss_target, Some((42, 7)));
        let root = std::env::temp_dir().join(format!(
            "aetherflow-device-loss-checkpoint-{}-{}",
            std::process::id(),
            snapshot.revision
        ));
        let written = aetherflow_headless::recovery::checkpoint_with_status(
            &root,
            "device-loss-test",
            0,
            &snapshot.document,
            storage::Fault::None,
        )
        .unwrap();
        let result = Ok(written);
        state.record_checkpoint_completion((42, 7), (42, 7), &result);
        assert_eq!(state.device_loss_target, None);
        assert!(state
            .device_loss_message
            .as_deref()
            .unwrap()
            .contains("acknowledged"));
        let newer = aetherflow_headless::session::Snapshot {
            session_id: snapshot.session_id,
            revision: snapshot.revision + 1,
            document: snapshot.document.clone(),
        };
        state.request_device_loss_checkpoint(&newer, true, true);
        assert_eq!(state.device_loss_target, Some((42, 8)));
        assert_eq!(state.device_loss_acknowledged, Some((42, 7)));
        let notice = state
            .device_loss_notice((42, 8), true, true)
            .expect("current unsaved revision needs a truthful notice");
        assert!(notice.contains("Revision 7 is checkpointed"));
        assert!(notice.contains("current revision 8 is not yet checkpointed"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn periodic_checkpoint_completion_does_not_acknowledge_device_loss() {
        let mut state = State::default();
        let snapshot = aetherflow_headless::session::Snapshot {
            session_id: 42,
            revision: 7,
            document: editor::blank(),
        };
        state.request_device_loss_checkpoint(&snapshot, true, true);
        let root = std::env::temp_dir().join(format!(
            "aetherflow-periodic-device-loss-checkpoint-{}-{}-{}",
            std::process::id(),
            snapshot.revision,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let written = aetherflow_headless::recovery::checkpoint_with_status(
            &root,
            "periodic-device-loss-test",
            0,
            &snapshot.document,
            storage::Fault::None,
        )
        .unwrap();
        state.record_checkpoint_completion((42, 6), (42, 7), &Ok(written));
        assert_eq!(state.written, Some((42, 6)));
        assert_eq!(state.device_loss_target, Some((42, 7)));
        assert_eq!(state.device_loss_acknowledged, None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn device_loss_checkpoint_failure_is_not_reported_as_saved() {
        let mut state = State {
            device_loss_target: Some((9, 3)),
            ..State::default()
        };
        let result: Result<aetherflow_headless::recovery::CheckpointStatus, String> =
            Err("synthetic write failure".into());
        state.record_device_loss_completion((9, 3), (9, 3), &result);
        assert_eq!(state.device_loss_target, Some((9, 3)));
        let message = state.device_loss_message.as_deref().unwrap();
        assert!(message.contains("Could not checkpoint"));
        assert!(!message.contains("acknowledged"));
    }

    #[test]
    fn notice_does_not_claim_old_ack_covers_new_revision() {
        let mut state = State {
            device_loss_acknowledged: Some((42, 7)),
            device_loss_message: Some("Recovery checkpoint acknowledged for revision 7.".into()),
            ..State::default()
        };

        let notice = state.device_loss_notice((42, 8), true, true).unwrap();
        assert!(notice.contains("Revision 7 is checkpointed"));
        assert!(notice.contains("current revision 8 is not yet checkpointed"));
        assert!(!notice.contains("current revision 8 has a recovery checkpoint"));

        let next_session = aetherflow_headless::session::Snapshot {
            session_id: 43,
            revision: 1,
            document: editor::blank(),
        };
        state.request_device_loss_checkpoint(&next_session, true, true);
        assert_eq!(state.device_loss_acknowledged, None);
        let next_notice = state.device_loss_notice((43, 1), true, true).unwrap();
        assert!(!next_notice.contains("Revision 7"));
        assert!(next_notice.contains("revision 1"));
        assert!(!next_notice.contains("checkpointed"));
    }
}
