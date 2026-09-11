use super::*;
#[derive(Clone)]
pub struct Drag {
    index: usize,
    origin: egui::Pos2,
    points: Vec<[f64; 2]>,
    convert: bool,
    moved: bool,
}
impl Studio {
    pub(super) fn point_tool_events(
        &mut self,
        ui: &mut egui::Ui,
        _doc: &Document,
        rect: Rect,
        scale: f32,
        matrix: parenting::Matrix,
        events: &[egui::Event],
    ) {
        let ctx = ui.ctx();
        let screen = |p: [f64; 2]| {
            let p = parenting::point(matrix, p);
            rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale
        };
        let local = |p: egui::Pos2| {
            parenting::point(
                parenting::inverse(matrix).unwrap(),
                [
                    ((p.x - rect.left()) / scale) as f64,
                    ((p.y - rect.top()) / scale) as f64,
                ],
            )
        };
        for event in events {
            match event {
                egui::Event::PointerButton {
                    pos,
                    pressed: true,
                    button: egui::PointerButton::Primary,
                    modifiers,
                } if ui.clip_rect().contains(*pos)
                    && rect.contains(*pos)
                    && ctx.layer_id_at(*pos) == Some(ui.layer_id()) =>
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
                            points: self.pen.points.clone(),
                            convert: self.alpha.tool == alpha::Tool::Tangent || modifiers.alt,
                            moved: false,
                        });
                    } else if self.alpha.tool == alpha::Tool::Points {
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
                    pressed: false,
                    button: egui::PointerButton::Primary,
                    ..
                } => {
                    if let Some((a, b, _)) = self.pen.marquee.take() {
                        let r = Rect::from_two_pos(a, b);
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
