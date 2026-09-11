use super::*;
use aetherflow_headless::document::{Mask, ProjectItem, Shape};
#[derive(Default)]
pub struct State {
    pub points: Vec<[f64; 2]>,
    pub target: Option<(String, Option<usize>)>,
    pub drawing: bool,
    pub drag: Option<(usize, bool)>,
    pub selected: Option<usize>,
    pub session: u64,
    pub revision: u64,
    pub vertices: std::collections::BTreeSet<usize>,
    pub point_drag: Option<point_editor::Drag>,
    pub marquee: Option<(egui::Pos2, egui::Pos2, bool)>,
    pub event_frame: Option<u64>,
    pub draft_redo: Vec<Vec<[f64; 2]>>,
    pub safe: bool,
    pub thirds: bool,
}
impl Studio {
    pub(super) fn pen_history(&mut self, redo: bool) -> bool {
        if !matches!(
            self.alpha.tool,
            alpha::Tool::Pen | alpha::Tool::Points | alpha::Tool::Tangent
        ) || !self.pen.drawing
        {
            return false;
        }
        self.pen.drag = None;
        if redo {
            if let Some(points) = self.pen.draft_redo.pop() {
                self.pen.points = points;
            }
        } else if !self.pen.points.is_empty() {
            self.pen.draft_redo.push(self.pen.points.clone());
            self.pen
                .points
                .truncate(self.pen.points.len().saturating_sub(3));
        }
        true
    }
    pub(super) fn sync_pen(&mut self) {
        if self.pen.drawing
            || !matches!(
                self.alpha.tool,
                alpha::Tool::Pen | alpha::Tool::Points | alpha::Tool::Tangent
            )
        {
            return;
        }
        let layer = self.layer();
        let needs_reload =
            self.pen.revision != self.session.revision()
                || self.pen.session != self.session.snapshot().session_id
                || self.pen.target.as_ref().is_none_or(|(id, _)| {
                    Some(id.as_str()) != layer.as_ref().map(|l| l.id.as_str())
                });
        if !needs_reload {
            return;
        }
        let old = self.pen.target.clone();
        self.pen.target = None;
        self.pen.point_drag = None;
        self.pen.marquee = None;
        self.pen.points.clear();
        self.pen.drag = None;
        if let Some(layer) = layer {
            let mask = old
                .filter(|(id, _)| id == &layer.id)
                .and_then(|(_, mask)| mask);
            if let Some(index) = mask.filter(|i| {
                layer
                    .masks
                    .get(*i)
                    .is_some_and(|m| m.shape.kind == "bezier")
            }) {
                self.edit_pen_path(&layer, Some(index));
            } else if layer.shape.as_ref().is_some_and(|s| s.kind == "bezier") {
                self.edit_pen_path(&layer, None);
            } else if let Some(index) = layer.masks.iter().position(|m| m.shape.kind == "bezier") {
                self.edit_pen_path(&layer, Some(index));
            }
        }
    }

