use super::*;
pub fn defaults() -> [f32; 5] {
    [170., 180., 125., 95., 220.]
}
pub(super) fn cell<R>(ui: &mut egui::Ui, width: f32, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let (r, _) = ui.allocate_exact_size(egui::vec2(width, 22.), egui::Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("column", r.left().to_bits(), r.top().to_bits()))
            .max_rect(r.shrink2(egui::vec2(2., 0.)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.x = 3.;
    body(&mut child)
}
impl Studio {
    pub(super) fn timeline_column_headers(&mut self, ui: &mut egui::Ui) {
        let widths = self.ux.prefs.timeline_columns;
        ui.spacing_mut().item_spacing.x = 0.;
        for (i, title) in ["Switches", "Layer", "Parent", "Mode", "Matte"]
            .iter()
            .enumerate()
            .take(if self.ux.show_modes { 5 } else { 2 })
        {
            let left = ui.cursor().left();
            cell(ui, widths[i], |ui| {
                ui.small(*title);
            });
            let rect = Rect::from_min_max(
                egui::pos2(left + widths[i] - 3., ui.min_rect().top()),
                egui::pos2(left + widths[i] + 3., ui.min_rect().bottom()),
            );
            let response = ui
                .interact(
                    rect.intersect(ui.clip_rect()),
                    ui.id().with(("resize-column", i)),
                    egui::Sense::drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            ui.painter().vline(
                left + widths[i],
                rect.y_range(),
                egui::Stroke::new(1., Color32::from_gray(65)),
            );
            if response.dragged() {
                self.ux.prefs.timeline_columns[i] =
                    (widths[i] + response.drag_delta().x).clamp(24., 1200.);
            }
        }
    }
    pub(super) fn timeline_mode_cells(&mut self, ui: &mut egui::Ui, layer: &Layer) {
        use aetherflow_headless::document::{TrackMatte, BLEND_MODES, MATTE_MODES};
        let widths = self.ux.prefs.timeline_columns;
        let doc = self.session.snapshot().document;
        let parent = parenting::link(&doc, &layer.id).and_then(|l| l.parent);
        let mut next_parent = parent.clone();
        cell(ui, widths[2], |ui| {
            ui.add_enabled_ui(!layer.scene_3d, |ui| {
                egui::ComboBox::from_id_salt(("parent-cell", &layer.id))
                    .width((widths[2] - 8.).max(16.))
                    .truncate()
                    .selected_text(
                        parent
                            .as_ref()
                            .and_then(|id| doc.composition().layers.iter().find(|l| &l.id == id))
                            .map_or("None", |l| l.name.as_str()),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut next_parent, None, "None");
                        for l in &doc.composition().layers {
                            if l.id != layer.id && !l.scene_3d {
                                ui.selectable_value(&mut next_parent, Some(l.id.clone()), &l.name);
                            }
                        }
                    })
            });
        });
        if next_parent != parent {
            match parenting::assign(&doc, &layer.id, next_parent.as_deref(), self.time()) {
                Ok(d) => self.replace_project(d),
                Err(e) => self.status = e.to_string(),
            }
        }
        let mut blend = layer.blend.clone();
        cell(ui, widths[3], |ui| {
            egui::ComboBox::from_id_salt(("mode-cell", &layer.id))
                .width((widths[3] - 8.).max(16.))
                .truncate()
                .selected_text(&blend)
                .show_ui(ui, |ui| {
                    for m in BLEND_MODES {
                        ui.selectable_value(&mut blend, m.into(), m);
                    }
                });
        });
        let mut source = layer.matte.as_ref().map(|m| m.layer.clone());
        let mut mode = layer
            .matte
            .as_ref()
            .map_or("alpha".into(), |m| m.mode.clone());
        cell(ui, widths[4], |ui| {
            egui::ComboBox::from_id_salt(("matte-cell", &layer.id))
                .width((widths[4] * 0.55 - 6.).max(16.))
                .truncate()
                .selected_text(
                    source
                        .as_ref()
                        .and_then(|id| doc.composition().layers.iter().find(|l| &l.id == id))
                        .map_or("None", |l| l.name.as_str()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut source, None, "None");
                    for l in &doc.composition().layers {
                        if l.id != layer.id {
                            ui.selectable_value(&mut source, Some(l.id.clone()), &l.name);
                        }
                    }
                });
            if source.is_some() {
                egui::ComboBox::from_id_salt(("matte-type-cell", &layer.id))
                    .width((widths[4] * 0.45 - 6.).max(16.))
                    .truncate()
                    .selected_text(&mode)
                    .show_ui(ui, |ui| {
                        for m in MATTE_MODES {
                            ui.selectable_value(&mut mode, m.into(), m);
                        }
                    });
            }
        });
        let matte = source.map(|layer| TrackMatte { layer, mode });
        if blend != layer.blend || matte != layer.matte {
            let mut next = self.session.snapshot().document;
            if let Some(m) = &matte {
                if layer.matte.as_ref().is_none_or(|old| old.layer != m.layer) {
                    if let Some(source) = next
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| l.id == m.layer)
                    {
                        source.visible = false;
                    }
                }
            }
            let target = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == layer.id)
                .unwrap();
            target.blend = blend;
            target.matte = matte;
            editor::feature(&mut next, "blend-mattes.v1");
            self.replace_project(next);
        }
    }
}
