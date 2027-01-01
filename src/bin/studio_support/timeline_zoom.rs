use super::*;
#[derive(Default)]
pub struct State {
    pub context: Option<(u64, String)>,
    pub zoom: f64,
    pub start: f64,
    pub vertical_offset: f32,
    pub outline_scroll: f32,
    pub scrub_drag: Option<timeline_layout::ScrubDrag>,
}
impl Studio {
    pub(super) fn timeline_view(&self, doc: &Document) -> (f64, f64) {
        let frames = editor::timeline_frames(doc).unwrap_or(1) as f64;
        let span = (frames / self.time_view.zoom.max(1.)).clamp(1., frames);
        (self.time_view.start.clamp(0., frames - span), span)
    }
    pub(super) fn timeline_zoom_controls(&mut self, ui: &mut egui::Ui, doc: &Document) {
        let frames = editor::timeline_frames(doc).unwrap_or(1) as f64;
        let old_zoom = self.time_view.zoom.max(1.);
        let mut zoom = old_zoom;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(old_zoom > 1., egui::Button::new("−"))
                .on_hover_text("Zoom out in time")
                .clicked()
            {
                zoom = old_zoom / 1.5;
            }
            ui.add_enabled_ui(frames > 1., |ui| {
                ui.spacing_mut().slider_width = 100.;
                ui.add(
                    egui::Slider::new(&mut zoom, 1.0..=frames)
                        .logarithmic(true)
                        .show_value(false),
                )
                .on_hover_text("Timeline zoom");
            });
            if ui
                .add_enabled(old_zoom < frames, egui::Button::new("+"))
                .on_hover_text("Zoom in in time")
                .clicked()
            {
                zoom = old_zoom * 1.5;
            }
            if ui
                .small_button("Fit")
                .on_hover_text("Show full composition duration")
                .clicked()
            {
                zoom = 1.;
            }
            if old_zoom > 1. && zoom == old_zoom {
                let (_, span) = self.timeline_view(doc);
                ui.spacing_mut().slider_width = 75.;
                ui.add(
                    egui::Slider::new(&mut self.time_view.start, 0.0..=frames - span)
                        .show_value(false),
                )
                .on_hover_text("Pan visible time range");
            }
        });
        if zoom != old_zoom {
            self.set_timeline_zoom(doc, zoom);
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn set_timeline_zoom(&mut self, doc: &Document, zoom: f64) {
        let frames = editor::timeline_frames(doc).unwrap_or(1).max(1) as f64;
        let (start, span) = self.timeline_view(doc);
        let playhead = self.frame as f64;
        let (anchor, fraction) = if (start..=start + span).contains(&playhead) {
            (playhead, (playhead - start) / span)
        } else {
            (start + span / 2., 0.5)
        };
        self.time_view.zoom = zoom.clamp(1., frames);
        let new_span = frames / self.time_view.zoom;
        self.time_view.start = (anchor - fraction * new_span).clamp(0., frames - new_span);
    }

    pub(super) fn sync_timeline_view_context(&mut self, doc: &Document) {
        let context = (
            self.session.snapshot().session_id,
            doc.composition().id.clone(),
        );
        if self.time_view.context.as_ref() != Some(&context) {
            self.timeline_scrub=false;
            self.time_view = State {
                context: Some(context),
                zoom: 1.,
                start: 0.,
                vertical_offset: 0.,
                outline_scroll: 0.,
                scrub_drag: None,
            };
        }
    }

    pub(super) fn timeline_navigation(&mut self, ui: &mut egui::Ui, doc: &Document) {
        self.sync_timeline_view_context(doc);
        let frames = editor::timeline_frames(doc).unwrap_or(1) as f64;
        let hovered = ui.rect_contains_pointer(ui.max_rect());
        if hovered
            && !self.dialog_open()
            && self.key_drag.is_none()
            && self.clip_drag.is_none()
            && self.time_view.scrub_drag.is_none()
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
        // Test the actual painted duration bars, not text that used to be
        // painted over them. Their fill, clip, geometry and hit targets remain.
        let ruler = s.ux.timeline_ruler.unwrap();
        let colors: Vec<_> = doc.composition().layers.iter().map(|l|
            workspace::layer_color(&doc, &l.id).gamma_multiply(if l.visible {0.65} else {0.25})
        ).collect();
        let mut points: Vec<_> = output.shapes.iter().filter_map(|paint| {
            let egui::Shape::Rect(rect) = &paint.shape else {return None};
            let center = rect.rect.center();
            ((rect.rect.height() - (timeline_columns::ROW_HEIGHT - 6.)).abs() < 0.01
                && rect.rect.width() > 95.
                && colors.contains(&rect.fill)
                && center.x >= ruler.left() && center.x <= ruler.right()
                && center.y > ruler.bottom()
                && paint.clip_rect.contains(center)).then_some(center)
        }).collect();
        points.sort_by(|a,b|a.y.total_cmp(&b.y));
        assert_eq!(points.len(), 2, "Both duration bars must remain painted");
        let assert_clean_bars = |output: &egui::FullOutput, ruler: Rect, doc: &Document| {
            let texts = output.shapes.iter().filter_map(|p| {
                let egui::Shape::Text(t) = &p.shape else {return None};
                Some((t.galley.text(), t.pos+t.galley.size()*0.5))
            }).collect::<Vec<_>>();
            assert!(!texts.iter().any(|(t,_)|t.contains("  –  ")),
                "Duration bars must not paint in/out frame or timecode ranges");
            for f in [0,editor::timeline_frames(doc).unwrap()] {
                let label=project_properties::frame_label(doc,f);
                assert!(texts.iter().any(|(t,p)|*t==label&&ruler.contains(*p)),
                    "Time ruler must still paint {label}");
            }
        };
        assert_clean_bars(&output,ruler,&doc);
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
        // Timecode mode previously drew the same ranges in a wider bar;
        // verify only ruler numbering remains in this display mode too.
        let mut timed=doc.clone();
        timed.extensions.insert("org.aetherflow.display".into(),serde_json::json!({"timecode":true}));
        s.replace_project(timed);
        run(&mut s,vec![],egui::Modifiers::NONE);
        let output=run(&mut s,vec![],egui::Modifiers::NONE);
        assert_clean_bars(&output,s.ux.timeline_ruler.unwrap(),&s.session.snapshot().document);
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
