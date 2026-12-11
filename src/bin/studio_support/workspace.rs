use super::*;
use aetherflow_headless::document::{Effect, ProjectItem};
use std::collections::BTreeSet;
const PROJECT_BROWSER_EXTENSION: &str = "org.aetherflow.project-browser";
const ROOT_FOLDER: &str = "__root__";

#[cfg(test)]
pub(super) fn record_transform_field(ui: &egui::Ui, response: &egui::Response) {
    let rects_id = egui::Id::new("compact_transform_field_rects");
    let ids_id = egui::Id::new("compact_transform_field_ids");
    ui.ctx().data_mut(|data| {
        let mut rects = data.get_temp::<Vec<Rect>>(rects_id).unwrap_or_default();
        rects.push(response.rect);
        data.insert_temp(rects_id, rects);
        let mut ids = data.get_temp::<Vec<egui::Id>>(ids_id).unwrap_or_default();
        ids.push(response.id);
        data.insert_temp(ids_id, ids);
    });
}

#[cfg(test)]
fn record_transform_key(ui: &egui::Ui, response: &egui::Response) {
    let id = egui::Id::new("compact_transform_key_rects");
    ui.ctx().data_mut(|data| {
        let mut rects = data.get_temp::<Vec<Rect>>(id).unwrap_or_default();
        rects.push(response.rect);
        data.insert_temp(id, rects);
    });
}

#[cfg(test)]
fn recorded_transform_key_rects(ctx: &egui::Context) -> Vec<Rect> {
    ctx.data(|data| {
        data.get_temp::<Vec<Rect>>(egui::Id::new("compact_transform_key_rects"))
            .unwrap_or_default()
    })
}

#[cfg(test)]
fn record_effect_checkbox(ui: &egui::Ui, property: &str, response: &egui::Response) {
    let id = egui::Id::new("effect_checkbox_test_rects");
    ui.ctx().data_mut(|data| {
        let mut rects = data.get_temp::<Vec<(String, Rect)>>(id).unwrap_or_default();
        rects.retain(|(key, _)| key != property);
        rects.push((property.to_owned(), response.rect));
        data.insert_temp(id, rects);
    });
}

#[cfg(test)]
pub(super) fn effect_checkbox_rect(ctx: &egui::Context, property: &str) -> Option<Rect> {
    ctx.data(|data| {
        data.get_temp::<Vec<(String, Rect)>>(egui::Id::new("effect_checkbox_test_rects"))
            .and_then(|rects| {
                rects
                    .into_iter()
                    .find_map(|(key, rect)| (key == property).then_some(rect))
            })
    })
}

use icons::{PROPERTY_ANIMATION_GUTTER, PROPERTY_ROW_HEIGHT};
#[cfg(test)]
const PROPERTY_ROW_GAP: f32 = icons::PROPERTY_ROW_GAP;

pub(super) fn compact_transform_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    compact_transform_row_with_leading(ui, label, |_| {}, body)
}

fn compact_transform_row_with_leading<R>(
    ui: &mut egui::Ui,
    label: &str,
    leading: impl FnOnce(&mut egui::Ui),
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    icons::property_columns(
        ui,
        PROPERTY_ANIMATION_GUTTER,
        leading,
        |ui, _| {
            ui.add(
                egui::Label::new(label)
                    .truncate()
                    .halign(egui::Align::LEFT)
                    .sense(egui::Sense::hover()),
            )
            .on_hover_text(label);
        },
        body,
    )
}

/// Constrain interactive edits around the current proportions. Bound the
/// multiplier as a whole so the other axes stay valid without changing ratios.
fn edit_scale<const N: usize>(
    values: &mut [f64; N],
    axis: usize,
    value: f64,
    linked: bool,
    min: f64,
    max: f64,
) {
    if linked {
        let lower = values.iter().map(|v| min / v).fold(0.0, f64::max);
        let upper = values.iter().map(|v| max / v).fold(f64::INFINITY, f64::min);
        let factor = (value / values[axis]).clamp(lower, upper.max(lower));
        for v in values {
            *v = (*v * factor).clamp(min, max);
        }
    } else {
        values[axis] = value.clamp(min, max);
    }
}

fn scale_link_button(ui: &mut egui::Ui, layer: &Layer) -> bool {
    let linked = !layer.scale_unlinked;
    icons::button(
        ui,
        if linked {
            icons::Icon::ScaleLink
        } else {
            icons::Icon::ScaleUnlink
        },
        linked,
        if linked {
            "Unlink scale proportions"
        } else {
            "Link scale proportions"
        },
    )
    .clicked()
}

fn transform_field_width(ui: &egui::Ui, axes: usize, key_toggles: usize) -> f32 {
    let toggle_width = key_toggles as f32 * 16.0;
    let visible_width = (ui.clip_rect().right() - ui.cursor().left()).max(0.0);
    icons::property_field_width(
        (ui.available_width().min(visible_width) - toggle_width).max(0.0),
        axes,
    )
}

fn is_valid_3d_parent_candidate(doc: &Document, child_id: &str, candidate_id: &str) -> bool {
    let mut current = Some(candidate_id.to_owned());
    let mut depth = 0;
    while let Some(id) = current {
        if id == child_id || depth >= 32 {
            return false;
        }
        current = aetherflow_headless::parenting3d::link(doc, &id).and_then(|link| link.parent);
        depth += 1;
    }
    true
}
pub(super) struct ParticleBakeJob {
    pub(super) session_id: u64,
    pub(super) revision: u64,
    pub(super) composition_id: String,
    pub(super) layer_id: String,
    pub(super) effect_index: usize,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) fps: aetherflow_headless::document::Time,
    pub(super) end_frame_exclusive: i64,
    pub(super) cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(super) result: std::sync::mpsc::Receiver<
        Result<aetherflow_headless::particle_bake::ParticleBakeRef, String>,
    >,
}

fn effect_reveal_index(
    effects: &[aetherflow_headless::document::Effect],
    stable_id: &str,
) -> Option<usize> {
    effects
        .iter()
        .position(|effect| effect.id.as_deref() == Some(stable_id))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum EffectRevealIdentity {
    Id(String),
    Legacy { index: usize, revision: u64 },
}
fn effect_reveal_index_by_identity(
    effects: &[aetherflow_headless::document::Effect],
    identity: &EffectRevealIdentity,
    revision: u64,
) -> Option<usize> {
    match identity {
        EffectRevealIdentity::Id(id) => effect_reveal_index(effects, id),
        EffectRevealIdentity::Legacy {
            index,
            revision: source_revision,
        } => {
            (*source_revision == revision && *index < effects.len() && effects[*index].id.is_none())
                .then_some(*index)
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum RampOwner {
    Layer {
        composition: String,
        layer: String,
        effect: EffectRevealIdentity,
    },
    Graph {
        composition: String,
        node: String,
    },
    Workflow {
        workflow: String,
        node: String,
    },
}

impl RampOwner {
    fn from_input(
        source: super::color_adjustments_ui::InputSource<'_>,
        effect: &Effect,
        revision: u64,
    ) -> Self {
        use super::color_adjustments_ui::InputSource;
        match source {
            InputSource::Layer {
                document,
                layer,
                effect_index,
            } => Self::Layer {
                composition: document.composition().id.clone(),
                layer: layer.id.clone(),
                effect: effect.id.as_ref().map_or(
                    EffectRevealIdentity::Legacy {
                        index: effect_index,
                        revision,
                    },
                    |id| EffectRevealIdentity::Id(id.clone()),
                ),
            },
            InputSource::CompositionGraph {
                document, node_id, ..
            } => Self::Graph {
                composition: document.composition().id.clone(),
                node: node_id.into(),
            },
            InputSource::Workflow {
                workflow,
                target_node,
                ..
            } => Self::Workflow {
                workflow: workflow.id.clone(),
                node: target_node.into(),
            },
        }
    }

    fn read_effect(&self, doc: &Document, revision: u64) -> Option<Effect> {
        match self {
            Self::Layer {
                composition,
                layer,
                effect,
            } => {
                let c = doc.compositions.iter().find(|c| c.id == *composition)?;
                let layer = c.layers.iter().find(|candidate| candidate.id == *layer)?;
                let index = effect_reveal_index_by_identity(&layer.effects, effect, revision)?;
                Some(layer.effects[index].clone())
            }
            Self::Graph { composition, node } => {
                let graph = aetherflow_headless::node_graph::get_for_composition(doc, composition)?;
                graph
                    .nodes
                    .into_iter()
                    .find(|candidate| candidate.id == *node)?
                    .effect
            }
            Self::Workflow { workflow, node } => {
                let workflow = aetherflow_headless::workflows::read(doc)
                    .ok()?
                    .workflows
                    .into_iter()
                    .find(|candidate| candidate.id == *workflow)?;
                workflow
                    .nodes
                    .into_iter()
                    .find(|candidate| candidate.id == *node)?
                    .effect
            }
        }
    }

    fn write_effect(
        &self,
        mut doc: Document,
        revision: u64,
        updated: Effect,
    ) -> Result<Document, String> {
        match self {
            Self::Layer {
                composition,
                layer,
                effect,
            } => {
                let target = doc
                    .compositions
                    .iter_mut()
                    .find(|c| c.id == *composition)
                    .and_then(|c| c.layers.iter_mut().find(|candidate| candidate.id == *layer))
                    .ok_or("Gradient Ramp layer is missing")?;
                let index = effect_reveal_index_by_identity(&target.effects, effect, revision)
                    .ok_or("Gradient Ramp is missing")?;
                target.effects[index] = updated;
                if editor::ensure_effect_ids(target) {
                    editor::feature(&mut doc, "effect-identities.v1");
                }
            }
            Self::Graph { composition, node } => {
                let before =
                    aetherflow_headless::node_graph::get_for_composition(&doc, composition)
                        .ok_or("Composition graph is missing")?;
                let mut after = before.clone();
                after
                    .nodes
                    .iter_mut()
                    .find(|candidate| candidate.id == *node)
                    .ok_or("Gradient Ramp node is missing")?
                    .effect = Some(updated);
                return super::composition_nodes::commit_composition_graph_edit(
                    &doc,
                    composition,
                    &before,
                    &after,
                );
            }
            Self::Workflow { workflow, node } => {
                let mut book = aetherflow_headless::workflows::read(&doc)?;
                book.workflows
                    .iter_mut()
                    .find(|candidate| candidate.id == *workflow)
                    .and_then(|w| w.nodes.iter_mut().find(|candidate| candidate.id == *node))
                    .ok_or("Gradient Ramp node is missing")?
                    .effect = Some(updated);
                aetherflow_headless::workflows::store(&mut doc, &book)?;
            }
        }
        Ok(doc)
    }
}

#[derive(Clone, PartialEq, Eq)]
struct RampPick {
    owner: RampOwner,
    axes: [&'static str; 2],
    session: u64,
    revision: u64,
}

#[derive(Clone, PartialEq)]
struct RampDrag {
    axes: [&'static str; 2],
    offset: Vec2,
    point: [f64; 2],
}

type RampPreviewResult = Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>;

#[derive(Default)]
pub(super) struct RampPreview {
    requested: Option<[f64; 2]>,
    pending: Option<(Arc<AtomicBool>, mpsc::Receiver<RampPreviewResult>)>,
    texture: Option<NativePreviewTexture>,
}

impl RampPreview {
    pub(super) fn take_texture(&mut self) -> Option<NativePreviewTexture> {
        if let Some((cancel, _)) = self.pending.take() {
            cancel.store(true, Ordering::Release);
        }
        self.requested = None;
        self.texture.take()
    }
}

fn ramp_drag_id() -> egui::Id {
    egui::Id::new("gradient-ramp-canvas-drag")
}

fn set_ramp_point(effect: &mut Effect, axes: [&str; 2], time: Time, point: [f64; 2]) {
    for (id, value) in axes.into_iter().zip(point) {
        if effect.animation.contains_key(id) {
            set_effect_numeric_key(effect, id, time, serde_json::json!(value));
        } else {
            effect.params.insert(id.into(), value);
        }
    }
}

fn ramp_pick_id() -> egui::Id {
    egui::Id::new("gradient-ramp-canvas-pick")
}

fn ramp_pick_button(ui: &mut egui::Ui, pick: Option<&RampPick>, label: &str) {
    if let Some(pick) = pick {
        let current = ui
            .ctx()
            .data(|data| data.get_temp::<RampPick>(ramp_pick_id()));
        let armed = current.as_ref() == Some(pick);
        if icons::button(
            ui,
            icons::Icon::Crosshair,
            armed,
            &format!("Place {label} in the Composition viewer"),
        )
        .clicked()
        {
            ui.ctx().data_mut(|data| {
                if armed {
                    data.remove::<RampPick>(ramp_pick_id());
                    data.remove::<RampDrag>(ramp_drag_id());
                } else {
                    data.remove::<RampDrag>(ramp_drag_id());
                    data.insert_temp(ramp_pick_id(), pick.clone());
                }
            });
            ui.ctx().request_repaint();
        }
    }
}

impl Studio {
    pub(super) fn cancel_stale_ramp_pick(&mut self, ctx: &egui::Context, composition: &str) {
        if let Some(pick) = ctx.data(|data| data.get_temp::<RampPick>(ramp_pick_id())) {
            let wrong_comp = match &pick.owner {
                RampOwner::Layer {
                    composition: target,
                    ..
                }
                | RampOwner::Graph {
                    composition: target,
                    ..
                } => target != composition,
                RampOwner::Workflow { .. } => false,
            };
            if self.session.session_id() != pick.session
                || self.session.revision() != pick.revision
                || wrong_comp
                || self.dialog_open()
                || ctx.input(|input| input.key_pressed(egui::Key::Escape) || !input.focused)
            {
                ctx.data_mut(|data| {
                    data.remove::<RampPick>(ramp_pick_id());
                    data.remove::<RampDrag>(ramp_drag_id());
                });
            }
        }
        self.ramp_pick_viewer = ctx
            .data(|data| data.get_temp::<RampPick>(ramp_pick_id()))
            .map(|pick| matches!(pick.owner, RampOwner::Workflow { .. }));
        if self.ramp_pick_viewer.is_some() {
            self.playing = false;
        } else {
            self.clear_ramp_preview();
        }
    }

    fn clear_ramp_preview(&mut self) {
        let texture = self.ramp_preview.take_texture();
        self.release_native_preview(texture);
    }

    #[allow(clippy::too_many_arguments)]
    fn update_ramp_preview(
        &mut self,
        ui: &egui::Ui,
        image_rect: Rect,
        viewport: Rect,
        document: &Document,
        workflow_target: Option<(&str, &str)>,
        time: Time,
        pick: &RampPick,
        effect: &Effect,
        point: [f64; 2],
    ) {
        if self.gpu_device_lost.is_some() || self.gpu_render_state.is_none() {
            return;
        }
        if let Some((_, rx)) = &self.ramp_preview.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.ramp_preview.pending = None;
                    if let Ok(output) = result {
                        let state = self.gpu_render_state.as_ref().unwrap();
                        let mut renderer = state.renderer.write();
                        let filter = eframe::wgpu::FilterMode::Linear;
                        let id = if let Some(existing) = &self.ramp_preview.texture {
                            renderer.update_egui_texture_from_wgpu_texture(
                                &state.device,
                                output.view(),
                                filter,
                                existing.id,
                            );
                            existing.id
                        } else {
                            renderer.register_native_texture(&state.device, output.view(), filter)
                        };
                        self.ramp_preview.texture = Some(NativePreviewTexture { id, output });
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.ramp_preview.pending = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(texture) = &self.ramp_preview.texture {
            ui.painter().with_clip_rect(viewport).image(
                texture.id,
                image_rect,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        if self.ramp_preview.pending.is_some() || self.ramp_preview.requested == Some(point) {
            return;
        }
        self.ramp_preview.requested = Some(point);
        let (tx, rx) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.ramp_preview.pending = Some((cancel.clone(), rx));
        let source = document.clone();
        let pick = pick.clone();
        let effect = effect.clone();
        let workflow_target =
            workflow_target.map(|(workflow, output)| (workflow.to_owned(), output.to_owned()));
        let divisor = preview::divisor(self.ux.prefs.preview_divisor).max(2);
        let repaint = ui.ctx().clone();
        std::thread::spawn(move || {
            let result = (|| {
                let mut draft = pick.owner.write_effect(source, pick.revision, effect)?;
                if let Some((workflow_id, output)) = workflow_target {
                    let book = aetherflow_headless::workflows::read(&draft)?;
                    let workflow = book
                        .workflows
                        .iter()
                        .find(|item| item.id == workflow_id)
                        .ok_or("Workflow disappeared while previewing the ramp")?;
                    draft = aetherflow_headless::workflows::build(&draft, workflow, &output)?.0;
                }
                let cancelled = || cancel.load(Ordering::Acquire);
                let size = [
                    draft.composition().width.div_ceil(divisor),
                    draft.composition().height.div_ceil(divisor),
                ];
                let rendered = if aetherflow_headless::node_graph::active(&draft) {
                    render::at_time_gpu_cancelable(&draft, time, &cancelled)
                } else {
                    render::viewport_gpu_cancelable(
                        &draft,
                        time,
                        [0.; 2],
                        1. / f64::from(divisor),
                        size,
                        &cancelled,
                    )
                }
                .map_err(|error| error.to_string())?;
                aetherflow_headless::gpu_display::prepare_sized(
                    &rendered, size[0], size[1], None, &cancelled,
                )
                .map(Arc::new)
                .map_err(|error| error.to_string())
            })();
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    pub(super) fn place_ramp_point(
        &mut self,
        ui: &egui::Ui,
        document: &Document,
        workflow: Option<(&str, &str)>,
        time: Time,
        image_rect: Rect,
        viewport: Rect,
    ) -> bool {
        use aetherflow_headless::effects;
        let ctx = ui.ctx();
        let Some(mut pick) = ctx.data(|data| data.get_temp::<RampPick>(ramp_pick_id())) else {
            return false;
        };
        match (&pick.owner, workflow) {
            (
                RampOwner::Workflow {
                    workflow: target, ..
                },
                Some((workflow, _)),
            ) if target == workflow => {}
            (RampOwner::Layer { composition, .. } | RampOwner::Graph { composition, .. }, None)
                if composition == &document.composition().id => {}
            _ => return false,
        }
        if self.dialog_open()
            || self.session.session_id() != pick.session
            || self.session.revision() != pick.revision
            || !image_rect.is_positive()
        {
            return false;
        }
        let Some(mut effect) = pick
            .owner
            .read_effect(document, pick.revision)
            .filter(|effect| {
                effects::is_gradient(&effect.kind) && effects::parameter(effect, "ramp_shape") != 0.
            })
        else {
            ctx.data_mut(|data| {
                data.remove::<RampPick>(ramp_pick_id());
                data.remove::<RampDrag>(ramp_drag_id());
            });
            self.clear_ramp_preview();
            return false;
        };
        let sampled = effects::animated(&effect, time);
        let screen_position = |axes: [&str; 2]| {
            let [x, y] = axes.map(|axis| effects::parameter(&sampled, axis) as f32);
            image_rect.min + egui::vec2(x * image_rect.width(), y * image_rect.height())
        };
        let committed = [
            screen_position(effects::RAMP_START),
            screen_position(effects::RAMP_END),
        ];
        let mut drag = ctx.data(|data| data.get_temp::<RampDrag>(ramp_drag_id()));
        let visible_point =
            |pos: egui::Pos2| viewport.contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id());
        if ctx.pointer_hover_pos().is_some_and(visible_point) || drag.is_some() {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let mut complete = None;
        for event in ctx.input(|input| input.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if drag.is_none() && visible_point(pos) => {
                    let nearest = [effects::RAMP_START, effects::RAMP_END]
                        .into_iter()
                        .zip(committed)
                        .filter(|(_, point)| point.distance(pos) <= 12.)
                        .min_by(|(axis_a, a), (axis_b, b)| {
                            a.distance(pos)
                                .total_cmp(&b.distance(pos))
                                .then_with(|| (*axis_b == pick.axes).cmp(&(*axis_a == pick.axes)))
                        });
                    let (axes, offset) = nearest
                        .map_or((pick.axes, Vec2::ZERO), |(axes, point)| (axes, point - pos));
                    drag = Some(RampDrag {
                        axes,
                        offset,
                        point: ramp_point_from_canvas(pos + offset, image_rect),
                    });
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(drag) = &mut drag {
                        drag.point = ramp_point_from_canvas(pos + drag.offset, image_rect);
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if let Some(drag) = drag.take() {
                        complete = Some((
                            drag.axes,
                            ramp_point_from_canvas(pos + drag.offset, image_rect),
                        ));
                    }
                }
                _ => {}
            }
        }
        if let Some((axes, point)) = complete {
            self.clear_ramp_preview();
            ctx.data_mut(|data| data.remove::<RampDrag>(ramp_drag_id()));
            set_ramp_point(&mut effect, axes, time, point);
            match pick
                .owner
                .write_effect(document.clone(), pick.revision, effect)
            {
                Ok(next) => {
                    let new_identity = match &pick.owner {
                        RampOwner::Layer {
                            composition,
                            layer,
                            effect: EffectRevealIdentity::Legacy { index, .. },
                        } => next
                            .compositions
                            .iter()
                            .find(|c| c.id == *composition)
                            .and_then(|c| c.layers.iter().find(|candidate| candidate.id == *layer))
                            .and_then(|l| l.effects.get(*index))
                            .and_then(|e| e.id.clone()),
                        _ => None,
                    };
                    self.replace_project(next);
                    pick.revision = self.session.revision();
                    pick.axes = axes;
                    if let (Some(id), RampOwner::Layer { effect, .. }) =
                        (new_identity, &mut pick.owner)
                    {
                        *effect = EffectRevealIdentity::Id(id);
                    }
                    ctx.data_mut(|data| data.insert_temp(ramp_pick_id(), pick));
                }
                Err(error) => self.status = error,
            }
            ctx.request_repaint();
            return true;
        }
        let mut points = committed;
        if let Some(drag) = drag {
            let [x, y] = drag.point;
            points[usize::from(drag.axes == effects::RAMP_END)] = image_rect.min
                + egui::vec2(
                    x as f32 * image_rect.width(),
                    y as f32 * image_rect.height(),
                );
            set_ramp_point(&mut effect, drag.axes, time, drag.point);
            self.update_ramp_preview(
                ui, image_rect, viewport, document, workflow, time, &pick, &effect, drag.point,
            );
            ctx.data_mut(|data| data.insert_temp(ramp_drag_id(), drag));
        }
        let painter = ui.painter().with_clip_rect(viewport);
        painter.text(
            viewport.center_top() + egui::vec2(0., 8.),
            egui::Align2::CENTER_TOP,
            "Drag either point or click to place · Esc to finish",
            egui::FontId::proportional(12.),
            Color32::WHITE,
        );
        painter.line_segment(points, egui::Stroke::new(1., Color32::WHITE));
        for ((axes, name), point) in [(effects::RAMP_START, "Start"), (effects::RAMP_END, "End")]
            .into_iter()
            .zip(points)
        {
            let color = if axes == pick.axes {
                Color32::LIGHT_BLUE
            } else {
                Color32::WHITE
            };
            painter.circle_stroke(point, 5., egui::Stroke::new(1.5, color));
            for axis in [egui::vec2(8., 0.), egui::vec2(0., 8.)] {
                painter.line_segment([point - axis, point + axis], egui::Stroke::new(1., color));
            }
            painter.text(
                point + egui::vec2(9., 0.),
                egui::Align2::LEFT_CENTER,
                name,
                egui::FontId::proportional(11.),
                color,
            );
        }
        true
    }
}

fn ramp_point_from_canvas(point: egui::Pos2, image_rect: Rect) -> [f64; 2] {
    [
        f64::from((point.x - image_rect.left()) / image_rect.width()).clamp(-16., 16.),
        f64::from((point.y - image_rect.top()) / image_rect.height()).clamp(-16., 16.),
    ]
}

struct EffectTimelineState<'a> {
    layer_id: &'a str,
    ruler: Rect,
    label_width: f32,
    view_start: f64,
    view_span: f64,
    frames: i64,
    time: aetherflow_headless::document::Time,
    document: &'a Document,
    session_id: u64,
    revision: u64,
    ctx: &'a egui::Context,
    events: &'a [egui::Event],
    key_hits: &'a mut Vec<(key_selection::KeyId, Rect)>,
}
impl Drop for ParticleBakeJob {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Release);
    }
}
fn particle_bake_job_matches_snapshot(
    job: &ParticleBakeJob,
    snapshot: &aetherflow_headless::session::Snapshot,
) -> bool {
    !job.cancel.load(std::sync::atomic::Ordering::Acquire)
        && snapshot.session_id == job.session_id
        && snapshot.revision == job.revision
        && snapshot
            .document
            .compositions
            .iter()
            .find(|composition| composition.id == job.composition_id)
            .and_then(|composition| {
                composition
                    .layers
                    .iter()
                    .find(|layer| layer.id == job.layer_id)
            })
            .and_then(|layer| layer.effects.get(job.effect_index))
            .is_some_and(|effect| effect.kind == "particles")
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectFolders {
    #[serde(default = "project_folder_version")]
    version: u32,
    #[serde(default)]
    folders: Vec<ProjectFolder>,
    #[serde(default)]
    memberships: std::collections::BTreeMap<String, String>,
}
fn project_folder_version() -> u32 {
    1
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct ProjectFolder {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
}
fn project_folders(doc: &Document) -> Result<ProjectFolders, String> {
    let folders: ProjectFolders = match doc.extensions.get(PROJECT_BROWSER_EXTENSION) {
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|e| format!("Project folders need repair: {e}")),
        None => Ok(ProjectFolders {
            version: 1,
            ..Default::default()
        }),
    }?;
    let mut ids = std::collections::BTreeSet::new();
    for folder in &folders.folders {
        if !ids.insert(&folder.id) {
            return Err("Duplicate Project folder ID".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        seen.insert(&folder.id);
        let mut parent = folder.parent.as_ref();
        while let Some(id) = parent {
            if !seen.insert(id) {
                return Err("Project folders contain a cycle".into());
            }
            let source = folders
                .folders
                .iter()
                .find(|f| &f.id == id)
                .ok_or("Project folder parent is missing")?;
            parent = source.parent.as_ref();
        }
    }
    Ok(folders)
}
fn store_project_folders(doc: &mut Document, folders: &ProjectFolders) -> Result<(), String> {
    if folders.folders.iter().any(|f| f.parent.is_some()) {
        editor::feature(doc, "project-folders.v2");
    }
    doc.extensions.insert(
        PROJECT_BROWSER_EXTENSION.into(),
        serde_json::to_value(folders).map_err(|e| e.to_string())?,
    );
    Ok(())
}
#[derive(Clone)]
struct ProjectRow {
    depth: usize,
    id: String,
    name: String,
    kind: String,
    size: [f64; 2],
    duration: Option<f64>,
    uses: usize,
    path: Option<String>,
    composition: bool,
}
impl ProjectRow {
    fn type_badge(&self) -> &'static str {
        if self.composition {
            "COMP"
        } else {
            match self.kind.as_str() {
                "video" => "VID",
                "audio" => "AUD",
                "image" => "IMG",
                "vector" => "SVG",
                "text" => "TEXT",
                "mesh" => "3D",
                "solid" => "SOL",
                "null" => "NULL",
                "shape" => "SHP",
                "folder" => "DIR",
                _ => "ITEM",
            }
        }
    }
    fn type_name(&self) -> &str {
        if self.composition {
            "Composition"
        } else {
            &self.kind
        }
    }
}
pub struct ItemDraft {
    pub id: String,
    pub name: String,
    pub size: [f64; 2],
    pub color: [f32; 4],
    pub original_color: [f64; 4],
    pub lock_aspect: bool,
    pub error: String,
}
fn project_tree(
    folders: &ProjectFolders,
    items: &[ProjectRow],
    closed: &std::collections::BTreeSet<String>,
    searching: bool,
) -> Vec<ProjectRow> {
    fn visit(
        parent: Option<&str>,
        depth: usize,
        folders: &ProjectFolders,
        items: &[ProjectRow],
        closed: &std::collections::BTreeSet<String>,
        searching: bool,
        out: &mut Vec<ProjectRow>,
    ) {
        if depth > 128 {
            return;
        }
        let mut children: Vec<_> = folders
            .folders
            .iter()
            .filter(|f| f.parent.as_deref() == parent)
            .collect();
        children.sort_by_key(|f| f.name.to_lowercase());
        for folder in children {
            out.push(ProjectRow {
                depth,
                id: folder.id.clone(),
                name: folder.name.clone(),
                kind: "folder".into(),
                size: [0., 0.],
                duration: None,
                uses: 0,
                path: None,
                composition: false,
            });
            if searching || !closed.contains(&folder.id) {
                visit(
                    Some(&folder.id),
                    depth + 1,
                    folders,
                    items,
                    closed,
                    searching,
                    out,
                );
            }
        }
        for item in items {
            let member = folders
                .memberships
                .get(&item.id)
                .filter(|id| folders.folders.iter().any(|f| &f.id == *id));
            if member.map(String::as_str) == parent {
                let mut row = item.clone();
                row.depth = depth;
                out.push(row);
            }
        }
    }
    // The document still has an implicit root for folder ownership and
    // persistence, but it is not an artist-facing Project item. Render
    // top-level folders and items directly so the Project panel does not add
    // an otherwise non-actionable "Project root" row.
    let mut out = Vec::new();
    visit(None, 0, folders, items, closed, searching, &mut out);
    out
}
pub struct LayerDrag {
    id: String,
    origin: egui::Pos2,
    position: egui::Pos2,
    revision: u64,
    session: u64,
    composition: String,
}
pub struct LayerMarquee {
    origin: egui::Pos2,
    current: egui::Pos2,
    base: std::collections::BTreeSet<String>,
    session: u64,
    revision: u64,
}
pub struct ClipDrag {
    id: String,
    origin: f32,
    current: f32,
    first: i64,
    last: i64,
    mode: i32,
    session: u64,
    revision: u64,
    composition: String,
}
pub struct ProjectDrag {
    id: String,
    origin: egui::Pos2,
    position: egui::Pos2,
}
fn clip_candidate(d: &ClipDrag, x: f32, width: f32, frames: i64) -> (i64, i64, i64) {
    let delta = ((x - d.origin) / width * frames as f32).round() as i64;
    match d.mode {
        -1 => ((d.first + delta).clamp(0, d.last - 1), d.last, 0),
        1 => (d.first, (d.last + delta).clamp(d.first + 1, frames), 0),
        _ => {
            let delta = delta.clamp(-d.first, frames - d.last);
            (d.first + delta, d.last + delta, delta)
        }
    }
}
const LABELS: [(&str, [u8; 3]); 8] = [
    ("Slate", [112, 140, 160]),
    ("Blue", [110, 163, 233]),
    ("Teal", [88, 190, 175]),
    ("Green", [136, 190, 116]),
    ("Yellow", [225, 194, 109]),
    ("Orange", [232, 158, 100]),
    ("Rose", [222, 126, 158]),
    ("Gray", [149, 158, 174]),
];
pub(super) fn is_audio(doc: &Document, layer: &Layer) -> bool {
    layer
        .source
        .as_ref()
        .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "audio"))
}
fn layer_color(doc: &Document, id: &str) -> Color32 {
    let c = LABELS[editor::label_index(doc, id)].1;
    Color32::from_rgb(c[0], c[1], c[2])
}
pub struct AudioPlayback {
    pub child: std::process::Child,
    pub file: PathBuf,
}
impl Drop for AudioPlayback {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.file);
    }
}
impl Studio {
    fn rename_project_item(&mut self, id: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.status = "An item name cannot be empty".into();
            return;
        }
        let mut doc = self.session.snapshot().document;
        if let Some(c) = doc.compositions.iter_mut().find(|c| c.id == id) {
            c.name = name.into();
        } else if let Some(a) = doc.assets.iter_mut().find(|a| a.id == id) {
            a.name = name.into();
        } else if let Ok(mut folders) = project_folders(&doc) {
            if let Some(f) = folders.folders.iter_mut().find(|f| f.id == id) {
                f.name = name.into();
                doc.extensions.insert(
                    PROJECT_BROWSER_EXTENSION.into(),
                    serde_json::to_value(folders).unwrap(),
                );
            }
        }
        self.replace_project(doc);
    }
    pub(super) fn remove_project_selection(&mut self) {
        self.remove_project_items(&self.project_selection.clone());
    }

    fn remove_project_items(&mut self, item: &str) {
        if item.is_empty() || item == ROOT_FOLDER || !self.flush_fields() {
            return;
        }

        let mut doc = self.session.snapshot().document;
        let mut ids: BTreeSet<_> = self.project_drag_ids(item).into_iter().collect();
        let mut folders = match project_folders(&doc) {
            Ok(folders) => folders,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        ids.retain(|id| {
            doc.compositions.iter().any(|comp| &comp.id == id)
                || doc.assets.iter().any(|asset| &asset.id == id)
                || folders.folders.iter().any(|folder| &folder.id == id)
        });
        if ids.is_empty() {
            return;
        }

        let mut remaining = doc.compositions.iter().filter(|c| !ids.contains(&c.id));
        let Some(replacement) = remaining.next() else {
            self.status = "Keep at least one composition in the project".into();
            return;
        };
        if let Some(comp) = std::iter::once(replacement).chain(remaining).find(|c| {
            c.layers
                .iter()
                .any(|layer| layer.source.as_ref().is_some_and(|id| ids.contains(id)))
        }) {
            self.status = format!(
                "An item is still used in {}. Remove its layers before deleting it.",
                comp.name
            );
            return;
        }
        if let Err(error) = Self::check_workflow_project_deletion(&doc, &ids) {
            self.status = error;
            return;
        }
        if folders.folders.iter().any(|folder| {
            ids.contains(&folder.id)
                && (folders.folders.iter().any(|child| {
                    child.parent.as_ref() == Some(&folder.id) && !ids.contains(&child.id)
                }) || folders
                    .memberships
                    .iter()
                    .any(|(item, parent)| parent == &folder.id && !ids.contains(item)))
        }) {
            self.status = "Move or select the folder contents before deleting the folder".into();
            return;
        }
        let active_removed = ids.contains(&doc.composition().id);
        if active_removed {
            doc.active_composition = Some(replacement.id.clone());
        }
        let deleted_comps: BTreeSet<_> = doc
            .compositions
            .iter()
            .filter(|comp| ids.contains(&comp.id))
            .map(|comp| comp.id.clone())
            .collect();
        doc.assets.retain(|a| !ids.contains(&a.id));
        doc.compositions.retain(|c| !ids.contains(&c.id));
        for extension in [
            aetherflow_headless::text::EXT,
            aetherflow_headless::node_graph::EXT,
            aetherflow_headless::captions::EXT,
        ] {
            if let Some(map) = doc
                .extensions
                .get_mut(extension)
                .and_then(|v| v.as_object_mut())
            {
                map.retain(|id, _| !ids.contains(id));
            }
        }
        for extension in [
            aetherflow_headless::markers::EXT,
            aetherflow_headless::tracking::EXT,
            aetherflow_headless::camera_solve::EXT,
            aetherflow_headless::roto::EXT,
        ] {
            if let Some(entries) = doc
                .extensions
                .get_mut(extension)
                .and_then(|v| v.as_array_mut())
            {
                entries.retain(|entry| {
                    !entry["composition"]
                        .as_str()
                        .is_some_and(|id| deleted_comps.contains(id))
                });
            }
        }

        folders.folders.retain(|f| !ids.contains(&f.id));
        folders.memberships.retain(|item, _| !ids.contains(item));
        if let Err(error) = store_project_folders(&mut doc, &folders) {
            self.status = error;
            return;
        }
        let revision = self.session.revision();
        self.replace_project(doc);
        if self.session.revision() == revision {
            return;
        }
        self.ux.project_selected.retain(|id| !ids.contains(id));
        if ids.contains(&self.project_selection) {
            self.project_selection = self
                .ux
                .project_selected
                .iter()
                .next()
                .cloned()
                .unwrap_or_default();
            self.alpha.item_view = false;
        }
        if self
            .ux
            .project_rename
            .as_ref()
            .is_some_and(|(id, _, _)| ids.contains(id))
        {
            self.ux.project_rename = None;
        }
        self.ux.closed_folders.retain(|id| !ids.contains(id));
        self.ux.comp_frames.retain(|id, _| !ids.contains(id));
        self.sync_comp_tabs();
        if active_removed {
            self.frame = 0;
        }
        self.status = format!("Deleted {} project item(s) · Cmd+Z to undo", ids.len());
    }

    fn check_workflow_project_deletion(
        doc: &Document,
        ids: &BTreeSet<String>,
    ) -> Result<(), String> {
        use aetherflow_headless::workflows;
        for workflow in workflows::read(doc)?.workflows {
            if let Some(node) = workflow
                .nodes
                .iter()
                .find(|node| node.item.as_ref().is_some_and(|id| ids.contains(id)))
            {
                return Err(format!(
                    "{} in {} still uses this item. Reassign or delete the node first.",
                    node.name, workflow.name
                ));
            }
        }
        if workflows::timeline_bridges(doc)?
            .bridges
            .iter()
            .any(|bridge| {
                ids.contains(&bridge.target_composition)
                    || ids.contains(&bridge.generated_composition)
                    || bridge
                        .instance_composition
                        .as_ref()
                        .is_some_and(|id| ids.contains(id))
            })
        {
            return Err("Disconnect the composition in the Node Editor before deleting it.".into());
        }
        Ok(())
    }
    pub(super) fn replace_project(&mut self, mut doc: Document) {
        // Remove deleted-layer material bindings before materialization validates the document.
        aetherflow_headless::lighting::prune(&mut doc);
        let remaining: std::collections::BTreeSet<_> = doc
            .compositions
            .iter()
            .flat_map(|c| c.layers.iter().map(|l| l.id.clone()))
            .collect();
        if let Some(map) = doc
            .extensions
            .get_mut(parenting::EXT)
            .and_then(|v| v.as_object_mut())
        {
            map.retain(|id, _| remaining.contains(id));
        }
        let eligible_children: BTreeSet<_> = doc
            .compositions
            .iter()
            .flat_map(|composition| &composition.layers)
            .filter(|layer| aetherflow_headless::parenting3d::eligible_child(layer))
            .map(|layer| layer.id.clone())
            .collect();
        let mut valid_parent_pairs = BTreeSet::new();
        for composition in &doc.compositions {
            let children: Vec<_> = composition
                .layers
                .iter()
                .filter(|layer| aetherflow_headless::parenting3d::eligible_child(layer))
                .map(|layer| layer.id.clone())
                .collect();
            let parents: Vec<_> = composition
                .layers
                .iter()
                .filter(|layer| aetherflow_headless::parenting3d::eligible_parent(layer))
                .map(|layer| layer.id.clone())
                .collect();
            for child in &children {
                for parent in &parents {
                    valid_parent_pairs.insert((child.clone(), parent.clone()));
                }
            }
        }
        if let Some(map) = doc
            .extensions
            .get_mut(aetherflow_headless::parenting3d::EXT)
            .and_then(|v| v.as_object_mut())
        {
            map.retain(|id, value| {
                eligible_children.contains(id)
                    && serde_json::from_value::<aetherflow_headless::parenting3d::Link>(
                        value.clone(),
                    )
                    .is_ok_and(|link| {
                        link.parent
                            .is_none_or(|parent| valid_parent_pairs.contains(&(id.clone(), parent)))
                    })
            });
        }
        if let Err(e) = editor::materialize_sources(&mut doc) {
            self.status = e.to_string();
            return;
        }
        self.apply(vec![Command::ReplaceDocument { document: doc }]);
    }
    pub(super) fn collect_project(&mut self) {
        if !self.flush_fields() {
            return;
        }
        self.playing = false;
        let Some(folder) = rfd::FileDialog::new()
            .set_title("Collect project and media")
            .pick_folder()
        else {
            return;
        };
        let output = folder.join(format!(
            "AetherFlow Project {}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let result = (|| -> aetherflow_headless::Result<()> {
            std::fs::create_dir(&output)
                .map_err(|e| aetherflow_headless::error("IO_ERROR", "collect", &e.to_string()))?;
            let doc = storage::stage_media(
                &self.session.snapshot().document,
                &output,
                &AtomicBool::new(false),
            )?;
            let path = output.join("Project.afp");
            storage::atomic_write(
                &path,
                &storage::project_bytes(&doc, &path)?,
                storage::Fault::None,
            )
        })();
        self.status = match result {
            Ok(()) => format!("Project and media collected: {}", output.display()),
            Err(e) => e.to_string(),
        };
        self.last_export = Some(output);
    }
    pub(super) fn new_item(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let mut doc = self.session.snapshot().document;
        let id = editor::unique_layer_id(&doc);
        doc.assets.push(ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            id: id.clone(),
            name: "Solid".into(),
            kind: "solid".into(),
            size: [320., 180.],
            color_linear: [0.45, 0.2, 0.8, 1.],
            path: None,
            duration: None,
        });
        editor::feature(&mut doc, "project-items.v1");
        self.replace_project(doc);
        self.project_selection = id;
        self.edit_item();
    }
    #[cfg(test)]
    pub(super) fn new_composition(&mut self) {
        self.open_composition_dialog(true);
        let draft = self.settings.take().unwrap();
        self.commit_composition_dialog(&draft).unwrap();
    }
    pub(super) fn sync_comp_tabs(&mut self) {
        let snap = self.session.snapshot();
        if self.ux.comp_session != Some(snap.session_id) {
            self.ux.open_comps.clear();
            self.ux.comp_frames.clear();
            self.ux.comp_session = Some(snap.session_id);
        }
        self.ux
            .open_comps
            .retain(|id| snap.document.compositions.iter().any(|c| &c.id == id));
        let active = &snap.document.composition().id;
        if !self.ux.open_comps.contains(active) {
            self.ux.open_comps.push(active.clone());
        }
    }
    fn close_comp_tab(&mut self, id: &str) {
        self.sync_comp_tabs();
        if self.ux.open_comps.len() <= 1 {
            return;
        }
        if self.session.snapshot().document.composition().id == id {
            let index = self
                .ux
                .open_comps
                .iter()
                .position(|open| open == id)
                .unwrap_or(0);
            let next = self.ux.open_comps[if index > 0 { index - 1 } else { 1 }].clone();
            self.activate_comp(&next);
            if self.session.snapshot().document.composition().id != next {
                return;
            }
        }
        self.ux.open_comps.retain(|open| open != id);
    }
    fn composition_tabs(&mut self, ui: &mut egui::Ui) {
        self.sync_comp_tabs();
        let doc = self.session.snapshot().document;
        let active = doc.composition().id.clone();
        let mut switch = None;
        let mut close = None;
        egui::ScrollArea::horizontal()
            .id_salt("composition-tabs")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    for id in &self.ux.open_comps {
                        let Some(comp) = doc.compositions.iter().find(|c| &c.id == id) else {
                            continue;
                        };
                        let selected = id == &active;
                        let row = egui::Frame::new()
                            .fill(if selected {
                                Color32::from_rgb(44, 50, 58)
                            } else {
                                Color32::from_rgb(29, 31, 38)
                            })
                            .inner_margin(egui::Margin::symmetric(5, 2))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(egui::Button::new(&comp.name).frame(false))
                                        .on_hover_text("Switch composition")
                                        .clicked()
                                    {
                                        switch = Some(id.clone());
                                    }
                                    if self.ux.open_comps.len() > 1
                                        && ui
                                            .small_button("×")
                                            .on_hover_text(
                                                "Close tab · composition stays in Project",
                                            )
                                            .clicked()
                                    {
                                        close = Some(id.clone());
                                    }
                                });
                            });
                        if selected {
                            ui.painter().hline(
                                row.response.rect.x_range(),
                                row.response.rect.bottom(),
                                egui::Stroke::new(2., Color32::from_rgb(112, 140, 160)),
                            );
                        }
                    }
                });
            });
        if let Some(id) = switch {
            self.activate_comp(&id);
            self.alpha.item_view = false;
        }
        if let Some(id) = close {
            self.close_comp_tab(&id);
        }
    }
    pub(super) fn activate_comp(&mut self, id: &str) {
        if !self.flush_fields() {
            return;
        }
        let mut candidate = self.session.snapshot().document;
        candidate.active_composition = Some(id.into());
        if let Err(e) = editor::timeline_frames(&candidate) {
            self.status = e.to_string();
            return;
        }
        self.sync_comp_tabs();
        let previous = self.session.snapshot().document.composition().id.clone();
        self.ux.comp_frames.insert(previous, self.frame);
        match self.session.activate(id) {
            Ok(()) => {
                if !self.ux.open_comps.iter().any(|open| open == id) {
                    self.ux.open_comps.push(id.into());
                }
                self.playing = false;
                self.frame = self
                    .ux
                    .comp_frames
                    .get(id)
                    .copied()
                    .unwrap_or(0)
                    .clamp(0, editor::timeline_frames(&candidate).unwrap_or(1) - 1);
                self.fields_for = None;
                self.ensure_selection();
                self.project_selection = id.into();
                self.requested = None;
                self.shown = None;
                self.status = "Composition opened".into();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    pub(super) fn add_instance(&mut self) {
        self.insert_project_items(&self.project_selection.clone(), self.frame, None);
    }
    pub(super) fn drop_instance_on_canvas(&mut self, source: &str, point: [f64; 2]) {
        self.insert_project_items(source, self.frame, Some(point));
    }
    pub(super) fn import_items(&mut self) {
        if !self.flush_fields() {
            return;
        }
        self.playing = false;
        let Some(paths) = rfd::FileDialog::new()
            .set_title("Import project items")
            .add_filter(
                "Supported media",
                aetherflow_headless::media::IMPORT_EXTENSIONS,
            )
            .pick_files()
        else {
            return;
        };
        self.import_paths(paths);
    }
    pub(super) fn import_paths(&mut self, paths: Vec<PathBuf>) {
        if !self.flush_fields() {
            return;
        }
        let mut doc = self.session.snapshot().document;
        let mut errors = vec![];
        let mut count = 0;
        let mut imported = std::collections::BTreeSet::new();
        for path in paths {
            let id = editor::unique_layer_id(&doc);
            match aetherflow_headless::media::import(
                &path,
                &aetherflow_headless::media::media_directory(&self.path),
                id,
            ) {
                Ok(item) => {
                    self.project_selection = item.id.clone();
                    imported.insert(item.id.clone());
                    doc.assets.push(item);
                    count += 1;
                }
                Err(e) => errors.push(format!(
                    "{}: {e}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )),
            }
        }
        if count > 0 {
            editor::feature(&mut doc, "project-items.v1");
            editor::feature(&mut doc, "media-sources.v1");
            if let Ok(mut folders) = project_folders(&doc) {
                if folders
                    .folders
                    .iter()
                    .any(|f| f.id == self.alpha.project_folder_filter)
                {
                    for id in &imported {
                        folders
                            .memberships
                            .insert(id.clone(), self.alpha.project_folder_filter.clone());
                    }
                    let _ = store_project_folders(&mut doc, &folders);
                }
            }
            self.replace_project(doc);
            self.ux.project_selected = imported;
        }
        self.status = if errors.is_empty() {
            format!("Imported {count} project items. Select an item and Add to composition.")
        } else {
            format!("Imported {count}; {}", errors.join(" · "))
        };
    }
    pub(super) fn edit_item(&mut self) {
        let doc = self.session.snapshot().document;
        if let Some(item) = doc.assets.iter().find(|a| a.id == self.project_selection) {
            self.item_editor = Some(ItemDraft {
                id: item.id.clone(),
                name: item.name.clone(),
                size: item.size,
                color: solid_color_to_srgb(item.color_linear),
                original_color: item.color_linear,
                lock_aspect: true,
                error: String::new(),
            });
        }
    }
    pub(super) fn make_source(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let mut doc = self.session.snapshot().document;
        let Some(layer) = self.layer() else {
            return;
        };
        if layer.source.is_some() {
            return;
        }
        let id = editor::unique_layer_id(&doc);
        if layer.shape.is_some() {
            editor::feature(&mut doc, "project-shapes.v1");
        }
        doc.assets.push(ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: layer.shape.clone(),
            id: id.clone(),
            name: layer.name.clone(),
            kind: "solid".into(),
            size: layer.size,
            color_linear: layer.color_linear,
            path: None,
            duration: None,
        });
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == layer.id)
            .unwrap()
            .source = Some(id.clone());
        editor::feature(&mut doc, "project-items.v1");
        self.replace_project(doc);
        self.project_selection = id;
    }
    pub(super) fn item_editor_ui(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.item_editor.take() else {
            return;
        };
        let mut doc = self.session.snapshot().document;
        let Some(item) = doc.assets.iter().find(|item| item.id == draft.id) else {
            return;
        };
        let solid = item.kind == "solid";
        let comp = doc.composition();
        let comp_size = [f64::from(comp.width), f64::from(comp.height)];
        let modal = egui::Modal::new(egui::Id::new("project_item_editor")).show(ctx, |ui| {
            if solid {
                solid_settings_fields(
                    ui,
                    &mut draft.name,
                    &mut draft.size,
                    &mut draft.color,
                    &mut draft.lock_aspect,
                    comp_size,
                );
                ui.small("Changes apply to every layer using this solid.");
            } else {
                ui.heading("Project Item");
                ui.text_edit_singleline(&mut draft.name);
                if let Some(path) = &item.path {
                    ui.label(path);
                }
            }
            if !draft.error.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, &draft.error);
            }
            settings_dialog_actions(ui)
        });
        let (confirm, cancel) = modal.inner;
        if confirm {
            doc.assets
                .iter_mut()
                .find(|item| item.id == draft.id)
                .unwrap()
                .name = draft.name.trim().to_owned();
            let result = if solid {
                let color = if solid_color_to_srgb(draft.original_color) == draft.color {
                    draft.original_color
                } else {
                    solid_color_to_linear(draft.color)
                };
                editor::visual_item(&doc, &draft.id, draft.size, color)
            } else {
                doc.validate().map(|()| doc)
            };
            match result {
                Ok(document) => {
                    self.apply(vec![Command::ReplaceDocument { document }]);
                    return;
                }
                Err(error) => draft.error = error.to_string(),
            }
        }
        if !cancel && !modal.should_close() {
            self.item_editor = Some(draft);
        }
    }
    fn project_item_response(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        id: &str,
        path: Option<&str>,
    ) {
        for event in ui.ctx().input(|i| i.events.clone()) {
            match event {
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                }
                | egui::Event::WindowFocused(false) => {
                    self.project_drag = None;
                    self.alpha.project_canvas_drop = None;
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if response.rect.contains(pos)
                    && ui.clip_rect().contains(pos)
                    && ui.ctx().layer_id_at(pos) == Some(ui.layer_id()) =>
                {
                    self.project_drag = Some(ProjectDrag {
                        id: id.into(),
                        origin: pos,
                        position: pos,
                    });
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(d) = &mut self.project_drag {
                        d.position = pos;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if let Some(d) = self.project_drag.take() {
                        let folder = self
                            .alpha
                            .project_folder_targets
                            .iter()
                            .find(|(_, rect, layer)| {
                                rect.contains(pos) && ui.ctx().layer_id_at(pos) == Some(*layer)
                            })
                            .map(|(id, _, _)| id.clone());
                        if pos.distance(d.origin) > 4. && !self.dialog_open() {
                            if let Some(folder) = folder {
                                if self.flush_fields() {
                                    let fresh = self.session.snapshot().document;
                                    self.assign_project_folder(
                                        &fresh,
                                        &d.id,
                                        if folder == ROOT_FOLDER {
                                            None
                                        } else {
                                            Some(&folder)
                                        },
                                    );
                                }
                                continue;
                            }
                            // The implicit root is deliberately not rendered
                            // as a fake folder row. Dropping in the Project
                            // panel itself still provides the corresponding
                            // way to move an item back to the top level.
                            if self.ux.project_rect.is_some_and(|rect| rect.contains(pos)) {
                                if self.flush_fields() {
                                    let fresh = self.session.snapshot().document;
                                    self.assign_project_folder(&fresh, &d.id, None);
                                }
                                continue;
                            }
                        }
                        if pos.distance(d.origin) > 4.
                            && self.authoring.nodes.open
                            && !self.ux.prefs.hidden_panels.contains("Node Editor")
                            && self
                                .authoring
                                .nodes
                                .workflows
                                .canvas_drop
                                .is_some_and(|(r, l)| {
                                    r.contains(pos) && ui.ctx().layer_id_at(pos) == Some(l)
                                })
                        {
                            let ids = self.project_drag_ids(&d.id);
                            self.drop_workflow_items(&ids, pos);
                            continue;
                        }
                        if pos.distance(d.origin) > 4.
                            && !self.timeline_drop.contains(pos)
                            && !self.dialog_open()
                        {
                            self.alpha.project_canvas_drop = Some((d.id, pos));
                            continue;
                        }
                        if pos.distance(d.origin) > 4.
                            && self.timeline_drop.contains(pos)
                            && self
                                .ux
                                .timeline_layer
                                .is_none_or(|layer| ui.ctx().layer_id_at(pos) == Some(layer))
                            && !self.dialog_open()
                            && self.flush_fields()
                        {
                            let fresh = self.session.snapshot().document;
                            let frame = self.project_drop_frame(pos, &fresh);
                            self.insert_project_items(&d.id, frame, None);
                        }
                    }
                }
                _ => (),
            }
        }
        response.context_menu(|ui| {
            let doc = self.session.snapshot().document;
            let folders = project_folders(&doc).unwrap_or_default();
            let folder = folders.folders.iter().find(|folder| folder.id == id);
            let comp = doc.compositions.iter().find(|comp| comp.id == id);
            let asset = doc.assets.iter().find(|asset| asset.id == id);
            let name = folder
                .map(|folder| &folder.name)
                .or_else(|| comp.map(|comp| &comp.name))
                .or_else(|| asset.map(|asset| &asset.name));
            if let Some(name) = name {
                if ui.button("Rename…").clicked() {
                    self.select_project_items(id, egui::Modifiers::NONE);
                    self.ux.project_rename = Some((id.into(), name.clone(), true));
                    ui.close();
                }
                let multiple =
                    self.ux.project_selected.contains(id) && self.ux.project_selected.len() > 1;
                let label = if multiple {
                    "Delete Selected Items"
                } else {
                    "Delete"
                };
                if ui.button(label).clicked() {
                    self.remove_project_items(id);
                    ui.close();
                }
                ui.separator();
            }
            if id == ROOT_FOLDER || folder.is_some() {
                if ui.button("New Folder Inside").clicked() {
                    self.alpha.project_folder_filter = id.into();
                    self.add_project_folder();
                    ui.close();
                }
                if ui.button("Expand selected folders").clicked() {
                    self.expand_project_selection(id, true);
                    ui.close();
                }
                if ui.button("Collapse selected folders").clicked() {
                    self.expand_project_selection(id, false);
                    ui.close();
                }
                return;
            }
            if ui.button("Make composition from item").clicked() {
                if self.flush_fields() {
                    match editor::composition_from_item(&self.session.snapshot().document, id) {
                        Ok((next, composition)) => {
                            self.replace_project(next);
                            self.activate_comp(&composition);
                            self.alpha.item_view = false;
                        }
                        Err(e) => self.status = e.to_string(),
                    }
                }
                ui.close();
            }
            if ui.button("Open in Item viewer").clicked() {
                self.project_selection = id.into();
                self.open_source_view();
                ui.close();
            }
            let composition = comp.is_some();
            if !composition && ui.button("Edit source properties…").clicked() {
                self.project_selection = id.into();
                self.edit_item();
                ui.close();
            }
            if composition && ui.button("Open composition").clicked() {
                self.activate_comp(id);
                self.alpha.item_view = false;
                ui.close();
            }
            if let Some(path) = path {
                if ui.button("Reveal in Finder").clicked() {
                    self.status = match std::process::Command::new("/usr/bin/open")
                        .arg("-R")
                        .arg(path)
                        .spawn()
                    {
                        Ok(_) => "Source revealed in Finder".into(),
                        Err(e) => e.to_string(),
                    };
                    ui.close();
                }
                ui.add(egui::Label::new(path).wrap());
            }
        });
    }
    pub(super) fn project_drag_feedback(
        &self,
        ui: &egui::Ui,
        doc: &Document,
        canvas: Rect,
        scale: f32,
    ) {
        let Some(drag) = self
            .project_drag
            .as_ref()
            .filter(|d| d.position.distance(d.origin) > 4.)
        else {
            return;
        };
        if self.dialog_open() {
            return;
        }
        let point = drag.position;
        let asset = doc.assets.iter().find(|a| a.id == drag.id);
        let comp = doc.compositions.iter().find(|c| c.id == drag.id);
        let name = asset
            .map(|a| a.name.as_str())
            .or_else(|| comp.map(|c| c.name.as_str()))
            .unwrap_or("Project item");
        let accent = Color32::from_rgb(112, 140, 160);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("project-drag-feedback"),
        ));
        let target = if self.authoring.nodes.open
            && self
                .authoring
                .nodes
                .workflows
                .canvas_drop
                .is_some_and(|(r, l)| r.contains(point) && ui.ctx().layer_id_at(point) == Some(l))
        {
            "Add Object instances to workflow".to_owned()
        } else if self
            .alpha
            .project_folder_targets
            .iter()
            .any(|(_, rect, layer)| {
                rect.contains(point) && ui.ctx().layer_id_at(point) == Some(*layer)
            })
        {
            "Move to folder".to_owned()
        } else if self.timeline_drop.contains(point) {
            let frame = self.project_drop_frame(point, doc);
            painter.line_segment(
                [
                    egui::pos2(point.x, self.timeline_drop.top()),
                    egui::pos2(point.x, self.timeline_drop.bottom()),
                ],
                egui::Stroke::new(2., accent),
            );
            format!("Add at frame {frame}")
        } else if canvas.contains(point) && ui.ctx().layer_id_at(point) == Some(ui.layer_id()) {
            let size = asset
                .map(|a| a.size)
                .or_else(|| comp.map(|c| [c.width as f64, c.height as f64]));
            if let Some(size) = size {
                let bounds = Rect::from_center_size(
                    point,
                    egui::vec2(size[0] as f32, size[1] as f32) * scale,
                );
                let clipped = painter.with_clip_rect(canvas);
                clipped.rect_filled(bounds, 0., accent.gamma_multiply(0.12));
                clipped.rect_stroke(
                    bounds,
                    0.,
                    egui::Stroke::new(1., accent),
                    egui::StrokeKind::Inside,
                );
                clipped.line_segment(
                    [point - egui::vec2(6., 0.), point + egui::vec2(6., 0.)],
                    egui::Stroke::new(1., accent),
                );
                clipped.line_segment(
                    [point - egui::vec2(0., 6.), point + egui::vec2(0., 6.)],
                    egui::Stroke::new(1., accent),
                );
            }
            format!("Place at frame {}", self.frame)
        } else {
            "Drag to composition, timeline or folder".into()
        };
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let text = format!("{name}\n{target} · Esc to cancel");
        let galley = painter.layout(text, egui::FontId::proportional(11.), Color32::WHITE, 240.);
        let size = galley.size() + egui::vec2(16., 10.);
        let screen = ui.ctx().content_rect();
        let position = egui::pos2(
            (point.x + 16.)
                .min(screen.right() - size.x)
                .max(screen.left()),
            (point.y + 18.)
                .min(screen.bottom() - size.y)
                .max(screen.top()),
        );
        painter.rect_filled(
            Rect::from_min_size(position, size),
            4.,
            Color32::from_rgb(38, 36, 46),
        );
        painter.galley(position + egui::vec2(8., 5.), galley, Color32::WHITE);
    }
    pub(super) fn add_project_folder(&mut self) {
        let snapshot = self.session.snapshot();
        let folders = match project_folders(&snapshot.document) {
            Ok(folders) => folders,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        let name = (1..)
            .map(|number| format!("Untitled {number}"))
            .find(|name| {
                !folders
                    .folders
                    .iter()
                    .any(|folder| folder.name.eq_ignore_ascii_case(name))
            })
            .expect("a project has a finite number of folders");
        let parent = self.alpha.project_folder_filter.clone();
        self.create_project_folder(&snapshot.document, &name);
        if self.session.revision() == snapshot.revision {
            return;
        }
        let mut ancestor = Some(parent.as_str());
        while let Some(id) = ancestor {
            self.ux.closed_folders.remove(id);
            ancestor = folders
                .folders
                .iter()
                .find(|folder| folder.id == id)
                .and_then(|folder| folder.parent.as_deref());
        }
        self.show_layers = true;
        self.ux.prefs.hidden_panels.remove("Project");
        self.ux.prefs.collapsed_panels.remove("Project");
        let id = self.alpha.project_folder_filter.clone();
        self.select_project_items(&id, egui::Modifiers::NONE);
        self.ux.project_rename = Some((id, name, true));
    }
    fn create_project_folder(&mut self, doc: &Document, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.status = "Folder needs a name".into();
            return;
        }
        if name.len() > 80 {
            self.status = "Folder names are limited to 80 characters".into();
            return;
        }
        let mut next = doc.clone();
        let mut folders = match project_folders(&next) {
            Ok(folders) => folders,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        if folders
            .folders
            .iter()
            .any(|folder| folder.name.eq_ignore_ascii_case(name))
        {
            self.status = "A folder with that name already exists".into();
            return;
        }
        if folders.folders.len() >= 128 {
            self.status = "This project already has 128 folders".into();
            return;
        }
        let id = (1..)
            .map(|n| format!("folder-{n}"))
            .find(|id| !folders.folders.iter().any(|folder| folder.id == *id))
            .unwrap();
        folders.folders.push(ProjectFolder {
            id: id.clone(),
            name: name.into(),
            parent: folders
                .folders
                .iter()
                .any(|f| f.id == self.alpha.project_folder_filter)
                .then(|| self.alpha.project_folder_filter.clone()),
        });
        if let Err(error) = store_project_folders(&mut next, &folders) {
            self.status = error;
            return;
        }
        self.ux
            .closed_folders
            .remove(&self.alpha.project_folder_filter);
        self.alpha.project_folder_filter = id;
        self.replace_project(next);
        self.status = "Project folder created".into();
    }
    fn expand_project_selection(&mut self, id: &str, expand: bool) {
        let doc = self.session.snapshot().document;
        let Ok(folders) = project_folders(&doc) else {
            return;
        };
        for target in self.project_drag_ids(id) {
            if target == ROOT_FOLDER || folders.folders.iter().any(|f| f.id == target) {
                if expand {
                    self.ux.closed_folders.remove(&target);
                } else {
                    self.ux.closed_folders.insert(target);
                }
            }
        }
    }
    fn assign_project_folder(&mut self, doc: &Document, item: &str, folder: Option<&str>) {
        let mut next = doc.clone();
        let mut folders = match project_folders(&next) {
            Ok(folders) => folders,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        if folder.is_some_and(|target| !folders.folders.iter().any(|f| f.id == target)) {
            self.status = "That Project folder no longer exists".into();
            return;
        }
        let ids = self.project_drag_ids(item);
        for id in &ids {
            if id == ROOT_FOLDER {
                self.status = "The Project root cannot be moved".into();
                return;
            }
            if let Some(entry) = folders.folders.iter_mut().find(|f| &f.id == id) {
                entry.parent = folder.map(str::to_owned);
            } else if let Some(target) = folder {
                folders.memberships.insert(id.clone(), target.into());
            } else {
                folders.memberships.remove(id);
            }
        }
        // Validate the entire proposed tree before publishing any part of a group move.
        let mut candidate = next.clone();
        if let Err(error) = store_project_folders(&mut candidate, &folders)
            .and_then(|_| project_folders(&candidate).map(|_| ()))
        {
            self.status = error;
            return;
        }
        if let Some(target) = folder {
            self.ux.closed_folders.remove(target);
        }
        if let Err(error) = store_project_folders(&mut next, &folders) {
            self.status = error;
            return;
        }
        self.replace_project(next);
        self.status = "Project item organized".into();
    }
    pub(super) fn project_contents(&mut self, ui: &mut egui::Ui, doc: &Document) {
        self.project_preview_header(ui, doc);
        self.ux.project_rect = Some(ui.max_rect());
        self.ux.project_layer = Some(ui.layer_id());
        self.alpha.project_folder_targets.clear();
        let folders = match project_folders(doc) {
            Ok(folders) => folders,
            Err(error) => {
                ui.colored_label(Color32::LIGHT_RED, error);
                ProjectFolders::default()
            }
        };
        if !self.alpha.project_folder_filter.is_empty()
            && self.alpha.project_folder_filter != ROOT_FOLDER
            && !folders
                .folders
                .iter()
                .any(|f| f.id == self.alpha.project_folder_filter)
        {
            self.alpha.project_folder_filter.clear();
        }
        ui.horizontal(|ui| {
            ui.add_sized(
                [ui.available_width().clamp(180., 340.) - 2., 20.],
                egui::TextEdit::singleline(&mut self.alpha.project_search)
                    .hint_text("Search project"),
            );
        });
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("project_filter")
                .selected_text(if self.alpha.project_filter.is_empty() {
                    "All items"
                } else {
                    &self.alpha.project_filter
                })
                .width(92.)
                .show_ui(ui, |ui| {
                    for filter in [
                        "All items",
                        "Compositions",
                        "Footage",
                        "Images",
                        "Video",
                        "Audio",
                        "Vectors",
                        "3D",
                        "Solids",
                    ] {
                        let value = if filter == "All items" { "" } else { filter };
                        ui.selectable_value(&mut self.alpha.project_filter, value.into(), filter);
                    }
                });
            ui.small(format!(
                "{} items",
                doc.compositions.len() + doc.assets.len()
            ));
        });
        ui.separator();

        let mut rows = Vec::with_capacity(doc.compositions.len() + doc.assets.len());
        for c in &doc.compositions {
            rows.push(ProjectRow {
                depth: 0,
                id: c.id.clone(),
                name: c.name.clone(),
                kind: "composition".into(),
                size: [c.width as f64, c.height as f64],
                duration: Some(c.duration.seconds()),
                uses: doc
                    .compositions
                    .iter()
                    .flat_map(|other| &other.layers)
                    .filter(|layer| layer.source.as_deref() == Some(&c.id))
                    .count(),
                path: None,
                composition: true,
            });
        }
        for item in doc.assets.iter().filter(|a| {
            a.kind != "text"
                && aetherflow_headless::text::source(doc, &a.id).is_none()
                && !aetherflow_headless::roto::read(doc)
                    .iter()
                    .flat_map(|o| &o.frames)
                    .any(|f| f.alpha == a.id || f.segmentation == a.id)
        }) {
            rows.push(ProjectRow {
                depth: 0,
                id: item.id.clone(),
                name: item.name.clone(),
                kind: if item.shape.is_some() {
                    "shape".into()
                } else {
                    item.kind.clone()
                },
                size: item.size,
                duration: item.duration,
                uses: doc
                    .compositions
                    .iter()
                    .flat_map(|c| &c.layers)
                    .filter(|layer| layer.source.as_deref() == Some(&item.id))
                    .count(),
                path: item.path.clone(),
                composition: false,
            });
        }
        let search = self.alpha.project_search.trim().to_lowercase();
        rows.retain(|row| {
            let matches_search = search.is_empty()
                || row.name.to_lowercase().contains(&search)
                || row.kind.to_lowercase().contains(&search)
                || row.id.to_lowercase().contains(&search);
            let matches_filter = match self.alpha.project_filter.as_str() {
                "Compositions" => row.composition,
                "Footage" => !row.composition && row.kind != "solid",
                "Images" => row.kind == "image",
                "Video" => row.kind == "video",
                "Audio" => row.kind == "audio",
                "Vectors" => row.kind == "vector",
                "3D" => row.kind == "mesh",
                "Solids" => row.kind == "solid",
                _ => true,
            };
            matches_search && matches_filter
        });
        rows.sort_by(|a, b| match self.alpha.project_sort {
            alpha::ProjectSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            alpha::ProjectSort::Kind => a.type_name().cmp(b.type_name()).then(a.name.cmp(&b.name)),
            alpha::ProjectSort::Size => (a.size[0] * a.size[1])
                .total_cmp(&(b.size[0] * b.size[1]))
                .then(a.name.cmp(&b.name)),
            alpha::ProjectSort::Duration => a
                .duration
                .unwrap_or(0.)
                .total_cmp(&b.duration.unwrap_or(0.))
                .then(a.name.cmp(&b.name)),
        });
        if self.alpha.project_sort_reverse {
            rows.reverse();
        }

        let rows = project_tree(&folders, &rows, &self.ux.closed_folders, !search.is_empty());
        self.ux.project_visible = rows
            .iter()
            .filter(|row| row.id != ROOT_FOLDER)
            .map(|row| row.id.clone())
            .collect();
        // One shared column geometry keeps headings and rows aligned at every panel width.
        let width = ui.available_width();
        let details = width >= 280.;
        let type_x = width - if details { 145. } else { 45. };
        let columns = if details {
            vec![
                (alpha::ProjectSort::Name, "Name", 20.),
                (alpha::ProjectSort::Kind, "Type", type_x),
                (alpha::ProjectSort::Size, "Size", type_x + 42.),
                (alpha::ProjectSort::Duration, "Duration", type_x + 100.),
            ]
        } else {
            vec![
                (alpha::ProjectSort::Name, "Name", 20.),
                (alpha::ProjectSort::Kind, "Type", type_x),
            ]
        };
        let (header, _) = ui.allocate_exact_size(Vec2::new(width, 20.), egui::Sense::hover());
        for (i, (sort, label, x)) in columns.iter().enumerate() {
            let right = columns.get(i + 1).map_or(width, |c| c.2);
            let rect = Rect::from_min_max(
                header.min + egui::vec2(*x, 0.),
                header.min + egui::vec2(right, 20.),
            );
            let response = ui.interact(
                rect,
                ui.id().with(("project-sort", i)),
                egui::Sense::click(),
            );
            ui.painter().text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                format!(
                    "{}{}",
                    label,
                    if *sort == self.alpha.project_sort {
                        if self.alpha.project_sort_reverse {
                            " ↓"
                        } else {
                            " ↑"
                        }
                    } else {
                        ""
                    }
                ),
                egui::FontId::proportional(10.),
                Color32::from_gray(155),
            );
            if response.clicked() {
                if *sort == self.alpha.project_sort {
                    self.alpha.project_sort_reverse = !self.alpha.project_sort_reverse;
                } else {
                    self.alpha.project_sort = *sort;
                    self.alpha.project_sort_reverse = false;
                }
            }
        }
        let project_rows_height = (ui.available_height() - 64.).max(60.);
        egui::ScrollArea::vertical()
            .max_height(project_rows_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let mut item_responses = Vec::new();
                for (index, row) in rows.iter().enumerate() {
                    let folder = row.kind == "folder";
                    let (rect, response) = ui
                        .allocate_exact_size(Vec2::new(width, 24.), egui::Sense::click_and_drag());
                    let selected = self.ux.project_selected.contains(&row.id)
                        || self.project_selection == row.id;
                    let fill = if selected {
                        Color32::from_rgb(50, 60, 70)
                    } else if response.hovered() {
                        Color32::from_rgb(39, 41, 49)
                    } else if index % 2 == 0 {
                        Color32::from_rgb(28, 30, 37)
                    } else {
                        Color32::from_rgb(24, 26, 32)
                    };
                    ui.painter()
                        .rect_filled(rect.shrink2(egui::vec2(0., 0.5)), 2., fill);
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom(),
                        egui::Stroke::new(0.5, Color32::from_gray(47)),
                    );
                    let indent = (row.depth as f32 * 12.).min((type_x - 65.).max(0.));
                    let expanded = !self.ux.closed_folders.contains(&row.id);
                    if folder {
                        let disclosure = Rect::from_min_size(
                            rect.min + egui::vec2(indent, 2.),
                            egui::vec2(18., 20.),
                        );
                        let toggle = ui.interact(
                            disclosure,
                            ui.id().with(("folder-disclosure", &row.id)),
                            egui::Sense::click(),
                        );
                        icons::paint(
                            ui,
                            disclosure.shrink(3.),
                            if expanded {
                                icons::Icon::Expand
                            } else {
                                icons::Icon::Collapse
                            },
                            Color32::from_gray(180),
                        );
                        if toggle.clicked() {
                            self.expand_project_selection(&row.id, !expanded);
                        }
                        self.alpha.project_folder_targets.push((
                            row.id.clone(),
                            rect.intersect(ui.clip_rect()),
                            ui.layer_id(),
                        ));
                        if self
                            .project_drag
                            .as_ref()
                            .is_some_and(|d| rect.contains(d.position))
                        {
                            ui.painter().rect_stroke(
                                rect,
                                2.,
                                egui::Stroke::new(1., Color32::LIGHT_BLUE),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if response.clicked() && !toggle.clicked() {
                            self.alpha.project_folder_filter = row.id.clone();
                            if row.id == ROOT_FOLDER {
                                self.ux.project_selected.clear();
                                self.project_selection.clear();
                            } else {
                                self.select_project_items(&row.id, ui.ctx().input(|i| i.modifiers));
                            }
                        }
                        if response.double_clicked() {
                            self.expand_project_selection(&row.id, !expanded);
                        }
                    }
                    let icon = if folder {
                        icons::Icon::Folder
                    } else if aetherflow_headless::text::source(doc, &row.id).is_some() {
                        icons::Icon::Text
                    } else if row.composition {
                        icons::Icon::Composition
                    } else {
                        match row.kind.as_str() {
                            "text" => icons::Icon::Text,
                            "null" => icons::Icon::Null,
                            "audio" => icons::Icon::Audio,
                            "video" => icons::Icon::Video,
                            "image" => icons::Icon::Image,
                            "vector" => icons::Icon::Vector,
                            "mesh" => icons::Icon::Cube,
                            "shape" => icons::Icon::Ellipse,
                            _ => icons::Icon::Solid,
                        }
                    };
                    icons::paint(
                        ui,
                        Rect::from_center_size(
                            rect.min + egui::vec2(28. + indent, 12.),
                            Vec2::splat(18.),
                        ),
                        icon,
                        icons::project_item_color(icon),
                    );
                    let text_rect = Rect::from_min_max(
                        rect.min + egui::vec2(40. + indent, 0.),
                        rect.min + egui::vec2(type_x - 5., 22.),
                    );
                    let editing = self
                        .ux
                        .project_rename
                        .as_ref()
                        .is_some_and(|(id, _, _)| id == &row.id);
                    if editing {
                        let (id, mut name, focus) = self.ux.project_rename.take().unwrap();
                        let text_id = ui.id().with(("project-item-rename", &id));
                        if focus {
                            ui.scroll_to_rect(rect, None);
                            let mut state =
                                egui::TextEdit::load_state(ui.ctx(), text_id).unwrap_or_default();
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    egui::text::CCursor::new(name.chars().count()),
                                )));
                            state.store(ui.ctx(), text_id);
                            ui.memory_mut(|memory| memory.request_focus(text_id));
                        }
                        let edit = ui.put(
                            text_rect.shrink2(egui::vec2(0., 2.)),
                            egui::TextEdit::singleline(&mut name)
                                .id(text_id)
                                .font(egui::TextStyle::Small),
                        );
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            // Cancel without changing the document.
                        } else if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            self.rename_project_item(&id, &name);
                        } else {
                            self.ux.project_rename = Some((id, name, false));
                        }
                    } else {
                        ui.painter()
                            .with_clip_rect(text_rect.intersect(ui.clip_rect()))
                            .text(
                                text_rect.left_center(),
                                egui::Align2::LEFT_CENTER,
                                &row.name,
                                egui::FontId::proportional(11.),
                                Color32::from_gray(218),
                            );
                    }
                    ui.painter().text(
                        rect.min + egui::vec2(type_x, 11.),
                        egui::Align2::LEFT_CENTER,
                        row.type_badge(),
                        egui::FontId::proportional(9.),
                        Color32::from_gray(155),
                    );
                    if details && !folder {
                        ui.painter().text(
                            rect.min + egui::vec2(type_x + 42., 11.),
                            egui::Align2::LEFT_CENTER,
                            format!("{}×{}", row.size[0], row.size[1]),
                            egui::FontId::proportional(9.),
                            Color32::from_gray(155),
                        );
                        ui.painter().text(
                            rect.min + egui::vec2(type_x + 100., 11.),
                            egui::Align2::LEFT_CENTER,
                            row.duration
                                .map_or_else(|| "—".into(), |s| format!("{s:.1}s")),
                            egui::FontId::proportional(9.),
                            Color32::from_gray(155),
                        );
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            true,
                            format!("Project item: {}", row.name),
                        )
                    });
                    item_responses.push((response.clone(), row.id.clone(), row.path.clone()));
                    if response.clicked() && !folder {
                        self.select_project_items(&row.id, ui.ctx().input(|i| i.modifiers));
                    }
                    let plain_click = response.clicked()
                        && !ui.input(|i| i.modifiers.command || i.modifiers.shift);
                    let icon_clicked = plain_click
                        && response.interact_pointer_pos().is_some_and(|p| {
                            p.x >= rect.left() + 19. + indent && p.x <= rect.left() + 37. + indent
                        });
                    if (icon_clicked || response.double_clicked()) && !folder {
                        self.ux.project_rename = None;
                        self.project_selection = row.id.clone();
                        if row.composition {
                            self.activate_comp(&row.id);
                            self.alpha.item_view = false;
                        } else {
                            self.open_source_view();
                        }
                    }
                    response.on_hover_text(format!(
                        "{}\n{} · {} × {} · {} instances",
                        row.name,
                        row.type_name(),
                        row.size[0],
                        row.size[1],
                        row.uses
                    ));
                }
                for (response, id, path) in item_responses {
                    self.project_item_response(ui, &response, &id, path.as_deref());
                }
                if rows.len() == 1 {
                    ui.small("No items in this view");
                }
                let empty = ui.allocate_response(
                    egui::vec2(
                        ui.available_width(),
                        (project_rows_height - ui.min_rect().height()).max(12.),
                    ),
                    egui::Sense::click(),
                );
                if empty.clicked() {
                    self.ux.project_selected.clear();
                    self.project_selection.clear();
                }
            });
        ui.separator();
        self.project_footer(ui);
        let selected = doc.assets.iter().find(|a| a.id == self.project_selection);
        let comp = doc
            .compositions
            .iter()
            .find(|c| c.id == self.project_selection);
        if let Some(item) = selected {
            ui.small(format!(
                "{} × {} · {}",
                item.size[0], item.size[1], item.kind
            ));
        } else if let Some(comp) = comp {
            ui.small(format!(
                "{} × {} · {:.2} fps",
                comp.width,
                comp.height,
                comp.fps.seconds()
            ));
        }
    }

    pub(super) fn object_controls(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.shared_document();
        let Some(layer) = self.layer() else {
            return;
        };
        if is_audio(&doc, &layer) {
            return;
        }
        if let Some(camera) = &layer.camera {
            ui.strong("Camera · perspective");
            let mut zoom = camera.zoom;
            icons::property_row(ui, "Zoom", |ui| {
                if ui
                    .add(icons::Number::new(&mut zoom).range(1.0..=100000.).speed(1.))
                    .changed()
                {
                    let mut next = self.session.snapshot().document;
                    next.composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| l.id == layer.id)
                        .unwrap()
                        .camera
                        .as_mut()
                        .unwrap()
                        .zoom = zoom;
                    self.replace_project(next);
                }
            });
        } else {
            let mut scene = layer.scene_3d;
            ui.horizontal(|ui| {
                if ui.checkbox(&mut scene, "3D Layer").changed() {
                    self.set_layers_3d(scene);
                }
                if icons::button(
                    ui,
                    icons::Icon::MotionBlur,
                    layer.motion_blur,
                    if layer.motion_blur {
                        "Disable motion blur for this layer"
                    } else {
                        "Enable motion blur for this layer"
                    },
                )
                .clicked()
                {
                    self.toggle_layer_motion_blur(&layer.id);
                }
            });
            if aetherflow_headless::parenting3d::eligible_child(&layer) {
                let current = aetherflow_headless::parenting3d::link(&doc, &layer.id)
                    .and_then(|link| link.parent);
                let current_name = current
                    .as_ref()
                    .and_then(|id| doc.composition().layers.iter().find(|l| &l.id == id))
                    .map_or("None", |l| l.name.as_str());
                let mut selected = current.clone();
                ui.horizontal(|ui| {
                    ui.label("Parent")
                        .on_hover_text(
                            "Inherits parent translation, rotation, and scale; assigning a parent preserves the child’s current world pose.",
                        );
                    egui::ComboBox::from_id_salt(("3d-parent", layer.id.as_str()))
                        .selected_text(current_name)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut selected, None, "None");
                            for candidate in doc.composition().layers.iter().filter(|candidate| {
                                aetherflow_headless::parenting3d::eligible_parent(candidate)
                                    && candidate.id != layer.id
                                    && is_valid_3d_parent_candidate(&doc, &layer.id, &candidate.id)
                            }) {
                                ui.selectable_value(
                                    &mut selected,
                                    Some(candidate.id.clone()),
                                    &candidate.name,
                                );
                            }
                        });
                });
                if selected != current && self.flush_fields() {
                    let latest = self.session.snapshot().document;
                    match aetherflow_headless::parenting3d::assign(
                        &latest,
                        &layer.id,
                        selected.as_deref(),
                        self.time(),
                    ) {
                        Ok(next) => self.replace_project(next),
                        Err(error) => self.status = error.to_string(),
                    }
                }
            }
        }
        if layer
            .source
            .as_ref()
            .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "text"))
        {
            egui::CollapsingHeader::new("Text Geometry")
                .default_open(true)
                .show(ui, |ui| {
                    let mut enabled = layer.extrusion.is_some();
                    if ui.checkbox(&mut enabled, "Extrude text").changed() {
                        self.apply(vec![Command::TextExtrusion {
                            layer: layer.id.clone(),
                            value: enabled.then(Default::default),
                        }]);
                    }
                    if layer.extrusion.is_some() {
                        let commands = crate::text_geometry_ui::show(
                            ui,
                            &doc,
                            &layer,
                            self.session.revision(),
                            self.session.snapshot().session_id,
                        );
                        if !commands.is_empty() {
                            self.apply(commands);
                        }
                    }
                });
        }
        if !layer.scene_3d && layer.object_transform.is_none() {
            return;
        }
        if !layer.scene_3d
            && !layer
                .source
                .as_ref()
                .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "mesh"))
        {
            return;
        }
        if let Some(source) = &layer.light {
            egui::CollapsingHeader::new("Light")
                .default_open(true)
                .show(ui, |ui| {
                    let mut next = source.clone();
                    egui::ComboBox::from_id_salt("light-type")
                        .selected_text(format!("{:?}", next.kind))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut next.kind,
                                aetherflow_headless::scene_lights::Kind::Directional,
                                "Directional",
                            );
                            ui.selectable_value(
                                &mut next.kind,
                                aetherflow_headless::scene_lights::Kind::Point,
                                "Point",
                            );
                        });
                    let properties = ["lightRed", "lightGreen", "lightBlue"];
                    let time = self.time();
                    let mut color = properties
                        .map(|p| evaluate::value(&layer, p, time).unwrap().as_f64().unwrap());
                    let count = properties
                        .iter()
                        .filter(|property| {
                            layer.tracks.iter().any(|track| {
                                track.property == **property
                                    && track.keys.iter().any(|key| key.time.compare(time).is_eq())
                            })
                        })
                        .count();
                    let icon = match count {
                        0 => icons::Icon::Keyframe,
                        3 => icons::Icon::KeyframeSet,
                        _ => icons::Icon::KeyframePartial,
                    };
                    let mut toggle = false;
                    let edited = compact_transform_row_with_leading(
                        ui,
                        "Color",
                        |ui| {
                            toggle =
                                icons::animation_key(ui, icon, "Toggle color keyframes").clicked();
                        },
                        |ui| icons::color_picker(ui, &mut color),
                    );
                    if toggle {
                        let commands = properties
                            .into_iter()
                            .zip(color)
                            .filter_map(|(property, value)| {
                                if count == properties.len() {
                                    editor::toggle_key(&layer, property, time).ok()
                                } else {
                                    Some(vec![editor::property(
                                        &layer,
                                        property,
                                        serde_json::json!(value),
                                        time,
                                        true,
                                    )])
                                }
                            })
                            .flatten()
                            .collect();
                        self.apply(commands);
                    } else if edited {
                        self.apply(
                            properties
                                .into_iter()
                                .zip(color)
                                .map(|(property, value)| {
                                    editor::property(
                                        &layer,
                                        property,
                                        serde_json::json!(value),
                                        time,
                                        false,
                                    )
                                })
                                .collect(),
                        );
                    }
                    for (i, property) in aetherflow_headless::scene_lights::PROPERTIES
                        .iter()
                        .enumerate()
                    {
                        if (1..=3).contains(&i)
                            || (i == 4
                                && next.kind != aetherflow_headless::scene_lights::Kind::Point)
                        {
                            continue;
                        }
                        let mut value = evaluate::value(&layer, property, self.time())
                            .unwrap()
                            .as_f64()
                            .unwrap();
                        let edited = compact_transform_row_with_leading(
                            ui,
                            ["Intensity", "Red", "Green", "Blue", "Falloff distance"][i],
                            |ui| self.transform_key_controls(ui, &layer, property),
                            |ui| {
                                ui.add_sized(
                                    [64., 18.],
                                    icons::Number::new(&mut value)
                                        .speed(if i == 4 { 1. } else { 0.01 })
                                        .range(aetherflow_headless::scene_lights::bounds(i)),
                                )
                                .changed()
                            },
                        );
                        if edited {
                            self.apply(vec![editor::property(
                                &layer,
                                property,
                                serde_json::json!(value),
                                self.time(),
                                false,
                            )]);
                        }
                    }
                    ui.checkbox(&mut next.shadows, "Opaque shadows");
                    if next.shadows {
                        let before = next.softness;
                        let point = next.kind == aetherflow_headless::scene_lights::Kind::Point;
                        icons::property_row(
                            ui,
                            if point {
                                "Shadow spread · px"
                            } else {
                                "Shadow spread · °"
                            },
                            |ui| {
                                ui.add(
                                    icons::Number::new(&mut next.softness)
                                        .range(0. ..=if point { 10000. } else { 15. })
                                        .speed(if point { 0.5 } else { 0.05 }),
                                );
                            },
                        );
                        if before == 0. && next.softness > 0. && next.shadow_samples == 1 {
                            next.shadow_samples = 8;
                        }
                        egui::ComboBox::from_id_salt("shadow-samples")
                            .selected_text(format!("{} shadow samples", next.shadow_samples))
                            .show_ui(ui, |ui| {
                                for n in [1, 4, 8, 16] {
                                    ui.selectable_value(&mut next.shadow_samples, n, n.to_string());
                                }
                            });

                        icons::property_row(ui, "Shadow bias", |ui| {
                            ui.add(
                                icons::Number::new(&mut next.bias)
                                    .speed(0.01)
                                    .range(0.0001..=10.),
                            );
                        });
                        ui.small(
                            "Opaque untextured mesh/text casters · max 4096 triangles per 3D group",
                        );
                    }
                    if &next != source {
                        self.apply(vec![Command::LightSettings {
                            layer: layer.id.clone(),
                            value: next,
                        }]);
                    }
                });
        }
        if layer.camera.is_none() {
            ui.small("3D position offsets · X / Y / Z rotation and scale");
        }
        if (layer.kind == "solid"
            && layer.shape.is_none()
            && layer.masks.is_empty()
            && layer.effects.iter().all(|e| !e.enabled)
            && layer
                .source
                .as_ref()
                .is_none_or(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "solid")))
            || layer.extrusion.is_some()
            || layer
                .source
                .as_ref()
                .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "mesh"))
        {
            if let Some(id) = &layer.source {
                self.primitive_item_controls(ui, id);
            }
            egui::CollapsingHeader::new("Material & Scene Lighting")
                .id_salt("surface-lighting")
                .show(ui, |ui| {
                    let existing = aetherflow_headless::lighting::surface(&doc, &layer.id);
                    let mut surface = existing.clone().unwrap_or_else(|| {
                        if layer.kind == "solid" && !layer.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|&a.id==id && a.kind=="mesh")) {
                            let color=evaluate::material(&doc,&layer).1;
                            aetherflow_headless::lighting::Surface {color:[color[0],color[1],color[2]],specular:0.,..Default::default()}
                        } else if layer.extrusion.is_some() {
                            aetherflow_headless::text3d::surfaces(&doc, &layer).0[0].clone()
                        } else {
                            Default::default()
                        }
                    });
                    surface.enabled = existing.as_ref().map_or(layer.kind=="solid" && layer.source.as_ref().is_none_or(|id|doc.assets.iter().any(|a|&a.id==id && a.kind=="solid")) && doc.composition().layers.iter().any(|l|l.light.is_some()),|s|s.enabled);
                    let mut light = aetherflow_headless::lighting::light(&doc);
                    let before = (surface.clone(), light.clone());
                    ui.checkbox(&mut surface.enabled, "Use authored material");
                    ui.add_enabled_ui(surface.enabled, |ui| {
                        if layer.source.as_ref().and_then(|id| doc.assets.iter().find(|a| &a.id == id)).is_some_and(|a| a.primitive.is_some()) {
                            ui.checkbox(&mut surface.smooth, "Smooth curved surfaces").on_hover_text("Smooth sphere and cylinder lighting; cylinder caps and cubes stay sharp. Does not add geometry.");
                        }
                        if layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).is_some_and(|a|a.kind=="mesh" && a.primitive.is_none()) {
                            ui.checkbox(&mut surface.imported_normals,"Use imported normals").on_hover_text("Use OBJ corner normals. Faces without complete normal data remain flat. Does not generate missing normals.");
                        }
                        if layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).is_some_and(|a|a.kind=="mesh") {
                            icons::property_row(ui,"Base image",|ui| {
                                let name=surface.texture.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).map_or("None",|a|a.name.as_str());
                                egui::ComboBox::from_id_salt("material-base-image").selected_text(name).show_ui(ui,|ui| {
                                    ui.selectable_value(&mut surface.texture,None,"None");
                                    for image in doc.assets.iter().filter(|a|a.kind=="image") {ui.selectable_value(&mut surface.texture,Some(image.id.clone()),&image.name);}
                                });
                            });
                            let old_maps=surface.maps.clone();
                            for (label,value) in [("Normal map (+Y)",&mut surface.maps.normal),("Roughness map",&mut surface.maps.roughness),("Metallic map",&mut surface.maps.metallic),("Occlusion map",&mut surface.maps.occlusion)] {
                                icons::property_row(ui,label,|ui| {
                                    let name=value.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).map_or("None",|a|a.name.as_str());
                                    egui::ComboBox::from_id_salt(label).selected_text(name).show_ui(ui,|ui| {
                                        ui.selectable_value(value,None,"None");
                                        for image in doc.assets.iter().filter(|a|a.kind=="image") {ui.selectable_value(value,Some(image.id.clone()),&image.name);}
                                    });
                                });
                            }
                            if surface.maps!=old_maps && !surface.maps.is_empty() {surface.model=aetherflow_headless::lighting::Model::MetallicRoughness;}
                            if !surface.maps.is_empty() {ui.small("Map red channel replaces its scalar · alpha ignored · AO affects ambient/diffuse environment only");}
                            if surface.texture.is_some() || !surface.maps.is_empty() {use aetherflow_headless::mesh_texture::Filter;
                                icons::property_row(ui,"Filtering",|ui| {
                                    egui::ComboBox::from_id_salt("texture-filter").selected_text(match surface.filter {Filter::Bilinear=>"Bilinear",Filter::Trilinear=>"Trilinear"}).show_ui(ui,|ui| {
                                        ui.selectable_value(&mut surface.filter,Filter::Bilinear,"Bilinear");
                                        ui.selectable_value(&mut surface.filter,Filter::Trilinear,"Trilinear");
                                    });
                                });
                                use aetherflow_headless::mesh_texture::Address;
                                icons::property_row(ui,"Edges",|ui| {
                                    egui::ComboBox::from_id_salt("texture-address").selected_text(match surface.mapping.address {Address::Clamp=>"Clamp",Address::Repeat=>"Repeat",Address::Mirror=>"Mirror"}).show_ui(ui,|ui| {
                                        for (mode,label) in [(Address::Clamp,"Clamp"),(Address::Repeat,"Repeat"),(Address::Mirror,"Mirror")] {ui.selectable_value(&mut surface.mapping.address,mode,label);}
                                    });
                                });
                                for (label,values,limit) in [("UV scale",&mut surface.mapping.scale,64.),("UV offset",&mut surface.mapping.offset,1024.)] {
                                    icons::property_row(ui, label, |ui| {
                                        let width = icons::property_field_width(ui.available_width(), 2);
                                        for (axis, value) in values.iter_mut().enumerate() {
                                            ui.add_sized(
                                                [width, PROPERTY_ROW_HEIGHT],
                                                icons::Number::new(value)
                                                    .prefix(["U ", "V "][axis])
                                                    .range(-limit..=limit)
                                                    .speed(0.01),
                                            );
                                        }
                                    });
                                }
                                ui.small("Native or OBJ UVs · GPU within scene limits");}
                        }
                        icons::property_row(ui, "Color", |ui| {
                            icons::color_picker(ui, &mut surface.color);
                        });
                        icons::material_model(ui,&mut surface);
                        for (label, value, maximum) in [
                            ("Roughness", &mut surface.roughness, 1.),
                            ("Specular", &mut surface.specular, 1.),
                            ("Emission", &mut surface.emission, 100.),
                            ("Transmission", &mut surface.transmission, 1.),
                        ] {
                            if label=="Specular" && surface.model==aetherflow_headless::lighting::Model::MetallicRoughness {continue;}
                            icons::property_row(ui, label, |ui| {
                                ui.add(icons::Number::new(value).range(0.0..=maximum).speed(0.01));
                            });
                        }
                        if surface.emission > 0. {
                            icons::property_row(ui, "Emission color", |ui| {
                                icons::color_picker(ui, &mut surface.emission_color);
                            });
                        }
                        if surface.transmission > 0. {
                            ui.small("Screen-space background refraction; same-group geometry and transparent shadows are not traced");
                        }
                        egui::CollapsingHeader::new("Environment").show(ui,|ui| {
                            let mut source=light.environment.as_ref().map(|e|e.source.clone());
                            let label=source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).map_or("None",|a|a.name.as_str());
                            egui::ComboBox::from_id_salt("environment-source").selected_text(label).show_ui(ui,|ui| {ui.selectable_value(&mut source,None,"None");for a in doc.assets.iter().filter(|a|a.kind=="image") {ui.selectable_value(&mut source,Some(a.id.clone()),&a.name);}});
                            if source!=light.environment.as_ref().map(|e|e.source.clone()) {light.environment=source.map(|source|aetherflow_headless::environment::Environment {source,intensity:1.,rotation:0.,reflections:0.});}
                            if let Some(env)=&mut light.environment {icons::property_row(ui,"Intensity",|ui| {ui.add(icons::Number::new(&mut env.intensity).range(0. ..=100.).speed(0.01));});icons::property_row(ui,"Yaw",|ui| {ui.add(icons::Number::new(&mut env.rotation).range(-36000. ..=36000.).suffix("°").speed(1.));});}
                            if let Some(env)=&mut light.environment {icons::property_row(ui,"Reflections",|ui|{ui.add(icons::Number::new(&mut env.reflections).range(0. ..=100.).speed(0.01));});}
                            ui.small("Image reflections · roughness uses spatial blur; no scene reflections");
                        });
                        let mut fill_enabled=light.fill.is_some();
                        if ui.checkbox(&mut fill_enabled,"Fill light").changed() {light.fill=if fill_enabled {Some(Default::default())} else {None};}
                        if let Some(fill)=&mut light.fill {
                            ui.collapsing("Fill light settings",|ui| {
                                icons::property_row(ui,"Intensity",|ui| {ui.add(icons::Number::new(&mut fill.intensity).range(0.0..=100.).speed(0.01));});
                                icons::property_row(ui,"Color",|ui| {icons::color_picker(ui, &mut fill.color);});
                                icons::property_row(ui, "Direction", |ui| {
                                    let width = icons::property_field_width(ui.available_width(), 3);
                                    for (i, value) in fill.direction.iter_mut().enumerate() {
                                        ui.add_sized(
                                            [width, PROPERTY_ROW_HEIGHT],
                                            icons::Number::new(value)
                                                .prefix(["X ", "Y ", "Z "][i])
                                                .range(-1000.0..=1000.)
                                                .speed(0.01),
                                        );
                                    }
                                });
                            });
                        }
                        ui.small("Shared composition key light · world coordinates");
                        icons::property_row(ui,"Rotation controller",|ui| {
                            let name=light.controller.as_ref().and_then(|id|doc.composition().layers.iter().find(|l|&l.id==id)).map_or("None",|l|l.name.as_str());
                            egui::ComboBox::from_id_salt("key-light-controller").selected_text(name).show_ui(ui,|ui| {
                                ui.selectable_value(&mut light.controller,None,"None");
                                for l in doc.composition().layers.iter().filter(|l|l.kind=="null" && l.scene_3d && aetherflow_headless::parenting::link(&doc,&l.id).is_none()) {ui.selectable_value(&mut light.controller,Some(l.id.clone()),&l.name);}
                            });
                        });
                        icons::property_row(ui, "Direction", |ui| {
                            let width = icons::property_field_width(ui.available_width(), 3);
                            for (i, value) in light.direction.iter_mut().enumerate() {
                                ui.add_sized(
                                    [width, PROPERTY_ROW_HEIGHT],
                                    icons::Number::new(value)
                                        .prefix(["X ", "Y ", "Z "][i])
                                        .range(-1000.0..=1000.)
                                        .speed(0.01),
                                );
                            }
                        });
                        icons::property_row(ui, "Light color", |ui| {
                            icons::color_picker(ui, &mut light.color);
                        });
                        for (label, value, maximum) in [
                            ("Intensity", &mut light.intensity, 100.),
                            ("Ambient", &mut light.ambient, 10.),
                        ] {

                            icons::property_row(ui, label, |ui| {
                                ui.add(icons::Number::new(value).range(0.0..=maximum).speed(0.01));
                            });
                        }
                    });
                    if before != (surface.clone(), light.clone()) {
                        self.apply(vec![Command::Material { layer: layer.id.clone(), surface, light }]);
                    }
                });
        }
        let mut anchor = layer.object_transform.clone().unwrap_or_default().anchor;
        let mut anchor_changed = false;
        compact_transform_row(ui, "Anchor Point", |ui| {
            let width = transform_field_width(ui, 3, 0);
            for (axis, value) in ["X ", "Y ", "Z "].into_iter().zip(&mut anchor) {
                let response = ui.add_sized(
                    [width, 20.],
                    icons::Number::new(value)
                        .prefix(axis)
                        .range(-1e9..=1e9)
                        .speed(1.),
                );
                #[cfg(test)]
                record_transform_field(ui, &response);
                anchor_changed |= response.changed();
            }
        });
        if anchor_changed && self.flush_fields() {
            let mut next = self.session.snapshot().document;
            if let Some(target) = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|target| target.id == layer.id)
            {
                target.object_transform.get_or_insert_default().anchor = anchor;
            }
            self.replace_project(next);
        }

        for (label, properties, percent) in [
            (
                "Position",
                &aetherflow_headless::document::OBJECT_PROPERTIES[0..3],
                false,
            ),
            (
                "Scale",
                &aetherflow_headless::document::OBJECT_PROPERTIES[6..9],
                true,
            ),
            (
                "Rotation",
                &aetherflow_headless::document::OBJECT_PROPERTIES[3..6],
                false,
            ),
        ] {
            let mut values = [0.; 3];
            for (axis, property) in properties.iter().enumerate() {
                values[axis] = evaluate::value(&layer, property, self.time())
                    .unwrap()
                    .as_f64()
                    .unwrap();
                if percent {
                    values[axis] *= 100.;
                }
            }
            let mut commands = Vec::new();
            let mut scale_edited = false;
            let current_time = self.time();
            compact_transform_row_with_leading(
                ui,
                label,
                |ui| {
                    self.transform_group_key(ui, &layer, properties, label);
                },
                |ui| {
                    let width = transform_field_width(ui, 3, if percent { 2 } else { 0 });
                    for (axis, property) in properties.iter().enumerate() {
                        let mut display = values[axis];
                        let response = ui.add_sized(
                            [width, 20.],
                            icons::Number::new(&mut display)
                                .prefix(["X ", "Y ", "Z "][axis])
                                .range(if percent {
                                    0.0001..=100000.
                                } else {
                                    -1e6..=1e6
                                })
                                .speed(1.)
                                .suffix(if percent { "%" } else { "" }),
                        );
                        #[cfg(test)]
                        record_transform_field(ui, &response);
                        if response.changed() {
                            if percent {
                                edit_scale(
                                    &mut values,
                                    axis,
                                    display,
                                    !layer.scale_unlinked,
                                    0.0001,
                                    100000.,
                                );
                                scale_edited = true;
                                if layer.scale_unlinked {
                                    commands.push(editor::property(
                                        &layer,
                                        property,
                                        serde_json::json!(display / 100.),
                                        current_time,
                                        false,
                                    ));
                                }
                            } else {
                                commands.push(editor::property(
                                    &layer,
                                    property,
                                    serde_json::json!(display),
                                    current_time,
                                    false,
                                ));
                            }
                        }
                    }
                    if percent && scale_link_button(ui, &layer) {
                        commands.push(Command::ScaleLink {
                            layer: layer.id.clone(),
                            linked: layer.scale_unlinked,
                        });
                    }
                },
            );
            if scale_edited && !layer.scale_unlinked {
                commands.extend(properties.iter().zip(values).map(|(property, value)| {
                    editor::property(
                        &layer,
                        property,
                        serde_json::json!(value / 100.),
                        current_time,
                        false,
                    )
                }));
            }
            if !commands.is_empty() && self.flush_fields() {
                self.apply(commands);
            }
        }
        let mut opacity = evaluate::value(&layer, "opacity", self.time())
            .unwrap()
            .as_f64()
            .unwrap()
            * 100.;
        let mut opacity_command = None;
        let current_time = self.time();
        compact_transform_row_with_leading(
            ui,
            "Opacity",
            |ui| self.transform_key_controls(ui, &layer, "opacity"),
            |ui| {
                let response = ui.add_sized(
                    [transform_field_width(ui, 1, 0), 20.],
                    icons::Number::new(&mut opacity)
                        .range(0. ..=100.)
                        .suffix("%"),
                );
                #[cfg(test)]
                record_transform_field(ui, &response);
                if response.changed() {
                    opacity_command = Some(editor::property(
                        &layer,
                        "opacity",
                        serde_json::json!(opacity / 100.),
                        current_time,
                        false,
                    ));
                }
            },
        );
        if let Some(command) = opacity_command {
            if self.flush_fields() {
                self.apply(vec![command]);
            }
        }
    }

    pub(super) fn transform_controls(&mut self, ui: &mut egui::Ui) -> (bool, bool, bool) {
        let mut focused = false;
        let mut dragging = false;
        let mut finished = false;
        let layer = self.layer();
        let combined = self.ux.prefs.combined_dimensions;
        let mut anchor = self.anchor;
        let mut position = self.position;
        let mut scale = self.scale;
        let mut rotation = self.rotation;
        let mut opacity = self.opacity * 100.;
        let mut anchor_changed = false;
        compact_transform_row_with_leading(
            ui,
            "Anchor Point",
            |ui| {
                if let Some(layer) = &layer {
                    self.transform_key_controls(ui, layer, "anchor");
                }
            },
            |ui| {
                let width = transform_field_width(ui, 2, 0);
                for (axis, value) in ["X ", "Y "].into_iter().zip(&mut anchor) {
                    let response = ui.add_sized(
                        [width, 20.],
                        icons::Number::new(value).prefix(axis).speed(1.),
                    );
                    #[cfg(test)]
                    record_transform_field(ui, &response);
                    anchor_changed |= response.changed();
                    focused |= response.has_focus();
                    dragging |= response.dragged();
                    finished |= response.lost_focus() || response.drag_stopped();
                }
            },
        );
        if anchor_changed {
            self.anchor = anchor;
            self.playing = false;
            self.inspector_field_dirty = true;
        }

        let mut position_fields = Vec::new();
        let mut position_changed = false;
        compact_transform_row_with_leading(
            ui,
            "Position",
            |ui| {
                if let Some(layer) = &layer {
                    if combined {
                        self.transform_key_controls(ui, layer, "position");
                    } else {
                        self.transform_group_key(
                            ui,
                            layer,
                            &["positionX", "positionY"],
                            "Position",
                        );
                    }
                }
            },
            |ui| {
                let width = transform_field_width(ui, 2, 0);
                for (index, (axis, value)) in
                    ["X ", "Y "].into_iter().zip(&mut position).enumerate()
                {
                    let response = ui.add_sized(
                        [width, 20.],
                        icons::Number::new(value).prefix(axis).speed(1.).expression(
                            layer
                                .as_ref()
                                .and_then(|layer| {
                                    layer.expressions.get(if index == 0 {
                                        "positionX"
                                    } else {
                                        "positionY"
                                    })
                                })
                                .map(|e| e.source.as_str()),
                        ),
                    );
                    #[cfg(test)]
                    record_transform_field(ui, &response);
                    position_fields.push((
                        response.id,
                        if index == 0 { "positionX" } else { "positionY" },
                    ));
                    position_changed |= response.changed();
                    focused |= response.has_focus();
                    dragging |= response.dragged();
                    finished |= response.lost_focus() || response.drag_stopped();
                }
            },
        );
        if position_changed {
            self.position = position;
            self.playing = false;
            self.inspector_field_dirty = true;
        }
        if let Some(layer) = &layer {
            for (id, property) in position_fields {
                self.apply_inline_expression_submission(ui, id, layer, property);
            }
            self.inline_expressions(ui, layer, "position");
        }

        let mut scale_fields = Vec::new();
        let mut scale_changed = false;
        let mut toggle_scale_link = false;
        compact_transform_row_with_leading(
            ui,
            "Scale",
            |ui| {
                if let Some(layer) = &layer {
                    if combined {
                        self.transform_key_controls(ui, layer, "scale");
                    } else {
                        self.transform_group_key(ui, layer, &["scaleX", "scaleY"], "Scale");
                    }
                }
            },
            |ui| {
                let width = transform_field_width(ui, 2, if layer.is_some() { 2 } else { 0 });
                for (index, axis) in ["X ", "Y "].into_iter().enumerate() {
                    let mut display = scale[index] * 100.;
                    let response = ui.add_sized(
                        [width, 20.],
                        icons::Number::new(&mut display)
                            .prefix(axis)
                            .suffix("%")
                            .speed(1.)
                            .range(0.0001..=100000.)
                            .expression(
                                layer
                                    .as_ref()
                                    .and_then(|layer| {
                                        layer.expressions.get(if index == 0 {
                                            "scaleX"
                                        } else {
                                            "scaleY"
                                        })
                                    })
                                    .map(|e| e.source.as_str()),
                            ),
                    );
                    #[cfg(test)]
                    record_transform_field(ui, &response);
                    if response.changed() {
                        edit_scale(
                            &mut scale,
                            index,
                            display / 100.,
                            layer.as_ref().is_some_and(|l| !l.scale_unlinked),
                            0.000001,
                            1000.,
                        );
                        scale_changed = true;
                    }
                    scale_fields.push((response.id, if index == 0 { "scaleX" } else { "scaleY" }));
                    focused |= response.has_focus();
                    dragging |= response.dragged();
                    finished |= response.lost_focus() || response.drag_stopped();
                }
                if let Some(layer) = &layer {
                    toggle_scale_link = scale_link_button(ui, layer);
                }
            },
        );
        if scale_changed {
            self.scale = scale;
            self.playing = false;
            self.inspector_field_dirty = true;
        }
        if let Some(layer) = &layer {
            if toggle_scale_link {
                self.apply(vec![Command::ScaleLink {
                    layer: layer.id.clone(),
                    linked: layer.scale_unlinked,
                }]);
            }
            for (id, property) in scale_fields {
                self.apply_inline_expression_submission(ui, id, layer, property);
            }
            self.inline_expressions(ui, layer, "scale");
        }

        let mut rotation_field = None;
        let mut rotation_changed = false;
        compact_transform_row_with_leading(
            ui,
            "Rotation",
            |ui| {
                if let Some(layer) = &layer {
                    self.transform_key_controls(ui, layer, "rotation");
                }
            },
            |ui| {
                let response = ui.add_sized(
                    [transform_field_width(ui, 1, 0), 20.],
                    icons::Number::new(&mut rotation)
                        .suffix("°")
                        .speed(0.5)
                        .expression(
                            layer
                                .as_ref()
                                .and_then(|layer| layer.expressions.get("rotation"))
                                .map(|e| e.source.as_str()),
                        ),
                );
                #[cfg(test)]
                record_transform_field(ui, &response);
                rotation_field = Some(response.id);
                rotation_changed = response.changed();
                focused |= response.has_focus();
                dragging |= response.dragged();
                finished |= response.lost_focus() || response.drag_stopped();
            },
        );
        if rotation_changed {
            self.rotation = rotation;
            self.playing = false;
            self.inspector_field_dirty = true;
        }
        if let Some(layer) = &layer {
            if let Some(id) = rotation_field {
                self.apply_inline_expression_submission(ui, id, layer, "rotation");
            }
            self.inline_expressions(ui, layer, "rotation");
        }

        let mut opacity_field = None;
        let mut opacity_changed = false;
        compact_transform_row_with_leading(
            ui,
            "Opacity",
            |ui| {
                if let Some(layer) = &layer {
                    self.transform_key_controls(ui, layer, "opacity");
                }
            },
            |ui| {
                let response = ui.add_sized(
                    [transform_field_width(ui, 1, 0), 20.],
                    icons::Number::new(&mut opacity)
                        .range(0. ..=100.)
                        .suffix("%")
                        .expression(
                            layer
                                .as_ref()
                                .and_then(|layer| layer.expressions.get("opacity"))
                                .map(|e| e.source.as_str()),
                        ),
                );
                #[cfg(test)]
                record_transform_field(ui, &response);
                opacity_field = Some(response.id);
                opacity_changed = response.changed();
                focused |= response.has_focus();
                dragging |= response.dragged();
                finished |= response.lost_focus() || response.drag_stopped();
            },
        );
        if opacity_changed {
            self.opacity = opacity / 100.;
            self.playing = false;
            self.inspector_field_dirty = true;
        }
        if let Some(layer) = &layer {
            if let Some(id) = opacity_field {
                self.apply_inline_expression_submission(ui, id, layer, "opacity");
            }
            self.inline_expressions(ui, layer, "opacity");
        }
        (focused, dragging, finished)
    }
    pub(super) fn transform_action_buttons(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("Center").clicked() && self.flush_fields() {
                let doc = self.session.snapshot().document;
                let l = self.layer().unwrap();
                let (size, _) = evaluate::material(&doc, &l);
                let tr = evaluate::transform(&l, self.time()).unwrap();
                let offset = evaluate::world([size[0] / 2., size[1] / 2.], [0., 0.], &tr);
                let composition = doc.composition();
                self.set_position([
                    composition.width as f64 / 2. - offset[0],
                    composition.height as f64 / 2. - offset[1],
                ]);
            }
            let supports_2d_anchor = self.layer().is_some_and(|layer| !layer.scene_3d);
            if supports_2d_anchor && ui.button("Center anchor").clicked() && self.flush_fields() {
                let doc = self.session.snapshot().document;
                let l = self.layer().unwrap();
                let (size, _) = evaluate::material(&doc, &l);
                let tr = evaluate::transform(&l, self.time()).unwrap();
                let (p, _) = evaluate::layer_values(&l, self.time()).unwrap();
                let anchor = [size[0] / 2., size[1] / 2.];
                let position = evaluate::world(anchor, p, &tr);
                self.apply(vec![
                    editor::property(&l, "anchor", serde_json::json!(anchor), self.time(), false),
                    editor::property(
                        &l,
                        "position",
                        serde_json::json!(position),
                        self.time(),
                        false,
                    ),
                ]);
            }
            if ui.button("Fill canvas").clicked() && self.flush_fields() {
                let doc = self.session.snapshot().document;
                let l = self.layer().unwrap();
                let (size, _) = evaluate::material(&doc, &l);
                let composition = doc.composition();
                self.apply(vec![
                    editor::property(
                        &l,
                        "scale",
                        serde_json::json!([
                            composition.width as f64 / size[0],
                            composition.height as f64 / size[1]
                        ]),
                        self.time(),
                        false,
                    ),
                    editor::property(&l, "rotation", serde_json::json!(0.), self.time(), false),
                    editor::property(
                        &l,
                        "anchor",
                        serde_json::json!([0., 0.]),
                        self.time(),
                        false,
                    ),
                    editor::property(
                        &l,
                        "position",
                        serde_json::json!([0., 0.]),
                        self.time(),
                        false,
                    ),
                ]);
            }
        });
    }
    pub(super) fn effects_controls(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.layer() else {
            ui.label("Select a layer to edit effects.");
            return;
        };
        self.layer_effect_controls(ui, &layer);
    }
    pub(super) fn layer_effects_inspector(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.layer() else {
            return;
        };
        egui::CollapsingHeader::new(format!("Effects ({})", layer.effects.len()))
            .id_salt((layer.id.clone(), "inspector-effects"))
            .default_open(true)
            .show_unindented(ui, |ui| {
                if layer.effects.is_empty() {
                    ui.weak("No effects on this layer. Add one from the Effects menu.");
                } else {
                    self.layer_effect_controls(ui, &layer);
                }
            });
    }
    fn open_nested_layer_composition(&mut self, id: &str) -> bool {
        let doc = self.session.snapshot().document;
        let Some(source) = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .and_then(|layer| layer.source.as_deref())
            .filter(|source| doc.compositions.iter().any(|comp| comp.id == *source))
        else {
            return false;
        };
        self.activate_comp(source);
        if self.session.snapshot().document.composition().id == source {
            self.tracking.viewing = false;
            self.alpha.item_view = false;
            self.alpha.item_layer = None;
            self.ux.viewer_focus = "Timeline".into();
            if self.smart_viewer_is_node() {
                self.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::Timeline;
            }
            self.ux.prefs.hidden_panels.remove("Composition");
        }
        true
    }

    pub(super) fn open_layer_source(&mut self, id: &str) {
        self.tracking.viewing = false;
        self.select_layer(id);
        if self.alpha.tool == alpha::Tool::RotoBrush {
            self.apply_effect_to_selection("roto_brush");
            if !self
                .layer()
                .is_some_and(|l| l.effects.iter().any(|e| e.kind == "roto_brush"))
            {
                return;
            }
        }
        if self
            .layer()
            .is_some_and(|l| l.source.is_none() && l.camera.is_none())
        {
            self.make_source();
        }
        if let Some(source) = self.layer().and_then(|l| l.source) {
            self.project_selection = source;
            self.alpha.item_view = !(self.ux.split_item || self.alpha.item_window);
            self.alpha.item_layer = Some((
                self.session.snapshot().document.composition().id.clone(),
                id.into(),
            ));
            self.alpha.item_frame = self.frame;
            self.ux.prefs.hidden_panels.remove("Composition");
            self.ux.prefs.hidden_panels.remove("Item viewer");
        }
    }
    fn effect_timeline_lane(
        &mut self,
        ui: &mut egui::Ui,
        effect: &aetherflow_headless::document::Effect,
        effect_index: usize,
        property: &str,
        timeline: &mut EffectTimelineState<'_>,
    ) {
        let (lane, row_response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(40.), 22.),
            egui::Sense::click(),
        );
        let track = effect.animation.get(property);
        let clicked_key = timeline
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } => Some(*pos),
                _ => None,
            })
            .any(|pointer| {
                track.is_some_and(|track| {
                    track.keys.iter().any(|key| {
                        let frame = key.time.seconds()
                            * self.session.snapshot().document.composition().fps.seconds();
                        let x = timeline.ruler.left()
                            + timeline.ruler.width() * (frame - timeline.view_start) as f32
                                / timeline.view_span.max(f64::EPSILON) as f32;
                        Rect::from_center_size(egui::pos2(x, lane.center().y), Vec2::splat(14.))
                            .intersect(ui.clip_rect())
                            .contains(pointer)
                    })
                })
            });
        let selected_target = self.selected == timeline.layer_id
            && self.authoring.graph_target == key_selection::TrackTarget::Effect(effect_index)
            && self.authoring.graph_property == property;
        let row_response = row_response.on_hover_text(if selected_target {
            format!("{} is the selected effect-key paste target", property)
        } else {
            format!(
                "Click to select {} as the effect-key paste target",
                property
            )
        });
        if row_response.clicked() {
            if self.selected != timeline.layer_id {
                self.select_layer(timeline.layer_id);
            }
            self.authoring.inline_effect_focus = false;
            if !clicked_key {
                self.authoring.selected_keys.clear();
            }
            self.authoring.graph_property = property.to_owned();
            self.authoring.graph_target = key_selection::TrackTarget::Effect(effect_index);
            let snapshot = self.session.snapshot();
            self.authoring.effect_key_revision = Some((snapshot.session_id, snapshot.revision));
            self.authoring.key_context = Some((
                snapshot.session_id,
                snapshot.document.composition().id.clone(),
            ));
            self.ux.hover_panel = "Timeline".into();
        }
        let plot = Rect::from_min_max(
            egui::pos2(timeline.ruler.left(), lane.top()),
            egui::pos2(timeline.ruler.right(), lane.bottom()),
        );
        let clip = plot.intersect(ui.clip_rect());
        ui.painter().rect_filled(
            clip,
            1.,
            if selected_target {
                Color32::from_rgb(38, 47, 61)
            } else {
                Color32::from_rgb(23, 25, 32)
            },
        );
        for tick in 0..=8 {
            let x = timeline.ruler.left() + timeline.ruler.width() * tick as f32 / 8.;
            ui.painter().line_segment(
                [egui::pos2(x, lane.top()), egui::pos2(x, lane.bottom())],
                egui::Stroke::new(0.5, Color32::from_gray(40)),
            );
        }
        let playhead = timeline.ruler.left()
            + timeline.ruler.width() * (self.frame as f64 - timeline.view_start) as f32
                / timeline.view_span.max(f64::EPSILON) as f32;
        ui.painter().with_clip_rect(clip).line_segment(
            [
                egui::pos2(playhead, lane.top()),
                egui::pos2(playhead, lane.bottom()),
            ],
            egui::Stroke::new(1., Color32::from_rgb(237, 162, 105)),
        );
        let Some(track) = track else { return };
        let fps = self.session.snapshot().document.composition().fps.seconds();
        for key in &track.keys {
            let original = key.time.seconds() * fps;
            if original < 0. || original > timeline.frames as f64 {
                continue;
            }
            let selected =
                self.selected_effect_key(timeline.layer_id, effect_index, property, key.time);
            let shown = self
                .key_drag
                .as_ref()
                .filter(|drag| {
                    drag.target == key_selection::TrackTarget::Effect(effect_index)
                        && drag.layer == timeline.layer_id
                        && selected
                })
                .map_or(original, |drag| {
                    original + drag.frame as f64 - drag.original
                });
            if (shown < timeline.view_start || shown > timeline.view_start + timeline.view_span)
                && self.key_drag.is_none()
            {
                continue;
            }
            let center = egui::pos2(
                (timeline.ruler.left()
                    + timeline.ruler.width() * (shown - timeline.view_start) as f32
                        / timeline.view_span.max(f64::EPSILON) as f32)
                    .clamp(timeline.ruler.left(), timeline.ruler.right()),
                lane.center().y,
            );
            let hit = Rect::from_center_size(center, Vec2::splat(14.));
            if !self.authoring.graph && clip.contains(center) {
                timeline.key_hits.push((
                    key_selection::effect_key_id(
                        timeline.layer_id,
                        effect_index,
                        property,
                        key.time,
                    ),
                    hit.intersect(clip),
                ));
            }
            let visible_hit = hit.intersect(clip);
            let response = ui.interact(
                visible_hit,
                ui.id().with((
                    "effect-key",
                    timeline.layer_id,
                    effect_index,
                    property,
                    key.time.num,
                    key.time.den,
                )),
                egui::Sense::click_and_drag(),
            );
            ui.painter()
                .with_clip_rect(clip)
                .add(egui::Shape::convex_polygon(
                    vec![
                        center + egui::vec2(0., -5.),
                        center + egui::vec2(5., 0.),
                        center + egui::vec2(0., 5.),
                        center + egui::vec2(-5., 0.),
                    ],
                    if selected {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(230, 201, 129)
                    },
                    egui::Stroke::NONE,
                ));
            if response.clicked() {
                self.frame = original
                    .round()
                    .clamp(0., (timeline.frames - 1).max(0) as f64)
                    as i64;
                self.playing = false;
            }
            if response.double_clicked() {
                self.open_effect_key(timeline.layer_id, effect_index, property, track, key);
            }
            for event in timeline.events {
                match event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        ..
                    } if !self.authoring.graph
                        && visible_hit.contains(*pos)
                        && clip.contains(*pos)
                        && timeline.ctx.layer_id_at(*pos) == Some(ui.layer_id()) =>
                    {
                        self.select_effect_key(
                            timeline.layer_id,
                            effect_index,
                            property,
                            key.time,
                            timeline.ctx.input(|i| i.modifiers),
                        );
                        self.playing = false;
                        self.key_drag = Some(KeyDrag {
                            layer: timeline.layer_id.into(),
                            target: key_selection::TrackTarget::Effect(effect_index),
                            revision: self.session.revision(),
                            track: track.clone(),
                            key_time: key.time,
                            original,
                            origin_x: pos.x,
                            frame: original.round() as i64,
                        });
                    }
                    egui::Event::PointerMoved(pos) => {
                        if let Some(drag) = self.key_drag.as_mut().filter(|drag| {
                            drag.layer == timeline.layer_id
                                && drag.target == key_selection::TrackTarget::Effect(effect_index)
                                && drag.track.property == property
                                && drag.key_time == key.time
                                && drag.revision == self.session.revision()
                        }) {
                            drag.frame = (drag.original
                                + (pos.x - drag.origin_x) as f64
                                    / timeline.ruler.width().max(1.) as f64
                                    * timeline.view_span)
                                .round()
                                .clamp(0., (timeline.frames - 1).max(0) as f64)
                                as i64;
                        }
                    }
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        ..
                    } if self.key_drag.as_ref().is_some_and(|drag| {
                        drag.layer == timeline.layer_id
                            && drag.target == key_selection::TrackTarget::Effect(effect_index)
                            && drag.track.property == property
                            && drag.key_time == key.time
                            && drag.revision == self.session.revision()
                    }) =>
                    {
                        let drag = self.key_drag.take().unwrap();
                        let next = (drag.original
                            + (pos.x - drag.origin_x) as f64
                                / timeline.ruler.width().max(1.) as f64
                                * timeline.view_span)
                            .round()
                            .clamp(0., (timeline.frames - 1).max(0) as f64)
                            as i64;
                        if next != drag.original.round() as i64 {
                            self.shift_selected_keys(next - drag.original.round() as i64, None);
                        }
                    }
                    _ => (),
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)] // Carries the mask row identity and shared Timeline geometry/events into one key lane.
    fn mask_timeline_lane(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        layer_id: &str,
        mask_index: usize,
        property: Option<&str>,
        timeline: &mut EffectTimelineState<'_>,
        path_edit: &mut Option<usize>,
    ) {
        let (lane, row_response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(40.0), 22.0),
            egui::Sense::click(),
        );
        let property = property.unwrap_or_default();
        let track = (!property.is_empty())
            .then(|| layer.tracks.iter().find(|track| track.property == property))
            .flatten();
        let selected_target = self.selected == layer_id
            && self.authoring.graph_target == key_selection::TrackTarget::Layer
            && self.authoring.graph_property == property;
        let display_property = if property.is_empty() {
            "Mask Path".to_owned()
        } else {
            aetherflow_headless::mask_animation::property_label(layer, property)
        };
        let row_response = row_response.on_hover_text(if selected_target {
            format!("{} is selected", display_property)
        } else {
            format!("Click to select {} keys", display_property)
        });
        if row_response.clicked() && !property.is_empty() {
            self.select_property_keys(
                layer_id,
                property,
                timeline
                    .ctx
                    .input(|input| input.modifiers.shift || input.modifiers.command),
            );
        }

        let plot = Rect::from_min_max(
            egui::pos2(timeline.ruler.left(), lane.top()),
            egui::pos2(timeline.ruler.right(), lane.bottom()),
        );
        let clip = plot.intersect(ui.clip_rect());
        ui.painter().rect_filled(
            clip,
            1.0,
            if selected_target {
                Color32::from_rgb(38, 47, 61)
            } else {
                Color32::from_rgb(23, 25, 32)
            },
        );
        for tick in 0..=8 {
            let x = timeline.ruler.left() + timeline.ruler.width() * tick as f32 / 8.0;
            ui.painter().line_segment(
                [egui::pos2(x, lane.top()), egui::pos2(x, lane.bottom())],
                egui::Stroke::new(0.5, Color32::from_gray(40)),
            );
        }
        let playhead = timeline.ruler.left()
            + timeline.ruler.width() * (self.frame as f64 - timeline.view_start) as f32
                / timeline.view_span.max(f64::EPSILON) as f32;
        ui.painter().with_clip_rect(clip).line_segment(
            [
                egui::pos2(playhead, lane.top()),
                egui::pos2(playhead, lane.bottom()),
            ],
            egui::Stroke::new(1.0, Color32::from_rgb(237, 162, 105)),
        );

        let Some(track) = track else { return };
        let fps = timeline.document.composition().fps.seconds();
        for key in &track.keys {
            let original = key.time.seconds() * fps;
            if original < 0.0 || original > timeline.frames as f64 {
                continue;
            }
            let selected = self.selected_key(layer_id, property, key.time);
            let shown = self
                .key_drag
                .as_ref()
                .filter(|drag| {
                    drag.layer == layer_id
                        && drag.target == key_selection::TrackTarget::Layer
                        && selected
                })
                .map_or(original, |drag| {
                    original + drag.frame as f64 - drag.original
                });
            if (shown < timeline.view_start || shown > timeline.view_start + timeline.view_span)
                && self.key_drag.is_none()
            {
                continue;
            }
            let center = egui::pos2(
                (timeline.ruler.left()
                    + timeline.ruler.width() * (shown - timeline.view_start) as f32
                        / timeline.view_span.max(f64::EPSILON) as f32)
                    .clamp(timeline.ruler.left(), timeline.ruler.right()),
                lane.center().y,
            );
            let hit = Rect::from_center_size(center, Vec2::splat(14.0));
            if !self.authoring.graph && clip.contains(center) {
                timeline.key_hits.push((
                    key_selection::key_id(layer_id, property, key.time),
                    hit.intersect(clip),
                ));
            }
            let visible_hit = hit.intersect(clip);
            let response = ui.interact(
                visible_hit,
                ui.id()
                    .with(("mask-key", layer_id, property, key.time.num, key.time.den)),
                egui::Sense::click_and_drag(),
            );
            ui.painter()
                .with_clip_rect(clip)
                .add(egui::Shape::convex_polygon(
                    vec![
                        center + egui::vec2(0.0, -5.0),
                        center + egui::vec2(5.0, 0.0),
                        center + egui::vec2(0.0, 5.0),
                        center + egui::vec2(-5.0, 0.0),
                    ],
                    if selected {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(230, 201, 129)
                    },
                    egui::Stroke::NONE,
                ));
            if response.double_clicked() {
                if property.ends_with("/path") {
                    let rounded = original.round();
                    if (original - rounded).abs() <= 1e-7 {
                        if self.mask_edit_guard("edit mask path key") {
                            self.frame =
                                rounded.clamp(0.0, (timeline.frames - 1).max(0) as f64) as i64;
                            self.playing = false;
                            *path_edit = Some(mask_index);
                        }
                    } else {
                        self.status =
                            "Mask path key editing requires a key on a composition frame".into();
                    }
                } else {
                    self.open_key(layer, track, key);
                }
            } else if response.clicked() {
                self.frame = original
                    .round()
                    .clamp(0.0, (timeline.frames - 1).max(0) as f64)
                    as i64;
                self.playing = false;
            }
            for event in timeline.events {
                match event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        ..
                    } if !self.authoring.graph
                        && visible_hit.contains(*pos)
                        && clip.contains(*pos)
                        && timeline.ctx.layer_id_at(*pos) == Some(ui.layer_id()) =>
                    {
                        self.select_key(
                            layer_id,
                            property,
                            key.time,
                            timeline.ctx.input(|input| input.modifiers),
                        );
                        self.playing = false;
                        self.key_drag = Some(KeyDrag {
                            layer: layer_id.into(),
                            target: key_selection::TrackTarget::Layer,
                            revision: self.session.revision(),
                            track: track.clone(),
                            key_time: key.time,
                            original,
                            origin_x: pos.x,
                            frame: original.round() as i64,
                        });
                    }
                    egui::Event::PointerMoved(pos) => {
                        if let Some(drag) = self.key_drag.as_mut().filter(|drag| {
                            drag.layer == layer_id
                                && drag.target == key_selection::TrackTarget::Layer
                                && drag.track.property == property
                                && drag.key_time == key.time
                                && drag.revision == self.session.revision()
                        }) {
                            drag.frame = (drag.original
                                + (pos.x - drag.origin_x) as f64
                                    / timeline.ruler.width().max(1.0) as f64
                                    * timeline.view_span)
                                .round()
                                .clamp(0.0, (timeline.frames - 1).max(0) as f64)
                                as i64;
                        }
                    }
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        ..
                    } if self.key_drag.as_ref().is_some_and(|drag| {
                        drag.layer == layer_id
                            && drag.target == key_selection::TrackTarget::Layer
                            && drag.track.property == property
                            && drag.key_time == key.time
                            && drag.revision == self.session.revision()
                    }) =>
                    {
                        let drag = self.key_drag.take().unwrap();
                        let next = (drag.original
                            + (pos.x - drag.origin_x) as f64
                                / timeline.ruler.width().max(1.0) as f64
                                * timeline.view_span)
                            .round()
                            .clamp(0.0, (timeline.frames - 1).max(0) as f64)
                            as i64;
                        if next != drag.original.round() as i64 {
                            self.shift_selected_keys(next - drag.original.round() as i64, None);
                        }
                    }
                    _ => (),
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn mask_timeline_property_row(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        layer_id: &str,
        mask_index: usize,
        mask: &aetherflow_headless::document::Mask,
        leaf: &str,
        label: &str,
        value: f64,
        timeline: &mut EffectTimelineState<'_>,
        property_edit: &mut Option<(usize, String, serde_json::Value)>,
        key_toggle: &mut Option<(usize, String)>,
        path_edit: &mut Option<usize>,
    ) {
        let property = mask
            .id
            .as_deref()
            .map(|id| aetherflow_headless::mask_animation::property(id, leaf));
        ui.horizontal(|ui| {
            fixed_timeline_column(ui, timeline.label_width, 22.0, |row| {
                icons::property_columns(
                    row,
                    PROPERTY_ANIMATION_GUTTER,
                    |row| {
                        let key_here = property.as_deref().is_some_and(|property| {
                            layer.tracks.iter().any(|track| {
                                track.property == property
                                    && track.keys.iter().any(|key| key.time == timeline.time)
                            })
                        });
                        let response = row
                            .add_enabled_ui(!layer.scene_3d, |ui| {
                                icons::animation_key(
                                    ui,
                                    icons::keyframe_icon(key_here),
                                    &format!("Toggle {label} key at the playhead"),
                                )
                            })
                            .inner;
                        #[cfg(test)]
                        record_transform_key(row, &response);
                        if response.clicked() {
                            *key_toggle = Some((mask_index, leaf.to_owned()));
                        }
                    },
                    |row, width| {
                        row.add_sized(
                            [width, PROPERTY_ROW_HEIGHT],
                            egui::Label::new(label).truncate(),
                        );
                    },
                    |row| {
                        if leaf == "path" {
                            let response = row
                                .add_enabled_ui(!layer.scene_3d, |row| row.small_button("Edit"))
                                .inner;
                            if response
                                .on_hover_text("Edit mask path at the playhead")
                                .clicked()
                            {
                                *path_edit = Some(mask_index);
                            }
                        } else {
                            let mut display = value * if leaf == "opacity" { 100.0 } else { 1.0 };
                            let suffix = if leaf == "opacity" { "%" } else { " px" };
                            let range = match leaf {
                                "opacity" => 0.0..=100.0,
                                "feather" => 0.0..=500.0,
                                "expansion" => -500.0..=500.0,
                                _ => unreachable!(),
                            };
                            if row
                                .add_sized(
                                    [72.0, 20.0],
                                    icons::Number::new(&mut display).range(range).suffix(suffix),
                                )
                                .changed()
                            {
                                *property_edit = Some((
                                    mask_index,
                                    leaf.to_owned(),
                                    serde_json::json!(
                                        display / if leaf == "opacity" { 100.0 } else { 1.0 }
                                    ),
                                ));
                            }
                        }
                    },
                );
            });
            self.mask_timeline_lane(
                ui,
                layer,
                layer_id,
                mask_index,
                property.as_deref(),
                timeline,
                path_edit,
            );
        });
    }

    #[allow(clippy::too_many_arguments)] // Binds one timeline row to shared effect controls and its key lane.
    fn effect_parameters_in_timeline(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        effect: &mut aetherflow_headless::document::Effect,
        changed: &mut bool,
        identity: egui::Id,
        effect_index: usize,
        timeline: &mut EffectTimelineState<'_>,
    ) -> Option<aetherflow_headless::document::Time> {
        let time = timeline.time;
        let timeline_width = timeline.label_width;
        let document = timeline.document;
        let session_id = timeline.session_id;
        let revision = timeline.revision;
        let depth = aetherflow_headless::precision::depth(document);
        let mut lane_timeline = EffectTimelineState {
            layer_id: timeline.layer_id,
            ruler: timeline.ruler,
            label_width: timeline.label_width,
            view_start: timeline.view_start,
            view_span: timeline.view_span,
            frames: timeline.frames,
            time: timeline.time,
            document,
            session_id,
            revision,
            ctx: timeline.ctx,
            events: timeline.events,
            key_hits: timeline.key_hits,
        };
        let target_property = (self.selected == timeline.layer_id
            && self.authoring.graph_target == key_selection::TrackTarget::Effect(effect_index))
        .then(|| self.authoring.graph_property.clone());
        // The shared lane callback needs mutable editor state while the controls
        // receive histogram state. Move that disjoint state out for this draw.
        let mut color_adjustments = std::mem::take(&mut self.color_adjustments);
        let navigate = {
            let mut draw_lane = |ui: &mut egui::Ui,
                                 effect: &mut aetherflow_headless::document::Effect,
                                 property: &str| {
                self.effect_timeline_lane(ui, effect, effect_index, property, &mut lane_timeline);
            };
            let mut lane = Some(&mut draw_lane as EffectLaneDraw<'_>);
            effect_parameters_with_context(
                ui,
                effect,
                changed,
                identity,
                Some(time),
                Some(timeline_width),
                target_property.as_deref(),
                &mut lane,
                Some(super::color_adjustments_ui::InputSource::Layer {
                    document,
                    layer,
                    effect_index,
                }),
                session_id,
                revision,
                depth,
                &mut color_adjustments,
            )
        };
        self.color_adjustments = color_adjustments;
        navigate
    }

    pub(super) fn layer_effect_controls(&mut self, ui: &mut egui::Ui, layer: &Layer) {
        self.layer_effect_controls_impl(ui, layer, None);
    }
    #[allow(clippy::too_many_arguments)] // Carries the current Timeline geometry and event context into shared effect controls.
    fn layer_effect_controls_timeline(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        layer_id: &str,
        ruler: Rect,
        label_width: f32,
        view_start: f64,
        view_span: f64,
        frames: i64,
        doc: &Document,
        ctx: &egui::Context,
        events: &[egui::Event],
        key_hits: &mut Vec<(key_selection::KeyId, Rect)>,
    ) {
        let time = evaluate::frame_time(doc.composition(), self.frame).unwrap_or(self.time());
        let mut timeline = EffectTimelineState {
            layer_id,
            ruler,
            label_width: label_width.max(180.),
            view_start,
            view_span,
            frames,
            time,
            document: doc,
            session_id: self.session.snapshot().session_id,
            revision: self.session.revision(),
            ctx,
            events,
            key_hits,
        };
        self.layer_effect_controls_impl(ui, layer, Some(&mut timeline));
    }
    fn keyed_effects_in_timeline(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        timeline: &mut EffectTimelineState<'_>,
    ) {
        use aetherflow_headless::{effects, plugin_api};
        let mut edited = layer.effects.clone();
        let mut changed = false;
        for (index, effect) in edited.iter_mut().enumerate() {
            if effect.animation.is_empty() {
                continue;
            }
            ui.push_id(index, |ui| {
                let manifest = plugin_api::external_effect_manifest(&effect.kind)
                    .or_else(|| plugin_api::shipped_gpu_effect_manifest(&effect.kind).cloned())
                    .or_else(|| plugin_api::bundled_manifest(&effect.kind).cloned());
                ui.strong(effects::display_name(&effect.kind));
                let time = timeline.time;
                let width = timeline.label_width;
                let mut draw_lane = |ui: &mut egui::Ui,
                                     effect: &mut aetherflow_headless::document::Effect,
                                     property: &str| {
                    self.effect_timeline_lane(ui, effect, index, property, timeline);
                };
                let mut lane = Some(&mut draw_lane as EffectLaneDraw<'_>);
                for property in effect.animation.keys().cloned().collect::<Vec<_>>() {
                    let label = manifest
                        .as_ref()
                        .and_then(|m| m.parameters.iter().find(|p| p.id == property))
                        .map(|p| p.name.as_str())
                        .or_else(|| {
                            effects::parameters(&effect.kind)
                                .iter()
                                .find(|p| p.0 == property)
                                .map(|p| p.1)
                        })
                        .unwrap_or(if property == "amount" {
                            "Amount"
                        } else {
                            &property
                        });
                    let Some(bounds) = effects::parameter_bounds(effect, &property) else {
                        continue;
                    };
                    if property == "amount" {
                        let mut amount = effects::animated(effect, time).amount;
                        effect_number_row_with_lane(
                            ui,
                            label,
                            effect,
                            &property,
                            Some(width),
                            &mut lane,
                            |ui, effect| {
                                if ui
                                    .add(icons::Number::new(&mut amount).range(bounds))
                                    .changed()
                                {
                                    set_effect_numeric_key(
                                        effect,
                                        &property,
                                        time,
                                        serde_json::json!(amount),
                                    );
                                    changed = true;
                                }
                                let exists = effect.animation.get(&property).is_some_and(|track| {
                                    track.keys.iter().any(|key| key.time == time)
                                });
                                changed |= effect_numeric_key_button(
                                    ui, effect, &property, label, time, exists, amount,
                                );
                            },
                        );
                    } else {
                        let integer = effects::parameter_is_integer(&effect.kind, &property);
                        let default = effects::parameter(effect, &property);
                        effect_parameter_field_at_time_with_lane(
                            ui,
                            effect,
                            &mut changed,
                            &property,
                            label,
                            default,
                            *bounds.start(),
                            *bounds.end(),
                            integer,
                            Some(time),
                            Some(width),
                            &mut lane,
                        );
                    }
                }
            });
        }
        if changed {
            let mut document = self.session.snapshot().document;
            let Some(target) = document
                .composition_mut()
                .layers
                .iter_mut()
                .find(|target| target.id == layer.id)
            else {
                return;
            };
            target.effects = edited;
            if target
                .effects
                .iter()
                .any(|effect| !effect.expressions.is_empty())
            {
                editor::feature(&mut document, "effect-expressions.v1");
            }
            self.replace_project(document);
        }
    }

    fn layer_effect_controls_impl(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        mut timeline: Option<&mut EffectTimelineState<'_>>,
    ) {
        if self.timeline_property_filter(&layer.id) == "animated"
            && self
                .authoring
                .effect_reveal
                .as_ref()
                .is_none_or(|(_, _, target, _, _)| *target != layer.id)
            && ui
                .ctx()
                .data(|data| {
                    data.get_temp::<(String, EffectRevealIdentity, String)>(egui::Id::new(
                        "effect-reveal-scroll-target",
                    ))
                })
                .is_none()
        {
            if let Some(timeline) = timeline.as_deref_mut() {
                self.keyed_effects_in_timeline(ui, layer, timeline);
                return;
            }
        }
        let document = self.session.snapshot().document;
        let active_composition_id = document.composition().id.clone();
        let sprite_assets: Vec<(String, String)> = document
            .assets
            .iter()
            .filter(|asset| asset.kind == "image")
            .map(|asset| (asset.id.clone(), asset.name.clone()))
            .collect();
        let sprite_compositions: Vec<(String, String, i64)> = document
            .compositions
            .iter()
            .filter(|composition| composition.id != active_composition_id)
            .map(|composition| {
                let numerator = composition.duration.num as i128 * composition.fps.num as i128;
                let denominator = composition.duration.den as i128 * composition.fps.den as i128;
                let frames = numerator.div_euclid(denominator);
                (
                    composition.id.clone(),
                    composition.name.clone(),
                    i64::try_from(frames.max(1)).unwrap_or(i64::MAX),
                )
            })
            .collect();
        let curve_layers: Vec<(String, String)> = document
            .composition()
            .layers
            .iter()
            .filter(|candidate| candidate.id != layer.id)
            .filter(|candidate| {
                candidate.source.as_ref().is_some_and(|source_id| {
                    document
                        .assets
                        .iter()
                        .any(|asset| asset.id == *source_id && asset.path_geometry.is_some())
                })
            })
            .map(|candidate| (candidate.id.clone(), candidate.name.clone()))
            .collect();
        let image_emitter_layers: Vec<(String, String, Option<i64>)> = document
            .composition()
            .layers
            .iter()
            .filter(|candidate| candidate.id != layer.id)
            .filter_map(|candidate| {
                let source_id = candidate.source.as_deref()?;
                if document
                    .assets
                    .iter()
                    .any(|asset| asset.id == source_id && asset.kind == "image")
                {
                    return Some((candidate.id.clone(), candidate.name.clone(), None));
                }
                document
                    .compositions
                    .iter()
                    .find(|composition| composition.id == source_id)
                    .and_then(|composition| {
                        let numerator =
                            composition.duration.num as i128 * composition.fps.num as i128;
                        let denominator =
                            composition.duration.den as i128 * composition.fps.den as i128;
                        Time::wide(numerator, denominator)
                            .ok()
                            .and_then(|frames| {
                                frames
                                    .num
                                    .checked_add(frames.den - 1)
                                    .map(|value| value.div_euclid(frames.den))
                            })
                            .filter(|frames| *frames > 0)
                    })
                    .map(|frame_count| {
                        (
                            candidate.id.clone(),
                            candidate.name.clone(),
                            Some(frame_count),
                        )
                    })
            })
            .collect();
        self.poll_particle_bake_job(ui.ctx());
        let context = (
            self.session.snapshot().session_id,
            layer.id.clone(),
            layer.effects.len(),
        );
        if self.selected == layer.id && self.authoring.effect_context.as_ref() != Some(&context) {
            self.authoring.effect_selection.clear();
            self.authoring.effect_selection_ids.clear();
            self.authoring.effect_drag = None;
            self.authoring.effect_context = Some(context);
        }
        let effect_ui = ui.id();
        let mut effects = layer.effects.clone();
        let session_id = self.session.snapshot().session_id;
        if self.authoring.effect_order_session != Some(session_id) {
            self.authoring.effect_closed.clear();
            self.authoring.effect_closed_ids.clear();
            self.authoring.effect_order.clear();
            self.authoring.effect_module_history.clear();
            self.authoring.effect_module_cursor.clear();
            self.authoring.effect_order_session = Some(session_id);
        }
        self.sync_effect_module_order(&layer.id, &effects);
        self.sync_effect_identity_indices(&layer.id, &effects);
        let mut changed = false;
        let mut rows = Vec::new();
        if self
            .authoring
            .effect_drag
            .is_some_and(|(revision, _)| revision != self.session.revision())
        {
            self.authoring.effect_drag = None;
        }
        let input_layers: Vec<Layer> = (0..effects.len())
            .map(|index| Layer {
                effects: effects[..index].to_vec(),
                ..layer.clone()
            })
            .collect();
        for (index, effect) in effects.iter_mut().enumerate() {
            let input_layer = &input_layers[index];
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    egui::Id::new("effect-reveal-current-owner"),
                    (layer.id.clone(), index, self.session.revision()),
                )
            });
            let row=ui.push_id(index, |ui| {
                let in_timeline = timeline.is_some();
                let border = if in_timeline { egui::Stroke::NONE } else { egui::Stroke::new(1.,Color32::from_rgb(62,68,78)) };
                let padding = egui::Margin::symmetric(if in_timeline { 0 } else { 4 }, 4);
                egui::Frame::new().fill(if self.selected==layer.id && self.authoring.effect_selection.contains(&index){Color32::from_rgb(43,48,57)}else{Color32::from_rgb(27,30,37)}).stroke(border).corner_radius(4.).inner_margin(padding).show(ui,|ui| {
                    let label=aetherflow_headless::effects::display_name(&effect.kind);
                    egui::Frame::new().fill(Color32::from_rgb(39,44,53)).inner_margin(egui::Margin::symmetric(4,2)).show(ui,|ui| ui.horizontal(|ui| {
                        let closed=self.effect_module_closed(&layer.id,index,effect.id.as_deref());
                        let disclosure = icons::button(ui,if closed{icons::Icon::DisclosureRight}else{icons::Icon::DisclosureDown},false,if closed{"Expand effect"}else{"Collapse effect"});
                        #[cfg(test)]
                        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new(("effect-disclosure-test", label.as_ref(), !closed)), disclosure.rect.center()));
                        if disclosure.clicked(){self.toggle_effect_module(&layer.id,index,effect.id.as_deref());}
                        if icons::visibility(ui,effect.enabled).clicked(){effect.enabled = !effect.enabled;changed=true;}
                        let name_width = timeline.as_deref().map_or(ui.available_width(), |timeline| (timeline.label_width - 72.).max(30.));
                        let name=ui.add_sized([name_width,22.],egui::Button::new(egui::RichText::new(label).strong()).frame(false).sense(egui::Sense::click_and_drag()));
                        if name.clicked() || name.drag_started(){
                            if self.selected!=layer.id {self.select_layer(&layer.id);self.authoring.effect_selection.clear();self.authoring.effect_context=Some((self.session.snapshot().session_id,layer.id.clone(),layer.effects.len()));}
                            self.authoring.inline_effect_focus=true;self.authoring.selected_keys.clear();
                        }
                        if name.clicked(){
                            if !ui.input(|i|i.modifiers.shift||i.modifiers.command){self.authoring.effect_selection.clear();self.authoring.effect_selection_ids.clear();}
                            self.authoring.effect_selection.insert(index);
                            if let Some(id)=effect.id.as_deref(){self.authoring.effect_selection_ids.entry(layer.id.clone()).or_default().insert(id.into());}
                        }
                        if name.drag_started(){if !self.authoring.effect_selection.contains(&index){self.authoring.effect_selection.clear();self.authoring.effect_selection.insert(index);}self.authoring.effect_drag=Some((self.session.revision(),index));self.authoring.effect_drag_ui=Some(effect_ui);}
                        name.on_hover_text("Click to select · Shift/Cmd-click to add · Drag to reorder effects").on_hover_cursor(egui::CursorIcon::Grab);
                    }));
                    if !self.effect_module_closed(&layer.id,index,effect.id.as_deref()) {
                        if matches!(effect.kind.as_str(),"chroma_key"|"luma_key") && timeline.is_none() {self.chroma_controls(ui,layer,index,effect,&mut changed);}
                        else if effect.kind=="roto_brush" {
                            let identity = ui.id().with((
                                "roto-effect-parameters",
                                self.session.snapshot().session_id,
                                layer.id.clone(),
                                index,
                            ));
                            let navigate = if let Some(timeline) = timeline.as_deref_mut() {
                                self.effect_parameters_in_timeline(ui, input_layer, effect, &mut changed, identity, index, timeline)
                            } else {
                                let mut no_lane = None;
                                let source = super::color_adjustments_ui::InputSource::Layer { document: &document, layer: input_layer, effect_index: index };
                                effect_parameters_with_context(ui, effect, &mut changed, identity, Some(self.time()), None, None, &mut no_lane, Some(source), session_id, self.session.revision(), aetherflow_headless::precision::depth(&document), &mut self.color_adjustments)
                            };
                            if let Some(time) = navigate {
                                let document = self.session.snapshot().document;
                                self.frame = effect_time_to_frame(&document, time);
                                self.playing = false;
                            }
                            if ui.button("Open Layer Viewer").clicked(){self.open_layer_source(&layer.id);}
                            let ctx=ui.ctx().clone();self.roto_effect_controls(ui,&ctx,layer);
                        } else if effect.kind=="camera_tracker" {
                            ui.small("Analysis-only effect · leaves layer pixels unchanged");
                            let mut minimum_points = effect.params.get("minimum_points_per_frame").copied().unwrap_or(40.).clamp(8., 512.);
                            let mut focal_length = effect.params.get("initial_focal_length_px").copied().unwrap_or(1000.).clamp(10., 100_000.);
                            effect_number_row(ui, "Min inliers / frame", |ui| {
                                changed |= ui.add(icons::Number::new(&mut minimum_points).range(8. ..=512.)).changed();
                            });
                            effect_number_row(ui, "Initial focal length (px)", |ui| {
                                changed |= ui.add(icons::Number::new(&mut focal_length).range(10. ..=100_000.)).changed();
                            });
                            effect.params.insert("minimum_points_per_frame".into(), minimum_points.round());
                            effect.params.insert("initial_focal_length_px".into(), focal_length);
                            if ui.button("Open 3D Camera Solver").clicked() {
                                self.tracking.open = true;
                                self.tracking.camera_min_points = minimum_points.round() as u32;
                                self.tracking.camera_focal = focal_length;
                                self.ux.prefs.hidden_panels.remove("Tracking");
                            }
                        } else {
                            let identity = ui.id().with((
                                "curves-editor",
                                self.session.snapshot().session_id,
                                layer.id.clone(),
                                index,
                                self.session.revision(),
                            ));
                            let navigate = if let Some(timeline) = timeline.as_deref_mut() {
                                self.effect_parameters_in_timeline(ui, layer, effect, &mut changed, identity, index, timeline)
                            } else {
                                let mut no_lane = None;
                                let source = super::color_adjustments_ui::InputSource::Layer {
                                    document: &document,
                                    layer: input_layer,
                                    effect_index: index,
                                };
                                effect_parameters_with_context(
                                    ui,
                                    effect,
                                    &mut changed,
                                    identity,
                                    Some(self.time()),
                                    None,
                                    None,
                                    &mut no_lane,
                                    Some(source),
                                    session_id,
                                    self.session.revision(),
                                    aetherflow_headless::precision::depth(&document),
                                    &mut self.color_adjustments,
                                )
                            };
                            if let Some(time) = navigate {
                                let document = self.session.snapshot().document;
                                self.frame = effect_time_to_frame(&document, time);
                                self.playing = false;
                            }
                            if effect.kind == "particles"
                                && aetherflow_headless::effects::particle_system_enabled(effect)
                            {
                                particle_curve_source_picker(
                                    ui,
                                    effect,
                                    &curve_layers,
                                    &layer.id,
                                    &mut changed,
                                );
                                particle_image_emitter_source_picker(
                                    ui,
                                    effect,
                                    &image_emitter_layers,
                                    &layer.id,
                                    &mut changed,
                                );
                                particle_sprite_source_picker(
                                    ui,
                                    effect,
                                    &sprite_assets,
                                    &sprite_compositions,
                                    &active_composition_id,
                                    &mut changed,
                                );
                            }
                            if effect.kind == "particles"
                                && aetherflow_headless::effects::particle_system_enabled(effect)
                            {
                                let snapshot = self.session.snapshot();
                                let project_path = self.path.clone();
                                self.particle_bake_controls(
                                    ui,
                                    effect,
                                    &project_path,
                                    snapshot.document.composition().width,
                                    snapshot.document.composition().height,
                                    snapshot.document.composition().fps,
                                    snapshot.document.composition().duration,
                                    layer.id.clone(),
                                    index,
                                    &mut changed,
                                );
                            }
                        }
                    }
                }).response
            }).inner;
            ui.painter().rect_stroke(
                row.rect,
                4.,
                if row.hovered() {
                    egui::Stroke::new(1.5, Color32::from_rgb(190, 198, 208))
                } else if self.selected == layer.id
                    && self.authoring.effect_selection.contains(&index)
                {
                    egui::Stroke::new(1.5, Color32::from_rgb(130, 145, 162))
                } else {
                    egui::Stroke::new(1., Color32::from_rgb(62, 68, 78))
                },
                egui::StrokeKind::Inside,
            );
            rows.push(row.rect);
            if let Some((identity, property)) = ui.ctx().data_mut(|data| {
                let id = egui::Id::new("effect-reveal-label");
                let value = data.get_temp::<(EffectRevealIdentity, String)>(id);
                if value.is_some() {
                    data.remove::<(EffectRevealIdentity, String)>(id);
                }
                value
            }) {
                self.select_layer(&layer.id);
                self.ux.prefs.hidden_panels.remove("Timeline");
                self.ux.prefs.collapsed_panels.remove("Timeline");
                if self
                    .ux
                    .maximized_panel
                    .as_deref()
                    .is_some_and(|panel| panel != "Timeline")
                {
                    self.ux.maximized_panel = None;
                }
                self.authoring.effect_selection.clear();
                self.authoring.effect_selection_ids.clear();
                self.authoring.effect_selection.insert(index);
                if let EffectRevealIdentity::Id(effect_id) = &identity {
                    self.authoring
                        .effect_selection_ids
                        .entry(layer.id.clone())
                        .or_default()
                        .insert(effect_id.clone());
                }
                self.ux.hover_panel = "Timeline".into();
                self.authoring.effect_reveal = Some((
                    session_id,
                    document.composition().id.clone(),
                    layer.id.clone(),
                    identity,
                    property,
                ));
                ui.ctx().request_repaint();
            }
            ui.ctx().data_mut(|data| {
                data.remove_temp::<(String, usize, u64)>(egui::Id::new(
                    "effect-reveal-current-owner",
                ));
            });
        }
        if self.selected == layer.id
            && self.authoring.effect_drag_ui == Some(effect_ui)
            && self.authoring.effect_drag.is_some()
        {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.authoring.effect_drag = None;
            } else if let Some(p) = ui.ctx().pointer_hover_pos() {
                let target = rows
                    .iter()
                    .position(|r| p.y < r.center().y)
                    .unwrap_or(rows.len());
                let inside =
                    ui.clip_rect().contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id());
                if inside {
                    if p.y < ui.clip_rect().top() + 24. {
                        ui.scroll_with_delta(egui::vec2(0., 5.));
                        ui.ctx().request_repaint();
                    }
                    if p.y > ui.clip_rect().bottom() - 24. {
                        ui.scroll_with_delta(egui::vec2(0., -5.));
                        ui.ctx().request_repaint();
                    }
                    let y = rows
                        .get(target)
                        .map_or_else(|| rows.last().map_or(p.y, |r| r.bottom()), |r| r.top());
                    ui.painter().hline(
                        ui.clip_rect().x_range(),
                        y,
                        egui::Stroke::new(2., Color32::LIGHT_BLUE),
                    );
                }
                if ui.input(|i| i.pointer.primary_released()) {
                    self.authoring.effect_drag = None;
                    if inside {
                        self.reorder_effect_selection(target);
                        return;
                    }
                }
            }
        }
        if self.selected == layer.id
            && self.authoring.effect_drag_ui == Some(effect_ui)
            && ui.input(|i| i.pointer.primary_released() || !i.focused)
        {
            self.authoring.effect_drag = None;
        }
        if changed {
            let mut doc = self.session.snapshot().document;
            if effects
                .iter()
                .any(|effect| effect.simulation_bake.is_some())
            {
                editor::feature(&mut doc, "particle-bake.v1");
            }
            if effects.iter().any(|effect| effect.sprite_source.is_some()) {
                editor::feature(&mut doc, "particle-sprites.v1");
            }
            for effect in &effects {
                editor::admit_particle_appearance_features(&mut doc, effect);
            }
            if effects.iter().any(|effect| !effect.expressions.is_empty()) {
                editor::feature(&mut doc, "effect-expressions.v1");
            }
            if effects.iter().any(|effect| effect.curve_emitter.is_some()) {
                editor::feature(&mut doc, "particle-curve-emitter.v1");
            }
            if effects.iter().any(|effect| effect.emitter_source.is_some()) {
                editor::feature(&mut doc, "particle-image-emitter.v1");
            }
            if effects.iter().any(|effect| {
                effect
                    .emitter_source
                    .as_ref()
                    .is_some_and(|source| source.precomp_frame.is_some())
            }) {
                editor::feature(&mut doc, "particle-precomp-emitter.v1");
            }
            if effects.iter().any(|effect| {
                effect.emitter_source.as_ref().is_some_and(|source| {
                    matches!(
                        source.sampling,
                        aetherflow_headless::document::ParticleEmitterSampling::OnePerEligiblePixel { .. }
                    )
                })
            }) {
                editor::feature(&mut doc, "particle-pixel-emitter.v1");
            }
            let assigned_effect_ids = {
                let target_layer = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|l| l.id == layer.id)
                    .unwrap();
                target_layer.effects = effects;
                editor::ensure_effect_ids(target_layer)
            };
            if assigned_effect_ids {
                editor::feature(&mut doc, "effect-identities.v1");
                let committed_effects = doc
                    .composition()
                    .layers
                    .iter()
                    .find(|candidate| candidate.id == layer.id)
                    .map(|target| target.effects.clone())
                    .unwrap_or_default();
                self.capture_effect_identity_ui_state(&layer.id, &committed_effects);
            }
            editor::feature(&mut doc, "color-effects.v1");
            editor::feature(&mut doc, "image-effects.v1");
            self.replace_project(doc);
        }
    }
    fn effect_module_closed(&self, layer_id: &str, index: usize, effect_id: Option<&str>) -> bool {
        effect_id
            .and_then(|id| {
                self.authoring
                    .effect_closed_ids
                    .get(layer_id)
                    .map(|set| set.contains(id))
            })
            .unwrap_or_else(|| {
                self.authoring
                    .effect_closed
                    .get(layer_id)
                    .is_some_and(|set| set.contains(&index))
            })
    }

    fn capture_effect_identity_ui_state(
        &mut self,
        layer_id: &str,
        effects: &[aetherflow_headless::document::Effect],
    ) {
        let closed = self
            .authoring
            .effect_closed
            .get(layer_id)
            .cloned()
            .unwrap_or_default();
        let closed_ids = effects
            .iter()
            .enumerate()
            .filter(|(index, _effect)| closed.contains(index))
            .filter_map(|(_, effect)| effect.id.clone())
            .collect();
        self.authoring
            .effect_closed_ids
            .insert(layer_id.to_owned(), closed_ids);
        self.authoring.effect_selection_ids.insert(
            layer_id.to_owned(),
            effects
                .iter()
                .enumerate()
                .filter(|(index, _)| self.authoring.effect_selection.contains(index))
                .filter_map(|(_, effect)| effect.id.clone())
                .collect(),
        );
    }

    fn sync_effect_identity_indices(
        &mut self,
        layer_id: &str,
        effects: &[aetherflow_headless::document::Effect],
    ) {
        if self.authoring.effect_closed_ids.contains_key(layer_id) {
            let legacy_closed = self
                .authoring
                .effect_closed
                .get(layer_id)
                .cloned()
                .unwrap_or_default();
            let closed_ids = &self.authoring.effect_closed_ids[layer_id];
            let closed = effects
                .iter()
                .enumerate()
                .filter(|(index, effect)| {
                    effect.id.as_ref().map_or_else(
                        || legacy_closed.contains(index),
                        |id| closed_ids.contains(id),
                    )
                })
                .map(|(index, _)| index)
                .collect();
            self.authoring
                .effect_closed
                .insert(layer_id.to_owned(), closed);
        } else {
            self.capture_effect_identity_ui_state(layer_id, effects);
        }
        if self
            .authoring
            .effect_selection_ids
            .get(layer_id)
            .is_some_and(|ids| !ids.is_empty())
        {
            let selected_ids = &self.authoring.effect_selection_ids[layer_id];
            let selected = effects
                .iter()
                .enumerate()
                .filter(|(_, effect)| {
                    effect
                        .id
                        .as_ref()
                        .is_some_and(|id| selected_ids.contains(id))
                })
                .map(|(index, _)| index)
                .collect();
            self.authoring.effect_selection = selected;
        } else if !self.authoring.effect_selection.is_empty() {
            let selected_ids = effects
                .iter()
                .enumerate()
                .filter(|(index, effect)| {
                    self.authoring.effect_selection.contains(index) && effect.id.is_some()
                })
                .filter_map(|(_, effect)| effect.id.clone())
                .collect();
            self.authoring
                .effect_selection_ids
                .insert(layer_id.to_owned(), selected_ids);
        }
    }

    fn toggle_effect_module(&mut self, layer_id: &str, index: usize, effect_id: Option<&str>) {
        let closed = self
            .authoring
            .effect_closed
            .entry(layer_id.to_owned())
            .or_default();
        if !closed.insert(index) {
            closed.remove(&index);
        }
        if let Some(effect_id) = effect_id {
            let closed_ids = self
                .authoring
                .effect_closed_ids
                .entry(layer_id.to_owned())
                .or_default();
            if !closed_ids.insert(effect_id.to_owned()) {
                closed_ids.remove(effect_id);
            }
        }
    }
    fn sync_effect_module_order(
        &mut self,
        layer_id: &str,
        effects: &[aetherflow_headless::document::Effect],
    ) {
        let history_index = self.session.history().current;
        let history_changed = self
            .authoring
            .effect_module_cursor
            .insert(layer_id.to_owned(), history_index)
            .is_some_and(|previous| previous != history_index);
        let previous_matches = self
            .authoring
            .effect_order
            .get(layer_id)
            .is_some_and(|previous| previous == effects);
        let order_changed = self.authoring.effect_order.contains_key(layer_id) && !previous_matches;
        if let Some((closed, selected)) = (order_changed || history_changed)
            .then(|| {
                self.authoring
                    .effect_module_history
                    .get(layer_id)
                    .and_then(|snapshots| {
                        snapshots.iter().rev().find_map(|snapshot| {
                            (snapshot.history_index == history_index && snapshot.effects == effects)
                                .then(|| (snapshot.closed.clone(), snapshot.selected.clone()))
                        })
                    })
            })
            .flatten()
        {
            self.authoring
                .effect_closed
                .insert(layer_id.to_owned(), closed.clone());
            self.authoring.effect_closed_ids.insert(
                layer_id.to_owned(),
                effects
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| closed.contains(index))
                    .filter_map(|(_, effect)| effect.id.clone())
                    .collect(),
            );
            self.authoring.effect_selection = selected.clone();
            self.authoring.effect_selection_ids.insert(
                layer_id.to_owned(),
                effects
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| selected.contains(index))
                    .filter_map(|(_, effect)| effect.id.clone())
                    .collect(),
            );
            self.authoring
                .effect_order
                .insert(layer_id.to_owned(), effects.to_vec());
            return;
        }
        if previous_matches {
            self.remember_effect_module_snapshot(
                layer_id,
                history_index,
                effects,
                self.authoring
                    .effect_closed
                    .get(layer_id)
                    .cloned()
                    .unwrap_or_default(),
                self.authoring.effect_selection.clone(),
            );
            return;
        }
        let Some(previous) = self.authoring.effect_order.get(layer_id).cloned() else {
            self.authoring
                .effect_order
                .insert(layer_id.to_owned(), effects.to_vec());
            self.remember_effect_module_snapshot(
                layer_id,
                history_index,
                effects,
                self.authoring
                    .effect_closed
                    .get(layer_id)
                    .cloned()
                    .unwrap_or_default(),
                self.authoring.effect_selection.clone(),
            );
            return;
        };
        let mut claimed = vec![false; effects.len()];
        let mut old_to_new = vec![None; previous.len()];
        for (old_index, old_effect) in previous.iter().enumerate() {
            let exact = effects
                .iter()
                .enumerate()
                .find(|(index, effect)| !claimed[*index] && *effect == old_effect)
                .map(|(index, _)| index);
            let match_by_kind = || {
                effects
                    .iter()
                    .enumerate()
                    .find(|(index, effect)| !claimed[*index] && effect.kind == old_effect.kind)
                    .map(|(index, _)| index)
            };
            if let Some(new_index) = exact.or_else(match_by_kind) {
                claimed[new_index] = true;
                old_to_new[old_index] = Some(new_index);
            }
        }
        if let Some(closed) = self.authoring.effect_closed.get_mut(layer_id) {
            *closed = closed
                .iter()
                .filter_map(|old_index| old_to_new.get(*old_index).copied().flatten())
                .collect();
        }
        self.authoring
            .effect_order
            .insert(layer_id.to_owned(), effects.to_vec());
        self.remember_effect_module_snapshot(
            layer_id,
            history_index,
            effects,
            self.authoring
                .effect_closed
                .get(layer_id)
                .cloned()
                .unwrap_or_default(),
            self.authoring.effect_selection.clone(),
        );
    }

    fn remember_effect_module_snapshot(
        &mut self,
        layer_id: &str,
        history_index: usize,
        effects: &[aetherflow_headless::document::Effect],
        closed: std::collections::BTreeSet<usize>,
        selected: std::collections::BTreeSet<usize>,
    ) {
        let snapshots = self
            .authoring
            .effect_module_history
            .entry(layer_id.to_owned())
            .or_default();
        if let Some(snapshot) = snapshots
            .iter_mut()
            .find(|snapshot| snapshot.history_index == history_index && snapshot.effects == effects)
        {
            if snapshot.closed != closed {
                snapshot.closed = closed;
            }
            if snapshot.selected != selected {
                snapshot.selected = selected;
            }
            return;
        }
        snapshots.push(authoring::EffectModuleSnapshot {
            history_index,
            effects: effects.to_vec(),
            closed,
            selected,
        });
        if snapshots.len() > 128 {
            snapshots.remove(0);
        }
    }
    pub(super) fn hit_layer(&self, doc: &Document, l: &Layer, point: [f64; 2]) -> bool {
        if l.camera.is_some() {
            return false;
        }
        if l.scene_3d {
            return aetherflow_headless::scene3d::selection_geometry(doc, l, self.time())
                .is_ok_and(|(vertices, _, _)| {
                    let points: Vec<_> = vertices
                        .into_iter()
                        .filter_map(|p| {
                            aetherflow_headless::scene3d::project_point(doc, p, self.time())
                                .ok()
                                .flatten()
                        })
                        .collect();
                    !points.is_empty()
                        && (0..2).all(|axis| {
                            point[axis]
                                >= points.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min)
                                && point[axis]
                                    <= points
                                        .iter()
                                        .map(|p| p[axis])
                                        .fold(f64::NEG_INFINITY, f64::max)
                        })
                });
        }
        if l.source
            .as_ref()
            .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "audio"))
        {
            return false;
        }
        let q = parenting::point(
            parenting::inverse(parenting::world(doc, l, self.time()).unwrap()).unwrap(),
            point,
        );
        let (size, _) = evaluate::material(doc, l);
        q[0] >= 0. && q[1] >= 0. && q[0] < size[0] && q[1] < size[1] && render::coverage(l, q)
    }
    fn open_key(
        &mut self,
        l: &Layer,
        track: &aetherflow_headless::document::Track,
        key: &aetherflow_headless::document::Key,
    ) {
        if let Some((mask_id, "path")) =
            aetherflow_headless::mask_animation::address(&track.property)
        {
            let fps = self.session.snapshot().document.composition().fps.seconds();
            let frame = key.time.seconds() * fps;
            let rounded = frame.round();
            if (frame - rounded).abs() > 1e-7 {
                self.status = "Mask path keys can only be edited on a composition frame".into();
                return;
            }
            if !self.mask_edit_guard("edit mask path key") {
                return;
            }
            let Some(index) = l
                .masks
                .iter()
                .position(|mask| mask.id.as_deref() == Some(mask_id))
            else {
                self.status = "Mask path key target is missing".into();
                return;
            };
            self.frame = rounded as i64;
            self.playing = false;
            self.select_layer(&l.id);
            self.edit_pen_path(l, Some(index));
            return;
        }
        if !self.flush_fields() {
            return;
        }
        let value = evaluate::value(l, &track.property, key.time).unwrap();
        let frame =
            key.time.seconds() * self.session.snapshot().document.composition().fps.seconds();
        let snap = self.session.snapshot();
        self.key_editor = Some(KeyDraft {
            layer: l.id.clone(),
            target: key_selection::TrackTarget::Layer,
            property: track.property.clone(),
            original_time: key.time,
            original_frame: frame,
            frame,
            position: serde_json::from_value(value.clone()).unwrap_or([0., 0.]),
            opacity: value.as_f64().unwrap_or(0.),
            session_id: snap.session_id,
            revision: snap.revision,
            error: String::new(),
        });
    }
    fn open_effect_key(
        &mut self,
        layer: &str,
        effect_index: usize,
        property: &str,
        track: &aetherflow_headless::document::Track,
        key: &aetherflow_headless::document::Key,
    ) {
        if !self.flush_fields() {
            return;
        }
        let Some(value) = key.value.as_f64() else {
            return;
        };
        let frame =
            key.time.seconds() * self.session.snapshot().document.composition().fps.seconds();
        let snap = self.session.snapshot();
        self.authoring.graph_property = property.into();
        self.authoring.graph_target = key_selection::TrackTarget::Effect(effect_index);
        self.key_editor = Some(KeyDraft {
            layer: layer.into(),
            target: key_selection::TrackTarget::Effect(effect_index),
            property: track.property.clone(),
            original_time: key.time,
            original_frame: frame,
            frame,
            position: [0., 0.],
            opacity: value,
            session_id: snap.session_id,
            revision: snap.revision,
            error: String::new(),
        });
    }
    pub(super) fn transform_key_controls(&mut self, ui: &mut egui::Ui, l: &Layer, property: &str) {
        let doc = self.session.snapshot().document;
        let fps = doc.composition().fps.seconds();
        let frames = editor::timeline_frames(&doc).unwrap();
        let track = l.tracks.iter().find(|t| t.property == property);
        let prev = track.and_then(|t| {
            t.keys
                .iter()
                .rev()
                .find(|k| k.time.compare(self.time()).is_lt())
        });
        let next = track.and_then(|t| t.keys.iter().find(|k| k.time.compare(self.time()).is_gt()));
        let here =
            track.is_some_and(|t| t.keys.iter().any(|k| k.time.compare(self.time()).is_eq()));
        let previous_label = format!("Previous {property} keyframe");
        let next_label = format!("Next {property} keyframe");
        let key_label = format!(
            "{} {property} keyframe",
            if here { "Remove" } else { "Add" }
        );
        let buttons = icons::animation_controls(
            ui,
            icons::keyframe_icon(here),
            &key_label,
            Some([
                (prev.is_some(), &previous_label),
                (next.is_some(), &next_label),
            ]),
        );
        for (i, (response, key)) in buttons.into_iter().zip([prev, None, next]).enumerate() {
            if response.clicked() && self.flush_fields() {
                if let Some(key) = key {
                    self.playing = false;
                    let target = key.time.seconds() * fps;
                    if target < 0.
                        || (target - target.round()).abs() > 1e-7
                        || target.round() >= frames as f64
                    {
                        if let Some(track) = track {
                            self.open_key(l, track, key);
                        }
                    } else {
                        self.frame = target.round() as i64;
                    }
                } else if i == 1 {
                    let fresh = self.session.snapshot().document;
                    if let Some(layer) = fresh.composition().layers.iter().find(|x| x.id == l.id) {
                        match editor::toggle_key(layer, property, self.time()) {
                            Ok(commands) => self.apply(commands),
                            Err(e) => self.status = e.to_string(),
                        }
                    }
                }
            }
        }
    }

    fn transform_group_key(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        properties: &[&str],
        label: &str,
    ) {
        let time = self.time();
        let keyed = |layer: &Layer, property: &str| {
            layer.tracks.iter().any(|track| {
                track.property == property
                    && track.keys.iter().any(|key| key.time.compare(time).is_eq())
            })
        };
        let count = properties
            .iter()
            .filter(|property| keyed(layer, property))
            .count();
        let all_keyed = count == properties.len();
        let icon = if count == 0 {
            icons::Icon::Keyframe
        } else if all_keyed {
            icons::Icon::KeyframeSet
        } else {
            icons::Icon::KeyframePartial
        };
        let action = if all_keyed {
            "Remove"
        } else if count == 0 {
            "Set"
        } else {
            "Complete"
        };
        let response =
            icons::animation_key(ui, icon, &format!("{action} {label} keys at playhead"));
        #[cfg(test)]
        record_transform_key(ui, &response);
        if response.clicked() && self.flush_fields() {
            let doc = self.session.snapshot().document;
            if let Some(layer) = doc
                .composition()
                .layers
                .iter()
                .find(|candidate| candidate.id == layer.id)
            {
                let mut commands = Vec::new();
                for property in properties
                    .iter()
                    .filter(|property| all_keyed || !keyed(layer, property))
                {
                    match editor::toggle_key(layer, property, time) {
                        Ok(edit) => commands.extend(edit),
                        Err(error) => {
                            self.status = error.to_string();
                            return;
                        }
                    }
                }
                self.apply(commands);
            }
        }
    }
    fn focus_layer_context(&mut self, id: &str) {
        if !self.selected_ids().contains(id) {
            self.select_layer(id);
        } else {
            self.selected = id.into();
            self.sync_fields();
        }
        self.ux.project_focus = false;
        self.ux.hover_panel = "Timeline".into();
        self.authoring.inline_effect_focus = false;
        self.authoring.selected_keys.clear();
        self.authoring.effect_selection.clear();
        self.authoring.effect_selection_ids.clear();
    }
    pub(super) fn fit_selected_layers(&mut self, axis: &str) {
        if !self.flush_fields() {
            return;
        }
        let doc = self.session.snapshot().document;
        let comp = doc.composition();
        let selected = self.selected_ids();
        let time = self.time();
        let center = [f64::from(comp.width) / 2., f64::from(comp.height) / 2.];
        let mut commands = Vec::new();
        for layer in comp
            .layers
            .iter()
            .filter(|layer| selected.contains(&layer.id))
        {
            if layer.scene_3d || layer.kind == "null" || is_audio(&doc, layer) {
                continue;
            }
            let (size, _) = evaluate::source_material(&doc, layer);
            let Ok(mut transform) = evaluate::transform(layer, time) else {
                continue;
            };
            let Ok(parent) = aetherflow_headless::parenting::correction(&doc, layer, time) else {
                continue;
            };
            let Ok(inverse) = aetherflow_headless::parenting::inverse(parent) else {
                continue;
            };
            transform.scale = transform.scale.map(f64::signum);
            let origin = aetherflow_headless::parenting::point(
                parent,
                evaluate::world([0., 0.], [0., 0.], &transform),
            );
            let x = aetherflow_headless::parenting::point(
                parent,
                evaluate::world([size[0], 0.], [0., 0.], &transform),
            );
            let y = aetherflow_headless::parenting::point(
                parent,
                evaluate::world([0., size[1]], [0., 0.], &transform),
            );
            let width = (x[0] - origin[0]).abs() + (y[0] - origin[0]).abs();
            let height = (x[1] - origin[1]).abs() + (y[1] - origin[1]).abs();
            if width <= 0. || height <= 0. {
                continue;
            }
            let ratios = [
                f64::from(comp.width) / width,
                f64::from(comp.height) / height,
            ];
            let factor = match axis {
                "width" => ratios[0],
                "height" => ratios[1],
                _ => ratios[0].min(ratios[1]),
            };
            transform.scale = transform.scale.map(|sign| sign * factor);
            let target = aetherflow_headless::parenting::point(inverse, center);
            let offset = evaluate::world([size[0] / 2., size[1] / 2.], [0., 0.], &transform);
            let position = [target[0] - offset[0], target[1] - offset[1]];
            commands.push(editor::property(
                layer,
                "scale",
                serde_json::json!(transform.scale),
                time,
                false,
            ));
            commands.push(editor::property(
                layer,
                "position",
                serde_json::json!(position),
                time,
                false,
            ));
        }
        if commands.is_empty() {
            self.status = "Select a 2D visual layer to fit".into();
        } else {
            self.apply(commands);
        }
    }

    fn layer_context_menu(&mut self, response: &egui::Response, id: &str) {
        if response.secondary_clicked() {
            self.focus_layer_context(id);
        }
        response.context_menu(|ui| {
            let doc = self.session.snapshot().document;
            let video = doc
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .and_then(|l| l.source.as_ref())
                .is_some_and(|source| {
                    doc.assets
                        .iter()
                        .any(|a| &a.id == source && a.kind == "video")
                });
            if ui.button("Open in Item Viewer").clicked() {
                self.open_layer_source(id);
                ui.close();
            }
            ui.menu_button("Transform", |ui| {
                for (axis, label) in [
                    ("comp", "Fit to Comp"),
                    ("width", "Fit to Comp Width"),
                    ("height", "Fit to Comp Height"),
                ] {
                    if ui.button(label).clicked() {
                        self.fit_selected_layers(axis);
                        ui.close();
                    }
                }
            });
            ui.separator();
            if ui.button("Split at Playhead").clicked() {
                self.split_selected();
                ui.close();
            }
            if ui
                .add_enabled(video, egui::Button::new("Detect Shot Changes…"))
                .clicked()
            {
                self.selected = id.into();
                self.shots.open = true;
                ui.close();
            }
            if ui.button("Pre-compose Selected Layers…").clicked() {
                self.precompose_selection();
                ui.close();
            }
            ui.separator();
            if ui.button("Duplicate").clicked() {
                self.duplicate_selected_layers();
                ui.close();
            }
            if ui.button("Delete").clicked() {
                self.focus_layer_context(id);
                self.delete_selected_layers();
                ui.close();
            }
        });
    }
    pub(super) fn timeline_panel(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        doc: &Document,
    ) {
        self.marker_state.busy = false;
        self.reconcile_effect_key_targets();
        self.timeline_tools(ui, doc);
        self.timeline_navigation(ui, doc);
        let (view_start, view_span) = self.timeline_view(doc);
        let c = doc.composition();
        let frames = editor::timeline_frames(doc).unwrap();
        let mut revealed_layer = None;
        let mut mask_reveal_scrolled = false;
        if let Some((session, composition, layer_id, effect_identity, property)) =
            self.authoring.effect_reveal.take()
        {
            if session == self.session.snapshot().session_id && composition == c.id {
                if let Some(layer) = c.layers.iter().find(|layer| layer.id == layer_id) {
                    if let Some(index) = effect_reveal_index_by_identity(
                        &layer.effects,
                        &effect_identity,
                        self.session.revision(),
                    ) {
                        let effect_id = layer.effects[index].id.clone();
                        self.ux.prefs.hidden_panels.remove("Timeline");
                        self.ux.hover_panel = "Timeline".into();
                        self.selected = layer_id.clone();
                        self.expanded_layers.insert(layer_id.clone());
                        self.authoring
                            .effect_closed
                            .entry(layer_id.clone())
                            .or_default()
                            .remove(&index);
                        if let Some(effect_id) = effect_id.as_ref() {
                            self.authoring
                                .effect_closed_ids
                                .entry(layer_id.clone())
                                .or_default()
                                .remove(effect_id);
                        }
                        self.authoring.graph = false;
                        self.authoring.inline_effect_focus = true;
                        self.authoring.effect_selection.clear();
                        self.authoring.effect_selection.insert(index);
                        if let Some(effect_id) = effect_id.as_ref() {
                            self.authoring
                                .effect_selection_ids
                                .entry(layer_id.clone())
                                .or_default()
                                .insert(effect_id.clone());
                        }
                        self.authoring.graph_target = key_selection::TrackTarget::Effect(index);
                        self.authoring.graph_property = property.clone();
                        self.authoring.selected_keys.clear();
                        ctx.data_mut(|data| {
                            data.insert_temp(
                                egui::Id::new("effect-reveal-scroll-target"),
                                (layer_id.clone(), effect_identity, property),
                            )
                        });
                        revealed_layer = Some(layer_id);
                    }
                }
            }
        }
        let mut events =
            if !self.dialog_open() && self.key_pointer_frame != Some(ctx.cumulative_frame_nr()) {
                self.key_pointer_frame = Some(ctx.cumulative_frame_nr());
                ctx.input(|i| i.events.clone())
            } else {
                vec![]
            };
        let timeline_top = ui.cursor().top();
        let mut zones: Vec<(String, Rect, Rect)> = vec![];
        let mut drag_clip = Rect::NOTHING;
        let mut ruler = Rect::NOTHING;
        let has_solo = c.layers.iter().any(|layer| layer.solo);
        let mut bars: Vec<(String, Rect, Rect, i64, i64)> = vec![];
        let mut key_hits = Vec::new();
        let mut layer_cards = Vec::new();
        if self.dialog_open() {
            self.layer_drag = None;
            self.clip_drag = None;
            self.timeline_scrub = false;
        }
        egui::Frame::new().show(ui,|ui|{
            ui.style_mut().always_scroll_the_only_direction=false;
            self.composition_tabs(ui);
            self.timeline_header_divider(ui);
            self.timeline_divider(ui);
            self.timeline_range_strip(ui,doc,self.ux.prefs.timeline_width+6.);
            ui.add_space(4.);
            let label_width=self.ux.prefs.timeline_width;
            let columns = timeline_columns::Columns::fitting(label_width,
                self.ux.prefs.timeline_columns, self.ux.prefs.timeline_toggle_width, self.ux.show_modes);
            ui.horizontal(|ui|{fixed_timeline_column(ui,label_width+6.,22.,|ui|self.timeline_column_headers(ui,columns));let(r,_)=ui.allocate_exact_size(egui::vec2((ui.available_width()-6.).max(40.),22.),egui::Sense::click_and_drag());ruler=r;ui.painter().rect_filled(r,2.,Color32::from_rgb(32,35,44));let ticks=if project_properties::timecode(doc){(r.width()/110.).floor().clamp(1.,8.)as i64}else{8};for tick in 0..=ticks{ui.painter().text(egui::pos2(r.left()+r.width()*tick as f32/ticks as f32,r.center().y),if tick==ticks{egui::Align2::RIGHT_CENTER}else{egui::Align2::LEFT_CENTER},project_properties::frame_label(doc,(view_start+view_span*tick as f64/ticks as f64).round() as i64),egui::FontId::monospace(11.),Color32::GRAY);}});
            let layer_scroll = egui::ScrollArea::vertical().id_salt("timeline-layers").auto_shrink([false,false]).show(ui,|ui|{
                drag_clip=ui.clip_rect();
                if self.authoring.graph { ui.set_clip_rect(Rect::from_min_max(drag_clip.min,egui::pos2(ruler.left(),drag_clip.bottom()))); }
                if let Some(drag)=&self.layer_drag {
                    if drag.position.distance(drag.origin)>4. && ui.clip_rect().contains(drag.position) {
                        if drag.position.y < ui.clip_rect().top()+24. { ui.scroll_with_delta(egui::vec2(0.,5.)); ctx.request_repaint(); }
                        if drag.position.y > ui.clip_rect().bottom()-24. { ui.scroll_with_delta(egui::vec2(0.,-5.)); ctx.request_repaint(); }
                    }
                }
                for (index,id) in c.layer_order.iter().rev().enumerate(){let l=c.layers.iter().find(|l|&l.id==id).unwrap();let view=aetherflow_headless::modifiers::edit_layer(l);let l=&view;ui.push_id(id,|ui|{
                    let color=layer_color(doc,id);
                    let selected=self.selected_ids().contains(id);
                    let card=egui::Frame::new().fill(if selected {Color32::from_rgb(44,56,73)}
                        else if index % 2 == 0 {Color32::from_rgb(29,34,43)} else {Color32::from_rgb(26,30,38)})
                        .inner_margin(egui::Margin::symmetric(7,1)).show(ui,|ui|{
                    let mut drag_rect=Rect::NOTHING;
                    let header=ui.horizontal(|ui|{
                        fixed_timeline_column(ui,label_width,22.,|ui|{
                        ui.set_min_width(label_width);ui.spacing_mut().item_spacing.x=0.;
                        timeline_columns::cell(ui,columns.av,|ui|{
                        if timeline_columns::switch(ui, if l.visible {icons::Icon::Eye}else{icons::Icon::EyeOff}, l.visible, if l.visible {"Hide layer"}else{"Show layer"}).clicked(){
                            self.apply(vec![Command::Visible{layer:id.clone(),value:!l.visible}]);
                        }
                        if ui.add_enabled_ui(l.camera.is_none() && l.light.is_none() && l.kind != "null", |ui| {
                            timeline_columns::switch(ui, icons::Icon::Solo, l.solo, if l.solo {"Unsolo layer"} else {"Solo layer"})
                        }).inner.clicked() {
                            self.apply(vec![Command::Solo{layer:id.clone(),value:!l.solo}]);
                        }
                        });
                        timeline_columns::cell(ui,columns.layer,|ui|{
                        let expanded=self.expanded_layers.contains(id);
                        let response=ui.add_sized([18.,24.],egui::Button::new("").frame(false));
                        response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,if expanded {"Collapse layer"} else {"Expand layer"}));
                        let p=response.rect.center();
                        let triangle=if expanded {vec![p+egui::vec2(-4.,-2.),p+egui::vec2(4.,-2.),p+egui::vec2(0.,3.)]} else {vec![p+egui::vec2(-2.,-4.),p+egui::vec2(-2.,4.),p+egui::vec2(3.,0.)]};
                        ui.painter().add(egui::Shape::convex_polygon(triangle,Color32::from_gray(165),egui::Stroke::NONE));
                        if response.clicked(){self.expand_layer_selection(id,!expanded);}
                        let swatch=ui.menu_button(" ",|ui|{
                            ui.strong("Layer color");
                            for (n,(name,rgb)) in LABELS.iter().enumerate(){if ui.add(egui::Button::new(egui::RichText::new(*name).color(Color32::from_rgb(rgb[0],rgb[1],rgb[2]))).selected(editor::label_index(doc,id)==n)).clicked(){if let Ok(command)=editor::set_label(doc,id,n){self.apply(vec![command]);}ui.close();}}
                        }).response;
                        swatch.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,"Layer color label"));
                        ui.painter().rect_filled(swatch.rect.shrink(4.),2.,color);
                        let mut ordinal=index+1;
                        if ui.add(icons::Number::new(&mut ordinal).range(1..=c.layers.len()).prefix("#")).on_hover_text("Stack index · 1 is frontmost").changed(){if let Ok(cmd)=editor::move_to_index(doc,id,ordinal){self.apply(vec![cmd]);}}
                        let icon=timeline_columns::source_icon(doc,l);
                        let (icon_rect,icon_response) = ui.allocate_exact_size(egui::vec2(18.,22.),egui::Sense::click_and_drag());
                        drag_rect = icon_rect;
                        icon_response.on_hover_text("Drag to reorder layer").on_hover_cursor(egui::CursorIcon::Grab);
                        icons::paint(ui,icon_rect,icon,icons::project_item_color(icon));
                        let name=ui.add_sized([ui.available_width().max(20.),22.],egui::Button::new("").left_text(&l.name).truncate().frame(false).sense(egui::Sense::click_and_drag()));
                        // The name and dedicated grip both start a layer drag; controls do not.
                        zones.push((id.clone(),name.rect,name.rect));
                        self.layer_context_menu(&name,id);
                        if name.double_clicked() {
                            if !self.open_nested_layer_composition(id) {
                                if self.alpha.tool != alpha::Tool::RotoBrush
                                    && l.source.as_ref().is_some_and(|source| aetherflow_headless::text::source(doc, source).is_some())
                                {
                                    self.select_layer(id);
                                    self.begin_live_text();
                                } else {
                                    self.open_layer_source(id);
                                }
                            }
                        } else if name.clicked() {
                            self.authoring.inline_effect_focus=false;self.authoring.selected_keys.clear();self.select_with_modifiers(id,ctx.input(|i|i.modifiers));
                        }
                        name.on_hover_text("Select or drag to reorder").on_hover_cursor(egui::CursorIcon::Grab);
                        });
                        self.timeline_toggle_cells(ui,l,columns.switches);
                        if self.ux.show_modes{self.timeline_mode_cells(ui,l,columns);}
                        });
                        let track=Rect::from_min_max(egui::pos2(ruler.left(),ui.cursor().top()),egui::pos2(ruler.right(),ui.cursor().top()+22.));let response=ui.allocate_rect(track,egui::Sense::click_and_drag());
                        ui.painter().rect_filled(track,0.,if selected {Color32::from_rgb(31,41,55)} else {Color32::from_rgb(23,28,36)});
                        for tick in 1..8 {
                            let x = egui::lerp(track.x_range(), tick as f32 / 8.);
                            ui.painter().vline(x, track.y_range(), egui::Stroke::new(1.,Color32::from_rgb(34,41,52)));
                        }
                        let(a,b)=editor::clip_frames(doc,l);let first=a.round() as i64;let last=(b.round() as i64).max(first+1).min(frames);
                        let (shown_first,shown_last,_)=self.clip_drag.as_ref().filter(|d|d.id==*id).map_or((first,last,0),|d|clip_candidate(d,d.current,track.width()*frames as f32/view_span as f32,frames));
                        let clip=Rect::from_min_max(egui::pos2(track.left()+track.width()*(shown_first as f64-view_start) as f32/view_span as f32,track.top()+3.),egui::pos2(track.left()+track.width()*(shown_last as f64-view_start) as f32/view_span as f32,track.bottom()-3.));
                        let lane_painter=ui.painter().with_clip_rect(track.intersect(ui.clip_rect()));
                        lane_painter.rect_filled(clip,2.,color.gamma_multiply(if l.visible && (l.solo || !has_solo){0.65}else{0.25}));
                        if selected { lane_painter.rect_stroke(clip,2.,egui::Stroke::new(1.,color),egui::StrokeKind::Inside); }
                        for x in [clip.left()+3.,clip.right()-3.] {lane_painter.line_segment([egui::pos2(x,clip.top()+3.),egui::pos2(x,clip.bottom()-3.)],egui::Stroke::new(2.,color));}
                        if clip.width()>if project_properties::timecode(doc){205.}else{95.} {lane_painter.text(clip.center(),egui::Align2::CENTER_CENTER,format!("{}  –  {}",project_properties::frame_label(doc,shown_first),project_properties::frame_label(doc,shown_last)),egui::FontId::monospace(11.),Color32::WHITE);}
                        self.layer_context_menu(&response,id);
                        if response.double_clicked()
                            && response.interact_pointer_pos().is_some_and(|pos| clip.contains(pos))
                            && self.open_nested_layer_composition(id)
                        {
                            self.clip_drag = None;
                        }
                        response.on_hover_text("Drag the bar to move this layer in time. Drag either edge to trim. Click to select. Shift-click adds to selection.");
                        bars.push((id.clone(),track,clip,first,last));
                        if !self.authoring.graph {self.timeline_markers(ui,doc,Some(id),track);}
                    });
                    // Keep one zone per header, plus a separate name/grip hit rectangle.
                    let name_zone=zones.pop().unwrap();
                    zones.push((id.clone(),header.response.rect,drag_rect));
                    zones.push((id.clone(),header.response.rect,name_zone.2));
                    if self.expanded_layers.contains(id){
                        let filter = if revealed_layer.as_ref().is_some_and(|layer_id| layer_id == id) {
                            String::new()
                        } else {
                            self.timeline_property_filter(id).to_owned()
                        };
                        let keyed_only = filter == "animated";
                        let show_transforms = !matches!(filter.as_str(), "effects" | "masks" | "feather")
                            && (filter != "audio" || is_audio(doc,l));
                        let mut groups=vec![(if is_audio(doc,l){"Audio".to_string()}else{"Transform".to_string()},timeline_properties(l,self.ux.prefs.combined_dimensions).into_iter().map(str::to_string).collect::<Vec<_>>())];
                        if keyed_only {
                            let properties = &mut groups[0].1;
                            for base in ["position", "scale"] {
                                if let Some(axes) = aetherflow_headless::channels::names(base) {
                                    let has_combined = l.tracks.iter().any(|track| track.property == base);
                                    let has_split = l.tracks.iter().any(|track| axes.contains(&track.property.as_str()));
                                    if has_split || has_combined {
                                        if let Some(at) = properties.iter().position(|p| p == base || axes.contains(&p.as_str())) {
                                            properties.retain(|p| p != base && !axes.contains(&p.as_str()));
                                            if has_split {
                                                properties.splice(at..at, axes.map(str::to_owned));
                                            } else {
                                                properties.insert(at, base.to_owned());
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        for m in &l.modifiers {groups.push((format!("{} · {}",m.kind,m.id),aetherflow_headless::modifiers::PARAMETERS.iter().filter(|(p,_,_,_,_)|m.tracks.iter().any(|t|t.property==*p) || ((l.scene_3d || !aetherflow_headless::modifiers::spatial_parameter(p)) && !((*p=="frequency" && m.kind!="wiggle") || (*p=="scale" && ["wiggle","drift"].contains(&m.kind.as_str())) || (*p=="delay" && !m.per_instance)))).map(|(p,_,_,_,_)|aetherflow_headless::modifiers::channel(&m.id,p)).collect()));}
                        for (group, mut properties) in groups.into_iter().filter(|_| show_transforms) {
                        properties.retain(|property| {
                            if is_audio(doc,l) && property!="opacity" {return false;}
                            if keyed_only {
                                l.tracks.iter().any(|track| track.property==*property)
                            } else {
                                matches!(filter.as_str(), "" | "audio")
                                    || property.to_ascii_lowercase().starts_with(&filter)
                                    || (l.scene_3d && property.to_ascii_lowercase().starts_with(&format!("object{filter}")))
                            }
                        });
                        if properties.is_empty() { continue; }
                        egui::CollapsingHeader::new(&group)
                            .id_salt((self.session.snapshot().session_id,id,&group))
                            .open(if filter.is_empty(){None}else{Some(true)})
                            .show_unindented(ui,|ui| {
                        for property in properties.iter().map(String::as_str) { let value=evaluate::value(l,property,self.time()).unwrap();let mut expression_fields=Vec::<(egui::Id,String)>::new();let toggle_scale=std::cell::Cell::new(false);ui.push_id(property,|ui|{ui.horizontal(|ui|{
                            fixed_timeline_column(ui,label_width,PROPERTY_ROW_HEIGHT,|ui|{
                                let title=match property {"position"=>"Position","positionX"=>"Position X","positionY"=>"Position Y","scaleX"=>"Scale X","scaleY"=>"Scale Y","anchor"=>"Anchor Point","scale"=>"Scale","rotation"=>"Rotation","opacity"=>if is_audio(doc,l){"Volume"}else{"Opacity"},"lightIntensity"=>"Intensity","lightRed"=>"Light R","lightGreen"=>"Light G","lightBlue"=>"Light B","lightDistance"=>"Falloff","objectPositionX"=>"3D Pos X","objectPositionY"=>"3D Pos Y","objectPositionZ"=>"3D Pos Z","objectRotationX"=>"3D Rot X","objectRotationY"=>"3D Rot Y","objectRotationZ"=>"3D Rot Z","objectScaleX"=>"3D Scale X","objectScaleY"=>"3D Scale Y","objectScaleZ"=>"3D Scale Z","pathTrimStart"=>"Trim Start","pathTrimEnd"=>"Trim End","pathTrimOffset"=>"Trim Offset","pathTaperStartLength"=>"Start Taper Length","pathTaperEndLength"=>"End Taper Length","pathStartTipWidth"=>"Start Tip Width","pathEndTipWidth"=>"End Tip Width",other=>other.rsplit('/').next().unwrap_or(other)};
                                let mut select_keys=false;
                                let (value,changed)=icons::property_columns(
                                    ui,
                                    PROPERTY_ANIMATION_GUTTER,
                                    |ui| self.transform_key_controls(ui,l,property),
                                    |ui,width| {
                                        if ui.add_sized([width,20.],egui::Button::new("").left_text(title).truncate().frame(false)).on_hover_text("Select all keyframes for this property").clicked(){
                                            select_keys=true;
                                        }
                                    },
                                    |ui| {
                                let mut value=value.clone();let mut changed=false;
                                let is_scale = matches!(property, "scale" | "scaleX" | "scaleY") || property.starts_with("objectScale");
                                if let Some(x)=value.as_f64(){let percent_property=property=="opacity" || property=="scaleX" || property=="scaleY" || property.starts_with("objectScale");let mut x=x*if percent_property{100.}else{1.};let range=if let Some((_,p))=aetherflow_headless::modifiers::address(property){let spec=aetherflow_headless::modifiers::PARAMETERS.iter().find(|s|s.0==p).unwrap();spec.3..=spec.4}else if let Some(i)=aetherflow_headless::scene_lights::property(property){aetherflow_headless::scene_lights::bounds(i)}else if property=="opacity"{0.0..=100.0}else if let Some((lo,hi))=aetherflow_headless::document::path_track_bounds(property){lo..=hi}else if percent_property{0.0001..=100000.}else{-1e6..=1e6};let mut field=icons::Number::new(&mut x).range(range).suffix(if percent_property{"%"}else if property=="rotation"{"°"}else{""}).speed(if percent_property{1.}else if property.starts_with("light"){0.01}else{1.});if aetherflow_headless::expressions::PROPERTIES.contains(&property){field=field.expression(l.expressions.get(property).map(|e|e.source.as_str()));}let response=ui.add(field);changed=response.changed();if aetherflow_headless::expressions::PROPERTIES.contains(&property){expression_fields.push((response.id,property.to_owned()));}value=serde_json::json!(x/if percent_property{100.}else{1.});}
                                else{let mut p:[f64;2]=serde_json::from_value(value.clone()).unwrap();let width=icons::property_field_width(ui.available_width() - if is_scale { 27. } else { 0. },2);for (axis,prefix) in ["X ","Y "].into_iter().enumerate(){let percent_property=property=="scale";let mut display=p[axis]*if percent_property{100.}else{1.};let mut field=icons::Number::new(&mut display).prefix(prefix).suffix(if percent_property{"%"}else{""}).range(if percent_property{0.0001..=100000.}else{-1e9..=1e9}).speed(1.);let channel=match (property,axis){("position",0)=>Some("positionX"),("position",1)=>Some("positionY"),("scale",0)=>Some("scaleX"),("scale",1)=>Some("scaleY"),_=>None};if let Some(channel)=channel{field=field.expression(l.expressions.get(channel).map(|e|e.source.as_str()));}let response=ui.add_sized([width,20.],field);if response.changed(){changed=true;if percent_property {edit_scale(&mut p,axis,display/100.,!l.scale_unlinked,0.000001,1000.);}else{p[axis]=display;}}
                                if let Some(channel)=channel{expression_fields.push((response.id,channel.to_owned()));}}value=serde_json::json!(p);}
                                if is_scale { toggle_scale.set(scale_link_button(ui,l)); }
                                (value,changed)
                                    },
                                );
                                if select_keys{
                                    self.select_property_keys(id,property,ctx.input(|i|i.modifiers.shift||i.modifiers.command));
                                }
                                if toggle_scale.get(){
                                    self.apply(vec![Command::ScaleLink { layer: id.clone(), linked: l.scale_unlinked }]);
                                }
                                if changed {
                                    self.apply(timeline_property_edit(l,property,value,self.time()));
                                }
                            });
                            let r=Rect::from_min_max(egui::pos2(ruler.left(),ui.cursor().top()),egui::pos2(ruler.right(),ui.cursor().top()+22.));let response=ui.allocate_rect(r,egui::Sense::click());ui.painter().rect_filled(r,1.,Color32::from_rgb(23,25,32));
                            for tick in 0..=8{let x=r.left()+r.width()*tick as f32/8.;ui.painter().line_segment([egui::pos2(x,r.top()),egui::pos2(x,r.bottom())],egui::Stroke::new(1.,Color32::from_gray(40)));}
                            let x=r.left()+r.width()*(self.frame as f64-view_start) as f32/view_span as f32;ui.painter().with_clip_rect(r.intersect(ui.clip_rect())).line_segment([egui::pos2(x,r.top()),egui::pos2(x,r.bottom())],egui::Stroke::new(1.5,Color32::from_rgb(237,162,105)));
                            if response.clicked() && !ui.input(|i|i.modifiers.shift) && self.authoring.key_marquee.is_none(){if let Some(p)=response.interact_pointer_pos(){self.frame=(view_start as f32+((p.x-r.left())/r.width())*view_span as f32).round().clamp(0.,(frames-1)as f32)as i64;self.playing=false;}}
                            if let Some(track)=l.tracks.iter().find(|t|t.property==property){for key in &track.keys{let original=key.time.seconds()*c.fps.seconds();if original<0. || original>frames as f64 {continue;}let shown=self.key_drag.as_ref().filter(|_|self.selected_key(id,property,key.time)).map_or(original,|d|original+d.frame as f64-d.original);if (shown<view_start || shown>view_start+view_span) && self.key_drag.is_none() {continue;}let center=egui::pos2((r.left()+r.width()*(shown-view_start) as f32/view_span as f32).clamp(r.left()+7.,r.right()-7.),r.center().y);let kr=Rect::from_center_size(center,Vec2::splat(14.));if !self.authoring.graph && r.intersect(ui.clip_rect()).contains(center){key_hits.push((key_selection::key_id(id,property,key.time),kr.intersect(ui.clip_rect())));}let response=ui.put(kr,egui::Button::new("").sense(egui::Sense::click_and_drag()));response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,format!("{property} key {original}")));ui.painter().add(egui::Shape::convex_polygon(vec![center+egui::vec2(0.,-5.),center+egui::vec2(5.,0.),center+egui::vec2(0.,5.),center+egui::vec2(-5.,0.)],if self.selected_key(id,property,key.time){Color32::WHITE}else{color},egui::Stroke::NONE));
                                if response.double_clicked(){self.open_key(l,track,key);}
                                if response.clicked(){self.frame=(original.round()as i64).clamp(0,frames-1);self.playing=false;}
                                for event in &events {match event {
                                    egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:true,..} if !self.authoring.graph && kr.contains(*pos)&&ui.clip_rect().contains(*pos)&&ctx.layer_id_at(*pos)==Some(ui.layer_id())=>{self.select_key(id,property,key.time,ctx.input(|i|i.modifiers));self.playing=false;self.key_drag=Some(KeyDrag{layer:id.clone(),target:key_selection::TrackTarget::Layer,revision:self.session.revision(),track:track.clone(),key_time:key.time,original,origin_x:pos.x,frame:original.round()as i64});},
                                    egui::Event::PointerMoved(pos)=>{if let Some(d)=self.key_drag.as_mut().filter(|d|d.layer==*id&&d.track.property==property&&d.key_time==key.time){d.frame=(d.original+(pos.x-d.origin_x)as f64/r.width()as f64*view_span).round().clamp(0.,(frames-1)as f64)as i64;}},
                                    egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:false,..} if self.key_drag.as_ref().is_some_and(|d|d.layer==*id&&d.track.property==property&&d.key_time==key.time)=>{
                                        let drag=self.key_drag.take().unwrap();let next=(drag.original+(pos.x-drag.origin_x)as f64/r.width()as f64*view_span).round().clamp(0.,(frames-1)as f64)as i64;
                                        if next!=drag.original.round()as i64 {self.shift_selected_keys(next-drag.original.round()as i64,None);}

                                    },_=>()
                                }}
                            }}
                        });
                        for (field_id,expression_property) in expression_fields.drain(..) {
                            self.apply_inline_expression_submission(ui,field_id,l,&expression_property);
                        }
                        ui.allocate_ui_with_layout(egui::vec2(label_width, 0.), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_max_width(label_width); if aetherflow_headless::modifiers::address(property).is_none(){self.inline_expressions(ui,l,property);}
                        });
                        });}
                        });
                        }
                        if filter.is_empty() && !is_audio(doc,l) {
                            ui.push_id((id,"timeline-modifiers"),|ui| {
                                ui.allocate_ui_with_layout(egui::vec2(label_width,0.),egui::Layout::top_down(egui::Align::Min),|ui| {
                                    ui.set_max_width(label_width);
                                    let clip=ui.clip_rect();
                                    ui.set_clip_rect(clip.intersect(Rect::from_min_max(ui.cursor().min,egui::pos2(ui.cursor().left()+label_width,clip.bottom()))));
                                    self.modifier_controls(ui,l);
                                });
                            });
                        }
                        if !is_audio(doc,l) && (matches!(filter.as_str(), "" | "effects")
                            || (keyed_only && l.effects.iter().any(|effect| !effect.animation.is_empty()))
                            || revealed_layer.as_ref().is_some_and(|layer_id| layer_id == id))
                        {egui::CollapsingHeader::new(format!("Effects ({})",l.effects.len())).id_salt((id,"effects")).open((keyed_only || filter == "effects" || revealed_layer.as_ref().is_some_and(|layer_id| layer_id == id)).then_some(true)).show_unindented(ui,|ui|{
                            ui.push_id((id,"inline-effects"),|ui| {
                                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(),0.),egui::Layout::top_down(egui::Align::Min),|ui| {self.layer_effect_controls_timeline(ui,l,id,ruler,label_width,view_start,view_span,frames,doc,ctx,&events,&mut key_hits);});
                            });
                        });}
                        if !is_audio(doc,l) && !l.masks.is_empty()
                            && (matches!(filter.as_str(), "" | "masks" | "feather")
                                || (keyed_only && l.tracks.iter().any(|track| aetherflow_headless::mask_animation::address(&track.property).is_some()))) {
                            let mut masks = l.masks.clone();
                            let expected_masks = masks.clone();
                            let mut masks_changed = false;
                            let mut mask_reorder = None;
                            let mut mask_action = None;
                            let mut mask_rename_action = None;
                            let mut mask_property_edit = None;
                            let mut mask_key_toggle = None;
                            let mut mask_path_edit = None;
                            let mask_session = self.session.snapshot().session_id;
                            let mask_revision = self.session.revision();
                            let mask_count = masks.len();
                            let reveal_masks = !filter.is_empty();
                            let mask_group = egui::CollapsingHeader::new(format!("Masks · {}", masks.len()))
                                .id_salt((id,"timeline-masks"))
                                .open(reveal_masks.then_some(true))
                                .show_unindented(ui,|ui| {
                                    for (mask_index, mask) in masks.iter_mut().enumerate() {
                                        let selected = self.pen.target.as_ref().is_some_and(|(layer, index)| layer == id && *index == Some(mask_index));
                                        let mask_identity = mask.id.clone().unwrap_or_else(|| format!("legacy-index-{mask_index}"));
                                        let mask_row_id = ui.make_persistent_id(("timeline-mask-module",id,mask_identity));
                                        let has_key = |leaf: &str| mask.id.as_deref().is_some_and(|mask_id| {
                                            l.tracks.iter().any(|track| aetherflow_headless::mask_animation::address(&track.property) == Some((mask_id, leaf)))
                                        });
                                        let visible = ["opacity","feather","expansion","path"].map(|leaf| {
                                            if keyed_only { has_key(leaf) } else { filter != "feather" || leaf == "feather" }
                                        });
                                        if !visible.into_iter().any(|show| show) { continue; }
                                        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(),mask_row_id,false);
                                        if keyed_only || filter == "feather" { state.set_open(true); }
                                        let row = state.show_header(ui,|ui| {
                                                let editing = self.ux.mask_rename.as_ref().is_some_and(|draft| draft.layer_id == *id && draft.index == mask_index && draft.mask_id == mask.id);
                                                let label = if editing {
                                                    let draft = self.ux.mask_rename.as_mut().unwrap();
                                                    let response = ui.add(egui::TextEdit::singleline(&mut draft.name).desired_width(110.));
                                                    if draft.focus { response.request_focus(); draft.focus = false; }
                                                    if response.lost_focus() || ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                                                        mask_rename_action = Some(draft.clone());
                                                    }
                                                    ui.label(format!("{} · {}",aetherflow_headless::mask_animation::display_name(mask,mask_index),mask.shape.kind))
                                                } else {
                                                    let response = ui.selectable_label(selected,format!("{} · {}",aetherflow_headless::mask_animation::display_name(mask,mask_index),mask.shape.kind));
                                                    if response.double_clicked() {
                                                        self.ux.mask_rename = Some(ux::MaskRenameDraft {
                                                            layer_id: id.clone(),
                                                            index: mask_index,
                                                            name: aetherflow_headless::mask_animation::display_name(mask,mask_index),
                                                            focus: true,
                                                            session_id: mask_session,
                                                            revision: mask_revision,
                                                            mask_id: mask.id.clone(),
                                                            expected_mask: mask.clone(),
                                                        });
                                                    }
                                                    response
                                                };
                                                if icons::button(
                                                    ui,
                                                    if mask.enabled { icons::Icon::Eye } else { icons::Icon::EyeOff },
                                                    mask.enabled,
                                                    if mask.enabled { "Disable mask" } else { "Enable mask" },
                                                ).clicked() {
                                                    mask.enabled = !mask.enabled;
                                                    masks_changed = true;
                                                }
                                                if ui.add_enabled(mask_index > 0 && !l.scene_3d,egui::Button::new("↑")).on_hover_text("Move mask up").clicked() {
                                                    mask_reorder = Some((mask_index,mask_index-1));
                                                }
                                                if ui.add_enabled(mask_index+1 < mask_count && !l.scene_3d,egui::Button::new("↓")).on_hover_text("Move mask down").clicked() {
                                                    mask_reorder = Some((mask_index,mask_index+1));
                                                }
                                                label
                                            })
                                            .body_unindented(|ui| {
                                                let sampled_masks = match aetherflow_headless::mask_animation::evaluated_masks(l,self.time()) {
                                                    Ok(masks) => masks,
                                                    Err(error) => { self.status = error.to_string(); l.masks.clone() }
                                                };
                                                let (sampled_opacity, sampled_feather, sampled_expansion) =
                                                    sampled_masks
                                                        .get(mask_index)
                                                        .map(|sampled| {
                                                            (sampled.opacity, sampled.feather, sampled.expansion)
                                                        })
                                                        .unwrap_or((mask.opacity, mask.feather, mask.expansion));
                                                let mut timeline = EffectTimelineState {
                                                    layer_id: id,
                                                    ruler,
                                                    label_width,
                                                    view_start,
                                                    view_span,
                                                    frames,
                                                    time: self.time(),
                                                    document: doc,
                                                    session_id: mask_session,
                                                    revision: mask_revision,
                                                    ctx,
                                                    events: &events,
                                                    key_hits: &mut key_hits,
                                                };
                                                ui.horizontal(|ui| {
                                                    masks_changed |= ui.checkbox(&mut mask.inverted,"Invert").changed();
                                                    egui::ComboBox::from_id_salt(("timeline-mask-mode",id,mask_index))
                                                        .selected_text(&mask.mode)
                                                        .width(82.)
                                                        .show_ui(ui,|ui| {
                                                            for mode in ["add","subtract","intersect","difference","lighten","darken"] {
                                                                masks_changed |= ui.selectable_value(&mut mask.mode,mode.into(),mode).changed();
                                                            }
                                                        });
                                                    if ui.small_button(if selected {"Editing"} else {"Edit path"}).clicked() {
                                                        self.select_layer(id);
                                                        self.edit_pen_path(l,Some(mask_index));
                                                    }
                                                    if ui.small_button("×").on_hover_text("Remove mask").clicked() {
                                                        mask_action = Some((mask_index, false));
                                                    }
                                                });
                                                for (show, (leaf, label, value)) in visible.into_iter().zip([
                                                    ("opacity", "Opacity", sampled_opacity),
                                                    ("feather", "Feather", sampled_feather),
                                                    ("expansion", "Expansion", sampled_expansion),
                                                    ("path", "Mask Path", 0.0),
                                                ]) {
                                                    if show {self.mask_timeline_property_row(ui,l,id,mask_index,mask,leaf,label,value,&mut timeline,&mut mask_property_edit,&mut mask_key_toggle,&mut mask_path_edit);}
                                                }
                                            });
                                        row.1.inner.clone().context_menu(|ui| {
                                            if ui.add_enabled(!l.scene_3d && mask_count < 32, egui::Button::new("Duplicate mask")).clicked() {
                                                mask_action = Some((mask_index, true));
                                                ui.close();
                                            }
                                            if ui.add_enabled(!l.scene_3d, egui::Button::new("Remove mask")).clicked() {
                                                mask_action = Some((mask_index, false));
                                                ui.close();
                                            }
                                        });
                                        if row.1.inner.clicked() && self.select_pen_path(l, Some(mask_index)) {
                                            self.select_layer(id);
                                        }
                                    }
                                });
                            if reveal_masks && !mask_reveal_scrolled {
                                let mask_rect = mask_group.body_response.as_ref()
                                    .map_or(mask_group.header_response.rect, |body| mask_group.header_response.rect.union(body.rect));
                                ui.scroll_to_rect(mask_rect, Some(egui::Align::Center));
                                mask_reveal_scrolled = true;
                            }
                            if let Some((index, duplicate)) = mask_action {
                                if masks != expected_masks {
                                    self.status = "Mask action cancelled because mask controls changed in the same frame".into();
                                } else {
                                    self.edit_mask_stack(id,&expected_masks,index,duplicate,mask_session,mask_revision);
                                }
                            } else if let Some((from,to)) = mask_reorder {
                                self.reorder_mask_stack(id,masks,from,to,mask_revision);
                            } else if let Some(draft) = mask_rename_action {
                                self.rename_mask(draft);
                                self.ux.mask_rename = None;
                            } else if let Some((index,leaf,value)) = mask_property_edit {
                                let snapshot = self.session.snapshot();
                                let current = snapshot.document.composition().layers.iter()
                                    .find(|layer| layer.id == *id)
                                    .and_then(|layer| layer.masks.get(index));
                                if masks != expected_masks
                                    || snapshot.session_id != mask_session
                                    || snapshot.revision != mask_revision
                                    || current != expected_masks.get(index)
                                {
                                    self.status = "Mask property edit cancelled because its target changed".into();
                                } else {
                                    self.edit_mask_property(id,index,&leaf,value);
                                }
                            } else if let Some((index,leaf)) = mask_key_toggle {
                                let snapshot = self.session.snapshot();
                                let current = snapshot.document.composition().layers.iter()
                                    .find(|layer| layer.id == *id)
                                    .and_then(|layer| layer.masks.get(index));
                                if masks != expected_masks
                                    || snapshot.session_id != mask_session
                                    || snapshot.revision != mask_revision
                                    || current != expected_masks.get(index)
                                {
                                    self.status = "Mask key edit cancelled because its target changed".into();
                                } else {
                                    self.toggle_mask_property_key(id,index,&leaf);
                                }
                            } else if let Some(index) = mask_path_edit {
                                if masks != expected_masks {
                                    self.status = "Mask path edit cancelled because its controls changed".into();
                                } else {
                                    self.select_layer(id);
                                    self.edit_pen_path(l,Some(index));
                                }
                            } else if masks_changed && self.flush_fields() {
                                let mut next = self.session.snapshot().document;
                                if let Some(layer) = next.composition_mut().layers.iter_mut().find(|layer| layer.id == *id) {
                                    layer.masks = masks;
                                    self.replace_project(next);
                                }
                            }
                        }
                    }
                    });
                    let r=card.response.rect;
                    layer_cards.push(r);
                    ui.painter().hline(r.x_range(), r.bottom(), egui::Stroke::new(1.,Color32::from_rgb(48,55,67)));
                    ui.add_space(0.);
                });}
                if let Some(drag)=&self.layer_drag {
                    if drag.position.distance(drag.origin)>4. {
                        let headers:Vec<_>=zones.chunks_exact(2).map(|z|z[0].1).collect();
                        if let Some(last)=headers.last(){let y=headers.iter().find(|r|drag.position.y<r.center().y).map_or(last.bottom()+4.,|r|r.top()-4.);ui.painter().line_segment([egui::pos2(ui.clip_rect().left(),y),egui::pos2(ui.clip_rect().right(),y)],egui::Stroke::new(2.,Color32::from_rgb(112,140,160)));}
                    }
                }
            });
            self.time_view.vertical_offset=layer_scroll.state.offset.y;
        });
        ctx.data_mut(|data| {
            data.remove::<(String, EffectRevealIdentity, String)>(egui::Id::new(
                "effect-reveal-scroll-target",
            ));
        });
        self.timeline_markers(ui, doc, None, ruler);
        if self.marker_state.busy || self.marker_state.drag.is_some() {
            events.clear();
        }
        // Empty timeline space is a selection target, independent of the playhead.
        for event in &events {
            if let egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers,
                ..
            } = event
            {
                if drag_clip.contains(*pos)
                    && !layer_cards.iter().any(|r| r.contains(*pos))
                    && (!self.authoring.graph || pos.x < ruler.left())
                    && ctx.layer_id_at(*pos) == Some(ui.layer_id())
                    && !modifiers.shift
                    && !modifiers.command
                    && !modifiers.ctrl
                    && !modifiers.alt
                {
                    self.deselect_layers();
                }
            }
        }
        if self.authoring.graph {
            let rect = Rect::from_min_max(
                egui::pos2(ruler.left(), ruler.bottom() + 4.),
                egui::pos2(ruler.right(), drag_clip.bottom()),
            );
            let mut graph = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("graph_canvas")
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            graph.set_clip_rect(rect.intersect(ui.clip_rect()));
            self.graph_editor(&mut graph, doc);
        }
        let selection_snapshot = self.session.snapshot();
        if self.dialog_open()
            || self.authoring.graph
            || ctx.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused)
            || self.layer_marquee.as_ref().is_some_and(|m| {
                m.session != selection_snapshot.session_id
                    || m.revision != selection_snapshot.revision
            })
        {
            self.layer_marquee = None;
        }
        let mut layer_marquee_busy = self.layer_marquee.is_some();
        for event in &events {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                    ..
                } if !self.authoring.graph
                    && !self.dialog_open()
                    && drag_clip.contains(*pos)
                    && pos.x >= ruler.left()
                    && ctx.layer_id_at(*pos) == Some(ui.layer_id())
                    && !bars
                        .iter()
                        .any(|(_, _, clip, _, _)| clip.expand(2.).contains(*pos))
                    && (!layer_cards.iter().any(|r| r.contains(*pos))
                        || bars.iter().any(|(_, track, _, _, _)| track.contains(*pos)))
                    && self.flush_fields() =>
                {
                    self.layer_marquee = Some(LayerMarquee {
                        origin: *pos,
                        current: *pos,
                        base: if modifiers.shift {
                            self.selected_ids()
                        } else {
                            Default::default()
                        },
                        session: self.session.snapshot().session_id,
                        revision: self.session.revision(),
                    });
                    layer_marquee_busy = true;
                    self.playing = false;
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(m) = &mut self.layer_marquee {
                        m.current = *pos;
                    }
                }
                _ => (),
            }
        }
        if let Some(m) = &self.layer_marquee {
            let rect = Rect::from_two_pos(m.origin, m.current);
            let mut ids = m.base.clone();
            if m.origin.distance(m.current) > 3. {
                for (id, track, clip, _, _) in &bars {
                    if rect.intersects(clip.intersect(*track).intersect(drag_clip)) {
                        ids.insert(id.clone());
                    }
                }
            }
            self.ux.selected = ids.clone();
            self.selected = ids.iter().next().cloned().unwrap_or_default();
            self.fields_for = None;
            self.authoring.selected_keys.clear();
            ui.painter().with_clip_rect(drag_clip).rect_stroke(
                rect,
                0.,
                egui::Stroke::new(1., Color32::LIGHT_BLUE),
                egui::StrokeKind::Inside,
            );
            if events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        ..
                    }
                )
            }) {
                self.layer_marquee = None;
            }
            ctx.request_repaint();
        }
        let bar_press = ctx.input(|i| i.pointer.press_origin()).is_some_and(|p| {
            bars.iter()
                .any(|(_, _, clip, _, _)| clip.expand(2.).contains(p))
        });
        let marquee_busy = if !self.authoring.graph && !layer_marquee_busy && !bar_press {
            self.key_marquee(
                ui,
                Rect::from_min_max(
                    egui::pos2(ruler.left(), ruler.bottom()),
                    egui::pos2(ruler.right(), drag_clip.bottom()),
                ),
                &key_hits,
                false,
            )
        } else {
            false
        };
        let snap = self.session.snapshot();
        let timeline = Rect::from_min_max(ruler.min, egui::pos2(ruler.right(), drag_clip.bottom()));
        self.timeline_drop =
            Rect::from_min_max(egui::pos2(drag_clip.left(), timeline_top), timeline.max);
        self.ux.timeline_ruler = Some(ruler);
        self.ux.timeline_layer = Some(ui.layer_id());
        let seek = |x: f32| {
            (view_start as f32 + ((x - ruler.left()) / ruler.width()) * view_span as f32)
                .round()
                .clamp(0., (frames - 1) as f32) as i64
        };
        for event in &events {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if !marquee_busy
                    && !layer_marquee_busy
                    && timeline.contains(*pos)
                    && (!self.authoring.graph || ruler.contains(*pos))
                    && ctx.layer_id_at(*pos) == Some(ui.layer_id())
                    && self.key_drag.is_none()
                    && self.flush_fields() =>
                {
                    if !ctx.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl)
                        && !key_hits.iter().any(|(_, r)| r.contains(*pos))
                    {
                        self.authoring.selected_keys.clear();
                    }
                    self.playing = false;
                    if let Some((id, track, clip, first, last)) =
                        bars.iter().find(|(_, _, clip, _, _)| {
                            !self.authoring.graph && clip.expand(2.).contains(*pos)
                        })
                    {
                        self.authoring.inline_effect_focus = false;
                        self.select_with_modifiers(id, ctx.input(|i| i.modifiers));
                        let mode = if (pos.x - clip.left()).abs() < 6. {
                            -1
                        } else if (pos.x - clip.right()).abs() < 6. {
                            1
                        } else {
                            0
                        };
                        self.clip_drag = Some(ClipDrag {
                            id: id.clone(),
                            origin: pos.x,
                            current: pos.x,
                            first: *first,
                            last: *last,
                            mode,
                            session: self.session.snapshot().session_id,
                            revision: self.session.revision(),
                            composition: c.id.clone(),
                        });
                        let _ = track;
                    } else {
                        self.timeline_scrub = true;
                        self.last_timeline_scrub = Some(Instant::now());
                        self.frame = seek(pos.x);
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if self.timeline_scrub {
                        self.last_timeline_scrub = Some(Instant::now());
                        self.frame = seek(pos.x);
                    }
                    if let Some(d) = &mut self.clip_drag {
                        d.current = pos.x;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if self.timeline_scrub {
                        self.last_timeline_scrub = Some(Instant::now());
                        self.frame = seek(pos.x);
                        self.timeline_scrub = false;
                    }
                    if let Some(d) = self.clip_drag.take() {
                        if d.session == self.session.snapshot().session_id
                            && d.revision == self.session.revision()
                            && d.composition == c.id
                            && (pos.x - d.origin).abs() > 3.
                        {
                            let (a, b, delta) = clip_candidate(
                                &d,
                                pos.x,
                                ruler.width() * frames as f32 / view_span as f32,
                                frames,
                            );
                            match editor::set_clip(
                                &self.session.snapshot().document,
                                &d.id,
                                a,
                                b,
                                delta,
                            ) {
                                Ok(command) => self.apply(vec![command]),
                                Err(e) => self.status = e.to_string(),
                            }
                        }
                    }
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => {
                    self.timeline_scrub = false;
                    self.clip_drag = None;
                    self.project_drag = None;
                }
                _ => (),
            }
        }
        let playhead = ruler.left()
            + ruler.width() * (self.frame as f64 - view_start) as f32 / view_span as f32;
        let painter = ui.painter().with_clip_rect(timeline);
        painter.line_segment(
            [
                egui::pos2(playhead, ruler.top()),
                egui::pos2(playhead, drag_clip.bottom()),
            ],
            egui::Stroke::new(1.5, Color32::from_rgb(245, 180, 113)),
        );
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(playhead - 5., ruler.top()),
                egui::pos2(playhead + 5., ruler.top()),
                egui::pos2(playhead, ruler.bottom()),
            ],
            Color32::from_rgb(245, 180, 113),
            egui::Stroke::NONE,
        ));
        if self.timeline_scrub || self.clip_drag.is_some() {
            ctx.request_repaint();
        }
        for event in events {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if drag_clip.contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id()) => {
                    if let Some((id, _, _)) = zones.iter().find(|(_, _, hit)| hit.contains(pos)) {
                        self.layer_drag = Some(LayerDrag {
                            id: id.clone(),
                            origin: pos,
                            position: pos,
                            revision: snap.revision,
                            session: snap.session_id,
                            composition: c.id.clone(),
                        });
                        self.playing = false;
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(d) = &mut self.layer_drag {
                        d.position = pos;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if let Some(d) = self.layer_drag.take() {
                        if pos.distance(d.origin) > 4.
                            && drag_clip.contains(pos)
                            && d.session == snap.session_id
                            && d.revision == snap.revision
                            && d.composition == c.id
                        {
                            let headers: Vec<_> = zones.chunks_exact(2).map(|z| z[0].1).collect();
                            let gap = headers
                                .iter()
                                .position(|r| pos.y < r.center().y)
                                .unwrap_or(headers.len());
                            self.drop_selected_layers(doc, &d.id, gap);
                        }
                    }
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => self.layer_drag = None,
                _ => (),
            }
        }
    }
    pub(super) fn sync_audio(&mut self) {
        if !self.playing {
            self.audio = None;
            self.audio_key = None;
            return;
        }
        let doc = self.session.document();
        let frames = editor::timeline_frames(doc).unwrap();
        let cycle = (self.play_frame
            + (self.play_start.elapsed().as_secs_f64() * doc.composition().fps.seconds()) as i64)
            / frames;
        let key = (
            self.session.session_id(),
            self.session.revision(),
            self.play_start,
            cycle,
        );
        if self.audio_key == Some(key) {
            return;
        }
        self.audio = None;
        self.audio_key = Some(key);
        if !doc
            .assets
            .iter()
            .any(|a| a.kind == "audio" || a.kind == "video")
        {
            return;
        }
        let Some(helper) = movie::helper() else {
            return;
        };
        let path = std::env::temp_dir().join(format!(
            "aetherflow-audio-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        if let Ok(bytes) = doc.serialize() {
            if std::fs::write(&path, bytes).is_ok() {
                match std::process::Command::new(helper)
                    .arg("play")
                    .arg(&path)
                    .arg(self.time().seconds().to_string())
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                {
                    Ok(child) => self.audio = Some(AudioPlayback { child, file: path }),
                    Err(e) => {
                        let _ = std::fs::remove_file(path);
                        self.status = e.to_string();
                    }
                }
            }
        }
    }
}

fn fixed_timeline_column<R>(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    body(&mut child)
}

impl Studio {
    pub(super) fn set_layers_3d(&mut self, enabled: bool) {
        let doc = self.session.snapshot().document;
        let ids: Vec<_> = self
            .selected_ids()
            .into_iter()
            .filter(|id| {
                doc.composition()
                    .layers
                    .iter()
                    .any(|l| l.id == *id && !is_audio(&doc, l))
            })
            .collect();
        let result =
            aetherflow_headless::scene3d::toggle(&doc, &ids, enabled).and_then(|mut next| {
                if enabled {
                    for id in &ids {
                        let is_text = next
                            .composition()
                            .layers
                            .iter()
                            .find(|l| &l.id == id)
                            .is_some_and(|l| {
                                l.extrusion.is_none()
                                    && l.source.as_ref().is_some_and(|source| {
                                        next.extensions
                                            .get(aetherflow_headless::text::EXT)
                                            .and_then(|v| v.get(source))
                                            .is_some()
                                    })
                            });
                        if is_text {
                            next = aetherflow_headless::text3d::set(
                                &next,
                                id,
                                Some(Default::default()),
                            )?;
                        }
                    }
                }
                Ok(next)
            });
        match result {
            Ok(next) => self.replace_project(next),
            Err(e) => self.status = e.to_string(),
        }
    }
    pub(super) fn new_camera(&mut self) {
        let doc = self.session.snapshot().document;
        let c = doc.composition();
        let before: Vec<_> = c.layers.iter().map(|l| l.id.clone()).collect();
        self.apply(vec![Command::CameraFromView {
            view: aetherflow_headless::editor_camera::Navigation {
                target: [c.width as f64 * 0.5, c.height as f64 * 0.5, 0.],
                distance: c.width.max(c.height) as f64 * 1.5,
                ..Default::default()
            },
        }]);
        if let Some(camera) = self
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.camera.is_some() && !before.contains(&l.id))
        {
            self.select_layer(&camera.id);
            self.expanded_layers.insert(camera.id.clone());
            if self.authoring.views.enabled {
                self.start_camera_pilot(&camera.id);
            }
        }
    }
}

fn timeline_property_edit(
    layer: &Layer,
    property: &str,
    value: serde_json::Value,
    time: Time,
) -> Vec<Command> {
    if !layer.scale_unlinked {
        if let Some(("scale", axis)) = aetherflow_headless::channels::axis(property) {
            let mut values = evaluate::transform(layer, time).unwrap().scale;
            edit_scale(
                &mut values,
                axis,
                value.as_f64().unwrap(),
                true,
                0.000001,
                1000.,
            );
            return vec![editor::property(
                layer,
                "scale",
                serde_json::json!(values),
                time,
                false,
            )];
        }
        if let Some((2, axis)) = aetherflow_headless::document::object_property(property) {
            let mut values = evaluate::object_transform(layer, time)
                .unwrap()
                .unwrap_or_default()
                .scale;
            edit_scale(
                &mut values,
                axis,
                value.as_f64().unwrap(),
                true,
                0.000001,
                1000.,
            );
            return aetherflow_headless::document::OBJECT_PROPERTIES[6..9]
                .iter()
                .zip(values)
                .map(|(property, value)| {
                    editor::property(layer, property, serde_json::json!(value), time, false)
                })
                .collect();
        }
    }
    vec![editor::property(layer, property, value, time, false)]
}

pub(super) fn timeline_properties(layer: &Layer, combined: bool) -> Vec<&'static str> {
    if layer.scene_3d {
        let mut p = aetherflow_headless::document::OBJECT_PROPERTIES.to_vec();
        if layer.light.is_some() {
            p.extend(aetherflow_headless::scene_lights::PROPERTIES);
        } else {
            p.push("opacity");
        }
        return p;
    }
    if combined {
        let mut properties = vec!["anchor", "position", "scale", "rotation", "opacity"];
        if layer.path_style.is_some() {
            properties.extend([
                "pathTrimStart",
                "pathTrimEnd",
                "pathTrimOffset",
                "pathTaperStartLength",
                "pathTaperEndLength",
                "pathStartTipWidth",
                "pathEndTipWidth",
            ]);
        }
        properties
    } else {
        let mut properties = vec![
            "anchor",
            "positionX",
            "positionY",
            "scaleX",
            "scaleY",
            "rotation",
            "opacity",
        ];
        if layer.path_style.is_some() {
            properties.extend([
                "pathTrimStart",
                "pathTrimEnd",
                "pathTrimOffset",
                "pathTaperStartLength",
                "pathTaperEndLength",
                "pathStartTipWidth",
                "pathEndTipWidth",
            ]);
        }
        properties
    }
}

impl Studio {
    pub(super) fn reorder_effect_selection(&mut self, boundary: usize) {
        let Some(layer) = self.layer() else {
            return;
        };
        let history_before = self.session.history().current;
        let mut order: Vec<_> = (0..layer.effects.len())
            .filter(|i| !self.authoring.effect_selection.contains(i))
            .collect();
        let moving: Vec<_> = (0..layer.effects.len())
            .filter(|i| self.authoring.effect_selection.contains(i))
            .collect();
        let at = boundary
            .min(layer.effects.len())
            .saturating_sub(moving.iter().filter(|i| **i < boundary).count())
            .min(order.len());
        order.splice(at..at, moving);
        if order.iter().enumerate().all(|(i, j)| i == *j) {
            return;
        }
        let mut identity_layer = layer.clone();
        let assigned_effect_ids = editor::ensure_effect_ids(&mut identity_layer);
        let previous_effects = identity_layer.effects.clone();
        let closed_before = self
            .authoring
            .effect_closed
            .get(&layer.id)
            .cloned()
            .unwrap_or_default();
        let selected = &self.authoring.effect_selection;
        let selected_before = selected.clone();
        let selected_ids = previous_effects
            .iter()
            .enumerate()
            .filter(|(index, _)| selected.contains(index))
            .filter_map(|(_, effect)| effect.id.clone())
            .collect::<BTreeSet<_>>();
        let closed_ids = previous_effects
            .iter()
            .enumerate()
            .filter(|(index, _)| closed_before.contains(index))
            .filter_map(|(_, effect)| effect.id.clone())
            .collect::<BTreeSet<_>>();
        let mut next = self.session.snapshot().document;
        let reordered_effects: Vec<_> =
            order.iter().map(|i| previous_effects[*i].clone()).collect();
        next.composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == layer.id)
            .unwrap()
            .effects = reordered_effects.clone();
        if assigned_effect_ids {
            editor::feature(&mut next, "effect-identities.v1");
        }
        self.authoring.effect_selection = order
            .iter()
            .enumerate()
            .filter(|(_, old)| selected.contains(old))
            .map(|(i, _)| i)
            .collect();
        let closed = self
            .authoring
            .effect_closed
            .remove(&layer.id)
            .unwrap_or_default();
        self.authoring.effect_closed.insert(
            layer.id.clone(),
            order
                .iter()
                .enumerate()
                .filter(|(_, old)| closed.contains(old))
                .map(|(i, _)| i)
                .collect(),
        );
        self.authoring
            .effect_closed_ids
            .insert(layer.id.clone(), closed_ids);
        self.authoring
            .effect_selection_ids
            .insert(layer.id.clone(), selected_ids);
        self.authoring
            .effect_order
            .insert(layer.id.clone(), reordered_effects.clone());
        let closed_after = self
            .authoring
            .effect_closed
            .get(&layer.id)
            .cloned()
            .unwrap_or_default();
        self.replace_project(next);
        let history_after = self.session.history().current;
        self.remember_effect_module_snapshot(
            &layer.id,
            history_before,
            &layer.effects,
            closed_before,
            selected_before,
        );
        self.remember_effect_module_snapshot(
            &layer.id,
            history_after,
            &reordered_effects,
            closed_after,
            self.authoring.effect_selection.clone(),
        );
        self.authoring
            .effect_module_cursor
            .insert(layer.id.clone(), history_after);
    }
    pub(super) fn delete_selected_effects(&mut self) {
        let Some(layer) = self.layer() else {
            return;
        };
        let deleted = self
            .authoring
            .effect_selection
            .iter()
            .copied()
            .filter(|index| *index < layer.effects.len())
            .collect::<BTreeSet<_>>();
        if deleted.is_empty() {
            return;
        }
        let history_before = self.session.history().current;
        let effects_before = layer.effects.clone();
        let closed_before = self
            .authoring
            .effect_closed
            .get(&layer.id)
            .cloned()
            .unwrap_or_default();
        let selected_before = deleted.clone();
        let mut next = self.session.snapshot().document;
        let mut identity_layer = layer.clone();
        editor::ensure_effect_ids(&mut identity_layer);
        self.capture_effect_identity_ui_state(&layer.id, &identity_layer.effects);
        self.authoring.effect_selection = deleted.clone();
        let closed_ids = self
            .authoring
            .effect_closed_ids
            .get(&layer.id)
            .cloned()
            .unwrap_or_default();
        let remaining_effects: Vec<aetherflow_headless::document::Effect> = identity_layer
            .effects
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !deleted.contains(i))
            .map(|(_, e)| e)
            .collect();
        let remaining_ids = remaining_effects
            .iter()
            .filter_map(|effect| effect.id.clone())
            .collect::<BTreeSet<_>>();
        let closed_after = remaining_effects
            .iter()
            .enumerate()
            .filter(|(_, effect)| effect.id.as_ref().is_some_and(|id| closed_ids.contains(id)))
            .map(|(index, _)| index)
            .collect::<BTreeSet<_>>();
        let identity_feature_required = !remaining_effects.is_empty();
        next.composition_mut()
            .layers
            .iter_mut()
            .find(|candidate| candidate.id == layer.id)
            .unwrap()
            .effects = remaining_effects.clone();
        if identity_feature_required {
            editor::feature(&mut next, "effect-identities.v1");
        }
        self.authoring.effect_selection.clear();
        self.authoring.effect_selection_ids.remove(&layer.id);
        self.authoring
            .effect_closed
            .insert(layer.id.clone(), closed_after.clone());
        if let Some(closed_ids) = self.authoring.effect_closed_ids.get_mut(&layer.id) {
            closed_ids.retain(|id| remaining_ids.contains(id));
        }
        self.replace_project(next);
        let history_after = self.session.history().current;
        self.remember_effect_module_snapshot(
            &layer.id,
            history_before,
            &effects_before,
            closed_before,
            selected_before,
        );
        self.remember_effect_module_snapshot(
            &layer.id,
            history_after,
            &remaining_effects,
            closed_after,
            BTreeSet::new(),
        );
        self.authoring
            .effect_module_cursor
            .insert(layer.id.clone(), history_after);
    }
    #[cfg(test)]
    fn move_selected_effects(&mut self, down: bool) {
        let Some(layer) = self.layer() else {
            return;
        };
        let mut next = self.session.snapshot().document;
        let l = next
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == layer.id)
            .unwrap();
        let selected = &mut self.authoring.effect_selection;
        let mut order: Vec<_> = (0..l.effects.len()).collect();
        if down {
            order.reverse();
        }
        let mut changed = false;
        for i in order {
            let j = if down { i + 1 } else { i.saturating_sub(1) };
            if j != i && j < l.effects.len() && selected.contains(&i) && !selected.contains(&j) {
                l.effects.swap(i, j);
                selected.remove(&i);
                selected.insert(j);
                changed = true;
            }
        }
        if changed {
            self.replace_project(next);
        }
    }
}

fn effect_number_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    icons::property_row(ui, label, body)
}

fn effect_row_identity(
    ui: &egui::Ui,
    effect: &aetherflow_headless::document::Effect,
) -> Option<(String, EffectRevealIdentity)> {
    let (layer_id, index, revision) = ui.ctx().data(|data| {
        data.get_temp::<(String, usize, u64)>(egui::Id::new("effect-reveal-current-owner"))
    })?;
    let identity = match &effect.id {
        Some(id) => EffectRevealIdentity::Id(id.clone()),
        None => EffectRevealIdentity::Legacy { index, revision },
    };
    Some((layer_id, identity))
}

fn scroll_to_revealed_effect_row(
    ui: &egui::Ui,
    effect: &aetherflow_headless::document::Effect,
    property: &str,
    rect: Rect,
) {
    let id = egui::Id::new("effect-reveal-scroll-target");
    let Some((layer, target, target_property)) = ui
        .ctx()
        .data(|data| data.get_temp::<(String, EffectRevealIdentity, String)>(id))
    else {
        return;
    };
    if target_property == property && effect_row_identity(ui, effect) == Some((layer, target)) {
        ui.scroll_to_rect(rect, Some(egui::Align::Center));
        ui.ctx()
            .data_mut(|data| data.remove::<(String, EffectRevealIdentity, String)>(id));
    }
}

pub(super) type EffectLaneDraw<'a> =
    &'a mut dyn FnMut(&mut egui::Ui, &mut aetherflow_headless::document::Effect, &str);

pub(super) fn effect_number_row_with_lane<R>(
    ui: &mut egui::Ui,
    label: &str,
    effect: &mut aetherflow_headless::document::Effect,
    property: &str,
    timeline_width: Option<f32>,
    lane: &mut Option<EffectLaneDraw<'_>>,
    body: impl FnOnce(&mut egui::Ui, &mut aetherflow_headless::document::Effect) -> R,
) -> R {
    effect_number_row_with_lane_leading(
        ui,
        (label, property),
        effect,
        timeline_width,
        lane,
        |_, _| {},
        body,
    )
}

pub(super) fn effect_number_row_with_lane_leading<R>(
    ui: &mut egui::Ui,
    label_property: (&str, &str),
    effect: &mut aetherflow_headless::document::Effect,
    timeline_width: Option<f32>,
    lane: &mut Option<EffectLaneDraw<'_>>,
    leading: impl FnOnce(&mut egui::Ui, &mut aetherflow_headless::document::Effect),
    body: impl FnOnce(&mut egui::Ui, &mut aetherflow_headless::document::Effect) -> R,
) -> R {
    let (label, property) = label_property;
    let Some(timeline_width) = timeline_width.filter(|_| lane.is_some()) else {
        let identity = effect_row_identity(ui, effect);
        let effect = std::cell::RefCell::new(effect);
        return icons::property_columns(
            ui,
            PROPERTY_ANIMATION_GUTTER,
            |ui| leading(ui, &mut effect.borrow_mut()),
            |ui, width| {
                let widget = egui::Label::new(label)
                    .truncate()
                    .halign(egui::Align::LEFT)
                    .sense(if identity.is_some() {
                        egui::Sense::click()
                    } else {
                        egui::Sense::hover()
                    });
                let response = ui.add_sized([width, PROPERTY_ROW_HEIGHT], widget);
                if let Some((_, identity)) = identity {
                    effect_reveal_label(
                        ui,
                        response
                            .on_hover_text(format!("{label} — double-click to reveal in Timeline")),
                        identity,
                        property,
                    );
                } else {
                    response.on_hover_text(label);
                }
            },
            |ui| body(ui, &mut effect.borrow_mut()),
        );
    };
    if ui.available_width() < 260. {
        let row_top = ui.cursor().top();
        let result = {
            let effect = std::cell::RefCell::new(&mut *effect);
            compact_transform_row_with_leading(
                ui,
                label,
                |ui| leading(ui, &mut effect.borrow_mut()),
                |ui| body(ui, &mut effect.borrow_mut()),
            )
        };
        if let Some(draw_lane) = lane.as_mut() {
            draw_lane(ui, effect, property);
        }
        let row = Rect::from_min_max(
            egui::pos2(ui.min_rect().left(), row_top),
            egui::pos2(ui.min_rect().right(), ui.cursor().top()),
        );
        scroll_to_revealed_effect_row(ui, effect, property, row);
        return result;
    }
    let effect = std::cell::RefCell::new(effect);
    ui.horizontal(|ui| {
        let width = timeline_width.min((ui.available_width() - 50.).max(180.));
        let result = fixed_timeline_column(ui, width, PROPERTY_ROW_HEIGHT, |controls| {
            icons::property_columns(
                controls,
                PROPERTY_ANIMATION_GUTTER,
                |ui| leading(ui, &mut effect.borrow_mut()),
                |ui, width| {
                    let response = ui.add_sized(
                        [width, PROPERTY_ROW_HEIGHT],
                        egui::Label::new(label)
                            .halign(egui::Align::LEFT)
                            .wrap_mode(egui::TextWrapMode::Extend),
                    );
                    scroll_to_revealed_effect_row(ui, &effect.borrow(), property, response.rect);
                },
                |ui| body(ui, &mut effect.borrow_mut()),
            )
        });
        if let Some(draw_lane) = lane.as_mut() {
            draw_lane(ui, &mut effect.borrow_mut(), property);
        }
        result
    })
    .inner
}

fn effect_reveal_label(
    ui: &egui::Ui,
    response: egui::Response,
    identity: EffectRevealIdentity,
    property: &str,
) {
    if response.double_clicked() {
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::new("effect-reveal-label"),
                (identity, property.to_owned()),
            )
        });
    }
}

#[allow(clippy::too_many_arguments)] // Keeps the effect schema metadata explicit at the shared editor boundary.
fn effect_parameter_field(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    id: &str,
    label: &str,
    default: f64,
    minimum: f64,
    maximum: f64,
    integer: bool,
) -> egui::Response {
    effect_parameter_field_at_time(
        ui, effect, changed, id, label, default, minimum, maximum, integer, None,
    )
}

#[allow(clippy::too_many_arguments)]
fn effect_parameter_field_at_time(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    id: &str,
    label: &str,
    default: f64,
    minimum: f64,
    maximum: f64,
    integer: bool,
    time: Option<aetherflow_headless::document::Time>,
) -> egui::Response {
    effect_parameter_field_at_time_with_lane(
        ui, effect, changed, id, label, default, minimum, maximum, integer, time, None, &mut None,
    )
}

#[allow(clippy::too_many_arguments)]
fn effect_parameter_field_at_time_with_lane(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    id: &str,
    label: &str,
    default: f64,
    minimum: f64,
    maximum: f64,
    integer: bool,
    time: Option<aetherflow_headless::document::Time>,
    timeline_width: Option<f32>,
    lane: &mut Option<EffectLaneDraw<'_>>,
) -> egui::Response {
    effect_parameter_field_at_time_with_lane_scale(
        ui,
        effect,
        changed,
        id,
        label,
        default,
        minimum,
        maximum,
        integer,
        time,
        timeline_width,
        lane,
        1.0,
    )
}

pub(super) fn effect_numeric_key_button(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    id: &str,
    label: &str,
    time: aetherflow_headless::document::Time,
    key_exists: bool,
    sampled: f64,
) -> bool {
    let action_label = if key_exists {
        format!("Remove {label} key at playhead")
    } else {
        format!("Set {label} key at playhead")
    };
    let button = icons::animation_key(ui, icons::keyframe_icon(key_exists), &action_label);
    #[cfg(test)]
    record_transform_key(ui, &button);
    if button.clicked() {
        if key_exists {
            remove_effect_numeric_key(effect, id, time, sampled);
        } else {
            set_effect_numeric_key(effect, id, time, serde_json::json!(sampled));
        }
        true
    } else {
        false
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn effect_parameter_field_at_time_with_lane_scale(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    id: &str,
    label: &str,
    default: f64,
    minimum: f64,
    maximum: f64,
    integer: bool,
    time: Option<aetherflow_headless::document::Time>,
    timeline_width: Option<f32>,
    lane: &mut Option<EffectLaneDraw<'_>>,
    display_scale: f64,
) -> egui::Response {
    let sampled = time.map_or_else(
        || effect.params.get(id).copied().unwrap_or(default),
        |time| {
            aetherflow_headless::effects::animated(effect, time)
                .params
                .get(id)
                .copied()
                .unwrap_or(default)
        },
    );
    let has_track = effect.animation.contains_key(id);
    let key_exists = time.is_some_and(|time| {
        effect
            .animation
            .get(id)
            .is_some_and(|track| track.keys.iter().any(|key| key.time == time))
    });
    let changed_cell = std::cell::Cell::new(*changed);
    let response = effect_number_row_with_lane_leading(
        ui,
        (label, id),
        effect,
        timeline_width,
        lane,
        |ui, effect| {
            if let Some(time) = time {
                if effect_numeric_key_button(ui, effect, id, label, time, key_exists, sampled) {
                    changed_cell.set(true);
                }
            }
        },
        |ui, effect| {
            let timeline_value_width = timeline_width.map(|_| ui.available_width().max(1.));
            let held = aetherflow_headless::effects::parameter_requires_hold(&effect.kind, id);
            use aetherflow_headless::effects::{
                FAST_BOX_BLUR_ID, FRACTAL_NOISE_ID, GAUSSIAN_BLUR_ID,
            };
            let choices: Option<&[&str]> = match (effect.kind.as_str(), id) {
                (aetherflow_headless::effects::ARITHMETIC_ID, "operator") => Some(&[
                    "And",
                    "Or",
                    "Xor",
                    "Add",
                    "Subtract",
                    "Difference",
                    "Min",
                    "Max",
                    "Block Above",
                    "Block Below",
                    "Slice",
                    "Multiply",
                    "Screen",
                ]),
                (aetherflow_headless::effects::PHOTO_FILTER_ID, "filter") => Some(&[
                    "Warming Filter (85)",
                    "Warming Filter (LBA)",
                    "Warming Filter (81)",
                    "Cooling Filter (80)",
                    "Cooling Filter (LBB)",
                    "Cooling Filter (82)",
                    "Red",
                    "Orange",
                    "Yellow",
                    "Green",
                    "Cyan",
                    "Blue",
                    "Violet",
                    "Magenta",
                    "Sepia",
                    "Deep Red",
                    "Deep Blue",
                    "Deep Emerald",
                    "Deep Yellow",
                    "Underwater",
                    "Custom",
                ]),
                (aetherflow_headless::effects::SCATTER_ID, "grain") => {
                    Some(&["Both", "Horizontal", "Vertical"])
                }
                (aetherflow_headless::effects::STROBE_LIGHT_ID, "mode") => {
                    Some(&["Color Only", "Make Layer Transparent"])
                }
                (aetherflow_headless::effects::STROBE_LIGHT_ID, "operator") => Some(&[
                    "Copy",
                    "Add",
                    "Subtract",
                    "Multiply",
                    "Difference",
                    "Screen",
                    "Lighten",
                    "Darken",
                ]),
                (aetherflow_headless::effects::MINIMAX_ID, "operation") => Some(&[
                    "Minimum",
                    "Maximum",
                    "Minimum Then Maximum",
                    "Maximum Then Minimum",
                ]),
                (aetherflow_headless::effects::MINIMAX_ID, "channel") => {
                    Some(&["Color", "Alpha", "Alpha and Color", "Red", "Green", "Blue"])
                }
                (aetherflow_headless::effects::MINIMAX_ID, "direction") => {
                    Some(&["Horizontal and Vertical", "Horizontal", "Vertical"])
                }
                (aetherflow_headless::effects::LEAVE_COLOR_ID, "match_mode") => {
                    Some(&["Using RGB", "Using Hue"])
                }
                (aetherflow_headless::effects::CHANNEL_OFFSET_ID, "overflow") => {
                    Some(&["Wrap", "Solarize", "Polarize"])
                }
                (aetherflow_headless::effects::VIDEO_LIMITER_ID, "clip_level") => {
                    Some(&["90%", "95%", "100%", "105%", "109%"])
                }
                (aetherflow_headless::effects::VIDEO_LIMITER_ID, "clip_method") => {
                    Some(&["Luma", "Chroma", "Smart Limit"])
                }
                (aetherflow_headless::effects::VIDEO_LIMITER_ID, "compression") => {
                    Some(&["None", "3%", "5%", "10%", "20%"])
                }
                (aetherflow_headless::effects::RADIAL_BLUR_ID, "blur_type") => {
                    Some(&["Spin", "Zoom"])
                }
                (aetherflow_headless::effects::RADIAL_BLUR_ID, "quality") => Some(&["Low", "High"]),
                (aetherflow_headless::effects::KALEIDOSCOPE_ID, "mirroring") => {
                    Some(&["Flower", "Starlish", "Unfold", "Wheel", "Triangles"])
                }
                (aetherflow_headless::effects::MULTI_TONE_TINT_ID, "tones") => {
                    Some(&["Duotone", "Tritone", "Pentone", "Solid"])
                }
                (aetherflow_headless::effects::SIMPLE_CHOKER_ID, "view") => {
                    Some(&["Final Output", "Matte"])
                }
                (aetherflow_headless::effects::GRID_WIPE_ID, "shape") => {
                    Some(&["Doors", "Radial", "Rectangular"])
                }
                (aetherflow_headless::effects::CHANNEL_COMBINER_ID, "from") => Some(&[
                    "RGB to HLS",
                    "HLS to RGB",
                    "RGB to YUV",
                    "YUV to RGB",
                    "Red",
                    "Green",
                    "Blue",
                    "Alpha",
                    "Lightness",
                    "Hue",
                    "Saturation",
                    "Luminance",
                    "Max RGB",
                    "Min RGB",
                ]),
                (aetherflow_headless::effects::CHANNEL_COMBINER_ID, "to") => Some(&[
                    "Red Only",
                    "Green Only",
                    "Blue Only",
                    "Alpha Only",
                    "Lightness Only",
                    "Hue Only",
                    "Saturation Only",
                    "Grayscale",
                    "Saturation Multiplied",
                ]),
                (aetherflow_headless::effects::NOISE_ALPHA_ID, "noise") => Some(&[
                    "Uniform Random",
                    "Squared Random",
                    "Uniform Animation",
                    "Squared Animation",
                ]),
                (aetherflow_headless::effects::NOISE_ALPHA_ID, "original_alpha") => {
                    Some(&["Add", "Clamp", "Scale", "Edges"])
                }
                (aetherflow_headless::effects::NOISE_ALPHA_ID, "overflow") => {
                    Some(&["Clip", "Wrap Back", "Wrap"])
                }
                (
                    aetherflow_headless::effects::NOISE_HLS_ID
                    | aetherflow_headless::effects::NOISE_HLS_AUTO_ID,
                    "noise",
                ) => Some(&["Uniform", "Squared", "Grain"]),
                (aetherflow_headless::effects::LIGHT_WIPE_ID, "shape") => {
                    Some(&["Doors", "Round", "Square"])
                }
                (aetherflow_headless::effects::HDR_COMPANDER_ID, "mode") => {
                    Some(&["Compress Range", "Expand Range"])
                }
                (aetherflow_headless::effects::OUT_OF_RANGE_DISPLAY_ID, "channel") => {
                    Some(&["Max RGB", "Red", "Green", "Blue", "Alpha", "Luminance"])
                }
                (aetherflow_headless::effects::POLAR_COORDINATES_ID, "conversion") => {
                    Some(&["Rect to Polar", "Polar to Rect"])
                }
                (aetherflow_headless::effects::BULGE_ID, "quality") => Some(&["Low", "High"]),
                (
                    aetherflow_headless::effects::CHECKERBOARD_ID
                    | aetherflow_headless::effects::GRID_ID,
                    "size_from",
                ) => Some(&["Corner Point", "Width Slider", "Width and Height Sliders"]),
                (
                    aetherflow_headless::effects::CHECKERBOARD_ID
                    | aetherflow_headless::effects::GRID_ID
                    | aetherflow_headless::effects::CIRCLE_ID,
                    "blend_mode",
                ) => Some(&[
                    "None",
                    "Normal",
                    "Add",
                    "Multiply",
                    "Stencil Alpha",
                    "Silhouette Alpha",
                ]),
                (aetherflow_headless::effects::CIRCLE_ID, "edge") => Some(&[
                    "None",
                    "Edge Radius",
                    "Thickness",
                    "Thickness × Radius",
                    "Thickness and Feather × Radius",
                ]),
                (aetherflow_headless::effects::FOUR_COLOR_GRADIENT_ID, "blend_mode") => {
                    Some(&["None", "Normal", "Add", "Multiply"])
                }
                (aetherflow_headless::effects::RIPPLE_ID, "conversion") => {
                    Some(&["Asymmetric", "Symmetric"])
                }
                (aetherflow_headless::effects::LIGHT_SWEEP_ID, "shape") => {
                    Some(&["Linear", "Smooth", "Sharp"])
                }
                (aetherflow_headless::effects::LIGHT_SWEEP_ID, "reception") => {
                    Some(&["Add", "Composite", "Cutout"])
                }
                (aetherflow_headless::effects::BROADCAST_COLORS_ID, "locale") => {
                    Some(&["NTSC", "PAL"])
                }
                (aetherflow_headless::effects::BROADCAST_COLORS_ID, "method") => Some(&[
                    "Reduce Luminance",
                    "Reduce Saturation",
                    "Key Out Unsafe",
                    "Key Out Safe",
                ]),
                (aetherflow_headless::effects::CHANGE_COLOR_ID, "view") => {
                    Some(&["Corrected Layer", "Color Correction Mask"])
                }
                (aetherflow_headless::effects::CHANGE_COLOR_ID, "match_mode") => {
                    Some(&["Using RGB", "Using Hue", "Using Chroma"])
                }
                (aetherflow_headless::effects::CHANGE_TO_COLOR_ID, "change") => Some(&[
                    "Hue",
                    "Hue & Lightness",
                    "Hue & Saturation",
                    "Hue, Lightness & Saturation",
                ]),
                (aetherflow_headless::effects::CHANGE_TO_COLOR_ID, "change_by") => {
                    Some(&["Set to Color", "Transform to Color"])
                }
                (
                    aetherflow_headless::effects::LEVELS_INDIVIDUAL_ID,
                    "clip_black" | "clip_white",
                ) => Some(&["Off", "On", "SDR Only"]),
                (aetherflow_headless::effects::OPTICS_COMPENSATION_ID, "orientation") => {
                    Some(&["Horizontal", "Vertical", "Diagonal"])
                }
                (aetherflow_headless::effects::MAGNIFY_ID, "shape") => Some(&["Circle", "Square"]),
                (aetherflow_headless::effects::MAGNIFY_ID, "link") => Some(&[
                    "None",
                    "Size to Magnification",
                    "Size and Feather to Magnification",
                ]),
                (aetherflow_headless::effects::MAGNIFY_ID, "mode") => {
                    Some(&["Isolated", "Over Original"])
                }
                (aetherflow_headless::effects::FAST_RADIAL_BLUR_ID, "zoom") => {
                    Some(&["Standard", "Brightest", "Darkest"])
                }
                (aetherflow_headless::effects::SMART_BLUR_ID, "mode") => {
                    Some(&["Normal", "Edge Only", "Overlay Edge"])
                }
                (aetherflow_headless::effects::CHANNEL_BLUR_ID, "dimensions") => {
                    Some(&["Horizontal and Vertical", "Horizontal", "Vertical"])
                }
                (aetherflow_headless::effects::CROSS_BLUR_ID, "transfer") => {
                    Some(&["Blend", "Add", "Screen", "Lighten"])
                }
                (aetherflow_headless::effects::COLOR_NEUTRALIZER_ID, "view") => {
                    Some(&["Final Output", "Correction"])
                }
                (aetherflow_headless::effects::DIRECTIONAL_SMEAR_ID, "tip") => {
                    Some(&["Rounded", "Flat"])
                }
                (aetherflow_headless::effects::FLEXIBLE_BEND_ID, "style") => {
                    Some(&["Bend", "Marilyn", "Sharp", "Boxer"])
                }
                (aetherflow_headless::effects::TWO_POINT_BEND_ID, "prestart") => {
                    Some(&["None", "Static"])
                }
                (aetherflow_headless::effects::TWO_POINT_BEND_ID, "distort") => {
                    Some(&["Normal", "Preserve Length"])
                }
                (aetherflow_headless::effects::CELL_PATTERN_ID, "pattern") => Some(&[
                    "Bubbles",
                    "Crystals",
                    "Plates",
                    "Static Plates",
                    "Crystallize",
                    "Pillow",
                    "Mixed Crystals",
                    "Tubular",
                ]),
                (aetherflow_headless::effects::CELL_PATTERN_ID, "overflow") => {
                    Some(&["Clip", "Soft Clamp", "Wrap Back"])
                }
                (aetherflow_headless::effects::LENS_FLARE_ID, "lens") => {
                    Some(&["50–300mm Zoom", "35mm Prime", "105mm Prime"])
                }
                (aetherflow_headless::effects::LIGHT_RAYS_ID, "shape") => {
                    Some(&["Round", "Square"])
                }
                (aetherflow_headless::effects::LIGHT_RAYS_ID, "direction") => {
                    Some(&["Away From Center", "Toward Center"])
                }
                (aetherflow_headless::effects::LIGHT_RAYS_ID, "transfer") => {
                    Some(&["Add", "Lighten", "Screen", "Isolated"])
                }
                (aetherflow_headless::effects::RADIAL_LIGHT_BURST_ID, "burst") => {
                    Some(&["Straight", "Fade", "Center"])
                }
                (aetherflow_headless::effects::DUAL_LENS_WARP_ID, "quality") => {
                    Some(&["Low", "Medium", "High"])
                }
                (aetherflow_headless::effects::FRACTAL_ID, "set") => Some(&[
                    "Mandelbrot",
                    "Mandelbrot Inverse",
                    "Mandelbrot Over Julia",
                    "Mandelbrot Inverse Over Julia",
                    "Julia",
                    "Julia Inverse",
                ]),
                (aetherflow_headless::effects::FRACTAL_ID, "equation") => {
                    Some(&["z² + c", "z³ + c", "z⁴ + c"])
                }
                (aetherflow_headless::effects::FRACTAL_ID, "palette") => Some(&[
                    "Lightness Gradient",
                    "Hue Wheel",
                    "Black and White",
                    "Solid Color",
                ]),
                (aetherflow_headless::effects::HEXAGONAL_TILES_ID, "render") => {
                    Some(&["Normal", "Mirrored", "Rotated"])
                }
                (aetherflow_headless::effects::CURL_NOISE_ID, "view") => {
                    Some(&["Final Output", "Flow Field"])
                }
                (aetherflow_headless::effects::CURL_NOISE_ID, "edge") => Some(&["Clamp", "Wrap"]),
                (aetherflow_headless::effects::EQUALIZE_ID, "style") => {
                    Some(&["RGB", "Brightness", "Photoshop Style"])
                }
                (aetherflow_headless::effects::SERRATED_WIPE_ID, "shape") => {
                    Some(&["Spikes", "Sloped", "Block", "Waves"])
                }
                (aetherflow_headless::effects::TWIST_WIPE_ID, "backside") => {
                    Some(&["Transparent", "Mirrored"])
                }
                (aetherflow_headless::effects::LUMINANCE_IMAGE_WIPE_ID, "property") => Some(&[
                    "Red",
                    "Green",
                    "Blue",
                    "Alpha",
                    "Luminance",
                    "Lightness",
                    "Saturation",
                ]),
                (aetherflow_headless::effects::CINEON_CONVERTER_ID, "conversion") => {
                    Some(&["Linear to Log", "Log to Linear", "Log to Log"])
                }
                (aetherflow_headless::effects::WARP_DISSOLVE_ID, "reactor") => {
                    Some(&["Brightness", "Contrast Differences", "Local Differences"])
                }
                (aetherflow_headless::effects::WARP_ID, "style") => Some(&[
                    "Arc",
                    "Arc Lower",
                    "Arc Upper",
                    "Arch",
                    "Bulge",
                    "Shell Lower",
                    "Shell Upper",
                    "Flag",
                    "Wave",
                    "Fish",
                    "Rise",
                    "Fisheye",
                    "Inflate",
                    "Squeeze",
                    "Twist",
                ]),
                (
                    aetherflow_headless::effects::VR_ROTATE_SPHERE_ID
                    | aetherflow_headless::effects::VR_SHARPEN_ID
                    | aetherflow_headless::effects::VR_CHROMATIC_ABERRATIONS_ID,
                    "layout",
                ) => Some(&["Monoscopic", "Stereo - Over/Under", "Stereo - Side by Side"]),
                (aetherflow_headless::effects::CARTOON_ID, "render") => {
                    Some(&["Fill", "Edges", "Fill & Edges"])
                }
                (aetherflow_headless::effects::BRUSH_STROKES_ID, "surface") => Some(&[
                    "Paint On Original Image",
                    "Paint On Transparent",
                    "Paint On White",
                    "Paint On Black",
                ]),
                (aetherflow_headless::effects::RADIAL_SHADOW_ID, "render") => {
                    Some(&["Regular", "Glass Edge"])
                }
                (
                    aetherflow_headless::effects::VR_BLUR_ID
                    | aetherflow_headless::effects::VR_DENOISE_ID
                    | aetherflow_headless::effects::VR_GLOW_ID
                    | aetherflow_headless::effects::VR_FRACTAL_NOISE_ID
                    | aetherflow_headless::effects::VR_COLOR_GRADIENTS_ID
                    | aetherflow_headless::effects::VR_DIGITAL_GLITCH_ID
                    | aetherflow_headless::effects::VR_PLANE_TO_SPHERE_ID
                    | aetherflow_headless::effects::VR_SPHERE_TO_PLANE_ID
                    | aetherflow_headless::effects::VR_CONVERTER_ID,
                    "layout",
                ) => Some(&["Monoscopic", "Stereo - Over/Under", "Stereo - Side by Side"]),
                (aetherflow_headless::effects::VR_FRACTAL_NOISE_ID, "fractal_type") => {
                    Some(&["Basic", "Turbulent Sharp", "Max", "Strings"])
                }
                (
                    aetherflow_headless::effects::VR_FRACTAL_NOISE_ID
                    | aetherflow_headless::effects::VR_COLOR_GRADIENTS_ID,
                    "blend_mode",
                ) => Some(&["Normal", "Multiply", "Screen"]),
                (aetherflow_headless::effects::VR_CONVERTER_ID, "source" | "target") => Some(&[
                    "Equirectangular",
                    "Cube Atlas (3:2)",
                    "Perspective",
                    "Fisheye",
                ]),
                (aetherflow_headless::effects::VR_DENOISE_ID, "noise_type") => {
                    Some(&["Random Valued", "Salt-and-Pepper"])
                }
                (aetherflow_headless::effects::ADD_GRAIN_ID, "preset") => Some(&[
                    "None",
                    "Fine 35mm",
                    "Coarse 16mm",
                    "Vintage 8mm",
                    "Video Noise",
                    "Monochrome High Speed",
                ]),
                (aetherflow_headless::effects::REMOVE_GRAIN_ID, "view") => {
                    Some(&["Final Output", "Source Only", "Removed Detail"])
                }
                (aetherflow_headless::effects::SURFACE_SPOTLIGHT_ID, "render") => {
                    Some(&["Light", "Light Only"])
                }
                (
                    aetherflow_headless::effects::PALETTE_MAP_ID
                    | aetherflow_headless::effects::GLASS_RELIEF_ID
                    | aetherflow_headless::effects::PLASTIC_SHADING_ID,
                    "channel",
                ) => Some(&[
                    "Red",
                    "Green",
                    "Blue",
                    "Alpha",
                    "Luminance",
                    "Lightness",
                    "Hue",
                    "Saturation",
                ]),
                (aetherflow_headless::effects::PALETTE_MAP_ID, "loops") => {
                    Some(&["1×", "2×", "3×", "4×"])
                }
                (aetherflow_headless::effects::PIXEL_SCATTER_ID, "transfer") => {
                    Some(&["Composite", "Add"])
                }
                (aetherflow_headless::effects::WAVE_WORLD_ID, "view") => {
                    Some(&["Contour Preview", "Height Map"])
                }
                (aetherflow_headless::effects::BUBBLES_ID, "reflection") => {
                    Some(&["Liquid", "Metal"])
                }
                (aetherflow_headless::effects::BUBBLES_ID, "shading") => {
                    Some(&["None", "Lighten", "Darken", "Fade Inwards", "Fade Outwards"])
                }
                (aetherflow_headless::effects::PAGE_CURL_ID, "mode") => Some(&[
                    "Classic UI",
                    "Top Left Corner",
                    "Top Right Corner",
                    "Bottom Left Corner",
                    "Bottom Right Corner",
                ]),
                (aetherflow_headless::effects::PAGE_CURL_ID, "render") => {
                    Some(&["Front & Back Page", "Back Page", "Front Page"])
                }
                (aetherflow_headless::effects::WARP_ID, "axis") => {
                    Some(&["Horizontal", "Vertical"])
                }
                (aetherflow_headless::effects::CARD_WIPE_ID, "axis") => {
                    Some(&["Vertical", "Horizontal"])
                }
                (aetherflow_headless::effects::SCREEN_KEY_ID, "view") => {
                    Some(&["Final Result", "Screen Matte", "Status", "Source"])
                }
                (aetherflow_headless::effects::SCREEN_KEY_ID, "edge") => {
                    Some(&["Screen Subtract", "Source"])
                }
                (aetherflow_headless::effects::TIMECODE_OVERLAY_ID, "format") => {
                    Some(&["SMPTE HH:MM:SS:FF", "Frames"])
                }
                (aetherflow_headless::effects::PAINT_BEADS_ID, "style") => {
                    Some(&["Over Layer", "Beads Only"])
                }
                (aetherflow_headless::effects::WRITE_ON_ID, "style") => {
                    Some(&["On Original", "On Transparent", "Reveal Original"])
                }
                (
                    aetherflow_headless::effects::COLOR_PROFILE_CONVERTER_ID,
                    "input_gamut" | "output_gamut",
                ) => Some(&["sRGB / Rec. 709", "Display P3", "Rec. 2020"]),
                (
                    aetherflow_headless::effects::COLOR_PROFILE_CONVERTER_ID,
                    "input_transfer" | "output_transfer",
                ) => Some(&["Linear", "sRGB", "Gamma 2.4"]),
                (aetherflow_headless::effects::DETAIL_UPSCALE_ID, "alpha") => {
                    Some(&["Bilinear", "Bicubic"])
                }
                (aetherflow_headless::effects::ORGANIC_DISPLACEMENT_ID, "channel") => {
                    Some(&["Luminance", "Red", "Green", "Blue", "Alpha"])
                }
                (
                    aetherflow_headless::effects::CYLINDER_WRAP_ID
                    | aetherflow_headless::effects::SPHERE_WRAP_ID,
                    "render",
                ) => Some(&["Full", "Outside", "Inside"]),
                (aetherflow_headless::effects::CARD_WIPE_ID, "order") => Some(&[
                    "Left to Right",
                    "Right to Left",
                    "Top to Bottom",
                    "Bottom to Top",
                    "Random",
                ]),
                (aetherflow_headless::effects::GAUSSIAN_BLUR_LEGACY_ID, "dimension") => {
                    Some(&["Horizontal and Vertical", "Horizontal", "Vertical"])
                }
                (aetherflow_headless::effects::LINE_REMOVAL_ID, "style") => {
                    Some(&["Fade", "Displace", "Displace Horizontal"])
                }
                (aetherflow_headless::effects::RADIO_WAVES_ID, "profile") => Some(&[
                    "Square",
                    "Taper Front",
                    "Taper Back",
                    "Taper Both",
                    "Sine",
                    "Sawtooth Out",
                    "Sawtooth In",
                ]),
                (aetherflow_headless::effects::EYEDROPPER_FILL_ID, "average") => {
                    Some(&["Skip Empty", "All", "All Premultiplied", "Including Alpha"])
                }
                (aetherflow_headless::effects::WAVE_WARP_ID, "wave_type") => Some(&[
                    "Sine",
                    "Square",
                    "Triangle",
                    "Sawtooth",
                    "Circle",
                    "Semicircle",
                    "Uncircle",
                    "Noise",
                    "Smooth Noise",
                ]),
                (aetherflow_headless::effects::WAVE_WARP_ID, "pinning") => Some(&[
                    "None",
                    "All Edges",
                    "Center",
                    "Left Edge",
                    "Top Edge",
                    "Right Edge",
                    "Bottom Edge",
                    "Horizontal Edges",
                    "Vertical Edges",
                ]),
                (aetherflow_headless::effects::WAVE_WARP_ID, "quality") => Some(&["Low", "High"]),
                (aetherflow_headless::effects::COLORAMA_ID, "phase_from") => Some(&[
                    "Intensity",
                    "Red",
                    "Green",
                    "Blue",
                    "Hue",
                    "Lightness",
                    "Saturation",
                    "Value",
                    "Alpha",
                    "Zero",
                ]),
                (aetherflow_headless::effects::COLORAMA_ID, "palette") => Some(&[
                    "Hue Cycle",
                    "Ramp Grayscale",
                    "Fire",
                    "Ice",
                    "Ramp Red",
                    "Ramp Green",
                    "Ramp Blue",
                    "Pastel Cycle",
                    "Custom",
                ]),
                (aetherflow_headless::effects::COLORAMA_ID, "modify") => Some(&[
                    "All",
                    "Red",
                    "Green",
                    "Blue",
                    "Hue",
                    "Lightness",
                    "Saturation",
                    "Value",
                    "Red & Green",
                    "Green & Blue",
                    "Blue & Red",
                    "None",
                ]),
                (aetherflow_headless::effects::COLORAMA_ID, "match_mode") => {
                    Some(&["Off", "RGB", "Hue", "Chroma"])
                }
                (aetherflow_headless::effects::SELECTIVE_COLOR_ID, "method") => {
                    Some(&["Relative", "Absolute"])
                }
                (aetherflow_headless::effects::CAMERA_LENS_BLUR_ID, "shape") => Some(&[
                    "Triangle", "Square", "Pentagon", "Hexagon", "Heptagon", "Octagon", "Nonagon",
                    "Decagon", "Circle",
                ]),
                (aetherflow_headless::effects::VARIABLE_RADIAL_BLUR_ID, "type") => Some(&[
                    "Straight Zoom",
                    "Fading Zoom",
                    "Centered",
                    "Rotate",
                    "Rotate Fading",
                ]),
                (aetherflow_headless::effects::EXTRACT_ID, "channel") => {
                    Some(&["Luminance", "Red", "Green", "Blue", "Alpha"])
                }
                (aetherflow_headless::effects::LINEAR_COLOR_KEY_ID, "view") => {
                    Some(&["Final Output", "Source Only", "Matte Only"])
                }
                (aetherflow_headless::effects::LINEAR_COLOR_KEY_ID, "match_mode") => {
                    Some(&["Using RGB", "Using Hue", "Using Chroma"])
                }
                (aetherflow_headless::effects::LINEAR_COLOR_KEY_ID, "operation") => {
                    Some(&["Key Colors", "Keep Colors"])
                }
                (aetherflow_headless::effects::SPILL_SUPPRESSOR_ID, "accuracy") => {
                    Some(&["Faster", "Better"])
                }
                (aetherflow_headless::effects::ADVANCED_SPILL_SUPPRESSOR_ID, "method") => {
                    Some(&["Standard", "Ultra"])
                }
                (aetherflow_headless::effects::COLOR_RANGE_ID, "space") => {
                    Some(&["Lab", "YUV", "RGB"])
                }
                (aetherflow_headless::effects::COLOR_DIFFERENCE_KEY_ID, "accuracy") => {
                    Some(&["Faster", "Perceptual"])
                }
                (aetherflow_headless::effects::COLOR_DIFFERENCE_KEY_ID, "view") => Some(&[
                    "Source",
                    "Raw Matte A",
                    "Corrected Matte A",
                    "Raw Matte B",
                    "Corrected Matte B",
                    "Raw Combined Matte",
                    "Corrected Combined Matte",
                    "Final Output",
                    "Four-Up",
                ]),
                (aetherflow_headless::effects::RADIAL_WIPE_ID, "wipe") => {
                    Some(&["Clockwise", "Counterclockwise", "Both"])
                }
                (aetherflow_headless::effects::SOURCE_COMPOSITE_ID, "composite") => Some(&[
                    "In Front",
                    "In Back",
                    "Add",
                    "Multiply",
                    "Screen",
                    "Overlay",
                    "Soft Light",
                    "Hard Light",
                    "Darken",
                    "Lighten",
                    "Difference",
                    "Hue",
                    "Saturation",
                    "Color",
                    "Luminosity",
                    "Stencil Alpha",
                ]),
                (aetherflow_headless::effects::SOLID_COMPOSITE_ID, "blend_mode") => Some(&[
                    "Normal",
                    "Add",
                    "Multiply",
                    "Screen",
                    "Overlay",
                    "Soft Light",
                    "Hard Light",
                    "Darken",
                    "Lighten",
                    "Difference",
                ]),
                (aetherflow_headless::effects::CHANNEL_THRESHOLD_ID, "channel") => {
                    Some(&["Luminance", "RGB", "Saturation", "Alpha"])
                }
                (aetherflow_headless::effects::SHIFT_CHANNELS_ID, _) => Some(&[
                    "Alpha",
                    "Red",
                    "Green",
                    "Blue",
                    "Luminance",
                    "Hue",
                    "Lightness",
                    "Saturation",
                    "Full On",
                    "Full Off",
                    "Half On",
                ]),
                (GAUSSIAN_BLUR_ID | FAST_BOX_BLUR_ID, "dimensions") => {
                    Some(&["Horizontal and Vertical", "Horizontal", "Vertical"])
                }
                (FRACTAL_NOISE_ID, "fractal_type") => Some(&[
                    "Basic",
                    "Turbulent Smooth",
                    "Turbulent Basic",
                    "Turbulent Sharp",
                    "Dynamic",
                    "Dynamic Twist",
                    "Dynamic Progressive",
                    "Max",
                    "Strings",
                ]),
                (FRACTAL_NOISE_ID, "noise_type") => {
                    Some(&["Block", "Linear", "Soft Linear", "Spline"])
                }
                (FRACTAL_NOISE_ID, "overflow") => {
                    Some(&["Clip", "Soft Clamp", "Wrap Back", "Allow HDR Results"])
                }
                (FRACTAL_NOISE_ID, "blend_mode") => Some(&[
                    "None",
                    "Normal",
                    "Add",
                    "Multiply",
                    "Screen",
                    "Overlay",
                    "Difference",
                ]),
                _ => None,
            };
            let response = if let Some(labels) = choices {
                let mut choice = sampled.round().clamp(0., (labels.len() - 1) as f64) as usize;
                let original = choice;
                let response = egui::ComboBox::from_id_salt(id)
                    .selected_text(labels[choice])
                    .show_ui(ui, |ui| {
                        for (value, label) in labels.iter().copied().enumerate() {
                            ui.selectable_value(&mut choice, value, label);
                        }
                    })
                    .response;
                if choice != original {
                    if let (true, Some(time)) = (has_track, time) {
                        set_effect_numeric_key(effect, id, time, serde_json::json!(choice));
                    } else {
                        effect.params.insert(id.into(), choice as f64);
                    }
                    changed_cell.set(true);
                }
                response
            } else if held
                && !matches!(
                    (effect.kind.as_str(), id),
                    (FAST_BOX_BLUR_ID, "iterations")
                        | (FRACTAL_NOISE_ID, "cycle" | "seed")
                        | (aetherflow_headless::effects::POSTERIZE_ID, "level")
                        | (aetherflow_headless::effects::FILM_BURN_ID, "seed")
                        | (
                            aetherflow_headless::effects::ADVANCED_LIGHTNING_ID,
                            "complexity"
                        )
                        | (aetherflow_headless::effects::BLOCK_REVEAL_ID, "scans")
                        | (
                            aetherflow_headless::effects::CURL_NOISE_ID,
                            "steps" | "seed"
                        )
                        | (aetherflow_headless::effects::MATTE_CHOKER_ID, "iterations")
                        | (
                            aetherflow_headless::effects::NOISE_ALPHA_ID,
                            "seed" | "cycle"
                        )
                        | (
                            aetherflow_headless::effects::MEDIAN_ID
                                | aetherflow_headless::effects::DUST_SCRATCHES_ID,
                            "radius"
                        )
                        | (aetherflow_headless::effects::IRIS_WIPE_ID, "points")
                        | (aetherflow_headless::effects::GRID_WIPE_ID, "tiles")
                        | (
                            aetherflow_headless::effects::MOSAIC_ID,
                            "horizontal" | "vertical"
                        )
                        | (aetherflow_headless::effects::RADIAL_BLUR_ID, "seed")
                        | (aetherflow_headless::effects::MINIMAX_ID, "radius")
                        | (
                            aetherflow_headless::effects::SCATTER_ID
                                | aetherflow_headless::effects::STROBE_LIGHT_ID,
                            "seed"
                        )
                )
            {
                let mut enabled = sampled >= 0.5;
                let response = if let Some(width) = timeline_value_width {
                    ui.add_sized(
                        [width, ui.spacing().interact_size.y],
                        egui::Checkbox::new(&mut enabled, ""),
                    )
                } else {
                    ui.checkbox(&mut enabled, "")
                };
                #[cfg(test)]
                record_effect_checkbox(ui, id, &response);
                if response.changed() {
                    let value = if enabled { 1 } else { 0 };
                    if let (true, Some(time)) = (has_track, time) {
                        set_effect_numeric_key(effect, id, time, serde_json::json!(value));
                    } else {
                        effect.params.insert(id.into(), value as f64);
                    }
                    changed_cell.set(true);
                }
                response
            } else if integer {
                let initial = sampled;
                let mut value = if initial.is_finite() {
                    (initial * display_scale)
                        .round()
                        .clamp(minimum * display_scale, maximum * display_scale)
                        as i64
                } else {
                    (default * display_scale)
                        .round()
                        .clamp(minimum * display_scale, maximum * display_scale)
                        as i64
                };
                let number = icons::Number::new(&mut value)
                    .range(
                        (minimum * display_scale).ceil() as i64
                            ..=(maximum * display_scale).floor() as i64,
                    )
                    .speed(1.0);
                let response = if let Some(width) = timeline_value_width {
                    ui.add_sized([width, ui.spacing().interact_size.y], number)
                } else {
                    ui.add(number)
                };
                if response.changed() {
                    let stored = value as f64 / display_scale;
                    if let (true, Some(time)) = (has_track, time) {
                        set_effect_numeric_key(effect, id, time, serde_json::json!(stored));
                    } else {
                        effect.params.insert(id.into(), stored);
                    }
                    changed_cell.set(true);
                }
                response
            } else {
                let mut value = sampled * display_scale;
                let mut number = icons::Number::new(&mut value)
                    .range(minimum * display_scale..=maximum * display_scale)
                    .speed(0.1);
                let percent = (effect.kind == aetherflow_headless::effects::FILL_ID
                    && id == "opacity")
                    || effect.kind == aetherflow_headless::effects::CHANNEL_MIXER_ID
                    || (effect.kind == aetherflow_headless::effects::FRACTAL_NOISE_ID
                        && matches!(
                            id,
                            "contrast"
                                | "brightness"
                                | "scale"
                                | "scale_width"
                                | "scale_height"
                                | "influence"
                                | "sub_scale"
                                | "opacity"
                                | "blend_original"
                        ));
                if percent {
                    number = number.suffix("%").speed(0.5);
                }
                if time.is_some() {
                    number = number.expression(
                        effect
                            .expressions
                            .get(id)
                            .map(|formula| formula.source.as_str()),
                    );
                }
                let response = if let Some(width) = timeline_value_width {
                    ui.add_sized([width, ui.spacing().interact_size.y], number)
                } else {
                    ui.add(number)
                };
                if response.changed() {
                    let stored = value / display_scale;
                    if let (true, Some(time)) = (has_track, time) {
                        set_effect_numeric_key(effect, id, time, serde_json::json!(stored));
                    } else {
                        effect.params.insert(id.into(), stored);
                    }
                    changed_cell.set(true);
                }
                update_effect_formula(ui, effect, response, id, &changed_cell)
            };
            response
        },
    );
    *changed = changed_cell.get();
    response
}

fn update_effect_formula(
    ui: &egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    response: egui::Response,
    property: &str,
    changed: &std::cell::Cell<bool>,
) -> egui::Response {
    if let Some(source) = icons::take_expression_submission(ui, response.id) {
        match aetherflow_headless::effects::set_parameter_expression(effect, property, &source) {
            Ok(()) => changed.set(true),
            Err(error) => return response.on_hover_text(error.message),
        }
    }
    response
}

fn effect_section_heading(ui: &mut egui::Ui, label: &str, timeline_width: Option<f32>) {
    if timeline_width.is_none() {
        ui.add_space(12.0);
    }
    ui.separator();
    if timeline_width.is_none() {
        ui.add_space(4.0);
    }
    ui.strong(label);
}

fn effect_parameter_section(kind: &str, id: &str) -> Option<&'static str> {
    if kind == aetherflow_headless::effects::COLOR_DIFFERENCE_KEY_ID {
        return match id {
            "a_black" => Some("Matte A"),
            "b_black" => Some("Matte B"),
            "matte_black" => Some("Combined Matte"),
            _ => None,
        };
    }

    if kind == aetherflow_headless::effects::CAMERA_LENS_BLUR_ID {
        return match id {
            "shape" => Some("Iris"),
            "gain" => Some("Highlights"),
            "repeat_edge" => Some("Edges"),
            _ => None,
        };
    }

    if kind == aetherflow_headless::effects::SELECTIVE_COLOR_ID {
        return match id {
            "reds_cyan" => Some("Reds"),
            "yellows_cyan" => Some("Yellows"),
            "greens_cyan" => Some("Greens"),
            "cyans_cyan" => Some("Cyans"),
            "blues_cyan" => Some("Blues"),
            "magentas_cyan" => Some("Magentas"),
            "whites_cyan" => Some("Whites"),
            "neutrals_cyan" => Some("Neutrals"),
            "blacks_cyan" => Some("Blacks"),
            _ => None,
        };
    }

    if kind == aetherflow_headless::effects::FRACTAL_NOISE_ID {
        return match id {
            "rotation" => Some("Transform"),
            "influence" => Some("Sub Settings"),
            "evolution" => Some("Evolution Options"),
            "opacity" => Some("Output"),
            _ => None,
        };
    }
    if kind == aetherflow_headless::effects::COLOR_BALANCE_ID {
        return match id {
            "shadowred" => Some("Shadows"),
            "midtonered" => Some("Midtones"),
            "highlightred" => Some("Highlights"),
            _ => None,
        };
    }
    if kind == aetherflow_headless::effects::CHANNEL_MIXER_ID {
        return match id {
            "rr" => Some("Red Output"),
            "gr" => Some("Green Output"),
            "br" => Some("Blue Output"),
            "monochrome" => Some("Output"),
            _ => None,
        };
    }
    if kind == aetherflow_headless::effects::REPEAT_TILE_ID {
        return match id {
            "tile_width" => Some("Tile Size"),
            "output_width" => Some("Output Size"),
            "center_x" => Some("Tile Placement"),
            _ => None,
        };
    }
    if kind == aetherflow_headless::effects::ROUGHEN_EDGES_ID {
        return (id == "stretch").then_some("Pattern");
    }
    if !matches!(kind, "turbulence_noise" | "voronoi") {
        return None;
    }
    match id {
        "scale" | "offset_x" | "offset_y" | "rotation" => Some("Transform"),
        "speed" | "phase" | "jitter" | "seed" | "octaves" | "lacunarity" | "persistence" => {
            Some("Pattern")
        }
        _ => None,
    }
}

#[derive(Clone, Default)]
struct CurvesEditorState {
    channel: usize,
    selected: Option<usize>,
    dragging: Option<usize>,
    drag_changed: bool,
    initialized: bool,
    params: std::collections::BTreeMap<String, f64>,
}

fn curve_channel_name(index: usize) -> &'static str {
    ["master", "red", "green", "blue", "alpha"][index.min(4)]
}

fn curve_param_value(
    effect: &aetherflow_headless::document::Effect,
    params: &std::collections::BTreeMap<String, f64>,
    key: &str,
) -> f64 {
    params
        .get(key)
        .copied()
        .unwrap_or_else(|| aetherflow_headless::effects::parameter(effect, key))
}

fn current_curve_points(
    effect: &aetherflow_headless::document::Effect,
    params: &std::collections::BTreeMap<String, f64>,
    channel: &str,
) -> Vec<[f64; 2]> {
    let count = curve_param_value(effect, params, &format!("curve_{channel}_count")) as usize;
    if count == 0 {
        if channel == "master" {
            return ["black", "shadow", "mid", "light", "white"]
                .into_iter()
                .enumerate()
                .map(|(index, name)| [index as f64 / 4., curve_param_value(effect, params, name)])
                .collect();
        }
        return vec![[0., 0.], [1., 1.]];
    }
    let start_y = curve_param_value(effect, params, &format!("curve_{channel}_start_y"));
    let end_y = curve_param_value(effect, params, &format!("curve_{channel}_end_y"));
    let mut points = vec![[0., start_y]];
    for index in 0..count.saturating_sub(2).min(8) {
        points.push([
            curve_param_value(effect, params, &format!("curve_{channel}_x{index}")),
            curve_param_value(effect, params, &format!("curve_{channel}_y{index}")),
        ]);
    }
    points.push([1., end_y]);
    points
}

fn write_curve_points(
    params: &mut std::collections::BTreeMap<String, f64>,
    channel: &str,
    points: &[[f64; 2]],
) {
    params.insert(format!("curve_{channel}_count"), points.len() as f64);
    params.insert(format!("curve_{channel}_start_y"), points[0][1]);
    params.insert(
        format!("curve_{channel}_end_y"),
        points.last().map_or(1., |point| point[1]),
    );
    for index in 0..8 {
        if let Some(point) = points
            .get(index + 1)
            .filter(|_| index + 1 < points.len() - 1)
        {
            params.insert(format!("curve_{channel}_x{index}"), point[0]);
            params.insert(format!("curve_{channel}_y{index}"), point[1]);
        } else {
            params.insert(format!("curve_{channel}_x{index}"), 0.);
            params.insert(format!("curve_{channel}_y{index}"), 0.);
        }
    }
}

fn curve_topology_is_animated(
    effect: &aetherflow_headless::document::Effect,
    channel: &str,
) -> bool {
    effect.animation.keys().any(|key| {
        key == &format!("curve_{channel}_count")
            || key.starts_with(&format!("curve_{channel}_x"))
            || key.starts_with(&format!("curve_{channel}_y"))
            || (channel == "master"
                && ["black", "shadow", "mid", "light", "white"].contains(&key.as_str()))
    })
}

fn draw_curves_editor(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
) {
    draw_curves_editor_channels(
        ui,
        effect,
        changed,
        identity,
        ["RGB", "R", "G", "B", "A"],
        [1.0; 5],
        [[0.0, 0.0], [1.0, 1.0]],
    );
}

fn draw_curves_editor_channels(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
    labels: [&str; 5],
    y_ranges: [f64; 5],
    identity_curve: [[f64; 2]; 2],
) {
    let mut state = ui
        .ctx()
        .data(|data| data.get_temp::<CurvesEditorState>(identity))
        .unwrap_or_default();
    if !state.initialized {
        state.params = effect.params.clone();
        state.initialized = true;
    } else if state.dragging.is_none() && state.params != effect.params {
        state.params = effect.params.clone();
        state.selected = None;
    }
    if ui.input(|input| input.key_pressed(egui::Key::Escape)) && state.dragging.is_some() {
        state.params = effect.params.clone();
        state.dragging = None;
        state.drag_changed = false;
    }

    ui.horizontal_wrapped(|ui| {
        for (index, label) in labels.into_iter().enumerate() {
            if ui.selectable_label(state.channel == index, label).clicked() {
                state.channel = index;
                state.selected = None;
            }
        }
    });
    let channel = curve_channel_name(state.channel);
    let y_max = y_ranges[state.channel.min(4)];
    let points = current_curve_points(effect, &state.params, channel);
    let width = ui.available_width().clamp(100., 220.);
    let height = (width * 0.62).clamp(90., 150.);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    ui.painter().rect_filled(rect, 2., Color32::from_gray(18));
    for step in 1..4 {
        let t = step as f32 / 4.;
        let x = rect.left() + rect.width() * t;
        let y = rect.bottom() - rect.height() * t;
        ui.painter().vline(
            x,
            rect.y_range(),
            egui::Stroke::new(1., Color32::from_gray(43)),
        );
        ui.painter().hline(
            rect.x_range(),
            y,
            egui::Stroke::new(1., Color32::from_gray(43)),
        );
    }
    let point_pos = |point: [f64; 2]| {
        egui::pos2(
            rect.left() + rect.width() * point[0] as f32,
            rect.bottom() - rect.height() * (point[1] / y_max) as f32,
        )
    };
    ui.painter().line_segment(
        [point_pos(identity_curve[0]), point_pos(identity_curve[1])],
        egui::Stroke::new(1., Color32::from_gray(72)),
    );
    let screen_points: Vec<_> = points.iter().copied().map(point_pos).collect();
    ui.painter().add(egui::Shape::line(
        screen_points.clone(),
        egui::Stroke::new(1.5, Color32::LIGHT_BLUE),
    ));
    let background = ui.interact(
        rect,
        identity.with("curve-background"),
        egui::Sense::click(),
    );
    let mut point_clicked = false;
    for (index, _point) in points.iter().enumerate() {
        let position = screen_points[index];
        let selected = state.selected == Some(index);
        ui.painter().circle_filled(
            position,
            if selected { 4.5 } else { 3.5 },
            if selected {
                Color32::YELLOW
            } else {
                Color32::WHITE
            },
        );
        let response = ui.interact(
            Rect::from_center_size(position, egui::vec2(14., 14.)),
            identity.with((channel, "curve-point", index)),
            egui::Sense::click_and_drag(),
        );
        if response.clicked() {
            state.selected = Some(index);
            point_clicked = true;
        }
        if response.drag_started() {
            state.selected = Some(index);
            state.dragging = Some(index);
            state.drag_changed = false;
            if curve_param_value(effect, &state.params, &format!("curve_{channel}_count")) == 0. {
                write_curve_points(&mut state.params, channel, &points);
            }
        }
        if response.dragged() && state.dragging == Some(index) {
            if let Some(pointer) = response.interact_pointer_pos() {
                let mut draft = current_curve_points(effect, &state.params, channel);
                let mut next = draft[index];
                next[1] = (rect.bottom() - pointer.y) as f64 / rect.height() as f64 * y_max;
                if index > 0 && index + 1 < draft.len() {
                    let low = draft[index - 1][0] + 0.001;
                    let high = draft[index + 1][0] - 0.001;
                    next[0] =
                        ((pointer.x - rect.left()) as f64 / rect.width() as f64).clamp(low, high);
                }
                next[1] = next[1].clamp(0., y_max);
                if next != draft[index] {
                    draft[index] = next;
                    write_curve_points(&mut state.params, channel, &draft);
                    state.drag_changed = true;
                }
            }
        }
    }
    let topology_locked = curve_topology_is_animated(effect, channel);
    if topology_locked {
        ui.weak(
            "Animated curve slots lock add/delete and reset until their keyframes are cleared.",
        );
    }
    let mut commit_now = false;
    ui.horizontal_wrapped(|ui| {
        let current = current_curve_points(effect, &state.params, channel);
        if ui
            .add_enabled(
                !topology_locked && current.len() < 10,
                egui::Button::new("Add point"),
            )
            .clicked()
        {
            let x = current
                .windows(2)
                .find(|segment| segment[1][0] - segment[0][0] > 0.02)
                .map_or(0.5, |segment| (segment[0][0] + segment[1][0]) * 0.5);
            let y = current
                .windows(2)
                .find(|segment| x >= segment[0][0] && x <= segment[1][0])
                .map_or(x, |segment| {
                    let t = (x - segment[0][0]) / (segment[1][0] - segment[0][0]);
                    segment[0][1] + (segment[1][1] - segment[0][1]) * t
                });
            let mut updated = current.clone();
            let insert = updated.partition_point(|point| point[0] < x);
            updated.insert(insert, [x, y]);
            write_curve_points(&mut state.params, channel, &updated);
            state.selected = Some(insert);
            commit_now = true;
        }
        let can_delete = state
            .selected
            .is_some_and(|index| index > 0 && index + 1 < current.len());
        if ui
            .add_enabled(
                !topology_locked && can_delete,
                egui::Button::new("Delete point"),
            )
            .clicked()
        {
            let mut updated = current;
            let index = state.selected.take().unwrap();
            updated.remove(index);
            write_curve_points(&mut state.params, channel, &updated);
            commit_now = true;
        }
        if ui
            .add_enabled(!topology_locked, egui::Button::new("Reset channel"))
            .clicked()
        {
            write_curve_points(&mut state.params, channel, &identity_curve);
            state.selected = None;
            commit_now = true;
        }
    });
    if background.clicked() && !point_clicked && !topology_locked && points.len() < 10 {
        if let Some(position) = background.interact_pointer_pos() {
            let x = ((position.x - rect.left()) / rect.width()).clamp(0., 1.) as f64;
            if x > 0.001 && x < 0.999 {
                let mut updated = points;
                let y = updated
                    .windows(2)
                    .find(|segment| x >= segment[0][0] && x <= segment[1][0])
                    .map_or(x, |segment| {
                        let t = (x - segment[0][0]) / (segment[1][0] - segment[0][0]);
                        segment[0][1] + (segment[1][1] - segment[0][1]) * t
                    });
                let insert = updated.partition_point(|point| point[0] < x);
                updated.insert(insert, [x, y]);
                write_curve_points(&mut state.params, channel, &updated);
                state.selected = Some(insert);
                commit_now = true;
            }
        }
    }
    if let Some(index) = state.selected {
        let current = current_curve_points(effect, &state.params, channel);
        if let Some(point) = current.get(index) {
            let point_x = point[0];
            let point_y = point[1];
            ui.horizontal(|ui| {
                if index == 0 || index + 1 == current.len() {
                    ui.weak(format!("X {} fixed", if index == 0 { "0" } else { "1" }));
                } else {
                    let low = current[index - 1][0] + 0.001;
                    let high = current[index + 1][0] - 0.001;
                    let mut x = point_x;
                    if ui
                        .add(icons::Number::new(&mut x).range(low..=high).speed(0.01))
                        .changed()
                    {
                        let mut updated = current.clone();
                        updated[index][0] = x;
                        write_curve_points(&mut state.params, channel, &updated);
                        commit_now = true;
                    }
                }
                let mut y = point_y;
                if ui
                    .add(icons::Number::new(&mut y).range(0.0..=y_max).speed(0.01))
                    .changed()
                {
                    let mut updated = current.clone();
                    updated[index][1] = y;
                    write_curve_points(&mut state.params, channel, &updated);
                    commit_now = true;
                }
            });
        }
    }
    if state.dragging.is_some() && ui.input(|input| input.pointer.primary_released()) {
        state.dragging = None;
        commit_now |= state.drag_changed;
        state.drag_changed = false;
    }
    if commit_now {
        effect.params = state.params.clone();
        *changed = true;
    }
    ui.ctx().data_mut(|data| data.insert_temp(identity, state));
}

pub(super) fn set_effect_numeric_key(
    effect: &mut aetherflow_headless::document::Effect,
    property: &str,
    time: aetherflow_headless::document::Time,
    value: serde_json::Value,
) {
    use aetherflow_headless::document::{Key, Track};
    let held = aetherflow_headless::effects::parameter_requires_hold(&effect.kind, property);
    let track = effect
        .animation
        .entry(property.to_owned())
        .or_insert_with(|| Track {
            property: property.to_owned(),
            interpolation: if held { "hold" } else { "linear" }.into(),
            keys: Vec::new(),
        });
    let tangents = track
        .keys
        .iter()
        .find(|key| key.time == time)
        .and_then(|key| key.tangents);
    if held {
        track.interpolation = "hold".into();
    }
    track.keys.retain(|key| key.time != time);
    track.keys.push(Key {
        time,
        value,
        tangents,
    });
    track.keys.sort_by(|a, b| a.time.compare(b.time));
}

pub(super) fn remove_effect_numeric_key(
    effect: &mut aetherflow_headless::document::Effect,
    property: &str,
    time: aetherflow_headless::document::Time,
    sampled_value: f64,
) {
    if let Some(track) = effect.animation.get_mut(property) {
        track.keys.retain(|key| key.time != time);
        if track.keys.is_empty() {
            effect.animation.remove(property);
            if property == "amount" {
                effect.amount = sampled_value;
            } else {
                effect.params.insert(property.to_owned(), sampled_value);
            }
        }
    }
}

fn effect_color_group_sample(
    effect: &aetherflow_headless::document::Effect,
    channels: [&str; 3],
    time: aetherflow_headless::document::Time,
) -> [f64; 3] {
    let sampled = aetherflow_headless::effects::animated(effect, time);
    channels.map(|id| aetherflow_headless::effects::parameter(&sampled, id))
}

fn effect_color_group_has_key(
    effect: &aetherflow_headless::document::Effect,
    channels: [&str; 3],
    time: aetherflow_headless::document::Time,
) -> (bool, bool) {
    let count = channels
        .iter()
        .filter(|id| {
            effect
                .animation
                .get(**id)
                .is_some_and(|track| track.keys.iter().any(|key| key.time == time))
        })
        .count();
    (count == channels.len(), count > 0)
}

fn effect_color_group_key_times(
    effect: &aetherflow_headless::document::Effect,
    channels: [&str; 3],
) -> Vec<aetherflow_headless::document::Time> {
    let mut times: Vec<_> = channels
        .iter()
        .filter_map(|id| effect.animation.get(*id))
        .flat_map(|track| track.keys.iter().map(|key| key.time))
        .collect();
    times.sort_by(|a, b| a.compare(*b));
    times.dedup_by(|a, b| a.compare(*b).is_eq());
    times
}

fn set_effect_color_group_values(
    effect: &mut aetherflow_headless::document::Effect,
    channels: [&str; 3],
    time: aetherflow_headless::document::Time,
    color: [f64; 3],
) {
    for (id, value) in channels.into_iter().zip(color) {
        if effect.animation.contains_key(id) {
            set_effect_numeric_key(effect, id, time, serde_json::json!(value));
        } else {
            effect.params.insert(id.into(), value);
        }
    }
}

fn toggle_effect_color_group_key(
    effect: &mut aetherflow_headless::document::Effect,
    channels: [&str; 3],
    time: aetherflow_headless::document::Time,
) {
    let sampled = effect_color_group_sample(effect, channels, time);
    let (full, _) = effect_color_group_has_key(effect, channels, time);
    if full {
        for (id, value) in channels.into_iter().zip(sampled) {
            remove_effect_numeric_key(effect, id, time, value);
        }
    } else {
        for (id, value) in channels.into_iter().zip(sampled) {
            set_effect_numeric_key(effect, id, time, serde_json::json!(value));
        }
    }
}

fn effect_color_group_key_button(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    channels: [&str; 3],
    time: aetherflow_headless::document::Time,
    label: &str,
    navigation: Option<[(bool, &str); 2]>,
) -> [egui::Response; 3] {
    let (full, partial) = effect_color_group_has_key(effect, channels, time);
    let (icon, tip) = if full {
        (
            icons::Icon::KeyframeSet,
            format!("Remove {label} keys at playhead"),
        )
    } else if partial {
        (
            icons::Icon::KeyframePartial,
            format!("Complete partial {label} keys at playhead"),
        )
    } else {
        (
            icons::Icon::Keyframe,
            format!("Set {label} keys at playhead"),
        )
    };
    let controls = icons::animation_controls(ui, icon, &tip, navigation);
    #[cfg(test)]
    record_transform_key(ui, &controls[1]);
    if controls[1].clicked() {
        toggle_effect_color_group_key(effect, channels, time);
    }
    controls
}

#[allow(clippy::too_many_arguments)]
pub(super) fn effect_color_group_at_time(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    label: &str,
    channels: [&str; 3],
    time: aetherflow_headless::document::Time,
    srgb: bool,
) -> Option<aetherflow_headless::document::Time> {
    let sampled = effect_color_group_sample(effect, channels, time);
    let previous = effect_color_group_key_times(effect, channels)
        .into_iter()
        .rfind(|key| key.compare(time).is_lt());
    let next = effect_color_group_key_times(effect, channels)
        .into_iter()
        .find(|key| key.compare(time).is_gt());
    let mut navigate = None;
    let previous_label = format!("Previous {label} key");
    let next_label = format!("Next {label} key");
    let effect = std::cell::RefCell::new(effect);
    let edited_this_frame = std::cell::Cell::new(false);
    compact_transform_row_with_leading(
        ui,
        label,
        |ui| {
            let [prev, key, last] = effect_color_group_key_button(
                ui,
                &mut effect.borrow_mut(),
                channels,
                time,
                label,
                Some([
                    (previous.is_some(), &previous_label),
                    (next.is_some(), &next_label),
                ]),
            );
            if key.clicked() {
                edited_this_frame.set(true);
            }
            if prev.clicked() {
                navigate = previous;
            }
            if last.clicked() {
                navigate = next;
            }
        },
        |ui| {
            let mut color = sampled;
            let edited = if srgb {
                icons::srgb_color_picker(ui, &mut color)
            } else {
                icons::color_picker(ui, &mut color)
            };
            if edited {
                set_effect_color_group_values(&mut effect.borrow_mut(), channels, time, color);
                edited_this_frame.set(true);
            }
        },
    );
    *changed |= edited_this_frame.get();
    navigate
}

pub(super) fn effect_time_to_frame(
    document: &aetherflow_headless::document::Document,
    time: aetherflow_headless::document::Time,
) -> i64 {
    let last = aetherflow_headless::editor::timeline_frames(document)
        .unwrap_or(1)
        .saturating_sub(1);
    (time.seconds() * document.composition().fps.seconds())
        .round()
        .clamp(0.0, last as f64) as i64
}

#[cfg(test)]
pub(super) fn effect_parameters(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
) {
    let identity = ui.id().with(("effect-parameters", effect.kind.clone()));
    effect_parameters_with_identity(ui, effect, changed, identity);
}

pub(super) fn effect_parameters_with_identity(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
) {
    let mut lane = None;
    let _ = effect_parameters_at_time(
        ui,
        effect,
        changed,
        identity,
        None,
        None,
        None,
        &mut lane,
        [1., 1.],
        None,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn effect_parameters_with_context(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
    time: Option<aetherflow_headless::document::Time>,
    controls_width: Option<f32>,
    target_property: Option<&str>,
    lane: &mut Option<EffectLaneDraw<'_>>,
    source: Option<super::color_adjustments_ui::InputSource<'_>>,
    session: u64,
    revision: u64,
    depth: u32,
    state: &mut super::color_adjustments_ui::State,
) -> Option<aetherflow_headless::document::Time> {
    if matches!(
        effect.kind.as_str(),
        "studio.aetherflow.levels" | "studio.aetherflow.hue-saturation"
    ) {
        super::color_adjustments_ui::show(
            ui,
            state,
            effect,
            changed,
            identity,
            time,
            controls_width,
            lane,
            source,
            session,
            revision,
            depth,
        );
        None
    } else {
        use super::color_adjustments_ui::InputSource;
        let extent = match &source {
            Some(InputSource::Workflow { workflow, .. }) => [workflow.width, workflow.height],
            Some(
                InputSource::Layer { document, .. }
                | InputSource::CompositionGraph { document, .. },
            ) => [document.composition().width, document.composition().height],
            None => [1, 1],
        }
        .map(|dimension| f64::from(dimension.max(1)));
        let ramp_target = if aetherflow_headless::effects::is_gradient(&effect.kind) {
            source.map(|source| {
                (
                    RampOwner::from_input(source, effect, revision),
                    session,
                    revision,
                )
            })
        } else {
            None
        };
        effect_parameters_at_time(
            ui,
            effect,
            changed,
            identity,
            time,
            controls_width,
            target_property,
            lane,
            extent,
            ramp_target,
        )
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn effect_parameters_with_context_at_time_and_lane(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
    time: aetherflow_headless::document::Time,
    controls_width: f32,
    source: Option<super::color_adjustments_ui::InputSource<'_>>,
    session: u64,
    revision: u64,
    depth: u32,
    state: &mut super::color_adjustments_ui::State,
    mut draw_lane: impl FnMut(&mut egui::Ui, &mut aetherflow_headless::document::Effect, &str),
) -> Option<aetherflow_headless::document::Time> {
    let mut lane = Some(&mut draw_lane as EffectLaneDraw<'_>);
    effect_parameters_with_context(
        ui,
        effect,
        changed,
        identity,
        Some(time),
        Some(controls_width),
        None,
        &mut lane,
        source,
        session,
        revision,
        depth,
        state,
    )
}

#[allow(clippy::too_many_arguments)] // Carries optional time and layout context through shared effect controls.
fn effect_parameters_at_time(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
    time: Option<aetherflow_headless::document::Time>,
    timeline_width: Option<f32>,
    target_property: Option<&str>,
    lane: &mut Option<EffectLaneDraw<'_>>,
    extent: [f64; 2],
    ramp_target: Option<(RampOwner, u64, u64)>,
) -> Option<aetherflow_headless::document::Time> {
    use aetherflow_headless::effects;
    let gradient = effects::is_gradient(&effect.kind);
    let ramp_shape = if gradient {
        effects::parameter(effect, "ramp_shape")
    } else {
        0.
    };
    let endpoint_ramp = ramp_shape != 0.;
    if gradient && !endpoint_ramp {
        ramp_shape_control(ui, effect, changed, identity, ramp_shape);
    }
    if effect.kind == "particles" {
        particle_effect_parameters(ui, effect, changed, time, timeline_width, lane);
        return None;
    }
    if !endpoint_ramp
        && !matches!(
            effect.kind.as_str(),
            effects::UNMULT_ID
                | effects::REPEAT_TILE_ID
                | effects::FILL_ID
                | effects::CHANNEL_MIXER_ID
                | effects::FRACTAL_NOISE_ID
                | effects::POSTERIZE_ID
                | effects::THRESHOLD_ID
                | effects::BRIGHTNESS_CONTRAST_ID
                | effects::VIBRANCE_ID
                | effects::BLACK_WHITE_ID
                | effects::TRITONE_ID
                | effects::SHIFT_CHANNELS_ID
                | effects::COLOR_BALANCE_ID
                | effects::CHANNEL_THRESHOLD_ID
                | effects::RGB_THRESHOLD_ID
                | effects::GAUSSIAN_BLUR_LEGACY_ID
                | effects::PAGE_CURL_ID
                | effects::PALETTE_MAP_ID
                | effects::GLASS_RELIEF_ID
                | effects::PLASTIC_SHADING_ID
                | effects::RAINFALL_ID
                | effects::SNOWFALL_ID
                | effects::WATER_RIPPLES_ID
                | effects::WAVE_WORLD_ID
                | effects::BUBBLES_ID
                | effects::STARFIELD_ID
                | effects::SURFACE_FIBERS_ID
                | effects::CARD_WIPE_ID
                | effects::CYLINDER_WRAP_ID
                | effects::SPHERE_WRAP_ID
                | effects::BEZIER_WARP_ID
                | effects::ORGANIC_DISPLACEMENT_ID
                | effects::DETAIL_UPSCALE_ID
                | effects::COLOR_PROFILE_CONVERTER_ID
                | effects::SCREEN_KEY_ID
                | effects::TIMECODE_OVERLAY_ID
                | effects::NUMBERS_OVERLAY_ID
                | effects::WRITE_ON_ID
                | effects::PAINT_BEADS_ID
                | effects::PIXEL_SCATTER_ID
                | effects::BALL_GRID_ID
                | effects::SURFACE_SPOTLIGHT_ID
                | effects::BASIC_3D_ID
                | effects::COLOR_GRADING_ID
                | effects::ADD_GRAIN_ID
                | effects::REMOVE_GRAIN_ID
                | effects::VR_BLUR_ID
                | effects::VR_DENOISE_ID
                | effects::VR_GLOW_ID
                | effects::VR_FRACTAL_NOISE_ID
                | effects::VR_COLOR_GRADIENTS_ID
                | effects::VR_DIGITAL_GLITCH_ID
                | effects::VR_PLANE_TO_SPHERE_ID
                | effects::VR_SPHERE_TO_PLANE_ID
                | effects::VR_CONVERTER_ID
                | effects::BEVEL_ALPHA_ID
                | effects::BEVEL_EDGES_ID
                | effects::RADIAL_SHADOW_ID
                | effects::CARTOON_ID
                | effects::BRUSH_STROKES_ID
                | effects::VR_ROTATE_SPHERE_ID
                | effects::VR_SHARPEN_ID
                | effects::VR_CHROMATIC_ABERRATIONS_ID
                | effects::WARP_ID
                | effects::ADVANCED_LIGHTNING_ID
                | effects::WARP_DISSOLVE_ID
                | effects::CINEON_CONVERTER_ID
                | effects::BLOCK_REVEAL_ID
                | effects::LUMINANCE_IMAGE_WIPE_ID
                | effects::SERRATED_WIPE_ID
                | effects::TWIST_WIPE_ID
                | effects::GLASS_WIPE_ID
                | effects::AUTO_LEVELS_ID
                | effects::AUTO_CONTRAST_ID
                | effects::AUTO_COLOR_ID
                | effects::EQUALIZE_ID
                | effects::CURL_NOISE_ID
                | effects::HEXAGONAL_TILES_ID
                | effects::FILM_BURN_ID
                | effects::MEDIAN_LEGACY_ID
                | effects::LINE_REMOVAL_ID
                | effects::REFINE_SOFT_MATTE_ID
                | effects::REFINE_HARD_MATTE_ID
                | effects::SOURCE_COMPOSITE_ID
                | effects::COLOR_KEY_ID
                | effects::KEY_CLEANER_ID
                | effects::COLOR_RANGE_ID
                | effects::COLOR_DIFFERENCE_KEY_ID
                | effects::SPILL_SUPPRESSOR_ID
                | effects::ADVANCED_SPILL_SUPPRESSOR_ID
                | effects::EXTRACT_ID
                | effects::LINEAR_COLOR_KEY_ID
                | effects::VARIABLE_RADIAL_BLUR_ID
                | effects::CAMERA_LENS_BLUR_ID
                | effects::SELECTIVE_COLOR_ID
                | effects::COLORAMA_ID
                | effects::WAVE_WARP_ID
                | effects::EYEDROPPER_FILL_ID
                | effects::RADIO_WAVES_ID
                | effects::PERSPECTIVE_PIN_ID
                | effects::WOVEN_THREADS_ID
                | effects::FRACTAL_ID
                | effects::DUAL_LENS_WARP_ID
                | effects::LIGHT_RAYS_ID
                | effects::RADIAL_LIGHT_BURST_ID
                | effects::LENS_FLARE_ID
                | effects::CELL_PATTERN_ID
                | effects::FLEXIBLE_BEND_ID
                | effects::TWO_POINT_BEND_ID
                | effects::DIRECTIONAL_SMEAR_ID
                | effects::SPLIT_WARP_ID
                | effects::DUAL_SPLIT_WARP_ID
                | effects::COLOR_NEUTRALIZER_ID
                | effects::SHADOW_HIGHLIGHT_ID
                | effects::CHANNEL_BLUR_ID
                | effects::CROSS_BLUR_ID
                | effects::BILATERAL_BLUR_ID
                | effects::SMART_BLUR_ID
                | effects::TWIRL_LEGACY_ID
                | effects::SLANT_ID
                | effects::REDUCE_INTERLACE_FLICKER_ID
                | effects::FAST_RADIAL_BLUR_ID
                | effects::PULSED_RIPPLE_ID
                | effects::TRANSFORM_EFFECT_ID
                | effects::CORNER_PIN_ID
                | effects::OPTICS_COMPENSATION_ID
                | effects::TILE_GRID_ID
                | effects::MAGNIFY_ID
                | effects::CHANGE_TO_COLOR_ID
                | effects::LEVELS_INDIVIDUAL_ID
                | effects::OCIO_CDL_TRANSFORM_ID
                | effects::BROADCAST_COLORS_ID
                | effects::CHANGE_COLOR_ID
                | effects::MATTE_CHOKER_ID
                | effects::LIGHT_SWEEP_ID
                | effects::LENS_DISTORTION_ID
                | effects::SCALED_TILES_ID
                | effects::BEAM_ID
                | effects::RIPPLE_ID
                | effects::FOUR_COLOR_GRADIENT_ID
                | effects::ELLIPSE_ID
                | effects::CHECKERBOARD_ID
                | effects::GRID_ID
                | effects::CIRCLE_ID
                | effects::TWIRL_ID
                | effects::SPHERIZE_ID
                | effects::BULGE_ID
                | effects::OFFSET_ID
                | effects::POLAR_COORDINATES_ID
                | effects::MIRROR_ID
                | effects::HDR_COMPANDER_ID
                | effects::HDR_HIGHLIGHT_COMPRESSION_ID
                | effects::OUT_OF_RANGE_DISPLAY_ID
                | effects::SCALE_WIPE_ID
                | effects::RADIAL_SCALE_WIPE_ID
                | effects::LIGHT_WIPE_ID
                | effects::NOISE_HLS_ID
                | effects::NOISE_HLS_AUTO_ID
                | effects::CHANNEL_COMBINER_ID
                | effects::NOISE_ALPHA_ID
                | effects::MEDIAN_ID
                | effects::DUST_SCRATCHES_ID
                | effects::BLOCK_DISSOLVE_ID
                | effects::IRIS_WIPE_ID
                | effects::GRID_WIPE_ID
                | effects::LINE_SWEEP_ID
                | effects::MULTI_TONE_TINT_ID
                | effects::CONVOLUTION_KERNEL_ID
                | effects::MOSAIC_ID
                | effects::SIMPLE_CHOKER_ID
                | effects::CHANNEL_OFFSET_ID
                | effects::LEAVE_COLOR_ID
                | effects::VIDEO_LIMITER_ID
                | effects::RADIAL_BLUR_ID
                | effects::KALEIDOSCOPE_ID
                | effects::UNSHARP_MASK_ID
                | effects::MINIMAX_ID
                | effects::COLOR_EMBOSS_ID
                | effects::VIGNETTE_ID
                | effects::SCATTER_ID
                | effects::STROBE_LIGHT_ID
                | effects::ARITHMETIC_ID
                | effects::REMOVE_COLOR_MATTING_ID
                | effects::GAMMA_PEDESTAL_GAIN_ID
                | effects::PHOTO_FILTER_ID
                | effects::FIND_EDGES_ID
                | effects::COLOR_BALANCE_HLS_ID
                | effects::EMBOSS_ID
                | effects::SOLID_COMPOSITE_ID
                | effects::LINEAR_WIPE_ID
                | effects::RADIAL_WIPE_ID
                | effects::VENETIAN_BLINDS_ID
        )
    {
        draw_effect_amount(
            ui,
            effect,
            changed,
            time,
            timeline_width,
            target_property,
            lane,
            false,
        );
        ui.separator();
    }
    if matches!(effect.kind.as_str(), "curves" | "studio.aetherflow.curves") {
        draw_curves_editor(ui, effect, changed, identity.with("curves-editor"));
    }
    let color_groups = match effect.kind.as_str() {
        "tint" | "studio.aetherflow.tint" => vec![
            ("Map black", ["blackR", "blackG", "blackB"]),
            ("Map white", ["whiteR", "whiteG", "whiteB"]),
        ],
        _ if gradient => vec![
            ("Start Color", ["redA", "greenA", "blueA"]),
            ("End Color", ["redB", "greenB", "blueB"]),
        ],
        "chroma_key" => vec![("Screen color", ["screenR", "screenG", "screenB"])],
        effects::FILL_ID => vec![("Color", ["color_r", "color_g", "color_b"])],
        effects::SOLID_COMPOSITE_ID => vec![("Color", ["colorr", "colorg", "colorb"])],
        effects::PHOTO_FILTER_ID => vec![("Color", ["colorr", "colorg", "colorb"])],
        effects::COLOR_KEY_ID => vec![("Key Color", ["keyr", "keyg", "keyb"])],
        effects::SCREEN_KEY_ID => vec![("Screen Color", ["screen_r", "screen_g", "screen_b"])],
        effects::NUMBERS_OVERLAY_ID => vec![("Text Color", ["text_r", "text_g", "text_b"])],
        effects::WRITE_ON_ID => vec![("Color", ["color_r", "color_g", "color_b"])],
        effects::PAINT_BEADS_ID => vec![("Color", ["color_r", "color_g", "color_b"])],
        effects::TIMECODE_OVERLAY_ID => vec![
            ("Text Color", ["text_r", "text_g", "text_b"]),
            ("Box Color", ["box_r", "box_g", "box_b"]),
        ],
        effects::COLOR_DIFFERENCE_KEY_ID => vec![("Key Color", ["keyr", "keyg", "keyb"])],
        effects::SPILL_SUPPRESSOR_ID | effects::ADVANCED_SPILL_SUPPRESSOR_ID => {
            vec![("Key Color", ["keyr", "keyg", "keyb"])]
        }
        effects::LINEAR_COLOR_KEY_ID => vec![("Key Color", ["keyr", "keyg", "keyb"])],
        effects::COLORAMA_ID => vec![
            ("Matching Color", ["keyr", "keyg", "keyb"]),
            ("Custom Stop 1", ["stop_ar", "stop_ag", "stop_ab"]),
            ("Custom Stop 2", ["stop_br", "stop_bg", "stop_bb"]),
            ("Custom Stop 3", ["stop_cr", "stop_cg", "stop_cb"]),
        ],
        effects::RADIO_WAVES_ID => vec![("Color", ["stroker", "strokeg", "strokeb"])],
        effects::LIGHT_RAYS_ID | effects::RADIAL_LIGHT_BURST_ID => {
            vec![("Color", ["rayr", "rayg", "rayb"])]
        }
        effects::LENS_FLARE_ID => vec![
            ("Flare Color", ["flarer", "flareg", "flareb"]),
            ("Spike Color", ["spiker", "spikeg", "spikeb"]),
        ],
        effects::COLOR_NEUTRALIZER_ID => vec![
            (
                "Shadow Unbalance",
                [
                    "shadow_unbalancer",
                    "shadow_unbalanceg",
                    "shadow_unbalanceb",
                ],
            ),
            (
                "Shadow Balance",
                ["shadow_balancer", "shadow_balanceg", "shadow_balanceb"],
            ),
            (
                "Midtone Unbalance",
                [
                    "midtone_unbalancer",
                    "midtone_unbalanceg",
                    "midtone_unbalanceb",
                ],
            ),
            (
                "Midtone Balance",
                ["midtone_balancer", "midtone_balanceg", "midtone_balanceb"],
            ),
            (
                "Highlight Unbalance",
                [
                    "highlight_unbalancer",
                    "highlight_unbalanceg",
                    "highlight_unbalanceb",
                ],
            ),
            (
                "Highlight Balance",
                [
                    "highlight_balancer",
                    "highlight_balanceg",
                    "highlight_balanceb",
                ],
            ),
        ],
        effects::SLANT_ID => vec![("Color", ["fillr", "fillg", "fillb"])],
        effects::CHANGE_TO_COLOR_ID => vec![
            ("From", ["fromr", "fromg", "fromb"]),
            ("To", ["tor", "tog", "tob"]),
        ],
        effects::CHANGE_COLOR_ID => vec![("Color to Change", ["keyr", "keyg", "keyb"])],
        effects::LIGHT_SWEEP_ID => vec![("Light Color", ["colorr", "colorg", "colorb"])],
        effects::PAGE_CURL_ID => vec![("Paper Color", ["paper_r", "paper_g", "paper_b"])],
        effects::SURFACE_SPOTLIGHT_ID => vec![("Color", ["light_r", "light_g", "light_b"])],
        effects::COLOR_GRADING_ID => vec![
            ("Shadow Tint", ["shadow_r", "shadow_g", "shadow_b"]),
            (
                "Highlight Tint",
                ["highlight_r", "highlight_g", "highlight_b"],
            ),
        ],
        effects::VR_GLOW_ID => vec![("Tint Color", ["tint_r", "tint_g", "tint_b"])],
        effects::SURFACE_FIBERS_ID => vec![("Color", ["color_r", "color_g", "color_b"])],
        effects::ORGANIC_DISPLACEMENT_ID => {
            vec![("Light Color", ["light_r", "light_g", "light_b"])]
        }
        effects::CYLINDER_WRAP_ID | effects::SPHERE_WRAP_ID => {
            vec![("Light Color", ["light_r", "light_g", "light_b"])]
        }
        effects::WATER_RIPPLES_ID => vec![("Light Color", ["light_r", "light_g", "light_b"])],
        effects::RAINFALL_ID | effects::SNOWFALL_ID => {
            vec![("Color", ["color_r", "color_g", "color_b"])]
        }
        effects::GLASS_RELIEF_ID | effects::PLASTIC_SHADING_ID => vec![
            ("Light Color", ["light_r", "light_g", "light_b"]),
            (
                "Ambient Color",
                ["ambient_color_r", "ambient_color_g", "ambient_color_b"],
            ),
        ],
        effects::VR_COLOR_GRADIENTS_ID => vec![
            ("Color 1", ["point1_r", "point1_g", "point1_b"]),
            ("Color 2", ["point2_r", "point2_g", "point2_b"]),
            ("Color 3", ["point3_r", "point3_g", "point3_b"]),
            ("Color 4", ["point4_r", "point4_g", "point4_b"]),
            ("Color 5", ["point5_r", "point5_g", "point5_b"]),
            ("Color 6", ["point6_r", "point6_g", "point6_b"]),
            ("Color 7", ["point7_r", "point7_g", "point7_b"]),
            ("Color 8", ["point8_r", "point8_g", "point8_b"]),
        ],
        effects::BEVEL_ALPHA_ID | effects::BEVEL_EDGES_ID => {
            vec![("Light Color", ["light_r", "light_g", "light_b"])]
        }
        effects::RADIAL_SHADOW_ID => vec![("Shadow Color", ["shadow_r", "shadow_g", "shadow_b"])],
        effects::ADVANCED_LIGHTNING_ID => vec![
            ("Core Color", ["corer", "coreg", "coreb"]),
            ("Glow Color", ["glowr", "glowg", "glowb"]),
        ],
        effects::FOUR_COLOR_GRADIENT_ID => vec![
            ("Color 1", ["color1r", "color1g", "color1b"]),
            ("Color 2", ["color2r", "color2g", "color2b"]),
            ("Color 3", ["color3r", "color3g", "color3b"]),
            ("Color 4", ["color4r", "color4g", "color4b"]),
        ],
        effects::ELLIPSE_ID | effects::BEAM_ID => vec![
            ("Inside Color", ["insider", "insideg", "insideb"]),
            ("Outside Color", ["outsider", "outsideg", "outsideb"]),
        ],
        effects::CHECKERBOARD_ID | effects::GRID_ID | effects::CIRCLE_ID => {
            vec![("Color", ["colorr", "colorg", "colorb"])]
        }
        effects::OUT_OF_RANGE_DISPLAY_ID => vec![(
            "Highlight Color",
            ["highlightr", "highlightg", "highlightb"],
        )],
        effects::LIGHT_WIPE_ID => vec![("Color", ["colorr", "colorg", "colorb"])],
        effects::MULTI_TONE_TINT_ID => vec![
            ("Highlights", ["highlightsr", "highlightsg", "highlightsb"]),
            ("Brights", ["brightsr", "brightsg", "brightsb"]),
            ("Midtones", ["midtonesr", "midtonesg", "midtonesb"]),
            ("Darktones", ["darktonesr", "darktonesg", "darktonesb"]),
            ("Shadows", ["shadowsr", "shadowsg", "shadowsb"]),
        ],
        effects::LEAVE_COLOR_ID => vec![("Color to Leave", ["keepr", "keepg", "keepb"])],
        effects::VIDEO_LIMITER_ID => {
            vec![("Gamut Warning Color", ["warningr", "warningg", "warningb"])]
        }
        effects::STROBE_LIGHT_ID => vec![("Strobe Color", ["colorr", "colorg", "colorb"])],
        effects::REMOVE_COLOR_MATTING_ID => {
            vec![(
                "Background Color",
                ["backgroundr", "backgroundg", "backgroundb"],
            )]
        }
        effects::BLACK_WHITE_ID => vec![("Tint Color", ["tintr", "tintg", "tintb"])],
        effects::TRITONE_ID => vec![
            ("Highlights", ["highlightsr", "highlightsg", "highlightsb"]),
            ("Midtones", ["midtonesr", "midtonesg", "midtonesb"]),
            ("Shadows", ["shadowsr", "shadowsg", "shadowsb"]),
        ],
        aetherflow_headless::plugin_api::BUILTIN_DROP_SHADOW_ID => {
            vec![("Shadow color", ["red", "green", "blue"])]
        }
        _ => vec![],
    };
    let mut navigate = None;
    for (index, (label, channels)) in color_groups.iter().enumerate() {
        if endpoint_ramp {
            let (heading, axes, default_y) = if index == 0 {
                ("Start of Ramp", effects::RAMP_START, 0.)
            } else {
                ("End of Ramp", effects::RAMP_END, 1.)
            };
            let pick = ramp_target
                .as_ref()
                .map(|(owner, session, revision)| RampPick {
                    owner: owner.clone(),
                    axes,
                    session: *session,
                    revision: *revision,
                });
            let grouped = ui.available_width() >= 156.;
            if grouped {
                if let Some(width) = timeline_width.filter(|_| lane.is_some()) {
                    fixed_timeline_column(
                        ui,
                        width.min(ui.available_width()),
                        PROPERTY_ROW_HEIGHT,
                        |ui| {
                            ramp_point_row(
                                ui,
                                effect,
                                changed,
                                heading,
                                axes,
                                extent,
                                time,
                                pick.as_ref(),
                            )
                        },
                    );
                } else {
                    ramp_point_row(
                        ui,
                        effect,
                        changed,
                        heading,
                        axes,
                        extent,
                        time,
                        pick.as_ref(),
                    );
                }
            }
            if lane.is_some() || !grouped {
                if !grouped {
                    compact_transform_row(ui, heading, |ui| {
                        ramp_pick_button(ui, pick.as_ref(), heading)
                    });
                }
                for ((id, axis), (default, scale)) in axes
                    .into_iter()
                    .zip(["X", "Y"])
                    .zip([0.5, default_y].into_iter().zip(extent))
                {
                    let label = if target_property == Some(id) {
                        format!("● {axis}")
                    } else {
                        axis.into()
                    };
                    effect_parameter_field_at_time_with_lane_scale(
                        ui,
                        effect,
                        changed,
                        id,
                        &label,
                        default,
                        -16.,
                        16.,
                        false,
                        time,
                        timeline_width,
                        lane,
                        scale,
                    );
                }
            }
        }
        if let Some(time) = time {
            if lane.is_some() {
                egui::CollapsingHeader::new(*label)
                    .id_salt((identity, "timeline-color", label))
                    .default_open(true)
                    .show_unindented(ui, |ui| {
                        let width = timeline_width
                            .unwrap_or(ui.available_width())
                            .min(ui.available_width());
                        fixed_timeline_column(ui, width, PROPERTY_ROW_HEIGHT, |ui| {
                            navigate = effect_color_group_at_time(
                                ui,
                                effect,
                                changed,
                                label,
                                *channels,
                                time,
                                effect.kind == "chroma_key",
                            )
                            .or(navigate);
                        });
                        for (channel, channel_label) in channels.iter().zip(["R", "G", "B"]) {
                            if lane.is_some() {
                                let row_label = if target_property == Some(*channel) {
                                    format!("● {channel_label}")
                                } else {
                                    channel_label.to_owned()
                                };
                                effect_parameter_field_at_time_with_lane(
                                    ui,
                                    effect,
                                    changed,
                                    channel,
                                    &row_label,
                                    aetherflow_headless::effects::parameter(effect, channel),
                                    0.,
                                    1.,
                                    false,
                                    Some(time),
                                    timeline_width,
                                    lane,
                                );
                            }
                        }
                    });
            } else {
                navigate = effect_color_group_at_time(
                    ui,
                    effect,
                    changed,
                    label,
                    *channels,
                    time,
                    effect.kind == "chroma_key",
                )
                .or(navigate);
            }
        } else {
            icons::property_row(ui, label, |ui| {
                let mut color =
                    channels.map(|k| aetherflow_headless::effects::parameter(effect, k));
                if if effect.kind == "chroma_key" {
                    icons::srgb_color_picker(ui, &mut color)
                } else {
                    icons::color_picker(ui, &mut color)
                } {
                    for (k, v) in channels.iter().zip(color) {
                        effect.params.insert((*k).into(), v);
                    }
                    *changed = true;
                }
            });
        }
    }
    if endpoint_ramp {
        ramp_shape_control(ui, effect, changed, identity, ramp_shape);
        effect_parameter_field_at_time_with_lane(
            ui,
            effect,
            changed,
            "ramp_scatter",
            "Ramp Scatter",
            0.,
            0.,
            100.,
            false,
            time,
            timeline_width,
            lane,
        );
        draw_effect_amount(
            ui,
            effect,
            changed,
            time,
            timeline_width,
            target_property,
            lane,
            true,
        );
        effect_number_row(ui, "", |ui| {
            if ui.button("Swap Colors").clicked() {
                swap_ramp_colors(effect);
                *changed = true;
            }
        });
        return navigate;
    }
    let manifest = aetherflow_headless::plugin_api::bundled_manifest(&effect.kind)
        .cloned()
        .or_else(|| aetherflow_headless::plugin_api::external_effect_manifest(&effect.kind))
        .or_else(|| {
            aetherflow_headless::plugin_api::shipped_external_effect_manifest(&effect.kind).cloned()
        });
    if let Some(manifest) = manifest {
        let curves_effect = matches!(effect.kind.as_str(), "curves" | "studio.aetherflow.curves");
        let mut section = None;
        for parameter in manifest
            .parameters
            .iter()
            .filter(|parameter| parameter.id != "amount")
            .filter(|parameter| !gradient || !parameter.id.starts_with("ramp_"))
            .filter(|parameter| {
                !curves_effect
                    || !matches!(
                        parameter.id.as_str(),
                        "black" | "shadow" | "mid" | "light" | "white"
                    ) && !parameter.id.starts_with("curve_")
            })
        {
            if color_groups
                .iter()
                .any(|(_, channels)| channels.contains(&parameter.id.as_str()))
            {
                continue;
            }
            if let Some(next_section) = effect_parameter_section(&effect.kind, &parameter.id) {
                if section != Some(next_section) {
                    effect_section_heading(ui, next_section, timeline_width);
                    section = Some(next_section);
                }
            }
            let default = parameter.default.as_f64().unwrap_or(0.);
            let minimum = parameter
                .minimum
                .as_ref()
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(default);
            let maximum = parameter
                .maximum
                .as_ref()
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(default);
            let track_time = if matches!(parameter.value_type.as_str(), "number" | "integer")
                && parameter
                    .minimum
                    .as_ref()
                    .and_then(serde_json::Value::as_f64)
                    .is_some()
                && parameter
                    .maximum
                    .as_ref()
                    .and_then(serde_json::Value::as_f64)
                    .is_some()
            {
                time
            } else {
                None
            };
            let name = if effect.kind == effects::SELECTIVE_COLOR_ID && parameter.id != "method" {
                parameter
                    .name
                    .split_once(' ')
                    .map_or(parameter.name.as_str(), |(_, ink)| ink)
            } else {
                parameter.name.as_str()
            };
            let row_label = if target_property == Some(parameter.id.as_str()) {
                format!("● {name}")
            } else {
                name.to_owned()
            };
            if matches!(parameter.value_type.as_str(), "number" | "integer") {
                let display_scale = if effect.kind == effects::FILL_ID && parameter.id == "opacity"
                {
                    100.
                } else {
                    1.
                };
                effect_parameter_field_at_time_with_lane_scale(
                    ui,
                    effect,
                    changed,
                    &parameter.id,
                    &row_label,
                    default,
                    minimum,
                    maximum,
                    parameter.value_type == "integer",
                    track_time,
                    timeline_width,
                    lane,
                    display_scale,
                );
            } else {
                effect_parameter_field(
                    ui,
                    effect,
                    changed,
                    &parameter.id,
                    &row_label,
                    default,
                    minimum,
                    maximum,
                    false,
                );
            }
        }
    } else {
        let mut section = None;
        for (id, label, default, min, max) in aetherflow_headless::effects::parameters(&effect.kind)
        {
            if gradient && id.starts_with("ramp_") {
                continue;
            }
            if color_groups
                .iter()
                .any(|(_, channels)| channels.contains(&id))
            {
                continue;
            }
            if let Some(next_section) = effect_parameter_section(&effect.kind, id) {
                if section != Some(next_section) {
                    effect_section_heading(ui, next_section, timeline_width);
                    section = Some(next_section);
                }
            }
            let integer = aetherflow_headless::effects::parameter_is_integer(&effect.kind, id);
            let row_label = if target_property == Some(id) {
                format!("● {label}")
            } else {
                label.to_owned()
            };
            effect_parameter_field_at_time_with_lane(
                ui,
                effect,
                changed,
                id,
                &row_label,
                default,
                min,
                max,
                integer,
                time,
                timeline_width,
                lane,
            );
        }
    }
    navigate
}

fn ramp_shape_control(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
    shape: f64,
) {
    let mut selected = shape;
    compact_transform_row(ui, "Ramp Shape", |ui| {
        egui::ComboBox::from_id_salt(identity.with("ramp-shape"))
            .selected_text(match shape {
                1. => "Linear",
                2. => "Radial",
                _ => "Legacy Angle",
            })
            .width(ui.available_width().clamp(20., 110.))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut selected, 1., "Linear");
                ui.selectable_value(&mut selected, 2., "Radial");
                ui.selectable_value(&mut selected, 0., "Legacy Angle");
            });
    });
    if selected != shape {
        effect.params.insert("ramp_shape".into(), selected);
        *changed = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn ramp_point_row(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    label: &str,
    axes: [&str; 2],
    extent: [f64; 2],
    time: Option<aetherflow_headless::document::Time>,
    pick: Option<&RampPick>,
) {
    use aetherflow_headless::effects;
    let sample = time.map(|time| effects::animated(effect, time));
    let point = axes.map(|id| effects::parameter(sample.as_ref().unwrap_or(effect), id));
    let mut next = point;
    let changed_cell = std::cell::Cell::new(*changed);
    let effect = std::cell::RefCell::new(&mut *effect);
    icons::property_columns(
        ui,
        PROPERTY_ANIMATION_GUTTER,
        |ui| {
            let effect = &mut **effect.borrow_mut();
            if let Some(time) = time {
                let keyed = axes.iter().all(|id| {
                    effect
                        .animation
                        .get(*id)
                        .is_some_and(|track| track.keys.iter().any(|key| key.time == time))
                });
                let icon = if keyed {
                    icons::Icon::KeyframeSet
                } else {
                    icons::Icon::Keyframe
                };
                let tip = if keyed {
                    "Remove point key"
                } else {
                    "Set point key"
                };
                let key_button = icons::animation_key(ui, icon, tip);
                #[cfg(test)]
                record_transform_key(ui, &key_button);
                if key_button.clicked() {
                    for (id, value) in axes.into_iter().zip(point) {
                        if keyed {
                            remove_effect_numeric_key(effect, id, time, value);
                        } else {
                            set_effect_numeric_key(effect, id, time, serde_json::json!(value));
                        }
                    }
                    changed_cell.set(true);
                }
            }
        },
        |ui, width| {
            ui.add_sized(
                [width, PROPERTY_ROW_HEIGHT],
                egui::Label::new(label).truncate(),
            )
            .on_hover_text(label);
        },
        |ui| {
            let effect = &mut **effect.borrow_mut();
            let width = icons::property_field_width(ui.available_width() - 26., 2);
            for (index, axis) in ["X ", "Y "].into_iter().enumerate() {
                let id = axes[index];
                let size = extent[index];
                let mut pixels = point[index] * size;
                let mut number = icons::Number::new(&mut pixels)
                    .prefix(axis)
                    .range(-16. * size..=16. * size)
                    .speed(if size > 1. { 0.5 } else { 0.01 });
                if time.is_some() {
                    number = number.expression(
                        effect
                            .expressions
                            .get(id)
                            .map(|formula| formula.source.as_str()),
                    );
                }
                let response = ui.add_sized([width, PROPERTY_ROW_HEIGHT], number);
                if response.changed() {
                    next[index] = pixels / size;
                }
                if let Some((_, effect_identity)) = effect_row_identity(ui, effect) {
                    effect_reveal_label(ui, response.clone(), effect_identity, id);
                }
                update_effect_formula(ui, effect, response, id, &changed_cell);
            }
            ramp_pick_button(ui, pick, label);
        },
    );
    let effect = effect.into_inner();
    *changed = changed_cell.get();
    for (index, id) in axes.into_iter().enumerate() {
        if next[index] != point[index] {
            if let Some(time) = time.filter(|_| effect.animation.contains_key(id)) {
                set_effect_numeric_key(effect, id, time, serde_json::json!(next[index]));
            } else {
                effect.params.insert(id.into(), next[index]);
            }
            *changed = true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_effect_amount(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    time: Option<aetherflow_headless::document::Time>,
    timeline_width: Option<f32>,
    target_property: Option<&str>,
    lane: &mut Option<EffectLaneDraw<'_>>,
    endpoint_ramp: bool,
) {
    let amount_label = match effect.kind.as_str() {
        _ if endpoint_ramp => "Blend With Original".to_owned(),
        "blur" => "Radius".to_owned(),
        "particles" => "Count".to_owned(),
        "hue" => "Degrees".to_owned(),
        "curves" | "studio.aetherflow.curves" => "Amount".to_owned(),
        _ if aetherflow_headless::plugin_api::bundled_manifest(&effect.kind).is_some() => {
            aetherflow_headless::plugin_api::bundled_manifest(&effect.kind)
                .and_then(|manifest| {
                    manifest
                        .parameters
                        .iter()
                        .find(|parameter| parameter.id == "amount")
                })
                .map_or_else(|| "Amount".to_owned(), |parameter| parameter.name.clone())
        }
        _ => aetherflow_headless::plugin_api::external_effect_manifest(&effect.kind)
            .or_else(|| {
                aetherflow_headless::plugin_api::shipped_external_effect_manifest(&effect.kind)
                    .cloned()
            })
            .and_then(|manifest| {
                manifest
                    .parameters
                    .into_iter()
                    .find(|parameter| parameter.id == "amount")
            })
            .map_or_else(|| "Amount".to_owned(), |parameter| parameter.name),
    };
    let sampled_amount = time.map_or(effect.amount, |time| {
        aetherflow_headless::effects::animated(effect, time).amount
    });
    let has_amount_track = effect.animation.contains_key("amount");
    let key_exists = time.is_some_and(|time| {
        effect
            .animation
            .get("amount")
            .is_some_and(|track| track.keys.iter().any(|key| key.time == time))
    });
    let amount_row_label = if target_property == Some("amount") {
        format!("● {amount_label}")
    } else {
        amount_label
    };
    let changed_cell = std::cell::Cell::new(*changed);
    effect_number_row_with_lane_leading(
        ui,
        (&amount_row_label, "amount"),
        effect,
        timeline_width,
        lane,
        |ui, effect| {
            if let Some(time) = time {
                if effect_numeric_key_button(
                    ui,
                    effect,
                    "amount",
                    &amount_row_label,
                    time,
                    key_exists,
                    sampled_amount,
                ) {
                    changed_cell.set(true);
                }
            }
        },
        |ui, effect| {
            let mut value = if endpoint_ramp {
                (1. - sampled_amount) * 100.
            } else {
                sampled_amount
            };
            let mut number = icons::Number::new(&mut value)
                .range(aetherflow_headless::effects::range(&effect.kind))
                .speed(0.1);
            if endpoint_ramp {
                number = number.range(0. ..=100.).speed(0.5).suffix("%");
            }
            if time.is_some() {
                number = number.expression(
                    effect
                        .expressions
                        .get("amount")
                        .map(|formula| formula.source.as_str()),
                );
            }
            let response = if timeline_width.is_some() {
                ui.add_sized(
                    [ui.available_width().max(1.), ui.spacing().interact_size.y],
                    number,
                )
            } else {
                ui.add(number)
            };
            if response.changed() {
                let value = if endpoint_ramp {
                    1. - value / 100.
                } else {
                    value
                };
                if let (true, Some(time)) = (has_amount_track, time) {
                    set_effect_numeric_key(effect, "amount", time, serde_json::json!(value));
                } else {
                    effect.amount = value;
                }
                changed_cell.set(true);
            }
            update_effect_formula(ui, effect, response, "amount", &changed_cell);
        },
    );
    *changed = changed_cell.get();
}

fn swap_ramp_colors(effect: &mut aetherflow_headless::document::Effect) {
    use aetherflow_headless::effects::parameter;
    for (start, end) in [("redA", "redB"), ("greenA", "greenB"), ("blueA", "blueB")] {
        let start_value = parameter(effect, start);
        let end_value = parameter(effect, end);
        effect.params.insert(start.into(), end_value);
        effect.params.insert(end.into(), start_value);
        let end_track = effect.animation.remove(end);
        let start_track = effect.animation.remove(start);
        for (id, track) in [(start, end_track), (end, start_track)] {
            if let Some(mut track) = track {
                track.property = id.into();
                effect.animation.insert(id.into(), track);
            }
        }
        let end_expression = effect.expressions.remove(end);
        let start_expression = effect.expressions.remove(start);
        effect.expressions.extend(
            [(start, end_expression), (end, start_expression)]
                .into_iter()
                .filter_map(|(id, expression)| Some((id.into(), expression?))),
        );
    }
}

#[cfg(test)]
#[test]
fn gradient_ramp_swap_preserves_keyed_colors_and_expressions() {
    use aetherflow_headless::{document::Time, effects};
    let mut ramp = effects::new_effect("gradient");
    let time = Time::new(4, 24).unwrap();
    set_effect_numeric_key(&mut ramp, "redA", time, serde_json::json!(0.25));
    effects::set_parameter_expression(&mut ramp, "greenB", "value * 0.5").unwrap();
    let initial = ramp.clone();

    swap_ramp_colors(&mut ramp);
    assert_eq!(effects::parameter(&ramp, "redA"), 1.);
    assert_eq!(ramp.animation["redB"].property, "redB");
    assert_eq!(ramp.animation["redB"].keys[0].value, 0.25);
    assert!(ramp.expressions.contains_key("greenA"));
    assert!(effects::valid(&ramp));

    swap_ramp_colors(&mut ramp);
    assert_eq!(ramp, initial);
}

fn particle_effect_parameters(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    time: Option<aetherflow_headless::document::Time>,
    timeline_width: Option<f32>,
    lane: &mut Option<EffectLaneDraw<'_>>,
) {
    use aetherflow_headless::effects;
    let mut system_enabled = effects::particle_system_enabled(effect);
    if ui
        .checkbox(&mut system_enabled, "Particle System")
        .changed()
    {
        if system_enabled {
            effect.params.insert("particle_system_version".into(), 1.0);
        } else {
            effect.params.remove("particle_system_version");
            effect.sprite_source = None;
        }
        *changed = true;
    }
    ui.separator();
    if !system_enabled {
        effect_number_row(ui, "Count", |ui| {
            *changed |= ui
                .add(
                    icons::Number::new(&mut effect.amount)
                        .range(effects::range("particles"))
                        .speed(0.1),
                )
                .changed();
        });
        ui.strong("Legacy Particles");
        for id in ["size", "speed", "seed"] {
            if let Some((_, label, default, min, max)) = effects::parameters("particles")
                .into_iter()
                .find(|item| item.0 == id)
            {
                effect_parameter_field(
                    ui,
                    effect,
                    changed,
                    id,
                    label,
                    default,
                    min,
                    max,
                    effects::parameter_is_integer("particles", id),
                );
            }
        }
        ui.small("Legacy output retains the original alpha-masked particle generator.");
        return;
    }

    let mut birth_snapshot_v2 = effects::particle_system_version(effect) == 2;
    if ui
        .checkbox(
            &mut birth_snapshot_v2,
            "Sample motion settings at birth (v2)",
        )
        .changed()
    {
        effect.params.insert(
            "particle_system_version".into(),
            if birth_snapshot_v2 { 2.0 } else { 1.0 },
        );
        *changed = true;
    }
    ui.small(
        "V2 can key continuous emission rate, emitter position/size, velocity, lifetime, and seed at birth; sprite size is sampled at render time. Start/end and burst timing stay fixed.",
    );

    ui.small("Generates premultiplied white round dots and replaces the incoming effect image. Time is in composition seconds.");
    ui.strong("Emitter");
    particle_enum_row(
        ui,
        "Shape",
        effect,
        "emitter_shape",
        &["Point", "Box", "Curve", "Image"],
        changed,
    );
    let shape = aetherflow_headless::effects::parameter(effect, "emitter_shape").round();
    if shape == 0.0 || shape == 1.0 {
        let _ = particle_param_row_with_lane(
            ui,
            effect,
            changed,
            "emitter_x",
            time,
            timeline_width,
            lane,
        );
        let _ = particle_param_row_with_lane(
            ui,
            effect,
            changed,
            "emitter_y",
            time,
            timeline_width,
            lane,
        );
    }
    if shape == 1.0 {
        let _ = particle_param_row_with_lane(
            ui,
            effect,
            changed,
            "emitter_width",
            time,
            timeline_width,
            lane,
        );
        let _ = particle_param_row_with_lane(
            ui,
            effect,
            changed,
            "emitter_height",
            time,
            timeline_width,
            lane,
        );
    }
    if shape == 3.0 {
        ui.small("Birth positions are sampled from alpha in the selected image layer.");
    }
    let one_per_pixel = effect.emitter_source.as_ref().is_some_and(|binding| {
        matches!(
            binding.sampling,
            aetherflow_headless::document::ParticleEmitterSampling::OnePerEligiblePixel { .. }
        )
    });
    if one_per_pixel {
        ui.small("Each eligible source pixel creates one particle in a burst.");
    }

    ui.separator();
    ui.strong("Emission");
    if one_per_pixel {
        ui.label("One particle per eligible pixel (burst)");
        let _ = particle_param_row_with_lane(
            ui,
            effect,
            changed,
            "burst_time",
            None,
            timeline_width,
            lane,
        );
    } else {
        particle_enum_row(
            ui,
            "Mode",
            effect,
            "emission_mode",
            &["Continuous", "Burst"],
            changed,
        );
        if aetherflow_headless::effects::parameter(effect, "emission_mode").round() == 0.0 {
            for id in ["rate", "start_time", "end_time"] {
                let key_time = (id == "rate"
                    && aetherflow_headless::effects::particle_system_version(effect) == 2)
                    .then_some(time)
                    .flatten();
                let _ = particle_param_row_with_lane(
                    ui,
                    effect,
                    changed,
                    id,
                    key_time,
                    timeline_width,
                    lane,
                );
            }
        } else {
            for id in ["burst_count", "burst_time"] {
                let _ = particle_param_row_with_lane(
                    ui,
                    effect,
                    changed,
                    id,
                    None,
                    timeline_width,
                    lane,
                );
            }
        }
    }

    ui.separator();
    ui.strong("Particle");
    for id in ["seed", "lifetime", "sprite_size"] {
        let _ = particle_param_row_with_lane(ui, effect, changed, id, time, timeline_width, lane);
    }
    particle_appearance_controls(ui, effect, changed);
    particle_over_life_controls(ui, effect, changed);

    ui.separator();
    ui.strong("Motion");
    for id in ["velocity_x", "velocity_y"] {
        let _ = particle_param_row_with_lane(ui, effect, changed, id, time, timeline_width, lane);
    }
}

fn particle_over_life_controls(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
) {
    use aetherflow_headless::document::ParticleOverLifeV1;
    let mut enabled = effect.particle_over_life.is_some();
    if ui
        .checkbox(&mut enabled, "Animate size, opacity, and color over life")
        .changed()
    {
        effect.particle_over_life = enabled.then(|| ParticleOverLifeV1 {
            size: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
            opacity: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
            red: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
            green: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
            blue: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
        });
        *changed = true;
    }
    let Some(curves) = effect.particle_over_life.as_ref() else {
        return;
    };
    ui.small("Curve values multiply the particle’s seeded appearance from birth to death.");
    let mut editor = effect.clone();
    editor.animation.clear();
    editor.params.clear();
    write_curve_points(
        &mut editor.params,
        "master",
        curves.size.as_deref().unwrap_or(&[[0.0, 1.0], [1.0, 1.0]]),
    );
    write_curve_points(
        &mut editor.params,
        "red",
        curves.red.as_deref().unwrap_or(&[[0.0, 1.0], [1.0, 1.0]]),
    );
    write_curve_points(
        &mut editor.params,
        "green",
        curves.green.as_deref().unwrap_or(&[[0.0, 1.0], [1.0, 1.0]]),
    );
    write_curve_points(
        &mut editor.params,
        "blue",
        curves.blue.as_deref().unwrap_or(&[[0.0, 1.0], [1.0, 1.0]]),
    );
    write_curve_points(
        &mut editor.params,
        "alpha",
        curves
            .opacity
            .as_deref()
            .unwrap_or(&[[0.0, 1.0], [1.0, 1.0]]),
    );
    let mut curve_changed = false;
    let editor_id = ui.id().with("particle-over-life-editor");
    draw_curves_editor_channels(
        ui,
        &mut editor,
        &mut curve_changed,
        editor_id,
        ["Size ×", "Red ×", "Green ×", "Blue ×", "Opacity"],
        [4.0, 4.0, 4.0, 4.0, 1.0],
        [[0.0, 1.0], [1.0, 1.0]],
    );
    if curve_changed {
        let points = |slot: &str| current_curve_points(&editor, &editor.params, slot);
        effect.particle_over_life = Some(ParticleOverLifeV1 {
            size: Some(points("master")),
            opacity: Some(points("alpha")),
            red: Some(points("red")),
            green: Some(points("green")),
            blue: Some(points("blue")),
        });
        *changed = true;
    }
}

fn particle_appearance_controls(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
) {
    use aetherflow_headless::document::ParticleAppearanceV1;
    let mut enabled = effect.particle_appearance.is_some();
    if ui
        .checkbox(&mut enabled, "Vary size, rotation, and color")
        .changed()
    {
        effect.particle_appearance = enabled.then(ParticleAppearanceV1::identity);
        *changed = true;
    }
    let Some(appearance) = effect.particle_appearance.as_mut() else {
        return;
    };
    ui.weak("Values are seeded independently per particle.");
    let range_row = |ui: &mut egui::Ui,
                     label: &str,
                     values: &mut [f64; 2],
                     bounds: std::ops::RangeInclusive<f64>,
                     changed: &mut bool| {
        ui.label(label);
        ui.label("Min");
        *changed |= ui
            .add(
                icons::Number::new(&mut values[0])
                    .range(bounds.clone())
                    .speed(0.01),
            )
            .changed();
        ui.label("Max");
        *changed |= ui
            .add(icons::Number::new(&mut values[1]).range(bounds).speed(0.01))
            .changed();
        ui.end_row();
    };
    egui::Grid::new(ui.id().with("particle-appearance-ranges"))
        .num_columns(4)
        .spacing([4.0, 2.0])
        .show(ui, |ui| {
            range_row(
                ui,
                "Size ×",
                &mut appearance.size_multiplier,
                0.0..=4.0,
                changed,
            );
            range_row(
                ui,
                "Rotation °",
                &mut appearance.rotation_degrees,
                -360.0..=360.0,
                changed,
            );
            for (index, name) in ["Red ×", "Green ×", "Blue ×"].into_iter().enumerate() {
                let mut values = [
                    appearance.color_multiplier_min[index],
                    appearance.color_multiplier_max[index],
                ];
                range_row(ui, name, &mut values, 0.0..=4.0, changed);
                appearance.color_multiplier_min[index] = values[0];
                appearance.color_multiplier_max[index] = values[1];
            }
        });
}

fn particle_curve_source_picker(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    sources: &[(String, String)],
    target_layer_id: &str,
    changed: &mut bool,
) {
    use aetherflow_headless::document::{
        ParticleCurveDistribution as Distribution, ParticleCurveEmitter,
    };
    if aetherflow_headless::effects::parameter(effect, "emitter_shape").round() != 2.0 {
        if effect.curve_emitter.take().is_some() {
            *changed = true;
        }
        return;
    }
    let current = effect
        .curve_emitter
        .as_ref()
        .map(|binding| binding.source_layer_id.clone());
    let selected_name = current
        .as_deref()
        .and_then(|id| sources.iter().find(|(source_id, _)| source_id == id))
        .map(|(_, name)| name.as_str())
        .unwrap_or("Choose path layer");
    ui.horizontal(|ui| {
        ui.label("Path source");
        egui::ComboBox::from_id_salt(ui.id().with(("particle-curve-source", target_layer_id)))
            .selected_text(selected_name)
            .show_ui(ui, |ui| {
                for (source_id, name) in sources {
                    if ui
                        .selectable_label(current.as_deref() == Some(source_id.as_str()), name)
                        .clicked()
                    {
                        effect.curve_emitter = Some(ParticleCurveEmitter {
                            source_layer_id: source_id.clone(),
                            distribution: Distribution::Even,
                            start_percent: 0.0,
                            end_percent: 100.0,
                            tangent_speed: 0.0,
                        });
                        *changed = true;
                    }
                }
            });
    });
    if sources.is_empty() {
        ui.colored_label(
            Color32::LIGHT_RED,
            "Add a path layer in this composition first.",
        );
        effect.params.insert("emitter_shape".into(), 0.0);
        effect.curve_emitter = None;
        *changed = true;
        return;
    }
    let Some(binding) = effect.curve_emitter.as_mut() else {
        // Curve is opt-in only when a valid binding can be committed.
        if let Some((source_id, _)) = sources.first() {
            effect.curve_emitter = Some(ParticleCurveEmitter {
                source_layer_id: source_id.clone(),
                distribution: Distribution::Even,
                start_percent: 0.0,
                end_percent: 100.0,
                tangent_speed: 0.0,
            });
            *changed = true;
        }
        return;
    };
    if !sources
        .iter()
        .any(|(source_id, _)| source_id == &binding.source_layer_id)
    {
        ui.colored_label(
            Color32::LIGHT_RED,
            "The selected path layer is unavailable.",
        );
        return;
    }
    ui.horizontal(|ui| {
        ui.label("Distribution");
        egui::ComboBox::from_id_salt(ui.id().with("particle-curve-distribution"))
            .selected_text(match binding.distribution {
                Distribution::Even => "Even",
                Distribution::SeededRandom => "Seeded Random",
            })
            .show_ui(ui, |ui| {
                for (distribution, label) in [
                    (Distribution::Even, "Even"),
                    (Distribution::SeededRandom, "Seeded Random"),
                ] {
                    if ui
                        .selectable_value(&mut binding.distribution, distribution, label)
                        .changed()
                    {
                        *changed = true;
                    }
                }
            });
    });
    let mut start = binding.start_percent;
    let mut end = binding.end_percent;
    effect_number_row(ui, "Start (%)", |ui| {
        if ui
            .add(icons::Number::new(&mut start).range(0.0..=100.0))
            .changed()
        {
            binding.start_percent = start.min(end - 0.01).max(0.0);
            *changed = true;
        }
    });
    effect_number_row(ui, "End (%)", |ui| {
        if ui
            .add(icons::Number::new(&mut end).range(0.0..=100.0))
            .changed()
        {
            binding.end_percent = end.max(binding.start_percent + 0.01).min(100.0);
            *changed = true;
        }
    });
    effect_number_row(ui, "Tangent speed", |ui| {
        *changed |= ui
            .add(icons::Number::new(&mut binding.tangent_speed).range(-10_000.0..=10_000.0))
            .changed();
    });
    ui.small("Particles are born along the path at their birth time.");
}

fn prepare_particle_emission_mode(
    params: &mut std::collections::BTreeMap<String, f64>,
    sampling: aetherflow_headless::document::ParticleEmitterSampling,
) {
    if matches!(
        sampling,
        aetherflow_headless::document::ParticleEmitterSampling::OnePerEligiblePixel { .. }
    ) {
        params.insert("emission_mode".into(), 1.0);
    }
}

fn particle_image_emitter_source_picker(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    sources: &[(String, String, Option<i64>)],
    target_layer_id: &str,
    changed: &mut bool,
) {
    use aetherflow_headless::document::{
        ParticleEmitterFramePolicy, ParticleEmitterSampling, ParticleEmitterSource,
    };
    if aetherflow_headless::effects::parameter(effect, "emitter_shape").round() != 3.0 {
        if effect.emitter_source.take().is_some() {
            *changed = true;
        }
        return;
    }
    let current = effect
        .emitter_source
        .as_ref()
        .map(|binding| binding.source_layer_id.clone());
    let selected_name = current
        .as_deref()
        .and_then(|id| sources.iter().find(|(source_id, _, _)| source_id == id))
        .map(|(_, name, _)| name.as_str())
        .unwrap_or("Choose source layer");
    ui.horizontal(|ui| {
        ui.label("Source layer");
        egui::ComboBox::from_id_salt(
            ui.id()
                .with(("particle-image-emitter-source", target_layer_id)),
        )
        .selected_text(selected_name)
        .show_ui(ui, |ui| {
            for (source_id, name, precomp_frames) in sources {
                if ui
                    .selectable_label(current.as_deref() == Some(source_id.as_str()), name)
                    .clicked()
                {
                    effect.emitter_source = Some(ParticleEmitterSource {
                        source_layer_id: source_id.clone(),
                        sampling: ParticleEmitterSampling::AlphaWeighted,
                        precomp_frame: precomp_frames
                            .map(|_| ParticleEmitterFramePolicy::Fixed { frame: 0 }),
                    });
                    *changed = true;
                }
            }
        });
    });
    if sources.is_empty() {
        ui.colored_label(
            Color32::LIGHT_RED,
            "Add an image or precomposition layer in this composition first.",
        );
        effect.params.insert("emitter_shape".into(), 0.0);
        effect.emitter_source = None;
        *changed = true;
        return;
    }
    if effect.emitter_source.is_none() {
        if let Some((source_id, _, precomp_frames)) = sources.first() {
            effect.emitter_source = Some(ParticleEmitterSource {
                source_layer_id: source_id.clone(),
                sampling: ParticleEmitterSampling::AlphaWeighted,
                precomp_frame: precomp_frames
                    .map(|_| ParticleEmitterFramePolicy::Fixed { frame: 0 }),
            });
            *changed = true;
        }
    }
    if effect.emitter_source.as_ref().is_some_and(|binding| {
        !sources
            .iter()
            .any(|(id, _, _)| id == &binding.source_layer_id)
    }) {
        ui.colored_label(
            Color32::LIGHT_RED,
            "The selected source layer is unavailable.",
        );
    }
    let Some(binding) = effect.emitter_source.as_mut() else {
        return;
    };
    let is_precomp = sources
        .iter()
        .find(|(id, _, _)| id == &binding.source_layer_id)
        .is_some_and(|(_, _, frames)| frames.is_some());
    if !is_precomp {
        let mut selected = binding.sampling;
        ui.horizontal(|ui| {
            ui.label("Placement");
            egui::ComboBox::from_id_salt(
                ui.id()
                    .with(("particle-image-emitter-sampling", target_layer_id)),
            )
            .selected_text(match selected {
                ParticleEmitterSampling::AlphaWeighted => "Alpha weighted",
                ParticleEmitterSampling::OnePerEligiblePixel { .. } => "One per pixel",
            })
            .show_ui(ui, |ui| {
                for (sampling, label) in [
                    (ParticleEmitterSampling::AlphaWeighted, "Alpha weighted"),
                    (
                        ParticleEmitterSampling::OnePerEligiblePixel {
                            alpha_threshold: 0.1,
                        },
                        "One per pixel",
                    ),
                ] {
                    let matches = matches!(
                        (selected, sampling),
                        (
                            ParticleEmitterSampling::AlphaWeighted,
                            ParticleEmitterSampling::AlphaWeighted
                        ) | (
                            ParticleEmitterSampling::OnePerEligiblePixel { .. },
                            ParticleEmitterSampling::OnePerEligiblePixel { .. }
                        )
                    );
                    if ui.selectable_label(matches, label).clicked() {
                        selected = sampling;
                    }
                }
            });
        });
        if selected != binding.sampling {
            binding.sampling = selected;
            prepare_particle_emission_mode(&mut effect.params, selected);
            *changed = true;
        }
        if let ParticleEmitterSampling::OnePerEligiblePixel { alpha_threshold } = binding.sampling {
            let mut threshold = alpha_threshold;
            effect_number_row(ui, "Alpha threshold", |ui| {
                if ui
                    .add(
                        icons::Number::new(&mut threshold)
                            .range(0.0..=1.0)
                            .speed(0.01),
                    )
                    .changed()
                {
                    binding.sampling = ParticleEmitterSampling::OnePerEligiblePixel {
                        alpha_threshold: threshold,
                    };
                    *changed = true;
                }
            });
            ui.small("Each source pixel above the threshold emits exactly one particle; over 100,000 is rejected.");
        }
    } else if matches!(
        binding.sampling,
        ParticleEmitterSampling::OnePerEligiblePixel { .. }
    ) {
        binding.sampling = ParticleEmitterSampling::AlphaWeighted;
        *changed = true;
    }
    let Some((_, _, Some(frame_count))) = sources
        .iter()
        .find(|(id, _, _)| id == &binding.source_layer_id)
    else {
        return;
    };
    let mut policy = binding
        .precomp_frame
        .unwrap_or(ParticleEmitterFramePolicy::Fixed { frame: 0 });
    ui.horizontal(|ui| {
        ui.label("Source frame");
        egui::ComboBox::from_id_salt(
            ui.id()
                .with(("particle-precomp-emitter-frame", target_layer_id)),
        )
        .selected_text(match policy {
            ParticleEmitterFramePolicy::Fixed { .. } => "Fixed frame",
            ParticleEmitterFramePolicy::SourceTimeAtBirth => "Source time at birth",
        })
        .show_ui(ui, |ui| {
            for (value, label) in [
                (
                    ParticleEmitterFramePolicy::Fixed { frame: 0 },
                    "Fixed frame",
                ),
                (
                    ParticleEmitterFramePolicy::SourceTimeAtBirth,
                    "Source time at birth",
                ),
            ] {
                let selected = matches!(
                    (policy, value),
                    (
                        ParticleEmitterFramePolicy::Fixed { .. },
                        ParticleEmitterFramePolicy::Fixed { .. },
                    ) | (
                        ParticleEmitterFramePolicy::SourceTimeAtBirth,
                        ParticleEmitterFramePolicy::SourceTimeAtBirth,
                    )
                );
                if ui.selectable_label(selected, label).clicked() {
                    policy = match value {
                        ParticleEmitterFramePolicy::Fixed { .. } => {
                            ParticleEmitterFramePolicy::Fixed { frame: 0 }
                        }
                        other => other,
                    };
                    *changed = true;
                }
            }
        });
    });
    if let ParticleEmitterFramePolicy::Fixed { frame } = policy {
        let mut selected_frame = frame.clamp(0, frame_count.saturating_sub(1)) as f64;
        effect_number_row(ui, "Frame", |ui| {
            if ui
                .add(
                    icons::Number::new(&mut selected_frame)
                        .range(0.0..=frame_count.saturating_sub(1) as f64),
                )
                .changed()
            {
                policy = ParticleEmitterFramePolicy::Fixed {
                    frame: selected_frame.round() as i64,
                };
                *changed = true;
            }
        });
    } else {
        ui.small("Out-of-range source times emit no particles; frames do not loop.");
    }
    if binding.precomp_frame != Some(policy) {
        binding.precomp_frame = Some(policy);
    }
}

fn particle_sprite_source_picker(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    assets: &[(String, String)],
    compositions: &[(String, String, i64)],
    active_composition_id: &str,
    changed: &mut bool,
) {
    use aetherflow_headless::document::{ParticlePrecompFrameMode as Mode, ParticleSpriteSource};
    let selected_image = match &effect.sprite_source {
        Some(ParticleSpriteSource::Image { asset_id }) => Some(asset_id.clone()),
        _ => None,
    };
    let selected_precomp = match &effect.sprite_source {
        Some(ParticleSpriteSource::Precomp { composition_id, .. }) => Some(composition_id.clone()),
        _ => None,
    };
    let is_precomp = selected_precomp.is_some();
    let selected_name = selected_image
        .as_deref()
        .and_then(|id| assets.iter().find(|(asset_id, _)| asset_id == id))
        .map(|(_, name)| name.as_str())
        .or_else(|| {
            selected_precomp.as_deref().and_then(|id| {
                compositions
                    .iter()
                    .find(|(composition_id, _, _)| composition_id == id)
                    .map(|(_, name, _)| name.as_str())
            })
        })
        .unwrap_or("Round dot");
    ui.horizontal(|ui| {
        ui.label("Appearance sprite");
        egui::ComboBox::from_id_salt(ui.id().with("particle-sprite-source"))
            .selected_text(selected_name)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(
                        selected_image.is_none() && selected_precomp.is_none(),
                        "Round dot",
                    )
                    .clicked()
                {
                    effect.sprite_source = None;
                    *changed = true;
                }
                ui.separator();
                ui.label("Images");
                for (asset_id, name) in assets {
                    if ui
                        .selectable_label(
                            selected_image.as_deref() == Some(asset_id.as_str()),
                            name,
                        )
                        .clicked()
                    {
                        effect.sprite_source = Some(ParticleSpriteSource::Image {
                            asset_id: asset_id.clone(),
                        });
                        *changed = true;
                    }
                }
                ui.separator();
                ui.label("Precompositions");
                for (composition_id, name, _) in compositions {
                    if composition_id == active_composition_id {
                        continue;
                    }
                    let is_selected = matches!(
                        &effect.sprite_source,
                        Some(ParticleSpriteSource::Precomp { composition_id: selected, .. })
                            if selected == composition_id
                    );
                    if ui.selectable_label(is_selected, name).clicked() {
                        effect.sprite_source = Some(ParticleSpriteSource::Precomp {
                            composition_id: composition_id.clone(),
                            frame_mode: Mode::Fixed { frame: 0 },
                            start_frame: None,
                            end_frame_exclusive: None,
                        });
                        *changed = true;
                    }
                }
            });
    });
    if let Some(ParticleSpriteSource::Precomp {
        composition_id,
        frame_mode,
        start_frame,
        end_frame_exclusive,
    }) = &mut effect.sprite_source
    {
        if let Some((_, _, frame_count)) =
            compositions.iter().find(|(id, _, _)| id == composition_id)
        {
            let frame_count = (*frame_count).max(1);
            let mut start = start_frame.unwrap_or(0).clamp(0, frame_count - 1);
            let mut end = end_frame_exclusive
                .unwrap_or(frame_count)
                .clamp(start + 1, frame_count);
            let mut range_changed = false;
            effect_number_row(ui, "Start frame", |ui| {
                if ui
                    .add(icons::Number::new(&mut start).range(0..=frame_count - 1))
                    .changed()
                {
                    range_changed = true;
                }
            });
            let clamped_end = end.clamp(start + 1, frame_count);
            range_changed |= clamped_end != end;
            end = clamped_end;
            effect_number_row(ui, "End frame", |ui| {
                let mut inclusive_end = end - 1;
                if ui
                    .add(icons::Number::new(&mut inclusive_end).range(start..=frame_count - 1))
                    .changed()
                {
                    end = inclusive_end + 1;
                    range_changed = true;
                }
            });
            if range_changed {
                *start_frame = Some(start);
                *end_frame_exclusive = Some(end);
                *changed = true;
            }
            let choices = [
                "Fixed frame",
                "Random frame per particle",
                "Sequential frame per birth",
                "Animated, loop",
                "Animated, hold last",
            ];
            let mut selected_mode = match frame_mode {
                Mode::Fixed { .. } => 0,
                Mode::RandomPerParticle => 1,
                Mode::SequentialPerBirth => 2,
                Mode::AgeRelativeLoop => 3,
                Mode::AgeRelativeHold => 4,
            };
            egui::ComboBox::from_id_salt(ui.id().with("particle-precomp-mode"))
                .selected_text(choices[selected_mode])
                .show_ui(ui, |ui| {
                    for (index, label) in choices.iter().enumerate() {
                        if ui
                            .selectable_value(&mut selected_mode, index, *label)
                            .changed()
                        {
                            *changed = true;
                        }
                    }
                });
            if selected_mode == 0 {
                let mut frame = particle_fixed_frame_for_range(frame_mode, start, end);
                effect_number_row(ui, "Fixed frame", |ui| {
                    if ui
                        .add(icons::Number::new(&mut frame).range(start..=end - 1))
                        .changed()
                    {
                        *changed = true;
                    }
                });
                *frame_mode = Mode::Fixed { frame };
            } else {
                *frame_mode = match selected_mode {
                    1 => Mode::RandomPerParticle,
                    2 => Mode::SequentialPerBirth,
                    3 => Mode::AgeRelativeLoop,
                    _ => Mode::AgeRelativeHold,
                };
            }
        }
    }
    ui.small(if is_precomp {
        "Choose a fixed, per-particle, per-birth, or age-animated frame."
    } else {
        "Uses the selected project image as the particle sprite."
    });
}

fn particle_fixed_frame_for_range(
    mode: &aetherflow_headless::document::ParticlePrecompFrameMode,
    start: i64,
    end_exclusive: i64,
) -> i64 {
    let first = start.max(0);
    let end = end_exclusive.max(first + 1);
    match mode {
        aetherflow_headless::document::ParticlePrecompFrameMode::Fixed { frame } => {
            (*frame).clamp(first, end - 1)
        }
        _ => first,
    }
}

#[cfg(test)]
fn particle_param_row(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    id: &str,
    time: Option<aetherflow_headless::document::Time>,
) -> Option<egui::Response> {
    particle_param_row_with_lane(ui, effect, changed, id, time, None, &mut None)
}

fn particle_param_row_with_lane(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    id: &str,
    time: Option<aetherflow_headless::document::Time>,
    timeline_width: Option<f32>,
    lane: &mut Option<EffectLaneDraw<'_>>,
) -> Option<egui::Response> {
    if let Some((_, label, default, min, max)) =
        aetherflow_headless::effects::parameters("particles")
            .into_iter()
            .find(|item| item.0 == id)
    {
        let keyable_at_time = particle_parameter_key_time(effect, id, time);
        let lane_width = keyable_at_time.and(timeline_width);
        Some(effect_parameter_field_at_time_with_lane(
            ui,
            effect,
            changed,
            id,
            label,
            default,
            min,
            max,
            aetherflow_headless::effects::parameter_is_integer("particles", id),
            keyable_at_time,
            lane_width,
            lane,
        ))
    } else {
        None
    }
}

fn particle_parameter_key_time(
    effect: &aetherflow_headless::document::Effect,
    id: &str,
    time: Option<aetherflow_headless::document::Time>,
) -> Option<aetherflow_headless::document::Time> {
    time.filter(|_| {
        aetherflow_headless::effects::particle_system_version(effect) == 2
            && (matches!(
                id,
                "emitter_x"
                    | "emitter_y"
                    | "emitter_width"
                    | "emitter_height"
                    | "velocity_x"
                    | "velocity_y"
                    | "lifetime"
                    | "seed"
                    | "sprite_size"
            ) || (id == "rate"
                && aetherflow_headless::effects::parameter(effect, "emission_mode").round() == 0.0))
    })
}

impl Studio {
    fn poll_particle_bake_job(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let completed = match self.particle_bake_job.as_ref() {
            Some(job) => match job.result.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Err("bake worker stopped unexpectedly".into()))
                }
            },
            None => return,
        };
        let Some(completed) = completed else {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        };
        let Some(job) = self.particle_bake_job.take() else {
            return;
        };
        match completed {
            Ok(reference) => {
                let current = self.session.snapshot();
                if !particle_bake_job_matches_snapshot(&job, &current) {
                    self.status = "Particle bake discarded because the project changed or the job was cancelled.".into();
                    return;
                }
                let mut document = current.document;
                let (width, height, fps, current_range) = {
                    let Some(composition) = document
                        .compositions
                        .iter()
                        .find(|composition| composition.id == job.composition_id)
                    else {
                        self.status =
                            "Particle bake discarded because its composition no longer exists."
                                .into();
                        return;
                    };
                    (
                        composition.width,
                        composition.height,
                        composition.fps,
                        (composition.duration.seconds() * composition.fps.seconds()).ceil() as i64,
                    )
                };
                let binding_matches =
                    reference
                        .binding_fingerprint_sha256
                        .as_ref()
                        .is_none_or(|expected| {
                            document
                                .compositions
                                .iter()
                                .find(|composition| composition.id == job.composition_id)
                                .and_then(|composition| {
                                    composition
                                        .layers
                                        .iter()
                                        .find(|layer| layer.id == job.layer_id)
                                })
                                .and_then(|layer| layer.effects.get(job.effect_index))
                                .and_then(|effect| {
                                    aetherflow_headless::particle_curve::binding_fingerprint_sha256(
                                        &document,
                                        &job.layer_id,
                                        effect,
                                    )
                                    .ok()
                                })
                                .as_ref()
                                == Some(expected)
                        });
                let target = document
                    .compositions
                    .iter_mut()
                    .filter(|composition| composition.id == job.composition_id)
                    .flat_map(|composition| &mut composition.layers)
                    .find(|layer| layer.id == job.layer_id)
                    .and_then(|layer| layer.effects.get_mut(job.effect_index));
                let valid_target = target.filter(|effect| {
                    width == job.width
                        && height == job.height
                        && fps == job.fps
                        && current_range == job.end_frame_exclusive
                        && binding_matches
                        && aetherflow_headless::particle_bake::validate_reference_for_effect(
                            effect, width, height, &reference,
                        )
                        .is_ok()
                });
                if let Some(effect) = valid_target {
                    effect.simulation_bake = Some(reference);
                    editor::feature(&mut document, "particle-bake.v1");
                    self.replace_project(document);
                    self.status = "Particle simulation bake completed.".into();
                } else {
                    self.status = "Particle bake finished, but settings or composition changed; old cache remains active.".into();
                }
            }
            Err(error) => {
                self.status = format!("Particle bake stopped: {error}");
            }
        }
    }

    #[allow(clippy::too_many_arguments)] // UI context is passed explicitly at the call site.
    fn particle_bake_controls(
        &mut self,
        ui: &mut egui::Ui,
        effect: &mut aetherflow_headless::document::Effect,
        project_path: &str,
        width: u32,
        height: u32,
        fps: aetherflow_headless::document::Time,
        duration: aetherflow_headless::document::Time,
        layer_id: String,
        effect_index: usize,
        changed: &mut bool,
    ) {
        use aetherflow_headless::particle_bake as bake_api;
        use std::path::Path;

        ui.separator();
        ui.strong("Simulation Cache");
        ui.small("Bake stores deterministic particle birth states for the full composition range.");
        let Some(project_file) = (!project_path.is_empty()).then(|| Path::new(project_path)) else {
            ui.add_enabled(false, egui::Button::new("Bake Simulation"));
            ui.small("Save the project before baking.");
            return;
        };
        let Some(project_root) = project_file.parent() else {
            ui.add_enabled(false, egui::Button::new("Bake Simulation"));
            return;
        };
        let Ok(project_root) = project_root.canonicalize() else {
            ui.add_enabled(false, egui::Button::new("Bake Simulation"));
            ui.small("Save the project before baking.");
            return;
        };
        let frame_count = ((duration.num as f64 / duration.den as f64)
            * (fps.num as f64 / fps.den as f64))
            .ceil();
        if !(1.0..=10_000.0).contains(&frame_count) {
            ui.small("Composition range exceeds the bake limit of 10,000 frames.");
            return;
        }
        let end_frame = frame_count as i64;
        if self.particle_bake_job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Baking particle birth states…");
                if ui.button("Cancel Bake").clicked() {
                    if let Some(job) = &self.particle_bake_job {
                        job.cancel.store(true, std::sync::atomic::Ordering::Release);
                    }
                }
            });
        } else if ui.button("Bake / Re-bake Simulation").clicked() {
            let snapshot = self.session.snapshot();
            let Some(composition) =
                snapshot.document.compositions.iter().find(|composition| {
                    composition.layers.iter().any(|layer| layer.id == layer_id)
                })
            else {
                ui.colored_label(Color32::LIGHT_RED, "The target composition is unavailable.");
                return;
            };
            let effect_snapshot = effect.clone();
            let document_snapshot = snapshot.document.clone();
            let target_layer_id = layer_id.clone();
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let worker_cancel = std::sync::Arc::clone(&cancel);
            let worker_root = project_root.clone();
            let (tx, result) = std::sync::mpsc::channel();
            let repaint = ui.ctx().clone();
            std::thread::spawn(move || {
                let outcome = (|| {
                    let (bake, binding_hash) = if effect_snapshot.curve_emitter.is_some() {
                        let (bake, binding_hash) =
                            aetherflow_headless::particle_curve::build_bake_cancellable(
                                &document_snapshot,
                                &target_layer_id,
                                &effect_snapshot,
                                width,
                                height,
                                fps,
                                0,
                                end_frame,
                                Some(&worker_cancel),
                            )?;
                        (bake, Some(binding_hash))
                    } else if effect_snapshot.emitter_source.is_some() {
                        let precomp_source = effect_snapshot
                            .emitter_source
                            .as_ref()
                            .is_some_and(|binding| binding.precomp_frame.is_some());
                        let build_bake = if precomp_source {
                            aetherflow_headless::particle_emitter::build_bake_gpu_cancellable
                        } else {
                            aetherflow_headless::particle_emitter::build_bake_cancellable
                        };
                        let (bake, binding_hash) = build_bake(
                            &document_snapshot,
                            &target_layer_id,
                            &effect_snapshot,
                            width,
                            height,
                            fps,
                            0,
                            end_frame,
                            Some(&worker_cancel),
                        )?;
                        (bake, Some(binding_hash))
                    } else if aetherflow_headless::effects::particle_system_version(
                        &effect_snapshot,
                    ) == 2
                    {
                        (
                            bake_api::build_birth_snapshot_v2_cancellable(
                                &effect_snapshot,
                                width,
                                height,
                                fps,
                                0,
                                end_frame,
                                Some(&worker_cancel),
                            )
                            .map_err(|error| error.to_string())?,
                            None,
                        )
                    } else {
                        (
                            bake_api::build_static_v1_cancellable(
                                &effect_snapshot,
                                width,
                                height,
                                fps,
                                0,
                                end_frame,
                                Some(&worker_cancel),
                            )
                            .map_err(|error| error.to_string())?,
                            None,
                        )
                    };
                    if worker_cancel.load(std::sync::atomic::Ordering::Acquire) {
                        return Err("cancelled".into());
                    }
                    let uri = bake_api::write_project_bake(&worker_root, &bake)
                        .map_err(|error| error.to_string())?;
                    let mut reference = bake_api::ParticleBakeRef::from_bake(uri, &bake, false)
                        .map_err(|error| error.to_string())?;
                    reference.binding_fingerprint_sha256 = binding_hash;
                    reference.resolved_project_root = Some(worker_root);
                    Ok(reference)
                })();
                let _ = tx.send(outcome);
                repaint.request_repaint();
            });
            self.particle_bake_job = Some(ParticleBakeJob {
                session_id: snapshot.session_id,
                revision: snapshot.revision,
                composition_id: composition.id.clone(),
                layer_id: layer_id.clone(),
                effect_index,
                width,
                height,
                fps,
                end_frame_exclusive: end_frame,
                cancel,
                result,
            });
            self.status = "Baking particle simulation in the background…".into();
        }
        let Some(mut reference) = effect.simulation_bake.clone() else {
            return;
        };
        reference.resolved_project_root = Some(project_root.clone());
        let validity = bake_api::validate_reference_for_effect(effect, width, height, &reference)
            .and_then(|()| {
                if effect.curve_emitter.is_some() || effect.emitter_source.is_some() {
                    let snapshot = self.session.snapshot();
                    let binding_hash = if effect.curve_emitter.is_some() {
                        aetherflow_headless::particle_curve::binding_fingerprint_sha256(
                            &snapshot.document,
                            &layer_id,
                            effect,
                        )
                    } else {
                        aetherflow_headless::particle_emitter::binding_fingerprint_sha256(
                            &snapshot.document,
                            &layer_id,
                            effect,
                        )
                    }
                    .map_err(|_| aetherflow_headless::particle_bake::BakeError::Corrupt)?;
                    if reference.binding_fingerprint_sha256.as_deref() != Some(&binding_hash) {
                        return Err(aetherflow_headless::particle_bake::BakeError::Corrupt);
                    }
                }
                if reference.fps != fps
                    || reference.start_frame != 0
                    || reference.end_frame_exclusive != end_frame
                {
                    return Err(aetherflow_headless::particle_bake::BakeError::Corrupt);
                }
                bake_api::load_reference(&project_root, &reference).map(|_| ())
            });
        if validity.is_err() {
            ui.colored_label(
                Color32::LIGHT_RED,
                "Bake is unavailable or stale; re-bake, use live, or clear the reference.",
            );
            if reference.frozen && ui.button("Explicitly Use Live Simulation").clicked() {
                reference.frozen = false;
                effect.simulation_bake = Some(reference);
                *changed = true;
            }
            if ui.button("Clear Bake Reference").clicked() {
                effect.simulation_bake = None;
                *changed = true;
            }
            return;
        }
        ui.label(format!(
            "{} · frames [0, {end_frame}) · {} particles",
            if reference.frozen {
                "Frozen"
            } else {
                "Live cache"
            },
            bake_api::load_reference(&project_root, &reference)
                .map(|bake| bake.states.len())
                .unwrap_or(0)
        ));
        if reference.frozen {
            if ui.button("Use Live Simulation").clicked() {
                reference.frozen = false;
                effect.simulation_bake = Some(reference);
                *changed = true;
            }
        } else if ui.button("Freeze to Bake").clicked() {
            reference.frozen = true;
            effect.simulation_bake = Some(reference);
            *changed = true;
        }
        if ui.button("Clear Bake Reference").clicked() {
            effect.simulation_bake = None;
            *changed = true;
        }
    }
}

fn particle_enum_row(
    ui: &mut egui::Ui,
    label: &str,
    effect: &mut aetherflow_headless::document::Effect,
    id: &str,
    choices: &[&str],
    changed: &mut bool,
) {
    let selected = aetherflow_headless::effects::parameter(effect, id)
        .round()
        .clamp(0.0, choices.len().saturating_sub(1) as f64) as usize;
    let mut next = selected;
    egui::ComboBox::from_label(label)
        .selected_text(choices[selected])
        .show_ui(ui, |ui| {
            for (index, choice) in choices.iter().enumerate() {
                ui.selectable_value(&mut next, index, *choice);
            }
        });
    if next != selected {
        effect.params.insert(id.into(), next as f64);
        *changed = true;
    }
}

#[cfg(test)]
mod drag_regressions {
    use super::*;

    #[test]
    fn effect_reveal_resolves_duplicate_kinds_by_stable_identity() {
        let mut first = aetherflow_headless::effects::default_effect("turbulence_distort");
        first.id = Some("effect-one".into());
        let mut second = aetherflow_headless::effects::default_effect("turbulence_distort");
        second.id = Some("effect-two".into());
        assert_eq!(effect_reveal_index(&[first, second], "effect-two"), Some(1));
        let mut legacy = aetherflow_headless::effects::default_effect("blur");
        legacy.id = None;
        assert_eq!(
            effect_reveal_index_by_identity(
                &[legacy.clone()],
                &EffectRevealIdentity::Legacy {
                    index: 0,
                    revision: 7
                },
                7
            ),
            Some(0)
        );
        assert_eq!(
            effect_reveal_index_by_identity(
                &[legacy],
                &EffectRevealIdentity::Legacy {
                    index: 0,
                    revision: 7
                },
                8
            ),
            None
        );
    }

    #[test]
    fn particle_v2_key_controls_are_limited_to_supported_numeric_fields() {
        use aetherflow_headless::document::Time;
        let time = Some(Time { num: 1, den: 1 });
        let mut effect = aetherflow_headless::effects::default_effect("particles");
        assert_eq!(
            particle_parameter_key_time(&effect, "velocity_x", time),
            None
        );
        effect.params.insert("particle_system_version".into(), 2.0);
        for id in [
            "emitter_x",
            "emitter_y",
            "emitter_width",
            "emitter_height",
            "velocity_x",
            "velocity_y",
            "lifetime",
            "seed",
            "sprite_size",
            "rate",
        ] {
            assert_eq!(particle_parameter_key_time(&effect, id, time), time, "{id}");
        }
        for id in [
            "start_time",
            "end_time",
            "burst_count",
            "burst_time",
            "particle_system_version",
            "emitter_shape",
        ] {
            assert_eq!(particle_parameter_key_time(&effect, id, time), None, "{id}");
        }
        effect.params.insert("emission_mode".into(), 1.0);
        assert_eq!(particle_parameter_key_time(&effect, "rate", time), None);
        assert_eq!(
            particle_parameter_key_time(&effect, "velocity_x", None),
            None
        );
    }

    #[test]
    fn particle_v2_inspector_key_button_adds_key_at_playhead() {
        use aetherflow_headless::document::Time;
        let ctx = egui::Context::default();
        let mut effect = aetherflow_headless::effects::default_effect("particles");
        effect.params.insert("particle_system_version".into(), 2.0);
        let time = Time { num: 1, den: 1 };
        let mut changed = false;
        let mut field_rect = Rect::NOTHING;
        let screen_rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 240.0));
        ctx.data_mut(|data| {
            data.remove::<Vec<Rect>>(egui::Id::new("compact_transform_key_rects"));
        });
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            |ui| {
                field_rect =
                    particle_param_row(ui, &mut effect, &mut changed, "velocity_x", Some(time))
                        .unwrap()
                        .rect;
            },
        );
        output.textures_delta.clear();
        let key_rect = recorded_transform_key_rects(&ctx)
            .into_iter()
            .filter(|rect| rect.right() < field_rect.left())
            .min_by(|a, b| {
                (a.center().x - field_rect.left())
                    .abs()
                    .total_cmp(&(b.center().x - field_rect.left()).abs())
            })
            .expect("particle velocity row exposes a key-button response");
        let pos = key_rect.center();
        for pressed in [true, false] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    events: vec![egui::Event::PointerMoved(pos), button(pos, pressed)],
                    ..Default::default()
                },
                |ui| {
                    let _ =
                        particle_param_row(ui, &mut effect, &mut changed, "velocity_x", Some(time));
                },
            );
            output.textures_delta.clear();
        }
        assert!(
            effect.animation.contains_key("velocity_x"),
            "the playhead key button should add a key; field={field_rect:?}"
        );
        assert_eq!(effect.animation["velocity_x"].keys.len(), 1);
        assert_eq!(effect.animation["velocity_x"].keys[0].time, time);
        assert_eq!(
            effect.animation["velocity_x"].keys[0].value,
            serde_json::json!(0.0)
        );
    }

    #[test]
    fn particle_v2_key_edit_is_sampled_and_undoable_as_document_transaction() {
        use aetherflow_headless::document::Time;
        use aetherflow_headless::session::Command;
        let mut document = aetherflow_headless::editor::blank();
        let effect = {
            let mut effect = aetherflow_headless::effects::default_effect("particles");
            effect.params.insert("particle_system_version".into(), 2.0);
            set_effect_numeric_key(
                &mut effect,
                "velocity_x",
                Time { num: 0, den: 1 },
                serde_json::json!(0.0),
            );
            set_effect_numeric_key(
                &mut effect,
                "velocity_x",
                Time { num: 2, den: 1 },
                serde_json::json!(20.0),
            );
            effect
        };
        document.composition_mut().layers[0].effects.push(effect);
        aetherflow_headless::editor::feature(&mut document, "color-effects.v1");
        aetherflow_headless::editor::feature(&mut document, "image-effects.v1");
        let mut session = aetherflow_headless::session::Session::new(document).unwrap();
        let before = session.snapshot().document;
        let sampled = aetherflow_headless::effects::animated(
            &before.composition().layers[0].effects[0],
            Time { num: 1, den: 1 },
        );
        assert!((sampled.params["velocity_x"] - 10.0).abs() < 1e-9);

        let mut edited = before.clone();
        set_effect_numeric_key(
            &mut edited.composition_mut().layers[0].effects[0],
            "velocity_x",
            Time { num: 1, den: 1 },
            serde_json::json!(12.0),
        );
        session
            .apply(
                session.revision(),
                &[Command::ReplaceDocument { document: edited }],
            )
            .unwrap();
        assert_eq!(
            session.snapshot().document.composition().layers[0].effects[0].animation["velocity_x"]
                .keys
                .len(),
            3
        );
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, before);
        session.redo(session.revision()).unwrap();
        assert_eq!(
            session.snapshot().document.composition().layers[0].effects[0].animation["velocity_x"]
                .keys
                .iter()
                .find(|key| key.time == Time { num: 1, den: 1 })
                .unwrap()
                .value,
            serde_json::json!(12.0)
        );
    }

    #[test]
    fn curve_source_picker_initializes_and_preserves_artist_settings() {
        use aetherflow_headless::document::{
            ParticleCurveDistribution as Distribution, ParticleCurveEmitter,
        };
        let ctx = egui::Context::default();
        let sources = vec![
            ("path-a".to_owned(), "Uneven Bezier Path".to_owned()),
            ("path-b".to_owned(), "Second Path".to_owned()),
        ];
        let mut effect = aetherflow_headless::effects::default_effect("particles");
        effect.params.insert("emitter_shape".into(), 2.0);
        let mut changed = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            particle_curve_source_picker(ui, &mut effect, &sources, "particle-layer", &mut changed);
        });
        output.textures_delta.clear();
        let binding = effect.curve_emitter.as_ref().unwrap();
        assert_eq!(binding.source_layer_id, "path-a");
        assert_eq!(binding.distribution, Distribution::Even);
        assert_eq!(binding.start_percent, 0.0);
        assert_eq!(binding.end_percent, 100.0);

        effect.curve_emitter = Some(ParticleCurveEmitter {
            source_layer_id: "path-b".into(),
            distribution: Distribution::SeededRandom,
            start_percent: 12.5,
            end_percent: 83.0,
            tangent_speed: 34.0,
        });
        changed = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            particle_curve_source_picker(ui, &mut effect, &sources, "particle-layer", &mut changed);
        });
        output.textures_delta.clear();
        let saved = effect.curve_emitter.as_ref().unwrap();
        assert_eq!(saved.source_layer_id, "path-b");
        assert_eq!(saved.distribution, Distribution::SeededRandom);
        assert_eq!(saved.start_percent, 12.5);
        assert_eq!(saved.end_percent, 83.0);
        assert_eq!(saved.tangent_speed, 34.0);
    }

    #[test]
    fn one_per_pixel_selection_switches_to_burst_without_changing_authored_count() {
        use aetherflow_headless::document::ParticleEmitterSampling;
        let mut effect = aetherflow_headless::effects::default_effect("particles");
        effect.params.insert("emission_mode".into(), 0.0);
        effect.params.insert("burst_count".into(), 17.0);

        prepare_particle_emission_mode(
            &mut effect.params,
            ParticleEmitterSampling::OnePerEligiblePixel {
                alpha_threshold: 0.25,
            },
        );

        assert_eq!(
            aetherflow_headless::effects::parameter(&effect, "emission_mode"),
            1.0
        );
        assert_eq!(
            aetherflow_headless::effects::parameter(&effect, "burst_count"),
            17.0
        );
    }

    #[test]
    fn image_emitter_picker_initializes_preserves_and_clears_binding() {
        use aetherflow_headless::document::{ParticleEmitterSampling, ParticleEmitterSource};
        let ctx = egui::Context::default();
        let sources = vec![
            ("image-a".to_owned(), "Logo Image".to_owned(), None),
            ("image-b".to_owned(), "Matte Image".to_owned(), None),
        ];
        let mut effect = aetherflow_headless::effects::default_effect("particles");
        effect.params.insert("emitter_shape".into(), 3.0);
        let mut changed = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            particle_image_emitter_source_picker(
                ui,
                &mut effect,
                &sources,
                "particle-layer",
                &mut changed,
            );
        });
        output.textures_delta.clear();
        let binding = effect.emitter_source.as_ref().unwrap();
        assert_eq!(binding.source_layer_id, "image-a");
        assert_eq!(binding.sampling, ParticleEmitterSampling::AlphaWeighted);
        assert_eq!(binding.precomp_frame, None);

        effect.emitter_source = Some(ParticleEmitterSource {
            source_layer_id: "image-b".into(),
            sampling: ParticleEmitterSampling::AlphaWeighted,
            precomp_frame: None,
        });
        changed = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            particle_image_emitter_source_picker(
                ui,
                &mut effect,
                &sources,
                "particle-layer",
                &mut changed,
            );
        });
        output.textures_delta.clear();
        assert!(!changed);
        assert_eq!(
            effect.emitter_source.as_ref().unwrap().source_layer_id,
            "image-b"
        );

        effect.params.insert("emitter_shape".into(), 0.0);
        changed = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            particle_image_emitter_source_picker(
                ui,
                &mut effect,
                &sources,
                "particle-layer",
                &mut changed,
            );
        });
        output.textures_delta.clear();
        assert!(changed);
        assert!(effect.emitter_source.is_none());
    }

    #[test]
    fn precomp_emitter_picker_uses_fixed_frame_and_preserves_time_policy() {
        use aetherflow_headless::document::{
            ParticleEmitterFramePolicy, ParticleEmitterSampling, ParticleEmitterSource,
        };
        let ctx = egui::Context::default();
        let sources = vec![(
            "precomp-layer".to_owned(),
            "Animated Title Comp".to_owned(),
            Some(240),
        )];
        let mut effect = aetherflow_headless::effects::default_effect("particles");
        effect.params.insert("emitter_shape".into(), 3.0);
        let mut changed = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            particle_image_emitter_source_picker(
                ui,
                &mut effect,
                &sources,
                "particle-layer",
                &mut changed,
            );
        });
        output.textures_delta.clear();
        let binding = effect.emitter_source.as_ref().unwrap();
        assert_eq!(binding.source_layer_id, "precomp-layer");
        assert_eq!(binding.sampling, ParticleEmitterSampling::AlphaWeighted);
        assert_eq!(
            binding.precomp_frame,
            Some(ParticleEmitterFramePolicy::Fixed { frame: 0 })
        );

        effect.emitter_source = Some(ParticleEmitterSource {
            source_layer_id: "precomp-layer".into(),
            sampling: ParticleEmitterSampling::AlphaWeighted,
            precomp_frame: Some(ParticleEmitterFramePolicy::SourceTimeAtBirth),
        });
        changed = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            particle_image_emitter_source_picker(
                ui,
                &mut effect,
                &sources,
                "particle-layer",
                &mut changed,
            );
        });
        output.textures_delta.clear();
        assert!(!changed);
        assert_eq!(
            effect.emitter_source.as_ref().unwrap().precomp_frame,
            Some(ParticleEmitterFramePolicy::SourceTimeAtBirth)
        );
    }

    #[test]
    fn particle_bake_result_is_discarded_after_cancel_or_project_target_change() {
        let s = setup();
        let initial = s.session.snapshot();
        let composition = initial.document.composition();
        let target_layer = &composition.layers[0];
        let mut document = initial.document.clone();
        document
            .compositions
            .iter_mut()
            .find(|item| item.id == composition.id)
            .unwrap()
            .layers[0]
            .effects
            .push(aetherflow_headless::effects::default_effect("particles"));
        let target = &document.compositions[0];
        let (sender, receiver) = std::sync::mpsc::channel();
        drop(sender);
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let job = ParticleBakeJob {
            session_id: initial.session_id,
            revision: initial.revision,
            composition_id: target.id.clone(),
            layer_id: target_layer.id.clone(),
            effect_index: target.layers[0].effects.len() - 1,
            width: target.width,
            height: target.height,
            fps: target.fps,
            end_frame_exclusive: 1,
            cancel: cancel.clone(),
            result: receiver,
        };
        let current = aetherflow_headless::session::Snapshot {
            session_id: initial.session_id,
            revision: initial.revision,
            document: document.clone(),
        };
        assert!(particle_bake_job_matches_snapshot(&job, &current));

        let mut changed_revision = current.clone();
        changed_revision.revision += 1;
        assert!(!particle_bake_job_matches_snapshot(&job, &changed_revision));
        let mut replaced_project = current.clone();
        replaced_project.session_id += 1;
        assert!(!particle_bake_job_matches_snapshot(&job, &replaced_project));

        let mut reordered = current.clone();
        reordered.document.compositions.reverse();
        reordered.revision += 1;
        assert!(!particle_bake_job_matches_snapshot(&job, &reordered));
        cancel.store(true, std::sync::atomic::Ordering::Release);
        assert!(!particle_bake_job_matches_snapshot(&job, &current));
    }

    #[test]
    fn layer_context_targets_clicked_layer_and_preserves_selected_group() {
        let mut s = setup();
        let ids = s
            .session
            .snapshot()
            .document
            .composition()
            .layer_order
            .clone();
        s.select_layer(&ids[0]);
        s.ux.selected = ids.iter().cloned().collect();
        s.ux.project_focus = true;
        s.authoring.inline_effect_focus = true;
        s.focus_layer_context(&ids[1]);
        assert_eq!(s.selected, ids[1]);
        assert_eq!(s.selected_ids().len(), ids.len());
        assert!(!s.ux.project_focus);
        assert!(!s.authoring.inline_effect_focus);
        s.select_layer(&ids[0]);
        s.focus_layer_context(&ids[1]);
        assert_eq!(s.selected_ids(), [ids[1].clone()].into_iter().collect());
    }
    #[test]
    fn bare_m_reveals_masks_for_selected_timeline_layer() {
        let mut s = setup();
        let mut document = s.session.snapshot().document;
        let layer = &mut document.composition_mut().layers[0];
        layer.masks.push(aetherflow_headless::document::Mask {
            id: None,
            name: None,
            shape: aetherflow_headless::document::Shape {
                kind: "rectangle".into(),
                points: vec![[10., 10.], [80., 80.]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            expansion: 0.0,
        });
        let layer_id = layer.id.clone();
        editor::feature(&mut document, "shape-masks.v1");
        s.replace_project(document);
        s.select_layer(&layer_id);
        assert!(
            !s.expanded_layers.contains(&layer_id),
            "fixture starts collapsed"
        );
        s.ux.hover_panel = "Timeline".into();
        let before = s.session.snapshot().document;
        let ctx = egui::Context::default();
        ctx.style_mut_of(egui::Theme::Dark, |style| style.animation_time = 0.);
        ctx.set_theme(egui::ThemePreference::Dark);
        let frame = |studio: &mut Studio, ctx: &egui::Context, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1500., 1400.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let frame_ctx = ui.ctx().clone();
                    studio.app_shortcuts(&frame_ctx);
                    let doc = studio.session.snapshot().document;
                    studio.timeline_panel(ui, &frame_ctx, &doc);
                },
            );
            let labels: Vec<String> = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
            output.textures_delta.clear();
            labels
        };
        let m = egui::Event::Key {
            key: egui::Key::M,
            physical_key: Some(egui::Key::M),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let labels = frame(&mut s, &ctx, vec![m]);
        assert!(
            labels
                .iter()
                .any(|label| label.contains("Mask 1 · rectangle")),
            "M should reveal the child mask row for the selected layer: {labels:?}"
        );
        assert!(s.expanded_layers.contains(&layer_id));
        let release = egui::Event::Key {
            key: egui::Key::M,
            physical_key: Some(egui::Key::M),
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let labels_after_release = frame(&mut s, &ctx, vec![release]);
        assert!(
            labels_after_release
                .iter()
                .any(|label| label.contains("Mask 1 · rectangle")),
            "the Masks disclosure should stay open after M is released"
        );
        assert_eq!(s.session.snapshot().document, before, "reveal is UI-only");
    }

    #[test]
    fn effects_group_move_delete_and_undo_preserve_order() {
        let mut s = setup();
        let mut d = s.session.snapshot().document;
        let id = s.selected.clone();
        d.composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .effects = ["exposure", "invert", "grayscale", "tint"]
            .map(aetherflow_headless::effects::default_effect)
            .to_vec();
        editor::feature(&mut d, "image-effects.v1");
        editor::feature(&mut d, "color-effects.v1");
        s.replace_project(d);
        s.authoring.effect_selection = [1, 2].into_iter().collect();
        s.move_selected_effects(false);
        let kinds: Vec<_> = s
            .layer()
            .unwrap()
            .effects
            .iter()
            .map(|e| e.kind.clone())
            .collect();
        assert_eq!(kinds, ["invert", "grayscale", "exposure", "tint"]);
        assert_eq!(s.authoring.effect_selection, [0, 1].into_iter().collect());
        s.delete_selected_effects();
        assert_eq!(s.layer().unwrap().effects.len(), 2);
        s.history(false);
        assert_eq!(s.layer().unwrap().effects.len(), 4);
    }

    fn setup() -> Studio {
        let (tx, _) = std::sync::mpsc::sync_channel(1);
        let (_, rx) = std::sync::mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.session = aetherflow_headless::session::Session::new(
            aetherflow_headless::document::Document::parse(include_bytes!(
                "../../../examples/timeline-playground.json"
            ))
            .unwrap(),
        )
        .unwrap();
        s.selected = s.session.snapshot().document.composition().layers[0]
            .id
            .clone();
        s.sync_fields();
        s.timeline_drop = Rect::from_min_max(egui::pos2(200., 300.), egui::pos2(1000., 600.));
        s
    }
    #[test]
    fn gradient_ramp_canvas_click_places_exact_key_and_undoes() {
        use aetherflow_headless::effects;
        let mut studio = setup();
        studio.show_splash = false;
        let mut doc = studio.session.snapshot().document;
        let composition = doc.composition().id.clone();
        let layer = doc.composition().layers[0].id.clone();
        let mut effect = effects::new_effect("gradient");
        let time = Time::new(3, 24).unwrap();
        set_effect_numeric_key(
            &mut effect,
            effects::RAMP_END[0],
            Time::new(0, 1).unwrap(),
            serde_json::json!(0.5),
        );
        doc.composition_mut().layers[0].effects.push(effect);
        editor::feature(&mut doc, "image-effects.v1");
        editor::feature(&mut doc, "color-effects.v1");
        studio.replace_project(doc);
        let snapshot = studio.session.snapshot();
        let owner = RampOwner::Layer {
            composition,
            layer,
            effect: EffectRevealIdentity::Legacy {
                index: 0,
                revision: snapshot.revision,
            },
        };
        let ctx = egui::Context::default();
        let pick = RampPick {
            owner: owner.clone(),
            axes: effects::RAMP_END,
            session: snapshot.session_id,
            revision: snapshot.revision,
        };
        let image_rect = Rect::from_min_size(egui::pos2(-50., 30.), Vec2::new(400., 200.));
        let viewport = Rect::from_min_size(egui::pos2(20., 20.), Vec2::new(360., 240.));
        let position = egui::pos2(250., 155.);
        let canvas = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    focused: true,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(460., 340.))),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        studio
                            .cancel_stale_ramp_pick(ui.ctx(), &snapshot.document.composition().id);
                        studio.place_ramp_point(
                            ui,
                            &snapshot.document,
                            None,
                            time,
                            image_rect,
                            viewport,
                        );
                    });
                },
            );
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        };
        ctx.data_mut(|data| data.insert_temp(ramp_pick_id(), pick.clone()));
        canvas(&mut studio, vec![]);
        canvas(
            &mut studio,
            vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        assert_eq!(studio.session.snapshot().document, snapshot.document);
        canvas(
            &mut studio,
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        );
        let edited = studio.session.snapshot().document;
        let actual = &edited.composition().layers[0].effects[0];
        assert_eq!(effects::parameter(actual, effects::RAMP_START[1]), 0.);
        assert_eq!(effects::parameter(actual, effects::RAMP_END[1]), 0.625);
        let keys = &actual.animation[effects::RAMP_END[0]].keys;
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[1].time, time);
        assert_eq!(keys[1].value, 0.75);
        assert!(ctx.data(|data| data.get_temp::<RampPick>(ramp_pick_id()).is_some()));
        assert!(!ctx.data(|data| data.get_temp::<RampDrag>(ramp_drag_id()).is_some()));
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, snapshot.document);
    }

    #[test]
    fn gradient_ramp_drag_preserves_other_endpoint_and_commits_one_undo() {
        use aetherflow_headless::effects;
        let mut studio = setup();
        studio.show_splash = false;
        let mut doc = studio.session.snapshot().document;
        let composition = doc.composition().id.clone();
        let layer = doc.composition().layers[0].id.clone();
        let mut effect = effects::new_effect("gradient");
        let time = Time::new(3, 24).unwrap();
        set_effect_numeric_key(
            &mut effect,
            effects::RAMP_END[0],
            Time::new(0, 1).unwrap(),
            serde_json::json!(0.5),
        );
        doc.composition_mut().layers[0].effects.push(effect);
        editor::feature(&mut doc, "image-effects.v1");
        editor::feature(&mut doc, "color-effects.v1");
        studio.replace_project(doc);
        let snapshot = studio.session.snapshot();
        let owner = RampOwner::Layer {
            composition,
            layer,
            effect: EffectRevealIdentity::Legacy {
                index: 0,
                revision: snapshot.revision,
            },
        };
        let ctx = egui::Context::default();
        let pick = RampPick {
            owner: owner.clone(),
            axes: effects::RAMP_END,
            session: snapshot.session_id,
            revision: snapshot.revision,
        };
        let image_rect = Rect::from_min_size(egui::pos2(-50., 30.), Vec2::new(400., 200.));
        let viewport = Rect::from_min_size(egui::pos2(20., 20.), Vec2::new(360., 240.));
        let start_handle = egui::pos2(150., 30.);
        let position = egui::pos2(250., 155.);
        let canvas = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    focused: true,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(460., 340.))),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        studio
                            .cancel_stale_ramp_pick(ui.ctx(), &snapshot.document.composition().id);
                        studio.place_ramp_point(
                            ui,
                            &snapshot.document,
                            None,
                            time,
                            image_rect,
                            viewport,
                        );
                    });
                },
            );
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        };
        ctx.data_mut(|data| data.insert_temp(ramp_pick_id(), pick.clone()));
        canvas(&mut studio, vec![]);
        let history = studio.session.history().current;
        canvas(
            &mut studio,
            vec![
                egui::Event::PointerMoved(start_handle),
                egui::Event::PointerButton {
                    pos: start_handle,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        canvas(&mut studio, vec![egui::Event::PointerMoved(position)]);
        assert_eq!(studio.session.snapshot().document, snapshot.document);
        let draft = ctx.data(|data| data.get_temp::<RampDrag>(ramp_drag_id()).unwrap());
        assert_eq!(draft.axes, effects::RAMP_START);
        assert_eq!(draft.point, [0.75, 0.625]);
        canvas(
            &mut studio,
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        );
        assert_ne!(studio.session.history().current, history);
        let edited = studio.session.snapshot().document;
        let actual = &edited.composition().layers[0].effects[0];
        assert_eq!(effects::parameter(actual, effects::RAMP_START[0]), 0.75);
        assert_eq!(effects::parameter(actual, effects::RAMP_START[1]), 0.625);
        assert_eq!(effects::parameter(actual, effects::RAMP_END[1]), 1.);
        assert_eq!(actual.animation[effects::RAMP_END[0]].keys.len(), 1);
        assert!(ctx.data(|data| data.get_temp::<RampPick>(ramp_pick_id()).is_some()));
        assert!(!ctx.data(|data| data.get_temp::<RampDrag>(ramp_drag_id()).is_some()));
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, snapshot.document);
    }

    #[test]
    fn opening_a_precomp_layer_activates_the_nested_timeline() {
        let mut studio = setup();
        let parent = studio.session.snapshot().document.composition().id.clone();
        studio.new_composition();
        let child = studio.session.snapshot().document.composition().id.clone();
        assert_ne!(parent, child);
        studio.activate_comp(&parent);
        let (layer, command) =
            editor::instance(&studio.session.snapshot().document, &child).unwrap();
        studio.apply(vec![command]);
        studio.alpha.item_view = true;
        studio.alpha.item_layer = Some((parent.clone(), layer.clone()));
        studio.ux.viewer_focus = "Node Editor".into();
        assert!(studio.open_nested_layer_composition(&layer));
        assert_eq!(studio.session.snapshot().document.composition().id, child);
        assert!(studio.ux.open_comps.contains(&parent));
        assert!(studio.ux.open_comps.contains(&child));
        assert!(!studio.alpha.item_view);
        assert!(studio.alpha.item_layer.is_none());
        assert!(!studio.smart_viewer_is_node());
    }

    #[test]
    fn new_folder_action_creates_and_selects_inline_name_for_typing() {
        let mut studio = setup();
        let ctx = egui::Context::default();
        studio.add_project_folder();
        let id = studio.project_selection.clone();
        let folders = project_folders(&studio.session.snapshot().document).unwrap();
        assert_eq!(folders.folders[0].id, id);
        assert_eq!(folders.folders[0].name, "Untitled 1");
        assert_eq!(
            studio.ux.project_selected,
            [id.clone()].into_iter().collect()
        );
        let draw = |studio: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420., 700.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| studio.project_contents(ui, &studio.session.snapshot().document),
            );
            output.textures_delta.clear();
        };
        draw(&mut studio, vec![]);
        let focused = ctx.memory(|memory| memory.focused()).unwrap();
        let state = egui::TextEdit::load_state(&ctx, focused).unwrap();
        let selection = state.cursor.char_range().unwrap().as_sorted_char_range();
        assert_eq!([selection.start.0, selection.end.0], [0, 10]);
        draw(&mut studio, vec![egui::Event::Text("Footage".into())]);
        assert_eq!(studio.ux.project_rename.as_ref().unwrap().1, "Footage");
        draw(
            &mut studio,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(studio.ux.project_rename.is_none());
        let folders = project_folders(&studio.session.snapshot().document).unwrap();
        assert_eq!(folders.folders[0].name, "Footage");
        studio.add_project_folder();
        studio.add_project_folder();
        let folders = project_folders(&studio.session.snapshot().document).unwrap();
        assert_eq!(folders.folders[1].name, "Untitled 1");
        assert_eq!(folders.folders[2].name, "Untitled 2");
    }
    #[test]
    fn renaming_project_items_preserves_ids_and_references_and_undoes() {
        let mut s = setup();
        let before = s.session.snapshot().document;
        let id = before.composition().id.clone();
        s.rename_project_item(&id, "Renamed comp");
        assert_eq!(
            s.session.snapshot().document.composition().name,
            "Renamed comp"
        );
        assert_eq!(s.session.snapshot().document.composition().id, id);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
        s.select_project_items(&id, egui::Modifiers::default());
        assert!(s.ux.inspector_project);
        let layer = before.composition().layers[0].id.clone();
        s.select_layer(&layer);
        assert!(!s.ux.inspector_project);
    }
    #[test]
    fn project_delete_from_row_label_routes_to_project_and_undo_restores() {
        let mut s = setup();
        let mut doc = s.session.snapshot().document;
        let mut asset = doc.assets[0].clone();
        asset.id = "project-delete-spare".into();
        asset.name = "Spare media for deletion".into();
        doc.assets.push(asset.clone());
        s.replace_project(doc);
        let before = s.session.snapshot().document;
        s.alpha.project_search = asset.id.clone();
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420., 700.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    s.app_shortcuts(ui.ctx());
                    s.project_contents(ui, &s.session.snapshot().document);
                },
            );
            output.textures_delta.clear();
            output
        };
        let first = run(&mut s, vec![]);
        let label = first
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == asset.name => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("project row label");
        for pressed in [true, false] {
            run(
                &mut s,
                vec![egui::Event::PointerMoved(label), button(label, pressed)],
            );
        }
        assert_eq!(s.project_selection, asset.id);
        assert!(s.ux.project_rename.is_none());

        run(
            &mut s,
            vec![egui::Event::Key {
                key: egui::Key::Backspace,
                physical_key: Some(egui::Key::Backspace),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let after = s.session.snapshot().document;
        assert!(!after.assets.iter().any(|item| item.id == asset.id));
        assert_eq!(after.compositions, before.compositions);
        assert!(s.project_selection.is_empty());
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }

    #[test]
    fn project_delete_refuses_used_items_without_removing_other_selected_items() {
        let mut s = setup();
        let mut doc = s.session.snapshot().document;
        let mut spare = doc.assets[0].clone();
        spare.id = "project-delete-spare".into();
        doc.assets.push(spare.clone());
        let used = doc
            .composition()
            .layers
            .iter()
            .filter_map(|layer| layer.source.as_ref())
            .find(|id| doc.assets.iter().any(|asset| &asset.id == *id))
            .unwrap()
            .clone();
        s.replace_project(doc);
        s.select_project_items(&spare.id, egui::Modifiers::NONE);
        s.select_project_items(&used, egui::Modifiers::COMMAND);
        let before = s.session.snapshot().document;
        s.remove_project_selection();
        assert_eq!(s.session.snapshot().document, before);
        assert_eq!(s.ux.project_selected.len(), 2);
        assert!(s.status.contains("still used"), "{}", s.status);
    }

    #[test]
    fn project_delete_refuses_items_used_by_unconnected_workflow_nodes() {
        use aetherflow_headless::workflows;
        let mut s = setup();
        let mut doc = s.session.snapshot().document;
        let mut spare = doc.assets[0].clone();
        spare.id = "project-delete-spare".into();
        doc.assets.push(spare.clone());
        let mut book = workflows::read(&doc).unwrap();
        let workflow = &mut book.workflows[0];
        let mut node = workflows::new_node(workflow, "object");
        workflows::bind(&doc, &mut node, &spare.id).unwrap();
        workflow.nodes.push(node);
        workflows::store(&mut doc, &book).unwrap();
        s.replace_project(doc);
        let before = s.session.snapshot().document;
        s.remove_project_items(&spare.id);
        assert_eq!(s.session.snapshot().document, before);
        assert!(
            s.status.contains("Reassign or delete the node"),
            "{}",
            s.status
        );
    }

    #[test]
    fn project_delete_removes_an_unused_composition_and_restores_its_graph_on_undo() {
        use aetherflow_headless::node_graph;
        let mut s = setup();
        let first = s.session.snapshot().document.composition().id.clone();
        s.new_composition();
        let mut doc = s.session.snapshot().document;
        let second = doc.composition().id.clone();
        let graph = node_graph::Graph::default();
        node_graph::store_for_composition(&mut doc, &second, &graph);
        s.replace_project(doc);
        s.select_project_items(&second, egui::Modifiers::NONE);
        s.remove_project_selection();

        let after = s.session.snapshot().document;
        assert_eq!(after.composition().id, first);
        assert!(!after.compositions.iter().any(|comp| comp.id == second));
        assert!(node_graph::get_for_composition(&after, &second).is_none());
        assert!(!s.ux.open_comps.contains(&second));
        s.history(false);
        let restored = s.session.snapshot().document;
        assert!(restored.compositions.iter().any(|comp| comp.id == second));
        assert_eq!(
            node_graph::get_for_composition(&restored, &second),
            Some(graph)
        );
    }

    #[test]
    fn project_delete_requires_folder_contents_to_be_selected() {
        let mut s = setup();
        s.create_project_folder(&s.session.snapshot().document, "Parent");
        let parent = s.alpha.project_folder_filter.clone();
        s.create_project_folder(&s.session.snapshot().document, "Child");
        let child = s.alpha.project_folder_filter.clone();

        s.select_project_items(&parent, egui::Modifiers::NONE);
        let before = s.session.snapshot().document;
        s.remove_project_selection();
        assert_eq!(s.session.snapshot().document, before);
        assert!(s.status.contains("folder contents"), "{}", s.status);

        s.select_project_items(&child, egui::Modifiers::COMMAND);
        s.remove_project_selection();
        let after = s.session.snapshot().document;
        assert!(project_folders(&after).unwrap().folders.is_empty());
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }

    #[test]
    fn long_names_cannot_expand_the_timeline_label_column() {
        let ctx = egui::Context::default();
        let mut starts = Vec::new();
        let mut output=ctx.run_ui(Default::default(),|ui|{for name in ["Short","A very long imported video filename that must never shift the timeline ruler or neighbouring rows"]{ui.horizontal(|ui|{fixed_timeline_column(ui,340.,22.,|ui|{ui.add(egui::Button::new(name));});let(rect,_)=ui.allocate_exact_size(egui::vec2(200.,22.),egui::Sense::hover());starts.push(rect.left());});}});
        output.textures_delta.clear();
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0], starts[1]);
    }
    #[test]
    fn composition_tabs_preserve_frames_close_without_deleting_and_reopen() {
        let mut s = setup();
        s.sync_comp_tabs();
        let first = s.session.snapshot().document.composition().id.clone();
        s.frame = 7;
        s.new_composition();
        let second = s.session.snapshot().document.composition().id.clone();
        assert_ne!(first, second);
        assert_eq!(s.ux.open_comps, vec![first.clone(), second.clone()]);
        s.frame = 3;
        s.activate_comp(&first);
        assert_eq!(s.frame, 7);
        s.activate_comp(&second);
        assert_eq!(s.frame, 3);
        let compositions = s.session.snapshot().document.compositions.clone();
        s.close_comp_tab(&second);
        assert_eq!(s.ux.open_comps, vec![first.clone()]);
        assert_eq!(s.frame, 7);
        assert_eq!(s.session.snapshot().document.compositions, compositions);
        s.activate_comp(&second);
        assert_eq!(s.frame, 3);
        s.activate_comp(&second);
        assert_eq!(s.ux.open_comps.len(), 2);
    }
    #[test]
    fn composition_tabs_reset_on_new_document_and_keep_last_tab() {
        let mut s = setup();
        s.sync_comp_tabs();
        let first = s.ux.open_comps[0].clone();
        s.close_comp_tab(&first);
        assert_eq!(s.ux.open_comps, vec![first]);
        s.new_composition();
        s.session = aetherflow_headless::session::Session::new(editor::blank()).unwrap();
        s.sync_comp_tabs();
        assert_eq!(
            s.ux.open_comps,
            vec![s.session.snapshot().document.composition().id.clone()]
        );
        assert!(s.ux.comp_frames.is_empty());
    }
    #[test]
    fn folder_disclosure_follows_selection_and_leaves_other_folders_alone() {
        let mut s = setup();
        s.create_project_folder(&s.session.snapshot().document, "One");
        let one = s.alpha.project_folder_filter.clone();
        s.alpha.project_folder_filter = ROOT_FOLDER.into();
        s.create_project_folder(&s.session.snapshot().document, "Two");
        let two = s.alpha.project_folder_filter.clone();
        s.ux.project_visible = vec![one.clone(), two.clone()];
        s.select_project_items(&one, Default::default());
        s.select_project_items(
            &two,
            egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        s.expand_project_selection(&one, false);
        assert!(s.ux.closed_folders.contains(&one));
        assert!(s.ux.closed_folders.contains(&two));
        s.expand_project_selection(ROOT_FOLDER, false);
        s.expand_project_selection(&two, true);
        assert!(!s.ux.closed_folders.contains(&one));
        assert!(!s.ux.closed_folders.contains(&two));
        assert!(s.ux.closed_folders.contains(ROOT_FOLDER));
    }
    #[test]
    fn folder_reparenting_refuses_cycles_and_undoes_atomically() {
        let mut s = setup();
        s.create_project_folder(&s.session.snapshot().document, "Parent");
        let parent = s.alpha.project_folder_filter.clone();
        s.create_project_folder(&s.session.snapshot().document, "Child");
        let child = s.alpha.project_folder_filter.clone();
        let before = s.session.snapshot().document;
        s.assign_project_folder(&before, &parent, Some(&child));
        assert_eq!(
            s.session.snapshot().document.serialize().unwrap(),
            before.serialize().unwrap()
        );
        s.assign_project_folder(&before, &child, None);
        assert!(project_folders(&s.session.snapshot().document)
            .unwrap()
            .folders
            .iter()
            .find(|f| f.id == child)
            .unwrap()
            .parent
            .is_none());
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(
            s.session.snapshot().document.serialize().unwrap(),
            before.serialize().unwrap()
        );
    }
    fn input_frame(s: &mut Studio, ctx: &egui::Context, events: Vec<egui::Event>) -> Rect {
        let mut rect = Rect::NOTHING;
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                let r = ui.add_sized([120., 30.], egui::Button::new("Orbit vector"));
                rect = r.rect;
                s.project_item_response(ui, &r, "orbit", None);
            },
        );
        output.textures_delta.clear();
        rect
    }
    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }
    fn timeline_frame(
        studio: &mut Studio,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> (Vec<(String, egui::Pos2)>, Vec<egui::Pos2>) {
        ctx.data_mut(|data| {
            data.remove::<Vec<Rect>>(egui::Id::new("compact_transform_key_rects"));
        });
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 850.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                let doc = studio.session.snapshot().document;
                studio.timeline_panel(ui, ctx, &doc);
            },
        );
        let mut labels = Vec::new();
        let mut keys = Vec::new();
        for clipped in &output.shapes {
            collect_timeline_text(&clipped.shape, &mut labels);
            if let egui::Shape::Path(path) = &clipped.shape {
                if path.points.len() == 4 && path.fill == Color32::from_rgb(230, 201, 129) {
                    keys.push(
                        path.points
                            .iter()
                            .fold(egui::Pos2::ZERO, |sum, point| sum + point.to_vec2() / 4.),
                    );
                }
            }
        }
        output.textures_delta.clear();
        (labels, keys)
    }
    #[test]
    fn scale_link_preserves_proportions_until_unlinked_and_round_trips() {
        let mut studio = setup();
        let snapshot = studio.session.snapshot();
        let id = studio.selected.clone();
        let time = Time::new(0, 1).unwrap();
        let layer = snapshot
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .unwrap();
        studio.apply(vec![editor::property(
            layer,
            "scale",
            serde_json::json!([1.0, 2.0]),
            time,
            false,
        )]);
        assert!(!studio.layer().unwrap().scale_unlinked);
        let layer = studio.layer().unwrap();
        studio.apply(timeline_property_edit(
            &layer,
            "scaleX",
            serde_json::json!(3.),
            time,
        ));
        assert_eq!(
            evaluate::transform(&studio.layer().unwrap(), time)
                .unwrap()
                .scale,
            [3., 6.]
        );
        studio.apply(vec![Command::ScaleLink {
            layer: id,
            linked: false,
        }]);
        let layer = studio.layer().unwrap();
        studio.apply(timeline_property_edit(
            &layer,
            "scaleY",
            serde_json::json!(2.),
            time,
        ));
        assert_eq!(
            evaluate::transform(&studio.layer().unwrap(), time)
                .unwrap()
                .scale,
            [3., 2.]
        );
        let doc = studio.session.snapshot().document;
        let bytes = storage::project_bytes(&doc, std::path::Path::new("scale-links.afp")).unwrap();
        assert_eq!(storage::parse_project(&bytes).unwrap(), doc);
    }

    #[test]
    fn animated_disclosure_draws_only_keyed_transform_effect_and_mask_rows() {
        let mut studio = setup();
        let ctx = egui::Context::default();
        let mut doc = editor::blank();
        let layer = &mut doc.composition_mut().layers[0];
        let id = layer.id.clone();
        let time = Time::new(0, 1).unwrap();
        let mut effect = aetherflow_headless::effects::default_effect("glow");
        set_effect_numeric_key(&mut effect, "amount", time, serde_json::json!(3.));
        layer.effects.push(effect);
        layer.masks.push(aetherflow_headless::document::Mask {
            id: Some("mask-test".into()),
            name: None,
            enabled: true,
            inverted: false,
            mode: "add".into(),
            opacity: 1.,
            feather: 0.,
            expansion: 0.,
            shape: aetherflow_headless::document::Shape {
                kind: "rectangle".into(),
                points: vec![[0., 0.], [40., 40.]],
            },
        });
        editor::feature(&mut doc, "color-effects.v1");
        editor::feature(&mut doc, "image-effects.v1");
        editor::feature(&mut doc, "shape-masks.v1");
        editor::feature(&mut doc, "mask-identities.v1");
        studio.session = Session::new(doc).unwrap();
        studio.select_layer(&id);
        let layer = studio.layer().unwrap();
        studio.apply(vec![
            editor::property(&layer, "positionX", serde_json::json!(15.0), time, true),
            editor::property(
                &layer,
                "mask/mask-test/feather",
                serde_json::json!(3.0),
                time,
                true,
            ),
        ]);
        studio.ux.hover_panel = "Timeline".into();
        let mut out = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::U,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |_| studio.app_shortcuts(&ctx),
        );
        out.textures_delta.clear();
        let (labels, _) = timeline_frame(&mut studio, &ctx, vec![]);
        for title in ["Position X", "Glow", "Glow Intensity", "Feather"] {
            assert!(
                labels.iter().any(|(text, _)| text == title),
                "{title}: {labels:?}"
            );
        }
        for unkeyed in ["Position Y", "Rotation", "Mask Path", "Expansion"] {
            assert!(
                !labels.iter().any(|(text, _)| text == unkeyed),
                "{unkeyed}: {labels:?}"
            );
        }
    }

    fn key_button_for_label(
        ctx: &egui::Context,
        labels: &[(String, egui::Pos2)],
        label: &str,
    ) -> egui::Pos2 {
        let label_position = labels
            .iter()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("missing {label:?} row; labels={labels:?}"))
            .1;
        recorded_transform_key_rects(ctx)
            .into_iter()
            .filter(|rect| (rect.center().y - label_position.y).abs() <= PROPERTY_ROW_HEIGHT / 2.0)
            .min_by(|a, b| {
                (a.center().y - label_position.y)
                    .abs()
                    .total_cmp(&(b.center().y - label_position.y).abs())
            })
            .unwrap_or_else(|| panic!("{label:?} row has no recorded key-button response"))
            .center()
    }
    fn collect_timeline_text(shape: &egui::Shape, labels: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(text) => labels.push((
                text.galley.text().to_owned(),
                text.pos + text.galley.size() * 0.5,
            )),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_timeline_text(shape, labels);
                }
            }
            _ => {}
        }
    }
    fn effects_frame(
        studio: &mut Studio,
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 850.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let layer = studio.layer().unwrap();
                    studio.layer_effect_controls(ui, &layer);
                });
            },
        );
        let labels = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.pos + text.galley.size() * 0.5,
                )),
                _ => None,
            })
            .collect();
        output.textures_delta.clear();
        labels
    }

    #[test]
    fn timeline_mask_opacity_toggle_adds_stable_key_and_undoes() {
        let mut studio = setup();
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        document.composition_mut().layers[0]
            .masks
            .push(aetherflow_headless::document::Mask {
                id: Some("timeline-mask".into()),
                name: Some("Reveal".into()),
                shape: aetherflow_headless::document::Shape {
                    kind: "rectangle".into(),
                    points: vec![[8.0, 8.0], [88.0, 72.0]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 0.65,
                feather: 0.0,
                expansion: 0.0,
            });
        editor::feature(&mut document, "shape-masks.v1");
        editor::feature(
            &mut document,
            aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
        );
        document.validate().unwrap();
        studio.session = aetherflow_headless::session::Session::new(document.clone()).unwrap();
        studio.selected = layer_id.clone();
        studio.frame = 12;
        studio.expanded_layers.insert(layer_id);

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        click_timeline_label(&mut studio, &ctx, "Masks · 1");
        click_timeline_disclosure(&mut studio, &ctx, "Reveal · rectangle");
        let (labels, _) = timeline_frame(&mut studio, &ctx, vec![]);
        for label in ["Opacity", "Feather", "Expansion", "Mask Path"] {
            assert!(
                labels.iter().any(|(text, _)| text == label),
                "missing {label} row; visible timeline labels: {labels:?}"
            );
        }
        let key_toggle = key_button_for_label(&ctx, &labels, "Opacity");
        let revision = studio.session.revision();
        timeline_frame(
            &mut studio,
            &ctx,
            vec![
                egui::Event::PointerMoved(key_toggle),
                button(key_toggle, true),
            ],
        );
        timeline_frame(&mut studio, &ctx, vec![button(key_toggle, false)]);

        let after = studio.session.snapshot().document;
        let property = aetherflow_headless::mask_animation::property("timeline-mask", "opacity");
        let track = after.composition().layers[0]
            .tracks
            .iter()
            .find(|track| track.property == property)
            .unwrap_or_else(|| {
                panic!(
                    "stable mask property track is created; tracks={:?}; status={}",
                    after.composition().layers[0]
                        .tracks
                        .iter()
                        .map(|track| &track.property)
                        .collect::<Vec<_>>(),
                    studio.status
                )
            });
        assert_eq!(track.keys.len(), 1);
        assert_eq!(track.keys[0].time, Time::new(1, 2).unwrap());
        assert_eq!(track.keys[0].value, serde_json::json!(0.65));
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, document);
        assert!(revision < studio.session.revision());
    }
    #[test]
    fn double_click_effect_parameter_reveals_exact_duplicate_effect_lane() {
        let mut studio = setup();
        let layer_id = studio.selected.clone();
        let mut doc = studio.session.snapshot().document;
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let mut first = aetherflow_headless::effects::default_effect("exposure");
        first.id = Some("reveal-first".into());
        let mut second = aetherflow_headless::effects::default_effect("exposure");
        second.id = Some("reveal-second".into());
        layer.effects = vec![first, second];
        editor::feature(&mut doc, "effect-identities.v1");
        editor::feature(&mut doc, "image-effects.v1");
        editor::feature(&mut doc, "color-effects.v1");
        studio.replace_project(doc);
        let ctx = egui::Context::default();
        let labels = effects_frame(&mut studio, &ctx, 200., vec![]);
        let parameter_rows: Vec<_> = labels.iter().filter(|(text, _)| text == "Amount").collect();
        let position = parameter_rows
            .last()
            .unwrap_or_else(|| panic!("parameter label missing; rendered labels: {labels:?}"))
            .1;
        effects_frame(
            &mut studio,
            &ctx,
            200.,
            vec![egui::Event::PointerMoved(position), button(position, true)],
        );
        effects_frame(&mut studio, &ctx, 200., vec![button(position, false)]);
        effects_frame(
            &mut studio,
            &ctx,
            200.,
            vec![egui::Event::PointerMoved(position), button(position, true)],
        );
        effects_frame(&mut studio, &ctx, 200., vec![button(position, false)]);
        assert!(studio.authoring.effect_reveal.is_some());
        let (timeline_labels, _) = timeline_frame(&mut studio, &ctx, vec![]);
        assert_eq!(
            studio.authoring.graph_target,
            key_selection::TrackTarget::Effect(1)
        );
        assert_eq!(studio.authoring.graph_property, "amount");
        assert!(studio.expanded_layers.contains(&layer_id));
        assert_eq!(studio.authoring.effect_selection, [1].into_iter().collect());
        assert!(timeline_labels.iter().any(|(text, _)| text == "● Amount"));
    }
    fn click_timeline_label(studio: &mut Studio, ctx: &egui::Context, label: &str) {
        let (labels, _) = timeline_frame(studio, ctx, vec![]);
        let pos = labels.iter().find(|(text, _)| text == label).unwrap().1;
        timeline_frame(
            studio,
            ctx,
            vec![egui::Event::PointerMoved(pos), button(pos, true)],
        );
        timeline_frame(studio, ctx, vec![button(pos, false)]);
    }
    fn click_timeline_disclosure(studio: &mut Studio, ctx: &egui::Context, label: &str) {
        let (labels, _) = timeline_frame(studio, ctx, vec![]);
        let text_center = labels.iter().find(|(text, _)| text == label).unwrap().1;
        let button_font = egui::TextStyle::Button.resolve(&ctx.style_of(ctx.theme()));
        let text_width = ctx.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(label.to_owned(), button_font, egui::Color32::WHITE)
                .size()
                .x
        });
        let disclosure = egui::pos2(text_center.x - text_width * 0.5 - 14.0, text_center.y);
        timeline_frame(
            studio,
            ctx,
            vec![
                egui::Event::PointerMoved(disclosure),
                button(disclosure, true),
            ],
        );
        timeline_frame(studio, ctx, vec![button(disclosure, false)]);
    }
    #[test]
    fn effect_timeline_lane_drag_targets_effect_track_and_undoes() {
        let mut studio = setup();
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let mut effect = aetherflow_headless::effects::default_effect("glow");
        effect.animation.insert(
            "amount".into(),
            aetherflow_headless::document::Track {
                property: "amount".into(),
                interpolation: "linear".into(),
                keys: vec![
                    aetherflow_headless::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(1.0),
                        tangents: None,
                    },
                    aetherflow_headless::document::Key {
                        time: Time::new(2, 1).unwrap(),
                        value: serde_json::json!(3.0),
                        tangents: None,
                    },
                ],
            },
        );
        document.composition_mut().layers[0].effects.push(effect);
        editor::feature(&mut document, "color-effects.v1");
        editor::feature(&mut document, "image-effects.v1");
        studio.session = aetherflow_headless::session::Session::new(document.clone()).unwrap();
        studio.selected = layer_id.clone();
        studio.expanded_layers.insert(layer_id);
        let ctx = egui::Context::default();
        click_timeline_label(&mut studio, &ctx, "Effects (1)");
        let (labels, keys) = timeline_frame(&mut studio, &ctx, vec![]);
        let amount_y = labels
            .iter()
            .find(|(text, _)| text == "Amount")
            .unwrap()
            .1
            .y;
        assert!(
            labels.iter().filter(|(text, _)| text == "Glow").count() <= 1,
            "an effect appears once in the Timeline, with no duplicate effect disclosure"
        );
        assert_eq!(keys.len(), 2, "effect lane should expose two key diamonds");
        assert!(
            keys.iter().all(|key| (key.y - amount_y).abs() <= 2.0),
            "key lane shares the actual Amount property row: keys {keys:?}, label y {amount_y}"
        );
        let mut keys = keys;
        keys.sort_by(|a, b| a.x.total_cmp(&b.x));
        let step = (keys[1].x - keys[0].x) / 48.0;
        let destination = egui::pos2(keys[0].x + step * 1.2, keys[0].y);
        timeline_frame(
            &mut studio,
            &ctx,
            vec![egui::Event::PointerMoved(keys[0]), button(keys[0], true)],
        );
        timeline_frame(
            &mut studio,
            &ctx,
            vec![egui::Event::PointerMoved(destination)],
        );
        timeline_frame(&mut studio, &ctx, vec![button(destination, false)]);
        let after = studio.session.snapshot().document;
        assert_eq!(
            after.composition().layers[0].tracks,
            document.composition().layers[0].tracks
        );
        assert_eq!(
            after.composition().layers[0].effects[0].animation["amount"].keys[0].time,
            Time::new(1, 24).unwrap()
        );
        assert_eq!(
            studio.authoring.selected_keys,
            [key_selection::effect_key_id(
                &studio.selected,
                0,
                "amount",
                Time::new(1, 24).unwrap()
            )]
            .into_iter()
            .collect()
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, document);
    }

    #[test]
    fn effect_timeline_unkeyed_amount_lane_adds_key_at_captured_playhead() {
        let mut studio = setup();
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        document.composition_mut().layers[0]
            .effects
            .push(aetherflow_headless::effects::default_effect("glow"));
        editor::feature(&mut document, "color-effects.v1");
        editor::feature(&mut document, "image-effects.v1");
        let layer_tracks = document.composition().layers[0].tracks.clone();
        studio.session = aetherflow_headless::session::Session::new(document).unwrap();
        studio.selected = layer_id;
        studio.frame = 12;
        studio.expanded_layers.insert(studio.selected.clone());
        let ctx = egui::Context::default();
        click_timeline_label(&mut studio, &ctx, "Effects (1)");
        let (labels, _) = timeline_frame(&mut studio, &ctx, vec![]);
        let diamond = key_button_for_label(&ctx, &labels, "Amount");
        timeline_frame(
            &mut studio,
            &ctx,
            vec![egui::Event::PointerMoved(diamond), button(diamond, true)],
        );
        timeline_frame(&mut studio, &ctx, vec![button(diamond, false)]);
        let after = studio.session.snapshot().document;
        let effect = &after.composition().layers[0].effects[0];
        assert_eq!(effect.animation["amount"].keys.len(), 1);
        assert_eq!(
            effect.animation["amount"].keys[0].time,
            Time::new(1, 2).unwrap()
        );
        assert_eq!(
            after.composition().layers[0].tracks,
            layer_tracks,
            "Timeline property key authoring stays on Effect.animation"
        );
    }

    #[test]
    fn effect_key_paste_targets_clicked_unkeyed_parameter_row() {
        let mut studio = setup();
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let mut effect = aetherflow_headless::effects::default_effect("glow");
        effect.animation.insert(
            "amount".into(),
            aetherflow_headless::document::Track {
                property: "amount".into(),
                interpolation: "smooth".into(),
                keys: vec![
                    aetherflow_headless::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(1.0),
                        tangents: None,
                    },
                    aetherflow_headless::document::Key {
                        time: Time::new(2, 1).unwrap(),
                        value: serde_json::json!(3.0),
                        tangents: None,
                    },
                ],
            },
        );
        document.composition_mut().layers[0].effects.push(effect);
        editor::feature(&mut document, "color-effects.v1");
        editor::feature(&mut document, "image-effects.v1");
        studio.session = aetherflow_headless::session::Session::new(document.clone()).unwrap();
        studio.selected = layer_id.clone();
        studio.frame = 12;
        studio.expanded_layers.insert(layer_id.clone());
        let ctx = egui::Context::default();
        click_timeline_label(&mut studio, &ctx, "Effects (1)");
        let (_, mut source_keys) = timeline_frame(&mut studio, &ctx, vec![]);
        source_keys.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(
            source_keys.len(),
            2,
            "the source Amount row exposes both keys"
        );
        let first = source_keys[0];
        timeline_frame(
            &mut studio,
            &ctx,
            vec![egui::Event::PointerMoved(first), button(first, true)],
        );
        timeline_frame(&mut studio, &ctx, vec![button(first, false)]);
        let second = source_keys[1];
        timeline_frame(
            &mut studio,
            &ctx,
            vec![
                egui::Event::ModifiersChanged(egui::Modifiers {
                    shift: true,
                    ..Default::default()
                }),
                egui::Event::PointerMoved(second),
                egui::Event::PointerButton {
                    pos: second,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers {
                        shift: true,
                        ..Default::default()
                    },
                },
            ],
        );
        timeline_frame(
            &mut studio,
            &ctx,
            vec![
                egui::Event::ModifiersChanged(egui::Modifiers {
                    shift: true,
                    ..Default::default()
                }),
                egui::Event::PointerButton {
                    pos: second,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers {
                        shift: true,
                        ..Default::default()
                    },
                },
            ],
        );
        assert_eq!(studio.authoring.selected_keys.len(), 2);
        assert!(studio.copy_keyframes());

        // The source property is now unkeyed. Its actual Timeline row remains a valid target.
        let mut unkeyed = studio.session.snapshot().document;
        unkeyed.composition_mut().layers[0].effects[0]
            .animation
            .remove("amount");
        studio.replace_project(unkeyed);
        let (labels, _) = timeline_frame(&mut studio, &ctx, vec![]);
        let amount_y = labels
            .iter()
            .find(|(text, _)| text == "Amount")
            .unwrap()
            .1
            .y;
        let ruler = studio.ux.timeline_ruler.unwrap();
        let row_click = egui::pos2(ruler.left() + 24., amount_y);
        timeline_frame(
            &mut studio,
            &ctx,
            vec![
                egui::Event::PointerMoved(row_click),
                button(row_click, true),
            ],
        );
        timeline_frame(&mut studio, &ctx, vec![button(row_click, false)]);
        assert_eq!(studio.authoring.graph_property, "amount");
        let (selected_labels, _) = timeline_frame(&mut studio, &ctx, vec![]);
        assert!(
            selected_labels.iter().any(|(text, _)| text == "● Amount"),
            "the selected effect parameter has a visible compact marker"
        );
        assert_eq!(
            studio.authoring.graph_target,
            key_selection::TrackTarget::Effect(0)
        );
        let at = evaluate::frame_time(
            studio.session.snapshot().document.composition(),
            studio.frame,
        )
        .unwrap();
        studio.paste_keyframes();
        let after = studio.session.snapshot().document;
        let effect = &after.composition().layers[0].effects[0];
        assert_eq!(effect.animation["amount"].interpolation, "smooth");
        assert_eq!(effect.animation["amount"].keys.len(), 2);
        assert_eq!(effect.animation["amount"].keys[0].time, at);
        assert_eq!(
            effect.animation["amount"].keys[1].time,
            evaluate::add_time(at, Time::new(2, 1).unwrap()).unwrap()
        );
        assert_eq!(
            after.composition().layers[0].tracks,
            document.composition().layers[0].tracks
        );
    }

    #[test]
    fn effect_timeline_particle_v2_key_row_saves_reopens_and_undoes() {
        let mut studio = setup();
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let mut effect = aetherflow_headless::effects::default_effect("particles");
        effect.params.insert("particle_system_version".into(), 2.0);
        effect.params.insert("emission_mode".into(), 0.0);
        document.composition_mut().layers[0].effects.push(effect);
        editor::feature(&mut document, "color-effects.v1");
        editor::feature(&mut document, "image-effects.v1");
        let original_layer_tracks = document.composition().layers[0].tracks.clone();
        studio.session = aetherflow_headless::session::Session::new(document.clone()).unwrap();
        studio.selected = layer_id;
        studio.frame = 12;
        studio.expanded_layers.insert(studio.selected.clone());
        let ctx = egui::Context::default();
        click_timeline_label(&mut studio, &ctx, "Effects (1)");

        let (labels, _) = timeline_frame(&mut studio, &ctx, vec![]);
        let key_toggle = key_button_for_label(&ctx, &labels, "Center Offset X");
        let rate_toggle = key_button_for_label(&ctx, &labels, "Particles per Second");
        for static_label in ["Start Time", "End Time"] {
            if let Some((_, position)) = labels.iter().find(|(text, _)| text == static_label) {
                assert!(recorded_transform_key_rects(&ctx).iter().all(|rect| {
                    (rect.center().y - position.y).abs() > PROPERTY_ROW_HEIGHT / 2.0
                }));
            }
        }

        let before_emitter_key = studio.session.snapshot().document;
        timeline_frame(
            &mut studio,
            &ctx,
            vec![
                egui::Event::PointerMoved(key_toggle),
                button(key_toggle, true),
            ],
        );
        timeline_frame(&mut studio, &ctx, vec![button(key_toggle, false)]);
        let after_emitter_key = studio.session.snapshot().document;
        assert_eq!(
            after_emitter_key.composition().layers[0].effects[0].animation["emitter_x"]
                .keys
                .len(),
            1
        );
        let before_rate_key = studio.session.snapshot().document;
        timeline_frame(
            &mut studio,
            &ctx,
            vec![
                egui::Event::PointerMoved(rate_toggle),
                button(rate_toggle, true),
            ],
        );
        timeline_frame(&mut studio, &ctx, vec![button(rate_toggle, false)]);

        let after = studio.session.snapshot().document;
        let effect = &after.composition().layers[0].effects[0];
        let time = Time::new(12, 24).unwrap();
        assert_eq!(effect.animation["emitter_x"].keys.len(), 1);
        assert_eq!(effect.animation["emitter_x"].keys[0].time, time);
        assert_eq!(effect.animation["rate"].keys.len(), 1);
        assert_eq!(effect.animation["rate"].keys[0].time, time);
        assert_eq!(
            aetherflow_headless::effects::animated(effect, time).params["emitter_x"],
            0.0
        );
        assert_eq!(
            aetherflow_headless::effects::animated(effect, time).params["rate"],
            aetherflow_headless::effects::parameter(effect, "rate")
        );
        assert_eq!(
            after.composition().layers[0].tracks,
            original_layer_tracks,
            "particle Timeline keys belong to Effect.animation"
        );

        let path = std::env::temp_dir().join(format!(
            "aetherflow-effect-timeline-particles-v2-{}.afp",
            std::process::id()
        ));
        let mut save = aetherflow_headless::storage::SaveTarget::new(path.clone()).unwrap();
        save.save(&after, aetherflow_headless::storage::Fault::None)
            .unwrap();
        let reopened = aetherflow_headless::storage::open(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            reopened, after,
            "effect key survives native save and reopen"
        );
        assert_eq!(
            aetherflow_headless::effects::animated(
                &reopened.composition().layers[0].effects[0],
                time
            )
            .params["emitter_x"],
            0.0
        );
        assert_eq!(
            reopened.composition().layers[0].effects[0].animation["rate"].keys[0].time,
            time
        );

        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(
            studio.session.snapshot().document,
            before_rate_key,
            "undoing the rate key restores the fully materialized pre-rate document"
        );
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(
            studio.session.snapshot().document,
            before_rate_key,
            "second rate undo returns to the fully materialized pre-rate document"
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(
            studio.session.snapshot().document,
            before_emitter_key,
            "undoing the emitter key restores the fully materialized pre-emitter document"
        );
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before_rate_key);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after);
    }

    #[test]
    fn effect_timeline_chroma_rgb_child_rows_keep_lane_alignment_and_order() {
        let mut studio = setup();
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let mut effect = aetherflow_headless::effects::default_effect("chroma_key");
        for (channel, frame) in [("screenR", 0), ("screenG", 12), ("screenB", 24)] {
            effect.animation.insert(
                channel.into(),
                aetherflow_headless::document::Track {
                    property: channel.into(),
                    interpolation: "linear".into(),
                    keys: vec![aetherflow_headless::document::Key {
                        time: Time::new(frame, 24).unwrap(),
                        value: serde_json::json!(aetherflow_headless::effects::parameter(
                            &effect, channel
                        )),
                        tangents: None,
                    }],
                },
            );
        }
        document.composition_mut().layers[0].effects.push(effect);
        editor::feature(&mut document, "color-effects.v1");
        editor::feature(&mut document, "image-effects.v1");
        studio.session = aetherflow_headless::session::Session::new(document).unwrap();
        studio.selected = layer_id.clone();
        studio.expanded_layers.insert(layer_id);
        let ctx = egui::Context::default();
        click_timeline_label(&mut studio, &ctx, "Effects (1)");
        let (labels, keys) = timeline_frame(&mut studio, &ctx, vec![]);
        let rgb: Vec<_> = ["R", "G", "B"]
            .into_iter()
            .map(|channel| labels.iter().find(|(text, _)| text == channel).unwrap().1)
            .collect();
        assert!(
            rgb[0].y < rgb[1].y && rgb[1].y < rgb[2].y,
            "RGB children use natural order"
        );
        assert_eq!(keys.len(), 3, "each animated channel has its own lane key");
        let mut key_rows: Vec<_> = keys.iter().map(|key| key.y).collect();
        key_rows.sort_by(f32::total_cmp);
        assert!(
            key_rows
                .iter()
                .zip(&rgb)
                .all(|(lane_y, row)| (lane_y - row.y).abs() <= 2.0),
            "each RGB lane aligns to its corresponding actual channel control row: lanes {key_rows:?}, labels {rgb:?}"
        );
    }

    #[test]
    fn effect_timeline_keys_follow_shared_ruler_at_zero_and_across_plot() {
        let mut studio = setup();
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let mut effect = aetherflow_headless::effects::default_effect("glow");
        for property in ["amount", "threshold"] {
            effect.animation.insert(
                property.into(),
                aetherflow_headless::document::Track {
                    property: property.into(),
                    interpolation: "linear".into(),
                    keys: [0, 12, 48]
                        .into_iter()
                        .map(|frame| aetherflow_headless::document::Key {
                            time: Time::new(frame, 24).unwrap(),
                            value: serde_json::json!(1.0),
                            tangents: None,
                        })
                        .collect(),
                },
            );
        }
        document.composition_mut().layers[0].effects.push(effect);
        editor::feature(&mut document, "color-effects.v1");
        editor::feature(&mut document, "image-effects.v1");
        studio.session = aetherflow_headless::session::Session::new(document.clone()).unwrap();
        studio.selected = layer_id.clone();
        studio.expanded_layers.insert(layer_id);
        let ctx = egui::Context::default();
        click_timeline_label(&mut studio, &ctx, "Effects (1)");

        let (_, keys) = timeline_frame(&mut studio, &ctx, vec![]);
        let ruler = studio.ux.timeline_ruler.unwrap();
        let (view_start, view_span) = studio.timeline_view(&document);
        let expected_x =
            |frame: f64| ruler.left() + ruler.width() * ((frame - view_start) / view_span) as f32;
        assert_eq!(
            keys.len(),
            6,
            "both supported property lanes expose their keys"
        );
        let mut rows: Vec<Vec<egui::Pos2>> = Vec::new();
        for key in keys {
            if let Some(row) = rows.iter_mut().find(|row| (row[0].y - key.y).abs() < 2.) {
                row.push(key);
            } else {
                rows.push(vec![key]);
            }
        }
        assert_eq!(
            rows.len(),
            2,
            "amount and threshold use separate property rows"
        );
        let mut row_xs = Vec::new();
        for row in &mut rows {
            row.sort_by(|a, b| a.x.total_cmp(&b.x));
            assert_eq!(row.len(), 3, "each property lane exposes 0, 12, and 48");
            for (key, frame) in row.iter().zip([0., 12., 48.]) {
                assert!(
                    (key.x - expected_x(frame)).abs() < 0.1,
                    "frame {frame} at x={} should use shared ruler x={}",
                    key.x,
                    expected_x(frame)
                );
            }
            row_xs.push(row.iter().map(|key| key.x).collect::<Vec<_>>());
        }
        assert_eq!(
            row_xs[0], row_xs[1],
            "effect properties share exact plot x positions"
        );
        assert!(
            (row_xs[0][0] - ruler.left()).abs() < 0.1,
            "frame zero starts at ruler left"
        );
    }

    #[test]
    fn effect_timeline_narrow_property_controls_stop_at_lane_boundary() {
        let ctx = egui::Context::default();
        let mut effect = aetherflow_headless::effects::default_effect("glow");
        let mut control = Rect::NOTHING;
        let mut lane_rect = Rect::NOTHING;
        let mut draw_lane = |ui: &mut egui::Ui,
                             _effect: &mut aetherflow_headless::document::Effect,
                             _property: &str| {
            (lane_rect, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.), egui::Sense::click());
        };
        let mut lane = Some(&mut draw_lane as EffectLaneDraw<'_>);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320., 60.))),
                ..Default::default()
            },
            |ui| {
                let mut changed = false;
                control = effect_parameter_field_at_time_with_lane(
                    ui,
                    &mut effect,
                    &mut changed,
                    "amount",
                    "Radius",
                    1.,
                    0.,
                    10.,
                    false,
                    Some(Time::new(0, 1).unwrap()),
                    Some(180.),
                    &mut lane,
                )
                .rect;
            },
        );
        output.textures_delta.clear();
        assert!(
            control.right() <= lane_rect.left() + 0.1,
            "reserved value/key cluster ({}) must not intrude into key lane ({})",
            control.right(),
            lane_rect.left()
        );
        assert!(
            (control.center().y - lane_rect.center().y).abs() < 3.0,
            "value y={} and lane y={} should share one property row",
            control.center().y,
            lane_rect.center().y
        );
    }
    #[test]
    fn escape_and_focus_loss_cancel_project_drag_without_editing() {
        for cancel in [
            egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            },
            egui::Event::WindowFocused(false),
        ] {
            let mut s = setup();
            let ctx = egui::Context::default();
            let rect = input_frame(&mut s, &ctx, vec![]);
            let before = s.session.snapshot().document;
            let target = egui::pos2(600., 400.);
            input_frame(
                &mut s,
                &ctx,
                vec![
                    button(rect.center(), true),
                    egui::Event::PointerMoved(target),
                ],
            );
            assert!(s.project_drag.is_some());
            input_frame(&mut s, &ctx, vec![cancel, button(target, false)]);
            assert!(s.project_drag.is_none());
            assert!(s.alpha.project_canvas_drop.is_none());
            assert_eq!(s.session.snapshot().document, before);
        }
    }
    #[test]
    fn complete_project_drag_in_one_input_frame_inserts_once_and_undoes() {
        let mut s = setup();
        let ctx = egui::Context::default();
        let rect = input_frame(&mut s, &ctx, vec![]);
        let origin = rect.center();
        let drop = egui::pos2(600., 400.);
        let before = s.session.snapshot().document;
        input_frame(
            &mut s,
            &ctx,
            vec![
                egui::Event::PointerMoved(origin),
                button(origin, true),
                egui::Event::PointerMoved(drop),
                button(drop, false),
            ],
        );
        let after = s.session.snapshot().document;
        assert_eq!(
            after.composition().layers.len(),
            before.composition().layers.len() + 1
        );
        let new = after
            .composition()
            .layers
            .iter()
            .find(|l| l.id == s.selected)
            .unwrap();
        assert_eq!(new.source.as_deref(), Some("orbit"));
        assert_eq!(new.timing.as_ref().unwrap().in_point.seconds(), 2.);
        assert!(s.project_drag.is_none());
        input_frame(&mut s, &ctx, vec![button(drop, true), button(drop, false)]);
        assert_eq!(s.session.snapshot().document, after);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn project_click_never_leaves_a_pending_drop() {
        let mut s = setup();
        let ctx = egui::Context::default();
        let rect = input_frame(&mut s, &ctx, vec![]);
        let p = rect.center();
        let before = s.session.snapshot().document;
        input_frame(
            &mut s,
            &ctx,
            vec![
                egui::Event::PointerMoved(p),
                button(p, true),
                button(p, false),
            ],
        );
        assert!(s.project_drag.is_none());
        let drop = egui::pos2(600., 400.);
        input_frame(&mut s, &ctx, vec![button(drop, true), button(drop, false)]);
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn project_table_row_click_selects_without_starting_a_drop() {
        let mut s = setup();
        let ctx = egui::Context::default();
        let mut rect = Rect::NOTHING;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let scope = ui.scope(|ui| {
                ui.add_sized([180., 22.], egui::Label::new("Orbit vector"));
            });
            rect = scope.response.rect;
            let response = ui.interact(
                rect,
                egui::Id::new(("project-row", "orbit")),
                egui::Sense::click_and_drag(),
            );
            s.project_item_response(ui, &response, "orbit", None);
            if response.clicked() {
                s.project_selection = "orbit".into();
            }
        });
        output.textures_delta.clear();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(rect.center()),
                    button(rect.center(), true),
                    button(rect.center(), false),
                ],
                ..Default::default()
            },
            |ui| {
                let scope = ui.scope(|ui| {
                    ui.add_sized([180., 22.], egui::Label::new("Orbit vector"));
                });
                let response = ui.interact(
                    scope.response.rect,
                    egui::Id::new(("project-row", "orbit")),
                    egui::Sense::click_and_drag(),
                );
                s.project_item_response(ui, &response, "orbit", None);
                if response.clicked() {
                    s.project_selection = "orbit".into();
                }
            },
        );
        output.textures_delta.clear();
        assert_eq!(s.project_selection, "orbit");
        assert!(s.project_drag.is_none());
    }
    #[test]
    fn clicking_project_background_clears_multi_selection() {
        let mut s = setup();
        let doc = s.session.snapshot().document;
        s.project_selection = doc.assets[0].id.clone();
        s.ux.project_selected = doc.assets.iter().map(|a| a.id.clone()).collect();
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420., 700.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| s.project_contents(ui, &doc),
            );
            out.textures_delta.clear();
        };
        run(&mut s, vec![]);
        let p = egui::pos2(200., 500.);
        for pressed in [true, false] {
            run(
                &mut s,
                vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert!(s.project_selection.is_empty());
        assert!(s.ux.project_selected.is_empty());
        assert_eq!(s.session.snapshot().document, doc);
    }
    #[test]
    fn project_folder_membership_round_trips_with_document_extensions() {
        let mut document = editor::demo();
        let mut folders = ProjectFolders {
            version: 1,
            folders: vec![ProjectFolder {
                id: "folder-footage".into(),
                name: "Footage".into(),
                parent: None,
            }],
            memberships: std::collections::BTreeMap::from([(
                "solid-red".into(),
                "folder-footage".into(),
            )]),
        };
        store_project_folders(&mut document, &folders).unwrap();
        let reopened = Document::parse(&document.serialize().unwrap()).unwrap();
        folders = project_folders(&reopened).unwrap();
        assert_eq!(folders.version, 1);
        assert_eq!(folders.folders[0].name, "Footage");
        assert_eq!(folders.memberships["solid-red"], "folder-footage");
    }
    #[test]
    fn project_tree_and_multi_item_folder_moves_are_undoable() {
        let mut s = setup();
        let initial = s.session.snapshot().document;
        let ids: Vec<_> = initial
            .assets
            .iter()
            .take(2)
            .map(|a| a.id.clone())
            .collect();
        assert_eq!(ids.len(), 2);
        s.ux.project_visible = ids.clone();
        s.select_project_items(&ids[0], Default::default());
        s.select_project_items(
            &ids[1],
            egui::Modifiers {
                command: true,
                ..Default::default()
            },
        );
        assert_eq!(s.ux.project_selected.len(), 2);
        s.create_project_folder(&initial, "Footage");
        let parent = s.alpha.project_folder_filter.clone();
        s.create_project_folder(&s.session.snapshot().document, "Plates");
        let child = s.alpha.project_folder_filter.clone();
        let before_move = s.session.snapshot().document;
        s.assign_project_folder(&before_move, &ids[0], Some(&child));
        let moved = s.session.snapshot().document;
        let folders = project_folders(&moved).unwrap();
        for id in &ids {
            assert_eq!(folders.memberships[id], child);
        }
        assert_eq!(
            folders
                .folders
                .iter()
                .find(|f| f.id == child)
                .unwrap()
                .parent,
            Some(parent.clone())
        );
        let items: Vec<_> = initial
            .assets
            .iter()
            .take(2)
            .map(|a| ProjectRow {
                depth: 0,
                id: a.id.clone(),
                name: a.name.clone(),
                kind: a.kind.clone(),
                size: a.size,
                duration: a.duration,
                uses: 0,
                path: a.path.clone(),
                composition: false,
            })
            .collect();
        let open = project_tree(&folders, &items, &Default::default(), false);
        assert!(open.iter().all(|row| row.id != ROOT_FOLDER));
        assert!(open
            .iter()
            .filter(|r| r.kind != "folder")
            .all(|r| r.depth == 2));
        let closed = project_tree(
            &folders,
            &items,
            &std::collections::BTreeSet::from([parent]),
            false,
        );
        assert_eq!(closed.len(), 1);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before_move);
        let count = before_move.composition().layers.len();
        s.insert_project_items(&ids[0], 0, Some([100., 100.]));
        assert_eq!(
            s.session.snapshot().document.composition().layers.len(),
            count + 2
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before_move);
    }
    #[test]
    fn canvas_drop_places_source_at_pointer_and_undoes_once() {
        let mut s = setup();
        s.frame = 24;
        let before = s.session.snapshot().document;
        s.drop_instance_on_canvas("orbit", [400., 250.]);
        let after = s.session.snapshot().document;
        let layer = after
            .composition()
            .layers
            .iter()
            .find(|l| l.id == s.selected)
            .unwrap();
        assert_eq!(layer.source.as_deref(), Some("orbit"));
        assert_eq!(layer.transform.anchor, [128., 128.]);
        assert_eq!(layer.position, [400., 250.]);
        assert_eq!(
            evaluate::world([0.; 2], layer.position, &layer.transform),
            [272., 122.]
        );
        assert_eq!(
            layer.timing.as_ref().unwrap().in_point,
            Time::new(1, 1).unwrap()
        );
        assert_eq!(
            after.composition().layers.len(),
            before.composition().layers.len() + 1
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
        let comp = before.composition().id.clone();
        s.drop_instance_on_canvas(&comp, [400., 250.]);
        assert_eq!(
            s.session.snapshot().document,
            before,
            "self-composition drops must be refused"
        );
    }
    #[test]
    fn project_folder_drop_is_atomic_and_does_not_create_a_layer() {
        let mut s = setup();
        let before = s.session.snapshot().document;
        s.create_project_folder(&before, "Footage");
        let first = s.alpha.project_folder_filter.clone();
        s.create_project_folder(&s.session.snapshot().document, "Compositions");
        assert_ne!(
            first, s.alpha.project_folder_filter,
            "folder IDs must be unique even without new assets"
        );
        let baseline = s.session.snapshot().document;
        let ctx = egui::Context::default();
        let rect = input_frame(&mut s, &ctx, vec![]);
        let target = egui::pos2(150., 150.);
        s.alpha.project_folder_targets.push((
            first.clone(),
            Rect::from_center_size(target, Vec2::splat(30.)),
            ctx.layer_id_at(rect.center()).unwrap(),
        ));
        input_frame(
            &mut s,
            &ctx,
            vec![
                egui::Event::PointerMoved(rect.center()),
                button(rect.center(), true),
                egui::Event::PointerMoved(target),
                button(target, false),
            ],
        );
        let after = s.session.snapshot().document;
        assert_eq!(project_folders(&after).unwrap().memberships["orbit"], first);
        assert_eq!(after.compositions, baseline.compositions);
        assert!(s.project_drag.is_none());
        assert!(s.alpha.project_canvas_drop.is_none());
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, baseline);
    }

    #[test]
    fn effect_amount_keys_sample_change_and_remove_cleanly() {
        use aetherflow_headless::document::Time;
        let mut effect = aetherflow_headless::effects::default_effect("blur");
        let first = Time { num: 0, den: 1 };
        let last = Time { num: 2, den: 1 };
        set_effect_numeric_key(&mut effect, "amount", first, serde_json::json!(2.0));
        set_effect_numeric_key(&mut effect, "amount", last, serde_json::json!(10.0));
        assert!(aetherflow_headless::effects::valid_animation(&effect));
        let middle = Time { num: 1, den: 1 };
        assert_eq!(
            aetherflow_headless::effects::animated(&effect, middle).amount,
            6.0
        );
        remove_effect_numeric_key(&mut effect, "amount", first, 2.0);
        assert_eq!(effect.animation["amount"].keys.len(), 1);
        remove_effect_numeric_key(&mut effect, "amount", last, 10.0);
        assert!(!effect.animation.contains_key("amount"));
        assert_eq!(effect.amount, 10.0);
    }

    #[test]
    fn grouped_color_keys_complete_remove_preserve_base_and_navigate() {
        use aetherflow_headless::document::Time;
        let channels = ["redA", "greenA", "blueA"];
        let first = Time { num: 0, den: 1 };
        let middle = Time { num: 1, den: 1 };
        let last = Time { num: 2, den: 1 };
        let mut effect = aetherflow_headless::effects::default_effect("gradient");
        effect.params.insert("redA".into(), 0.1);
        effect.params.insert("greenA".into(), 0.2);
        effect.params.insert("blueA".into(), 0.3);
        for (id, start, end) in [
            ("redA", 0.0, 0.8),
            ("greenA", 0.2, 0.6),
            ("blueA", 0.4, 1.0),
        ] {
            set_effect_numeric_key(&mut effect, id, first, serde_json::json!(start));
            set_effect_numeric_key(&mut effect, id, last, serde_json::json!(end));
        }
        let sampled = effect_color_group_sample(&effect, channels, middle);
        assert_eq!(sampled, [0.4, 0.4, 0.7]);
        assert_eq!(
            effect_color_group_key_times(&effect, channels),
            [first, last]
        );

        // A partial group is displayed as partial and clicking the group button
        // completes every channel using the sampled playhead color.
        effect
            .animation
            .get_mut("greenA")
            .unwrap()
            .keys
            .retain(|key| key.time != middle);
        set_effect_numeric_key(&mut effect, "redA", middle, serde_json::json!(sampled[0]));
        assert_eq!(
            effect_color_group_has_key(&effect, channels, middle),
            (false, true)
        );
        toggle_effect_color_group_key(&mut effect, channels, middle);
        assert_eq!(
            effect_color_group_has_key(&effect, channels, middle),
            (true, true)
        );
        for (id, value) in channels.into_iter().zip(sampled) {
            assert_eq!(
                effect.animation[id]
                    .keys
                    .iter()
                    .find(|key| key.time == middle)
                    .unwrap()
                    .value,
                serde_json::json!(value)
            );
        }

        // A picker edit updates animated channels at the playhead while static
        // channels remain base values.
        effect.animation.remove("blueA");
        set_effect_color_group_values(&mut effect, channels, middle, [0.25, 0.35, 0.45]);
        assert_eq!(
            effect.animation["redA"]
                .keys
                .iter()
                .find(|key| key.time == middle)
                .unwrap()
                .value,
            serde_json::json!(0.25)
        );
        assert_eq!(
            effect.animation["greenA"]
                .keys
                .iter()
                .find(|key| key.time == middle)
                .unwrap()
                .value,
            serde_json::json!(0.35)
        );
        assert_eq!(effect.params["blueA"], 0.45);

        let rendered = aetherflow_headless::effects::animated(&effect, middle);
        assert_eq!(rendered.params["redA"], 0.25);
        assert_eq!(rendered.params["greenA"], 0.35);
        assert_eq!(rendered.params["blueA"], 0.45);
        assert!(aetherflow_headless::effects::valid_animation(&effect));

        // Removing every channel's last key preserves the visible sampled color.
        let mut static_effect = aetherflow_headless::effects::default_effect("gradient");
        for (id, value) in channels.into_iter().zip([0.1, 0.2, 0.3]) {
            set_effect_numeric_key(&mut static_effect, id, middle, serde_json::json!(value));
        }
        toggle_effect_color_group_key(&mut static_effect, channels, middle);
        assert!(channels
            .iter()
            .all(|id| !static_effect.animation.contains_key(*id)));
        assert_eq!(static_effect.params["redA"], 0.1);
        assert_eq!(static_effect.params["greenA"], 0.2);
        assert_eq!(static_effect.params["blueA"], 0.3);

        // Keyed colors survive document serialization and participate in the
        // same atomic undo/redo transaction used by inspector edits.
        let mut document = aetherflow_headless::editor::blank();
        document.composition_mut().layers[0]
            .effects
            .push(effect.clone());
        aetherflow_headless::editor::feature(&mut document, "color-effects.v1");
        aetherflow_headless::editor::feature(&mut document, "image-effects.v1");
        let encoded = serde_json::to_vec(&document).unwrap();
        let reopened: aetherflow_headless::document::Document =
            serde_json::from_slice(&encoded).unwrap();
        assert_eq!(reopened, document);
        assert_eq!(
            aetherflow_headless::effects::animated(
                &reopened.composition().layers[0].effects[0],
                middle
            )
            .params["greenA"],
            0.35
        );

        let mut transaction_doc = aetherflow_headless::editor::blank();
        transaction_doc.composition_mut().layers[0]
            .effects
            .push(aetherflow_headless::effects::default_effect("gradient"));
        aetherflow_headless::editor::feature(&mut transaction_doc, "color-effects.v1");
        aetherflow_headless::editor::feature(&mut transaction_doc, "image-effects.v1");
        let mut session = aetherflow_headless::session::Session::new(transaction_doc).unwrap();
        let baseline = session.snapshot().document;
        let mut edited = baseline.clone();
        let effect = &mut edited.composition_mut().layers[0].effects[0];
        set_effect_color_group_values(effect, channels, middle, [0.6, 0.5, 0.4]);
        toggle_effect_color_group_key(effect, channels, middle);
        session
            .apply(
                session.revision(),
                &[aetherflow_headless::session::Command::ReplaceDocument { document: edited }],
            )
            .unwrap();
        let saved = session.snapshot().document;
        assert_eq!(
            aetherflow_headless::effects::animated(
                &saved.composition().layers[0].effects[0],
                middle
            )
            .params["redA"],
            0.6
        );
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, baseline);
        session.redo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, saved);
    }

    #[test]
    fn grouped_color_key_button_adds_keys_from_a_pointer_click() {
        use aetherflow_headless::document::Time;
        let ctx = egui::Context::default();
        let screen_rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480.0, 120.0));
        let channels = ["redA", "greenA", "blueA"];
        let time = Time { num: 1, den: 1 };
        let mut effect = aetherflow_headless::effects::default_effect("gradient");
        let mut rect = Rect::NOTHING;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            |ui| {
                rect = effect_color_group_key_button(
                    ui,
                    &mut effect,
                    channels,
                    time,
                    "Start color",
                    None,
                )[1]
                .rect;
            },
        );
        output.textures_delta.clear();
        let pos = rect.center();
        for pressed in [true, false] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    events: vec![egui::Event::PointerMoved(pos), button(pos, pressed)],
                    ..Default::default()
                },
                |ui| {
                    effect_color_group_key_button(
                        ui,
                        &mut effect,
                        channels,
                        time,
                        "Start color",
                        None,
                    );
                },
            );
            output.textures_delta.clear();
        }
        assert_eq!(
            effect_color_group_has_key(&effect, channels, time),
            (true, true)
        );
        for id in channels {
            assert_eq!(effect.animation[id].keys.len(), 1);
            assert_eq!(effect.animation[id].keys[0].time, time);
        }
    }

    #[test]
    fn standard_effect_amount_ranges_accept_animation_tracks() {
        use aetherflow_headless::document::Time;
        let time = Time { num: 0, den: 1 };
        for kind in [
            "blur",
            "glow",
            "gradient",
            "turbulence_noise",
            "voronoi",
            "turbulence_distort",
            "wave",
            "fractal_distort",
            "exposure",
            "contrast",
            "saturation",
            "hue",
            "invert",
            "grayscale",
            "tint",
            "curves",
            "studio.aetherflow.exposure",
            "studio.aetherflow.hue",
        ] {
            let mut effect = aetherflow_headless::effects::default_effect(kind);
            let amount = effect.amount;
            set_effect_numeric_key(&mut effect, "amount", time, serde_json::json!(amount));
            assert!(
                aetherflow_headless::effects::valid_animation(&effect),
                "{kind}"
            );
        }
    }

    #[test]
    fn specialized_keyer_and_roto_controls_sample_and_roto_amount_undoes() {
        use aetherflow_headless::document::Time;
        use aetherflow_headless::session::Command;
        let first = Time { num: 0, den: 1 };
        let last = Time { num: 2, den: 1 };
        let middle = Time { num: 1, den: 1 };

        for (kind, property, start, end) in [
            ("chroma_key", "similarity", 0.1, 0.5),
            ("luma_key", "lower", 0.0, 2.0),
            ("roto_brush", "amount", 0.0, 1.0),
        ] {
            let mut effect = aetherflow_headless::effects::default_effect(kind);
            set_effect_numeric_key(&mut effect, property, first, serde_json::json!(start));
            set_effect_numeric_key(&mut effect, property, last, serde_json::json!(end));
            assert!(
                aetherflow_headless::effects::valid_animation(&effect),
                "{kind}"
            );
            let sampled = aetherflow_headless::effects::animated(&effect, middle);
            let value = if property == "amount" {
                sampled.amount
            } else {
                sampled.params[property]
            };
            assert!((value - (start + end) / 2.0).abs() < 1e-9, "{kind}");
        }

        let mut document = aetherflow_headless::editor::blank();
        document.composition_mut().layers[0]
            .effects
            .push(aetherflow_headless::effects::default_effect("roto_brush"));
        aetherflow_headless::editor::feature(&mut document, "color-effects.v1");
        aetherflow_headless::editor::feature(&mut document, "image-effects.v1");
        aetherflow_headless::editor::feature(&mut document, "roto-effect.v1");
        let mut session = aetherflow_headless::session::Session::new(document).unwrap();
        let baseline = session.snapshot().document;
        let mut edited = baseline.clone();
        let effect = &mut edited.composition_mut().layers[0].effects[0];
        set_effect_numeric_key(effect, "amount", first, serde_json::json!(0.25));
        session
            .apply(
                session.revision(),
                &[Command::ReplaceDocument { document: edited }],
            )
            .unwrap();
        assert_eq!(
            session.snapshot().document.composition().layers[0].effects[0].animation["amount"]
                .keys
                .len(),
            1
        );
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, baseline);
        session.redo(session.revision()).unwrap();
        assert_eq!(
            session.snapshot().document.composition().layers[0].effects[0].animation["amount"].keys
                [0]
            .value,
            serde_json::json!(0.25)
        );
    }

    #[test]
    fn scalar_effect_parameter_key_samples_and_undoes_through_document_transaction() {
        use aetherflow_headless::document::Time;
        use aetherflow_headless::session::Command;
        let mut document = aetherflow_headless::editor::blank();
        let layer = document.composition_mut().layers.first_mut().unwrap();
        let mut effect = aetherflow_headless::effects::default_effect("glow");
        set_effect_numeric_key(
            &mut effect,
            "threshold",
            Time { num: 0, den: 1 },
            serde_json::json!(0.2),
        );
        set_effect_numeric_key(
            &mut effect,
            "threshold",
            Time { num: 2, den: 1 },
            serde_json::json!(0.8),
        );
        assert!(aetherflow_headless::effects::valid_animation(&effect));
        let sampled = aetherflow_headless::effects::animated(&effect, Time { num: 1, den: 1 });
        assert!((sampled.params["threshold"] - 0.5).abs() < 1e-9);
        let mut invalid = effect.clone();
        set_effect_numeric_key(
            &mut invalid,
            "threshold",
            Time { num: 3, den: 1 },
            serde_json::json!(1.5),
        );
        assert!(!aetherflow_headless::effects::valid_animation(&invalid));
        layer.effects.push(effect);
        aetherflow_headless::editor::feature(&mut document, "color-effects.v1");
        aetherflow_headless::editor::feature(&mut document, "image-effects.v1");
        let mut session = aetherflow_headless::session::Session::new(document).unwrap();
        let mut edited = session.snapshot().document;
        set_effect_numeric_key(
            &mut edited.composition_mut().layers[0].effects[0],
            "threshold",
            Time { num: 1, den: 1 },
            serde_json::json!(0.6),
        );
        session
            .apply(
                session.revision(),
                &[Command::ReplaceDocument { document: edited }],
            )
            .unwrap();
        assert_eq!(
            session.snapshot().document.composition().layers[0].effects[0].animation["threshold"]
                .keys
                .len(),
            3
        );
        session.undo(session.revision()).unwrap();
        assert_eq!(
            session.snapshot().document.composition().layers[0].effects[0].animation["threshold"]
                .keys
                .len(),
            2
        );
        session.redo(session.revision()).unwrap();
        assert_eq!(
            session.snapshot().document.composition().layers[0].effects[0].animation["threshold"]
                .keys
                .len(),
            3
        );
    }

    #[test]
    fn effect_amount_key_transaction_undoes_and_redoes() {
        use aetherflow_headless::{document::Time, session::Command};
        let mut document = aetherflow_headless::editor::blank();
        let layer = document.composition_mut().layers.first_mut().unwrap();
        let mut effect = aetherflow_headless::effects::default_effect("blur");
        set_effect_numeric_key(
            &mut effect,
            "amount",
            Time { num: 0, den: 1 },
            serde_json::json!(2.0),
        );
        layer.effects.push(effect);
        aetherflow_headless::editor::feature(&mut document, "color-effects.v1");
        aetherflow_headless::editor::feature(&mut document, "image-effects.v1");
        let mut session = aetherflow_headless::session::Session::new(document).unwrap();
        let mut edited = session.snapshot().document;
        let effect = &mut edited.composition_mut().layers[0].effects[0];
        set_effect_numeric_key(
            effect,
            "amount",
            Time { num: 1, den: 1 },
            serde_json::json!(8.0),
        );
        session
            .apply(
                session.revision(),
                &[Command::ReplaceDocument { document: edited }],
            )
            .unwrap();
        assert_eq!(
            session.snapshot().document.composition().layers[0].effects[0].animation["amount"]
                .keys
                .len(),
            2
        );
        session.undo(session.revision()).unwrap();
        assert_eq!(
            session.snapshot().document.composition().layers[0].effects[0].animation["amount"]
                .keys
                .len(),
            1
        );
        session.redo(session.revision()).unwrap();
        assert_eq!(
            session.snapshot().document.composition().layers[0].effects[0].animation["amount"]
                .keys
                .len(),
            2
        );
    }

    #[test]
    fn manifest_integer_effect_control_commits_an_integer_value() {
        fn draw_parameter(
            ctx: &egui::Context,
            effect: &mut aetherflow_headless::document::Effect,
            events: Vec<egui::Event>,
        ) -> (egui::Response, bool) {
            let mut changed = false;
            let mut response = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500.0, 300.0),
                    )),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        response = Some(effect_parameter_field(
                            ui,
                            effect,
                            &mut changed,
                            "octaves",
                            "Octaves",
                            4.0,
                            1.0,
                            8.0,
                            true,
                        ));
                    });
                },
            );
            output.textures_delta.clear();
            (response.unwrap(), changed)
        }

        let mut s = setup();
        let layer_id = s.selected.clone();
        let mut effect = aetherflow_headless::effects::default_effect("turbulence_noise");
        let mut baseline = s.session.snapshot().document;
        baseline
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects = vec![effect.clone()];
        editor::feature(&mut baseline, "image-effects.v1");
        editor::feature(&mut baseline, "color-effects.v1");
        s.replace_project(baseline.clone());
        baseline = s.session.snapshot().document;
        let history = s.session.history().current;

        let ctx = egui::Context::default();
        let (field, _) = draw_parameter(&ctx, &mut effect, vec![]);
        let point = field.rect.center();
        draw_parameter(
            &ctx,
            &mut effect,
            vec![egui::Event::PointerMoved(point), button(point, true)],
        );
        draw_parameter(&ctx, &mut effect, vec![button(point, false)]);
        draw_parameter(&ctx, &mut effect, vec![egui::Event::Text("6".into())]);
        let (_, changed) = draw_parameter(
            &ctx,
            &mut effect,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        assert!(changed);
        assert_eq!(effect.params.get("octaves"), Some(&6.0));
        assert_eq!(effect.params["octaves"].fract(), 0.0);

        let mut document = s.session.snapshot().document;
        document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects[0] = effect.clone();
        s.replace_project(document);
        assert_eq!(s.session.history().current, history + 1);

        let (field, _) = draw_parameter(&ctx, &mut effect, vec![]);
        let point = field.rect.center();
        draw_parameter(
            &ctx,
            &mut effect,
            vec![egui::Event::PointerMoved(point), button(point, true)],
        );
        draw_parameter(&ctx, &mut effect, vec![button(point, false)]);
        draw_parameter(&ctx, &mut effect, vec![egui::Event::Text("9".into())]);
        let (_, changed) = draw_parameter(
            &ctx,
            &mut effect,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        assert!(changed);
        assert_eq!(effect.params.get("octaves"), Some(&8.0));

        let mut document = s.session.snapshot().document;
        document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects[0] = effect;
        s.replace_project(document);
        assert_eq!(s.session.history().current, history + 2);
        s.history(false);
        assert_eq!(s.layer().unwrap().effects[0].params["octaves"], 6.0);
        s.history(false);
        assert_eq!(s.session.snapshot().document, baseline);
    }

    #[test]
    fn turbulence_controls_render_in_transform_and_pattern_sections() {
        let ctx = egui::Context::default();
        let mut effect = aetherflow_headless::effects::default_effect("turbulence_noise");
        let mut changed = false;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(440.0, 600.0),
                )),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    effect_parameters(ui, &mut effect, &mut changed);
                });
            },
        );
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        output.textures_delta.clear();
        let position = |label: &str| labels.iter().position(|value| value == label).unwrap();
        assert!(position("Transform") < position("Scale"));
        assert!(position("Scale") < position("Offset X"));
        assert!(position("Offset Y") < position("Rotation"));
        assert!(position("Rotation") < position("Pattern"));
        assert!(position("Pattern") < position("Evolution"));
        assert!(position("Evolution") < position("Phase"));
        assert!(position("Phase") < position("Octaves"));
    }

    #[test]
    fn voronoi_controls_render_in_transform_and_pattern_sections() {
        let ctx = egui::Context::default();
        let mut effect = aetherflow_headless::effects::default_effect("voronoi");
        let mut changed = false;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(440.0, 600.0),
                )),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    effect_parameters(ui, &mut effect, &mut changed);
                });
            },
        );
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        output.textures_delta.clear();
        let position = |label: &str| labels.iter().position(|value| value == label).unwrap();
        assert!(position("Transform") < position("Scale"));
        assert!(position("Scale") < position("Offset X"));
        assert!(position("Offset Y") < position("Rotation"));
        assert!(position("Rotation") < position("Pattern"));
        assert!(position("Pattern") < position("Evolution"));
        assert!(position("Evolution") < position("Phase"));
        assert!(position("Phase") < position("Jitter"));
        assert!(position("Jitter") < position("Seed"));
    }
}

#[cfg(test)]
mod small_effect_transport_polish_tests {
    use super::*;

    #[test]
    fn curves_effect_shows_amount_label_once_instead_of_repeating_its_name() {
        let ctx = egui::Context::default();
        let mut effect = aetherflow_headless::effects::default_effect("curves");
        let mut changed = false;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(440.0, 600.0),
                )),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    effect_parameters(ui, &mut effect, &mut changed);
                });
            },
        );
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        output.textures_delta.clear();
        assert!(labels.iter().any(|label| label == "Amount"));
        assert!(labels.len() > 1);
        assert!(!labels.iter().any(|label| label == "Curves"));
    }

    #[test]
    fn pausing_cached_ram_playback_clears_the_stale_playing_status() {
        let (tx, _) = std::sync::mpsc::sync_channel(1);
        let (_, rx) = std::sync::mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.playing = true;
        studio.cache_intent = preview::CacheIntent::RamPlayCached { first: 0, last: 95 };
        studio.status = "Playing cached RAM range 0–95".into();

        studio.toggle_cache_then_play();

        assert!(!studio.playing);
        assert_eq!(studio.cache_intent, preview::CacheIntent::Idle);
        assert_eq!(studio.status, "Playback paused");
    }
}

#[cfg(test)]
mod particle_precomp_picker_tests {
    use super::*;
    use aetherflow_headless::document::{ParticlePrecompFrameMode as Mode, ParticleSpriteSource};

    fn draw_picker(
        ctx: &egui::Context,
        effect: &mut aetherflow_headless::document::Effect,
        compositions: &[(String, String, i64)],
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        let active_id = "main";
        let mut changed = false;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480.0, 360.0),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    particle_sprite_source_picker(
                        ui,
                        effect,
                        &[],
                        compositions,
                        active_id,
                        &mut changed,
                    );
                });
            },
        );
        let labels = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.pos + text.galley.size() * 0.5,
                )),
                _ => None,
            })
            .collect();
        output.textures_delta.clear();
        labels
    }

    #[test]
    fn precomp_picker_selects_named_source_mode_saves_and_undoes() {
        let composition = (
            "sprite-comp".to_owned(),
            "Friendly Sprite Source".to_owned(),
            48,
        );
        let compositions = vec![composition.clone()];
        let ctx = egui::Context::default();
        let mut effect = aetherflow_headless::effects::default_effect("particles");
        effect.params.insert("particle_system_version".into(), 1.0);

        effect.sprite_source = Some(ParticleSpriteSource::Precomp {
            composition_id: composition.0.clone(),
            frame_mode: Mode::Fixed { frame: 0 },
            start_frame: None,
            end_frame_exclusive: None,
        });
        let labels = draw_picker(&ctx, &mut effect, &compositions, vec![]);
        assert!(labels
            .iter()
            .any(|(label, _)| label == "Friendly Sprite Source"));
        assert!(labels.iter().any(|(label, _)| label == "Fixed frame"));
        assert!(labels.iter().any(|(label, _)| label == "Start frame"));
        assert!(labels.iter().any(|(label, _)| label == "End frame"));
        assert!(matches!(
            &effect.sprite_source,
            Some(ParticleSpriteSource::Precomp {
                start_frame: None,
                end_frame_exclusive: None,
                ..
            })
        ));
        effect.sprite_source = Some(ParticleSpriteSource::Precomp {
            composition_id: composition.0.clone(),
            frame_mode: Mode::SequentialPerBirth,
            start_frame: Some(4),
            end_frame_exclusive: Some(9),
        });
        let switched_fixed_frame = particle_fixed_frame_for_range(&Mode::SequentialPerBirth, 4, 9);
        assert_eq!(switched_fixed_frame, 4);
        let switched_fixed = ParticleSpriteSource::Precomp {
            composition_id: composition.0.clone(),
            frame_mode: Mode::Fixed {
                frame: switched_fixed_frame,
            },
            start_frame: Some(4),
            end_frame_exclusive: Some(9),
        };
        let switched_fixed_json = serde_json::to_value(&switched_fixed).unwrap();
        let switched_fixed: ParticleSpriteSource =
            serde_json::from_value(switched_fixed_json).unwrap();
        assert!(matches!(
            switched_fixed,
            ParticleSpriteSource::Precomp {
                frame_mode: Mode::Fixed { frame: 4 },
                start_frame: Some(4),
                end_frame_exclusive: Some(9),
                ..
            }
        ));
        assert!(matches!(
            &effect.sprite_source,
            Some(ParticleSpriteSource::Precomp { composition_id, frame_mode: Mode::SequentialPerBirth, start_frame: Some(4), end_frame_exclusive: Some(9) })
                if composition_id == "sprite-comp"
        ));

        let saved = serde_json::to_value(&effect.sprite_source).unwrap();
        assert_eq!(saved["kind"], "precomp");
        assert_eq!(saved["compositionId"], "sprite-comp");
        let restored: Option<ParticleSpriteSource> = serde_json::from_value(saved).unwrap();
        assert_eq!(restored, effect.sprite_source);
        assert!(serde_json::from_value::<Mode>(serde_json::json!({
            "mode": "fixed",
            "frame": 2,
            "unexpected": true
        }))
        .is_err());

        let mut document = aetherflow_headless::editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let mut sprite_composition = document.composition().clone();
        sprite_composition.id = composition.0.clone();
        sprite_composition.name = composition.1.clone();
        for (index, layer) in sprite_composition.layers.iter_mut().enumerate() {
            layer.id = format!("sprite-layer-{index}");
            layer.effects.clear();
            layer.source = None;
        }
        sprite_composition.layer_order = sprite_composition
            .layers
            .iter()
            .map(|layer| layer.id.clone())
            .collect();
        document.compositions.push(sprite_composition);
        let mut initial_effect = effect.clone();
        initial_effect.sprite_source = None;
        document.composition_mut().layers[0]
            .effects
            .push(initial_effect);
        aetherflow_headless::editor::feature(&mut document, "particle-sprites.v1");
        aetherflow_headless::editor::feature(&mut document, "color-effects.v1");
        aetherflow_headless::editor::feature(&mut document, "image-effects.v1");
        aetherflow_headless::editor::feature(&mut document, "composition-instances.v1");
        let (tx, _) = std::sync::mpsc::sync_channel(1);
        let (_, rx) = std::sync::mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.session = aetherflow_headless::session::Session::new(document).unwrap();
        studio.selected = layer_id;
        let mut saved_document = studio.session.snapshot().document;
        saved_document.composition_mut().layers[0].effects[0].sprite_source =
            effect.sprite_source.clone();
        studio.replace_project(saved_document);
        assert!(
            studio.session.snapshot().document.composition().layers[0].effects[0]
                .sprite_source
                .is_some()
        );
        studio.history(false);
        assert!(
            studio.session.snapshot().document.composition().layers[0].effects[0]
                .sprite_source
                .is_none()
        );
    }
}

#[cfg(test)]
mod property_layout_regressions {
    use super::*;
    use aetherflow_headless::document::Time;

    #[test]
    fn ramp_points_colors_and_numeric_keys_share_the_transform_column() {
        use aetherflow_headless::effects;
        for width in [180., 460.] {
            let ctx = egui::Context::default();
            let mut ramp = effects::new_effect("gradient");
            let mut changed = false;
            let time = Time::new(0, 1).unwrap();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 560.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let mut lane = None;
                    let id = ui.id();
                    effect_parameters_at_time(
                        ui,
                        &mut ramp,
                        &mut changed,
                        id,
                        Some(time),
                        None,
                        None,
                        &mut lane,
                        [640., 360.],
                        None,
                    );
                    compact_transform_row_with_leading(
                        ui,
                        "Transform",
                        |ui| {
                            let response = icons::animation_controls(
                                ui,
                                icons::Icon::Keyframe,
                                "Set transform key",
                                Some([(false, "Previous key"), (true, "Next key")]),
                            );
                            record_transform_key(ui, &response[1]);
                        },
                        |_| {},
                    );
                },
            );
            output.textures_delta.clear();
            let rects = recorded_transform_key_rects(&ctx);
            assert_eq!(
                rects.len(),
                7,
                "two points, two colors, scatter, blend and transform"
            );
            assert!(
                rects
                    .iter()
                    .all(|rect| rect.center().x == rects[0].center().x),
                "keyframes should share the same x coordinate at width {width}: {rects:?}"
            );
            assert!(rects
                .windows(2)
                .all(|pair| pair[0].bottom() <= pair[1].top()));
        }
    }

    #[test]
    fn fit_visual_layer_to_comp_width_height_or_inside_and_undo() {
        for (mode, expected) in [("width", 6.4), ("height", 3.6), ("comp", 3.6)] {
            let (tx, _) = mpsc::sync_channel(1);
            let (_, rx) = mpsc::sync_channel(1);
            let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
            let mut doc = editor::blank();
            let comp = doc.composition_mut();
            comp.width = 640;
            comp.height = 360;
            let layer = &mut comp.layers[0];
            layer.size = [100., 100.];
            layer.source = None;
            layer.transform.anchor = [25., 25.];
            let id = layer.id.clone();
            editor::feature(&mut doc, "transform-2d.v1");
            studio.replace_project(doc);
            let before = studio.session.snapshot().document;
            studio.select_layer(&id);
            studio.fit_selected_layers(mode);
            let result = studio.session.snapshot().document;
            let layer = &result.composition().layers[0];
            assert_eq!(layer.transform.scale, [expected; 2]);
            assert_eq!(
                evaluate::world([50., 50.], layer.position, &layer.transform),
                [320., 180.]
            );
            studio.history(false);
            assert_eq!(studio.session.snapshot().document, before);
        }
    }

    #[test]
    fn transform_inspector_uses_one_value_column_for_each_row() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut document = editor::demo();
        document
            .required_features
            .push("transform-2d.v1".to_owned());
        let layer = document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == "solid-red")
            .unwrap();
        layer.tracks.clear();
        studio.session = aetherflow_headless::session::Session::new(document).unwrap();
        studio.selected = "solid-red".to_owned();
        studio.sync_fields();

        let context = egui::Context::default();
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(360.0, 220.0),
                )),
                ..Default::default()
            },
            |ui| {
                studio.transform_controls(ui);
            },
        );
        output.textures_delta.clear();
        let rects = context.data(|data| {
            data.get_temp::<Vec<Rect>>(egui::Id::new("compact_transform_field_rects"))
                .unwrap_or_default()
        });
        assert_eq!(
            rects.len(),
            8,
            "two anchor, position, and scale fields plus rotation and opacity"
        );
        let starts = [
            rects[0].left(),
            rects[2].left(),
            rects[4].left(),
            rects[6].left(),
            rects[7].left(),
        ];
        assert!(
            starts.iter().all(|start| (*start - starts[0]).abs() < 0.5),
            "all transform rows must share the value column, got {starts:?}"
        );
        let label_xs = ["Anchor Point", "Position", "Scale", "Rotation", "Opacity"].map(|label| {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos.x),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing transform label {label:?}"))
        });
        assert!(
            label_xs
                .iter()
                .all(|label_x| (*label_x - label_xs[0]).abs() < 0.5),
            "label text must stay left-aligned across the inspector: {label_xs:?}"
        );
    }

    #[test]
    fn narrow_transform_and_effect_rows_align_values_and_keep_key_clickable() {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let screen = egui::vec2(260.0, 100.0);
        let mut effect = aetherflow_headless::effects::default_effect("glow");
        let time = Time::new(1, 1).unwrap();
        let draw = |events: Vec<egui::Event>, effect: &mut _| {
            let mut transform_fields = Vec::new();
            let mut effect_value = Rect::NOTHING;
            let mut value_start = 0.0;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, screen)),
                    events,
                    ..Default::default()
                },
                |ui| {
                    value_start = icons::property_value_start(ui.available_width());
                    compact_transform_row_with_leading(
                        ui,
                        "Position",
                        |ui| {
                            ui.add_sized([14.0, 18.0], egui::Button::new(""));
                        },
                        |ui| {
                            let width = icons::property_field_width(ui.available_width(), 2);
                            for _ in 0..2 {
                                let mut axis_value = 0.0_f64;
                                let response = ui.add_sized(
                                    [width, PROPERTY_ROW_HEIGHT],
                                    egui::DragValue::new(&mut axis_value),
                                );
                                record_transform_field(ui, &response);
                                transform_fields.push(response.rect);
                            }
                        },
                    );
                    let mut changed = false;
                    let mut lane = None;
                    effect_value = effect_parameter_field_at_time_with_lane_scale(
                        ui,
                        effect,
                        &mut changed,
                        "threshold",
                        "Threshold",
                        0.0,
                        0.0,
                        1.0,
                        false,
                        Some(time),
                        None,
                        &mut lane,
                        1.0,
                    )
                    .rect;
                },
            );
            output.textures_delta.clear();
            (transform_fields, effect_value, value_start)
        };

        let (transform_fields, effect_value, value_start) = draw(Vec::new(), &mut effect);
        assert_eq!(transform_fields.len(), 2);
        assert!(
            (transform_fields[0].left() - value_start).abs() < 1.0
                && transform_fields
                    .iter()
                    .all(|rect| rect.right() <= screen.x + 0.5),
            "value start {value_start}, transform fields {transform_fields:?}"
        );
        assert!((effect_value.left() - value_start).abs() < 1.0);
        assert!(effect_value.right() <= screen.x + 0.5);
        let key_rects = ctx.data(|data| {
            data.get_temp::<Vec<Rect>>(egui::Id::new("compact_transform_key_rects"))
                .unwrap_or_default()
        });
        let key_rect = *key_rects.last().expect("effect key is recorded");
        assert!(key_rect.left() < value_start - PROPERTY_ROW_GAP);
        assert!(key_rect.right() < value_start);

        let pos = key_rect.center();
        draw(
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                },
            ],
            &mut effect,
        );
        draw(
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                },
            ],
            &mut effect,
        );
        assert!(effect.animation.contains_key("threshold"));
        assert_eq!(effect.animation["threshold"].keys.len(), 1);
    }
}
