use super::*;
#[derive(Default)]
pub struct State {
    pub enabled: bool,
    pub full_view: Option<usize>,
    pub editor: editor_camera_ui::State,
    pub navigation: [view_navigation::Navigation; 4],
    pub focus: usize,
    pub rotate: bool,
    drag: Option<Drag>,
}
struct Drag {
    layer: Layer,
    view: usize,
    start: egui::Pos2,
    current: egui::Pos2,
    scale: f32,
    rotate: bool,
    axis: Option<usize>,
    mesh: bool,
    session: u64,
    revision: u64,
}
fn axes(view: usize) -> (usize, usize, usize) {
    match view {
        1 => (0, 1, 2),
        2 => (2, 1, 0),
        _ => (0, 2, 1),
    }
}
fn rotate(mut p: [f64; 3], r: [f64; 3]) -> [f64; 3] {
    for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
        let (s, c) = r[axis].to_radians().sin_cos();
        let x = p[a] * c - p[b] * s;
        p[b] = p[a] * s + p[b] * c;
        p[a] = x;
    }
    p
}
fn candidate(d: &Drag, time: Time) -> aetherflow_headless::document::ObjectTransform {
    let mut object = evaluate::object_transform(&d.layer, time).unwrap().unwrap();
    let delta = d.current - d.start;
    let (a, b, normal) = axes(d.view);
    if d.rotate {
        object.rotation[normal] += delta.x as f64 * 0.5;
    } else {
        let mut offset = [0.; 3];
        if d.axis.is_none_or(|x| x == a) {
            offset[a] = delta.x as f64 / d.scale as f64;
        }
        if d.axis.is_none_or(|x| x == b) {
            offset[b] = delta.y as f64 / d.scale as f64;
        }
        if !d.layer.spatial_coordinates && d.layer.camera.is_none() {
            let tr = evaluate::transform(&d.layer, time).unwrap();
            let (s, c) = tr.rotation.to_radians().sin_cos();
            let x = (offset[0] * c + offset[1] * s) / tr.scale[0];
            offset[1] = (-offset[0] * s + offset[1] * c) / tr.scale[1];
            offset[0] = x;
            if d.mesh {
                let unit = d.layer.size[0].min(d.layer.size[1]) * 0.32;
                offset[0] /= unit;
                offset[1] /= -unit;
                offset[2] /= unit * (tr.scale[0] * tr.scale[1]).sqrt();
            }
        }
        for (p, v) in object.position.iter_mut().zip(offset) {
            *p += v;
        }
    }
    object
}
impl Studio {
    pub(super) fn four_view_tools(&mut self, ui: &mut egui::Ui) {
        self.editor_camera_tools(ui);
        ui.separator();
        if self.layer().is_some_and(|l| l.camera.is_some()) {
            for (rotate, icon, label) in [
                (false, icons::Icon::Select, "Move camera"),
                (true, icons::Icon::Rotate, "Rotate camera"),
            ] {
                if icons::button(ui, icon, self.authoring.views.rotate == rotate, label).clicked() {
                    self.authoring.views.rotate = rotate;
                }
            }
        } else {
            self.gizmo_tools(ui);
            self.authoring.views.rotate = self.authoring.comp_gizmo.rotate;
        }
    }

    pub(super) fn four_views(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, doc: &Document) {
        let area = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        ui.allocate_rect(area, egui::Sense::hover());
        self.ux.viewer_rect = Some(area);
        self.ux.viewer_layer = Some(ui.layer_id());
        if self.authoring.views.drag.as_ref().is_some_and(|d| {
            d.session != self.session.snapshot().session_id || d.revision != self.session.revision()
        }) || ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.authoring.views.drag = None;
        }
        if let Some(d) = &mut self.authoring.views.drag {
            if let Some(p) = ctx.pointer_hover_pos() {
                d.current = p;
            }
        }
        let c = doc.composition();
        let time = self.time();
        let camera = c
            .layers
            .iter()
            .find(|l| l.camera.is_some() && self.selected_ids().contains(&l.id))
            .or_else(|| {
                c.layers
                    .iter()
                    .find(|l| l.camera.is_some() && evaluate::layer_active(l, time))
            });

