use super::*;
#[derive(Default)]
pub struct Navigation {
    pub zoom: f32,
    pub pan: Vec2,
    pub drag: Option<(egui::Pos2, bool)>,
    pub viewport: Option<(Rect, egui::LayerId)>,
}
impl Navigation {
    pub fn show(&mut self, ui: &mut egui::Ui, texture: &egui::TextureHandle, tool: alpha::Tool) {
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
                        self.drag = Some((pos, true));
                    } else if button == egui::PointerButton::Primary {
                        if tool == alpha::Tool::Hand || ctx.input(|i| i.key_down(egui::Key::Space))
                        {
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
        let size = texture.size_vec2();
        let fit = (viewport.width() / size.x).min(viewport.height() / size.y);
        let target = Rect::from_center_size(viewport.center() + self.pan, size * fit * self.zoom);
        ui.painter()
            .with_clip_rect(viewport.intersect(ui.clip_rect()))
            .image(
                texture.id(),
                target,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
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
