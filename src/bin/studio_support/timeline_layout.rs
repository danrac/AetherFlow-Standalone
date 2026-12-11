use super::*;
const WORK_AREA: &str = "org.aetherflow.work-areas";

/// Timeline range metadata controls transport and export defaults, not rendered pixels.
pub(super) fn same_preview_content(before: &Document, after: &Document) -> bool {
    before.active_composition == after.active_composition
        && before.format == after.format
        && before.schema_version == after.schema_version
        && before.required_features == after.required_features
        && before.document_id == after.document_id
        && before.assets == after.assets
        && before.compositions == after.compositions
        && before
            .extensions
            .iter()
            .filter(|(key, _)| key.as_str() != WORK_AREA)
            .eq(after
                .extensions
                .iter()
                .filter(|(key, _)| key.as_str() != WORK_AREA))
}
pub(super) fn work_area(doc: &Document) -> (i64, i64) {
    let end = editor::timeline_frames(doc).unwrap_or(1).max(1) - 1;
    let value = doc
        .extensions
        .get(WORK_AREA)
        .and_then(|v| v.get(&doc.composition().id));
    let first = value
        .and_then(|v| v.get(0))
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .clamp(0, end);
    let last = value
        .and_then(|v| v.get(1))
        .and_then(|v| v.as_i64())
        .unwrap_or(end)
        .clamp(first, end);
    (first, last)
}
impl Studio {
    /// Separates the composition tab strip from the timeline controls below it.
    /// This is intentionally a visual-only boundary; the layer/time divider
    /// remains the draggable vertical control inside the timeline body.
    pub(super) fn timeline_header_divider(&mut self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(1.), 1.),
            egui::Sense::hover(),
        );
        ui.painter().line_segment(
            [rect.left_center(), rect.right_center()],
            egui::Stroke::new(1., Color32::from_rgb(67, 74, 86)),
        );
        ui.add_space(3.);
    }

    pub(super) fn timeline_divider(&mut self, ui: &mut egui::Ui) {
        let min = 24.;
        let max = (ui.available_width() - 32.).max(min);
        self.ux.prefs.timeline_width = self.ux.prefs.timeline_width.clamp(min, max);
        let x = ui.max_rect().left() + self.ux.prefs.timeline_width + 10.;
        let rect = Rect::from_min_max(
            egui::pos2(x - 3., ui.cursor().top()),
            egui::pos2(x + 3., ui.max_rect().bottom()),
        );
        let response = ui
            .interact(
                rect,
                ui.id().with("layer-time-divider"),
                egui::Sense::drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        ui.painter().line_segment(
            [rect.center_top(), rect.center_bottom()],
            egui::Stroke::new(1., Color32::from_gray(70)),
        );
        if response.dragged() {
            self.ux.prefs.timeline_width =
                (self.ux.prefs.timeline_width + response.drag_delta().x).clamp(min, max);
        }
    }
    pub(super) fn set_work_area(&mut self, doc: &Document, first: i64, last: i64) {
        self.playing = false;
        let mut document = doc.clone();
        let id = document.composition().id.clone();
        let map = document
            .extensions
            .entry(WORK_AREA.into())
            .or_insert_with(|| serde_json::json!({}));
        if !map.is_object() {
            *map = serde_json::json!({});
        }
        map[id] = serde_json::json!([first, last]);
        self.apply(vec![Command::ReplaceDocument { document }]);
    }
    pub(super) fn timeline_range_strip(&mut self, ui: &mut egui::Ui, doc: &Document, offset: f32) {
        let frames = editor::timeline_frames(doc).unwrap_or(1).max(1);
        let (view_start, view_span) = self.timeline_view(doc);
        let (mut first, mut last) = work_area(doc);
        if ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            self.authoring.work_drag = None;
        }
        if let Some((a, b, _)) = self.authoring.work_drag {
            first = a;
            last = b;
        }
        ui.horizontal(|ui| {
            ui.allocate_exact_size(egui::vec2(offset,20.),egui::Sense::hover());
            let (rect,response) = ui.allocate_exact_size(egui::vec2((ui.available_width()-if self.authoring.graph {45.} else {6.}).max(1.),20.),egui::Sense::click_and_drag());
            let painter=ui.painter().with_clip_rect(rect);
            let frame_at = |pointer_x: f32| (view_start + f64::from((pointer_x - rect.left()) / rect.width()) * view_span).round() as i64;
            let x = |f:i64| rect.left()+rect.width()*(f as f64-view_start) as f32/view_span as f32;
            painter.rect_filled(rect,0.,Color32::from_rgb(18,21,27));
            let visible_first = view_start.floor() as i64 - 1;
            let visible_last = (view_start + view_span).ceil() as i64 + 1;
            for (first_cached, last_cached) in preview::cached_ranges(
                self.preview_cache.cached_frames(),
                visible_first,
                visible_last,
            ) {
                let left = x(first_cached);
                painter.rect_filled(
                    Rect::from_min_max(
                        egui::pos2(left, rect.top()),
                        egui::pos2(x(last_cached + 1).max(left + 1.), rect.top() + 3.),
                    ),
                    0.,
                    Color32::from_rgb(87, 190, 136),
                );
            }
            let band = Rect::from_min_max(egui::pos2(x(first),rect.top()+7.),egui::pos2(x(last+1),rect.bottom()));
            painter.rect_filled(band,2.,Color32::from_rgb(70,76,95));
            for (edge, position) in [(0, band.left()), (1, band.right())] {
                let painted = Rect::from_center_size(egui::pos2(position, band.center().y), egui::vec2(5., band.height()));
                painter.rect_filled(painted, 1., Color32::from_rgb(162,173,201));
                let handle = ui.interact(painted.expand2(egui::vec2(3., 0.)).intersect(rect),
                    response.id.with(edge), egui::Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                if handle.drag_started() && !self.dialog_open() {
                    self.authoring.work_drag = Some((first,last,edge));
                }
                if let Some((a,b,active)) = self.authoring.work_drag.filter(|(_,_,active)| *active == edge) {
                    if let Some(p) = ui.input(|input| input.pointer.latest_pos()) {
                        let frame = frame_at(p.x);
                        self.authoring.work_drag = Some(if active == 0 {(frame.clamp(0,b),b,active)}
                            else {(a,(frame-1).clamp(a,frames-1),active)});
                    }
                    if handle.drag_stopped() {
                        let (a,b,_) = self.authoring.work_drag.take().unwrap();
                        self.set_work_area(doc,a,b);
                    }
                }
            }
            let press = ui.input(|i| i.pointer.press_origin().filter(|p| i.pointer.primary_pressed()
                && rect.contains(*p)
                && ![band.left(), band.right()].iter().any(|edge| (*edge - p.x).abs() <= 5.5 && p.y >= band.top())));
            if !self.dialog_open() && self.authoring.work_drag.is_none()
                && ((response.is_pointer_button_down_on() && press.is_some()) || response.dragged() || response.drag_stopped() || response.clicked())
                && self.flush_fields()
            {
                if let Some(p) = press.or_else(|| ui.input(|i| i.pointer.latest_pos())) {
                    self.playing = false;
                    self.frame = frame_at(p.x).clamp(0, frames - 1);
                    self.last_timeline_scrub = Some(Instant::now());
                    ui.ctx().request_repaint();
                }
            }
            painter.vline(x(self.frame), rect.y_range(), egui::Stroke::new(1.5, Color32::from_rgb(245,180,113)));
            response.clone().on_hover_text(format!("Work area: {first}–{last} (inclusive) · Click or drag to scrub · Drag handles to trim · Right-click for range commands\nGreen: cached frames; dark: not cached"));
            response.context_menu(|ui| {
                if ui.button("Set work area in at playhead").clicked() { self.set_work_area(doc,self.frame.min(last),last); ui.close(); }
                if ui.button("Set work area out at playhead").clicked() { self.set_work_area(doc,first,self.frame.max(first)); ui.close(); }
                if ui.button("Use full composition").clicked() { self.set_work_area(doc,0,frames-1); ui.close(); }
            });
        });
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
    fn divider_can_clip_columns_with_modes_visible() {
        let mut s = studio();
        s.ux.show_modes = true;
        s.ux.prefs.timeline_width = 35.;
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 450.),
                )),
                ..Default::default()
            },
            |ui| {
                let d = s.session.snapshot().document;
                s.timeline_panel(ui, &ctx, &d);
            },
        );
        assert_eq!(s.ux.prefs.timeline_width, 35.);
        assert!(s.ux.timeline_ruler.unwrap().left() < 100.);
        out.textures_delta.clear();
    }
    #[test]
    fn work_area_strip_seeks_on_press_and_scrubs_without_changing_range() {
        let mut studio = studio();
        let ctx = egui::Context::default();
        let mut run = |events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800., 100.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let doc = studio.session.snapshot().document;
                    studio.timeline_range_strip(ui, &doc, 80.);
                },
            );
            out.textures_delta.clear();
            let rect = out
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(shape) if shape.fill == Color32::from_rgb(18, 21, 27) => {
                        Some(shape.rect)
                    }
                    _ => None,
                })
                .unwrap();
            (rect, studio.frame, studio.session.revision())
        };
        let (rect, _, revision) = run(vec![]);
        let start = egui::pos2(rect.left() + rect.width() * 0.25, rect.center().y);
        let finish = egui::pos2(rect.left() + rect.width() * 0.75, rect.center().y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let (_, starting_frame, _) =
            run(vec![egui::Event::PointerMoved(start), button(start, true)]);
        assert!(starting_frame > 0);
        let (_, scrubbed_frame, _) = run(vec![egui::Event::PointerMoved(finish)]);
        assert!(scrubbed_frame > starting_frame);
        let (_, released, after) = run(vec![button(finish, false)]);
        assert_eq!(released, scrubbed_frame);
        assert_eq!(revision, after);
    }

    #[test]
    fn work_area_persists_undoes_and_defaults_export() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        s.set_work_area(&before, 12, 35);
        assert_eq!(work_area(&s.session.snapshot().document), (12, 35));
        s.dispatch("export", &egui::Context::default());
        assert_eq!((s.export_first, s.export_last), (12, 35));
        s.export_dialog = false;
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn shortened_composition_clamps_work_area_and_missing_defaults_full() {
        let mut d = editor::demo();
        let end = editor::timeline_frames(&d).unwrap() - 1;
        assert_eq!(work_area(&d), (0, end));
        let id = d.composition().id.clone();
        d.extensions
            .insert(WORK_AREA.into(), serde_json::json!({id:[end+10,end+20]}));
        assert_eq!(work_area(&d), (end, end));
    }
    #[test]
    fn graph_toggle_preserves_layer_names_columns_and_expanded_properties() {
        let mut s = studio();
        s.ux.property_filter = "position".into();
        s.expanded_layers.insert(s.selected.clone());
        let ctx = egui::Context::default();
        let mut samples = Vec::new();
        for graph in [false, false, true, true, false, false] {
            s.authoring.graph = graph;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 650.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let doc = s.session.snapshot().document;
                    s.timeline_panel(ui, &ctx, &doc);
                },
            );
            out.textures_delta.clear();
            let labels: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(t) = &shape.shape {
                        let text = t.galley.text();
                        ([
                            "Moving violet",
                            "Midnight background",
                            "Position X",
                            "Position Y",
                        ]
                        .contains(&text))
                        .then_some((text.to_owned(), t.pos))
                    } else {
                        None
                    }
                })
                .collect();
            samples.push(labels);
        }
        assert!(
            samples[1].len() >= 3,
            "expected layer and expanded property labels: {:?}",
            samples[1]
        );
        assert_eq!(samples[1], samples[3]);
        assert_eq!(samples[1], samples[5]);
    }
    #[test]
    fn split_graph_retains_layer_space_and_ruler_and_drop_target() {
        let mut s = studio();
        s.authoring.graph = true;
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 450.),
                )),
                ..Default::default()
            },
            |ui| {
                let doc = s.session.snapshot().document;
                s.timeline_panel(ui, &ctx, &doc);
            },
        );
        out.textures_delta.clear();
        assert!(s.authoring.graph_plot.unwrap().left() > 340.);
        assert!(s.timeline_drop.width() > 900.);
        assert_eq!(
            s.ux.timeline_ruler.unwrap().left(),
            s.authoring.graph_plot.unwrap().left()
        );
        out.textures_delta.clear();
    }
}
