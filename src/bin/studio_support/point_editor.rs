use super::*;
const MAX_PATH_ANCHORS: usize = 256;
const SEGMENT_HIT_RADIUS: f32 = 9.0;

fn lerp(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn cubic_point(points: &[[f64; 2]], segment: usize, next: usize, t: f64) -> [f64; 2] {
    let p0 = points[segment * 3];
    let p1 = points[segment * 3 + 2];
    let p2 = points[next * 3 + 1];
    let p3 = points[next * 3];
    let a = lerp(p0, p1, t);
    let b = lerp(p1, p2, t);
    let c = lerp(p2, p3, t);
    let d = lerp(a, b, t);
    let e = lerp(b, c, t);
    lerp(d, e, t)
}

fn split_cubic(points: &mut Vec<[f64; 2]>, segment: usize, next: usize, t: f64) -> usize {
    let p0 = points[segment * 3];
    let p1 = points[segment * 3 + 2];
    let p2 = points[next * 3 + 1];
    let p3 = points[next * 3];
    let q0 = lerp(p0, p1, t);
    let q1 = lerp(p1, p2, t);
    let q2 = lerp(p2, p3, t);
    let r0 = lerp(q0, q1, t);
    let r1 = lerp(q1, q2, t);
    let s = lerp(r0, r1, t);
    points[segment * 3 + 2] = q0;
    points[next * 3 + 1] = q2;
    let index = if next == 0 {
        points.extend([s, r0, r1]);
        points.len() / 3 - 1
    } else {
        points.splice(next * 3..next * 3, [s, r0, r1]);
        next
    };
    index
}

fn closest_t_on_cubic(
    points: &[[f64; 2]],
    segment: usize,
    next: usize,
    cursor: egui::Pos2,
    screen: &impl Fn([f64; 2]) -> egui::Pos2,
) -> (f32, f64) {
    const SAMPLES: usize = 64;
    let distance_sq = |t: f64| screen(cubic_point(points, segment, next, t)).distance_sq(cursor);
    let mut best_t = 0.0;
    let mut best_distance = f32::INFINITY;
    for index in 0..=SAMPLES {
        let t = index as f64 / SAMPLES as f64;
        let distance = distance_sq(t);
        if distance < best_distance {
            best_distance = distance;
            best_t = t;
        }
    }
    let best_index = (best_t * SAMPLES as f64).round() as usize;
    let mut low = best_index.saturating_sub(1) as f64 / SAMPLES as f64;
    let mut high = (best_index + 1).min(SAMPLES) as f64 / SAMPLES as f64;
    // Refine only the hit-test parameter. The inserted vertex itself is created
    // from the original controls with de Casteljau, so the curve is not sampled
    // or approximated when the document geometry changes.
    const PHI: f64 = 0.618_033_988_749_894_8;
    let mut left = high - (high - low) * PHI;
    let mut right = low + (high - low) * PHI;
    let mut left_distance = distance_sq(left);
    let mut right_distance = distance_sq(right);
    for _ in 0..20 {
        if left_distance <= right_distance {
            high = right;
            right = left;
            right_distance = left_distance;
            left = high - (high - low) * PHI;
            left_distance = distance_sq(left);
        } else {
            low = left;
            left = right;
            left_distance = right_distance;
            right = low + (high - low) * PHI;
            right_distance = distance_sq(right);
        }
    }
    for t in [low, high, left, right, best_index as f64 / SAMPLES as f64] {
        let distance = distance_sq(t);
        if distance < best_distance {
            best_distance = distance;
            best_t = t;
        }
    }
    let refined_t = (low + high) * 0.5;
    if distance_sq(refined_t) < best_distance {
        (distance_sq(refined_t), refined_t)
    } else {
        (best_distance, best_t)
    }
}

fn closest_path_segment(
    points: &[[f64; 2]],
    closed: bool,
    cursor: egui::Pos2,
    screen: &impl Fn([f64; 2]) -> egui::Pos2,
) -> Option<(usize, f64)> {
    let anchors = points.len() / 3;
    if anchors < 2 {
        return None;
    }
    let segments = if closed {
        anchors
    } else {
        anchors.saturating_sub(1)
    };
    (0..segments)
        .map(|segment| {
            let next = (segment + 1) % anchors;
            let (distance, t) = closest_t_on_cubic(points, segment, next, cursor, screen);
            (distance, segment, t)
        })
        .filter(|(distance, _, t)| {
            *distance <= SEGMENT_HIT_RADIUS * SEGMENT_HIT_RADIUS && *t > 1e-4 && *t < 1. - 1e-4
        })
        .min_by(|left, right| left.0.total_cmp(&right.0))
        .map(|(_, segment, t)| (segment, t))
}

#[derive(Clone)]
pub struct Drag {
    index: usize,
    origin: egui::Pos2,
    // A playhead or transform change mid-gesture must never use a
    // different affine inverse for the already sampled source points.
    matrix: parenting::Matrix,
    points: Vec<[f64; 2]>,
    convert: bool,
    pub(super) moved: bool,
}
impl Studio {
    pub(super) fn point_editor_has_composition_target(&self) -> bool {
        if !self.pen.target.as_ref().is_some_and(|(target, _)| {
            self.ux.hover_panel == "Composition"
                && !self.ux.project_focus
                && matches!(self.alpha.tool, alpha::Tool::Points | alpha::Tool::Tangent)
                && self.layer().is_some_and(|layer| layer.id == *target)
        }) {
            return false;
        }
        true
    }

    pub(super) fn point_editor_has_canvas_focus(&self, ctx: &egui::Context) -> bool {
        if !self.point_editor_has_composition_target() {
            return false;
        }
        ctx.input(|input| input.pointer.hover_pos())
            .is_some_and(|pos| {
                self.ux.viewer_rect.is_some_and(|rect| rect.contains(pos))
                    && ctx.layer_id_at(pos) == self.ux.viewer_layer
            })
    }

    fn point_path_is_current(&self) -> bool {
        self.pen.target.is_some()
            && self.pen.session == self.session.snapshot().session_id
            && self.pen.revision == self.session.revision()
    }

    pub(super) fn point_path_closed(&self) -> bool {
        let Some((layer_id, mask)) = &self.pen.target else {
            return true;
        };
        if mask.is_some() {
            return true;
        }
        let snapshot = self.session.snapshot();
        snapshot
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| &layer.id == layer_id)
            .filter(|layer| layer.path_style.is_some())
            .and_then(|layer| layer.source.as_ref())
            .and_then(|source| {
                snapshot
                    .document
                    .assets
                    .iter()
                    .find(|asset| &asset.id == source)
            })
            .and_then(|asset| asset.path_geometry.as_ref())
            .is_none_or(|path| path.closed)
    }

    pub(super) fn insert_point_on_segment(&mut self, segment: usize, t: f64) {
        if self.mask_path_animation_active() {
            self.status = "Remove path animation before changing its point count".into();
            return;
        }
        if !self.point_path_is_current() {
            self.status = "Path edit cancelled because the document changed".into();
            return;
        }
        let anchors = self.pen.points.len() / 3;
        if anchors >= MAX_PATH_ANCHORS {
            self.status = format!("Path limit: {MAX_PATH_ANCHORS} points");
            return;
        }
        let original_points = self.pen.points.clone();
        let original_vertices = self.pen.vertices.clone();
        let original_selected = self.pen.selected;
        let next = (segment + 1) % anchors;
        let index = split_cubic(&mut self.pen.points, segment, next, t);
        self.pen.selected = Some(index);
        self.pen.vertices.clear();
        self.pen.vertices.insert(index);
        if !self.commit_pen() {
            self.pen.points = original_points;
            self.pen.vertices = original_vertices;
            self.pen.selected = original_selected;
        }
    }

    pub(super) fn delete_selected_path_points(&mut self) {
        if self.mask_path_animation_active() {
            self.status = "Remove path animation before changing its point count".into();
            return;
        }
        if !self.point_path_is_current() {
            self.status = "Path edit cancelled because the document changed".into();
            return;
        }
        let anchors = self.pen.points.len() / 3;
        let selected: Vec<_> = if self.pen.vertices.is_empty() {
            self.pen.selected.into_iter().collect()
        } else {
            self.pen.vertices.iter().copied().collect()
        };
        let selected: Vec<_> = selected
            .into_iter()
            .filter(|index| *index < anchors)
            .collect();
        if selected.is_empty() {
            self.status = "Select one or more path anchors to delete".into();
            return;
        }
        if anchors.saturating_sub(selected.len()) < 2 {
            self.status = "A path needs at least two points".into();
            return;
        }
        let original_points = self.pen.points.clone();
        let original_vertices = self.pen.vertices.clone();
        let original_selected = self.pen.selected;
        let mut points = original_points.clone();
        for index in selected.iter().rev() {
            points.drain(index * 3..index * 3 + 3);
        }
        self.pen.points = points;
        let active = selected[0].min(self.pen.points.len() / 3 - 1);
        self.pen.selected = Some(active);
        self.pen.vertices.clear();
        self.pen.vertices.insert(active);
        if !self.commit_pen() {
            self.pen.points = original_points;
            self.pen.vertices = original_vertices;
            self.pen.selected = original_selected;
        }
    }

    pub(super) fn leave_mask_edit_with_canvas_selection(
        &mut self, doc: &Document, rect: Rect, scale: f32, pos: egui::Pos2,
    ) {
        let local = (pos - rect.min) / scale;
        let comp = doc.composition();
        let hit = comp.layer_order.iter().rev().find_map(|id| {
            let layer = comp.layers.iter().find(|l| &l.id == id)?;
            (evaluate::layer_active(layer, self.time())
                && self.hit_layer(doc, layer, [local.x.into(), local.y.into()]))
                .then_some(id)
        });
        self.pen.target = None;
        self.pen.mask_target_id = None;
        self.pen.mask_sample_time = None;
        self.pen.points.clear();
        self.pen.vertices.clear();
        self.pen.selected = None;
        self.alpha.tool = alpha::Tool::Select;
        if let Some(id) = hit {
            self.select_layer(id);
        } else {
            self.deselect_layers();
        }
    }

    pub(super) fn cancel_point_drag(&mut self){
        if let Some(d)=self.pen.point_drag.take(){self.pen.points=d.points;}
        self.pen.marquee=None;
    }
    pub(super) fn point_tool_events(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        rect: Rect,
        scale: f32,
        matrix: parenting::Matrix,
        events: &[egui::Event],
    ) {
        if self.mask_transform_events(ui, doc, rect, scale, events) {
            return;
        }
        if self.pen.point_drag.as_ref().is_some_and(|d|d.matrix!=matrix){
            self.cancel_point_drag();
            self.status="Path edit cancelled because the transform changed during the drag".into();
            return;
        }
        let Ok(inverse)=parenting::inverse(matrix) else{
            self.cancel_point_drag();self.status="Cannot edit path with a non-invertible transform".into();return;
        };
        let ctx = ui.ctx();
        let screen = |p: [f64; 2]| {
            let p = parenting::point(matrix, p);
            rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale
        };
        let local = |p: egui::Pos2| {
            parenting::point(
                inverse,
                [
                    ((p.x - rect.left()) / scale) as f64,
                    ((p.y - rect.top()) / scale) as f64,
                ],
            )
        };
        let closed = self.point_path_closed();
        for event in events {
            match event {
                egui::Event::PointerButton {
                    pos,
                    pressed: true,
                    button: egui::PointerButton::Primary,
                    modifiers,
                } if ui.clip_rect().contains(*pos)
                    && ctx.layer_id_at(*pos) == Some(ui.layer_id())
                    && (rect.contains(*pos)
                        || self.pen.target.as_ref().is_some_and(|(_, mask)| mask.is_some())
                        || (self.alpha.tool == alpha::Tool::Points
                            && self.canvas_mask_path_at(doc, rect, scale, *pos).is_some())) =>
                {
                    let anchor = (0..self.pen.points.len())
                        .step_by(3)
                        .find(|i| screen(self.pen.points[*i]).distance(*pos) < 7.);
                    let handle = anchor.or_else(|| {
                        self.pen
                            .vertices
                            .iter()
                            .flat_map(|v| [v * 3 + 1, v * 3 + 2])
                            .find(|i| {
                                *i < self.pen.points.len()
                                    && screen(self.pen.points[*i]).distance(*pos) < 7.
                            })
                    });
                    if let Some(index) = handle {
                        let v = index / 3;
                        if modifiers.shift {
                            if !self.pen.vertices.remove(&v) {
                                self.pen.vertices.insert(v);
                            }
                        } else if !self.pen.vertices.contains(&v) {
                            self.pen.vertices.clear();
                            self.pen.vertices.insert(v);
                        }
                        self.pen.selected = Some(v);
                        self.playing = false;
                        self.pen.point_drag = Some(Drag {
                            index,
                            origin: *pos,
                            matrix,
                            points: self.pen.points.clone(),
                            convert: self.alpha.tool == alpha::Tool::Tangent || modifiers.alt,
                            moved: false,
                        });
                    } else if !self.pen.drawing
                        && self.alpha.tool == alpha::Tool::Points
                        && modifiers.alt
                    {
                        if let Some((segment, t)) =
                            closest_path_segment(&self.pen.points, closed, *pos, &screen)
                        {
                            self.insert_point_on_segment(segment, t);
                        }
                    } else if self.alpha.tool == alpha::Tool::Points {
                        if !modifiers.shift && !self.pen.drawing {
                            if let Some((layer, index)) = self.canvas_mask_path_at(doc, rect, scale, *pos) {
                                if !self.pen.target.as_ref().is_some_and(|(id, mask)| {
                                    id == &layer.id && *mask == Some(index)
                                }) {
                                    if self.select_pen_path(layer, Some(index)) {
                                        self.pen.vertices.clear();
                                        self.pen.selected = None;
                                        if self.selected != layer.id {
                                            self.select_layer(&layer.id);
                                        }
                                        self.playing = false;
                                    }
                                    // These handlers captured the old path's transform.
                                    // Start a new gesture on the new path's next press.
                                    return;
                                }
                            }
                        }
                        if !modifiers.shift {
                            self.pen.vertices.clear();
                            self.pen.selected = None;
                        }
                        self.pen.marquee = Some((*pos, *pos, modifiers.shift));
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some((a, _, add)) = self.pen.marquee {
                        self.pen.marquee = Some((a, *pos, add));
                    }
                    if let Some(d) = self.pen.point_drag.as_mut() {
                        d.moved |= pos.distance(d.origin) > 3.;
                        if !d.moved {
                            continue;
                        }
                        let base = d.index / 3 * 3;
                        let p = local(*pos);
                        let old = local(d.origin);
                        self.pen.points = d.points.clone();
                        if d.convert && d.index.is_multiple_of(3) {
                            let a = d.points[base];
                            let delta = [p[0] - old[0], p[1] - old[1]];
                            self.pen.points[base + 2] = [a[0] + delta[0], a[1] + delta[1]];
                            self.pen.points[base + 1] = [a[0] - delta[0], a[1] - delta[1]];
                        } else if d.index.is_multiple_of(3) {
                            for v in &self.pen.vertices {
                                for j in 0..3 {
                                    let i = v * 3 + j;
                                    self.pen.points[i] = [
                                        d.points[i][0] + p[0] - old[0],
                                        d.points[i][1] + p[1] - old[1],
                                    ];
                                }
                            }
                        } else {
                            self.pen.points[d.index] = [
                                d.points[d.index][0] + p[0] - old[0],
                                d.points[d.index][1] + p[1] - old[1],
                            ];
                        }
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    pressed: false,
                    button: egui::PointerButton::Primary,
                    ..
                } => {
                    if let Some((a, _, adding)) = self.pen.marquee.take() {
                        if !adding && a.distance(*pos) < 3.
                            && self.pen.target.as_ref().is_some_and(|(_, mask)| mask.is_some())
                            && self.canvas_mask_path_at(doc, rect, scale, *pos).is_none()
                            && ctx.layer_id_at(*pos) == Some(ui.layer_id())
                        {
                            self.leave_mask_edit_with_canvas_selection(doc, rect, scale, *pos);
                            return;
                        }
                        let r = Rect::from_two_pos(a, *pos);
                        for i in (0..self.pen.points.len()).step_by(3) {
                            if r.contains(screen(self.pen.points[i])) {
                                self.pen.vertices.insert(i / 3);
                            }
                        }
                        self.pen.selected = self.pen.vertices.iter().next().copied();
                    }
                    if let Some(d) = self.pen.point_drag.take() {
                        if d.convert && !d.moved && d.index.is_multiple_of(3) {
                            let a = self.pen.points[d.index];
                            self.pen.points[d.index + 1] = a;
                            self.pen.points[d.index + 2] = a;
                        }
                        if self.pen.points != d.points {
                            self.commit_pen();
                        }
                    }
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => {
                    if let Some(d) = self.pen.point_drag.take() {
                        self.pen.points = d.points;
                    }
                    self.pen.marquee = None;
                    self.pen.vertices.clear();
                    self.pen.selected = None;
                }
                _ => (),
            }
        }
    }
}
