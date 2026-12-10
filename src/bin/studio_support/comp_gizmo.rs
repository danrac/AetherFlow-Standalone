use super::*;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
type PendingGizmoPreview = mpsc::Receiver<(
    u64,
    u64,
    String,
    Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>,
)>;
#[derive(Default)]
pub struct State {
    pub rotate: bool,
    pub scale: bool,
    pub combined: bool,
    drag: Option<Drag>,
    serial: u64,
    preview_generation: Arc<AtomicU64>,
    preview_key: String,
    pending_key: Option<String>,
    preview: Option<NativePreviewTexture>,
    pending: Option<PendingGizmoPreview>,
}
impl State {
    fn invalidate_preview(&mut self) {
        self.preview_generation.fetch_add(1, AtomicOrdering::AcqRel);
        self.pending_key = None;
        self.preview_key.clear();
    }

    pub(super) fn take_preview(&mut self) -> Option<NativePreviewTexture> {
        self.invalidate_preview();
        self.preview.take()
    }

    #[cfg(test)]
    pub(super) fn set_preview_for_test(&mut self, preview: Option<NativePreviewTexture>) {
        self.preview = preview;
    }
}
struct Drag {
    layer: Layer,
    view: u8,
    plane: Option<(usize, Vec2)>,
    scaling: bool,
    ring: Vec<egui::Pos2>,
    angle: f64,
    accumulated: f64,
    precision: f64,
    axis: usize,
    rotate: bool,
    start: egui::Pos2,
    direction: Vec2,
    pixels_per_unit: f32,
    value: aetherflow_headless::document::ObjectTransform,
    session: u64,
    revision: u64,
    frame: i64,
    time: Time,
}

fn preview_key(
    session: u64,
    revision: u64,
    frame: i64,
    view: u8,
    transform: &aetherflow_headless::document::ObjectTransform,
) -> String {
    serde_json::to_string(&(session, revision, frame, view, transform)).unwrap_or_default()
}

