use super::*;
use aetherflow_headless::markers;
#[derive(Default)]
pub struct State {
    pub busy: bool,
    pub drag: Option<(u64, i64, u64)>,
}
impl Studio {
    pub(super) fn add_timeline_marker(&mut self, layer: bool) {
        if !self.flush_fields() {
            return;
        }
        let mut doc = self.session.snapshot().document;
        let mut list = markers::read(&doc);
        let targets: Vec<Option<String>> = if layer {
            self.selected_ids().into_iter().map(Some).collect()
        } else {
            vec![None]
        };
        if targets.is_empty() {
            self.status = "Select a layer to add a marker".into();
            return;
        }
        for target in targets {
            let offset = target
                .as_ref()
                .and_then(|id| doc.composition().layers.iter().find(|l| &l.id == id))
                .map_or(0., |l| {
                    l.timing
                        .as_ref()
                        .map_or(0., |t| t.start.seconds() * doc.composition().fps.seconds())
                });
            let id = list.iter().map(|m| m.id).max().unwrap_or(0) + 1;
            let time = Time::new(
                (self.frame as f64 - offset).round() as i64 * doc.composition().fps.den,
                doc.composition().fps.num,
            )
            .unwrap();
            list.push(markers::Marker {
                id,
                composition: doc.composition().id.clone(),
                layer: target,
                time,
                label: format!("Marker {id}"),
            });
        }
        match markers::store(&mut doc, &list) {
            Ok(()) => self.replace_project(doc),
            Err(e) => self.status = e.to_string(),
        }
    }
    pub(super) fn timeline_markers(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        target: Option<&str>,
        rect: Rect,
    ) {
        let (start, span) = self.timeline_view(doc);
        let offset = target
            .and_then(|id| doc.composition().layers.iter().find(|l| l.id == id))
            .map_or(0., |l| {
                l.timing
                    .as_ref()
                    .map_or(0., |t| t.start.seconds() * doc.composition().fps.seconds())
            });
        let fps = doc.composition().fps;
        let mut all = markers::read(doc);
        let before = all.clone();
        let mut remove = None;
        for m in all
            .iter_mut()
            .filter(|m| m.composition == doc.composition().id && m.layer.as_deref() == target)
        {
            let frame = self
                .marker_state
                .drag
                .filter(|d| d.0 == m.id)
                .map_or(m.time.seconds() * fps.seconds() + offset, |d| d.1 as f64);
            if frame < start || frame > start + span {
                continue;
            }
            let center = egui::pos2(
                rect.left() + ((frame - start) / span) as f32 * rect.width(),
                rect.top() + 5.,
            );
            let hit = Rect::from_center_size(center, egui::vec2(14., 14.))
                .intersect(rect)
                .intersect(ui.clip_rect());
            if !hit.is_positive() {
                continue;
            }
            let response = ui.interact(
                hit,
                ui.id().with(("marker", m.id)),
                egui::Sense::click_and_drag(),
            );
            ui.painter()
                .with_clip_rect(rect.intersect(ui.clip_rect()))
                .add(egui::Shape::convex_polygon(
                    vec![
                        center + egui::vec2(-5., -4.),
                        center + egui::vec2(5., -4.),
                        center + egui::vec2(5., 1.),
                        center + egui::vec2(0., 6.),
                        center + egui::vec2(-5., 1.),
                    ],
                    Color32::from_rgb(106, 202, 199),
                    egui::Stroke::NONE,
                ));
            if response.contains_pointer()
                && ui.input(|i| i.pointer.primary_down() || i.pointer.primary_released())
            {
                self.marker_state.busy = true;
            }
            if response.drag_started() {
                self.marker_state.drag =
                    Some((m.id, frame.round() as i64, self.session.revision()));
            }
            if response.dragged() {
                if let Some(pos) = response.interact_pointer_pos() {
                    let end = editor::timeline_frames(doc).unwrap_or(1) - 1;
                    let f = (start + (pos.x - rect.left()) as f64 / rect.width() as f64 * span)
                        .round()
                        .clamp(0., end as f64) as i64;
                    if let Some(d) = &mut self.marker_state.drag {
                        if d.0 == m.id {
                            d.1 = f;
                        }
                    }
                }
            }
            if response.drag_stopped() {
                if let Some((id, f, revision)) = self.marker_state.drag.take() {
                    if id == m.id && revision == self.session.revision() {
                        m.time = Time::new((f as f64 - offset).round() as i64 * fps.den, fps.num)
                            .unwrap();
                    }
                }
                self.marker_state.busy = true;
            }
            if response.clicked() {
                self.frame = frame.round() as i64;
                self.playing = false;
            }
            response.clone().on_hover_text(format!(
                "{} · frame {}\nDrag to move · right-click to rename or delete",
                m.label,
                frame.round()
            ));
            response.context_menu(|ui| {
                ui.label("Marker");
                ui.add(egui::TextEdit::singleline(&mut m.label).char_limit(128));
                if ui.button("Delete marker").clicked() {
                    remove = Some(m.id);
                    ui.close();
                }
            });
        }
        if let Some(id) = remove {
            all.retain(|m| m.id != id);
        }
        if all != before {
            let mut next = self.session.snapshot().document;
            if let Err(e) = markers::store(&mut next, &all) {
                self.status = e.to_string();
            } else {
                self.replace_project(next);
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.marker_state.drag = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comp_and_selected_layer_markers_persist_and_undo_without_changing_pixels() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let before = s.session.snapshot().document;
        s.frame = 12;
        s.add_timeline_marker(false);
        s.add_timeline_marker(true);
        let d = s.session.snapshot().document;
        let list = markers::read(&d);
        assert_eq!(list.len(), 2);
        assert!(list[0].layer.is_none());
        assert_eq!(list[1].layer.as_deref(), Some(s.selected.as_str()));
        assert_eq!(
            markers::read(&Document::parse(&d.serialize().unwrap()).unwrap()),
            list
        );
        assert_eq!(
            render::at_frame(&before, 0).unwrap().pixels,
            render::at_frame(&d, 0).unwrap().pixels
        );
        s.history(false);
        assert_eq!(markers::read(&s.session.snapshot().document).len(), 1);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
}
