//! Shared graph presentation primitives. Domain adapters own the real document edits.
use super::*;
use std::collections::BTreeSet;

pub(super) fn navigation(
    ui: &egui::Ui,
    canvas: Rect,
    p: &egui::Painter,
    nav: &mut ([f32; 2], f32),
) -> (egui::Response, bool, egui::Pos2, f32) {
    let background = ui.interact(
        canvas,
        ui.id().with("background"),
        egui::Sense::click_and_drag(),
    );
    let hand =
        ui.input(|i| i.pointer.middle_down() || (i.modifiers.alt && i.key_down(egui::Key::Space)));
    if background.contains_pointer() {
        let scroll = ui.input(|i| i.smooth_scroll_delta);
        if !ui.input(|i| i.modifiers.shift) {
            if scroll.y != 0. {
                let old = nav.1;
                nav.1 = (old * (scroll.y * 0.005).exp()).clamp(old.min(0.3), 2.);
                if let Some(pointer) = ui.ctx().pointer_hover_pos() {
                    let local = pointer - canvas.min;
                    for axis in 0..2 {
                        nav.0[axis] = local[axis] - (local[axis] - nav.0[axis]) * nav.1 / old;
                    }
                }
            }
        } else {
            nav.0[0] += scroll.x;
            nav.0[1] += scroll.y;
        }
    }
    if hand && background.dragged() {
        let delta = ui.input(|i| i.pointer.delta());
        nav.0[0] += delta.x;
        nav.0[1] += delta.y;
    }
    let (pan, zoom) = *nav;
    let origin = canvas.min + egui::vec2(pan[0], pan[1]);
    let spacing = 24. * zoom;
    for (axis, pan_axis) in pan.iter().enumerate() {
        let length = if axis == 0 {
            canvas.width()
        } else {
            canvas.height()
        };
        for n in 0..=(length / spacing).ceil() as i32 {
            let offset = n as f32 * spacing + pan_axis.rem_euclid(spacing);
            let major = (n - (pan_axis / spacing).floor() as i32).rem_euclid(5) == 0;
            let stroke = egui::Stroke::new(0.5, Color32::from_gray(if major { 49 } else { 31 }));
            if axis == 0 {
                p.vline(canvas.left() + offset, canvas.y_range(), stroke);
            } else {
                p.hline(canvas.x_range(), canvas.top() + offset, stroke);
            }
        }
    }
    (background, hand, origin, zoom)
}
pub(super) fn node_header(
    ui: &egui::Ui,
    p: &egui::Painter,
    r: Rect,
    zoom: f32,
    id: &str,
    name: &str,
    selected: bool,
) -> egui::Response {
    node_header_reserved(ui,p,r,zoom,id,name,selected,0.)
}
/// Header with a disjoint trailing action region, so clicking a real tile
/// control can never start a move/selection or collide with the title.
pub(super) fn node_header_reserved(
    ui:&egui::Ui,p:&egui::Painter,r:Rect,zoom:f32,id:&str,name:&str,selected:bool,reserve:f32,
)->egui::Response{
    p.rect_filled(
        r,
        4.,
        if selected {
            Color32::from_rgb(49, 59, 69)
        } else {
            Color32::from_rgb(32, 36, 45)
        },
    );
    let header = Rect::from_min_size(r.min, egui::vec2(r.width(), 27. * zoom));
    p.rect_filled(header, 4., Color32::from_rgb(46, 52, 61));
    if selected {
        p.rect_stroke(
            r,
            4.,
            egui::Stroke::new(1.5, Color32::WHITE),
            egui::StrokeKind::Inside,
        );
    }
    let title_rect=Rect::from_min_max(header.min,egui::pos2((header.right()-reserve).max(header.left()),header.bottom()));
    let response = ui.interact(
        title_rect,
        ui.id().with((id, "header")),
        egui::Sense::click_and_drag(),
    );
    p.with_clip_rect(title_rect.intersect(p.clip_rect())).text(
        header.min + egui::vec2(8., 6.) * zoom,
        egui::Align2::LEFT_TOP,
        name.chars().take(24).collect::<String>(),
        egui::FontId::proportional(11. * zoom),
        Color32::WHITE,
    );
    response
}
pub(super) fn click_select(
    selected: &mut BTreeSet<String>,
    primary: &mut Option<String>,
    id: &str,
    modifiers: egui::Modifiers,
) {
    if modifiers.command || modifiers.ctrl || modifiers.shift {
        if !selected.remove(id) {
            selected.insert(id.to_owned());
        }
        *primary = selected
            .contains(id)
            .then(|| id.to_owned())
            .or_else(|| selected.iter().next().cloned());
    } else {
        selected.clear();
        selected.insert(id.to_owned());
        *primary = Some(id.to_owned());
    }
}
/// Current screen-space row anchor shared by visible ports, final links and
/// temporary forward/pulled wires in both normal and native MoGraph canvases.
pub(super) fn socket_anchor(rect:egui::Rect,row:usize,left:bool,zoom:f32)->egui::Pos2{
    egui::pos2(if left{rect.left()}else{rect.right()},rect.top()+(40.+row as f32*22.)*zoom)
}
pub(super) fn wire_curve(a: egui::Pos2, b: egui::Pos2, zoom: f32) -> [egui::Pos2; 4] {
    [
        a,
        a + egui::vec2(60. * zoom, 0.),
        b - egui::vec2(60. * zoom, 0.),
        b,
    ]
}
pub(super) fn wire_points(p: [egui::Pos2; 4]) -> Vec<egui::Pos2> {
    (0..=64)
        .map(|i| {
            let t = i as f32 / 64.;
            let u = 1. - t;
            egui::pos2(
                u * u * u * p[0].x
                    + 3. * u * u * t * p[1].x
                    + 3. * u * t * t * p[2].x
                    + t * t * t * p[3].x,
                u * u * u * p[0].y
                    + 3. * u * u * t * p[1].y
                    + 3. * u * t * t * p[2].y
                    + t * t * t * p[3].y,
            )
        })
        .collect()
}
pub(super) fn wire_distance(points: &[egui::Pos2], p: egui::Pos2) -> f32 {
    points
        .windows(2)
        .map(|s| {
            let d = s[1] - s[0];
            let t = ((p - s[0]).dot(d) / d.length_sq().max(0.0001)).clamp(0., 1.);
            p.distance(s[0] + d * t)
        })
        .fold(f32::INFINITY, f32::min)
}