fn render_drag_preview_gpu(
    doc: &Document,
    frame_index: i64,
    divisor: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String> {
    let divisor = preview::divisor(divisor);
    let time = evaluate::frame_time(doc.composition(), frame_index).map_err(|e| e.to_string())?;
    let size = [
        doc.composition().width.div_ceil(divisor),
        doc.composition().height.div_ceil(divisor),
    ];
    let display = if aetherflow_headless::node_graph::active(doc) {
        let full =
            render::at_time_gpu_cancelable(doc, time, cancelled).map_err(|e| e.to_string())?;
        aetherflow_headless::gpu_display::prepare_sized(&full, size[0], size[1], None, cancelled)
    } else {
        let reduced = render::viewport_gpu_cancelable(
            doc,
            time,
            [0.; 2],
            1. / divisor as f64,
            size,
            cancelled,
        )
        .map_err(|e| e.to_string())?;
        aetherflow_headless::gpu_display::prepare_sized(&reduced, size[0], size[1], None, cancelled)
    };
    display.map(Arc::new).map_err(|e| e.to_string())
}

fn value(d: &Drag, pointer: egui::Pos2) -> aetherflow_headless::document::ObjectTransform {
    let mut value = d.value.clone();
    let amount = (pointer - d.start).dot(d.direction) as f64 / d.pixels_per_unit as f64;
    let amount = amount * d.precision;
    if d.scaling {
        let factor = (amount / 60.).clamp(-12., 12.).exp();
        for axis in 0..3 {
            if d.axis == 3 || d.axis == axis {
                value.scale[axis] = (value.scale[axis] * factor).clamp(0.000001, 1000.);
            }
        }
    } else if d.rotate {
        value.rotation[d.axis] += if d.ring.is_empty() {
            amount
        } else {
            d.accumulated.to_degrees() * d.precision
        };
    } else if let Some((other, v)) = d.plane {
        let u = d.direction * d.pixels_per_unit;
        let delta = pointer - d.start;
        let det = u.x * v.y - u.y * v.x;
        if det.abs() > 1e-8 {
            value.position[d.axis] += ((delta.x * v.y - delta.y * v.x) / det) as f64 * d.precision;
            value.position[other] += ((u.x * delta.y - u.y * delta.x) / det) as f64 * d.precision;
        }
    } else {
        value.position[d.axis] += amount;
    }
    value
}
impl Studio {
    fn present_comp_gizmo_gpu_preview(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self.gpu_render_state.as_ref().ok_or_else(|| {
            "GPU drag preview unavailable: eframe has no wgpu render state".to_owned()
        })?;
        let existing = self
            .authoring
            .comp_gizmo
            .preview
            .as_ref()
            .map(|preview| preview.id);
        let mut renderer = state.renderer.write();
        let id = if let Some(id) = existing {
            renderer.update_egui_texture_from_wgpu_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
                id,
            );
            id
        } else {
            renderer.register_native_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            )
        };
        drop(renderer);
        self.authoring.comp_gizmo.preview = Some(NativePreviewTexture { id, output });
        Ok(id)
    }

    pub(super) fn set_gizmo_mode(&mut self, mode: u8) {
        self.authoring.comp_gizmo.combined = mode == 3;
        self.authoring.comp_gizmo.rotate = mode == 1;
        self.authoring.comp_gizmo.scale = mode == 2;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn composition_gizmo(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        doc: &Document,
        origin: egui::Pos2,
        scale: f32,
        clip: Rect,
    ) -> bool {
        let time = self.time();
        self.projected_gizmo(ui, ctx, doc, origin, scale, clip, 0, &|p| {
            aetherflow_headless::scene3d::project_point(doc, p, time)
                .ok()
                .flatten()
                .map(|p| origin + egui::vec2(p[0] as f32, p[1] as f32) * scale)
        })
    }
    pub(super) fn gizmo_tools(&mut self, ui: &mut egui::Ui) {
        for (mode, icon, label) in [
            (
                3,
                icons::Icon::Cube,
                "Universal 3D · move arrows / rotation rings / scale boxes",
            ),
            (0, icons::Icon::Select, "Move 3D · axis arrows"),
            (1, icons::Icon::Rotate, "Rotate 3D · projected axis rings"),
            (
                2,
                icons::Icon::Scale,
                "Scale 3D · axis boxes / center for uniform scale",
            ),
        ] {
            let selected = if self.authoring.comp_gizmo.combined {
                3
            } else if self.authoring.comp_gizmo.scale {
                2
            } else if self.authoring.comp_gizmo.rotate {
                1
            } else {
                0
            };
            if icons::button(ui, icon, selected == mode, label).clicked() {
                self.set_gizmo_mode(mode);
            }
        }
    }
    pub(super) fn gizmo_candidate(&self, layer: &Layer, ctx: &egui::Context) -> Layer {
        let mut result = layer.clone();
        if let Some(d) = self
            .authoring
            .comp_gizmo
            .drag
            .as_ref()
            .filter(|d| d.layer.id == layer.id)
        {
            result.object_transform = Some(value(d, ctx.pointer_hover_pos().unwrap_or(d.start)));
            result.tracks.retain(|t| !t.property.starts_with("object"));
        }
        result
    }
    pub(super) fn gizmo_active(&self) -> bool {
        self.authoring.comp_gizmo.drag.is_some()
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn projected_gizmo(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        doc: &Document,
        origin: egui::Pos2,
        scale: f32,
        clip: Rect,
        view: u8,
        project: &dyn Fn([f64; 3]) -> Option<egui::Pos2>,
    ) -> bool {
        let time = self.time();
        let frame = self.frame;
        let snapshot = self.session.snapshot();
        if self.authoring.comp_gizmo.drag.as_ref().is_some_and(|d| {
            d.session != snapshot.session_id
                || d.revision != snapshot.revision
                || d.frame != frame
                || d.time != time
        }) || ctx.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused)
        {
            self.authoring.comp_gizmo.drag = None;
            self.authoring.comp_gizmo.invalidate_preview();
        }
        if self.alpha.tool != alpha::Tool::Select
            || ctx.input(|i| i.key_down(egui::Key::Space) || i.modifiers.alt)
        {
            self.authoring.comp_gizmo.drag = None;
            self.authoring.comp_gizmo.invalidate_preview();
            return false;
        }
        let Some(layer) = self.layer().filter(|l| l.scene_3d && l.camera.is_none()) else {
            self.authoring.comp_gizmo.drag = None;
            self.authoring.comp_gizmo.invalidate_preview();
            return false;
        };
        if self
            .authoring
            .comp_gizmo
            .drag
            .as_ref()
            .is_some_and(|d| d.layer.id != layer.id)
        {
            self.authoring.comp_gizmo.drag = None;
            self.authoring.comp_gizmo.invalidate_preview();
        }
        let Ok(Some(base)) = evaluate::object_transform(&layer, time) else {
            return false;
        };
        if let Some(d) = self
            .authoring
            .comp_gizmo
            .drag
            .as_mut()
            .filter(|d| d.view == view && !d.ring.is_empty())
        {
            if let Some(pointer) = ctx.pointer_hover_pos() {
                let angle = ring_angle(&d.ring, pointer);
                let delta = (angle - d.angle + std::f64::consts::PI)
                    .rem_euclid(std::f64::consts::TAU)
                    - std::f64::consts::PI;
                d.accumulated += delta;
                d.angle = angle;
            }
        }
        let mut shown = layer.clone();
        let dragging = self.authoring.comp_gizmo.drag.is_some();
        if let Some(d) = &self.authoring.comp_gizmo.drag {
            shown.object_transform = Some(value(d, ctx.pointer_hover_pos().unwrap_or(d.start)));
            shown.tracks.retain(|t| !t.property.starts_with("object"));
        }
        let Ok((vertices, edges, pivot)) =
            aetherflow_headless::scene3d::selection_geometry(doc, &shown, time)
        else {
            return false;
        };
        let Some(center) = project(pivot).or_else(|| {
            aetherflow_headless::scene3d::selection_geometry(doc, &layer, time)
                .ok()
                .and_then(|(_, _, p)| project(p))
        }) else {
            return false;
        };
        if view <= 1 {
            let current_key = dragging.then(|| {
                preview_key(
                    snapshot.session_id,
                    snapshot.revision,
                    frame,
                    view,
                    shown.object_transform.as_ref().unwrap_or(&base),
                )
            });
            if self
                .authoring
                .comp_gizmo
                .pending_key
                .as_ref()
                .is_some_and(|pending| current_key.as_ref() != Some(pending))
            {
                self.authoring
                    .comp_gizmo
                    .preview_generation
                    .fetch_add(1, AtomicOrdering::AcqRel);
                self.authoring.comp_gizmo.pending_key = None;
            }
            if let Some(rx) = &self.authoring.comp_gizmo.pending {
                match rx.try_recv() {
                    Ok((serial, generation, key, result)) => {
                        self.authoring.comp_gizmo.pending = None;
                        self.authoring.comp_gizmo.pending_key = None;
                        if serial == self.authoring.comp_gizmo.serial
                            && self.gpu_device_lost.is_none()
                            && self
                                .authoring
                                .comp_gizmo
                                .preview_generation
                                .load(AtomicOrdering::Acquire)
                                == generation
                            && dragging
                            && current_key.as_deref() == Some(key.as_str())
                        {
                            if let Ok(image) = result {
                                if let Err(error) = self.present_comp_gizmo_gpu_preview(image) {
                                    self.status = format!("3D drag preview failed: {error}");
                                }
                            } else if let Err(error) = result {
                                self.status = format!("3D drag preview failed: {error}");
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.authoring.comp_gizmo.pending = None;
                        self.authoring.comp_gizmo.pending_key = None;
                        self.status =
                            "3D drag preview worker stopped before returning a frame".into();
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            if !dragging {
                if !self.authoring.comp_gizmo.preview_key.is_empty()
                    || self.authoring.comp_gizmo.pending_key.is_some()
                {
                    self.authoring.comp_gizmo.invalidate_preview();
                }
            } else {
                let key = current_key.unwrap_or_default();
                if self.gpu_device_lost.is_none()
                    && self.authoring.comp_gizmo.pending.is_none()
                    && self.authoring.comp_gizmo.preview_key != key
                {
                    self.authoring.comp_gizmo.preview_key = key.clone();
                    let mut draft = doc.clone();
                    if let Some(l) = draft
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| l.id == shown.id)
                    {
                        *l = shown.clone();
                    }
                    let (tx, rx) = mpsc::sync_channel(1);
                    self.authoring.comp_gizmo.pending = Some(rx);
                    let serial = self.authoring.comp_gizmo.serial;
                    let generation = self
                        .authoring
                        .comp_gizmo
                        .preview_generation
                        .fetch_add(1, AtomicOrdering::AcqRel)
                        .wrapping_add(1);
                    self.authoring.comp_gizmo.pending_key = Some(key.clone());
                    let divisor = preview::divisor(self.ux.prefs.preview_divisor);
                    let preview_generation = self.authoring.comp_gizmo.preview_generation.clone();
                    let repaint = ctx.clone();
                    std::thread::spawn(move || {
                        let cancelled =
                            || preview_generation.load(AtomicOrdering::Acquire) != generation;
                        let result = render_drag_preview_gpu(&draft, frame, divisor, &cancelled);
                        let _ = tx.send((serial, generation, key, result));
                        repaint.request_repaint();
                    });
                }
            }
        }
        let painter = ui.painter().with_clip_rect(clip);
        if let Some(texture) = self.authoring.comp_gizmo.preview.as_ref().filter(|_| {
            view <= 1
                && dragging
                && self.authoring.comp_gizmo.preview_key
                    == preview_key(
                        snapshot.session_id,
                        snapshot.revision,
                        frame,
                        view,
                        shown.object_transform.as_ref().unwrap_or(&base),
                    )
        }) {
            painter.image(
                texture.id,
                Rect::from_min_size(
                    origin,
                    egui::vec2(
                        doc.composition().width as f32,
                        doc.composition().height as f32,
                    ) * scale,
                ),
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        for edge in edges {
            if let (Some(a), Some(b)) = (project(vertices[edge[0]]), project(vertices[edge[1]])) {
                painter.line_segment([a, b], egui::Stroke::new(1.5, Color32::LIGHT_BLUE));
            }
        }
        let toolbar = Rect::from_min_size(clip.min + egui::vec2(8., 8.), egui::vec2(118., 25.));
        if view == 0 {
            ui.scope_builder(egui::UiBuilder::new().max_rect(toolbar), |ui| {
                ui.horizontal(|ui| self.gizmo_tools(ui));
            });
        }
        let mut busy =
            dragging || (view == 0 && ctx.pointer_hover_pos().is_some_and(|p| toolbar.contains(p)));
        let mut world_axes = [[0.; 3]; 3];
        let base_pivot = aetherflow_headless::scene3d::selection_geometry(doc, &layer, time)
            .ok()
            .map(|(_, _, p)| p)
            .unwrap_or(pivot);
        for (axis, world_axis) in world_axes.iter_mut().enumerate() {
            let mut displaced = layer.clone();
            let mut offset = base.clone();
            offset.position[axis] += 1.;
            displaced.object_transform = Some(offset);
            displaced
                .tracks
                .retain(|t| !t.property.starts_with("object"));
            if let Ok((_, _, p)) =
                aetherflow_headless::scene3d::selection_geometry(doc, &displaced, time)
            {
                *world_axis = std::array::from_fn(|i| p[i] - base_pivot[i]);
            }
        }
        let combined = self.authoring.comp_gizmo.combined;
        'handles: for axis in 0..3 {
            for kind in 0..3 {
                if !combined
                    && kind
                        != (if self.authoring.comp_gizmo.scale {
                            2
                        } else if self.authoring.comp_gizmo.rotate {
                            1
                        } else {
                            0
                        })
                {
                    continue;
                }
                // Match Blender's familiar object-gizmo palette and keep it saturated
                // enough to read over both light and dark footage.
                let color = [
                    Color32::from_rgb(235, 62, 62),
                    Color32::from_rgb(66, 205, 105),
                    Color32::from_rgb(76, 145, 255),
                ][axis];
                let rotate = kind == 1;
                let scaling = kind == 2;
                let mut local = [0.; 3];
                local[axis] = 1.;
                if scaling {
                    for k in 0..3 {
                        let (a, b) = [(1, 2), (2, 0), (0, 1)][k];
                        let (sn, cs) = base.rotation[k].to_radians().sin_cos();
                        let x = local[a] * cs - local[b] * sn;
                        local[b] = local[a] * sn + local[b] * cs;
                        local[a] = x;
                    }
                }
                let axis_world: [f64; 3] =
                    std::array::from_fn(|i| (0..3).map(|k| local[k] * world_axes[k][i]).sum());
                let delta = project(std::array::from_fn(|i| pivot[i] + axis_world[i] * 16.))
                    .map(|p| (p - center) / 16.)
                    .unwrap_or(Vec2::ZERO);
                let pointer = ctx.pointer_hover_pos();
                let direction = delta.normalized();
                let ppu = if scaling { 1. } else { delta.length() };
                let mut ring = Vec::new();
                let near = if rotate {
                    // Euler component axis: rotate the perpendicular basis by the later
                    // Euler rotations, then by the layer's inherited coordinate basis.
                    let a = (axis + 1) % 3;
                    let b = (axis + 2) % 3;
                    let mut basis = [[0.; 3]; 2];
                    basis[0][a] = 1.;
                    basis[1][b] = 1.;
                    for v in &mut basis {
                        for k in axis + 1..3 {
                            let (a, b) = [(1, 2), (2, 0), (0, 1)][k];
                            let (sn, cs) = base.rotation[k].to_radians().sin_cos();
                            let x = v[a] * cs - v[b] * sn;
                            v[b] = v[a] * sn + v[b] * cs;
                            v[a] = x;
                        }
                        *v = std::array::from_fn(|i| (0..3).map(|k| v[k] * world_axes[k][i]).sum());
                        let length = v.iter().map(|v| v * v).sum::<f64>().sqrt();
                        if length > 1e-9 {
                            for x in v {
                                *x /= length;
                            }
                        }
                    }
                    let screen_unit = basis
                        .iter()
                        .filter_map(|v| {
                            project(std::array::from_fn(|i| pivot[i] + v[i]))
                                .map(|p| (p - center).length())
                        })
                        .fold(0_f32, f32::max);
                    if screen_unit < 1e-5 {
                        continue;
                    }
                    let radius = 52. / screen_unit as f64;
                    for j in 0..128 {
                        let (sn, cs) = (j as f64 * std::f64::consts::TAU / 128.).sin_cos();
                        if let Some(p) = project(std::array::from_fn(|i| {
                            pivot[i] + radius * (basis[0][i] * cs + basis[1][i] * sn)
                        })) {
                            ring.push(p);
                        }
                    }
                    if ring.len() != 128 {
                        continue;
                    }
                    let mut points = ring.clone();
                    points.push(ring[0]);
                    let near = pointer.is_some_and(|p| {
                        points
                            .windows(2)
                            .any(|w| segment_distance(p, w[0], w[1]) < 5.)
                    });
                    painter.add(egui::Shape::line(
                        points,
                        egui::Stroke::new(if near { 3. } else { 2. }, color),
                    ));
                    near
                } else {
                    if delta.length() < 0.01 {
                        continue;
                    }
                    let end = center
                        + direction
                            * if combined {
                                if scaling {
                                    38.
                                } else {
                                    78.
                                }
                            } else {
                                64.
                            };
                    let near = pointer.is_some_and(|p| {
                        segment_distance(
                            p,
                            center + direction * if combined && !scaling { 60. } else { 14. },
                            end,
                        ) < 6.
                    });
                    if scaling {
                        painter.line_segment(
                            [center + direction * 10., end - direction * 7.],
                            egui::Stroke::new(if near { 3. } else { 2. }, color),
                        );
                        painter.rect_filled(
                            Rect::from_center_size(end, Vec2::splat(if near { 12. } else { 10. })),
                            1.,
                            color,
                        );
                        painter.rect_stroke(
                            Rect::from_center_size(end, Vec2::splat(if near { 12. } else { 10. })),
                            1.,
                            egui::Stroke::new(1., Color32::from_white_alpha(180)),
                            egui::StrokeKind::Inside,
                        );
                    } else {
                        draw_axis_arrow(
                            &painter,
                            center,
                            direction,
                            end,
                            color,
                            if near { 3. } else { 2. },
                        );
                    }
                    near
                };
                if near && pointer.is_some_and(|p| clip.contains(p)) {
                    busy = true;
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    if !dragging && ctx.input(|i| i.pointer.primary_pressed()) {
                        self.authoring.comp_gizmo.serial =
                            self.authoring.comp_gizmo.serial.wrapping_add(1);
                        self.authoring.comp_gizmo.invalidate_preview();
                        self.authoring.comp_gizmo.drag = Some(Drag {
                            layer: layer.clone(),
                            view,
                            plane: None,
                            scaling,
                            angle: ring_angle(&ring, pointer.unwrap()),
                            ring,
                            accumulated: 0.,
                            precision: if ctx.input(|i| i.modifiers.shift) {
                                0.1
                            } else {
                                1.
                            },
                            axis,
                            rotate,
                            start: pointer.unwrap(),
                            direction,
                            pixels_per_unit: ppu,
                            value: base.clone(),
                            session: snapshot.session_id,
                            revision: snapshot.revision,
                            frame,
                            time,
                        });
                        self.playing = false;
                        break 'handles;
                    }
                }
            }
        }
        // Blender-style plane handles sit between axis arrows and move along the
        // corresponding pair of axes. The existing drag solver already supports this.
        if !self.authoring.comp_gizmo.rotate && !self.authoring.comp_gizmo.scale {
            let screen: [Vec2; 3] = std::array::from_fn(|axis| {
                project(std::array::from_fn(|i| {
                    pivot[i] + world_axes[axis][i] * 16.
                }))
                .map(|p| (p - center) / 16.)
                .unwrap_or(Vec2::ZERO)
            });
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let Some(axis_a) = try_normalize(screen[a]) else {
                    continue;
                };
                let Some(axis_b) = try_normalize(screen[b]) else {
                    continue;
                };
                let handle_center = center + axis_a * 20. + axis_b * 20.;
                let corners = [
                    handle_center - axis_a * 5. - axis_b * 5.,
                    handle_center + axis_a * 5. - axis_b * 5.,
                    handle_center + axis_a * 5. + axis_b * 5.,
                    handle_center - axis_a * 5. + axis_b * 5.,
                ];
                let ca = [
                    Color32::from_rgb(235, 62, 62),
                    Color32::from_rgb(66, 205, 105),
                    Color32::from_rgb(76, 145, 255),
                ][a];
                let cb = [
                    Color32::from_rgb(235, 62, 62),
                    Color32::from_rgb(66, 205, 105),
                    Color32::from_rgb(76, 145, 255),
                ][b];
                let color = Color32::from_rgb(
                    ((ca.r() as u16 + cb.r() as u16) / 2) as u8,
                    ((ca.g() as u16 + cb.g() as u16) / 2) as u8,
                    ((ca.b() as u16 + cb.b() as u16) / 2) as u8,
                );
                let pointer = ctx.pointer_hover_pos();
                let near =
                    pointer.is_some_and(|p| p.distance(handle_center) < 9. && clip.contains(p));
                painter.add(egui::Shape::convex_polygon(
                    corners.to_vec(),
                    color.gamma_multiply(if near { 0.9 } else { 0.65 }),
                    egui::Stroke::new(if near { 2. } else { 1. }, Color32::WHITE),
                ));
                if near {
                    busy = true;
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                    if !dragging && ctx.input(|i| i.pointer.primary_pressed()) {
                        let start = pointer.unwrap();
                        let pixels_per_unit = screen[a].length().max(1e-4);
                        self.authoring.comp_gizmo.serial =
                            self.authoring.comp_gizmo.serial.wrapping_add(1);
                        self.authoring.comp_gizmo.drag = Some(Drag {
                            layer: layer.clone(),
                            view,
                            plane: Some((b, screen[b])),
                            scaling: false,
                            ring: vec![],
                            angle: 0.,
                            accumulated: 0.,
                            precision: if ctx.input(|i| i.modifiers.shift) {
                                0.1
                            } else {
                                1.
                            },
                            axis: a,
                            rotate: false,
                            start,
                            direction: screen[a] / pixels_per_unit,
                            pixels_per_unit,
                            value: base.clone(),
                            session: snapshot.session_id,
                            revision: snapshot.revision,
                            frame,
                            time,
                        });
                        self.playing = false;
                    }
                }
            }
        }
        // The center moves in the most stable visible coordinate plane.
        if !self.authoring.comp_gizmo.scale && !self.authoring.comp_gizmo.rotate && !combined {
            let screen: [Vec2; 3] = std::array::from_fn(|a| {
                project(std::array::from_fn(|i| pivot[i] + world_axes[a][i] * 16.))
                    .map(|p| (p - center) / 16.)
                    .unwrap_or(Vec2::ZERO)
            });
            let pair = [(0, 1), (0, 2), (1, 2)]
                .into_iter()
                .max_by(|(a, b), (c, d)| {
                    let det = |a: usize, b: usize| {
                        (screen[a].x * screen[b].y - screen[a].y * screen[b].x).abs()
                    };
                    det(*a, *b).total_cmp(&det(*c, *d))
                })
                .unwrap();
            let (a, b) = pair;
            let det = screen[a].x * screen[b].y - screen[a].y * screen[b].x;
            painter.circle_filled(center, 3., Color32::WHITE);
            painter.circle_stroke(center, 8., egui::Stroke::new(2., Color32::WHITE));
            if det.abs() > 1e-8
                && ctx
                    .pointer_hover_pos()
                    .is_some_and(|p| clip.contains(p) && p.distance(center) < 9.)
            {
                busy = true;
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
                if !dragging && ctx.input(|i| i.pointer.primary_pressed()) {
                    self.authoring.comp_gizmo.serial += 1;
                    self.authoring.comp_gizmo.drag = Some(Drag {
                        layer: layer.clone(),
                        view,
                        plane: Some((b, screen[b])),
                        scaling: false,
                        ring: vec![],
                        angle: 0.,
                        accumulated: 0.,
                        precision: if ctx.input(|i| i.modifiers.shift) {
                            0.1
                        } else {
                            1.
                        },
                        axis: a,
                        rotate: false,
                        start: ctx.pointer_hover_pos().unwrap(),
                        direction: screen[a].normalized(),
                        pixels_per_unit: screen[a].length(),
                        value: base.clone(),
                        session: snapshot.session_id,
                        revision: snapshot.revision,
                        frame,
                        time,
                    });
                }
            }
        }
        if self.authoring.comp_gizmo.scale || combined {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::splat(13.)),
                1.,
                egui::Stroke::new(2., Color32::WHITE),
                egui::StrokeKind::Inside,
            );
            if ctx
                .pointer_hover_pos()
                .is_some_and(|p| clip.contains(p) && p.distance(center) < 9.)
            {
                busy = true;
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
                if !dragging && ctx.input(|i| i.pointer.primary_pressed()) {
                    self.authoring.comp_gizmo.serial += 1;
                    self.authoring.comp_gizmo.drag = Some(Drag {
                        layer: layer.clone(),
                        view,
                        plane: None,
                        scaling: true,
                        ring: vec![],
                        angle: 0.,
                        accumulated: 0.,
                        precision: if ctx.input(|i| i.modifiers.shift) {
                            0.1
                        } else {
                            1.
                        },
                        axis: 3,
                        rotate: false,
                        start: ctx.pointer_hover_pos().unwrap(),
                        direction: egui::vec2(0.707, -0.707),
                        pixels_per_unit: 1.,
                        value: base.clone(),
                        session: snapshot.session_id,
                        revision: snapshot.revision,
                        frame,
                        time,
                    });
                }
            }
        }
        if self
            .authoring
            .comp_gizmo
            .drag
            .as_ref()
            .is_some_and(|d| d.view == view)
            && ctx.input(|i| i.pointer.primary_released())
        {
            if let Some(d) = self.authoring.comp_gizmo.drag.take() {
                let next = value(&d, ctx.pointer_hover_pos().unwrap_or(d.start));
                let properties = if d.scaling {
                    ["objectScaleX", "objectScaleY", "objectScaleZ"]
                } else if d.rotate {
                    ["objectRotationX", "objectRotationY", "objectRotationZ"]
                } else {
                    ["objectPositionX", "objectPositionY", "objectPositionZ"]
                };
                let values = if d.scaling {
                    next.scale
                } else if d.rotate {
                    next.rotation
                } else {
                    next.position
                };
                let original = if d.scaling {
                    d.value.scale
                } else if d.rotate {
                    d.value.rotation
                } else {
                    d.value.position
                };
                let commands: Vec<_> = (0..3)
                    .filter(|axis| {
                        d.axis == 3 || d.axis == *axis || d.plane.is_some_and(|(a, _)| a == *axis)
                    })
                    .filter(|axis| values[*axis] != original[*axis])
                    .map(|axis| {
                        editor::property(
                            &d.layer,
                            properties[axis],
                            serde_json::json!(values[axis]),
                            d.time,
                            false,
                        )
                    })
                    .collect();
                if !commands.is_empty() {
                    self.apply(commands);
                }
            }
        }
        if dragging {
            ctx.request_repaint();
        }
        busy
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projected_axis_drag_commits_one_edit_and_undo_restores_pose() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let id = s.layer().unwrap().id;
        let doc = aetherflow_headless::scene3d::toggle(
            &s.session.snapshot().document,
            std::slice::from_ref(&id),
            true,
        )
        .unwrap();
        s.replace_project(doc);
        let before = s.session.snapshot();
        let layer = s.layer().unwrap();
        let base = evaluate::object_transform(&layer, s.time())
            .unwrap()
            .unwrap();
        let drag = Drag {
            layer: layer.clone(),
            view: 0,
            plane: None,
            scaling: false,
            ring: vec![],
            angle: 0.,
            accumulated: 0.,
            precision: 1.,
            axis: 0,
            rotate: false,
            start: egui::pos2(200., 200.),
            direction: Vec2::X,
            pixels_per_unit: 2.,
            value: base.clone(),
            session: before.session_id,
            revision: before.revision,
            frame: s.frame,
            time: s.time(),
        };
        assert_eq!(
            value(&drag, egui::pos2(240., 200.)).position[0],
            base.position[0] + 20.
        );
        s.authoring.comp_gizmo.drag = Some(drag);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 700.),
                )),
                events: vec![
                    egui::Event::PointerMoved(egui::pos2(240., 200.)),
                    egui::Event::PointerButton {
                        pos: egui::pos2(240., 200.),
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Default::default(),
                    },
                ],
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    s.composition_gizmo(
                        ui,
                        &ctx,
                        &before.document,
                        egui::pos2(0., 0.),
                        1.,
                        ui.max_rect(),
                    );
                });
            },
        );
        output.textures_delta.clear();
        assert_eq!(s.session.revision(), before.revision + 1);
        assert_eq!(
            evaluate::object_transform(&s.layer().unwrap(), s.time())
                .unwrap()
                .unwrap()
                .position[0],
            base.position[0] + 20.
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before.document);
    }

    #[test]
    fn invalidating_drag_preview_cancels_inflight_generation() {
        let mut state = State {
            pending_key: Some("old-frame".into()),
            preview_key: "old-frame".into(),
            ..State::default()
        };
        let before = state.preview_generation.load(AtomicOrdering::Acquire);
        state.invalidate_preview();
        assert_ne!(
            state.preview_generation.load(AtomicOrdering::Acquire),
            before
        );
        assert!(state.pending_key.is_none());
        assert!(state.preview_key.is_empty());
    }

    #[test]
    #[ignore = "requires native GPU; verifies the composition gizmo preview stays resident"]
    fn native_drag_preview_uses_gpu_viewport_and_display_without_cpu_pixel_paths() {
        let mut doc = editor::blank();
        doc.composition_mut().width = 64;
        doc.composition_mut().height = 48;
        doc.validate().unwrap();
        render::reset_cpu_pixel_path_counters();

        let display = render_drag_preview_gpu(&doc, 0, 2, &|| false).unwrap();
        assert_eq!((display.width(), display.height()), (32, 24));
        assert_eq!(
            render::cpu_pixel_path_counters(),
            render::CpuPixelPathCounters::default(),
            "drag preview must not render a CPU image or pack RGBA8 pixels"
        );
    }
}

