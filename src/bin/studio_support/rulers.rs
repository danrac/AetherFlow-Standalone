use super::*;
const EXT: &str = "org.aetherflow.guides";
const WIDTH: f32 = 14.;
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Guide {
    axis: usize,
    value: f64,
}
pub struct State {
    pub rulers: bool,
    pub visible: bool,
    locked: bool,
    drag: Option<Drag>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            rulers: false,
            visible: true,
            locked: false,
            drag: None,
        }
    }
}
impl State {
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}
struct Drag {
    guide: Guide,
    index: Option<usize>,
    session: u64,
    revision: u64,
    composition: String,
}
pub(super) struct RulerInput<'a> {
    pub(super) scope: &'a str,
    pub(super) outer: Rect,
    pub(super) viewport: Rect,
    pub(super) origin: egui::Pos2,
    pub(super) scale: f32,
}
fn get_for(doc: &Document, scope: &str) -> Vec<Guide> {
    doc.extensions
        .get(EXT)
        .and_then(|v| v.get(scope))
        .and_then(|v| serde_json::from_value::<Vec<Guide>>(v.clone()).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|g| g.axis < 2 && g.value.is_finite() && g.value.abs() <= 1e7)
        .take(256)
        .collect()
}
#[cfg(test)]
fn get(doc: &Document) -> Vec<Guide> {
    get_for(doc, &doc.composition().id)
}
pub fn content(outer: Rect, rulers: bool) -> Rect {
    Rect::from_min_max(
        outer.min
            + if rulers {
                egui::vec2(
                    WIDTH.min((outer.width() - 1.).max(0.)),
                    WIDTH.min((outer.height() - 1.).max(0.)),
                )
            } else {
                Vec2::ZERO
            },
        outer.max,
    )
}
impl Studio {
    pub(super) fn guide_toolbar(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.snapshot().document;
        let scope = doc.composition().id.clone();
        self.guide_toolbar_scoped(ui, &scope);
    }

    pub(super) fn guide_toolbar_scoped(&mut self, ui: &mut egui::Ui, scope: &str) {
        if icons::button(
            ui,
            icons::Icon::Ruler,
            self.authoring.guides.rulers,
            "Rulers · Drag from top for horizontal guides, left for vertical guides",
        )
        .clicked()
        {
            self.authoring.guides.rulers = !self.authoring.guides.rulers;
        }
        let response = icons::button(
            ui,
            icons::Icon::Guides,
            self.authoring.guides.visible,
            "Show guides · Right-click for guide options",
        );
        if response.clicked() {
            self.authoring.guides.visible = !self.authoring.guides.visible;
        }
        response.context_menu(|ui| {
            ui.checkbox(&mut self.authoring.guides.locked, "Lock guides");
            if ui.button("Clear composition guides").clicked() {
                self.store_guides(scope, vec![]);
                ui.close();
            }
        });
    }
    fn store_guides(&mut self, scope: &str, guides: Vec<Guide>) {
        let mut doc = self.session.snapshot().document;
        let map = doc
            .extensions
            .entry(EXT.into())
            .or_insert_with(|| serde_json::json!({}));
        if !map.is_object() {
            *map = serde_json::json!({});
        }
        map[scope] = serde_json::to_value(guides).unwrap();
        self.replace_project(doc);
    }
    pub(super) fn ruler_input(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        outer: Rect,
        viewport: Rect,
        origin: egui::Pos2,
        scale: f32,
    ) -> bool {
        let scope = &doc.composition().id;
        self.ruler_input_scoped(
            ui,
            doc,
            RulerInput {
                scope,
                outer,
                viewport,
                origin,
                scale,
            },
        )
    }

