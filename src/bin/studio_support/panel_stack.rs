use super::*;
impl Studio {
    pub(super) fn authoring_panels(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        doc: &Document,
        frames: i64,
    ) {
        let panels = [
            ("Properties", self.show_inspector),
            ("Font", self.authoring.font_open),
            ("Effects", self.ux.effects_open),
        ];
        for side in ["left", "right"] {
            let names: Vec<_> = panels
                .iter()
                .filter(|(name, open)| {
                    *open
                        && !self.ux.prefs.hidden_panels.contains(*name)
                        && self
                            .ux
                            .prefs
                            .docks
                            .get(*name)
                            .map(String::as_str)
                            .unwrap_or("right")
                            == side
                })
                .map(|(n, _)| *n)
                .collect();
            if names.is_empty() {
                continue;
            }
            let panel = if side == "right" {
                egui::Panel::right("authoring_stack_right")
            } else {
                egui::Panel::left("authoring_stack_left")
            };
            panel
                .resizable(true)
                .default_size(285.)
                .min_size(210.)
                .max_size(500.)
                .show(ui, |ui| {
                    let expanded = names
                        .iter()
                        .filter(|n| !self.ux.prefs.collapsed_panels.contains(**n))
                        .count()
                        .max(1);
                    let body_height = ((ui.available_height() - names.len() as f32 * 34.)
                        / expanded as f32)
                        .max(60.);
                    for name in names {
                        let start = ui.cursor().min;
                        let closed = self.ux.prefs.collapsed_panels.contains(name);
                        ui.horizontal(|ui| {
                            if ui
                                .add_sized(
                                    [(ui.available_width() - 52.).max(60.), 26.],
                                    egui::Button::new("")
                                        .left_text(format!(
                                            "{}  {name}",
                                            if closed { "▸" } else { "▾" }
                                        ))
                                        .frame(false),
                                )
                                .clicked()
                            {
                                if closed {
                                    self.ux.prefs.collapsed_panels.remove(name);
                                } else {
                                    self.ux.prefs.collapsed_panels.insert(name.into());
                                }
                            }
                            ui.menu_button("⋯", |ui| {
                                for (dock, label) in [
                                    ("left", "Dock left"),
                                    ("right", "Dock right"),
                                    ("floating", "Float panel"),
                                ] {
                                    if ui.button(label).clicked() {
                                        self.ux.prefs.docks.insert(name.into(), dock.into());
                                        ui.close();
                                    }
                                }
                            });
                            if ui.small_button("×").clicked() {
                                self.ux.prefs.hidden_panels.insert(name.into());
                            }
                        });
                        if !closed {
                            egui::ScrollArea::vertical()
                                .id_salt((name, "stack_body"))
                                .max_height(body_height)
                                .auto_shrink([false, true])
                                .show(ui, |ui| self.authoring_content(name, ui, doc, frames));
                        }
                        let rect = Rect::from_min_max(
                            start,
                            egui::pos2(ui.max_rect().right(), ui.cursor().top()),
                        );
                        self.ux
                            .panel_regions
                            .insert(name.into(), (rect, ui.layer_id()));
                        if ctx.pointer_hover_pos().is_some_and(|p| {
                            rect.contains(p) && ctx.layer_id_at(p) == Some(ui.layer_id())
                        }) {
                            ui.painter().rect_stroke(
                                rect,
                                1.,
                                egui::Stroke::new(1., Color32::from_rgb(126, 108, 180)),
                                egui::StrokeKind::Inside,
                            );
                        }
                        ui.separator();
                    }
                });
        }
        for (name, open) in panels {
            if open
                && !["left", "right"].contains(
                    &self
                        .ux
                        .prefs
                        .docks
                        .get(name)
                        .map(String::as_str)
                        .unwrap_or("right"),
                )
            {
                self.workspace_surface(ui, ctx, name, "floating", |s, ui| {
                    s.authoring_content(name, ui, doc, frames)
                });
            }
        }
    }
    fn authoring_content(&mut self, name: &str, ui: &mut egui::Ui, doc: &Document, frames: i64) {
        match name {
            "Properties" => self.inspector_ui(ui, doc.composition(), frames),
            "Font" => self.font_panel(ui),
            "Effects" => self.effects_controls(ui),
            _ => (),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.sync_fields();
        s
    }
    #[test]
    fn deselection_survives_edits_and_undo_without_reselecting_a_layer() {
        let mut s = studio();
        let id = s.selected.clone();
        s.deselect_layers();
        assert!(s.selected_ids().is_empty());
        s.apply(vec![Command::Position {
            layer: id,
            value: [40., 50.],
        }]);
        assert!(s.layer().is_none());
        s.history(false);
        assert!(s.selected_ids().is_empty());
    }
    #[test]
    fn refresh_retains_same_composition_frame_but_never_another_session() {
        let mut s = studio();
        let snap = s.session.snapshot();
        s.shown = Some((snap.session_id, snap.revision, 0));
        s.preview_composition = Some(snap.document.composition().id.clone());
        s.apply(vec![Command::Position {
            layer: s.selected.clone(),
            value: [60., 70.],
        }]);
        assert!(s.can_show_preview(&s.session.snapshot().document));
        s.preview_composition = Some("other-composition".into());
        assert!(!s.can_show_preview(&s.session.snapshot().document));
        s.preview_composition = Some(snap.document.composition().id.clone());
        s.shown = Some((snap.session_id + 1, 0, 0));
        assert!(!s.can_show_preview(&s.session.snapshot().document));
    }
    #[test]
    fn layer_column_width_moves_ruler_and_graph_together() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let frame = |s: &mut Studio| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 600.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let doc = s.session.snapshot().document;
                    s.timeline_panel(ui, &ctx, &doc);
                },
            );
            output.textures_delta.clear();
        };
        frame(&mut s);
        let before = s.ux.timeline_ruler.unwrap().left();
        s.ux.prefs.timeline_width = 500.;
        frame(&mut s);
        assert!((s.ux.timeline_ruler.unwrap().left() - before - 160.).abs() < 1.);
        s.authoring.graph = true;
        frame(&mut s);
        assert_eq!(
            s.authoring.graph_plot.unwrap().left(),
            s.ux.timeline_ruler.unwrap().left()
        );
    }
    #[test]
    fn stacked_panels_share_one_column_and_collapsed_header_remains_accessible() {
        let mut s = studio();
        s.authoring.font_open = true;
        s.ux.effects_open = true;
        s.ux.prefs.collapsed_panels.insert("Properties".into());
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 800.),
                )),
                ..Default::default()
            },
            |ui| {
                let doc = s.session.snapshot().document;
                s.authoring_panels(ui, &ctx, &doc, 96);
            },
        );
        let p = s.ux.panel_regions["Properties"].0;
        let f = s.ux.panel_regions["Font"].0;
        let e = s.ux.panel_regions["Effects"].0;
        assert!((p.left() - f.left()).abs() < 1. && (e.left() - f.left()).abs() < 1.);
        assert!(p.height() < 40.);
        assert!(f.top() > p.top() && e.top() > f.top());
        output.textures_delta.clear();
    }
}
