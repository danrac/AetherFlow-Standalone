use super::*;
#[derive(Default)]
pub struct State {
    pub context: Option<(u64, String)>,
    pub zoom: f64,
    pub start: f64,
    pub vertical_offset: f32,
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
                vertical_offset: 0.,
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
                    } else if delta.x != 0. {
                        if let Some(ruler) = self.ux.timeline_ruler {
                            if ui
                                .ctx()
                                .pointer_hover_pos()
                                .is_some_and(|p| p.x >= ruler.left() && p.x <= ruler.right())
                            {
                                let (start, span) = self.timeline_view(doc);
                                self.time_view.start = (start
                                    - delta.x as f64 * span / ruler.width().max(1.) as f64)
                                    .clamp(0., frames - span);
                                ui.input_mut(|i| i.smooth_scroll_delta.x = 0.);
                                ui.ctx().request_repaint();
                            }
                        }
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
    #[test]
    fn timeline_bars_select_and_marquee_without_seeking_or_editing() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.frame = 10;
        s.deselect_layers();
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let run = |s: &mut Studio, mut events: Vec<egui::Event>, modifiers| {
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 650.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let doc = s.session.snapshot().document;
                    s.timeline_panel(ui, &ctx, &doc);
                },
            );
            out.textures_delta.clear();
            out
        };
        run(&mut s, vec![], egui::Modifiers::NONE);
        let output = run(&mut s, vec![], egui::Modifiers::NONE);
        let doc = s.session.snapshot().document;
        let points: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    t.galley
                        .text()
                        .contains("  –  ")
                        .then_some(t.pos + t.galley.size() * 0.5)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(points.len(), 2);
        let button = |pos, pressed, modifiers| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        for (i, p) in points.iter().enumerate() {
            let modifiers = if i == 0 {
                egui::Modifiers::NONE
            } else {
                egui::Modifiers::SHIFT
            };
            for pressed in [true, false] {
                run(
                    &mut s,
                    vec![
                        egui::Event::PointerMoved(*p),
                        button(*p, pressed, modifiers),
                    ],
                    modifiers,
                );
            }
            assert_eq!(s.selected_ids().len(), i + 1);
        }
        assert_eq!(s.frame, 10);
        assert_eq!(s.session.snapshot().document, doc);
        let start = points[1] + egui::vec2(-10., 55.);
        let end = points[0] + egui::vec2(10., -12.);
        run(
            &mut s,
            vec![
                egui::Event::PointerMoved(start),
                button(start, true, egui::Modifiers::NONE),
            ],
            egui::Modifiers::NONE,
        );
        run(
            &mut s,
            vec![egui::Event::PointerMoved(end)],
            egui::Modifiers::NONE,
        );
        run(
            &mut s,
            vec![button(end, false, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert_eq!(s.selected_ids().len(), 2);
        assert_eq!(s.frame, 10);
        assert_eq!(s.session.snapshot().document, doc);
    }
    #[test]
    fn background_deselect_and_axis_scrolling_are_independent() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events: Vec<egui::Event>, height: f32| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., height),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let doc = s.session.snapshot().document;
                    s.timeline_panel(ui, &ctx, &doc);
                },
            );
            out.textures_delta.clear();
        };
        run(&mut s, vec![], 650.);
        run(&mut s, vec![], 650.);
        let p = egui::pos2(90., 450.);
        assert!(!s.selected_ids().is_empty());
        run(&mut s, vec![egui::Event::PointerMoved(p)], 650.);
        run(
            &mut s,
            vec![egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            }],
            650.,
        );
        assert!(s.selected_ids().is_empty());
        run(
            &mut s,
            vec![egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
            650.,
        );
        let mut d = s.session.snapshot().document;
        for i in 0..30 {
            let mut layer = d.composition().layers[0].clone();
            layer.id = format!("scroll-layer-{i}");
            d.composition_mut().layer_order.push(layer.id.clone());
            d.composition_mut().layers.push(layer);
        }
        s.replace_project(d.clone());
        let d = s.session.snapshot().document;
        for l in &d.composition().layers {
            s.expanded_layers.insert(l.id.clone());
        }
        run(&mut s, vec![], 260.);
        run(&mut s, vec![], 260.);
        let wheel = |x, y| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            phase: egui::TouchPhase::Move,
            delta: egui::vec2(x, y),
            modifiers: Default::default(),
        };
        let p = egui::pos2(900., 190.);
        run(&mut s, vec![egui::Event::PointerMoved(p)], 260.);
        run(&mut s, vec![wheel(0., -100.)], 260.);
        assert!(
            s.time_view.vertical_offset > 0.,
            "Right time area must scroll the same layer list"
        );
        s.time_view.zoom = 4.;
        s.time_view.start = 10.;
        run(&mut s, vec![wheel(-100., 0.)], 260.);
        assert!(s.time_view.start > 10.);
        let start = s.time_view.start;
        run(
            &mut s,
            vec![egui::Event::PointerMoved(egui::pos2(90., 190.))],
            260.,
        );
        run(&mut s, vec![wheel(-100., 0.)], 260.);
        assert_eq!(s.time_view.start, start, "Layer controls must not pan time");
        assert_eq!(s.session.snapshot().document, d);
    }
}
