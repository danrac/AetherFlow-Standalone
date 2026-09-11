use super::*;
#[derive(Clone, Copy)]
pub enum Icon {
    Pen,
    Points,
    Tangent,
    Safe,
    Thirds,
    Text,
    Select,
    Hand,
    Zoom,
    Rectangle,
    Ellipse,
    MaskRect,
    MaskEllipse,
    Orbit,
    Fit,
    Queue,
    Workspace,
    Save,
    Play,
    Pause,
    Collapse,
    Expand,
    Audio,
    Image,
    Video,
    Vector,
    Composition,
    Solid,
    Folder,
    Settings,
    Eye,
    EyeOff,
}
pub fn paint(ui: &egui::Ui, rect: Rect, icon: Icon, color: Color32) {
    let center = rect.center();
    let p = ui.painter();
    let s = egui::Stroke::new(1.4, color);
    let point = |x: f32, y: f32| center + egui::vec2(x, y);
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([point(a.0, a.1), point(b.0, b.1)], s);
    };
    match icon {
        Icon::Points => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-5., -8.),
                    point(-4., 7.),
                    point(0., 2.),
                    point(6., 2.),
                ],
                s,
            ));
        }
        Icon::Tangent => {
            line((-7., 5.), (0., -5.));
            line((0., -5.), (7., 5.));
            p.circle_filled(point(0., -5.), 2., color);
        }
        Icon::Pen => {
            p.add(egui::Shape::closed_line(
                vec![point(0., -8.), point(6., 3.), point(0., 7.), point(-6., 3.)],
                s,
            ));
            line((0., -7.), (0., 3.));
            p.circle_stroke(point(0., 3.), 2., s);
        }
        Icon::Safe => {
            for size in [16., 10.] {
                p.rect_stroke(
                    Rect::from_center_size(center, Vec2::splat(size)),
                    0.,
                    s,
                    egui::StrokeKind::Inside,
                );
            }
        }
        Icon::Thirds => {
            for v in [-3., 3.] {
                line((v, -8.), (v, 8.));
                line((-8., v), (8., v));
            }
        }
        Icon::Text => {
            line((-6., -7.), (6., -7.));
            line((0., -7.), (0., 7.));
            line((-3., 7.), (3., 7.));
        }
        Icon::Eye | Icon::EyeOff => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-8., 0.),
                    point(-4., -4.),
                    point(0., -5.),
                    point(4., -4.),
                    point(8., 0.),
                    point(4., 4.),
                    point(0., 5.),
                    point(-4., 4.),
                ],
                s,
            ));
            p.circle_stroke(center, 2.2, s);
            if matches!(icon, Icon::EyeOff) {
                line((-8., -7.), (8., 7.));
            }
        }
        Icon::Audio => {
            line((-3., -5.), (-3., 4.));
            line((-3., -5.), (5., -7.));
            line((5., -7.), (5., 2.));
            p.circle_filled(point(-5., 5.), 2.5, color);
            p.circle_filled(point(3., 3.), 2.5, color);
        }
        Icon::Image => {
            p.rect_stroke(
                Rect::from_center_size(center, egui::vec2(15., 12.)),
                1.,
                s,
                egui::StrokeKind::Inside,
            );
            line((-6., 4.), (-1., -1.));
            line((-1., -1.), (2., 2.));
            line((2., 2.), (5., -1.));
            p.circle_filled(point(-3., -3.), 1.3, color);
        }
        Icon::Video => {
            p.rect_stroke(
                Rect::from_center_size(center, egui::vec2(15., 13.)),
                1.,
                s,
                egui::StrokeKind::Inside,
            );
            for x in [-5., 5.] {
                for y in [-4., 0., 4.] {
                    p.circle_filled(point(x, y), 1., color);
                }
            }
        }
        Icon::Vector => {
            p.add(egui::Shape::closed_line(
                vec![point(0., -7.), point(6., 0.), point(0., 7.), point(-6., 0.)],
                s,
            ));
            for (x, y) in [(0., -7.), (6., 0.), (0., 7.), (-6., 0.)] {
                p.rect_filled(
                    Rect::from_center_size(point(x, y), Vec2::splat(3.)),
                    0.,
                    color,
                );
            }
        }
        Icon::Composition => {
            for delta in [-2., 2.] {
                p.rect_stroke(
                    Rect::from_center_size(center + Vec2::splat(delta), egui::vec2(11., 9.)),
                    1.,
                    s,
                    egui::StrokeKind::Inside,
                );
            }
        }
        Icon::Solid => {
            p.rect_filled(Rect::from_center_size(center, Vec2::splat(12.)), 1., color);
        }
        Icon::Folder => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-7., -5.),
                    point(-2., -5.),
                    point(0., -3.),
                    point(7., -3.),
                    point(7., 6.),
                    point(-7., 6.),
                ],
                s,
            ));
        }
        Icon::Settings => {
            p.circle_stroke(center, 5., s);
            p.circle_stroke(center, 1.5, s);
            for (x, y) in [(0., -1.), (1., 0.), (0., 1.), (-1., 0.)] {
                line((x * 5., y * 5.), (x * 8., y * 8.));
            }
        }
        Icon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![point(-4., -6.), point(6., 0.), point(-4., 6.)],
                color,
                egui::Stroke::NONE,
            ));
        }
        Icon::Pause => {
            line((-3., -6.), (-3., 6.));
            line((3., -6.), (3., 6.));
        }
        Icon::Collapse => {
            line((-2., -5.), (3., 0.));
            line((3., 0.), (-2., 5.));
        }
        Icon::Expand => {
            line((-5., -3.), (0., 2.));
            line((0., 2.), (5., -3.));
        }
        Icon::Select => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-5., -7.),
                    point(-5., 6.),
                    point(-1., 2.),
                    point(3., 7.),
                    point(5., 6.),
                    point(1., 1.),
                    point(7., 1.),
                ],
                s,
            ));
        }
        Icon::Hand => {
            p.add(egui::Shape::line(
                vec![
                    point(-6., 0.),
                    point(-6., -4.),
                    point(-3., -4.),
                    point(-3., -7.),
                    point(0., -7.),
                    point(0., -5.),
                    point(3., -5.),
                    point(3., -3.),
                    point(6., -3.),
                    point(6., 3.),
                    point(3., 7.),
                    point(-3., 7.),
                    point(-8., 1.),
                    point(-6., 0.),
                ],
                s,
            ));
        }
        Icon::Zoom => {
            p.circle_stroke(point(-2., -2.), 5., s);
            line((2., 2.), (7., 7.));
            line((-5., -2.), (1., -2.));
            line((-2., -5.), (-2., 1.));
        }
        Icon::Rectangle | Icon::MaskRect => {
            p.rect_stroke(
                Rect::from_center_size(center, egui::vec2(14., 11.)),
                1.,
                s,
                egui::StrokeKind::Inside,
            );
        }
        Icon::Ellipse | Icon::MaskEllipse => {
            p.add(egui::Shape::ellipse_stroke(center, egui::vec2(7., 5.5), s));
        }
        Icon::Orbit => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(0., -7.),
                    point(6., -3.),
                    point(6., 4.),
                    point(0., 8.),
                    point(-6., 4.),
                    point(-6., -3.),
                ],
                s,
            ));
            line((-6., -3.), (0., 1.));
            line((0., 1.), (6., -3.));
            line((0., 1.), (0., 8.));
        }
        Icon::Fit => {
            for (x, y) in [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)] {
                line((x * 7., y * 3.), (x * 7., y * 7.));
                line((x * 7., y * 7.), (x * 3., y * 7.));
            }
        }
        Icon::Queue => {
            for y in [-5., 0., 5.] {
                line((-3., y), (7., y));
                p.circle_filled(point(-7., y), 1.2, color);
            }
        }
        Icon::Workspace => {
            p.rect_stroke(
                Rect::from_center_size(center, egui::vec2(16., 13.)),
                1.,
                s,
                egui::StrokeKind::Inside,
            );
            line((-3., -6.), (-3., 6.));
            line((-3., 2.), (8., 2.));
        }
        Icon::Save => {
            p.rect_stroke(
                Rect::from_center_size(center, egui::vec2(14., 14.)),
                1.,
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_center_size(point(0., -4.), egui::vec2(7., 5.)),
                0.,
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_center_size(point(0., 4.), egui::vec2(8., 6.)),
                0.,
                s,
                egui::StrokeKind::Inside,
            );
        }
    }
    if matches!(icon, Icon::MaskRect | Icon::MaskEllipse) {
        for (x, y) in [(-7., -6.), (7., -6.), (-7., 6.), (7., 6.)] {
            p.rect_filled(
                Rect::from_center_size(point(x, y), Vec2::splat(3.)),
                0.,
                color,
            );
        }
    }
}
pub fn button(ui: &mut egui::Ui, icon: Icon, selected: bool, label: &str) -> egui::Response {
    let response = ui.add_sized([27., 25.], egui::Button::new("").selected(selected));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    paint(
        ui,
        response.rect,
        icon,
        if selected {
            Color32::from_rgb(220, 205, 255)
        } else {
            Color32::from_gray(178)
        },
    );
    response.on_hover_text(label)
}
pub fn property_row<R>(ui: &mut egui::Ui, label: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let width = ui.available_width();
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(2, 1))
        .show(ui, |ui| {
            ui.set_min_width((width - 10.).max(0.));
            ui.horizontal(|ui| {
                ui.add_sized(
                    [58., 18.],
                    egui::Label::new(label).halign(egui::Align::LEFT),
                );
                body(ui)
            })
            .inner
        })
        .inner
}