        let interaction_view = self
            .authoring
            .views
            .drag
            .as_ref()
            .map(|d| d.view)
            .or_else(|| self.authoring.views.editor.drag.as_ref().map(|_| 0))
            .or_else(|| {
                self.authoring
                    .views
                    .navigation
                    .iter()
                    .position(|n| n.drag.is_some())
            });
        for view in 0..4 {
            if self.authoring.views.full_view.is_some_and(|v| v != view) {
                continue;
            }
            let min = area.min
                + egui::vec2(
                    (view % 2) as f32 * area.width() * 0.5,
                    (view / 2) as f32 * area.height() * 0.5,
                );
            let rect = if self.authoring.views.full_view.is_some() {
                area.shrink(2.)
            } else {
                Rect::from_min_size(min, area.size() * 0.5).shrink(2.)
            };
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, 0., Color32::from_rgb(15, 18, 23));
            painter.text(
                rect.min + egui::vec2(7., 5.),
                egui::Align2::LEFT_TOP,
                [
                    if self.authoring.views.editor.pilot.is_some() {
                        "Active Camera · PILOT"
                    } else if self.authoring.views.editor.enabled {
                        "Editor Perspective"
                    } else {
                        "Active Camera"
                    },
                    "Front · orthographic",
                    "Side · orthographic",
                    "Top · orthographic",
                ][view],
                egui::FontId::proportional(12.),
                Color32::LIGHT_GRAY,
            );
            let content = Rect::from_min_max(
                rect.min + egui::vec2(0., 24.),
                rect.max - egui::vec2(0., 20.),
            );
            let hovered = ctx
                .pointer_hover_pos()
                .is_some_and(|p| rect.contains(p) && ctx.layer_id_at(p) == Some(ui.layer_id()));
            if hovered && interaction_view.is_none_or(|active| active == view) {
                self.authoring.views.focus = view;
            }
            let navigating = if interaction_view.is_some_and(|active| active != view) {
                false
            } else if view == 0
                && (self.authoring.views.editor.enabled
                    || self.authoring.views.editor.pilot.is_some())
            {
                if self.gizmo_active() {
                    false
                } else {
                    self.editor_camera_input(ui, content)
                }
            } else if self.authoring.views.drag.is_none() && !self.gizmo_active() {
                self.authoring.views.navigation[view].interact(ui, content, self.alpha.tool)
            } else {
                false
            };
            if !(view == 0
                && (self.authoring.views.editor.enabled
                    || self.authoring.views.editor.pilot.is_some()))
                && hovered
                && self.authoring.views.focus == view
                && !ctx.egui_wants_keyboard_input()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F))
            {
                self.authoring.views.navigation[view] = Default::default();
            }
            if self.authoring.views.focus == view {
                painter.rect_stroke(
                    rect,
                    0.,
                    egui::Stroke::new(1.5, Color32::WHITE),
                    egui::StrokeKind::Inside,
                );
            }
            let expand_rect = Rect::from_min_size(
                egui::pos2(rect.right() - 54., rect.top()),
                egui::vec2(25., 22.),
            );
            let expand = ui.put(expand_rect, egui::Button::new(""));
            icons::paint(ui, expand_rect, icons::Icon::Thirds, Color32::LIGHT_GRAY);
            if expand
                .on_hover_text("Expand this viewport / restore four views")
                .clicked()
            {
                self.authoring.views.full_view = if self.authoring.views.full_view.is_some() {
                    None
                } else {
                    Some(view)
                };
            }
            let fit_rect = Rect::from_min_size(
                egui::pos2(rect.right() - 27., rect.top()),
                egui::vec2(26., 22.),
            );
            let fit = ui.put(fit_rect, egui::Button::new(""));
            icons::paint(ui, fit_rect, icons::Icon::Fit, Color32::LIGHT_GRAY);
            if fit.on_hover_text("Fit this view · F").clicked() {
                if view == 0
                    && (self.authoring.views.editor.enabled
                        || self.authoring.views.editor.pilot.is_some())
                {
                    self.frame_editor_camera(false);
                } else {
                    self.authoring.views.navigation[view] = Default::default();
                }
            }
            let zoom = self.authoring.views.navigation[view].zoom;
            let pan = self.authoring.views.navigation[view].pan;
            if view == 0 {
                let current = self.shown_editor == self.editor_view();
                let view_doc = match self.preview_camera_document(doc) {
                    Ok(doc) => doc,
                    Err(e) => {
                        painter.text(
                            content.left_top(),
                            egui::Align2::LEFT_TOP,
                            e.to_string(),
                            egui::FontId::proportional(11.),
                            Color32::YELLOW,
                        );
                        continue;
                    }
                };
                if !current {
                    painter.text(
                        content.left_top(),
                        egui::Align2::LEFT_TOP,
                        "Updating view…",
                        egui::FontId::proportional(11.),
                        Color32::GRAY,
                    );
                }

                if let Some(texture) = self.texture.as_ref().filter(|_| self.can_show_preview(doc))
                {
                    let scale = (content.width() / c.width as f32)
                        .min(content.height() / c.height as f32)
                        * zoom;
                    let size = egui::vec2(c.width as f32, c.height as f32) * scale;
                    let r = Rect::from_center_size(content.center() + pan, size);
                    painter.with_clip_rect(content).image(
                        texture.id(),
                        r,
                        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        Color32::WHITE,
                    );
                    self.paint_layer_bounds(
                        &painter.with_clip_rect(content),
                        &view_doc,
                        r.min,
                        scale,
                    );
                    for l in c
                        .layers
                        .iter()
                        .filter(|l| current && l.scene_3d && self.selected_ids().contains(&l.id))
                    {
                        if let Ok((vertices, edges, _)) =
                            aetherflow_headless::scene3d::selection_geometry(doc, l, time)
                        {
                            for edge in edges {
                                let p: Vec<_> = edge
                                    .iter()
                                    .filter_map(|i| {
                                        aetherflow_headless::scene3d::project_point(
                                            &view_doc,
                                            vertices[*i],
                                            time,
                                        )
                                        .ok()
                                        .flatten()
                                    })
                                    .map(|p| r.min + egui::vec2(p[0] as f32, p[1] as f32) * scale)
                                    .collect();
                                if p.len() == 2 {
                                    painter.with_clip_rect(content).line_segment(
                                        [p[0], p[1]],
                                        egui::Stroke::new(1.5, Color32::LIGHT_BLUE),
                                    );
                                }
                            }
                        }
                    }
                    let gizmo_busy = if current && !navigating {
                        self.projected_gizmo(ui, ctx, &view_doc, r.min, scale, content, 1, &|p| {
                            aetherflow_headless::scene3d::project_point(&view_doc, p, time)
                                .ok()
                                .flatten()
                                .map(|p| r.min + egui::vec2(p[0] as f32, p[1] as f32) * scale)
                        })
                    } else {
                        false
                    };
                    let response = ui.interact(
                        content,
                        ui.id().with("camera-view-select"),
                        egui::Sense::click(),
                    );
                    if response.clicked() && !navigating && current && !gizmo_busy {
                        if let Some(p) = response.interact_pointer_pos() {
                            let point = [
                                ((p.x - r.left()) / scale) as f64,
                                ((p.y - r.top()) / scale) as f64,
                            ];
                            if let Some(l) = c
                                .layer_order
                                .iter()
                                .rev()
                                .filter_map(|id| c.layers.iter().find(|l| &l.id == id))
                                .find(|l| {
                                    l.scene_3d
                                        && evaluate::layer_active(l, time)
                                        && self.hit_layer(&view_doc, l, point)
                                })
                            {
                                self.select_with_modifiers(&l.id, ctx.input(|i| i.modifiers));
                            } else {
                                self.deselect_layers();
                            }
                        }
                    }
                }
                if !self.authoring.views.editor.enabled
                    && camera.is_none()
                    && ui
                        .put(
                            Rect::from_center_size(content.center(), egui::vec2(120., 24.)),
                            egui::Button::new("Add Camera"),
                        )
                        .clicked()
                {
                    self.new_camera();
                }
                continue;
            }
            let (a, b, _) = axes(view);
            let focal = camera
                .and_then(|l| l.camera.as_ref())
                .map_or(c.width.max(c.height) as f64 * 1.5, |c| c.zoom);
            let center = [c.width as f64 * 0.5, c.height as f64 * 0.5, focal * 0.5];
            let scale = (content.width() / ((c.width.max(c.height) as f64 + focal) * 1.25) as f32)
                .min(content.height() / ((c.width.max(c.height) as f64 + focal) * 1.25) as f32)
                * zoom;
            let project = |p: [f64; 3]| {
                content.center()
                    + egui::vec2((p[a] - center[a]) as f32, (p[b] - center[b]) as f32) * scale
                    + pan
            };
            let mut picks = Vec::new();
            for l in c
                .layer_order
                .iter()
                .filter_map(|id| c.layers.iter().find(|l| &l.id == id))
            {
                if !l.scene_3d || l.camera.is_some() || !evaluate::layer_enabled(l, time) {
                    continue;
                }
                let mut shown = self.gizmo_candidate(l, ctx);
                if let Some(d) = self
                    .authoring
                    .views
                    .drag
                    .as_ref()
                    .filter(|d| d.layer.id == l.id)
                {
                    shown.object_transform = Some(candidate(d, time));
                    shown.tracks.retain(|t| !t.property.starts_with("object"));
                }
                if let Ok((vertices, edges, _pivot)) =
                    aetherflow_headless::scene3d::selection_geometry(doc, &shown, time)
                {
                    let points: Vec<_> = vertices.into_iter().map(project).collect();
                    let paint = painter.with_clip_rect(content);
                    let selected = self.selected_ids().contains(&l.id);
                    for [a, b] in edges {
                        paint.line_segment(
                            [points[a], points[b]],
                            egui::Stroke::new(
                                if selected { 1.8 } else { 1. },
                                if selected {
                                    Color32::LIGHT_BLUE
                                } else {
                                    Color32::from_gray(120)
                                },
                            ),
                        );
                    }
                    let bounds = points
                        .iter()
                        .fold(Rect::NOTHING, |r, p| {
                            r.union(Rect::from_center_size(*p, egui::Vec2::splat(1.)))
                        })
                        .expand(5.);
                    picks.push((l, bounds));
                }
            }
            let gizmo_busy = if !navigating {
                self.projected_gizmo(
                    ui,
                    ctx,
                    doc,
                    content.min,
                    scale,
                    content,
                    (view + 1) as u8,
                    &|p| Some(project(p)),
                )
            } else {
                false
            };
            if let Some(p) = ctx.pointer_hover_pos().filter(|p| content.contains(*p)) {
                if !navigating
                    && !gizmo_busy
                    && ctx.input(|i| i.pointer.primary_pressed())
                    && self.authoring.views.drag.is_none()
                {
                    // Leave existing gizmo hit targets to egui; pick cages elsewhere.
                    let near_gizmo = self.selected_ids().iter().any(|id| {
                        c.layers
                            .iter()
                            .find(|l| &l.id == id)
                            .and_then(|l| {
                                aetherflow_headless::scene3d::selection_geometry(doc, l, time).ok()
                            })
                            .is_some_and(|(_, _, pivot)| {
                                Rect::from_min_max(
                                    project(pivot)
                                        - egui::Vec2::splat(if self.authoring.views.rotate {
                                            38.
                                        } else {
                                            12.
                                        }),
                                    project(pivot) + egui::Vec2::splat(55.),
                                )
                                .contains(p)
                            })
                    });
                    if !near_gizmo {
                        if let Some((l, _)) = picks.iter().rev().find(|(_, r)| r.contains(p)) {
                            self.select_with_modifiers(&l.id, ctx.input(|i| i.modifiers));
                        } else {
                            self.deselect_layers();
                        }
                    }
                }
            }
            if let Some(camera) = camera {
                let object = self
                    .authoring
                    .views
                    .drag
                    .as_ref()
                    .filter(|d| d.layer.id == camera.id)
                    .map_or_else(
                        || evaluate::object_transform(camera, time).unwrap().unwrap(),
                        |d| candidate(d, time),
                    );
                let painter = painter.with_clip_rect(content);
                let origin = project(object.position);
                let stroke = egui::Stroke::new(1., Color32::from_rgb(235, 185, 85));
                let mut corners = vec![];
                for p in [
                    [-(c.width as f64) * 0.5, -(c.height as f64) * 0.5, -focal],
                    [c.width as f64 * 0.5, -(c.height as f64) * 0.5, -focal],
                    [c.width as f64 * 0.5, c.height as f64 * 0.5, -focal],
                    [-(c.width as f64) * 0.5, c.height as f64 * 0.5, -focal],
                ] {
                    let q = rotate(p, object.rotation);
                    let target = project([
                        q[0] + object.position[0],
                        q[1] + object.position[1],
                        q[2] + object.position[2],
                    ]);
                    painter.line_segment([origin, target], stroke);
                    corners.push(target);
                }
                corners.push(corners[0]);
                painter.add(egui::Shape::line(corners, stroke));
                painter.circle_filled(origin, 4., Color32::YELLOW);
                ui.painter().with_clip_rect(rect).text(
                    rect.left_bottom() + egui::vec2(6., -3.),
                    egui::Align2::LEFT_BOTTOM,
                    format!(
                        "AOV {:.1}° H / {:.1}° V · Shift-drag rotates",
                        2. * (c.width as f64 / (2. * focal)).atan().to_degrees(),
                        2. * (c.height as f64 / (2. * focal)).atan().to_degrees()
                    ),
                    egui::FontId::proportional(10.),
                    Color32::GRAY,
                );
                let response = ui.interact(
                    Rect::from_center_size(origin, egui::vec2(16., 16.)).intersect(content),
                    ui.id().with(("camera-pick", view)),
                    egui::Sense::click(),
                );
                if response.clicked() && !navigating {
                    self.select_layer(&camera.id);
                }
                if self.selected_ids().contains(&camera.id) && !navigating {
                    self.spatial_gizmo(ui, ctx, doc, camera, view, origin, content, scale, time);
                }
            }
        }
        if ctx.input(|i| i.pointer.primary_released()) {
            if let Some(d) = self.authoring.views.drag.take() {
                let next = candidate(&d, time);
                let properties = if d.rotate {
                    [
                        ("objectRotationX", next.rotation[0]),
                        ("objectRotationY", next.rotation[1]),
                        ("objectRotationZ", next.rotation[2]),
                    ]
                } else {
                    [
                        ("objectPositionX", next.position[0]),
                        ("objectPositionY", next.position[1]),
                        ("objectPositionZ", next.position[2]),
                    ]
                };
                self.apply(
                    properties
                        .into_iter()
                        .map(|(p, v)| {
                            editor::property(&d.layer, p, serde_json::json!(v), time, false)
                        })
                        .collect(),
                );
            }
        }
        if self.authoring.views.drag.is_some() {
            ctx.request_repaint();
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn spatial_gizmo(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        doc: &Document,
        layer: &Layer,
        view: usize,
        origin: egui::Pos2,
        content: Rect,
        scale: f32,
        _time: Time,
    ) {
        let (a, b, _) = axes(view);
        let painter = ui.painter().with_clip_rect(content);
        let mut begin = None;
        if self.authoring.views.rotate {
            painter.circle_stroke(
                origin,
                32.,
                egui::Stroke::new(2., Color32::from_rgb(230, 185, 90)),
            );
            painter.text(
                origin + egui::vec2(0., -37.),
                egui::Align2::CENTER_BOTTOM,
                format!("Rotate {}", ["X", "Y", "Z"][axes(view).2]),
                egui::FontId::proportional(11.),
                Color32::LIGHT_GRAY,
            );
            if ui
                .interact(
                    Rect::from_center_size(origin, egui::vec2(70., 70.)).intersect(content),
                    ui.id().with(("rotation-ring", &layer.id, view)),
                    egui::Sense::drag(),
                )
                .on_hover_text(
                    "Drag horizontally to rotate; each view controls its perpendicular axis",
                )
                .drag_started()
            {
                begin = Some(None);
            }
        }
        for (axis, dir) in [(a, egui::vec2(1., 0.)), (b, egui::vec2(0., 1.))]
            .into_iter()
            .filter(|_| !self.authoring.views.rotate)
        {
            let color = [
                Color32::LIGHT_RED,
                Color32::LIGHT_GREEN,
                Color32::LIGHT_BLUE,
            ][axis];
            let end = origin + dir * 42.;
            painter.arrow(origin, dir * 42., egui::Stroke::new(2., color));
            painter.text(
                end + egui::vec2(3., 3.),
                egui::Align2::LEFT_TOP,
                ["X", "Y", "Z"][axis],
                egui::FontId::monospace(11.),
                color,
            );
            let response = ui.interact(
                Rect::from_center_size(
                    origin + dir * 29.,
                    egui::vec2(
                        if axis == a { 34. } else { 12. },
                        if axis == a { 12. } else { 34. },
                    ),
                )
                .intersect(content),
                ui.id().with(("object-axis", &layer.id, view, axis)),
                egui::Sense::drag(),
            );
            if response.drag_started() {
                begin = Some(Some(axis));
            }
        }
        let response = ui.interact(
            Rect::from_center_size(origin, egui::vec2(16., 16.)).intersect(content),
            ui.id().with(("object-center", &layer.id, view)),
            egui::Sense::click_and_drag(),
        );
        if response.clicked() {
            self.select_layer(&layer.id);
        }
        if response.drag_started() {
            begin = Some(None);
        }
        if let Some(axis) = begin {
            if let Some(p) = ctx.input(|i| i.pointer.press_origin()) {
                self.select_layer(&layer.id);
                self.authoring.views.drag = Some(Drag {
                    layer: layer.clone(),
                    view,
                    start: p,
                    current: ctx.pointer_hover_pos().unwrap_or(p),
                    scale,
                    rotate: self.authoring.views.rotate || ctx.input(|i| i.modifiers.shift),
                    axis,
                    mesh: layer.source.as_ref().is_some_and(|id| {
                        doc.assets.iter().any(|a| &a.id == id && a.kind == "mesh")
                    }),
                    session: self.session.snapshot().session_id,
                    revision: self.session.revision(),
                });
                self.playing = false;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn four_views_keep_four_titles_and_camera_aov() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let (d, _) = aetherflow_headless::scene3d::add_camera(&editor::demo()).unwrap();
        s.session = Session::new(d.clone()).unwrap();
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 700.),
                )),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| s.four_views(ui, &ctx, &d));
            },
        );
        let labels: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    Some(t.galley.text().to_owned())
                } else {
                    None
                }
            })
            .collect();
        out.textures_delta.clear();
        assert!(labels.iter().any(|t| t == "Active Camera"));
        assert_eq!(
            labels.iter().filter(|t| t.contains("orthographic")).count(),
            3
        );
        assert_eq!(labels.iter().filter(|t| t.contains("AOV")).count(), 3);
    }
    #[test]
    fn camera_axis_drag_preserves_other_coordinates() {
        let (d, id) = aetherflow_headless::scene3d::add_camera(&editor::demo()).unwrap();
        let layer = d
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .clone();
        let base = layer.object_transform.clone().unwrap();
        let drag = Drag {
            layer,
            view: 2,
            start: egui::pos2(0., 0.),
            current: egui::pos2(50., 10.),
            scale: 0.5,
            rotate: false,
            axis: Some(2),
            mesh: false,
            session: 0,
            revision: 0,
        };
        let v = candidate(&drag, Time::new(0, 1).unwrap());
        assert_eq!(
            v.position,
            [base.position[0], base.position[1], base.position[2] + 100.]
        );
    }
}
