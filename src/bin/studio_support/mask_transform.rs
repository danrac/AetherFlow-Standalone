use super::*;
use aetherflow_headless::{document::Shape, mask_animation};
use std::collections::BTreeSet;

#[derive(Clone)]
struct Member {
    layer: String,
    index: Option<usize>,
    closed: bool,
    identity: Option<String>,
    world: parenting::Matrix,
    inverse: parenting::Matrix,
    shape: Shape,
    vertices: BTreeSet<usize>,
}

impl Member {
    fn sample(
        doc: &Document,
        layer: &Layer,
        index: Option<usize>,
        time: Time,
        subset: Option<&BTreeSet<usize>>,
    ) -> Option<Self> {
        if !layer.visible || layer.scene_3d {
            return None;
        }
        let (points, identity, closed) = if let Some(index) = index {
            let mask = mask_animation::evaluated_masks(layer, time)
                .ok()?
                .into_iter()
                .nth(index)?;
            if !mask.enabled {
                return None;
            }
            (pen::shape_editor_points(&mask.shape)?, mask.id, true)
        } else if let Some(path) = layer
            .source
            .as_ref()
            .and_then(|id| doc.assets.iter().find(|item| &item.id == id))
            .and_then(|item| item.path_geometry.as_ref())
        {
            (path.points.clone(), None, path.closed)
        } else {
            (pen::shape_editor_points(layer.shape.as_ref()?)?, None, true)
        };
        let count = points.len() / 3;
        if count < 2 {
            return None;
        }
        let vertices = subset.map_or_else(
            || (0..count).collect(),
            |v| v.iter().copied().filter(|i| *i < count).collect(),
        );
        let world = parenting::world(doc, layer, time).ok()?;
        Some(Self {
            layer: layer.id.clone(),
            index,
            closed,
            identity,
            world,
            inverse: parenting::inverse(world).ok()?,
            shape: Shape {
                kind: "bezier".into(),
                points,
            },
            vertices,
        })
    }

    fn transformed(&self, matrix: parenting::Matrix) -> Shape {
        let local = parenting::multiply(self.inverse, parenting::multiply(matrix, self.world));
        let mut shape = self.shape.clone();
        for &index in &self.vertices {
            for p in &mut shape.points[index * 3..index * 3 + 3] {
                *p = parenting::point(local, *p);
            }
        }
        shape
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Move,
    Scale(usize),
    ScaleEdge(usize),
    Rotate,
}

struct Gesture {
    mode: Mode,
    origin: egui::Pos2,
    matrix: parenting::Matrix,
}

pub(super) struct MaskTransform {
    members: Vec<Member>,
    session: u64,
    revision: u64,
    time: Time,
    gesture: Option<Gesture>,
    point_mode: bool,
    return_to_points: bool,
    marquee: Option<(egui::Pos2, egui::Pos2)>,
}

impl MaskTransform {
    fn bounds(&self) -> Rect {
        let mut bounds = Rect::NOTHING;
        for mask in &self.members {
            if mask.vertices.len() == mask.shape.points.len() / 3 {
                for p in aetherflow_headless::bezier::polygon(&mask.shape).points {
                    let p = parenting::point(mask.world, p);
                    bounds.extend_with(egui::pos2(p[0] as f32, p[1] as f32));
                }
            } else {
                for &i in &mask.vertices {
                    let p = parenting::point(mask.world, mask.shape.points[i * 3]);
                    bounds.extend_with(egui::pos2(p[0] as f32, p[1] as f32));
                }
            }
        }
        Rect::from_center_size(bounds.center(), bounds.size().max(Vec2::splat(1.)))
    }

    fn matrix(&self) -> parenting::Matrix {
        self.gesture
            .as_ref()
            .map_or(parenting::IDENTITY, |g| g.matrix)
    }

    fn apply(&self, mut doc: Document, matrix: parenting::Matrix) -> Result<Document, String> {
        editor::feature(&mut doc, "bezier-paths.v1");
        editor::feature(&mut doc, "shape-masks.v1");
        for member in &self.members {
            if member.vertices.is_empty() {
                continue;
            }
            let shape = member.transformed(matrix);
            let Some(index) = member.index else {
                (doc, _) = pen::commit_path_stroke(
                    &doc,
                    &shape.points,
                    Some((member.layer.clone(), None)),
                    member.closed,
                    false,
                )?;
                continue;
            };
            let layer = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == member.layer)
                .ok_or("Mask transform layer disappeared")?;
            let mask = layer
                .masks
                .get_mut(index)
                .ok_or("Mask transform target disappeared")?;
            if mask.id != member.identity {
                return Err("Mask transform target changed".into());
            }
            let path_track = mask
                .id
                .as_deref()
                .map(|id| mask_animation::property(id, "path"))
                .filter(|id| layer.tracks.iter().any(|t| t.property == *id));
            if let Some(property) = path_track {
                let value = mask_animation::path_value(&shape).map_err(|e| e.to_string())?;
                let Command::Track { value, .. } =
                    editor::property(layer, &property, value, self.time, true)
                else {
                    return Err("Could not author the mask path key".into());
                };
                let track = layer
                    .tracks
                    .iter_mut()
                    .find(|t| t.property == property)
                    .ok_or("Mask animation track disappeared")?;
                *track = value;
            } else {
                mask.shape = shape;
            }
        }
        doc.validate().map_err(|e| e.to_string())?;
        Ok(doc)
    }
}

