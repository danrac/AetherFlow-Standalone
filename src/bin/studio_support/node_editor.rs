use super::*;
#[derive(Default)]
pub struct State {
    pub open: bool,
    pub connection: Option<usize>,
    pub context: Option<(u64, String)>,
}
impl Studio {
    pub(super) fn node_editor(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.layer() else {
            ui.label("Select a layer to view its effect nodes.");
            return;
        };
        let context = (self.session.snapshot().session_id, layer.id.clone());
        if self.authoring.nodes.context.as_ref() != Some(&context) {
            self.authoring.nodes.connection = None;
            self.authoring.nodes.context = Some(context);
        }
        ui.horizontal(|ui| {
            ui.label(&layer.name);
            ui.menu_button("Add effect", |ui| self.effects_system_menu(ui));
            if ui.small_button("Arrange").clicked() {
                self.ux
                    .prefs
                    .node_positions
                    .retain(|k, _| !k.starts_with(&format!("{}:", layer.id)));
            }
        });
        ui.small("Effect chain · drag headers · connect an output to an input to change processing order");
        let mut reorder = None;
        let mut toggle = None;
        egui::ScrollArea::both().show(ui, |ui| {
            let origin = ui.cursor().min;
            let mut rects = vec![];
            for index in 0..layer.effects.len() + 2 {
                let key = format!("{}:{index}", layer.id);
                let position = *self
                    .ux
                    .prefs
                    .node_positions
                    .entry(key.clone())
                    .or_insert([20. + index as f32 * 165., 35.]);
                let rect = Rect::from_min_size(
                    origin + egui::vec2(position[0], position[1]),
                    egui::vec2(140., 62.),
                );
                rects.push(rect);
                ui.allocate_rect(rect, egui::Sense::hover());
                let header = Rect::from_min_size(rect.min, egui::vec2(140., 25.));
                let response = ui.interact(
                    header,
                    ui.id().with(("node", &key)),
                    egui::Sense::click_and_drag(),
                );
                if response.dragged() {
                    let delta = ui.input(|i| i.pointer.delta());
                    self.ux.prefs.node_positions.insert(
                        key,
                        [
                            (position[0] + delta.x).max(0.),
                            (position[1] + delta.y).max(0.),
                        ],
                    );
                }
                ui.painter()
                    .rect_filled(rect, 4., Color32::from_rgb(35, 38, 49));
                ui.painter()
                    .rect_filled(header, 4., Color32::from_rgb(69, 57, 92));
                let label = if index == 0 {
                    "Source"
                } else if index == layer.effects.len() + 1 {
                    "Layer Output"
                } else {
                    aetherflow_headless::effects::CATALOG
                        .iter()
                        .find(|e| e.0 == layer.effects[index - 1].kind)
                        .map_or("Effect", |e| e.1)
                };
                ui.painter().text(
                    header.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(12.),
                    Color32::WHITE,
                );
                if index > 0 && index <= layer.effects.len() {
                    let mut enabled = layer.effects[index - 1].enabled;
                    let r =
                        Rect::from_min_size(rect.min + egui::vec2(10., 32.), egui::vec2(100., 20.));
                    if ui
                        .put(r, egui::Checkbox::new(&mut enabled, "Enabled"))
                        .changed()
                    {
                        toggle = Some((index - 1, enabled));
                    }
                }
                for output in [false, true] {
                    if (!output && index == 0) || (output && index == layer.effects.len() + 1) {
                        continue;
                    }
                    let p = egui::pos2(
                        if output { rect.right() } else { rect.left() },
                        rect.center().y + 8.,
                    );
                    ui.painter()
                        .circle_filled(p, 5., Color32::from_rgb(165, 140, 220));
                    let response = ui.interact(
                        Rect::from_center_size(p, Vec2::splat(16.)),
                        ui.id().with(("socket", index, output)),
                        egui::Sense::click_and_drag(),
                    );
                    if output && (response.clicked() || response.drag_started()) {
                        self.authoring.nodes.connection = Some(index);
                    }
                    if !output
                        && (response.clicked()
                            || (response.hovered() && ui.input(|i| i.pointer.primary_released())))
                    {
                        if let Some(from) = self.authoring.nodes.connection.take() {
                            if index <= layer.effects.len()
                                && from != index
                                && from <= layer.effects.len()
                            {
                                reorder = Some((from, index));
                            }
                        }
                    }
                }
            }
            for pair in rects.windows(2) {
                let a = egui::pos2(pair[0].right(), pair[0].center().y + 8.);
                let b = egui::pos2(pair[1].left(), pair[1].center().y + 8.);
                ui.painter().line_segment(
                    [a, b],
                    egui::Stroke::new(1.5, Color32::from_rgb(139, 117, 193)),
                );
            }
            if let Some(index) = self.authoring.nodes.connection {
                if let (Some(rect), Some(p)) = (rects.get(index), ui.ctx().pointer_hover_pos()) {
                    ui.painter().line_segment(
                        [egui::pos2(rect.right(), rect.center().y + 8.), p],
                        egui::Stroke::new(1., Color32::WHITE),
                    );
                }
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.authoring.nodes.connection = None;
        }
        if reorder.is_some() || toggle.is_some() {
            let mut doc = self.session.snapshot().document;
            let effects = &mut doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == layer.id)
                .unwrap()
                .effects;
            if let Some((index, enabled)) = toggle {
                effects[index].enabled = enabled;
            }
            if let Some((from, target)) = reorder {
                connect_effects(effects, from, target);
            }
            self.replace_project(doc);
        }
    }
}

fn connect_effects(
    effects: &mut Vec<aetherflow_headless::document::Effect>,
    from: usize,
    target: usize,
) -> bool {
    if target == 0 || target > effects.len() || from > effects.len() || from == target {
        return false;
    }
    let item = effects.remove(target - 1);
    let after = if from == 0 {
        0
    } else if from > target {
        from - 1
    } else {
        from
    };
    effects.insert(after, item);
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn node_connection_reorders_rendering_and_undo_restores() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.sync_fields();
        s.apply_effect_to_selection("gradient");
        s.apply_effect_to_selection("invert");
        let before = s.session.snapshot().document;
        let frame = render::at_frame(&before, 0).unwrap();
        let mut next = before.clone();
        let effects = &mut next
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == s.selected)
            .unwrap()
            .effects;
        assert!(connect_effects(effects, 0, 2));
        assert_eq!(effects[0].kind, "invert");
        assert_eq!(effects[1].kind, "gradient");
        let unchanged = effects.clone();
        assert!(!connect_effects(effects, 1, 1));
        assert_eq!(*effects, unchanged);
        s.replace_project(next);
        assert!(
            render::at_frame(&s.session.snapshot().document, 0)
                .unwrap()
                .pixels
                != frame.pixels
        );
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
}