/// Fit a finite graph-space bounding rectangle into the same navigable canvas.
pub(super) fn frame_all(
    canvas: Rect,
    rects: impl IntoIterator<Item = Rect>,
) -> Option<([f32; 2], f32)> {
    let bounds = rects.into_iter().reduce(|a, b| a.union(b))?;
    if !bounds.is_finite() || !canvas.is_finite() || canvas.width() <= 24. || canvas.height() <= 24.
    {
        return None;
    }
    let zoom = ((canvas.width() - 24.) / bounds.width().max(1.))
        .min((canvas.height() - 24.) / bounds.height().max(1.))
        .clamp(0.01, 2.);
    let pan = egui::vec2(canvas.width(), canvas.height()) * 0.5 - bounds.center().to_vec2() * zoom;
    Some(([pan.x, pan.y], zoom))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_frame_all_geometry_fits_wide_graph_without_scrollbars() {
        let canvas = Rect::from_min_size(egui::pos2(40., 20.), egui::vec2(340., 240.));
        let nodes = [
            Rect::from_min_size(egui::pos2(-80., 30.), egui::vec2(180., 84.)),
            Rect::from_min_size(egui::pos2(1800., 250.), egui::vec2(180., 62.)),
        ];
        let (pan, z) = frame_all(canvas, nodes).unwrap();
        for r in nodes {
            let a = canvas.min + egui::vec2(pan[0], pan[1]) + r.min.to_vec2() * z;
            let fit = Rect::from_min_size(a, r.size() * z);
            assert!(canvas.contains_rect(fit));
        }
    }
}

/// The normal Workflow library tile, shared by native typed graph adapters.
pub(super) fn library_card(ui: &mut egui::Ui, label: &str, category: &str) -> egui::Response {
    let button = egui::Button::new("")
        .left_text(label)
        .fill(Color32::from_rgb(38, 41, 53))
        .stroke(egui::Stroke::new(1., Color32::from_rgb(70, 72, 88)))
        .corner_radius(4.)
        .sense(egui::Sense::click_and_drag());
    // Nested Modeling cards must not create a wider unscrollable hit box.
    // The complete label remains in the hover help.
    let modeling=category=="Modeling";
    let width=if modeling{ui.available_width().min((ui.clip_rect().right()-ui.cursor().left()).max(1.))}else{ui.available_width()};
    let button=if modeling{button.truncate()}else{button};
    let response=ui.add_sized([width,32.],button);
    let accent = if category == "Inputs" {
        Color32::from_rgb(104, 187, 163)
    } else if category == "Outputs" {
        Color32::from_rgb(225, 177, 103)
    } else {
        Color32::from_rgb(112, 140, 160)
    };
    ui.painter().line_segment(
        [
            response.rect.left_top() + egui::vec2(1., 5.),
            response.rect.left_bottom() + egui::vec2(1., -5.),
        ],
        egui::Stroke::new(2., accent),
    );
    response
}
