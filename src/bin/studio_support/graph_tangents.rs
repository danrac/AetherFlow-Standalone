use super::*;
use aetherflow_headless::document::Track;

#[derive(Clone)]
pub struct Drag {
    layer: String,
    track: Track,
    index: usize,
    incoming: bool,
    session: u64,
    revision: u64,
    axis: usize,
}
impl Studio {
    pub(super) fn graph_controls(&mut self, ui: &mut egui::Ui, layer: &Layer) {
        if layer.tracks.is_empty() {
            return;
        }
        if !layer
            .tracks
            .iter()
            .any(|t| t.property == self.authoring.graph_property)
        {
            self.authoring.graph_property = layer.tracks[0].property.clone();
        }
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("graph_property")
                .selected_text(&self.authoring.graph_property)
                .width(95.)
                .show_ui(ui, |ui| {
                    for track in &layer.tracks {
                        ui.selectable_value(
                            &mut self.authoring.graph_property,
                            track.property.clone(),
                            &track.property,
                        );
                    }
                });
            let track = layer
                .tracks
                .iter()
                .find(|t| t.property == self.authoring.graph_property)
                .unwrap();
            if track.keys[0].value.is_array() {
                ui.selectable_value(&mut self.authoring.graph_axis, 0, "X");
                ui.selectable_value(&mut self.authoring.graph_axis, 1, "Y");
            }
            for (mode, label) in [
                ("linear", "Linear"),
                ("smooth", "Smooth"),
                ("hold", "Hold"),
                ("weighted", "Weighted"),
            ] {
                if ui
                    .selectable_label(track.interpolation == mode, label)
                    .clicked()
                {
                    match editor::interpolation(
                        &self.session.snapshot().document,
                        &layer.id,
                        &track.property,
                        mode,
                    ) {
                        Ok(command) => self.apply(vec![command]),
                        Err(e) => self.status = e.to_string(),
                    }
                }
            }
        });
    }

    /// One press/release gesture produces one validated history entry.
    pub(super) fn graph_tangents(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        track: &Track,
        plot: Rect,
        bounds: [f64; 2],
    ) -> (Track, bool) {
        let snap = self.session.snapshot();
        let (start, span) = self.timeline_view(&snap.document);
        let fps = snap.document.composition().fps.seconds();
        let axis = self.authoring.graph_axis;
        let component = |v: &serde_json::Value| {
            v.as_f64()
                .or_else(|| v.get(axis).and_then(|v| v.as_f64()))
                .unwrap_or(0.)
        };
        let screen = |frame: f64, value: f64| {
            egui::pos2(
                plot.left() + plot.width() * ((frame - start) / span) as f32,
                plot.bottom()
                    - plot.height() * ((value - bounds[0]) / (bounds[1] - bounds[0])) as f32,
            )
        };
        let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused);
        if cancelled
            || self.authoring.tangent_drag.as_ref().is_some_and(|d| {
                d.session != snap.session_id
                    || d.revision != snap.revision
                    || d.layer != layer.id
                    || d.track.property != track.property
                    || d.axis != axis
            })
        {
            self.authoring.tangent_drag = None;
        }
        let mut candidate = track.clone();
        let mut busy = self.authoring.tangent_drag.is_some() || cancelled;
        if track.interpolation != "weighted" {
            self.authoring.tangent_drag = None;
            return (candidate, busy);
        }
        let pos = ui.input(|i| i.pointer.interact_pos());
        if let Some(d) = self.authoring.tangent_drag.clone() {
            busy = true;
            candidate = d.track.clone();
            if let Some(pos) = pos {
                let neighbor = if d.incoming { d.index - 1 } else { d.index + 1 };
                let key = &d.track.keys[d.index];
                let other = &d.track.keys[neighbor];
                let frame = start + (pos.x - plot.left()) as f64 / plot.width() as f64 * span;
                let value = bounds[0]
                    + (plot.bottom() - pos.y) as f64 / plot.height() as f64
                        * (bounds[1] - bounds[0]);
                let mut tangent = key.tangents.unwrap_or_default();
                let weight = if d.incoming {
                    &mut tangent.incoming
                } else {
                    &mut tangent.outgoing
                };
                weight[0] = ((frame - key.time.seconds() * fps)
                    / ((other.time.seconds() - key.time.seconds()) * fps))
                    .clamp(0., 1.);
                let delta = component(&other.value) - component(&key.value);
                if delta.abs() > 1e-12 {
                    weight[1] = ((value - component(&key.value)) / delta).clamp(0., 1.);
                }
                candidate.keys[d.index].tangents = Some(tangent);
                if ui.input(|i| i.pointer.primary_released()) {
                    self.authoring.tangent_drag = None;
                    if candidate != d.track {
                        self.apply(vec![Command::Track {
                            layer: d.layer,
                            value: candidate.clone(),
                        }]);
                    }
                }
                ui.ctx().request_repaint();
            }
        }
        for (index, key) in candidate.keys.iter().enumerate() {
            if !self.selected_key(&layer.id, &track.property, key.time) {
                continue;
            }
            for incoming in [true, false] {
                let neighbor = if incoming {
                    index.checked_sub(1)
                } else {
                    (index + 1 < track.keys.len()).then_some(index + 1)
                };
                let Some(neighbor) = neighbor else {
                    continue;
                };
                let other = &track.keys[neighbor];
                let tangent = key.tangents.unwrap_or_default();
                let weights = if incoming {
                    tangent.incoming
                } else {
                    tangent.outgoing
                };
                let frame = key.time.seconds() * fps;
                let value = component(&key.value);
                let end = screen(
                    frame + (other.time.seconds() * fps - frame) * weights[0],
                    value + (component(&other.value) - value) * weights[1],
                );
                let hit = Rect::from_center_size(end, Vec2::splat(14.));
                let response = ui.interact(
                    hit,
                    ui.id().with(("temporal_handle", index, incoming)),
                    egui::Sense::hover(),
                );
                response.on_hover_text("Drag weighted tangent · horizontal: time influence · vertical: value influence · Esc cancels").on_hover_cursor(egui::CursorIcon::Grab);
                if !cancelled
                    && ui.input(|i| i.pointer.primary_pressed())
                    && pos.is_some_and(|p| {
                        hit.contains(p)
                            && ui.clip_rect().contains(p)
                            && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
                    })
                {
                    self.authoring.tangent_drag = Some(Drag {
                        layer: layer.id.clone(),
                        track: track.clone(),
                        index,
                        incoming,
                        session: snap.session_id,
                        revision: snap.revision,
                        axis,
                    });
                    self.authoring.graph_scrub = false;
                    self.authoring.graph_drag = None;
                    self.playing = false;
                    busy = true;
                }
                ui.painter().with_clip_rect(plot).line_segment(
                    [screen(frame, value), end],
                    egui::Stroke::new(1., Color32::from_rgb(120, 180, 220)),
                );
                ui.painter().with_clip_rect(plot).circle_stroke(
                    end,
                    4.,
                    egui::Stroke::new(1.5, Color32::from_rgb(120, 180, 220)),
                );
            }
        }
        (candidate, busy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tangent_drag_previews_then_commits_once_and_undo_restores() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.sync_fields();
        let layer = s.layer().unwrap();
        let property = layer.tracks[0].property.clone();
        let command = editor::interpolation(
            &s.session.snapshot().document,
            &layer.id,
            &property,
            "weighted",
        )
        .unwrap();
        s.apply(vec![command]);
        let layer = s.layer().unwrap();
        let track = layer
            .tracks
            .iter()
            .find(|t| t.property == property)
            .unwrap()
            .clone();
        s.select_property_keys(&layer.id, &property, false);
        let axis = 0;
        let component = |v: &serde_json::Value| {
            v.as_f64()
                .or_else(|| v.get(axis).and_then(|v| v.as_f64()))
                .unwrap()
        };
        let values: Vec<_> = track.keys.iter().map(|k| component(&k.value)).collect();
        let low = values.iter().copied().fold(f64::INFINITY, f64::min) - 1.;
        let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max) + 1.;
        let (start, span) = s.timeline_view(&s.session.snapshot().document);
        let fps = s.session.snapshot().document.composition().fps.seconds();
        let plot = Rect::from_min_max(egui::pos2(20., 20.), egui::pos2(820., 320.));
        let frame = (track.keys[0].time.seconds()
            + (track.keys[1].time.seconds() - track.keys[0].time.seconds()) / 3.)
            * fps;
        let p = egui::pos2(
            plot.left() + plot.width() * ((frame - start) / span) as f32,
            plot.bottom() - plot.height() * ((values[0] - low) / (high - low)) as f32,
        );
        let q = p + egui::vec2(25., -20.);
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 400.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    s.graph_tangents(ui, &layer, &track, plot, [low, high]);
                },
            );
            out.textures_delta.clear();
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        run(&mut s, vec![]);
        run(&mut s, vec![]);
        let revision = s.session.revision();
        run(&mut s, vec![egui::Event::PointerMoved(p), button(p, true)]);
        run(&mut s, vec![egui::Event::PointerMoved(q)]);
        assert_eq!(s.session.revision(), revision);
        assert!(s.authoring.tangent_drag.is_some());
        run(&mut s, vec![button(q, false)]);
        assert_eq!(s.session.revision(), revision + 1);
        assert!(s.authoring.tangent_drag.is_none());
        assert_ne!(s.layer().unwrap().tracks, layer.tracks);
        s.history(false);
        assert_eq!(s.layer().unwrap().tracks, layer.tracks);
    }
}
