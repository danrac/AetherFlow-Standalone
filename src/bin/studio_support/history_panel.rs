use super::*;
impl Studio {
    pub(super) fn history_panel(&mut self, ui: &mut egui::Ui) {
        let history = aetherflow_headless::capabilities::history(&self.session);
        ui.small(format!(
            "{} actions retained · limit {} · this session",
            history.actions.len(),
            history.limit
        ));
        ui.small("Linear history · new edits replace redo · exports remain on disk");
        let mut target = None;
        if ui
            .selectable_label(history.current == 0, "Earliest retained state")
            .clicked()
        {
            target = Some(0);
        }
        for (i, label) in history.actions.iter().enumerate() {
            let label = if i >= history.current {
                format!("↪ {label}")
            } else {
                label.clone()
            };
            if ui
                .selectable_label(history.current == i + 1, label)
                .clicked()
            {
                target = Some(i + 1);
            }
        }
        if let Some(index) = target {
            if !self.flush_fields() {
                return;
            }
            match aetherflow_headless::capabilities::history_goto(
                &mut self.session,
                history.revision,
                index,
            ) {
                Ok(_) => {
                    self.ensure_selection();
                    self.sync_pen();
                    self.playing = false;
                    self.fields_for = None;
                    self.frame = self.frame.min(
                        editor::timeline_frames(&self.session.snapshot().document).unwrap() - 1,
                    );
                    self.edit_started = Some(Instant::now());
                    self.status = "History state restored".into();
                }
                Err(e) => self.status = e.to_string(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_is_discoverable_and_draws_without_editing_document() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.dispatch("panel_history", &egui::Context::default());
        assert!(s
            .panel_visibility()
            .iter()
            .any(|(id, _, open)| id == "history" && *open));
        let before = s.session.snapshot();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| s.history_panel(ui));
        output.textures_delta.clear();
        assert_eq!(s.session.revision(), before.revision);
        assert_eq!(s.session.snapshot().document, before.document);
    }
}