    pub(super) fn ruler_input_scoped(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        input: RulerInput<'_>,
    ) -> bool {
        let RulerInput {
            scope,
            outer,
            viewport,
            origin,
            scale,
        } = input;
        if scale <= 0. || self.dialog_open() {
            self.authoring.guides.drag = None;
            return false;
        }
        let snap = self.session.snapshot();
        if self.authoring.guides.drag.as_ref().is_some_and(|d| {
            d.session != snap.session_id || d.revision != snap.revision || d.composition != scope
        }) {
            self.authoring.guides.drag = None;
        }
        let p = ui.input(|i| i.pointer.interact_pos());
        if self.authoring.guides.drag.is_none()
            && !self.authoring.guides.locked
            && !ui.input(|i| i.key_down(egui::Key::Space))
        {
            if let Some(p) =
                p.filter(|p| outer.contains(*p) && ui.ctx().layer_id_at(*p) == Some(ui.layer_id()))
            {
                let ruler = if self.authoring.guides.rulers
                    && p.x >= viewport.left()
                    && p.y < viewport.top()
                {
                    Some(1)
                } else if self.authoring.guides.rulers
                    && p.x < viewport.left()
                    && p.y >= viewport.top()
                {
                    Some(0)
                } else {
                    None
                };
                let guides = get_for(doc, scope);
                let index = if self.authoring.guides.visible
                    && self.alpha.tool == alpha::Tool::Select
                    && viewport.contains(p)
                {
                    guides.iter().position(|g| {
                        ((origin[g.axis] + g.value as f32 * scale) - p[g.axis]).abs() < 5.
                    })
                } else {
                    None
                };
                if ruler.is_some() || index.is_some() {
                    let axis = ruler.unwrap_or_else(|| guides[index.unwrap()].axis);
                    ui.ctx().set_cursor_icon(if axis == 0 {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::ResizeVertical
                    });
                    if ui.input(|i| i.pointer.primary_pressed()) && self.flush_fields() {
                        self.authoring.guides.visible = true;
                        self.authoring.guides.drag = Some(Drag {
                            guide: Guide {
                                axis,
                                value: ((p[axis] - origin[axis]) / scale).round() as f64,
                            },
                            index,
                            session: snap.session_id,
                            revision: self.session.revision(),
                            composition: scope.to_owned(),
                        });
                        self.playing = false;
                    }
                }
            }
        }
        if let Some(d) = &mut self.authoring.guides.drag {
            if ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
                self.authoring.guides.drag = None;
                return true;
            }
            if let Some(p) = p {
                d.guide.value = ((p[d.guide.axis] - origin[d.guide.axis]) / scale).round() as f64;
            }
            ui.ctx().request_repaint();
            if ui.input(|i| i.pointer.primary_released()) {
                let drag = self.authoring.guides.drag.take().unwrap();
                let mut guides = get_for(doc, scope);
                if let Some(i) = drag.index {
                    guides.remove(i);
                }
                if p.is_some_and(|p| viewport.contains(p))
                    && guides.len() < 256
                    && drag.guide.value.abs() <= 1e7
                {
                    guides.push(drag.guide);
                }
                // A new guide released outside the viewport is simply cancelled.
                if drag.index.is_some() || p.is_some_and(|p| viewport.contains(p)) {
                    self.store_guides(scope, guides);
                }
            }
            return true;
        }
        false
    }
    pub(super) fn paint_rulers(
        &self,
        ui: &egui::Ui,
        outer: Rect,
        viewport: Rect,
        origin: egui::Pos2,
        scale: f32,
    ) {
        if !self.authoring.guides.rulers || scale <= 0. {
            return;
        }
        let top = Rect::from_min_max(outer.min, egui::pos2(outer.right(), viewport.top()));
        let left = Rect::from_min_max(
            egui::pos2(outer.left(), viewport.top()),
            egui::pos2(viewport.left(), outer.bottom()),
        );
        for (axis, r) in [(0, top), (1, left)] {
            let paint = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
            paint.rect_filled(r, 0., Color32::from_rgb(25, 28, 34));
            let raw = 65. / scale;
            let power = 10f32.powf(raw.log10().floor());
            let step = [1., 2., 5., 10.]
                .into_iter()
                .map(|x| x * power)
                .find(|x| *x >= raw)
                .unwrap_or(power * 10.);
            let min = (viewport.min[axis] - origin[axis]) / scale;
            let max = (viewport.max[axis] - origin[axis]) / scale;
            for i in (min / step).floor() as i64..=(max / step).ceil() as i64 {
                let value = i as f32 * step;
                let pos = origin[axis] + value * scale;
                let p = if axis == 0 {
                    egui::pos2(pos, r.bottom())
                } else {
                    egui::pos2(r.right(), pos)
                };
                paint.line_segment(
                    [
                        p,
                        p - if axis == 0 {
                            egui::vec2(0., 5.)
                        } else {
                            egui::vec2(5., 0.)
                        },
                    ],
                    egui::Stroke::new(1., Color32::GRAY),
                );
                paint.text(
                    if axis == 0 {
                        egui::pos2(pos + 3., r.top() + 2.)
                    } else {
                        egui::pos2(r.left() + 1., pos + 2.)
                    },
                    egui::Align2::LEFT_TOP,
                    format!("{value:.0}"),
                    egui::FontId::monospace(if axis == 0 { 8. } else { 6.5 }),
                    Color32::LIGHT_GRAY,
                );
                for minor in 1..5 {
                    let q = pos + step * scale * minor as f32 / 5.;
                    let p = if axis == 0 {
                        egui::pos2(q, r.bottom())
                    } else {
                        egui::pos2(r.right(), q)
                    };
                    paint.line_segment(
                        [
                            p,
                            p - if axis == 0 {
                                egui::vec2(0., 3.)
                            } else {
                                egui::vec2(3., 0.)
                            },
                        ],
                        egui::Stroke::new(1., Color32::GRAY),
                    );
                }
            }
        }
    }
    pub(super) fn paint_user_guides(&self, ui: &egui::Ui, origin: egui::Pos2, scale: f32) {
        let doc = self.session.snapshot().document;
        let scope = doc.composition().id.clone();
        self.paint_user_guides_scoped(ui, &doc, &scope, origin, scale);
    }

    pub(super) fn paint_user_guides_scoped(
        &self,
        ui: &egui::Ui,
        doc: &Document,
        scope: &str,
        origin: egui::Pos2,
        scale: f32,
    ) {
        if !self.authoring.guides.visible {
            return;
        }
        let mut guides = get_for(doc, scope);
        if let Some(d) = &self.authoring.guides.drag {
            if let Some(i) = d.index {
                if i < guides.len() {
                    guides.remove(i);
                }
            }
            guides.push(d.guide.clone());
        }
        for g in guides {
            let p = origin[g.axis] + g.value as f32 * scale;
            let stroke = egui::Stroke::new(1., Color32::from_rgb(70, 210, 225));
            if g.axis == 0 {
                ui.painter().vline(p, ui.clip_rect().y_range(), stroke);
            } else {
                ui.painter().hline(ui.clip_rect().x_range(), p, stroke);
            }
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
        s.authoring.guides.rulers = true;
        s.sync_fields();
        s
    }
    fn button(p: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }
    fn frame(s: &mut Studio, ctx: &egui::Context, events: Vec<egui::Event>) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600., 400.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                let d = s.session.snapshot().document;
                let outer = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600., 400.));
                s.ruler_input(
                    ui,
                    &d,
                    outer,
                    content(outer, true),
                    egui::pos2(70., 60.),
                    2.,
                );
            },
        );
        out.textures_delta.clear();
    }
    fn drag(s: &mut Studio, ctx: &egui::Context, a: egui::Pos2, b: egui::Pos2) {
        frame(s, ctx, vec![egui::Event::PointerMoved(a), button(a, true)]);
        frame(s, ctx, vec![egui::Event::PointerMoved(b)]);
        frame(s, ctx, vec![button(b, false)]);
    }
    #[test]
    fn guides_create_move_remove_roundtrip_and_undo_without_affecting_render() {
        let mut s = studio();
        let ctx = egui::Context::default();
        frame(&mut s, &ctx, vec![]);
        let before = s.session.snapshot().document;
        let selected = s.selected.clone();
        drag(&mut s, &ctx, egui::pos2(200., 10.), egui::pos2(200., 160.));
        let d = s.session.snapshot().document;
        let guides = get(&d);
        assert_eq!(guides.len(), 1);
        assert_eq!((guides[0].axis, guides[0].value), (1, 50.));
        assert_eq!(s.selected, selected);
        let parsed = Document::parse(&d.serialize().unwrap()).unwrap();
        assert_eq!(get(&parsed)[0].value, 50.);
        assert_eq!(
            render::at_frame(&before, 0).unwrap().pixels,
            render::at_frame(&d, 0).unwrap().pixels
        );
        drag(&mut s, &ctx, egui::pos2(200., 160.), egui::pos2(200., 200.));
        assert_eq!(get(&s.session.snapshot().document)[0].value, 70.);
        s.history(false);
        assert_eq!(get(&s.session.snapshot().document)[0].value, 50.);
        drag(&mut s, &ctx, egui::pos2(10., 100.), egui::pos2(270., 100.));
        let guides = get(&s.session.snapshot().document);
        assert_eq!((guides[1].axis, guides[1].value), (0, 100.));
        drag(&mut s, &ctx, egui::pos2(270., 100.), egui::pos2(10., 100.));
        assert_eq!(get(&s.session.snapshot().document).len(), 1);
        s.history(false);
        assert_eq!(get(&s.session.snapshot().document).len(), 2);
    }
    #[test]
    fn locked_cancelled_and_outside_guides_do_not_modify_document() {
        let mut s = studio();
        let ctx = egui::Context::default();
        frame(&mut s, &ctx, vec![]);
        let before = s.session.snapshot().document;
        s.authoring.guides.locked = true;
        drag(&mut s, &ctx, egui::pos2(200., 10.), egui::pos2(200., 160.));
        assert_eq!(s.session.snapshot().document, before);
        s.authoring.guides.locked = false;
        drag(&mut s, &ctx, egui::pos2(200., 10.), egui::pos2(200., 450.));
        assert_eq!(s.session.snapshot().document, before);
        frame(&mut s, &ctx, vec![button(egui::pos2(200., 10.), true)]);
        frame(
            &mut s,
            &ctx,
            vec![
                egui::Event::PointerMoved(egui::pos2(200., 160.)),
                egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                },
            ],
        );
        assert!(!s.authoring.guides.dragging());
        assert_eq!(s.session.snapshot().document, before);
    }
}