fn segment_distance(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let v = b - a;
    (p - (a + v * ((p - a).dot(v) / v.length_sq().max(1e-12)).clamp(0., 1.))).length()
}
fn try_normalize(value: Vec2) -> Option<Vec2> {
    let length = value.length();
    (length.is_finite() && length > 1e-5).then(|| value / length)
}
pub(super) fn mode_for_key(key: egui::Key) -> Option<u8> {
    match key {
        egui::Key::Q => Some(3),
        egui::Key::W => Some(0),
        egui::Key::E => Some(1),
        egui::Key::R => Some(2),
        _ => None,
    }
}
fn draw_axis_arrow(
    painter: &egui::Painter,
    center: egui::Pos2,
    direction: Vec2,
    tip: egui::Pos2,
    color: Color32,
    width: f32,
) {
    let base = center + direction * 10.;
    let head_base = tip - direction * 10.;
    let perpendicular = egui::vec2(-direction.y, direction.x);
    painter.line_segment([base, head_base], egui::Stroke::new(width, color));
    painter.add(egui::Shape::convex_polygon(
        vec![
            tip,
            head_base + perpendicular * 5.5,
            head_base - perpendicular * 5.5,
        ],
        color,
        egui::Stroke::new(1., Color32::from_white_alpha(150)),
    ));
}
fn ring_angle(ring: &[egui::Pos2], p: egui::Pos2) -> f64 {
    let mut best = (f32::INFINITY, 0.);
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        let v = b - a;
        let t = ((p - a).dot(v) / v.length_sq().max(1e-12)).clamp(0., 1.);
        let distance = p.distance(a + v * t);
        if distance < best.0 {
            best = (
                distance,
                (i as f64 + t as f64) * std::f64::consts::TAU / ring.len() as f64,
            );
        }
    }
    best.1
}