fn point(p: egui::Pos2) -> [f64; 2] {
    [f64::from(p.x), f64::from(p.y)]
}

fn corners(bounds: Rect) -> [egui::Pos2; 4] {
    [
        bounds.left_top(),
        bounds.right_top(),
        bounds.right_bottom(),
        bounds.left_bottom(),
    ]
}

fn edge_midpoints(bounds: Rect) -> [egui::Pos2; 4] {
    let [tl, tr, br, bl] = corners(bounds);
    [
        tl.lerp(tr, 0.5),
        tr.lerp(br, 0.5),
        br.lerp(bl, 0.5),
        bl.lerp(tl, 0.5),
    ]
}

fn usable_scale(value: f32) -> f64 {
    f64::from(value.abs().clamp(0.001, 1000.).copysign(value))
}

fn origin_matrix(
    mode: Mode,
    b: Rect,
    origin: egui::Pos2,
    pos: egui::Pos2,
    uniform: bool,
) -> parenting::Matrix {
    let delta = pos - origin;
    let mut m = parenting::IDENTITY;
    let pivot = match mode {
        Mode::Move => {
            m[4] = f64::from(delta.x);
            m[5] = f64::from(delta.y);
            return m;
        }
        Mode::Scale(index) => {
            let corners = corners(b);
            let pivot = corners[(index + 2) % 4];
            let edge = corners[index] - pivot;
            let ratio = (edge + delta) / edge;
            let (x, y) = if uniform {
                let ratio = (edge + delta).dot(edge) / edge.length_sq();
                (ratio, ratio)
            } else {
                (ratio.x, ratio.y)
            };
            m[0] = usable_scale(x);
            m[3] = usable_scale(y);
            pivot
        }
        Mode::ScaleEdge(index) => {
            let edges = edge_midpoints(b);
            let pivot = edges[(index + 2) % 4];
            let span = edges[index] - pivot;
            if index % 2 == 0 {
                m[3] = usable_scale(1. + delta.y / span.y);
            } else {
                m[0] = usable_scale(1. + delta.x / span.x);
            }
            pivot
        }
        Mode::Rotate => {
            let pivot = b.center();
            let start = origin - pivot;
            let last = pos - pivot;
            let mut angle = f64::from(last.angle() - start.angle());
            if uniform {
                let step = std::f64::consts::PI / 12.;
                angle = (angle / step).round() * step;
            }
            let (sin, cos) = angle.sin_cos();
            m[..4].copy_from_slice(&[cos, sin, -sin, cos]);
            pivot
        }
    };
    let fixed = point(pivot);
    let moved = parenting::point(m, fixed);
    m[4] = fixed[0] - moved[0];
    m[5] = fixed[1] - moved[1];
    m
}

impl Studio {
    fn begin_mask_transform(
        &mut self,
        doc: &Document,
        layer: &Layer,
        index: Option<usize>,
        subset: bool,
    ) -> bool {
        if self.pen.drawing || self.pen.point_drag.is_some() || self.pen.drag.is_some() {
            return false;
        }
        let Some(member) = Member::sample(
            doc,
            layer,
            index,
            self.time(),
            (subset && !self.pen.vertices.is_empty()).then_some(&self.pen.vertices),
        ) else {
            return false;
        };
        if !self.select_pen_path(layer, index) {
            return false;
        }
        if self.selected != layer.id {
            self.select_layer(&layer.id);
        }
        let snapshot = self.session.snapshot();
        self.mask_transform = Some(MaskTransform {
            members: vec![member],
            session: snapshot.session_id,
            revision: snapshot.revision,
            time: self.time(),
            gesture: None,
            point_mode: false,
            return_to_points: false,
            marquee: None,
        });
        self.playing = false;
        true
    }