/// Shared scrub field: quiet at rest, with a fine underline and clear editing focus.
pub struct Number<'a>(egui::DragValue<'a>);
impl<'a> Number<'a> {
    pub fn new<N: egui::emath::Numeric>(value: &'a mut N) -> Self {
        Self(egui::DragValue::new(value))
    }
    pub fn speed(mut self, value: impl Into<f64>) -> Self {
        self.0 = self.0.speed(value);
        self
    }
    pub fn range<N: egui::emath::Numeric>(mut self, value: std::ops::RangeInclusive<N>) -> Self {
        self.0 = self.0.range(value);
        self
    }
    pub fn prefix(mut self, value: impl Into<egui::WidgetText>) -> Self {
        self.0 = self.0.prefix(value.into());
        self
    }
    pub fn suffix(mut self, value: impl Into<egui::WidgetText>) -> Self {
        self.0 = self.0.suffix(value.into());
        self
    }
}
impl egui::Widget for Number<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        ui.scope(|ui| {
            ui.spacing_mut().interact_size = egui::vec2(42., 18.);
            ui.spacing_mut().button_padding = egui::vec2(3., 0.);
            let visuals = ui.visuals_mut();
            visuals.button_frame = false;
            visuals.override_text_color = Some(Color32::from_rgb(190, 184, 225));
            visuals.extreme_bg_color = Color32::from_rgb(24, 26, 32);
            let response = ui.add(self.0);
            let color = if response.hovered() || response.has_focus() {
                Color32::from_rgb(160, 142, 218)
            } else {
                Color32::from_rgb(65, 67, 79)
            };
            ui.painter().hline(
                response.rect.x_range(),
                response.rect.bottom(),
                egui::Stroke::new(0.75, color),
            );
            response
        })
        .inner
    }
}

pub fn visibility(ui: &mut egui::Ui, visible: bool) -> egui::Response {
    let label = if visible {
        "Hide layer · currently visible / audio enabled"
    } else {
        "Show layer · currently hidden / audio muted"
    };
    let response = ui.add_sized([22., 22.], egui::Button::new("").frame(false));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    paint(
        ui,
        response.rect,
        if visible { Icon::Eye } else { Icon::EyeOff },
        if visible {
            Color32::from_gray(200)
        } else {
            Color32::from_gray(100)
        },
    );
    response.on_hover_text(label)
}
