use super::*;
pub struct Navigation {
    pub zoom: f32,
    pub pan: Vec2,
    pub drag: Option<(egui::Pos2, bool)>,
    pub viewport: Option<(Rect, egui::LayerId)>,
}
impl Default for Navigation {
    fn default() -> Self {
        Self {
            zoom: 1.,
            pan: Vec2::ZERO,
            drag: None,
            viewport: None,
        }
    }
}
impl Navigation {
    pub fn show_native(
        &mut self,
        ui: &mut egui::Ui,
        texture: egui::TextureId,
        size: Vec2,
        tool: alpha::Tool,
    ) {
        if self.zoom == 0. {
            self.zoom = 1.;
        }
        ui.horizontal(|ui| {
            if ui.small_button("Fit").clicked() {
                self.zoom = 1.;
                self.pan = Vec2::ZERO;
            }
            ui.small(format!("{:.0}%", self.zoom * 100.));
        });
        let (viewport, _) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.)),
            egui::Sense::hover(),
        );
        self.viewport = Some((viewport, ui.layer_id()));
        self.interact_inner(ui, viewport, tool, false);
        let fit = (viewport.width() / size.x).min(viewport.height() / size.y);
        let target = Rect::from_center_size(viewport.center() + self.pan, size * fit * self.zoom);
        let painter = ui
            .painter()
            .with_clip_rect(viewport.intersect(ui.clip_rect()));
        painter.rect_filled(viewport, 0., Color32::from_gray(16));
        let visible = target.intersect(viewport);
        if visible.is_positive() {
            let square = 12.;
            let start_x = ((visible.left() - target.left()) / square).floor() as i32;
            let start_y = ((visible.top() - target.top()) / square).floor() as i32;
            let end_x = ((visible.right() - target.left()) / square).ceil() as i32;
            let end_y = ((visible.bottom() - target.top()) / square).ceil() as i32;
            let checker = painter.with_clip_rect(visible.intersect(ui.clip_rect()));
            checker.rect_filled(visible, 0., Color32::from_gray(46));
            for y in start_y..end_y {
                for x in start_x..end_x {
                    if (x + y) % 2 == 0 {
                        let cell = Rect::from_min_size(
                            target.min + egui::vec2(x as f32 * square, y as f32 * square),
                            Vec2::splat(square),
                        );
                        checker.rect_filled(cell, 0., Color32::from_gray(63));
                    }
                }
            }
            painter.image(
                texture,
                target,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
            painter.rect_stroke(
                target,
                0.,
                egui::Stroke::new(1., Color32::from_gray(92)),
                egui::StrokeKind::Inside,
            );
        }
    }
    pub fn interact(&mut self, ui: &egui::Ui, viewport: Rect, tool: alpha::Tool) -> bool {
        self.interact_inner(ui, viewport, tool, true)
    }

    fn interact_inner(
        &mut self,
        ui: &egui::Ui,
        viewport: Rect,
        tool: alpha::Tool,
        space_hand: bool,
    ) -> bool {
        let space = space_hand && ui.input(|i| i.key_down(egui::Key::Space));
        if self.zoom == 0. {
            self.zoom = 1.;
        }
        self.viewport = Some((viewport, ui.layer_id()));
        let was_drag = self.drag.is_some();
        let ctx = ui.ctx();
        if let Some(pos) = ctx
            .pointer_hover_pos()
            .filter(|p| viewport.contains(*p) && ctx.layer_id_at(*p) == Some(ui.layer_id()))
        {
            let delta = ctx.input_mut(|i| {
                let d = i.smooth_scroll_delta.y;
                i.smooth_scroll_delta = Vec2::ZERO;
                d
            });
            self.zoom_at(viewport, pos, delta * 0.003);
        }
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers,
                    ..
                } if viewport.contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id()) => {
                    if button == egui::PointerButton::Middle {
                        self.drag = Some((pos, false));
                    } else if button == egui::PointerButton::Primary {
                        if tool == alpha::Tool::Hand || space {
                            self.drag = Some((pos, false));
                        } else if tool == alpha::Tool::Zoom {
                            self.zoom_at(viewport, pos, if modifiers.shift { -0.2 } else { 0.2 });
                        }
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some((previous, zoom)) = self.drag {
                        if zoom {
                            self.zoom_at(viewport, pos, (previous.y - pos.y) * 0.01);
                        } else {
                            self.pan += pos - previous;
                        }
                        self.drag = Some((pos, zoom));
                    }
                }
                egui::Event::PointerButton { pressed: false, .. }
                | egui::Event::WindowFocused(false) => self.drag = None,
                _ => (),
            }
        }
        was_drag || self.drag.is_some() || matches!(tool, alpha::Tool::Hand | alpha::Tool::Zoom)
    }
    fn zoom_at(&mut self, viewport: Rect, pos: egui::Pos2, delta: f32) {
        let old = self.zoom;
        self.zoom = (old * delta.exp()).clamp(0.1, 8.);
        let relative = pos - viewport.center();
        self.pan = relative - (relative - self.pan) * (self.zoom / old);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zoom_keeps_the_point_under_cursor_stationary_and_clamps() {
        let mut nav = Navigation {
            zoom: 1.,
            pan: egui::vec2(15., -7.),
            ..Default::default()
        };
        let viewport = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400., 300.));
        let pointer = egui::pos2(280., 110.);
        let before = (pointer - viewport.center() - nav.pan) / nav.zoom;
        nav.zoom_at(viewport, pointer, 0.7);
        let after = (pointer - viewport.center() - nav.pan) / nav.zoom;
        assert!((after - before).length() < 0.001);
        assert!(nav.zoom > 1.);
        nav.zoom_at(viewport, pointer, 100.);
        assert_eq!(nav.zoom, 8.);
        nav.zoom_at(viewport, pointer, -100.);
        assert_eq!(nav.zoom, 0.1);
    }
}
