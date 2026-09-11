use super::*;
#[derive(Default)]
pub struct State {
    pub context: Option<(u64, String)>,
    pub zoom: f64,
    pub start: f64,
}
impl Studio {
    pub(super) fn timeline_view(&self, doc: &Document) -> (f64, f64) {
        let frames = editor::timeline_frames(doc).unwrap_or(1) as f64;
        let span = (frames / self.time_view.zoom.max(1.)).clamp(1., frames);
        (self.time_view.start.clamp(0., frames - span), span)
    }
    pub(super) fn timeline_navigation(&mut self, ui: &mut egui::Ui, doc: &Document) {
        let context = (
            self.session.snapshot().session_id,
            doc.composition().id.clone(),
        );
        if self.time_view.context.as_ref() != Some(&context) {
            self.time_view = State {
                context: Some(context),
                zoom: 1.,
                start: 0.,
            };
        }
        let frames = editor::timeline_frames(doc).unwrap_or(1) as f64;
        let hovered = ui.rect_contains_pointer(ui.max_rect());
        if hovered
            && !self.dialog_open()
            && self.key_drag.is_none()
            && self.clip_drag.is_none()
            && self.authoring.graph_drag.is_none()
        {
            for e in ui.input(|i| i.events.clone()) {
                if let egui::Event::MouseWheel {
                    delta, modifiers, ..
                } = e
                {
                    if modifiers.shift {
                        let delta = if delta.y != 0. { delta.y } else { delta.x };
                        let ruler = self.ux.timeline_ruler.unwrap_or(ui.max_rect());
                        let fraction = ui.ctx().pointer_hover_pos().map_or(0.5, |p| {
                            ((p.x - ruler.left()) / ruler.width().max(1.)).clamp(0., 1.) as f64
                        });
                        let (start, span) = self.timeline_view(doc);
                        let anchor = start + fraction * span;
                        self.time_view.zoom = (self.time_view.zoom.max(1.)
                            * (delta as f64 * 0.012).exp())
                        .clamp(1., frames);
                        let new_span = frames / self.time_view.zoom;
                        self.time_view.start =
                            (anchor - fraction * new_span).clamp(0., frames - new_span);
                        ui.input_mut(|i| {
                            i.smooth_scroll_delta = Vec2::ZERO;
                        });
                        ui.ctx().request_repaint();
                    }
                }
            }
        }
        if self.time_view.zoom > 1. {
            ui.horizontal(|ui| {
                if ui.small_button("Fit time").clicked() {
                    self.time_view.zoom = 1.;
                    self.time_view.start = 0.;
                }
                let (_, span) = self.timeline_view(doc);
                ui.add(
                    egui::Slider::new(&mut self.time_view.start, 0.0..=(frames - span).max(0.))
                        .show_value(false),
                )
                .on_hover_text(
                    "Pan the visible time range · Shift-scroll to zoom around the pointer",
                );
                ui.small(format!("{:.1}×", self.time_view.zoom));
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shift_wheel_preserves_pointer_time_and_drop_mapping() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        let ruler = Rect::from_min_size(egui::pos2(200., 100.), egui::vec2(600., 20.));
        s.ux.timeline_ruler = Some(ruler);
        let doc = s.session.snapshot().document;
        let frames = editor::timeline_frames(&doc).unwrap() as f64;
        let point = ruler.center();
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 400.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| s.timeline_navigation(ui, &doc),
            );
            out.textures_delta.clear();
        };
        run(&mut s, vec![]);
        run(&mut s, vec![egui::Event::PointerMoved(point)]);
        run(
            &mut s,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                delta: egui::vec2(0., 100.),
                modifiers: egui::Modifiers {
                    shift: true,
                    ..Default::default()
                },
            }],
        );
        let (start, span) = s.timeline_view(&doc);
        assert!(span < frames);
        assert!((start + span * 0.5 - frames * 0.5).abs() < 1e-6);
        assert_eq!(
            s.project_drop_frame(point, &doc),
            (frames * 0.5).round() as i64
        );
        assert_eq!(s.session.snapshot().document, doc);
    }
}
