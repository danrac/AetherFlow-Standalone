use super::*;
const DISPLAY: &str = "org.aetherflow.display";
pub(super) fn timecode(doc: &Document) -> bool {
    doc.extensions
        .get(DISPLAY)
        .and_then(|v| v.get("timecode"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}
pub(super) fn frame_label(doc: &Document, frame: i64) -> String {
    if !timecode(doc) {
        return frame.to_string();
    }
    let fps = (doc.composition().fps.seconds().round() as i64).max(1);
    let f = frame.max(0);
    format!(
        "{:02}:{:02}:{:02}:{:02}",
        f / fps / 3600,
        f / fps / 60 % 60,
        f / fps % 60,
        f % fps
    )
}
pub(super) fn background(doc: &Document) -> Option<[u8; 3]> {
    serde_json::from_value(
        doc.extensions
            .get(DISPLAY)?
            .get("backgrounds")?
            .get(&doc.composition().id)?
            .clone(),
    )
    .ok()
}
impl Studio {
    pub(super) fn time_display_settings(&mut self, ui: &mut egui::Ui) {
        let mut doc = self.session.snapshot().document;
        let old = timecode(&doc);
        let mut enabled = old;
        egui::ComboBox::from_label("Time display")
            .selected_text(if enabled { "Timecode" } else { "Frames" })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut enabled, false, "Frames");
                ui.selectable_value(&mut enabled, true, "Timecode (non-drop-frame)");
            });
        if enabled != old {
            let value = doc
                .extensions
                .entry(DISPLAY.into())
                .or_insert_with(|| serde_json::json!({}));
            value["timecode"] = enabled.into();
            self.replace_project(doc);
        }
    }
    pub(super) fn time_field(&mut self, ui: &mut egui::Ui, doc: &Document, frames: i64) {
        if timecode(doc) {
            ui.monospace(frame_label(doc, self.frame))
                .on_hover_text("Non-drop-frame timecode · Drag the ruler to scrub");
        } else if ui
            .add(
                icons::Number::new(&mut self.frame)
                    .range(0..=frames - 1)
                    .prefix("Frame "),
            )
            .changed()
        {
            self.playing = false;
        }
    }
    pub(super) fn project_comp_properties(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.ux.inspector_project {
            return false;
        }
        let mut doc = self.session.snapshot().document;
        let Some(index) = doc
            .compositions
            .iter()
            .position(|c| c.id == self.project_selection)
        else {
            return false;
        };
        let old = doc.compositions[index].clone();
        let c = &mut doc.compositions[index];
        ui.strong("Composition");
        let mut changed = false;
        egui::Grid::new(("project_comp_properties", &c.id))
            .num_columns(2)
            .spacing([8., 6.])
            .show(ui, |ui| {
                ui.label("Name");
                changed |= ui.text_edit_singleline(&mut c.name).changed();
                ui.end_row();
                ui.label("Width");
                changed |= ui
                    .add(
                        icons::Number::new(&mut c.width)
                            .range(1..=4096)
                            .suffix(" px"),
                    )
                    .changed();
                ui.end_row();
                ui.label("Height");
                changed |= ui
                    .add(
                        icons::Number::new(&mut c.height)
                            .range(1..=4096)
                            .suffix(" px"),
                    )
                    .changed();
                ui.end_row();
                ui.label("Frame rate");
                egui::ComboBox::from_id_salt("project_comp_fps")
                    .selected_text(format!("{:.3}", c.fps.seconds()))
                    .show_ui(ui, |ui| {
                        for (n, d) in [
                            (24, 1),
                            (25, 1),
                            (30, 1),
                            (60, 1),
                            (24000, 1001),
                            (30000, 1001),
                            (60000, 1001),
                        ] {
                            let fps = Time::new(n, d).unwrap();
                            changed |= ui
                                .selectable_value(&mut c.fps, fps, format!("{:.3}", fps.seconds()))
                                .changed();
                        }
                    });
                ui.end_row();
                let mut seconds = c.duration.seconds();
                ui.label("Duration");
                if ui
                    .add(
                        icons::Number::new(&mut seconds)
                            .range(0.001..=3600.)
                            .speed(0.1)
                            .suffix(" s"),
                    )
                    .changed()
                {
                    c.duration = Time::new((seconds * 1000000.).round() as i64, 1000000).unwrap();
                    changed = true;
                }
                ui.end_row();
            });
        let id = old.id;
        let mut color: [u8; 3] = doc
            .extensions
            .get(DISPLAY)
            .and_then(|v| v.get("backgrounds"))
            .and_then(|v| v.get(&id))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or([0, 0, 0]);
        ui.horizontal(|ui| {
            ui.label("Background");
            if ui.color_edit_button_srgb(&mut color).changed() {
                let display = doc
                    .extensions
                    .entry(DISPLAY.into())
                    .or_insert_with(|| serde_json::json!({}));
                if display.get("backgrounds").is_none() {
                    display["backgrounds"] = serde_json::json!({});
                }
                display["backgrounds"][&id] = serde_json::json!(color);
                changed = true;
            }
        });
        ui.small("Background is for the viewer. Exports retain transparency.");
        if changed {
            match doc.validate().and_then(|()| {
                let mut check = doc.clone();
                check.active_composition = Some(id);
                editor::timeline_frames(&check).map(|_| ())
            }) {
                Ok(()) => self.replace_project(doc),
                Err(e) => self.status = e.to_string(),
            }
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_mode_roundtrip_preserves_frame_arithmetic() {
        let mut d = editor::blank();
        let count = editor::timeline_frames(&d).unwrap();
        assert_eq!(frame_label(&d, 25), "25");
        d.extensions
            .insert(DISPLAY.into(), serde_json::json!({"timecode":true}));
        d.composition_mut().fps = Time::new(30000, 1001).unwrap();
        assert_eq!(frame_label(&d, 1800), "00:01:00:00");
        d.composition_mut().fps = Time::new(24, 1).unwrap();
        assert_eq!(frame_label(&d, 25), "00:00:01:01");
        let round: Document = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert!(timecode(&round));
        assert_eq!(editor::timeline_frames(&round).unwrap(), count);
    }
}