    pub(super) fn edit_pen_path(&mut self, layer: &Layer, mask: Option<usize>) {
        let shape = mask
            .and_then(|i| layer.masks.get(i).map(|m| &m.shape))
            .or(layer.shape.as_ref());
        if let Some(shape) = shape.filter(|s| s.kind == "bezier") {
            self.pen.points = shape.points.clone();
            self.pen.target = Some((layer.id.clone(), mask));
            self.pen.drawing = false;
            self.pen.selected = Some(0);
            self.pen.session = self.session.snapshot().session_id;
            self.pen.revision = self.session.revision();
            if !matches!(self.alpha.tool, alpha::Tool::Points | alpha::Tool::Tangent) {
                self.alpha.tool = alpha::Tool::Points;
            }
            self.pen.vertices.clear();
            self.pen.vertices.insert(0);
        }
    }
    pub(super) fn commit_pen(&mut self) {
        if self.pen.points.len() < 6 {
            self.status = "A closed path needs at least two points".into();
            return;
        }
        if !self.flush_fields() {
            return;
        }
        if self.pen.session != self.session.snapshot().session_id
            || self.pen.revision != self.session.revision()
        {
            self.status = "Path edit cancelled because the document changed".into();
            self.pen.points.clear();
            return;
        }
        match commit_path(
            &self.session.snapshot().document,
            &self.pen.points,
            self.pen.target.clone(),
        ) {
            Ok((doc, target)) => {
                let selected = self.pen.vertices.clone();
                let active = self.pen.selected;
                let tool = self.alpha.tool;
                self.replace_project(doc);
                self.select_layer(&target.0);
                let layer = self.layer().unwrap();
                self.edit_pen_path(&layer, target.1);
                self.alpha.tool = if tool == alpha::Tool::Pen {
                    alpha::Tool::Points
                } else {
                    tool
                };
                self.pen.vertices = selected;
                self.pen.selected = active;
            }
            Err(e) => self.status = e,
        }
    }
    fn convert_path(&mut self, layer: &Layer, mask: Option<usize>) {
        let shape = mask
            .and_then(|i| layer.masks.get(i).map(|m| &m.shape))
            .or(layer.shape.as_ref());
        if let Some(shape) = shape {
            let path = aetherflow_headless::bezier::from_shape(shape);
            match commit_path(
                &self.session.snapshot().document,
                &path.points,
                Some((layer.id.clone(), mask)),
            ) {
                Ok((doc, target)) => {
                    self.replace_project(doc);
                    self.select_layer(&target.0);
                    let layer = self.layer().unwrap();
                    self.edit_pen_path(&layer, target.1);
                }
                Err(e) => self.status = e,
            }
        }
    }
    pub(super) fn pen_properties(&mut self, ui: &mut egui::Ui) {
        if self.pen.drawing {
            ui.horizontal(|ui| {
                ui.label(format!("{} path points", self.pen.points.len() / 3));
                if ui
                    .add_enabled(self.pen.points.len() >= 6, egui::Button::new("Close path"))
                    .clicked()
                {
                    self.commit_pen();
                }
            });
        }
        let Some(layer) = self.layer() else { return };
        if layer.shape.as_ref().is_some_and(|s| s.kind != "bezier")
            && ui.button("Convert shape to editable path").clicked()
        {
            self.convert_path(&layer, None);
        }
        for (i, m) in layer.masks.iter().enumerate() {
            if m.shape.kind != "bezier"
                && ui
                    .button(format!("Convert mask {} to editable path", i + 1))
                    .clicked()
            {
                self.convert_path(&layer, Some(i));
            }
        }
        if layer.shape.as_ref().is_some_and(|s| s.kind == "bezier")
            && ui.button("Edit Bézier shape").clicked()
        {
            self.edit_pen_path(&layer, None);
        }
        for (i, m) in layer.masks.iter().enumerate() {
            if m.shape.kind == "bezier"
                && ui.button(format!("Edit Bézier mask {}", i + 1)).clicked()
            {
                self.edit_pen_path(&layer, Some(i));
            }
        }
        if self
            .pen
            .target
            .as_ref()
            .is_none_or(|(id, _)| id != &layer.id)
        {
            return;
        }
        let Some(index) = self
            .pen
            .selected
            .filter(|i| i * 3 + 2 < self.pen.points.len())
        else {
            return;
        };
        egui::CollapsingHeader::new("Bézier point")
            .default_open(true)
            .show(ui, |ui| {
                ui.label(format!("Point {} · drag handles independently", index + 1));
                let anchor = self.pen.points[index * 3];
                let mut changed = false;
                for (offset, label) in [(1, "Incoming"), (2, "Outgoing")] {
                    let p = self.pen.points[index * 3 + offset];
                    let delta = [p[0] - anchor[0], p[1] - anchor[1]];
                    let mut length = delta[0].hypot(delta[1]);
                    let mut angle = delta[1].atan2(delta[0]).to_degrees();
                    ui.horizontal(|ui| {
                        ui.label(label);
                        changed |= ui
                            .add(
                                icons::Number::new(&mut length)
                                    .range(0.0..=100000.)
                                    .suffix(" px"),
                            )
                            .changed();
                        changed |= ui
                            .add(icons::Number::new(&mut angle).speed(0.5).suffix("°"))
                            .changed();
                    });
                    self.pen.points[index * 3 + offset] = [
                        anchor[0] + angle.to_radians().cos() * length,
                        anchor[1] + angle.to_radians().sin() * length,
                    ];
                }
                if changed {
                    self.commit_pen();
                }
                if ui.button("Corner point · zero handles").clicked() {
                    self.pen.points[index * 3 + 1] = anchor;
                    self.pen.points[index * 3 + 2] = anchor;
                    self.commit_pen();
                }
            });
    }
    pub(super) fn comp_guides(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let stroke = egui::Stroke::new(1., Color32::from_rgba_unmultiplied(230, 230, 230, 150));
        if self.pen.safe {
            for (inset, label) in [(0.05, "Action"), (0.1, "Title")] {
                let r = rect.shrink2(rect.size() * inset);
                painter.rect_stroke(r, 0., stroke, egui::StrokeKind::Inside);
                painter.text(
                    r.left_top() + egui::vec2(4., 3.),
                    egui::Align2::LEFT_TOP,
                    label,
                    egui::FontId::proportional(10.),
                    stroke.color,
                );
            }
        }
        if self.pen.thirds {
            for f in [1. / 3., 2. / 3.] {
                let x = rect.left() + rect.width() * f;
                let y = rect.top() + rect.height() * f;
                painter.line_segment(
                    [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                    stroke,
                );
                painter.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    stroke,
                );
            }
        }
    }
    pub(super) fn canvas_authoring(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        rect: Rect,
        scale: f32,
    ) {
        if self.dialog_open() {
            return;
        }
        let ctx = ui.ctx().clone();
        let hovered = |p: egui::Pos2| {
            rect.contains(p)
                && ui.clip_rect().contains(p)
                && ctx.layer_id_at(p) == Some(ui.layer_id())
        };
        if self.alpha.tool == alpha::Tool::Text {
            if ctx.input(|i| i.pointer.primary_pressed()) {
                if let Some(pos) = ctx.pointer_hover_pos().filter(|p| hovered(*p)) {
                    self.open_text_editor(false);
                    if let Some(layer) = self.layer() {
                        self.apply(vec![editor::property(
                            &layer,
                            "position",
                            serde_json::json!([
                                ((pos.x - rect.left()) / scale) as f64,
                                ((pos.y - rect.top()) / scale) as f64
                            ]),
                            self.time(),
                            false,
                        )]);
                    }
                    self.alpha.tool = alpha::Tool::Select;
                }
            }
            return;
        }
        if !matches!(
            self.alpha.tool,
            alpha::Tool::Pen | alpha::Tool::Points | alpha::Tool::Tangent
        ) {
            return;
        }
        if self.pen.session != self.session.snapshot().session_id {
            self.pen.points.clear();
            self.pen.target = None;
            self.pen.drag = None;
        }
        self.sync_pen();
        let matrix = self
            .pen
            .target
            .as_ref()
            .and_then(|(id, _)| doc.composition().layers.iter().find(|l| &l.id == id))
            .map(|l| parenting::world(doc, l, self.time()).unwrap())
            .unwrap_or(parenting::IDENTITY);
        let screen = |point: [f64; 2]| {
            let world = parenting::point(matrix, point);
            rect.min + egui::vec2(world[0] as f32, world[1] as f32) * scale
        };

        let events = if self.pen.event_frame == Some(ctx.cumulative_frame_nr()) {
            vec![]
        } else {
            self.pen.event_frame = Some(ctx.cumulative_frame_nr());
            ctx.input(|i| i.events.clone())
        };
        if matches!(self.alpha.tool, alpha::Tool::Points | alpha::Tool::Tangent) {
            self.point_tool_events(ui, doc, rect, scale, matrix, &events);
        } else {
            for event in events {
                match event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        ..
                    } if hovered(pos) => {
                        if self.pen.drawing
                            && self.pen.points.len() >= 6
                            && screen(self.pen.points[0]).distance(pos) < 12.
                        {
                            self.pen.drag = None;
                            self.commit_pen();
                            break;
                        }
                        let anchor_hit = (0..self.pen.points.len())
                            .step_by(3)
                            .find(|n| screen(self.pen.points[*n]).distance(pos) < 6.);
                        let handle = if !self.pen.drawing && anchor_hit.is_some() {
                            anchor_hit
                        } else if !self.pen.drawing {
                            self.pen
                                .selected
                                .and_then(|i| {
                                    [i * 3 + 1, i * 3 + 2].into_iter().find(|n| {
                                        *n < self.pen.points.len()
                                            && screen(self.pen.points[*n]).distance(pos) < 7.
                                    })
                                })
                                .or_else(|| {
                                    (0..self.pen.points.len())
                                        .step_by(3)
                                        .find(|n| screen(self.pen.points[*n]).distance(pos) < 8.)
                                })
                        } else {
                            None
                        };
                        if let Some(index) = handle {
                            self.pen.selected = Some(index / 3);
                            self.pen.drag = Some((index, false));
                        } else {
                            if !self.pen.drawing {
                                self.playing = false;
                                if !self.flush_fields() {
                                    return;
                                }
                                self.pen.points.clear();
                                self.pen.target = self
                                    .layer()
                                    .filter(|l| !l.scene_3d)
                                    .map(|l| (l.id, Some(l.masks.len())));
                                self.pen.drawing = true;
                                self.pen.session = self.session.snapshot().session_id;
                                self.pen.revision = self.session.revision();
                            }
                            if self.pen.points.len() >= 768 {
                                self.status = "Path limit: 256 points".into();
                                continue;
                            }
                            let newmatrix = self
                                .pen
                                .target
                                .as_ref()
                                .and_then(|(id, _)| {
                                    doc.composition().layers.iter().find(|l| &l.id == id)
                                })
                                .map(|l| parenting::world(doc, l, self.time()).unwrap())
                                .unwrap_or(parenting::IDENTITY);
                            let point = parenting::point(
                                parenting::inverse(newmatrix).unwrap(),
                                [
                                    ((pos.x - rect.left()) / scale) as f64,
                                    ((pos.y - rect.top()) / scale) as f64,
                                ],
                            );
                            self.pen.draft_redo.clear();
                            self.pen.points.extend([point, point, point]);
                            let index = self.pen.points.len() - 1;
                            self.pen.selected = Some(index / 3);
                            self.pen.drag = Some((index, true));
                        }
                    }
                    egui::Event::PointerMoved(pos) => {
                        if let Some((index, smooth)) = self.pen.drag {
                            let current = self
                                .pen
                                .target
                                .as_ref()
                                .and_then(|(id, _)| {
                                    doc.composition().layers.iter().find(|l| &l.id == id)
                                })
                                .map(|l| parenting::world(doc, l, self.time()).unwrap())
                                .unwrap_or(parenting::IDENTITY);
                            let p = parenting::point(
                                parenting::inverse(current).unwrap(),
                                [
                                    ((pos.x - rect.left()) / scale) as f64,
                                    ((pos.y - rect.top()) / scale) as f64,
                                ],
                            );
                            let base = index / 3 * 3;
                            if smooth {
                                let a = self.pen.points[base];
                                self.pen.points[base + 2] = p;
                                self.pen.points[base + 1] = [2. * a[0] - p[0], 2. * a[1] - p[1]];
                            } else if index.is_multiple_of(3) {
                                let old = self.pen.points[index];
                                for j in 0..3 {
                                    self.pen.points[base + j][0] += p[0] - old[0];
                                    self.pen.points[base + j][1] += p[1] - old[1];
                                }
                            } else {
                                self.pen.points[index] = p;
                            }
                        }
                    }
                    egui::Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        ..
                    } if self.pen.drag.take().is_some() && !self.pen.drawing => {
                        self.commit_pen();
                    }
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: true,
                        ..
                    } if self.pen.drawing => {
                        self.commit_pen();
                    }
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        pressed: true,
                        ..
                    } => {
                        self.pen.points.clear();
                        self.pen.drag = None;
                        self.pen.target = None;
                        self.pen.drawing = false;
                        self.alpha.tool = alpha::Tool::Select;
                    }
                    _ => (),
                }
            }
        }
        let current_doc = self.session.snapshot().document;
        let matrix = self
            .pen
            .target
            .as_ref()
            .and_then(|(id, _)| {
                current_doc
                    .composition()
                    .layers
                    .iter()
                    .find(|l| &l.id == id)
            })
            .map(|l| parenting::world(&current_doc, l, self.time()).unwrap())
            .unwrap_or(parenting::IDENTITY);
        let screen = |p: [f64; 2]| {
            let w = parenting::point(matrix, p);
            rect.min + egui::vec2(w[0] as f32, w[1] as f32) * scale
        };
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let vertices: Vec<_> = self.pen.points.chunks_exact(3).collect();
        for i in 0..vertices
            .len()
            .saturating_sub(if self.pen.drawing { 1 } else { 0 })
        {
            let a = vertices[i];
            let b = vertices[(i + 1) % vertices.len()];
            let points: Vec<_> = (0..=32)
                .map(|n| {
                    screen(aetherflow_headless::bezier::cubic(
                        a[0],
                        a[2],
                        b[1],
                        b[0],
                        n as f64 / 32.,
                    ))
                })
                .collect();
            painter.add(egui::Shape::line(
                points,
                egui::Stroke::new(1.5, Color32::from_rgb(190, 165, 255)),
            ));
        }
        if let Some((a, b, _)) = self.pen.marquee {
            painter.rect_stroke(
                Rect::from_two_pos(a, b),
                0.,
                egui::Stroke::new(1., Color32::LIGHT_BLUE),
                egui::StrokeKind::Inside,
            );
        }
        if self.pen.drawing && self.pen.points.len() >= 6 {
            let first = screen(self.pen.points[0]);
            if ctx
                .pointer_hover_pos()
                .is_some_and(|p| p.distance(first) < 12. && ui.clip_rect().contains(p))
            {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                painter.circle_stroke(first, 10., egui::Stroke::new(1.5, Color32::LIGHT_GREEN));
            }
        }
        for (i, v) in vertices.iter().enumerate() {
            let a = screen(v[0]);
            painter.rect_filled(
                Rect::from_center_size(a, Vec2::splat(7.)),
                1.,
                if self.pen.vertices.contains(&i) || self.pen.selected == Some(i) {
                    Color32::WHITE
                } else {
                    Color32::from_rgb(105, 130, 185)
                },
            );
            if self.pen.selected == Some(i) || self.pen.vertices.contains(&i) {
                for h in &v[1..] {
                    let p = screen(*h);
                    painter.line_segment([a, p], egui::Stroke::new(1., Color32::LIGHT_BLUE));
                    painter.circle_filled(p, 3., Color32::LIGHT_BLUE);
                }
            }
        }
    }
}
fn commit_path(
    doc: &Document,
    points: &[[f64; 2]],
    target: Option<(String, Option<usize>)>,
) -> Result<(Document, (String, Option<usize>)), String> {
    let mut next = doc.clone();
    editor::feature(&mut next, "bezier-paths.v1");
    editor::feature(&mut next, "shape-masks.v1");
    editor::feature(&mut next, "transform-2d.v1");
    let mut shape = Shape {
        kind: "bezier".into(),
        points: points.to_vec(),
    };
    if let Some((id, Some(index))) = target {
        let layer = next
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or("Mask layer missing")?;
        if index == layer.masks.len() {
            layer.masks.push(Mask {
                shape,
                inverted: false,
                enabled: true,
            });
        } else {
            layer.masks.get_mut(index).ok_or("Mask missing")?.shape = shape;
        }
        next.validate().map_err(|e| e.to_string())?;
        return Ok((next, (id, Some(index))));
    }
    let min = [
        points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
        points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min),
    ];
    let max = [
        points
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max),
        points
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max),
    ];
    for p in &mut shape.points {
        p[0] -= min[0];
        p[1] -= min[1];
    }
    let size = [(max[0] - min[0]).max(1.), (max[1] - min[1]).max(1.)];
    let mut layer = target
        .as_ref()
        .and_then(|(id, _)| doc.composition().layers.iter().find(|l| &l.id == id))
        .cloned()
        .unwrap_or_else(|| editor::blank().composition().layers[0].clone());
    if target.is_none() {
        layer.name = "Bézier shape".into();
        layer.position = min;
        layer.tracks.clear();
        layer.color_linear = [0.5, 0.2, 0.9, 1.];
    } else {
        layer.transform.anchor[0] -= min[0];
        layer.transform.anchor[1] -= min[1];
        for track in &mut layer.tracks {
            if track.property == "anchor" {
                for k in &mut track.keys {
                    let v: [f64; 2] = serde_json::from_value(k.value.clone()).unwrap();
                    k.value = serde_json::json!([v[0] - min[0], v[1] - min[1]]);
                }
            }
        }
    }
    layer.size = size;
    layer.shape = Some(shape.clone());
    if target.is_some() {
        if let Some(source) = layer
            .source
            .as_ref()
            .and_then(|id| doc.assets.iter().find(|a| &a.id == id))
        {
            layer.color_linear = source.color_linear;
        }
    }

    let reuse = if target.is_some() {
        layer.source.clone().filter(|id| {
            next.compositions
                .iter()
                .flat_map(|c| &c.layers)
                .filter(|l| l.source.as_ref() == Some(id))
                .count()
                == 1
        })
    } else {
        None
    };
    let source = reuse.unwrap_or_else(|| editor::unique_layer_id(&next));
    let asset = ProjectItem {
        id: source.clone(),
        name: layer.name.clone(),
        kind: "solid".into(),
        size,
        color_linear: layer.color_linear,
        shape: Some(shape),
        path: None,
        duration: None,
    };
    if let Some(old) = next.assets.iter_mut().find(|a| a.id == source) {
        *old = asset;
    } else {
        next.assets.push(asset);
    }
    layer.source = Some(source);
    editor::feature(&mut next, "project-items.v1");
    editor::feature(&mut next, "project-shapes.v1");
    if target.is_none() {
        layer.id = editor::unique_layer_id(&next);
        next.composition_mut().layer_order.push(layer.id.clone());
        next.composition_mut().layers.push(layer.clone());
    } else {
        *next
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == layer.id)
            .unwrap() = layer.clone();
    }
    next.validate().map_err(|e| e.to_string())?;
    Ok((next, (layer.id, None)))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn curve() -> Vec<[f64; 2]> {
        vec![
            [10., 10.],
            [10., 10.],
            [30., -5.],
            [60., 10.],
            [40., -5.],
            [70., 40.],
            [35., 60.],
            [55., 60.],
            [15., 60.],
        ]
    }
    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.sync_fields();
        s
    }
    fn input(s: &mut Studio, ctx: &egui::Context, events: Vec<egui::Event>) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(240., 240.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                let d = s.session.snapshot().document;
                s.canvas_authoring(
                    ui,
                    &d,
                    Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(240., 240.)),
                    1.,
                );
            },
        );
        out.textures_delta.clear();
    }
    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        }
    }
    fn click(s: &mut Studio, ctx: &egui::Context, p: egui::Pos2) {
        input(s, ctx, vec![egui::Event::PointerMoved(p), button(p, true)]);
        input(s, ctx, vec![button(p, false)]);
    }
    fn triangle() -> (Studio, egui::Context) {
        let mut s = studio();
        s.deselect_layers();
        s.alpha.tool = alpha::Tool::Pen;
        let ctx = egui::Context::default();
        input(&mut s, &ctx, vec![]);
        input(&mut s, &ctx, vec![]);
        for p in [
            egui::pos2(30., 30.),
            egui::pos2(130., 30.),
            egui::pos2(130., 130.),
        ] {
            click(&mut s, &ctx, p);
        }
        assert!(s.pen.drawing);
        assert_eq!(s.pen.points.len(), 9);
        click(&mut s, &ctx, egui::pos2(30., 30.));
        assert!(!s.pen.drawing);
        assert!(s.alpha.tool == alpha::Tool::Points);
        (s, ctx)
    }
    #[test]
    fn path_edit_preserves_source_color() {
        let (mut d, target) = commit_path(&editor::blank(), &curve(), None).unwrap();
        let layer = d
            .composition()
            .layers
            .iter()
            .find(|l| l.id == target.0)
            .unwrap();
        let source = layer.source.clone().unwrap();
        d.assets
            .iter_mut()
            .find(|a| a.id == source)
            .unwrap()
            .color_linear = [0.9, 0.1, 0.2, 1.];
        let points = d
            .composition()
            .layers
            .iter()
            .find(|l| l.id == target.0)
            .unwrap()
            .shape
            .as_ref()
            .unwrap()
            .points
            .clone();
        let (next, _) = commit_path(&d, &points, Some(target)).unwrap();
        assert_eq!(
            next.assets
                .iter()
                .find(|a| a.id == source)
                .unwrap()
                .color_linear,
            [0.9, 0.1, 0.2, 1.]
        );
    }
    #[test]
    fn close_path_then_marquee_move_two_vertices_and_undo() {
        let (mut s, ctx) = triangle();
        let before = s.session.snapshot().document;
        let a = egui::pos2(20., 20.);
        let b = egui::pos2(140., 45.);
        input(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(a), button(a, true)],
        );
        input(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(b), button(b, false)],
        );
        assert_eq!(s.pen.vertices, std::collections::BTreeSet::from([0, 1]));
        let p = egui::pos2(30., 30.);
        let q = egui::pos2(40., 50.);
        input(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(p), button(p, true)],
        );
        input(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(q), button(q, false)],
        );
        let d = s.session.snapshot().document;
        let l = s.layer().unwrap();
        let m = parenting::world(&d, &l, s.time()).unwrap();
        let points = &l.shape.as_ref().unwrap().points;
        assert_eq!(parenting::point(m, points[0]), [40., 50.]);
        assert_eq!(parenting::point(m, points[3]), [140., 50.]);
        assert_eq!(parenting::point(m, points[6]), [130., 130.]);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn convert_vertex_drag_creates_handles_click_removes_and_undo_restores() {
        let (mut s, ctx) = triangle();
        s.alpha.tool = alpha::Tool::Tangent;
        let p = egui::pos2(30., 30.);
        let q = egui::pos2(55., 40.);
        input(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(p), button(p, true)],
        );
        input(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(q), button(q, false)],
        );
        assert_ne!(s.pen.points[0], s.pen.points[1]);
        let curved = s.session.snapshot().document;
        click(&mut s, &ctx, p);
        assert_eq!(s.pen.points[0], s.pen.points[1]);
        assert_eq!(s.pen.points[0], s.pen.points[2]);
        s.history(false);
        assert_eq!(s.session.snapshot().document, curved);
    }
    #[test]
    fn enter_closes_two_point_curved_path() {
        let (mut s, ctx) = triangle();
        s.deselect_layers();
        s.alpha.tool = alpha::Tool::Pen;
        s.pen.target = None;
        s.pen.points.clear();
        for p in [egui::pos2(30., 40.), egui::pos2(120., 120.)] {
            click(&mut s, &ctx, p);
        }
        input(
            &mut s,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        assert!(!s.pen.drawing);
        assert_eq!(s.layer().unwrap().shape.unwrap().points.len(), 6);
    }
    #[test]
    fn edit_after_reselect_and_undo_redo_resynchronizes_handles() {
        let mut s = studio();
        let (doc, target) = commit_path(&s.session.snapshot().document, &curve(), None).unwrap();
        s.replace_project(doc);
        s.select_layer(&target.0);
        s.alpha.tool = alpha::Tool::Pen;
        s.sync_pen();
        assert_eq!(s.pen.target, Some(target.clone()));
        let before = s.pen.points.clone();
        s.pen.points[2][0] += 9.;
        s.commit_pen();
        let after = s.pen.points.clone();
        assert_ne!(after, before);
        s.history(false);
        assert_eq!(s.pen.points, before);
        s.history(true);
        assert_eq!(s.pen.points, after);
        s.history(false);
        s.history(false);
        assert!(s.pen.points.is_empty());
    }
    #[test]
    fn draft_undo_redo_does_not_undo_document() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        s.alpha.tool = alpha::Tool::Pen;
        s.pen.drawing = true;
        s.pen.points = curve();
        s.history(false);
        assert_eq!(s.pen.points.len(), 6);
        assert_eq!(s.session.snapshot().document, before);
        s.history(true);
        assert_eq!(s.pen.points, curve());
    }
    #[test]
    fn zero_length_handle_does_not_steal_anchor_drag() {
        let mut s = studio();
        let mut points = curve();
        points[1] = points[0];
        points[2] = points[0];
        let (d, target) = commit_path(&s.session.snapshot().document, &points, None).unwrap();
        s.replace_project(d);
        s.select_layer(&target.0);
        s.alpha.tool = alpha::Tool::Pen;
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(200., 200.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let d = s.session.snapshot().document;
                    s.canvas_authoring(
                        ui,
                        &d,
                        Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(200., 200.)),
                        1.,
                    );
                },
            );
            out.textures_delta.clear();
        };
        run(&mut s, vec![]);
        run(&mut s, vec![]);
        let p = egui::pos2(10., 10.);
        let q = egui::pos2(20., 20.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        run(&mut s, vec![egui::Event::PointerMoved(p), button(p, true)]);
        assert!(s.pen.point_drag.is_some());
        run(&mut s, vec![egui::Event::PointerMoved(q), button(q, false)]);
        let l = s.layer().unwrap();
        let d = s.session.snapshot().document;
        let w = parenting::point(
            parenting::world(&d, &l, s.time()).unwrap(),
            l.shape.as_ref().unwrap().points[0],
        );
        assert_eq!(w, [20., 20.]);
    }
    #[test]
    fn curved_shape_edits_reuse_source_preserve_world_anchor_and_undo() {
        let d = editor::blank();
        let (next, target) = commit_path(&d, &curve(), None).unwrap();
        let layer = next
            .composition()
            .layers
            .iter()
            .find(|l| l.id == target.0)
            .unwrap();
        let shape = layer.shape.as_ref().unwrap();
        assert_eq!(shape.kind, "bezier");
        let before = aetherflow_headless::parenting::point(
            aetherflow_headless::parenting::world(&next, layer, Time::new(0, 1).unwrap()).unwrap(),
            shape.points[0],
        );
        let mut points = shape.points.clone();
        points[1][0] -= 20.;
        let (edited, _) = commit_path(&next, &points, Some(target.clone())).unwrap();
        assert_eq!(edited.assets.len(), next.assets.len());
        let l = edited
            .composition()
            .layers
            .iter()
            .find(|l| l.id == target.0)
            .unwrap();
        let after = aetherflow_headless::parenting::point(
            aetherflow_headless::parenting::world(&edited, l, Time::new(0, 1).unwrap()).unwrap(),
            l.shape.as_ref().unwrap().points[0],
        );
        assert_eq!(before, after);
        let mut session = Session::new(next.clone()).unwrap();
        session
            .apply(0, &[Command::ReplaceDocument { document: edited }])
            .unwrap();
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, next);
    }
    #[test]
    fn mask_uses_layer_coordinates_and_invalid_cubics_are_rejected() {
        let d = editor::blank();
        let id = d.composition().layers[0].id.clone();
        let (next, _) = commit_path(&d, &curve(), Some((id, Some(0)))).unwrap();
        assert_eq!(next.composition().layers[0].masks[0].shape.points, curve());
        assert!(commit_path(&d, &curve()[..8], None).is_err());
        let mut malformed = next;
        malformed
            .required_features
            .retain(|f| f != "bezier-paths.v1");
        assert!(malformed.validate().is_err());
    }
}