    fn editable_shape_at<'a>(
        &self,
        doc: &'a Document,
        rect: Rect,
        scale: f32,
        pos: egui::Pos2,
    ) -> Option<&'a Layer> {
        let local = (pos - rect.min) / scale;
        doc.composition().layer_order.iter().rev().find_map(|id| {
            let layer = doc.composition().layers.iter().find(|l| &l.id == id)?;
            let member = Member::sample(doc, layer, None, self.time(), None)?;
            if !evaluate::layer_active(layer, self.time()) {
                return None;
            }
            let screen = |p| {
                let p = parenting::point(member.world, p);
                rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale
            };
            let outline_hit = member
                .shape
                .points
                .chunks_exact(3)
                .enumerate()
                .take(member.shape.points.len() / 3 - usize::from(!member.closed))
                .any(|(i, a)| {
                    let n = (i + 1) * 3 % member.shape.points.len();
                    let b = &member.shape.points[n..n + 3];
                    let mut start = screen(a[0]);
                    (1..=16).any(|step| {
                        let end = screen(aetherflow_headless::bezier::cubic(
                            a[0],
                            a[2],
                            b[1],
                            b[0],
                            f64::from(step) / 16.,
                        ));
                        let delta = end - start;
                        let t = if delta.length_sq() > 0. {
                            ((pos - start).dot(delta) / delta.length_sq()).clamp(0., 1.)
                        } else {
                            0.
                        };
                        let near = pos.distance(start + delta * t) <= 7.;
                        start = end;
                        near
                    })
                });
            (outline_hit
                || (member.closed && self.hit_layer(doc, layer, [local.x.into(), local.y.into()])))
            .then_some(layer)
        })
    }

    pub(super) fn select_mask_points(
        &mut self,
        doc: &Document,
        layer: &Layer,
        index: usize,
        additive: bool,
    ) -> bool {
        if !additive {
            let retargeted = self
                .pen
                .target
                .as_ref()
                .is_none_or(|(id, mask)| id != &layer.id || *mask != Some(index))
                || self.mask_transform.is_some();
            if !self.select_pen_path(layer, Some(index)) {
                return false;
            }
            self.mask_transform = None;
            if retargeted {
                self.pen.vertices.clear();
                self.pen.selected = None;
            }
            return true;
        }
        let snapshot = self.session.snapshot();
        if self.pen.drawing
            || self.pen.point_drag.is_some()
            || self.pen.drag.is_some()
            || self.pen.marquee.is_some()
        {
            return false;
        }
        let Some(member) =
            Member::sample(doc, layer, Some(index), self.time(), Some(&BTreeSet::new()))
        else {
            return false;
        };
        let time = self.time();
        if let Some(state) = self.mask_transform.as_mut() {
            if state.point_mode
                && state.session == snapshot.session_id
                && state.revision == snapshot.revision
                && state.time.compare(time).is_eq()
                && state.gesture.is_none()
                && state.marquee.is_none()
            {
                if !state
                    .members
                    .iter()
                    .any(|m| m.layer == layer.id && m.index == Some(index))
                {
                    state.members.push(member);
                }
                self.ux.selected.insert(layer.id.clone());
                return true;
            }
            return false;
        }
        let previous = self.pen.target.as_ref().and_then(|(id, previous)| {
            if id == &layer.id && *previous == Some(index) {
                return None;
            }
            let active = doc.composition().layers.iter().find(|l| &l.id == id)?;
            Member::sample(
                doc,
                active,
                *previous,
                self.time(),
                Some(&self.pen.vertices),
            )
        });
        if let Some(previous) = previous {
            if !self.select_pen_path(layer, Some(index)) {
                return false;
            }
            self.ux.selected.insert(layer.id.clone());
            self.ux.selected.insert(previous.layer.clone());
            self.alpha.tool = alpha::Tool::Points;
            self.mask_transform = Some(MaskTransform {
                members: vec![previous, member],
                session: snapshot.session_id,
                revision: snapshot.revision,
                time: self.time(),
                gesture: None,
                point_mode: true,
                return_to_points: false,
                marquee: None,
            });
            self.playing = false;
            true
        } else {
            false
        }
    }

    fn try_group_shape_points(
        &mut self,
        ui: &egui::Ui,
        doc: &Document,
        rect: Rect,
        scale: f32,
        events: &[egui::Event],
    ) -> bool {
        if self.pen.drawing
            || self.pen.point_drag.is_some()
            || self.pen.drag.is_some()
            || self.pen.marquee.is_some()
        {
            return false;
        }
        let press = events.iter().find_map(|e| match e {
            egui::Event::PointerButton {
                pos,
                pressed: true,
                button: egui::PointerButton::Primary,
                modifiers,
            } if !modifiers.alt
                && !modifiers.command
                && ui.clip_rect().contains(*pos)
                && ui.ctx().layer_id_at(*pos) == Some(ui.layer_id()) =>
            {
                Some((*pos, modifiers.shift))
            }
            _ => None,
        });
        let Some((pos, shift)) = press else {
            return false;
        };
        if let Some((layer, index)) = self.canvas_mask_path_at(doc, rect, scale, pos) {
            return shift && self.select_mask_points(doc, layer, index, true);
        }
        if self
            .pen
            .target
            .as_ref()
            .is_some_and(|(_, mask)| mask.is_some())
        {
            return false;
        }
        let Some(layer) = self.editable_shape_at(doc, rect, scale, pos) else {
            return false;
        };
        let snapshot = self.session.snapshot();
        let previous = self.pen.target.as_ref().and_then(|(id, index)| {
            if id == &layer.id || index.is_some() {
                return None;
            }
            let active = doc.composition().layers.iter().find(|l| &l.id == id)?;
            Member::sample(doc, active, None, self.time(), Some(&self.pen.vertices))
        });
        if self
            .pen
            .target
            .as_ref()
            .is_some_and(|(id, _)| id == &layer.id)
        {
            return false; // Existing anchor / tangent / marquee behavior.
        }
        if let Some(previous) = previous.as_ref() {
            // Existing editable anchors and handles take precedence over overlapping fills.
            if previous.shape.points.iter().enumerate().any(|(i, p)| {
                if i % 3 != 0 && !previous.vertices.contains(&(i / 3)) {
                    return false;
                }
                let p = parenting::point(previous.world, *p);
                pos.distance(rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale) < 7.
            }) {
                return false;
            }
        }
        if let Some(previous) = previous.filter(|_| shift) {
            let Some(member) =
                Member::sample(doc, layer, None, self.time(), Some(&BTreeSet::new()))
            else {
                return false;
            };
            self.ux.selected.insert(layer.id.clone());
            self.mask_transform = Some(MaskTransform {
                members: vec![previous, member],
                session: snapshot.session_id,
                revision: snapshot.revision,
                time: self.time(),
                gesture: None,
                point_mode: true,
                return_to_points: false,
                marquee: None,
            });
            self.playing = false;
            true
        } else if self.select_pen_path(layer, None) {
            self.select_layer(&layer.id);
            self.pen.vertices.clear();
            self.pen.selected = None;
            self.playing = false;
            true
        } else {
            false
        }
    }

    fn grouped_shape_point_events(
        &mut self,
        ui: &egui::Ui,
        doc: &Document,
        rect: Rect,
        scale: f32,
        events: &[egui::Event],
    ) -> bool {
        let ctx = ui.ctx();
        let usable =
            |pos| ui.clip_rect().contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id());
        let to_comp = |p: egui::Pos2| egui::Pos2::ZERO + (p - rect.min) / scale;
        let screen = |m: &Member, p| {
            let p = parenting::point(m.world, p);
            rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale
        };
        let mut state = self.mask_transform.take().unwrap();
        for event in events {
            match event {
                egui::Event::Key {
                    key: egui::Key::T,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.command
                    && !ctx.egui_wants_keyboard_input()
                    && (self.ux.hover_panel == "Composition"
                        || ctx.pointer_hover_pos().is_some_and(usable)) =>
                {
                    if state.gesture.is_none() && state.marquee.is_none() {
                        if state.members.iter().all(|m| m.vertices.is_empty()) {
                            for member in &mut state.members {
                                member.vertices.extend(0..member.shape.points.len() / 3);
                            }
                        }
                        state.point_mode = false;
                        state.return_to_points = true;
                        break;
                    }
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => {
                    if state.gesture.take().is_none() && state.marquee.take().is_none() {
                        return true;
                    }
                    break;
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                } if usable(*pos) => {
                    let nearest = state
                        .members
                        .iter()
                        .enumerate()
                        .flat_map(|(path, member)| {
                            member.shape.points.chunks_exact(3).enumerate().map(
                                move |(vertex, p)| {
                                    (screen(member, p[0]).distance(*pos), path, vertex)
                                },
                            )
                        })
                        .filter(|hit| hit.0 < 7.)
                        .min_by(|a, b| a.0.total_cmp(&b.0));
                    if let Some((_, path, vertex)) = nearest {
                        if modifiers.shift {
                            if !state.members[path].vertices.remove(&vertex) {
                                state.members[path].vertices.insert(vertex);
                            } else {
                                continue;
                            }
                        } else if !state.members[path].vertices.contains(&vertex) {
                            for member in &mut state.members {
                                member.vertices.clear();
                            }
                            state.members[path].vertices.insert(vertex);
                        }
                        self.playing = false;
                        state.gesture = Some(Gesture {
                            mode: Mode::Move,
                            origin: to_comp(*pos),
                            matrix: parenting::IDENTITY,
                        });
                    } else if let Some((layer, index)) =
                        self.canvas_mask_path_at(doc, rect, scale, *pos)
                    {
                        if modifiers.shift {
                            self.mask_transform = Some(state);
                            self.select_mask_points(doc, layer, index, true);
                            return true;
                        } else if self.select_mask_points(doc, layer, index, false) {
                            self.select_layer(&layer.id);
                            return true;
                        }
                    } else if let Some(layer) = self
                        .editable_shape_at(doc, rect, scale, *pos)
                        .filter(|_| state.members.iter().all(|m| m.index.is_none()))
                    {
                        if modifiers.shift {
                            if !state.members.iter().any(|m| m.layer == layer.id) {
                                if let Some(member) = Member::sample(
                                    doc,
                                    layer,
                                    None,
                                    self.time(),
                                    Some(&BTreeSet::new()),
                                ) {
                                    self.ux.selected.insert(layer.id.clone());
                                    state.members.push(member);
                                }
                            }
                        } else {
                            if self.select_pen_path(layer, None) {
                                self.select_layer(&layer.id);
                                self.pen.vertices.clear();
                                self.pen.selected = None;
                                return true;
                            }
                        }
                    } else {
                        if !modifiers.shift {
                            for member in &mut state.members {
                                member.vertices.clear();
                            }
                        }
                        state.marquee = Some((*pos, *pos));
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(gesture) = state.gesture.as_mut() {
                        let delta = to_comp(*pos) - gesture.origin;
                        if delta.length() * scale >= 3. {
                            gesture.matrix[4] = delta.x.into();
                            gesture.matrix[5] = delta.y.into();
                        } else {
                            gesture.matrix = parenting::IDENTITY;
                        }
                    }
                    if let Some((_, end)) = state.marquee.as_mut() {
                        *end = *pos;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers,
                } => {
                    if let Some((start, _)) = state.marquee.take() {
                        if !modifiers.shift
                            && start.distance(*pos) < 3.
                            && state.members.iter().any(|m| m.index.is_some())
                            && usable(*pos)
                            && self.canvas_mask_path_at(doc, rect, scale, *pos).is_none()
                        {
                            self.leave_mask_edit_with_canvas_selection(doc, rect, scale, *pos);
                            return true;
                        }
                        let rect = Rect::from_two_pos(start, *pos);
                        for member in &mut state.members {
                            let selected = member
                                .shape
                                .points
                                .chunks_exact(3)
                                .enumerate()
                                .filter_map(|(i, p)| {
                                    rect.contains(screen(member, p[0])).then_some(i)
                                })
                                .collect::<Vec<_>>();
                            member.vertices.extend(selected);
                        }
                    }
                    if let Some(gesture) = state.gesture.take() {
                        let delta = to_comp(*pos) - gesture.origin;
                        if delta.length() * scale >= 3. {
                            let mut m = parenting::IDENTITY;
                            m[4] = delta.x.into();
                            m[5] = delta.y.into();
                            if !self.commit_mask_transform(&mut state, m) {
                                return true;
                            }
                        }
                    }
                }
                egui::Event::WindowFocused(false) => {
                    state.gesture = None;
                    state.marquee = None;
                }
                _ => {}
            }
        }
        self.mask_transform = Some(state);
        true
    }

    pub(super) fn mask_transform_events(
        &mut self,
        ui: &egui::Ui,
        doc: &Document,
        rect: Rect,
        scale: f32,
        events: &[egui::Event],
    ) -> bool {
        if self.alpha.tool != alpha::Tool::Points {
            self.mask_transform = None;
            return false;
        }
        let snapshot = self.session.snapshot();
        if self.mask_transform.as_ref().is_some_and(|state| {
            state.session != snapshot.session_id
                || state.revision != snapshot.revision
                || state.time.compare(self.time()).is_ne()
                || !state
                    .members
                    .iter()
                    .all(|member| self.selected_ids().contains(&member.layer))
        }) {
            self.mask_transform = None;
        }
        if self.mask_transform.as_ref().is_some_and(|s| s.point_mode) {
            return self.grouped_shape_point_events(ui, doc, rect, scale, events);
        }
        if self.mask_transform.is_none()
            && self.try_group_shape_points(ui, doc, rect, scale, events)
        {
            return true;
        }
        let ctx = ui.ctx();
        let usable =
            |pos| ui.clip_rect().contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id());
        let to_comp = |pos: egui::Pos2| egui::Pos2::ZERO + (pos - rect.min) / scale;
        let to_screen = |pos: egui::Pos2| rect.min + pos.to_vec2() * scale;
        for event in events {
            match event {
                egui::Event::Key {
                    key: egui::Key::T,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.command
                    && !ctx.egui_wants_keyboard_input()
                    && (self.ux.hover_panel == "Composition"
                        || ctx.pointer_hover_pos().is_some_and(usable)) =>
                {
                    if let Some((id, index)) = self.pen.target.clone() {
                        if let Some(layer) = doc.composition().layers.iter().find(|l| l.id == id) {
                            if self.begin_mask_transform(doc, layer, index, true) {
                                return true;
                            }
                        }
                    }
                }
                egui::Event::Key {
                    key: egui::Key::Enter,
                    pressed: true,
                    ..
                } if self.mask_transform.is_some() && !ctx.egui_wants_keyboard_input() => {
                    let mut state = self.mask_transform.take().unwrap();
                    let matrix = state.matrix();
                    state.gesture = None;
                    if matrix != parenting::IDENTITY
                        && !self.commit_mask_transform(&mut state, matrix)
                    {
                        return true;
                    }
                    if state.return_to_points {
                        state.point_mode = true;
                        state.return_to_points = false;
                        self.mask_transform = Some(state);
                        return true;
                    }
                    if let Some((id, Some(index))) = self.pen.target.as_ref() {
                        if let Some(member) = state
                            .members
                            .iter()
                            .find(|m| &m.layer == id && m.index == Some(*index))
                        {
                            self.pen.vertices = member.vertices.clone();
                            self.pen.selected = self.pen.vertices.iter().next().copied();
                        }
                    }
                    return true;
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } if self.mask_transform.is_some() => {
                    if let Some(state) = self.mask_transform.as_mut().filter(|s| s.return_to_points)
                    {
                        state.point_mode = true;
                        state.return_to_points = false;
                        state.gesture = None;
                    } else {
                        self.mask_transform = None;
                    }
                    return true;
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } if usable(*pos)
                    && ctx.input(|i| {
                        i.pointer
                            .button_double_clicked(egui::PointerButton::Primary)
                    })
                    && self.mask_transform.as_ref().is_none_or(|state| {
                        state
                            .gesture
                            .as_ref()
                            .is_none_or(|g| g.matrix == parenting::IDENTITY)
                    }) =>
                {
                    if let Some((layer, index)) = self.canvas_mask_path_at(doc, rect, scale, *pos) {
                        // A double-click can start on an anchor or on a marquee's origin.
                        if self.pen.point_drag.as_ref().is_some_and(|drag| drag.moved) {
                            continue;
                        }
                        self.pen.point_drag = None;
                        self.pen.marquee = None;
                        if self.begin_mask_transform(doc, layer, Some(index), false) {
                            return true;
                        }
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                } if usable(*pos) && self.mask_transform.is_some() => {
                    if modifiers.shift {
                        if let Some((layer, index)) =
                            self.canvas_mask_path_at(doc, rect, scale, *pos)
                        {
                            let time = self.time();
                            let state = self.mask_transform.as_mut().unwrap();
                            if let Some(existing) = state
                                .members
                                .iter()
                                .position(|m| m.index == Some(index) && m.layer == layer.id)
                            {
                                if state.members.len() > 1 {
                                    state.members.remove(existing);
                                }
                            } else if let Some(member) =
                                Member::sample(doc, layer, Some(index), time, None)
                            {
                                state.members.push(member);
                            }
                            return true;
                        }
                    }
                    let state = self.mask_transform.as_mut().unwrap();
                    let b = state.bounds();
                    let top = to_screen(egui::pos2(b.center().x, b.top()));
                    let rotate = top - egui::vec2(0., 24.);
                    let mode = if rotate.distance(*pos) < 9. {
                        Some(Mode::Rotate)
                    } else if to_screen(b.center()).distance(*pos) < 5. {
                        Some(Mode::Move)
                    } else if let Some((_, mode)) = corners(b)
                        .into_iter()
                        .map(to_screen)
                        .enumerate()
                        .map(|(i, p)| (p.distance(*pos), Mode::Scale(i)))
                        .chain(
                            edge_midpoints(b)
                                .into_iter()
                                .map(to_screen)
                                .enumerate()
                                .map(|(i, p)| (p.distance(*pos), Mode::ScaleEdge(i))),
                        )
                        .filter(|(distance, _)| *distance < 9.)
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                    {
                        Some(mode)
                    } else if b.contains(to_comp(*pos)) || top.distance(*pos) < 9. {
                        Some(Mode::Move)
                    } else {
                        None
                    };
                    if let Some(mode) = mode {
                        state.gesture = Some(Gesture {
                            mode,
                            origin: to_comp(*pos),
                            matrix: parenting::IDENTITY,
                        });
                    } else {
                        self.mask_transform = None;
                        return false;
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(state) = self.mask_transform.as_mut() {
                        let b = state.bounds();
                        if let Some(g) = state.gesture.as_mut() {
                            g.matrix = origin_matrix(
                                g.mode,
                                b,
                                g.origin,
                                to_comp(*pos),
                                ctx.input(|i| i.modifiers.shift),
                            );
                        }
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers,
                } if self.mask_transform.is_some() => {
                    let mut state = self.mask_transform.take().unwrap();
                    let Some(gesture) = state.gesture.take() else {
                        self.mask_transform = Some(state);
                        continue;
                    };
                    let end = to_comp(*pos);
                    if (end - gesture.origin).length() * scale >= 1. {
                        let matrix = origin_matrix(
                            gesture.mode,
                            state.bounds(),
                            gesture.origin,
                            end,
                            modifiers.shift,
                        );
                        if !self.commit_mask_transform(&mut state, matrix) {
                            return true;
                        }
                    }
                    if !state.members.is_empty() {
                        self.mask_transform = Some(state);
                    }
                    return true;
                }
                egui::Event::WindowFocused(false) => {
                    if let Some(state) = self.mask_transform.as_mut() {
                        state.gesture = None;
                    }
                }
                _ => {}
            }
        }
        self.mask_transform.is_some()
    }

    fn commit_mask_transform(
        &mut self,
        state: &mut MaskTransform,
        matrix: parenting::Matrix,
    ) -> bool {
        if !self.flush_fields() || self.session.revision() != state.revision {
            self.status = "Mask transform cancelled because the document changed".into();
            return false;
        }
        let next = match state.apply(self.session.snapshot().document, matrix) {
            Ok(next) => next,
            Err(error) => {
                self.status = error;
                return false;
            }
        };
        self.replace_project(next);
        let saved = self.session.snapshot();
        if saved.revision == state.revision {
            return false;
        }
        state.members = state
            .members
            .iter()
            .filter_map(|m| {
                let layer = saved
                    .document
                    .composition()
                    .layers
                    .iter()
                    .find(|l| l.id == m.layer)?;
                Member::sample(
                    &saved.document,
                    layer,
                    m.index,
                    state.time,
                    Some(&m.vertices),
                )
            })
            .collect();
        state.revision = saved.revision;
        if let Some((id, index)) = self.pen.target.clone() {
            if let Some(layer) = saved
                .document
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
            {
                self.edit_pen_path(layer, index);
            }
        }
        true
    }

    pub(super) fn paint_mask_transform(&self, ui: &egui::Ui, rect: Rect, scale: f32) -> bool {
        let Some(state) = self
            .mask_transform
            .as_ref()
            .filter(|_| self.alpha.tool == alpha::Tool::Points)
        else {
            return false;
        };
        let painter = ui.painter();
        let matrix = state.matrix();
        let screen = |comp: [f64; 2]| rect.min + egui::vec2(comp[0] as f32, comp[1] as f32) * scale;
        let display = |p: egui::Pos2| screen(parenting::point(matrix, point(p)));
        let stroke = egui::Stroke::new(1.25, Color32::LIGHT_BLUE);
        if !state.point_mode {
            let b = state.bounds();
            let outline = corners(b).map(display);
            painter.add(egui::Shape::closed_line(outline.to_vec(), stroke));
            for p in outline.into_iter().chain(edge_midpoints(b).map(display)) {
                painter.rect_filled(
                    Rect::from_center_size(p, Vec2::splat(7.)),
                    0.,
                    Color32::WHITE,
                );
            }
            let top = display(egui::pos2(b.center().x, b.top()));
            let rotate = top - egui::vec2(0., 24.);
            painter.line_segment([top, rotate], stroke);
            icons::paint(
                ui,
                Rect::from_center_size(rotate, Vec2::splat(16.)),
                icons::Icon::Rotate,
                Color32::LIGHT_BLUE,
            );
            let center = display(b.center());
            painter.circle_stroke(center, 5., stroke);
            painter.line_segment(
                [center - egui::vec2(5., 0.), center + egui::vec2(5., 0.)],
                stroke,
            );
            painter.line_segment(
                [center - egui::vec2(0., 5.), center + egui::vec2(0., 5.)],
                stroke,
            );
        } else if let Some((a, b)) = state.marquee {
            painter.rect_stroke(
                Rect::from_two_pos(a, b),
                0.,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        for member in &state.members {
            let p = |p| screen(parenting::point(member.world, p));
            let shape = member.transformed(matrix);
            let vertices: Vec<_> = shape.points.chunks_exact(3).collect();
            let mut outline = vec![];
            for i in 0..vertices.len().saturating_sub(usize::from(!member.closed)) {
                let a = vertices[i];
                let b = vertices[(i + 1) % vertices.len()];
                outline.extend((0..=16).map(|n| {
                    p(aetherflow_headless::bezier::cubic(
                        a[0],
                        a[2],
                        b[1],
                        b[0],
                        f64::from(n) / 16.,
                    ))
                }));
            }
            painter.add(egui::Shape::line(outline, stroke));
            for (index, vertex) in vertices.iter().enumerate() {
                let selected = member.vertices.contains(&index);
                if state.point_mode {
                    painter.rect_filled(
                        Rect::from_center_size(p(vertex[0]), Vec2::splat(7.)),
                        1.,
                        if selected {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(105, 130, 185)
                        },
                    );
                } else if selected {
                    painter.circle_filled(p(vertex[0]), 2.5, Color32::WHITE);
                }
            }
        }
        true
    }

    pub(super) fn active_path_box_contains_layer(&self, id: &str) -> bool {
        self.alpha.tool == alpha::Tool::Points
            && self.mask_transform.as_ref().is_some_and(|state| {
                !state.point_mode && state.members.iter().any(|member| member.layer == id)
            })
    }

    pub(super) fn group_shape_points_contains(&self, layer: &str) -> bool {
        self.alpha.tool == alpha::Tool::Points
            && self.mask_transform.as_ref().is_some_and(|state| {
                state
                    .members
                    .iter()
                    .any(|member| member.layer == layer && member.index.is_none())
            })
    }

    pub(super) fn mask_transform_contains(&self, layer: &str, index: usize) -> bool {
        self.alpha.tool == alpha::Tool::Points
            && self.mask_transform.as_ref().is_some_and(|state| {
                state
                    .members
                    .iter()
                    .any(|member| member.layer == layer && member.index == Some(index))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_edge_changes_only_its_axis_and_pins_its_opposite_edge() {
        let b = Rect::from_min_max(egui::pos2(10., 20.), egui::pos2(50., 40.));
        let edges = edge_midpoints(b);
        let cases = [
            (egui::vec2(15., -10.), [30., 10.], [[10., 40.], [50., 40.]]),
            (egui::vec2(20., 15.), [70., 30.], [[10., 20.], [10., 40.]]),
            (egui::vec2(15., 10.), [30., 50.], [[10., 20.], [50., 20.]]),
            (egui::vec2(-20., 15.), [-10., 30.], [[50., 20.], [50., 40.]]),
        ];
        for (i, (motion, moved_edge, fixed)) in cases.into_iter().enumerate() {
            let matrix = origin_matrix(Mode::ScaleEdge(i), b, edges[i], edges[i] + motion, false);
            assert_eq!(parenting::point(matrix, point(edges[i])), moved_edge);
            for other_edge_endpoint in fixed {
                assert_eq!(
                    parenting::point(matrix, other_edge_endpoint),
                    other_edge_endpoint
                );
            }
            let axis = if i % 2 == 0 { 0 } else { 3 };
            assert_eq!(matrix[axis], 1.);
        }
    }

    #[test]
    fn scales_about_opposite_corner_and_rotates_about_shared_center() {
        let bounds = Rect::from_min_max(egui::pos2(10., 20.), egui::pos2(50., 40.));
        let scale = origin_matrix(
            Mode::Scale(0),
            bounds,
            bounds.min,
            egui::pos2(-30., 10.),
            false,
        );
        assert_eq!(parenting::point(scale, [50., 40.]), [50., 40.]);
        assert_eq!(parenting::point(scale, [10., 20.]), [-30., 10.]);
        assert_eq!(parenting::point(scale, [30., 30.]), [10., 25.]);

        let rotation = origin_matrix(
            Mode::Rotate,
            bounds,
            egui::pos2(30., 0.),
            egui::pos2(60., 30.),
            false,
        );
        let actual = parenting::point(rotation, [10., 20.]);
        assert!((actual[0] - 40.).abs() < 0.00001);
        assert!((actual[1] - 10.).abs() < 0.00001);
        assert_eq!(parenting::point(rotation, [30., 30.]), [30., 30.]);
    }
}