#[cfg(test)]
mod gesture_tests {
    use super::*;
    fn run(s: &mut Studio, ctx: &egui::Context, events: Vec<egui::Event>, view: u8) {
        let d = s.session.snapshot().document;
        let pivot =
            aetherflow_headless::scene3d::selection_geometry(&d, &s.layer().unwrap(), s.time())
                .unwrap()
                .2;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(800., 600.))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    s.projected_gizmo(
                        ui,
                        ctx,
                        &d,
                        egui::Pos2::ZERO,
                        1.,
                        ui.max_rect(),
                        view,
                        &|p| {
                            Some(egui::pos2(
                                300. + (p[0] - pivot[0]) as f32,
                                250. + (p[1] - pivot[1]) as f32,
                            ))
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
    }
    fn event(p: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }
    fn setup() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let id = s.layer().unwrap().id;
        let doc = aetherflow_headless::scene3d::toggle(&s.session.snapshot().document, &[id], true)
            .unwrap();
        s.replace_project(doc);
        s
    }
    #[test]
    fn qwer_map_to_universal_translate_rotate_scale() {
        assert_eq!(mode_for_key(egui::Key::Q), Some(3));
        assert_eq!(mode_for_key(egui::Key::W), Some(0));
        assert_eq!(mode_for_key(egui::Key::E), Some(1));
        assert_eq!(mode_for_key(egui::Key::R), Some(2));
        assert_eq!(mode_for_key(egui::Key::A), None);
        let mut studio = setup();
        for (key, expected) in [
            (egui::Key::Q, (true, false, false)),
            (egui::Key::W, (false, false, false)),
            (egui::Key::E, (false, true, false)),
            (egui::Key::R, (false, false, true)),
        ] {
            studio.set_gizmo_mode(mode_for_key(key).unwrap());
            assert_eq!(
                (
                    studio.authoring.comp_gizmo.combined,
                    studio.authoring.comp_gizmo.rotate,
                    studio.authoring.comp_gizmo.scale,
                ),
                expected
            );
        }
    }
    #[test]
    fn scale_handle_and_uniform_center_commit_once_in_all_ortho_surfaces() {
        for view in [2, 3, 4] {
            for uniform in [false, true] {
                let mut s = setup();
                s.authoring.comp_gizmo.scale = true;
                let ctx = egui::Context::default();
                let before = s.session.snapshot();
                let base = evaluate::object_transform(&s.layer().unwrap(), s.time())
                    .unwrap()
                    .unwrap();
                let start = if uniform {
                    egui::pos2(300., 250.)
                } else {
                    egui::pos2(360., 250.)
                };
                let end = start + egui::vec2(30., 0.);
                run(
                    &mut s,
                    &ctx,
                    vec![egui::Event::PointerMoved(start), event(start, true)],
                    view,
                );
                assert!(s.gizmo_active());
                run(&mut s, &ctx, vec![egui::Event::PointerMoved(end)], view);
                assert_eq!(s.session.revision(), before.revision);
                run(&mut s, &ctx, vec![event(end, false)], view);
                let next = evaluate::object_transform(&s.layer().unwrap(), s.time())
                    .unwrap()
                    .unwrap();
                assert!(next.scale[0] > base.scale[0]);
                assert_eq!(next.position, base.position);
                if uniform {
                    assert_eq!(next.scale[0] / base.scale[0], next.scale[1] / base.scale[1]);
                } else {
                    assert_eq!(next.scale[1], base.scale[1]);
                }
                assert_eq!(s.session.revision(), before.revision + 1);
                s.session.undo(s.session.revision()).unwrap();
                assert_eq!(s.session.snapshot().document, before.document);
            }
        }
    }
    #[test]
    fn projected_ring_selects_axis_and_escape_cancels() {
        let mut s = setup();
        s.authoring.comp_gizmo.rotate = true;
        let ctx = egui::Context::default();
        let before = s.session.snapshot();
        let start = egui::pos2(300. + 52. * 0.70710677, 250. + 52. * 0.70710677);
        let end = egui::pos2(300. - 52. * 0.70710677, 250. + 52. * 0.70710677);
        run(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(start), event(start, true)],
            2,
        );
        assert!(s.gizmo_active());
        assert_eq!(s.authoring.comp_gizmo.drag.as_ref().unwrap().axis, 2);
        run(&mut s, &ctx, vec![egui::Event::PointerMoved(end)], 2);
        run(&mut s, &ctx, vec![event(end, false)], 2);
        let next = evaluate::object_transform(&s.layer().unwrap(), s.time())
            .unwrap()
            .unwrap();
        let old = evaluate::object_transform(
            before
                .document
                .composition()
                .layers
                .iter()
                .find(|l| l.id == s.selected)
                .unwrap(),
            s.time(),
        )
        .unwrap()
        .unwrap();
        assert!((next.rotation[2] - old.rotation[2] - 90.).abs() < 0.2);
        s.session.undo(s.session.revision()).unwrap();
        run(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(start), event(start, true)],
            2,
        );
        run(
            &mut s,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            2,
        );
        assert!(!s.gizmo_active());
        assert_eq!(s.session.snapshot().document, before.document);
    }
}
