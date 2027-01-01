use super::*;
use aetherflow_headless::document::{Mask, PathGeometryV1, PathStyleV1, ProjectItem, Shape};
fn linear_rgba_to_srgba(color: [f64; 4]) -> Color32 {
    let encode = |value: f64| {
        let value = value.clamp(0., 1.);
        let encoded = if value <= 0.0031308 {
            value * 12.92
        } else {
            1.055 * value.powf(1. / 2.4) - 0.055
        };
        (encoded * 255. + 0.5) as u8
    };
    Color32::from_rgba_unmultiplied(
        encode(color[0]),
        encode(color[1]),
        encode(color[2]),
        (color[3].clamp(0., 1.) * 255. + 0.5) as u8,
    )
}
#[derive(Default)]
pub struct State {
    pub points: Vec<[f64; 2]>,
    pub target: Option<(String, Option<usize>)>,
    pub drawing: bool,
    pub drag: Option<(usize, bool)>,
    pub selected: Option<usize>,
    pub session: u64,
    pub revision: u64,
    pub mask_target_id: Option<String>,
    pub mask_sample_time: Option<aetherflow_headless::document::Time>,
    pub vertices: std::collections::BTreeSet<usize>,
    pub point_drag: Option<point_editor::Drag>,
    pub marquee: Option<(egui::Pos2, egui::Pos2, bool)>,
    pub event_frame: Option<u64>,
    pub draft_redo: Vec<Vec<[f64; 2]>>,
    /// The known mask-stack revision through which a selected mask index was
    /// remapped. Any later unknown revision invalidates that index witness.
    pub mask_reorder_guard: Option<(String, u64, u64)>,
    /// After a reorder is undone/redone, don't auto-select a different mask at
    /// the stale numeric index; wait for an explicit Edit path action.
    pub mask_target_suppressed: Option<(String, u64)>,
    pub safe: bool,
    pub thirds: bool,
    /// When enabled, Pen creates a reusable path source instead of a mask on
    /// the selected layer.
    pub new_shape: bool,
    /// Dedicated Shape item rather than the legacy solid-backed Trim Path.
    pub new_shape_dedicated: bool,
}
impl Studio {
    fn set_trim_path_closed(&mut self, layer_id: &str, closed: bool) {
        if self.pen.drawing
            || self.pen.point_drag.is_some()
            || self.pen.marquee.is_some()
            || self.pen.drag.is_some()
        {
            self.status = "Finish the active path gesture before changing path closure".into();
            return;
        }
        if !self.flush_fields() {
            return;
        }
        let snapshot = self.session.snapshot();
        let point_editor_active = matches!(
            self.alpha.tool,
            alpha::Tool::Pen | alpha::Tool::Points | alpha::Tool::Tangent
        );
        let active_target = point_editor_active
            .then(|| self.pen.target.clone())
            .flatten();
        let selection = (self.pen.selected, self.pen.vertices.clone());
        if let Some((target_id, mask)) = active_target.as_ref() {
            if target_id != layer_id || mask.is_some() {
                self.status = "Path closure edit cancelled because the point target changed".into();
                return;
            }
            let current_geometry = snapshot
                .document
                .composition()
                .layers
                .iter()
                .find(|candidate| candidate.id == layer_id)
                .and_then(|target| target.source.as_ref())
                .and_then(|source| {
                    snapshot
                        .document
                        .assets
                        .iter()
                        .find(|item| &item.id == source)
                })
                .and_then(|item| item.path_geometry.as_ref());
            if self.pen.session != snapshot.session_id
                || self.pen.revision != self.session.revision()
                || current_geometry.is_none_or(|geometry| geometry.points != self.pen.points)
            {
                self.status = "Path closure edit cancelled because the document changed".into();
                return;
            }
        }
        match set_trim_path_closed(&snapshot.document, layer_id, closed) {
            Ok(document) if document != snapshot.document => {
                let revision_before_replace = self.session.revision();
                self.replace_project(document);
                if self.session.revision() == revision_before_replace {
                    return;
                }
                if active_target.is_some() {
                    if let Some(layer) = self
                        .session
                        .snapshot()
                        .document
                        .composition()
                        .layers
                        .iter()
                        .find(|candidate| candidate.id == layer_id)
                        .cloned()
                    {
                        self.edit_pen_path(&layer, None);
                        self.pen.selected = selection.0;
                        self.pen.vertices = selection.1;
                    }
                }
            }
            Ok(_) => {}
            Err(error) => self.status = error,
        }
    }

    fn edit_path_style(&mut self, layer_id: &str, edit: impl FnOnce(&mut PathStyleV1)) {
        let mut document = self.session.snapshot().document;
        let Some(style) = document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .and_then(|layer| layer.path_style.as_mut())
        else {
            return;
        };
        let before = style.clone();
        edit(style);
        if *style == before {
            return;
        }
        if let Err(error) = aetherflow_headless::shape_contents::isolate_layer_source(&mut document,layer_id,false).and_then(|_|document.validate()) {
            self.status = error.to_string();
            return;
        }
        self.replace_project(document);
    }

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
        if self.pen.drawing {
            return;
        }
        let layer = self.layer();
        if let (Some((target_layer, Some(_))), Some(sampled_time), Some(mask_id)) = (
            self.pen.target.as_ref(),
            self.pen.mask_sample_time,
            self.pen.mask_target_id.as_ref(),
        ) {
            let current_time = self.time();
            if sampled_time.compare(current_time).is_ne() {
                if let Some(target) = layer.as_ref().filter(|layer| &layer.id == target_layer) {
                    let target_index = target
                        .masks
                        .iter()
                        .position(|mask| mask.id.as_deref() == Some(mask_id));
                    if let Some(target_index) = target_index {
                        let old_sample = aetherflow_headless::mask_animation::evaluated_masks(
                            target,
                            sampled_time,
                        )
                        .ok()
                        .and_then(|masks| {
                            masks
                                .get(target_index)
                                .and_then(|mask| shape_editor_points(&mask.shape))
                        });
                        if old_sample.as_deref() == Some(self.pen.points.as_slice()) {
                            if let Ok(masks) = aetherflow_headless::mask_animation::evaluated_masks(
                                target,
                                current_time,
                            ) {
                                if let Some(points) = masks
                                    .get(target_index)
                                    .and_then(|mask| shape_editor_points(&mask.shape))
                                {
                                    self.pen.points = points;
                                    self.pen.mask_sample_time = Some(current_time);
                                    self.pen.vertices.clear();
                                    self.pen.vertices.insert(0);
                                    self.pen.selected = Some(0);
                                }
                            }
                        } else {
                            self.status = "Mask path draft is dirty; commit is blocked until the playhead returns to its sampled time".into();
                        }
                    }
                }
            }
        }
        let current_session = self.session.snapshot().session_id;
        let current_revision = self.session.revision();
        if self
            .pen
            .mask_target_suppressed
            .as_ref()
            .is_some_and(|(_, session)| *session != current_session)
        {
            self.pen.mask_target_suppressed = None;
        }
        if let Some((guard_layer, guard_session, guard_revision)) =
            self.pen.mask_reorder_guard.clone()
        {
            if guard_session != current_session {
                self.pen.mask_reorder_guard = None;
                self.pen.mask_target_suppressed = Some((guard_layer.clone(), current_session));
                let target_is_guarded = self
                    .pen
                    .target
                    .as_ref()
                    .is_some_and(|(id, mask)| id == &guard_layer && mask.is_some());
                let selected_guard_layer =
                    layer.as_ref().is_some_and(|layer| layer.id == guard_layer);
                if target_is_guarded || (selected_guard_layer && self.pen.target.is_some()) {
                    self.pen.target = None;
                    self.pen.points.clear();
                    self.pen.selected = None;
                    self.pen.vertices.clear();
                    self.pen.point_drag = None;
                    self.pen.marquee = None;
                    self.pen.drag = None;
                }
                if selected_guard_layer {
                    self.pen.session = current_session;
                    self.pen.revision = current_revision;
                    return;
                }
            } else if current_revision != guard_revision {
                let target_is_guarded = self
                    .pen
                    .target
                    .as_ref()
                    .is_some_and(|(id, mask)| id == &guard_layer && mask.is_some());
                let selected_guard_layer =
                    layer.as_ref().is_some_and(|layer| layer.id == guard_layer);
                if target_is_guarded || (selected_guard_layer && self.pen.target.is_some()) {
                    self.pen.target = None;
                    self.pen.points.clear();
                    self.pen.selected = None;
                    self.pen.vertices.clear();
                    self.pen.point_drag = None;
                    self.pen.marquee = None;
                    self.pen.drag = None;
                }
                self.pen.mask_reorder_guard = None;
                self.pen.mask_target_suppressed = Some((guard_layer.clone(), guard_session));
                if selected_guard_layer {
                    self.pen.session = current_session;
                    self.pen.revision = current_revision;
                    return;
                }
            }
        }
        if let Some((suppressed_layer, suppressed_session)) =
            self.pen.mask_target_suppressed.as_ref()
        {
            if *suppressed_session == current_session
                && layer
                    .as_ref()
                    .is_some_and(|layer| &layer.id == suppressed_layer)
            {
                if self
                    .pen
                    .target
                    .as_ref()
                    .is_some_and(|(id, mask)| id == suppressed_layer && mask.is_some())
                {
                    self.pen.target = None;
                    self.pen.points.clear();
                    self.pen.selected = None;
                    self.pen.vertices.clear();
                    self.pen.point_drag = None;
                    self.pen.marquee = None;
                    self.pen.drag = None;
                }
                self.pen.session = current_session;
                self.pen.revision = current_revision;
                return;
            }
        }
        if !matches!(
            self.alpha.tool,
            alpha::Tool::Pen | alpha::Tool::Points | alpha::Tool::Tangent
        ) {
            return;
        }
        let needs_reload =
            self.pen.revision != self.session.revision()
                || self.pen.session != current_session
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
            } else if layer.path_style.is_some()
                || layer.shape.as_ref().is_some_and(|s| {
                    s.kind == "bezier" || (self.alpha.tool == alpha::Tool::Points && shape_editor_points(s).is_some())
                })
            {
                self.edit_pen_path(&layer, None);
            } else if let Some(index) = layer.masks.iter().position(|m| m.shape.kind == "bezier") {
                self.edit_pen_path(&layer, Some(index));
            }
        }
    }

    pub(super) fn select_pen_path(&mut self, layer: &Layer, mask: Option<usize>) -> bool {
        if self.pen.drawing
            || self.pen.point_drag.is_some()
            || self.pen.drag.is_some()
            || self.pen.marquee.is_some()
        {
            self.status = "Finish the current path gesture before selecting another path".into();
            return false;
        }
        let requested_target = (layer.id.clone(), mask);
        if self.pen.target.as_ref() == Some(&requested_target)
            && self.pen.session == self.session.snapshot().session_id
            && self.pen.revision == self.session.revision()
            && matches!(self.alpha.tool, alpha::Tool::Points | alpha::Tool::Tangent)
        {
            // Re-selecting the active row must preserve point selection and drafts.
            return true;
        }
        if let Some((active_layer, active_mask)) = self.pen.target.as_ref() {
            if matches!(
                self.alpha.tool,
                alpha::Tool::Pen | alpha::Tool::Points | alpha::Tool::Tangent
            ) {
                let snapshot = self.session.snapshot();
                let current_layer = snapshot
                    .document
                    .composition()
                    .layers
                    .iter()
                    .find(|candidate| &candidate.id == active_layer);
                let source_points = current_layer.and_then(|current| {
                    if let Some(index) = active_mask {
                        let target_index = self
                            .pen
                            .mask_target_id
                            .as_deref()
                            .and_then(|id| {
                                current
                                    .masks
                                    .iter()
                                    .position(|mask| mask.id.as_deref() == Some(id))
                            })
                            .unwrap_or(*index);
                        aetherflow_headless::mask_animation::evaluated_masks(
                            current,
                            self.pen.mask_sample_time.unwrap_or_else(|| self.time()),
                        )
                        .ok()
                        .and_then(|masks| {
                            masks
                                .get(target_index)
                                .and_then(|mask| shape_editor_points(&mask.shape))
                        })
                    } else if current.path_style.is_some() {
                        current
                            .source
                            .as_ref()
                            .and_then(|id| {
                                snapshot
                                    .document
                                    .assets
                                    .iter()
                                    .find(|asset| &asset.id == id)
                            })
                            .and_then(|item| item.path_geometry.as_ref())
                            .map(|geometry| geometry.points.clone())
                    } else {
                        current.shape.as_ref().and_then(shape_editor_points)
                    }
                });
                if self.pen.session != snapshot.session_id
                    || self.pen.revision != self.session.revision()
                    || source_points.as_deref() != Some(self.pen.points.as_slice())
                {
                    self.status =
                        "Finish or discard the current path edit before selecting another path"
                            .into();
                    return false;
                }
            }
        }
        self.edit_pen_path(layer, mask);
        self.pen.target.as_ref() == Some(&requested_target)
    }

    pub(super) fn edit_pen_path(&mut self, layer: &Layer, mask: Option<usize>) {
        self.pen.mask_target_suppressed = None;
        let current_session = self.session.snapshot().session_id;
        let current_revision = self.session.revision();
        if self
            .pen
            .mask_reorder_guard
            .as_ref()
            .is_some_and(|(_, session, revision)| {
                *session != current_session || *revision != current_revision
            })
        {
            self.pen.mask_reorder_guard = None;
        }
        if mask.is_none() {
            self.pen.mask_reorder_guard = None;
        }
        let path_doc = self.session.snapshot().document;
        let path_geometry = if mask.is_none() && layer.path_style.is_some() {
            layer
                .source
                .as_ref()
                .and_then(|id| path_doc.assets.iter().find(|a| &a.id == id))
                .and_then(|item| item.path_geometry.clone())
        } else {
            None
        };
        let evaluated_masks = if mask.is_some() {
            aetherflow_headless::mask_animation::evaluated_masks(layer, self.time()).ok()
        } else {
            None
        };
        let shape = mask
            .and_then(|i| {
                evaluated_masks
                    .as_ref()
                    .and_then(|masks| masks.get(i))
                    .map(|m| &m.shape)
            })
            .or(layer.shape.as_ref());
        let converted = shape.and_then(shape_editor_points);
        let points = path_geometry
            .as_ref()
            .map(|path| path.points.as_slice())
            .or(converted.as_deref());
        if let Some(points) = points {
            self.pen.points = points.to_vec();
            self.pen.target = Some((layer.id.clone(), mask));
            self.pen.drawing = false;
            self.pen.selected = Some(0);
            self.pen.session = self.session.snapshot().session_id;
            self.pen.revision = self.session.revision();
            self.pen.mask_target_id =
                mask.and_then(|index| layer.masks.get(index).and_then(|mask| mask.id.clone()));
            self.pen.mask_sample_time = mask.map(|_| self.time());
            if !matches!(self.alpha.tool, alpha::Tool::Points | alpha::Tool::Tangent) {
                self.alpha.tool = alpha::Tool::Points;
            }
            self.pen.vertices.clear();
            self.pen.vertices.insert(0);
        }
    }
    pub(super) fn mask_path_animation_active(&self) -> bool {
        let Some((layer_id, Some(index))) = self.pen.target.as_ref() else {
            return false;
        };
        let snapshot = self.session.snapshot();
        let Some(layer) = snapshot
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| &layer.id == layer_id)
        else {
            return false;
        };
        let Some(mask) = layer.masks.get(*index) else {
            return false;
        };
        mask.id.as_deref().is_some_and(|id| {
            layer.tracks.iter().any(|track| {
                track.property == aetherflow_headless::mask_animation::property(id, "path")
            })
        })
    }

    fn remove_mask_path_animation(&mut self, layer_id: &str, index: usize) {
        if !self.mask_edit_guard("remove path animation") || !self.flush_fields() {
            return;
        }
        let snapshot = self.session.snapshot();
        let Some(layer) = snapshot
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
        else {
            return;
        };
        let Some(mask) = layer.masks.get(index) else {
            return;
        };
        let Some(mask_id) = mask.id.as_deref() else {
            self.status = "Mask identity is missing".into();
            return;
        };
        let property = aetherflow_headless::mask_animation::property(mask_id, "path");
        if !layer.tracks.iter().any(|track| track.property == property) {
            return;
        }
        let Ok(evaluated) =
            aetherflow_headless::mask_animation::evaluated_masks(layer, self.time())
        else {
            return;
        };
        let Some(sampled_shape) = evaluated.get(index).map(|mask| mask.shape.clone()) else {
            return;
        };
        let mut next = snapshot.document;
        let layer = next
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        layer.masks[index].shape = sampled_shape;
        layer.tracks.retain(|track| track.property != property);
        if let Err(error) = next.validate() {
            self.status = error.to_string();
            return;
        }
        self.replace_project(next);
        if let Some(layer) = self.layer() {
            self.edit_pen_path(&layer, Some(index));
        }
    }
    pub(super) fn commit_pen(&mut self) -> bool {
        self.commit_pen_kind(true)
    }
    fn commit_pen_kind(&mut self, closed: bool) -> bool {
        if self.pen.points.len() < 6 {
            self.status = "A closed path needs at least two points".into();
            return false;
        }
        if !self.flush_fields() {
            return false;
        }
        if self.pen.session != self.session.snapshot().session_id
            || self.pen.revision != self.session.revision()
        {
            self.status = "Path edit cancelled because the document changed".into();
            self.pen.points.clear();
            return false;
        }
        let active_mask_target = self.pen.target.clone();
        if let Some((layer_id, Some(index))) = active_mask_target.as_ref() {
            let snapshot = self.session.snapshot();
            let Some(layer) = snapshot
                .document
                .composition()
                .layers
                .iter()
                .find(|layer| &layer.id == layer_id)
            else {
                self.status = "Mask path edit cancelled because its layer is missing".into();
                return false;
            };
            let Some(mask) = layer.masks.get(*index) else {
                self.status = "Mask path edit cancelled because its target is missing".into();
                return false;
            };
            if mask.id != self.pen.mask_target_id {
                self.status = "Mask path edit cancelled because its identity changed".into();
                return false;
            }
            let animated = mask.id.as_deref().is_some_and(|id| {
                layer.tracks.iter().any(|track| {
                    track.property == aetherflow_headless::mask_animation::property(id, "path")
                })
            });
            if animated
                && self
                    .pen
                    .mask_sample_time
                    .is_none_or(|time| time.compare(self.time()).is_ne())
            {
                self.status =
                    "Mask path edit cancelled because the playhead changed since sampling".into();
                return false;
            }
            if animated {
                let property = aetherflow_headless::mask_animation::property(
                    mask.id.as_deref().unwrap(),
                    "path",
                );
                let value = match aetherflow_headless::mask_animation::path_value(&Shape {
                    kind: "bezier".into(),
                    points: self.pen.points.clone(),
                }) {
                    Ok(value) => value,
                    Err(error) => {
                        self.status = error.to_string();
                        return false;
                    }
                };
                let command = editor::property(layer, &property, value, self.time(), false);
                let before = self.session.revision();
                self.apply(vec![command]);
                if self.session.revision() == before {
                    return false;
                }
                let selection = self.pen.vertices.clone();
                let active = self.pen.selected;
                let tool = self.alpha.tool;
                if let Some(layer) = self.layer() {
                    self.edit_pen_path(&layer, Some(*index));
                    self.pen.vertices = selection;
                    self.pen.selected = active;
                    self.alpha.tool = tool;
                }
                return true;
            }
        }
        match commit_path_stroke_with_kind(
            &self.session.snapshot().document,
            &self.pen.points,
            self.pen.target.clone(),
            closed,
            self.pen.new_shape,
            self.pen.new_shape_dedicated,
        ) {
            Ok((doc, target)) => {
                let selected = self.pen.vertices.clone();
                let active = self.pen.selected;
                let tool = self.alpha.tool;
                // Capture after field flushing and the stale-revision guard.
                // This distinguishes a failed path replacement from any
                // unrelated revision that flush_fields may have committed.
                let revision_before_replace = self.session.revision();
                self.replace_project(doc);
                if self.session.revision() == revision_before_replace {
                    return false;
                }
                if target.1.is_some()
                    && self.pen.mask_reorder_guard.as_ref().is_some_and(
                        |(guard_layer, guard_session, _)| {
                            guard_layer == &target.0
                                && *guard_session == self.session.snapshot().session_id
                        },
                    )
                {
                    if let Some((layer, session, _)) = self.pen.mask_reorder_guard.clone() {
                        self.pen.mask_reorder_guard =
                            Some((layer, session, self.session.revision()));
                    }
                }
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
                true
            }
            Err(e) => {
                self.status = e;
                false
            }
        }
    }
    pub(super) fn convert_path(&mut self, layer: &Layer, mask: Option<usize>) {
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
    fn convert_trim_path(&mut self, layer: &Layer) {
        let Some(shape) = layer.shape.as_ref().filter(|shape| shape.kind == "bezier") else {
            return;
        };
        let points = aetherflow_headless::bezier::from_shape(shape).points;
        match commit_path_stroke(
            &self.session.snapshot().document,
            &points,
            Some((layer.id.clone(), None)),
            true,
            true,
        ) {
            Ok((document, target)) => {
                self.replace_project(document);
                self.select_layer(&target.0);
                let layer = self.layer().unwrap();
                self.edit_pen_path(&layer, target.1);
            }
            Err(error) => self.status = error,
        }
    }
    /// Edit the shared source stack, not an instance's Layer.modifiers. The
    /// same item can be rendered by timeline instances and Object/Item Inputs.
    pub(super) fn shape_contents_controls(&mut self, ui: &mut egui::Ui, source: &str) {
        self.shape_contents_scoped(ui,source,None);
    }
    pub(super) fn shape_contents_instance_controls(&mut self,ui:&mut egui::Ui,source:&str,layer:&str){
        self.shape_contents_scoped(ui,source,Some(layer));
    }
    fn shape_contents_scoped(&mut self, ui: &mut egui::Ui, source: &str, layer_id:Option<&str>) {
        use aetherflow_headless::shape_contents::{self as contents, Operator};
        let snapshot = self.session.snapshot();
        let Some(asset) = snapshot.document.assets.iter().find(|item| item.id == source && item.kind == "shape") else {return;};
        let Some(base) = asset.path_geometry.as_ref() else { return };
        let instance=layer_id.and_then(|id|snapshot.document.composition().layers.iter().find(|l|l.id==id&&l.source.as_deref()==Some(source)));
        if layer_id.is_some()&&instance.is_none(){return;}
        let local=instance.and_then(|l|l.path_style.as_ref()).and_then(|s|s.instance_geometry_modifiers.as_ref());
        let mut geometry=base.clone();
        if let Some(stack)=local {geometry.geometry_modifiers=stack.clone();}
        let original = geometry.clone();
        let original_local=local.cloned();
        let mut reveal_key=None;
        let time=self.time();
        let center = contents::evaluated_bounds_at(&geometry,0.,time).ok().flatten().map(|(a,b)|[(a[0]+b[0])*0.5,(a[1]+b[1])*0.5]).unwrap_or_else(||asset.size.map(|v|v*0.5));
        let mut seek=None;let mut failure=None;
        let draft_busy = self.pen.drawing || self.pen.drag.is_some() || self.pen.point_drag.is_some() || self.pen.marquee.is_some();
        egui::CollapsingHeader::new("Shape Contents")
            .id_salt((source, layer_id, "geometry-modifiers"))
            .default_open(true)
            .show(ui, |ui| {
                if layer_id.is_some(){
                    ui.small("Geometry modifiers · this Shape layer");
                }else{ui.small("Project item modifiers · edits the referenced source asset");}
                ui.small("Keys use composition time.");
                ui.add_enabled_ui(!draft_busy, |ui| {
                    let mut add = None;
                    ui.add_enabled_ui(geometry.geometry_modifiers.len() < contents::MAX_MODIFIERS, |ui| {
                        ui.menu_button("+ Add Modifier", |ui| {
                            if ui.button("Geometry Transform").clicked() {
                                add = Some(Operator::transform(center));
                                ui.close();
                            }
                            if ui.button("Trim Path").clicked() {
                                add = Some(Operator::trim());
                                ui.close();
                            }
                        });
                    });
                    if let Some(operator) = add {
                        contents::append_modifier(&mut geometry, operator);
                    }
                    let len = geometry.geometry_modifiers.len();
                    if len == 0 {
                        ui.small("Add non-destructive geometry modifiers.");
                    } else {
                        ui.small("Evaluated top to bottom, before fill and stroke.");
                    }
                    let mut move_or_remove = None;
                    for (index, modifier) in geometry.geometry_modifiers.iter_mut().enumerate() {
                        let modifier_id=modifier.id.clone();
                        ui.push_id(modifier_id, |ui| {
                            egui::CollapsingHeader::new(modifier.operator.label())
                                .id_salt("modifier")
                                .default_open(true)
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.checkbox(&mut modifier.enabled, "Enabled");
                                        if ui.add_enabled(index > 0, egui::Button::new("Up")).on_hover_text("Move up").clicked() {
                                            move_or_remove = Some((index, Some(index - 1)));
                                        }
                                        if ui.add_enabled(index + 1 < len, egui::Button::new("Down")).on_hover_text("Move down").clicked() {
                                            move_or_remove = Some((index, Some(index + 1)));
                                        }
                                        if ui.small_button("Remove").clicked() {
                                            move_or_remove = Some((index, None));
                                        }
                                    });
                                    let properties=modifier.operator.parameters();
                                    for &(label,property,min,max,suffix) in properties {
                                        let mut value=match modifier.scalar_at(property,time){Ok(v)=>v,Err(e)=>{failure=Some(e.to_string());continue}};
                                        let track=modifier.track(property);
                                        let active=track.is_some_and(|t|t.keys.iter().any(|k|k.time.compare(time).is_eq()));
                                        let prev=track.and_then(|t|t.keys.iter().rev().find(|k|k.time.compare(time).is_lt()).map(|k|k.time));
                                        let next=track.and_then(|t|t.keys.iter().find(|k|k.time.compare(time).is_gt()).map(|k|k.time));
                                        let mut edit=false;let mut toggle=false;
                                        icons::property_row(ui,label,|ui|{
                                            ui.horizontal(|ui|{
                                                if ui.add_enabled(prev.is_some(),egui::Button::new("‹").small()).on_hover_text(format!("Previous {label} key")).clicked(){seek=prev;}
                                                let response=ui.small_button(if active{"◆"}else{"◇"}).on_hover_text(format!("Toggle {label} keyframe"));
                                                response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,format!("Keyframe {label}")));
                                                toggle=response.clicked();
                                                if ui.add_enabled(next.is_some(),egui::Button::new("›").small()).on_hover_text(format!("Next {label} key")).clicked(){seek=next;}
                                                edit=ui.add(icons::Number::new(&mut value).range(min..=max).suffix(suffix)).changed();
                                            });
                                        });
                                        if toggle{if let Err(e)=modifier.toggle_key(property,time){failure=Some(e.to_string());}
                                            else if !active{reveal_key=Some((modifier.id.clone(),property.to_owned(),time));}
                                            else{self.authoring.shape_key=None;self.authoring.reveal_shape_key=false;}}
                                        if edit{let was_animated=modifier.track(property).is_some();if let Err(e)=modifier.edit_scalar(property,time,value,false){failure=Some(e.to_string());}
                                            else if was_animated&&!active{reveal_key=Some((modifier.id.clone(),property.to_owned(),time));}}
                                    }
                                });
                        });
                    }
                    if let Some((index, target)) = move_or_remove {
                        if let Some(target) = target {
                            geometry.geometry_modifiers.swap(index, target);
                        } else {
                            geometry.geometry_modifiers.remove(index);
                        }
                    }
                });
                if draft_busy {
                    ui.small("Finish the active path gesture first.");
                }
            });
        if let Some(message)=failure{self.status=message;return;}
        if let Some(target)=seek{self.playing=false;self.frame=(target.seconds()*snapshot.document.composition().fps.seconds()).round().clamp(0.,(evaluate::frame_count(snapshot.document.composition()).unwrap_or(1)-1).max(0) as f64) as i64;}
        if geometry != original {
            if !self.flush_fields() {return;}
            let mut doc=self.session.snapshot().document;
            let Some(current)=doc.assets.iter().find(|a|a.id==source&&a.kind=="shape").and_then(|a|a.path_geometry.as_ref()) else{return;};
            if let Some(id)=layer_id {
                let Some(layer)=doc.composition().layers.iter().find(|l|l.id==id&&l.source.as_deref()==Some(source)) else{return;};
                let current_local=layer.path_style.as_ref().and_then(|s|s.instance_geometry_modifiers.as_ref());
                if current!=base||current_local!=original_local.as_ref(){self.status="Shape source or instance changed; retry edit".into();return;}
                if let Err(e)=contents::set_layer_stack(&mut doc,id,geometry.geometry_modifiers.clone()){self.status=e.to_string();return;}
            }else{
                if current!=&original {self.status="Shape source changed; retry modifier edit".into();return;}
                let animated=geometry.geometry_modifiers.iter().any(|m|!m.tracks.is_empty());
                *doc.assets.iter_mut().find(|a|a.id==source).unwrap().path_geometry.as_mut().unwrap()=geometry;
                if animated{editor::feature(&mut doc,contents::ANIMATION_FEATURE);}
            }
            if let Err(e)=doc.validate(){self.status=e.to_string();return;}
            self.replace_project(doc);
            if let Some(id)=layer_id {
                if let Some((modifier,property,time))=reveal_key{self.reveal_shape_modifier_key(id,&modifier,&property,time);}
            }else if let Some((modifier,property,time))=reveal_key{
                // Explicit source edits update inheriting instances only.
                let snapshot=self.session.snapshot();
                if let Some(id)=snapshot.document.composition().layers.iter().find(|l|l.id==self.selected&&l.source.as_deref()==Some(source)
                    &&l.path_style.as_ref().is_some_and(|s|s.instance_geometry_modifiers.is_none())).map(|l|l.id.clone()){
                    self.reveal_shape_modifier_key(&id,&modifier,&property,time);
                }
            }
        }
    }

    fn shape_contents_for_layer(&mut self, ui: &mut egui::Ui, layer: &Layer,include_modifiers:bool) {
        let doc = self.session.snapshot().document;
        let Some(source) = layer.source.as_ref().and_then(|id| {
            doc.assets.iter().find(|item| &item.id == id && item.path_geometry.is_some())
        }) else { return };
        if source.kind == "shape" {
            if include_modifiers {
                self.shape_contents_instance_controls(ui,&source.id,&layer.id);
                if ui.small_button("Edit Path").on_hover_text("Edit the original contour while the rendered modifiers remain applied").clicked(){
                    self.select_layer(&layer.id);
                    if let Some(current)=self.layer(){self.edit_pen_path(&current,None);}
                }
            }
            self.shape_layer_fill_color(ui,layer,source.color_linear);
            self.shape_layer_fill_enabled(ui,layer);
        } else if !layer.scene_3d && !self.pen.drawing
            && ui.button("Convert to Shape Item").on_hover_text("Create a dedicated editable Shape item with an ordered geometry modifier stack; keep the legacy source").clicked()
        {
            if !self.flush_fields() {
                return;
            }
            match aetherflow_headless::shape_contents::promote_layer(
                &self.session.snapshot().document,
                &layer.id,
            ) {
                Ok(next) => self.replace_project(next),
                Err(error) => self.status = error.to_string(),
            }
        }
    }

    /// The same native path controls are used by the inspector and Timeline.
    pub(super) fn shape_stroke_and_trim_controls(&mut self, ui: &mut egui::Ui, layer: &Layer) {
        self.shape_stroke_and_trim_controls_scoped(ui,layer,true);
    }
    pub(super) fn shape_stroke_and_trim_controls_without_contents(&mut self,ui:&mut egui::Ui,layer:&Layer){
        self.shape_stroke_and_trim_controls_scoped(ui,layer,false);
    }
    fn shape_stroke_and_trim_controls_scoped(&mut self, ui:&mut egui::Ui,layer:&Layer,include_modifiers:bool){
        if let Some(style) = layer.path_style.clone() {
            self.shape_contents_for_layer(ui, layer,include_modifiers);
            egui::CollapsingHeader::new("Stroke")
                .id_salt((&layer.id, "path-stroke"))
                .default_open(true)
                .show(ui, |ui| self.stroke_controls_body(ui,layer,&style));
            egui::CollapsingHeader::new("Stroke Trim / Taper")
                .id_salt((&layer.id, "path-trim-taper"))
                .default_open(true)
                .show(ui, |ui| self.trim_taper_controls_body(ui,layer,&style));
        }
    }
    fn shape_layer_fill_color(&mut self,ui:&mut egui::Ui,layer:&Layer,color:[f64;4]){
        let mut fill_color=color.map(|value|value as f32);
        let changed=icons::property_row(ui,"Fill Color",|ui|ui.color_edit_button_rgba_unmultiplied(&mut fill_color).changed());
        if changed&&self.flush_fields(){
            let current=self.session.snapshot().document;
            match aetherflow_headless::shape_contents::layer_fill(&current,&layer.id,fill_color.map(f64::from)){
                Ok(next)=>self.replace_project(next),Err(error)=>self.status=error.to_string(),
            }
        }
    }
    fn shape_layer_fill_enabled(&mut self,ui:&mut egui::Ui,layer:&Layer){
        if let Some(style)=&layer.path_style{
            let mut fill=style.fill_enabled;
            if ui.checkbox(&mut fill,"Fill enabled").changed()&&self.flush_fields(){
                self.edit_path_style(&layer.id,|style|style.fill_enabled=fill);
            }
        }
    }
    /// Instance fill retains the existing copy-on-write native edit.
    /// Basic Appearance orders it before the shared source dimensions.
    pub(super) fn shape_basic_fill_color(&mut self,ui:&mut egui::Ui,layer:&Layer){
        let color=layer.source.as_deref().and_then(|id|self.session.document().assets.iter().find(|item|item.id==id&&item.kind=="shape"&&item.path_geometry.is_some())).map(|item|item.color_linear);
        if let Some(color)=color{self.shape_layer_fill_color(ui,layer,color);}
    }
    /// Remaining path appearance follows basic color and dimensions. Source
    /// geometry stacks and instance trim/taper remain in Modifiers.
    pub(super) fn shape_basic_remaining_appearance(&mut self,ui:&mut egui::Ui,layer:&Layer){
        if let Some(style)=layer.path_style.clone(){
            let dedicated=layer.source.as_deref().is_some_and(|id|self.session.document().assets.iter().any(|item|item.id==id&&item.kind=="shape"&&item.path_geometry.is_some()));
            if dedicated{self.shape_layer_fill_enabled(ui,layer);}
            else{self.shape_contents_for_layer(ui,layer,false);}
            ui.strong("Stroke");
            self.stroke_controls_body(ui,layer,&style);
        }
    }
    /// Keep per-instance Shape Contents and animated Trim/Taper distinct from
    /// shared-source geometry and the generic layer modifier stack.
    pub(super) fn shape_advanced_modifier_controls(&mut self,ui:&mut egui::Ui,layer:&Layer){
        let doc=self.session.snapshot().document;
        if let Some(source)=layer.source.as_ref().and_then(|id|doc.assets.iter().find(|item| &item.id==id && item.kind=="shape" && item.path_geometry.is_some())){
            self.shape_contents_instance_controls(ui,&source.id,&layer.id);
        }
        if let Some(style)=layer.path_style.clone(){
            egui::CollapsingHeader::new("Stroke Trim / Taper")
                .id_salt((&layer.id,"properties-path-trim-taper"))
                .default_open(true)
                .show(ui,|ui|self.trim_taper_controls_body(ui,layer,&style));
        }
    }
    fn stroke_controls_body(&mut self,ui:&mut egui::Ui,layer:&Layer,style:&aetherflow_headless::document::PathStyleV1){
        let geometry = {
            let document = self.session.snapshot().document;
            layer.source.as_ref().and_then(|source| {
                document
                    .assets
                    .iter()
                    .find(|asset| &asset.id == source)
                    .and_then(|asset| asset.path_geometry.as_ref())
                    .map(|path| (path.closed, path.points.clone()))
            })
        };
        if let Some((closed, path_points)) = geometry {
            let point_editor_active = matches!(
                self.alpha.tool,
                alpha::Tool::Pen | alpha::Tool::Points | alpha::Tool::Tangent
            );
            let draft_ready = !self.pen.drawing
                && self.pen.point_drag.is_none()
                && self.pen.marquee.is_none()
                && self.pen.drag.is_none()
                && (!point_editor_active
                    || self.pen.target.as_ref().is_none_or(|(target, mask)| {
                        target == &layer.id
                            && mask.is_none()
                            && self.pen.session == self.session.snapshot().session_id
                            && self.pen.revision == self.session.revision()
                            && self.pen.points == path_points
                    }));
            if ui
                .add_enabled(
                    draft_ready,
                    egui::Button::new(if closed { "Open path" } else { "Close path" }),
                )
                .clicked()
            {
                self.set_trim_path_closed(&layer.id, !closed);
            }
        }
        let mut enabled = style.stroke.enabled;
        if ui.checkbox(&mut enabled, "Stroke enabled").changed() {
            self.edit_path_style(&layer.id, |style| style.stroke.enabled = enabled);
        }
        let mut width = style.stroke.width;
        icons::property_row(ui, "Width", |ui| {
            let response = ui.add(icons::Number::new(&mut width).range(0.0..=10_000.0));
            if response.changed() || response.drag_stopped() {
                self.edit_path_style(&layer.id, |style| style.stroke.width = width);
            }
        });

        let mut custom_color = style.stroke.color_linear.is_some();
        ui.horizontal(|ui| {
            ui.label("Color");
            let mut mode_changed = false;
            let picker_width = 24.;
            let mode_width = (ui.available_width()
                - picker_width
                - ui.spacing().item_spacing.x * 2.)
                .clamp(0., 100.);
            egui::ComboBox::from_id_salt((&layer.id, "stroke-color-mode"))
                .selected_text(if custom_color {
                    "Custom"
                } else {
                    "Layer color"
                })
                .width(mode_width)
                .show_ui(ui, |ui| {
                    mode_changed |= ui
                        .selectable_value(&mut custom_color, false, "Layer color")
                        .changed();
                    mode_changed |= ui
                        .selectable_value(&mut custom_color, true, "Custom")
                        .changed();
                });
            if mode_changed {
                self.edit_path_style(&layer.id, |style| {
                    style.stroke.color_linear =
                        custom_color.then_some(layer.color_linear);
                });
            }
            if custom_color {
                let mut color = style.stroke.color_linear.unwrap_or(layer.color_linear);
                let mut rgb = [color[0], color[1], color[2]];
                if icons::color_picker(ui, &mut rgb) {
                    color[..3].copy_from_slice(&rgb);
                    self.edit_path_style(&layer.id, |style| {
                        style.stroke.color_linear = Some(color);
                    });
                }
            } else {
                let color = linear_rgba_to_srgba(layer.color_linear);
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(picker_width, ui.spacing().interact_size.y),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(rect.shrink(3.), 2., color);
                ui.painter().rect_stroke(
                    rect.shrink(3.),
                    2.,
                    egui::Stroke::new(1., Color32::from_gray(100)),
                    egui::StrokeKind::Inside,
                );
            }
        });
        if custom_color {
            let mut color = style.stroke.color_linear.unwrap_or(layer.color_linear);
            let mut opacity = color[3] * 100.;
            icons::property_row(ui, "Opacity", |ui| {
                let response = ui.add(
                    icons::Number::new(&mut opacity)
                        .range(0.0..=100.0)
                        .suffix("%"),
                );
                if response.changed() || response.drag_stopped() {
                    color[3] = opacity / 100.;
                    self.edit_path_style(&layer.id, |style| {
                        style.stroke.color_linear = Some(color);
                    });
                }
            });
        }

        let mut cap = style.stroke.cap.clone();
        ui.horizontal(|ui| {
            ui.label("Cap");
            egui::ComboBox::from_id_salt((&layer.id, "path-stroke-cap"))
                .selected_text(cap.as_str())
                .width(ui.available_width().max(72.))
                .show_ui(ui, |ui| {
                    for option in ["butt", "round", "square"] {
                        if ui
                            .selectable_value(&mut cap, option.into(), option)
                            .changed()
                        {
                            self.edit_path_style(&layer.id, |style| {
                                style.stroke.cap = cap.clone();
                            });
                        }
                    }
                });
        });
        let mut join = style.stroke.join.clone();
        ui.horizontal(|ui| {
            ui.label("Join");
            egui::ComboBox::from_id_salt((&layer.id, "path-stroke-join"))
                .selected_text(join.as_str())
                .width(ui.available_width().max(72.))
                .show_ui(ui, |ui| {
                    for option in ["miter", "round", "bevel"] {
                        if ui
                            .selectable_value(&mut join, option.into(), option)
                            .changed()
                        {
                            self.edit_path_style(&layer.id, |style| {
                                style.stroke.join = join.clone();
                            });
                        }
                    }
                });
        });
        if join == "miter" {
            let mut miter_limit = style.stroke.miter_limit;
            icons::property_row(ui, "Miter limit", |ui| {
                let response =
                    ui.add(icons::Number::new(&mut miter_limit).range(1.0..=4.0));
                if response.changed() || response.drag_stopped() {
                    self.edit_path_style(&layer.id, |style| {
                        style.stroke.miter_limit = miter_limit;
                    });
                }
            });
        }
    }
    fn trim_taper_controls_body(&mut self,ui:&mut egui::Ui,layer:&Layer,style:&aetherflow_headless::document::PathStyleV1){
        for (property, label, base, range, suffix) in [
            ("pathTrimStart", "Start", style.trim_start, (0., 100.), "%"),
            ("pathTrimEnd", "End", style.trim_end, (0., 100.), "%"),
            (
                "pathTrimOffset",
                "Offset",
                style.trim_offset,
                (-1.0e9, 1.0e9),
                "°",
            ),
            (
                "pathTaperStartLength",
                "Start Length",
                style.taper_start_length,
                (0., 100.),
                "%",
            ),
            (
                "pathTaperEndLength",
                "End Length",
                style.taper_end_length,
                (0., 100.),
                "%",
            ),
            (
                "pathStartTipWidth",
                "Start Tip Width",
                style.start_tip_width,
                (0., 100.),
                "%",
            ),
            (
                "pathEndTipWidth",
                "End Tip Width",
                style.end_tip_width,
                (0., 100.),
                "%",
            ),
        ] {
            let current = evaluate::value(layer, property, self.time())
                .ok()
                .and_then(|value| value.as_f64())
                .unwrap_or(base);
            let mut value = current;
            let changed = icons::property_columns(
                ui,
                icons::PROPERTY_ANIMATION_GUTTER,
                |ui| self.transform_key_controls(ui, layer, property),
                |ui, width| {
                    ui.add_sized(
                        [width, icons::PROPERTY_ROW_HEIGHT],
                        egui::Label::new(label).truncate(),
                    );
                },
                |ui| {
                    let response = ui.add(
                        icons::Number::new(&mut value)
                            .range(range.0..=range.1)
                            .suffix(suffix),
                    );
                    response.changed() || response.drag_stopped()
                },
            );
            if changed {
                let command = editor::property(
                    layer,
                    property,
                    serde_json::json!(value),
                    self.time(),
                    false,
                );
                self.apply(vec![command]);
            }
        }
    }
    pub(super) fn pen_properties(&mut self, ui: &mut egui::Ui) {
        self.pen_properties_scoped(ui,true);
    }
    pub(super) fn pen_geometry_properties(&mut self, ui: &mut egui::Ui) {
        self.pen_properties_scoped(ui,false);
        if let Some(layer)=self.layer(){
            let doc=self.session.snapshot().document;
            let dedicated=layer.source.as_ref().is_some_and(|id|doc.assets.iter().any(|item|&item.id==id&&item.kind=="shape"&&item.path_geometry.is_some()));
            if dedicated && ui.small_button("Edit Path").on_hover_text("Edit the original contour while the rendered modifiers remain applied").clicked(){
                self.select_layer(&layer.id);
                if let Some(current)=self.layer(){self.edit_pen_path(&current,None);}
            }
        }
    }
    /// These are actual creation workflows, not selected-object properties.
    /// Retain both exact mode toggles in the Pen toolbar menu.
    pub(super) fn pen_creation_modes(&mut self,ui:&mut egui::Ui)->bool{
        if self.pen.drawing { return false; }
        let dedicated = self.pen.new_shape && self.pen.new_shape_dedicated;
        let legacy = self.pen.new_shape && !self.pen.new_shape_dedicated;
        if ui.selectable_label(dedicated,"Draw as new Shape Item")
            .on_hover_text("Create an independent editable 2D Shape item with geometry Contents").clicked(){
            self.pen.new_shape = !dedicated;
            self.pen.new_shape_dedicated = !dedicated;
            return true;
        }
        if ui.selectable_label(legacy,"Draw legacy Trim Path (3D plane)")
            .on_hover_text("Existing solid-backed editable Trim Path, including its native 3D plane workflow").clicked(){
            self.pen.new_shape = !legacy;
            self.pen.new_shape_dedicated = false;
            return true;
        }
        false
    }
    fn pen_properties_scoped(&mut self,ui:&mut egui::Ui,include_shape_style:bool){
        if self.pen.drawing {
            ui.horizontal(|ui| {
                ui.label(format!("{} path points", self.pen.points.len() / 3));
                if ui
                    .add_enabled(
                        self.pen.points.len() >= 6 && self.pen.new_shape,
                        egui::Button::new("Finish open path"),
                    )
                    .clicked()
                {
                    self.commit_pen_kind(false);
                }
                if ui
                    .add_enabled(self.pen.points.len() >= 6, egui::Button::new("Close path"))
                    .clicked()
                {
                    self.commit_pen_kind(true);
                }
            });
        }
        let Some(layer) = self.layer() else { return };
        if layer.path_style.is_some() && self.pen.target.as_ref().is_some_and(|(id,mask)|id==&layer.id&&mask.is_none()) {
            ui.small(if self.point_path_closed() {"Editing full closed contour in its transformed position · Trim affects visible stroke"} else {"Editing full open path in its transformed position · Trim affects visible stroke"});
        }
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
            if m.id.as_deref().is_some_and(|id| {
                layer.tracks.iter().any(|track| {
                    track.property == aetherflow_headless::mask_animation::property(id, "path")
                })
            }) && ui
                .small_button(format!(
                    "Remove path animation · {}",
                    aetherflow_headless::mask_animation::display_name(m, i)
                ))
                .clicked()
            {
                self.remove_mask_path_animation(&layer.id, i);
            }
        }
        if layer.shape.as_ref().is_some_and(|s| s.kind == "bezier")
            && ui.button("Edit Bézier shape").clicked()
        {
            self.edit_pen_path(&layer, None);
        }
        if layer
            .shape
            .as_ref()
            .is_some_and(|shape| shape.kind == "bezier")
            && layer.path_style.is_none()
            && ui.button("Convert to Trim Path").clicked()
        {
            self.convert_trim_path(&layer);
        }
        if include_shape_style { self.shape_stroke_and_trim_controls(ui, &layer); }
        for i in 0..layer.masks.len() {
            if ui.button(format!("Edit mask {} path", i + 1)).clicked() {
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
                    icons::property_row(ui, label, |ui| {
                        let width = icons::property_field_width(ui.available_width(), 2);
                        changed |= ui
                            .add_sized(
                                [width, 20.],
                                icons::Number::new(&mut length)
                                    .range(0.0..=100000.)
                                    .suffix(" px"),
                            )
                            .changed();
                        changed |= ui
                            .add_sized(
                                [width, 20.],
                                icons::Number::new(&mut angle).speed(0.5).suffix("°"),
                            )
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
        let guide = &self.ux.prefs.guide_appearance;
        if self.pen.safe {
            let stroke = guide.safe_stroke();
            for (r, label) in guide.safe_rects(rect).into_iter().zip(["Action", "Title"]) {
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
        super::transport::viewer_thirds(ui, rect, rect, self.pen.thirds, guide.thirds_stroke());
    }
    /// Every pen overlay and point hit/input operation uses this same map.
    /// Keep pen.points in authored source space; never store transformed or
    /// trimmed geometry in the editable draft. Legacy path/mask tools keep
    /// their existing layer-only coordinate mapping.
    fn pen_display_matrix(&self,doc:&Document)->Result<parenting::Matrix,String>{
        let Some((id,mask))=self.pen.target.as_ref() else{return Ok(parenting::IDENTITY)};
        let Some(layer)=doc.composition().layers.iter().find(|l|&l.id==id) else{return Ok(parenting::IDENTITY)};
        let time=self.time();
        let mut matrix=parenting::world(doc,layer,time).map_err(|e|e.to_string())?;
        if mask.is_none() && !self.pen.drawing && layer.path_style.is_some(){
            if let Some(geometry)=layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id&&a.kind=="shape"))
                .and_then(|a|a.path_geometry.as_ref()){
                let affine=aetherflow_headless::shape_contents::source_edit_affine(geometry,layer,layer.render_time.unwrap_or(time))
                    .map_err(|e|e.to_string())?;
                matrix=parenting::multiply(matrix,affine);
            }
        }
        if !matrix.iter().all(|v|v.is_finite()) || parenting::inverse(matrix).is_err(){
            return Err("Cannot edit path with a non-invertible transform".into());
        }
        Ok(matrix)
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
        if self.alpha.tool != alpha::Tool::Points {
            self.mask_transform = None;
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
        let matrix = match self.pen_display_matrix(doc) {
            Ok(matrix)=>matrix,
            Err(error)=>{self.cancel_point_drag();self.pen.drag=None;self.status=error;return;}
        };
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
                                self.pen.target = if self.pen.new_shape {
                                    None
                                } else {
                                    self.layer()
                                        .filter(|l| !l.scene_3d)
                                        .map(|l| (l.id, Some(l.masks.len())))
                                };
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
                            let current = match self.pen_display_matrix(doc){
                                Ok(matrix)=>matrix,
                                Err(error)=>{self.pen.drag=None;self.status=error;return;}
                            };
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
        if self.paint_mask_transform(ui, rect, scale) {
            return;
        }
        let current_doc = self.session.snapshot().document;
        let matrix = match self.pen_display_matrix(&current_doc){
            Ok(matrix)=>matrix,
            Err(error)=>{self.cancel_point_drag();self.pen.drag=None;self.status=error;return;}
        };
        let screen = |p: [f64; 2]| {
            let w = parenting::point(matrix, p);
            rect.min + egui::vec2(w[0] as f32, w[1] as f32) * scale
        };
        let editing_mask = self.pen.target.as_ref().is_some_and(|(_, mask)| mask.is_some());
        let clip = if editing_mask { ui.clip_rect() } else { rect.intersect(ui.clip_rect()) };
        let painter = ui.painter().with_clip_rect(clip);
        let vertices: Vec<_> = self.pen.points.chunks_exact(3).collect();
        let closed=!self.pen.drawing&&self.point_path_closed();
        for i in 0..vertices.len().saturating_sub(if closed {0}else{1})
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

/// Return authoring vertices for legacy primitive mask paths. Editing one of
/// these through the point tool converts it to a closed cubic Bezier mask.
pub(super) fn shape_editor_points(shape: &Shape) -> Option<Vec<[f64; 2]>> {
    if shape.kind == "bezier" {
        return Some(shape.points.clone());
    }
    if !matches!(shape.kind.as_str(), "rectangle" | "ellipse") || shape.points.len() != 2 {
        return None;
    }
    let a = shape.points[0];
    let b = shape.points[1];
    let left = a[0].min(b[0]);
    let right = a[0].max(b[0]);
    let top = a[1].min(b[1]);
    let bottom = a[1].max(b[1]);
    if shape.kind == "rectangle" {
        let corners = [[left, top], [right, top], [right, bottom], [left, bottom]];
        let mut points = Vec::with_capacity(12);
        for corner in corners {
            points.extend([corner, corner, corner]);
        }
        return Some(points);
    }
    let center = [(left + right) * 0.5, (top + bottom) * 0.5];
    let rx = (right - left) * 0.5;
    let ry = (bottom - top) * 0.5;
    let k = 0.552_284_749_830_793_6;
    Some(vec![
        [center[0] + rx, center[1]],
        [center[0] + rx, center[1] - k * ry],
        [center[0] + rx, center[1] + k * ry],
        [center[0], center[1] + ry],
        [center[0] + k * rx, center[1] + ry],
        [center[0] - k * rx, center[1] + ry],
        [center[0] - rx, center[1]],
        [center[0] - rx, center[1] + k * ry],
        [center[0] - rx, center[1] - k * ry],
        [center[0], center[1] - ry],
        [center[0] - k * rx, center[1] - ry],
        [center[0] + k * rx, center[1] - ry],
    ])
}

fn commit_path(
    doc: &Document,
    points: &[[f64; 2]],
    target: Option<(String, Option<usize>)>,
) -> Result<(Document, (String, Option<usize>)), String> {
    let (next, result) = commit_path_unvalidated(doc, points, target)?;
    next.validate().map_err(|e| e.to_string())?;
    Ok((next, result))
}

/// Change the topology of one explicitly typed Trim Path without changing its
/// authored anchors, layer style, or any other layer metadata.
fn set_trim_path_closed(doc: &Document, layer_id: &str, closed: bool) -> Result<Document, String> {
    let mut next = doc.clone();
    let source_id = next
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id && layer.path_style.is_some())
        .and_then(|layer| layer.source.clone())
        .ok_or_else(|| "Selected layer is not a typed Trim Path".to_string())?;
    let asset_index = next
        .assets
        .iter()
        .position(|asset| asset.id == source_id && asset.path_geometry.is_some())
        .ok_or_else(|| "Trim Path geometry is missing".to_string())?;
    if next.assets[asset_index]
        .path_geometry
        .as_ref()
        .is_some_and(|path| path.closed == closed)
    {
        return Ok(next);
    }
    if next.assets[asset_index].kind=="shape" {
        let id=aetherflow_headless::shape_contents::isolate_layer_source(&mut next,layer_id,false)
            .map_err(|e|e.to_string())?.ok_or("Shape layer missing")?;
        next.assets.iter_mut().find(|a|a.id==id).unwrap().path_geometry.as_mut().unwrap().closed=closed;
        next.validate().map_err(|e|e.to_string())?;
        return Ok(next);
    }
    let references = next
        .compositions
        .iter()
        .flat_map(|composition| &composition.layers)
        .filter(|layer| layer.source.as_deref() == Some(source_id.as_str()))
        .count();
    if references > 1 {
        let mut fork = next.assets[asset_index].clone();
        fork.id = editor::unique_layer_id(&next);
        fork.path_geometry.as_mut().unwrap().closed = closed;
        next.assets.push(fork.clone());
        next.composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .ok_or_else(|| "Trim Path layer is missing".to_string())?
            .source = Some(fork.id);
    } else {
        next.assets[asset_index]
            .path_geometry
            .as_mut()
            .unwrap()
            .closed = closed;
    }
    next.validate().map_err(|error| error.to_string())?;
    Ok(next)
}

/// Build the legacy representation used as an intermediate while replacing
/// typed Trim Path geometry. This helper is private and callers must validate
/// the completed typed document before it can be committed.
fn commit_path_unvalidated(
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
        if next.composition().layers.iter().any(|l| l.id == id && l.kind == "adjustment") {
            editor::feature(&mut next, "masked-adjustment-layers.v1");
        }
        editor::feature(
            &mut next,
            aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
        );
        let layer = next
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or("Mask layer missing")?;
        aetherflow_headless::mask_animation::ensure_all_ids(layer)
            .map_err(|error| error.to_string())?;
        if index == layer.masks.len() {
            layer.masks.push(Mask {
                id: None,
                name: None,
                shape,
                inverted: false,
                enabled: true,
                mode: "add".into(),
                opacity: 1.,
                feather: 0.,
                feather_y: None,
                expansion: 0.,
            });
            aetherflow_headless::mask_animation::ensure_all_ids(layer)
                .map_err(|error| error.to_string())?;
        } else {
            layer.masks.get_mut(index).ok_or("Mask missing")?.shape = shape;
        }
        aetherflow_headless::text_animation::enroll_masks(&mut next);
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
        layer.size = size;
        editor::center_new_layer_anchor(&mut layer);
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
        path_geometry: None,
        primitive: None,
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
    Ok((next, (layer.id, None)))
}

/// Use the legacy editor's stable-source remapping, then opt the result into
/// the versioned path source/style contract. Legacy mask/path edits stay legacy
/// unless the user explicitly creates or converts a Trim Path.
pub(super) fn commit_path_stroke(
    doc: &Document,
    points: &[[f64; 2]],
    target: Option<(String, Option<usize>)>,
    closed: bool,
    force_conversion: bool,
) -> Result<(Document, (String, Option<usize>)), String> {
    commit_path_stroke_with_kind(doc, points, target, closed, force_conversion, false)
}

fn commit_path_stroke_with_kind(
    doc: &Document,
    points: &[[f64; 2]],
    target: Option<(String, Option<usize>)>,
    closed: bool,
    force_conversion: bool,
    new_dedicated_shape: bool,
) -> Result<(Document, (String, Option<usize>)), String> {
    if target.as_ref().is_some_and(|(_, mask)| mask.is_some()) {
        return commit_path(doc, points, target);
    }
    let original_path = target
        .as_ref()
        .and_then(|(id, _)| {
            doc.composition()
                .layers
                .iter()
                .find(|layer| &layer.id == id)
        })
        .filter(|layer| layer.path_style.is_some())
        .and_then(|layer| {
            layer
                .source
                .as_ref()
                .and_then(|id| doc.assets.iter().find(|item| &item.id == id))
                .and_then(|item| item.path_geometry.as_ref())
        });
    // New drawings remain legacy Bezier shapes unless the user explicitly
    // chose the Trim Path authoring mode. Existing path sources stay opted in.
    let make_geometry = original_path.is_some() || force_conversion;
    let source_was_shape = target.as_ref().and_then(|(id, _)| {
        doc.composition().layers.iter().find(|layer| &layer.id == id)
    }).and_then(|layer| layer.source.as_ref()).is_some_and(|source| {
        doc.assets.iter().any(|item| &item.id == source && item.kind == "shape")
    });
    let typed_shape = source_was_shape || (target.is_none() && force_conversion && new_dedicated_shape);
    let mut operators = original_path.map_or_else(Vec::new, |path| path.geometry_modifiers.clone());
    let closed = original_path.map_or(closed, |path| path.closed);
    let mut detached=None;
    if source_was_shape {
        let (id,_)=target.as_ref().unwrap();
        let mut working=doc.clone();
        if let Some(source)=aetherflow_headless::shape_contents::isolate_layer_source(&mut working,id,false).map_err(|e|e.to_string())? {
            let layer=working.composition().layers.iter().find(|l|&l.id==id).unwrap();
            let geometry=working.assets.iter().find(|a|a.id==source).unwrap().path_geometry.as_ref().unwrap();
            operators=aetherflow_headless::shape_contents::effective_modifiers(geometry,layer).to_vec();
        }
        detached=Some(working);
    }
    let (mut next, result) = if make_geometry {
        commit_path_unvalidated(detached.as_ref().unwrap_or(doc), points, target.clone())?
    } else {
        commit_path(doc, points, target.clone())?
    };
    if !make_geometry {
        return Ok((next, result));
    }
    let layer_index = next
        .composition()
        .layers
        .iter()
        .position(|layer| layer.id == result.0)
        .ok_or_else(|| "Path layer missing".to_string())?;
    let source_id = next.composition().layers[layer_index]
        .source
        .clone()
        .ok_or_else(|| "Path source missing".to_string())?;
    let mut style = next.composition().layers[layer_index]
        .path_style
        .clone()
        .unwrap_or_else(|| PathStyleV1::new_path_default(closed));
    let margin = if style.stroke.enabled {
        style.stroke.width
            * if style.stroke.join == "miter" {
                style.stroke.miter_limit
            } else {
                1.
            }
            / 2.
            + 1.
    } else {
        0.
    };
    let mut geometry_points = {
        let asset = next
            .assets
            .iter_mut()
            .find(|item| item.id == source_id)
            .ok_or_else(|| "Path source missing".to_string())?;
        let shape = asset
            .shape
            .take()
            .ok_or_else(|| "Path source geometry missing".to_string())?;
        asset.size[0] += margin * 2.;
        asset.size[1] += margin * 2.;
        shape.points
    };
    for point in &mut geometry_points {
        point[0] += margin;
        point[1] += margin;
    }
    if typed_shape {
        let source_min = [0, 1].map(|axis| points.iter().map(|point| point[axis]).fold(f64::INFINITY, f64::min));
        let delta=[margin-source_min[0],margin-source_min[1]];
        aetherflow_headless::shape_contents::rebase_operators(&mut operators,delta);
        if let Some(local)=&mut style.instance_geometry_modifiers {
            aetherflow_headless::shape_contents::rebase_operators(local,delta);
        }
    }
    let asset = next.assets.iter_mut().find(|item| item.id == source_id).unwrap();
    if typed_shape {
        asset.kind = "shape".into();
    }
    asset.path_geometry = Some(PathGeometryV1 {
        version: 1,
        geometry_modifiers: operators,
        closed,
        points: geometry_points,
    });
    if typed_shape {
        editor::feature(&mut next, aetherflow_headless::shape_contents::FEATURE);
    }
    let layer = &mut next.composition_mut().layers[layer_index];
    layer.shape = None;
    layer.path_style = Some(style);
    layer.size[0] += margin * 2.;
    layer.size[1] += margin * 2.;
    layer.transform.anchor[0] += margin;
    layer.transform.anchor[1] += margin;
    if typed_shape {
        for track in &mut layer.tracks{if track.property=="anchor"{for key in &mut track.keys{
            if let Ok(v)=serde_json::from_value::<[f64;2]>(key.value.clone()){key.value=serde_json::json!([v[0]+margin,v[1]+margin]);}
        }}}
        if target.is_none(){
            let original=next.composition().layers[layer_index].clone();
            let time=Time{num:0,den:1};
            if let Ok(Some((min,max)))=aetherflow_headless::shape_contents::layer_bounds(&next,&original,time){
                let anchor=[(min[0]+max[0])*0.5,(min[1]+max[1])*0.5];
                let tr=evaluate::transform(&original,time).map_err(|e|e.to_string())?;
                let p=evaluate::world(anchor,original.position,&tr);
                let layer=&mut next.composition_mut().layers[layer_index];layer.transform.anchor=anchor;layer.position=p;
            }
        }
    }
    editor::feature(&mut next, "path-strokes.v1");
    next.validate().map_err(|error| error.to_string())?;
    Ok((next, result))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn primitive_mask_shapes_convert_to_editable_closed_paths() {
        for (kind, expected_vertices) in [("rectangle", 4), ("ellipse", 4)] {
            let points = shape_editor_points(&Shape {
                kind: kind.into(),
                points: vec![[20., 30.], [80., 90.]],
            })
            .unwrap();
            assert_eq!(points.len(), expected_vertices * 3);
            let anchors: Vec<_> = points.chunks_exact(3).map(|vertex| vertex[0]).collect();
            assert_eq!(
                anchors.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
                20.
            );
            assert_eq!(
                anchors
                    .iter()
                    .map(|p| p[0])
                    .fold(f64::NEG_INFINITY, f64::max),
                80.
            );
            assert_eq!(
                anchors.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min),
                30.
            );
            assert_eq!(
                anchors
                    .iter()
                    .map(|p| p[1])
                    .fold(f64::NEG_INFINITY, f64::max),
                90.
            );
        }
    }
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

    fn animated_mask_studio() -> (Studio, String, serde_json::Value, serde_json::Value) {
        let mut studio = studio();
        let mut document = editor::blank();
        for feature in [
            "shape-masks.v1",
            "bezier-paths.v1",
            aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
            aetherflow_headless::mask_animation::FEATURE_ANIMATED,
        ] {
            editor::feature(&mut document, feature);
        }
        let layer_id = document.composition().layers[0].id.clone();
        let base_shape = Shape {
            kind: "bezier".into(),
            points: curve(),
        };
        let mut end_shape = base_shape.clone();
        end_shape.points[3][0] += 24.0;
        let first = aetherflow_headless::mask_animation::path_value(&base_shape).unwrap();
        let last = aetherflow_headless::mask_animation::path_value(&end_shape).unwrap();
        let layer = &mut document.composition_mut().layers[0];
        let mut mask = test_mask(base_shape, "add");
        mask.id = Some("opaque-test-mask".into());
        mask.name = Some("Animated".into());
        layer.masks.push(mask);
        layer.tracks.push(aetherflow_headless::document::Track {
            property: aetherflow_headless::mask_animation::property("opaque-test-mask", "path"),
            interpolation: "linear".into(),
            keys: vec![
                aetherflow_headless::document::Key {
                    time: Time::new(0, 1).unwrap(),
                    value: first.clone(),
                    tangents: None,
                },
                aetherflow_headless::document::Key {
                    time: Time::new(1, 1).unwrap(),
                    value: last.clone(),
                    tangents: None,
                },
            ],
        });
        document.validate().unwrap();
        studio.replace_project(document);
        (studio, layer_id, first, last)
    }

    #[test]
    fn animated_mask_pen_edit_at_midpoint_adds_key_and_preserves_endpoints() {
        let (mut studio, layer_id, first, last) = animated_mask_studio();
        studio.frame = 12;
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, Some(0));
        assert_eq!(studio.pen.mask_sample_time, Some(Time::new(1, 2).unwrap()));
        let before = studio.pen.points.clone();
        studio.pen.points[3][0] += 5.0;

        assert!(studio.commit_pen());

        let snapshot = studio.session.snapshot();
        let layer = snapshot
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .clone();
        let track = &layer.tracks[0];
        assert_eq!(track.keys.len(), 3);
        assert_eq!(track.keys.first().unwrap().value, first);
        assert_eq!(track.keys.last().unwrap().value, last);
        assert_ne!(
            track.keys[1].value,
            aetherflow_headless::mask_animation::path_value(&Shape {
                kind: "bezier".into(),
                points: before
            })
            .unwrap()
        );
    }

    #[test]
    fn animated_mask_pen_commit_refuses_when_playhead_changed_mid_draft() {
        let (mut studio, layer_id, _, _) = animated_mask_studio();
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, Some(0));
        studio.pen.points[3][0] += 5.0;
        let before = studio.session.snapshot().document;
        studio.frame = 12;

        assert!(!studio.commit_pen());
        assert_eq!(studio.session.snapshot().document, before);
        assert!(studio.status.contains("playhead changed"));
        assert_eq!(
            studio.pen.target.as_ref().map(|target| target.0.as_str()),
            Some(layer_id.as_str())
        );
    }

    #[test]
    fn animated_mask_topology_is_blocked_until_path_animation_is_removed() {
        let (mut studio, layer_id, _, _) = animated_mask_studio();
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, Some(0));
        let points = studio.pen.points.len();
        let before = studio.session.snapshot().document;
        studio.insert_point_on_segment(0, 0.5);
        assert_eq!(studio.pen.points.len(), points);
        assert_eq!(studio.session.snapshot().document, before);

        studio.remove_mask_path_animation(&layer_id, 0);
        assert!(!studio.mask_path_animation_active());
        studio.insert_point_on_segment(0, 0.5);
        let snapshot = studio.session.snapshot();
        let layer = snapshot
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert!(layer.tracks.iter().all(|track| track.property
            != aetherflow_headless::mask_animation::property("opaque-test-mask", "path")));
        assert!(layer.masks[0].shape.points.len() > points);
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
    fn stroke_properties(
        s: &mut Studio,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        stroke_properties_at_width(s, ctx, events, 300.)
    }
    fn stroke_properties_at_width(
        s: &mut Studio,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        width: f32,
    ) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 900.),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| s.pen_properties(ui));
            },
        );
        output.textures_delta.clear();
        output
    }
    fn mask_controls_frame(
        studio: &mut Studio,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420., 900.),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| studio.mask_controls(ui));
            },
        );
        output.textures_delta.clear();
        output
    }
    fn timeline_masks_frame(
        studio: &mut Studio,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 850.),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let document = studio.session.snapshot().document;
                    studio.timeline_panel(ui, ctx, &document);
                });
            },
        );
        output.textures_delta.clear();
        output
    }
    fn click_mask_control(
        studio: &mut Studio,
        ctx: &egui::Context,
        position: egui::Pos2,
        timeline: bool,
    ) {
        for pressed in [true, false] {
            let events = vec![
                egui::Event::PointerMoved(position),
                button(position, pressed),
            ];
            if timeline {
                timeline_masks_frame(studio, ctx, events);
            } else {
                mask_controls_frame(studio, ctx, events);
            }
        }
    }
    fn test_mask(shape: Shape, mode: &str) -> Mask {
        Mask {
            id: None,
            name: None,
            shape,
            inverted: false,
            enabled: true,
            mode: mode.into(),
            opacity: 1.,
            feather: 0.,
            feather_y: None,
            expansion: 0.,
        }
    }
    fn assert_mask_values_eq(actual: &[Mask], expected: &[Mask]) {
        assert_eq!(actual.len(), expected.len());
        for (actual, expected) in actual.iter().zip(expected) {
            let mut actual = actual.clone();
            let mut expected = expected.clone();
            actual.id = None;
            actual.name = None;
            expected.id = None;
            expected.name = None;
            assert_eq!(actual, expected);
        }
    }
    fn assert_persistent_mask_identities(masks: &[Mask]) {
        let mut ids = std::collections::HashSet::new();
        for mask in masks {
            let id = mask.id.as_deref().expect("authored masks have stable IDs");
            assert!(!id.is_empty());
            assert!(ids.insert(id), "IDs must be unique within a layer");
            assert!(mask.name.as_deref().is_some_and(|name| !name.is_empty()));
        }
    }
    fn text_center(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .next()
            .unwrap_or_else(|| panic!("missing property label {label}"))
    }
    fn has_text(output: &egui::FullOutput, label: &str) -> bool {
        output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) => text.galley.text() == label,
            _ => false,
        })
    }
    fn rendered_texts(output: &egui::FullOutput) -> Vec<String> {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect()
    }
    fn number_responses(ctx: &egui::Context) -> Vec<egui::Response> {
        let order_key = ctx.viewport_id().0.with("number_field_order");
        let (_, ids) = ctx
            .data(|data| data.get_temp::<(u64, Vec<egui::Id>)>(order_key))
            .unwrap_or_default();
        ids.into_iter()
            .filter_map(|id| ctx.read_response(id))
            .collect()
    }

    fn number_center(ctx: &egui::Context, output: &egui::FullOutput, label: &str) -> egui::Pos2 {
        let label_center = text_center(output, label);
        number_responses(ctx)
            .into_iter()
            .find_map(|response| {
                let center = response.rect.center();
                (center.x > label_center.x && (center.y - label_center.y).abs() < 3.0)
                    .then_some(center)
            })
            .unwrap_or_else(|| panic!("missing Number field for {label}"))
    }
    fn text_center_near_y(output: &egui::FullOutput, label: &str, y: f32) -> egui::Pos2 {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    let center = text.pos + text.galley.size() * 0.5;
                    Some(((center.y - y).abs(), center))
                }
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, center)| center)
            .unwrap_or_else(|| panic!("missing property option {label}"))
    }
    fn click_property_at_width(
        s: &mut Studio,
        ctx: &egui::Context,
        position: egui::Pos2,
        width: f32,
    ) {
        for pressed in [true, false] {
            stroke_properties_at_width(
                s,
                ctx,
                vec![
                    egui::Event::PointerMoved(position),
                    egui::Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                width,
            );
        }
    }
    fn type_number_at_width(
        s: &mut Studio,
        ctx: &egui::Context,
        label: &str,
        value: &str,
        width: f32,
    ) {
        let output = stroke_properties_at_width(s, ctx, vec![], width);
        let position = number_center(ctx, &output, label);
        click_property_at_width(s, ctx, position, width);
        stroke_properties_at_width(s, ctx, vec![], width);
        stroke_properties_at_width(s, ctx, vec![egui::Event::Text(value.into())], width);
    }
    fn number_key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }
    fn path_style_for<'a>(document: &'a Document, layer_id: &str) -> &'a PathStyleV1 {
        document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .and_then(|layer| layer.path_style.as_ref())
            .expect("Trim Path style exists on its selected layer")
    }
    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        }
    }
    fn secondary_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Secondary,
            modifiers: Default::default(),
        }
    }
    fn context_click_mask_row(
        studio: &mut Studio,
        ctx: &egui::Context,
        position: egui::Pos2,
        timeline: bool,
    ) -> egui::FullOutput {
        for pressed in [true, false] {
            let events = vec![
                egui::Event::PointerMoved(position),
                secondary_button(position, pressed),
            ];
            if timeline {
                timeline_masks_frame(studio, ctx, events)
            } else {
                mask_controls_frame(studio, ctx, events)
            };
        }
        if timeline {
            timeline_masks_frame(studio, ctx, vec![])
        } else {
            mask_controls_frame(studio, ctx, vec![])
        }
    }
    fn alt_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::ALT,
        }
    }
    fn cubic_sample(points: &[[f64; 2]], segment: usize, next: usize, t: f64) -> [f64; 2] {
        let lerp =
            |a: [f64; 2], b: [f64; 2], t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        let a = lerp(points[segment * 3], points[segment * 3 + 2], t);
        let b = lerp(points[segment * 3 + 2], points[next * 3 + 1], t);
        let c = lerp(points[next * 3 + 1], points[next * 3], t);
        lerp(lerp(a, b, t), lerp(b, c, t), t)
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
    fn alt_click_splits_open_trim_path_without_changing_its_locus_or_shared_source() {
        let mut original_points = curve();
        for point in &mut original_points {
            point[1] += 40.;
        }
        let (mut doc, (layer_id, _)) =
            commit_path_stroke(&editor::blank(), &original_points, None, false, true).unwrap();
        let mut sibling = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .clone();
        sibling.id = "shared-path-sibling".into();
        doc.composition_mut().layer_order.push(sibling.id.clone());
        doc.composition_mut().layers.push(sibling);
        doc.validate().unwrap();

        let mut s = studio();
        s.replace_project(doc.clone());
        s.select_layer(&layer_id);
        s.alpha.tool = alpha::Tool::Points;
        s.sync_pen();
        let before = s.session.snapshot().document;
        let old_source = before
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let old_geometry = before
            .assets
            .iter()
            .find(|asset| asset.id == old_source)
            .unwrap()
            .path_geometry
            .clone()
            .unwrap();
        assert!(!old_geometry.closed);

        let layer = before
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let matrix = parenting::world(&before, layer, s.time()).unwrap();
        let intended_t = 0.4;
        let local_at_click = cubic_sample(&old_geometry.points, 1, 2, intended_t);
        let world_at_click = parenting::point(matrix, local_at_click);
        let click = egui::pos2(world_at_click[0] as f32, world_at_click[1] as f32);
        let ctx = egui::Context::default();
        input(&mut s, &ctx, vec![]);
        assert!(
            Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(240., 240.)).contains(click),
            "test split point must be inside the canvas: {click:?}"
        );
        input(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(click), alt_button(click, true)],
        );
        input(&mut s, &ctx, vec![alt_button(click, false)]);

        let after = s.session.snapshot().document;
        let edited = after
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let sibling = after
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == "shared-path-sibling")
            .unwrap();
        let edited_source = edited.source.as_ref().unwrap();
        assert_ne!(
            edited_source, &old_source,
            "shared sources must fork on edit"
        );
        assert_eq!(sibling.source.as_deref(), Some(old_source.as_str()));
        assert_eq!(
            after
                .assets
                .iter()
                .find(|asset| asset.id == old_source)
                .unwrap()
                .path_geometry
                .as_ref(),
            Some(&old_geometry)
        );
        let split = after
            .assets
            .iter()
            .find(|asset| asset.id == *edited_source)
            .unwrap()
            .path_geometry
            .as_ref()
            .unwrap();
        let after_layer = after
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let after_matrix = parenting::world(&after, after_layer, s.time()).unwrap();
        assert!(!split.closed);
        assert_eq!(split.points.len(), old_geometry.points.len() + 3);
        assert_eq!(s.pen.selected, Some(2));

        let inserted_world = parenting::point(after_matrix, split.points[6]);
        let split_t = (0..=10_000)
            .map(|sample| sample as f64 / 10_000.)
            .min_by(|left, right| {
                let a = parenting::point(matrix, cubic_sample(&old_geometry.points, 1, 2, *left));
                let b = parenting::point(matrix, cubic_sample(&old_geometry.points, 1, 2, *right));
                let da = (a[0] - inserted_world[0]).powi(2) + (a[1] - inserted_world[1]).powi(2);
                let db = (b[0] - inserted_world[0]).powi(2) + (b[1] - inserted_world[1]).powi(2);
                da.total_cmp(&db)
            })
            .unwrap();

        // Pointer positions are f32 while path coordinates are f64, so the
        // recovered split parameter can differ slightly from the authored one.
        let tolerance = 3e-4;
        for sample in 0..=100 {
            let u = sample as f64 / 100.;
            let left = parenting::point(after_matrix, cubic_sample(&split.points, 1, 2, u));
            let expected_left = parenting::point(
                matrix,
                cubic_sample(&old_geometry.points, 1, 2, split_t * u),
            );
            assert!(
                (left[0] - expected_left[0]).abs() < tolerance
                    && (left[1] - expected_left[1]).abs() < tolerance,
                "left subcurve differs at {u}: {left:?} vs {expected_left:?}"
            );
            let right = parenting::point(after_matrix, cubic_sample(&split.points, 2, 3, u));
            let expected_right = parenting::point(
                matrix,
                cubic_sample(&old_geometry.points, 1, 2, split_t + (1. - split_t) * u),
            );
            assert!(
                (right[0] - expected_right[0]).abs() < tolerance
                    && (right[1] - expected_right[1]).abs() < tolerance,
                "right subcurve differs at {u}: {right:?} vs {expected_right:?}"
            );
        }

        let reopened = Document::parse(&serde_json::to_vec(&after).unwrap()).unwrap();
        assert_eq!(reopened, after);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
        s.history(true);
        assert_eq!(s.session.snapshot().document, after);
    }

    #[test]
    fn alt_click_splits_closed_mask_wrap_segment_and_keeps_mask_closed() {
        let mut s = studio();
        let layer_id = s.layer().unwrap().id;
        let (document, target) = commit_path(
            &s.session.snapshot().document,
            &curve(),
            Some((layer_id.clone(), Some(0))),
        )
        .unwrap();
        s.replace_project(document);
        s.select_layer(&layer_id);
        let layer = s.layer().unwrap();
        s.edit_pen_path(&layer, Some(0));
        let before = s.session.snapshot().document;
        let old = before
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .masks[0]
            .shape
            .points
            .clone();
        let click_at = 0.43;
        let local = cubic_sample(&old, 2, 0, click_at);
        let layer = before
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let matrix = parenting::world(&before, layer, s.time()).unwrap();
        let world = parenting::point(matrix, local);
        let click = egui::pos2(world[0] as f32, world[1] as f32);
        let ctx = egui::Context::default();
        input(&mut s, &ctx, vec![]);
        assert!(
            Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(240., 240.)).contains(click),
            "closed wrap split point must be inside the canvas: {click:?}"
        );
        input(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(click), alt_button(click, true)],
        );
        input(&mut s, &ctx, vec![alt_button(click, false)]);
        let after = s.session.snapshot().document;
        let mask = &after
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .masks[0];
        assert_eq!(mask.shape.points.len(), old.len() + 3);
        assert_eq!(s.pen.target, Some(target));
        let split = &mask.shape.points;
        let inserted = split[old.len()];
        let actual_t = (0..=10_000)
            .map(|sample| sample as f64 / 10_000.)
            .min_by(|left, right| {
                let a = cubic_sample(&old, 2, 0, *left);
                let b = cubic_sample(&old, 2, 0, *right);
                let da = (a[0] - inserted[0]).powi(2) + (a[1] - inserted[1]).powi(2);
                let db = (b[0] - inserted[0]).powi(2) + (b[1] - inserted[1]).powi(2);
                da.total_cmp(&db)
            })
            .unwrap();
        for sample in 0..=100 {
            let u = sample as f64 / 100.;
            let expected_left = cubic_sample(&old, 2, 0, actual_t * u);
            let actual_left = cubic_sample(split, 2, 3, u);
            let expected_right = cubic_sample(&old, 2, 0, actual_t + (1. - actual_t) * u);
            let actual_right = cubic_sample(split, 3, 0, u);
            for (actual, expected) in [(actual_left, expected_left), (actual_right, expected_right)]
            {
                assert!((actual[0] - expected[0]).abs() < 3e-4);
                assert!((actual[1] - expected[1]).abs() < 3e-4);
            }
        }
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
        s.history(true);
        assert_eq!(s.session.snapshot().document, after);
    }

    #[test]
    fn failed_shared_path_fork_restores_point_draft_and_selection() {
        let (mut doc, (layer_id, _)) =
            commit_path_stroke(&editor::blank(), &curve(), None, false, true).unwrap();
        let mut sibling = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .clone();
        sibling.id = "capacity-shared-path".into();
        doc.composition_mut().layer_order.push(sibling.id.clone());
        doc.composition_mut().layers.push(sibling);
        // replace_project materializes any remaining inline source before
        // accepting the fixture. Do that before filling the project-item cap,
        // otherwise setup itself can consume the final slot.
        editor::materialize_sources(&mut doc).unwrap();
        let template = doc.assets[0].clone();
        while doc.assets.len() < 256 {
            let mut filler = template.clone();
            filler.id = format!("capacity-filler-{}", doc.assets.len());
            doc.assets.push(filler);
        }
        doc.validate().unwrap();

        let mut s = studio();
        s.replace_project(doc);
        assert!(s
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == layer_id));
        s.select_layer(&layer_id);
        s.alpha.tool = alpha::Tool::Points;
        s.sync_pen();
        s.pen.selected = Some(2);
        s.pen.vertices = std::collections::BTreeSet::from([2]);
        s.status.clear();
        let ctx = egui::Context::default();
        input(&mut s, &ctx, vec![]);
        let before = s.session.snapshot().document;
        let points_before = s.pen.points.clone();
        let vertices_before = s.pen.vertices.clone();
        let selected_before = s.pen.selected;
        let layer = before
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let matrix = parenting::world(&before, layer, s.time()).unwrap();
        let point = parenting::point(matrix, cubic_sample(&s.pen.points, 1, 2, 0.4));
        let click = egui::pos2(point[0] as f32, point[1] as f32);
        assert!(
            Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(240., 240.)).contains(click),
            "test split point must be inside the canvas: {click:?}"
        );
        input(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(click), alt_button(click, true)],
        );
        input(&mut s, &ctx, vec![alt_button(click, false)]);

        assert_eq!(s.session.snapshot().document, before);
        assert_eq!(s.pen.points, points_before);
        assert_eq!(s.pen.vertices, vertices_before);
        assert_eq!(s.pen.selected, selected_before);
        assert!(s.status.contains("256 project items"), "{}", s.status);
    }

    fn send_path_delete(s: &mut Studio, ctx: &egui::Context, key: egui::Key) {
        let pos = egui::pos2(120., 120.);
        let mut run = |events, expect_key| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500., 400.),
                    )),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        let rect = ui.max_rect();
                        let layer = ui.layer_id();
                        s.ux.viewer_rect = Some(rect);
                        s.ux.viewer_layer = Some(layer);
                        s.ux.panel_regions
                            .insert("Composition".into(), (rect, layer));
                        if expect_key {
                            assert!(
                                ctx.input(|input| input.key_pressed(key)),
                                "synthetic Delete/Backspace was not delivered to egui"
                            );
                            assert!(
                                !ctx.egui_wants_keyboard_input(),
                                "test key unexpectedly belongs to a focused text widget"
                            );
                            s.update_hover_panel(ctx);
                            assert!(
                                s.point_editor_has_canvas_focus(ctx),
                                "point editor must own the hovered Composition canvas before Delete dispatch"
                            );
                        }
                        s.app_shortcuts(ctx);
                    });
                },
            );
            output.textures_delta.clear();
        };
        run(vec![], false);
        run(
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            true,
        );
    }

    #[test]
    fn focused_workflow_key_precedes_hovered_point_editor_delete() {
        use aetherflow_headless::document::{Key, Time, Track};
        use aetherflow_headless::workflows as wf;

        let (doc, (layer_id, _)) =
            commit_path_stroke(&editor::blank(), &curve(), None, false, true).unwrap();
        let mut s = studio();
        s.replace_project(doc);
        s.select_layer(&layer_id);
        s.alpha.tool = alpha::Tool::Points;
        s.sync_pen();
        s.pen.vertices = std::collections::BTreeSet::from([1]);
        let mut doc = s.session.snapshot().document;
        editor::feature(&mut doc, "image-effects.v1");

        let mut workflow = wf::new_workflow("key-point-routing", "Key point routing");
        workflow.fps = 12;
        workflow.frames = 12;
        let mut source = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut source, &doc.composition().id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);

        let mut effect_node = wf::new_node(&workflow, "effect:invert");
        effect_node.inputs = vec![None];
        let effect_id = effect_node.id.clone();
        effect_node.effect.as_mut().unwrap().animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: "linear".into(),
                keys: vec![
                    Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(0.25),
                        tangents: None,
                    },
                    Key {
                        time: Time::new(1, 12).unwrap(),
                        value: serde_json::json!(0.75),
                        tangents: None,
                    },
                ],
            },
        );
        workflow.nodes.push(effect_node);
        wf::connect(
            &mut workflow,
            &effect_id,
            0,
            Some(wf::Link {
                node: source_id,
                port: "Image".into(),
            }),
        )
        .unwrap();
        let mut output = wf::new_node(&workflow, "image_output");
        output.inputs = vec![None];
        let output_id = output.id.clone();
        workflow.nodes.push(output);
        wf::connect(
            &mut workflow,
            &output_id,
            0,
            Some(wf::Link {
                node: effect_id.clone(),
                port: "Image".into(),
            }),
        )
        .unwrap();
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        s.replace_project(doc);
        s.sync_pen();
        s.pen.vertices = std::collections::BTreeSet::from([1]);
        s.ux.hover_panel = "Composition".into();
        s.ux.project_focus = false;

        let snapshot = s.session.snapshot();
        {
            let state = &mut s.authoring.nodes.workflows;
            state.select_bridge_owner(&workflow.id, &effect_id);
            state.preview_frame = 1;
            state.key_lane_rect = Some(Rect::from_min_size(
                egui::pos2(350., 300.),
                egui::vec2(80., 24.),
            ));
            state.key_lane_focus = Some(super::super::workflows_ui::WorkflowKeyFocus {
                session_id: snapshot.session_id,
                revision: snapshot.revision,
                workflow_id: workflow.id.clone(),
                node_id: effect_id.clone(),
                property: "amount".into(),
            });
            state.key_seek = Some(super::super::workflows_ui::WorkflowKeySeek {
                session_id: snapshot.session_id,
                revision: snapshot.revision,
                workflow_id: workflow.id.clone(),
                node_id: effect_id.clone(),
                property: "amount".into(),
                key_time: Time::new(1, 12).unwrap(),
                frame: 1,
            });
            state.key_selection = vec![Time::new(1, 12).unwrap()];
        }

        let context = egui::Context::default();
        let composition_hover = egui::pos2(120., 120.);
        let run = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500., 400.),
                    )),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        let rect = ui.max_rect();
                        let layer = ui.layer_id();
                        studio.ux.viewer_rect = Some(rect);
                        studio.ux.viewer_layer = Some(layer);
                        studio
                            .ux
                            .panel_regions
                            .insert("Composition".into(), (rect, layer));
                        studio.app_shortcuts(&context);
                    });
                },
            );
            output.textures_delta.clear();
        };
        run(&mut s, vec![]);
        let before_key_delete = s.session.snapshot().document;
        let original_points = s.pen.points.clone();
        run(
            &mut s,
            vec![
                egui::Event::PointerMoved(composition_hover),
                egui::Event::Key {
                    key: egui::Key::Delete,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let after_key_delete = s.session.snapshot().document;
        let key_book = wf::read(&after_key_delete).unwrap();
        let key_node = key_book.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap();
        assert!(key_node.effect.as_ref().unwrap().animation["amount"]
            .keys
            .iter()
            .all(|key| !key.time.compare(Time::new(1, 12).unwrap()).is_eq()));
        assert_eq!(s.pen.points, original_points);
        assert_eq!(
            after_key_delete.composition().layers.len(),
            before_key_delete.composition().layers.len()
        );

        run(
            &mut s,
            vec![egui::Event::Key {
                key: egui::Key::Delete,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        s.sync_pen();
        s.pen.vertices = std::collections::BTreeSet::from([1]);
        let after_key_snapshot = s.session.snapshot();
        {
            let state = &mut s.authoring.nodes.workflows;
            state.key_lane_focus = Some(super::super::workflows_ui::WorkflowKeyFocus {
                session_id: after_key_snapshot.session_id,
                revision: after_key_snapshot.revision,
                workflow_id: workflow.id.clone(),
                node_id: effect_id.clone(),
                property: "amount".into(),
            });
            state.key_seek = Some(super::super::workflows_ui::WorkflowKeySeek {
                session_id: after_key_snapshot.session_id,
                revision: after_key_snapshot.revision,
                workflow_id: workflow.id.clone(),
                node_id: effect_id.clone(),
                property: "amount".into(),
                key_time: Time::new(0, 1).unwrap(),
                frame: 0,
            });
            state.key_selection = vec![Time::new(0, 1).unwrap()];
            state.key_lane_rect = Some(Rect::from_min_size(
                egui::pos2(350., 300.),
                egui::vec2(80., 24.),
            ));
        }
        run(
            &mut s,
            vec![
                egui::Event::PointerMoved(composition_hover),
                egui::Event::PointerButton {
                    pos: composition_hover,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(s.authoring.nodes.workflows.key_lane_focus.is_none());
        run(
            &mut s,
            vec![egui::Event::PointerButton {
                pos: composition_hover,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        run(
            &mut s,
            vec![egui::Event::Key {
                key: egui::Key::Delete,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let after_point_delete = s.session.snapshot().document;
        assert!(after_point_delete
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == layer_id));
        assert_eq!(s.pen.points.len(), original_points.len() - 3);
        let final_book = wf::read(&after_point_delete).unwrap();
        let final_effect = final_book.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap();
        assert!(final_effect.animation["amount"]
            .keys
            .iter()
            .any(|key| key.time.compare(Time::new(0, 1).unwrap()).is_eq()));
    }

    #[test]
    fn point_delete_shortcut_removes_vertices_and_never_falls_through_to_layer_delete() {
        let (doc, (layer_id, _)) =
            commit_path_stroke(&editor::blank(), &curve(), None, false, true).unwrap();
        let mut s = studio();
        s.replace_project(doc);
        s.select_layer(&layer_id);
        s.alpha.tool = alpha::Tool::Points;
        s.sync_pen();
        assert_eq!(s.pen.target, Some((layer_id.clone(), None)));
        assert_eq!(s.pen.session, s.session.snapshot().session_id);
        assert_eq!(s.pen.revision, s.session.revision());
        s.pen.selected = Some(1);
        s.pen.vertices = std::collections::BTreeSet::from([1]);
        s.ux.hover_panel = "Composition".into();
        s.ux.project_focus = false;
        let before = s.session.snapshot().document;
        let ctx = egui::Context::default();
        send_path_delete(&mut s, &ctx, egui::Key::Delete);
        let after = s.session.snapshot().document;
        assert_eq!(
            after.composition().layers.len(),
            before.composition().layers.len()
        );
        let path = after
            .assets
            .iter()
            .find(|asset| {
                after
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == layer_id)
                    .and_then(|layer| layer.source.as_ref())
                    == Some(&asset.id)
            })
            .unwrap()
            .path_geometry
            .as_ref()
            .unwrap();
        assert_eq!(path.points.len(), 6);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
        s.history(true);
        assert_eq!(s.session.snapshot().document, after);

        // Deleting from a two-anchor path is consumed by the point editor and
        // cannot accidentally remove the selected layer.
        let two_points = vec![
            [10., 10.],
            [10., 10.],
            [20., 10.],
            [40., 10.],
            [30., 10.],
            [40., 10.],
        ];
        let (minimum, (minimum_id, _)) =
            commit_path_stroke(&editor::blank(), &two_points, None, false, true).unwrap();
        s.replace_project(minimum);
        s.select_layer(&minimum_id);
        s.alpha.tool = alpha::Tool::Points;
        s.sync_pen();
        s.pen.vertices = std::collections::BTreeSet::from([0]);
        let baseline = s.session.snapshot().document;
        send_path_delete(&mut s, &ctx, egui::Key::Backspace);
        assert_eq!(s.session.snapshot().document, baseline);
        assert!(s
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == minimum_id));
        assert_eq!(s.status, "A path needs at least two points");

        // A stale point target also consumes the shortcut without mutating or
        // falling back to deleting the layer.
        s.pen.revision = s.pen.revision.saturating_sub(1);
        send_path_delete(&mut s, &ctx, egui::Key::Delete);
        assert_eq!(s.session.snapshot().document, baseline);
        assert!(s
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == minimum_id));
    }

    #[test]
    fn menu_delete_uses_last_composition_target_and_keeps_timeline_delete_behavior() {
        let two_points = vec![
            [10., 10.],
            [10., 10.],
            [20., 10.],
            [40., 10.],
            [30., 10.],
            [40., 10.],
        ];
        let (doc, (layer_id, _)) =
            commit_path_stroke(&editor::blank(), &two_points, None, false, true).unwrap();
        let mut s = studio();
        s.replace_project(doc);
        s.select_layer(&layer_id);
        s.alpha.tool = alpha::Tool::Points;
        s.sync_pen();
        s.pen.vertices = std::collections::BTreeSet::from([0]);
        s.ux.hover_panel = "Composition".into();
        let before = s.session.snapshot().document;
        let ctx = egui::Context::default();
        let outside_viewer = egui::pos2(600., 450.);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700., 500.),
                )),
                events: vec![egui::Event::PointerMoved(outside_viewer)],
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    s.ux.viewer_rect = Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(300., 300.),
                    ));
                    s.ux.viewer_layer = Some(ui.layer_id());
                    s.dispatch("delete", &ctx);
                });
            },
        );
        output.textures_delta.clear();
        assert_eq!(s.session.snapshot().document, before);
        assert_eq!(s.status, "A path needs at least two points");
        assert!(s
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == layer_id));

        s.status.clear();
        s.ux.hover_panel = "Timeline".into();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700., 500.),
                )),
                events: vec![egui::Event::PointerMoved(outside_viewer)],
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    s.ux.viewer_rect = Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(300., 300.),
                    ));
                    s.ux.viewer_layer = Some(ui.layer_id());
                    s.dispatch("delete", &ctx);
                });
            },
        );
        output.textures_delta.clear();
        let timeline_deleted = s.session.snapshot().document;
        assert_ne!(timeline_deleted, before);
        assert!(timeline_deleted
            .composition()
            .layers
            .iter()
            .all(|layer| layer.id != layer_id));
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

    #[test]
    fn shape_contents_add_reorder_bypass_remove_via_native_inspector_controls() {
        use aetherflow_headless::shape_contents::Operator;
        let mut studio = studio();
        let (doc, source, layer) = aetherflow_headless::shape_contents::create_item_layer(
            &studio.session.snapshot().document, false,
        ).unwrap();
        studio.replace_project(doc.clone());
        studio.select_layer(&layer);
        let ctx = egui::Context::default();
        let frame = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(420., 900.))),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        studio.shape_contents_controls(ui, &source);
                    });
                },
            );
            output.textures_delta.clear();
            output
        };
        let click = |studio: &mut Studio, pos: egui::Pos2| {
            for pressed in [true, false] {
                frame(studio, vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE},
                ]);
            }
            frame(studio, vec![])
        };
        let get = |studio: &Studio| {
            studio.session.snapshot().document.assets.into_iter().find(|a| a.id == source)
                .unwrap().path_geometry.unwrap()
        };
        let original = get(&studio);
        let output = frame(&mut studio, vec![]);
        let output = click(&mut studio, text_center(&output, "+ Add Modifier"));
        let output = click(&mut studio, text_center(&output, "Geometry Transform"));
        assert_eq!(get(&studio).geometry_modifiers.len(), 1);
        let output = click(&mut studio, text_center(&output, "+ Add Modifier"));
        let output = click(&mut studio, text_center(&output, "Trim Path"));
        let two = get(&studio);
        assert_eq!(two.geometry_modifiers.len(), 2);
        assert!(matches!(two.geometry_modifiers[0].operator, Operator::Transform { .. }));
        assert_eq!(two.points, original.points);
        let widget = text_center(&output, "Down");
        let output = click(&mut studio, widget);
        let reordered = get(&studio);
        assert_eq!(reordered.geometry_modifiers[0].id, two.geometry_modifiers[1].id);
        assert_eq!(reordered.geometry_modifiers[1].id, two.geometry_modifiers[0].id);
        let output = click(&mut studio, text_center(&output, "Enabled"));
        assert!(!get(&studio).geometry_modifiers[0].enabled);
        click(&mut studio, text_center(&output, "Remove"));
        assert_eq!(get(&studio).geometry_modifiers.len(), 1);
        studio.history(false);
        assert_eq!(get(&studio).geometry_modifiers.len(), 2);
        assert!(!get(&studio).geometry_modifiers[0].enabled);
        studio.history(false);
        assert_eq!(get(&studio), reordered);
        studio.history(false);
        assert_eq!(get(&studio), two);
    }

    #[test]
    fn native_shape_modifier_key_diamond_and_numeric_edit_at_playhead() {
        use aetherflow_headless::shape_contents::{self as contents,Operator};
        let mut studio=studio();
        let (mut doc,source,layer)=contents::create_item_layer(&studio.session.snapshot().document,false).unwrap();
        contents::append_modifier(doc.assets.iter_mut().find(|a|a.id==source).unwrap().path_geometry.as_mut().unwrap(),Operator::trim());
        studio.replace_project(doc);studio.select_layer(&layer);
        let ctx=egui::Context::default();ctx.all_styles_mut(|s|s.animation_time=0.);
        let frame=|studio:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(580.,900.))),events,..Default::default()},|root|{
                egui::CentralPanel::default().show(root,|ui|studio.shape_contents_controls(ui,&source));
            });out.textures_delta.clear();out
        };
        let click=|studio:&mut Studio,pos:egui::Pos2|{
            for pressed in [true,false]{frame(studio,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}
            frame(studio,vec![])
        };
        let get=|studio:&Studio|studio.session.snapshot().document.assets.into_iter().find(|a|a.id==source).unwrap().path_geometry.unwrap();
        frame(&mut studio,vec![]);let out=frame(&mut studio,vec![]);
        let end=text_center(&out,"End");
        click(&mut studio,text_center_near_y(&out,"◇",end.y));
        let first=get(&studio);assert_eq!(first.geometry_modifiers[0].track("end").unwrap().keys.len(),1);
        studio.frame=12;let out=frame(&mut studio,vec![]);
        let field=number_center(&ctx,&out,"End");
        click(&mut studio,field);
        frame(&mut studio,vec![egui::Event::Text("50".into())]);
        frame(&mut studio,vec![number_key(egui::Key::Enter)]);
        let second=get(&studio);let track=second.geometry_modifiers[0].track("end").unwrap();
        assert_eq!(track.keys.len(),2);assert_eq!(track.keys[1].value,serde_json::json!(50.0));
        assert_eq!(second.geometry_modifiers[0].id,first.geometry_modifiers[0].id);
        assert_eq!(second.points,first.points);
        let saved=studio.session.snapshot().document;
        assert_eq!(Document::parse(&saved.serialize().unwrap()).unwrap(),saved);
        studio.session.undo(studio.session.revision()).unwrap();assert_eq!(get(&studio),first);
        studio.session.redo(studio.session.revision()).unwrap();assert_eq!(get(&studio),second);
    }

    #[test]
    fn native_shape_instance_key_authoring_updates_only_selected_layer_and_reveals_timeline() {
        use aetherflow_headless::shape_contents::{self as contents,Operator};
        let mut studio=studio();
        let (mut doc,source,layer)=contents::create_item_layer(&studio.session.snapshot().document,false).unwrap();
        contents::append_modifier(doc.assets.iter_mut().find(|a|a.id==source).unwrap().path_geometry.as_mut().unwrap(),Operator::trim());
        let (other,Command::ReplaceDocument{document:doc})=editor::centered_instance(&doc,&source).unwrap() else{panic!()};
        let baseline=doc.clone();
        studio.replace_project(doc);studio.select_layer(&layer);
        studio.time_view.zoom=3.;
        let ctx=egui::Context::default();ctx.all_styles_mut(|s|s.animation_time=0.);
        let frame=|studio:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(580.,900.))),events,..Default::default()},|root|{
                egui::CentralPanel::default().show(root,|ui|{
                    let doc=studio.session.snapshot().document;
                    let selected_source=doc.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
                    studio.shape_contents_instance_controls(ui,&selected_source,&layer);
                });
            });out.textures_delta.clear();out
        };
        let click=|studio:&mut Studio,pos:egui::Pos2|{
            for pressed in [true,false]{frame(studio,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}
            frame(studio,vec![])
        };
        let get=|studio:&Studio|studio.session.snapshot().document.composition().layers.iter().find(|l|l.id==layer).unwrap().path_style.as_ref().unwrap().instance_geometry_modifiers.clone().unwrap();
        frame(&mut studio,vec![]);let out=frame(&mut studio,vec![]);
        let end=text_center(&out,"End");
        click(&mut studio,text_center_near_y(&out,"◇",end.y));
        let first=get(&studio);assert_eq!(first[0].track("end").unwrap().keys.len(),1);
        studio.frame=12;let out=frame(&mut studio,vec![]);
        let field=number_center(&ctx,&out,"End");
        click(&mut studio,field);
        frame(&mut studio,vec![egui::Event::Text("50".into())]);
        frame(&mut studio,vec![number_key(egui::Key::Enter)]);
        let second=get(&studio);let track=second[0].track("end").unwrap();
        assert_eq!(track.keys.len(),2);assert_eq!(track.keys[1].value,serde_json::json!(50.0));
        assert_eq!(second[0].id,first[0].id);
        let saved=studio.session.snapshot().document;
        assert_eq!(saved.assets.len(),baseline.assets.len()+1,"one layer-owned source fork; no repeated copies");
        assert_eq!(saved.assets.iter().find(|a|a.id==source),baseline.assets.iter().find(|a|a.id==source),"original Project source unchanged");
        assert!(saved.composition().layers.iter().find(|l|l.id==other).unwrap().path_style.as_ref().unwrap().instance_geometry_modifiers.is_none());
        assert!(studio.expanded_layers.contains(&layer));assert_eq!(studio.timeline_property_filter(&layer),"animated");
        assert_eq!(studio.time_view.zoom,3.);assert_eq!(studio.selected,layer);
        assert_eq!(Document::parse(&saved.serialize().unwrap()).unwrap(),saved);
        studio.session.undo(studio.session.revision()).unwrap();assert_eq!(get(&studio),first);
        studio.session.redo(studio.session.revision()).unwrap();assert_eq!(get(&studio),second);
    }

    #[test]
    fn edit_path_overlay_respects_open_line_and_trimmed_l_without_triangle() {
        use aetherflow_headless::shape_contents::{self as contents,Operator};
        let (mut s,ctx)=(studio(),egui::Context::default());
        for anchors in [vec![[25.,30.],[125.,30.]],vec![[25.,30.],[125.,30.],[125.,130.]]] {
            let points:Vec<_>=anchors.iter().copied().flat_map(|p|[p;3]).collect();
            let (mut doc,(id,_))=commit_path_stroke_with_kind(&editor::blank(),&points,None,false,true,true).unwrap();
            let source=doc.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();
            let geometry=doc.assets.iter_mut().find(|a|a.id==source).unwrap().path_geometry.as_mut().unwrap();
            if anchors.len()==3 {
                contents::append_modifier(geometry,Operator::trim());
                geometry.geometry_modifiers[0].edit_scalar("end",Time::new(0,1).unwrap(),50.,false).unwrap();
            }
            let authored=geometry.points.clone();doc.validate().unwrap();
            s.replace_project(doc.clone());s.select_layer(&id);
            let before=s.session.snapshot().document;
            let layer=s.layer().unwrap();s.edit_pen_path(&layer,None);
            assert_eq!(s.pen.points,authored);assert!(!s.point_path_closed());
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(240.,240.))),..Default::default()},|ui|{
                let d=s.session.snapshot().document;
                s.canvas_authoring(ui,&d,Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(240.,240.)),1.);
            });
            fn curve_count(shape:&egui::Shape)->usize{
                match shape{egui::Shape::Path(p) if p.points.len()==33=>1,egui::Shape::Vec(children)=>children.iter().map(curve_count).sum(),_=>0}
            }
            assert_eq!(out.shapes.iter().map(|shape|curve_count(&shape.shape)).sum::<usize>(),anchors.len()-1,"actual open curve overlay: no false closing edge");
            out.textures_delta.clear();
            assert_eq!(s.session.snapshot().document,before,"opening path editor must not mutate geometry");
        }
        // A real closed contour keeps its closing segment.
        let anchors=[[25.,30.],[125.,30.],[125.,130.]];
        let points:Vec<_>=anchors.into_iter().flat_map(|p|[p;3]).collect();
        let (doc,(id,_))=commit_path_stroke_with_kind(&editor::blank(),&points,None,true,true,true).unwrap();
        s.replace_project(doc);s.select_layer(&id);let layer=s.layer().unwrap();s.edit_pen_path(&layer,None);
        assert!(s.point_path_closed());
    }

    #[test]
    fn edit_path_transform_overlay_and_pointer_drag_match_rendered_coordinate_space(){
        use aetherflow_headless::shape_contents::{self as contents,Operator};
        let points:Vec<_>=[[20.,25.],[90.,25.],[90.,95.]].into_iter().flat_map(|p|[p;3]).collect();
        let (mut doc,(id,_))=commit_path_stroke_with_kind(&editor::blank(),&points,None,false,true,true).unwrap();
        let source=doc.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();
        let geometry=doc.assets.iter_mut().find(|a|a.id==source).unwrap().path_geometry.as_mut().unwrap();
        contents::append_modifier(geometry,Operator::Trim{start:0.,end:75.,offset:0.});
        // Scale X=2 stretches the first leg; rotation after trim moves both
        // visible and untrimmed authored controls together.
        let anchor=geometry.points[0];
        contents::append_modifier(geometry,Operator::Transform{anchor,offset:[0.;2],scale:[2.,1.],rotation:0.});
        let authored=geometry.points.clone();
        doc.validate().unwrap();
        let mut s=studio();s.replace_project(doc.clone());s.select_layer(&id);
        let layer=s.layer().unwrap();s.edit_pen_path(&layer,None);
        let before=s.session.snapshot().document;
        let world=parenting::world(&before,&layer,s.time()).unwrap();
        let expected=|p:[f64;2]|parenting::point(world,[anchor[0]+2.*(p[0]-anchor[0]),p[1]]);
        let to_pos=|p:[f64;2]|egui::pos2(p[0] as f32,p[1] as f32);
        let corner=to_pos(expected(authored[3]));let end=to_pos(expected(authored[6]));
        assert!(corner.x<220. && end.y<220.);
        let ctx=egui::Context::default();
        let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(240.,240.))),..Default::default()},|ui|{
            let d=s.session.snapshot().document;s.canvas_authoring(ui,&d,Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(240.,240.)),1.);
        });
        fn curves(shape:&egui::Shape,out:&mut Vec<Vec<egui::Pos2>>){
            match shape{egui::Shape::Path(p) if p.points.len()==33=>out.push(p.points.clone()),egui::Shape::Vec(children)=>for child in children{curves(child,out)},_=>{}}
        }
        let mut path_lines=vec![];for shape in &out.shapes{curves(&shape.shape,&mut path_lines);}
        assert_eq!(path_lines.len(),2);
        assert!(path_lines[0].last().unwrap().distance(corner)<0.1);
        assert!(path_lines[1][0].distance(corner)<0.1);
        assert!(path_lines[1].last().unwrap().distance(end)<0.1);
        out.textures_delta.clear();
        assert_eq!(s.pen.points,authored);assert_eq!(s.session.snapshot().document,before);
        // Drag the actual transformed corner by 20px horizontally: source
        // delta must be exactly 10px under ScaleX 2, not 20px or a world jump.
        let destination=corner+egui::vec2(20.,0.);
        input(&mut s,&ctx,vec![egui::Event::PointerMoved(corner),button(corner,true)]);
        input(&mut s,&ctx,vec![egui::Event::PointerMoved(destination)]);
        input(&mut s,&ctx,vec![button(destination,false)]);
        let after=s.session.snapshot().document;
        let selected=after.composition().layers.iter().find(|l|l.id==id).unwrap();
        let edited=after.assets.iter().find(|a|Some(&a.id)==selected.source.as_ref()).unwrap().path_geometry.as_ref().unwrap();
        let m=parenting::multiply(parenting::world(&after,selected,s.time()).unwrap(),contents::source_edit_affine(edited,selected,s.time()).unwrap());
        let actual=to_pos(parenting::point(m,edited.points[3]));
        assert!(actual.distance(destination)<0.1,"drag inverse and post-edit rebase must preserve exact screen endpoint");
        assert!((edited.points[3][0]-edited.points[0][0]-(authored[3][0]-authored[0][0]+10.)).abs()<0.01);
        assert_eq!(edited.geometry_modifiers.len(),2);
        assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);
        s.history(false);assert_eq!(s.session.snapshot().document,before);
    }

    #[test]
    fn new_dedicated_pen_line_pivot_is_centered_without_moving_authored_stroke() {
        let points:Vec<_>=[[20.,30.],[120.,30.]].into_iter().flat_map(|p|[p;3]).collect();
        let (doc,(id,_))=commit_path_stroke_with_kind(&editor::blank(),&points,None,false,true,true).unwrap();
        let l=doc.composition().layers.iter().find(|l|l.id==id).unwrap();let t=Time{num:0,den:1};
        let (min,max)=aetherflow_headless::shape_contents::layer_bounds(&doc,l,t).unwrap().unwrap();
        let center=[(min[0]+max[0])*0.5,(min[1]+max[1])*0.5];
        assert_eq!(l.transform.anchor,center);
        assert!((l.position[0]-70.).abs()<0.01&&(l.position[1]-30.).abs()<0.01,"{:?}",l.position);
        assert!(max[1]-min[1]<=2.01);
        assert!((max[0]-min[0]-102.).abs()<0.05);
    }

    #[test]
    fn shape_item_canvas_picking_uses_evaluated_shared_geometry_bounds() {
        use aetherflow_headless::shape_contents::{self as contents, Operator};
        let mut studio = studio();
        let (mut doc, source, layer) = contents::create_item_layer_at(
            &studio.session.snapshot().document, false, [20., 30.], [50., 50.],
        ).unwrap();
        let geometry = doc.assets.iter_mut().find(|a| a.id == source).unwrap().path_geometry.as_mut().unwrap();
        contents::append_modifier(geometry, Operator::Transform {
            anchor: [0., 0.], offset: [80., 0.], scale: [1., 1.], rotation: 0.,
        });
        studio.replace_project(doc.clone());
        let selected = doc.composition().layers.iter().find(|l| l.id == layer).unwrap();
        assert!(studio.hit_layer(&doc, selected, [125., 45.]));
        assert!(!studio.hit_layer(&doc, selected, [45., 45.]));
    }

    #[test]
    fn pen_creation_keeps_legacy_trim_path_3d_plane_and_dedicated_shape_distinct() {
        let before = studio().session.snapshot().document;
        let (legacy, (layer, _)) = commit_path_stroke(&before, &curve(), None, false, true).unwrap();
        let instance = legacy.composition().layers.iter().find(|l| l.id == layer).unwrap();
        assert_eq!(legacy.assets.iter().find(|a| Some(&a.id) == instance.source.as_ref()).unwrap().kind, "solid");
        assert!(aetherflow_headless::scene3d::toggle(&legacy, &[layer], true).is_ok());
        let (dedicated, (layer, _)) = commit_path_stroke_with_kind(&before, &curve(), None, false, true, true).unwrap();
        let instance = dedicated.composition().layers.iter().find(|l| l.id == layer).unwrap();
        assert_eq!(dedicated.assets.iter().find(|a| Some(&a.id) == instance.source.as_ref()).unwrap().kind, "shape");
        assert!(aetherflow_headless::scene3d::toggle(&dedicated, &[layer], true).is_err());
    }

    #[test]
    fn new_open_trim_path_authoring_is_undoable_and_round_trips() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        let (created, (layer_id, _)) =
            commit_path_stroke(&before, &curve(), None, false, true).unwrap();
        let layer = created
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert!(layer.shape.is_none());
        assert!(!layer.path_style.as_ref().unwrap().fill_enabled);
        assert!(
            !created
                .assets
                .iter()
                .find(|asset| asset.id == layer.source.as_deref().unwrap())
                .unwrap()
                .path_geometry
                .as_ref()
                .unwrap()
                .closed
        );
        assert_eq!(
            aetherflow_headless::document::Document::parse(&created.serialize().unwrap()).unwrap(),
            created
        );

        s.replace_project(created.clone());
        let filed = s.session.snapshot().document;
        // The pre-existing editor transaction now files generated sources
        // in Assets. Validate that metadata rather than assuming raw helper
        // output is byte-identical to the complete artist transaction.
        let source = layer.source.as_deref().unwrap();
        let folders = aetherflow_headless::project_folders::project_folders(&filed).unwrap();
        assert!(folders.folders.iter().any(|folder| folder.name == "Assets"
            && folders.memberships.get(source) == Some(&folder.id)));
        let mut creative = filed.clone();
        creative.extensions.remove(aetherflow_headless::project_folders::PROJECT_BROWSER_EXTENSION);
        assert_eq!(creative, created);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
        s.history(true);
        assert_eq!(s.session.snapshot().document, filed);
    }

    #[test]
    fn trim_path_inspector_opens_and_closes_with_cow_render_and_full_undo() {
        let (mut document, (layer_id, _)) =
            commit_path_stroke(&editor::blank(), &curve(), None, false, true).unwrap();
        let mut sibling = document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .clone();
        sibling.id = "path-closure-sibling".into();
        document
            .composition_mut()
            .layer_order
            .push(sibling.id.clone());
        document.composition_mut().layers.push(sibling);
        document.validate().unwrap();

        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        studio.alpha.tool = alpha::Tool::Points;
        studio.sync_pen();
        let ctx = egui::Context::default();
        let before = studio.session.snapshot().document;
        let original_layer = before
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .clone();
        let original_source = original_layer.source.clone().unwrap();
        let original_style = original_layer.path_style.clone().unwrap();
        let original_geometry = before
            .assets
            .iter()
            .find(|asset| asset.id == original_source)
            .unwrap()
            .path_geometry
            .clone()
            .unwrap();
        assert!(!original_geometry.closed);

        let output = stroke_properties(&mut studio, &ctx, vec![]);
        let close = text_center(&output, "Close path");
        click_property_at_width(&mut studio, &ctx, close, 300.);
        let closed = studio.session.snapshot().document;
        let closed_layer = closed
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert_ne!(
            closed_layer.source.as_deref(),
            Some(original_source.as_str())
        );
        assert_eq!(closed_layer.path_style.as_ref(), Some(&original_style));
        assert_eq!(closed_layer.size, original_layer.size);
        assert_eq!(closed_layer.transform, original_layer.transform);
        let closed_geometry = closed
            .assets
            .iter()
            .find(|asset| Some(asset.id.as_str()) == closed_layer.source.as_deref())
            .unwrap()
            .path_geometry
            .as_ref()
            .unwrap();
        assert!(closed_geometry.closed);
        assert_eq!(closed_geometry.points, original_geometry.points);
        assert_eq!(closed_geometry.as_path().unwrap().cubics.len(), 3);
        assert_eq!(original_geometry.as_path().unwrap().cubics.len(), 2);
        let untouched_sibling = closed
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == "path-closure-sibling")
            .unwrap();
        assert_eq!(
            untouched_sibling.source.as_deref(),
            Some(original_source.as_str())
        );
        assert_eq!(
            closed
                .assets
                .iter()
                .find(|asset| asset.id == original_source)
                .unwrap()
                .path_geometry
                .as_ref(),
            Some(&original_geometry)
        );
        let open_pixels = aetherflow_headless::render::at_frame(&before, 0)
            .unwrap()
            .pixels;
        let closed_pixels = aetherflow_headless::render::at_frame(&closed, 0)
            .unwrap()
            .pixels;
        assert_ne!(open_pixels, closed_pixels, "closing adds the seam stroke");
        assert_eq!(
            Document::parse(&closed.serialize().unwrap()).unwrap(),
            closed,
            "closed geometry must survive project save/reopen"
        );

        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, closed);
        studio.sync_pen();

        let output = stroke_properties(&mut studio, &ctx, vec![]);
        let open = text_center(&output, "Open path");
        click_property_at_width(&mut studio, &ctx, open, 300.);
        let reopened = studio.session.snapshot().document;
        let reopened_layer = reopened
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let reopened_geometry = reopened
            .assets
            .iter()
            .find(|asset| Some(asset.id.as_str()) == reopened_layer.source.as_deref())
            .unwrap()
            .path_geometry
            .as_ref()
            .unwrap();
        assert!(!reopened_geometry.closed);
        assert_eq!(reopened_geometry.points, original_geometry.points);
        assert_eq!(reopened_layer.path_style.as_ref(), Some(&original_style));
        assert_eq!(reopened_geometry.as_path().unwrap().cubics.len(), 2);
        assert_eq!(
            Document::parse(&reopened.serialize().unwrap()).unwrap(),
            reopened
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, closed);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, reopened);
    }

    #[test]
    fn trim_path_closure_ignores_cached_point_target_when_select_tool_is_active() {
        let (document, (first_id, _)) =
            commit_path_stroke(&editor::blank(), &curve(), None, false, true).unwrap();
        let (document, (second_id, _)) = commit_path_stroke(
            &document,
            &curve()
                .into_iter()
                .map(|point| [point[0] + 100., point[1] + 100.])
                .collect::<Vec<_>>(),
            None,
            false,
            true,
        )
        .unwrap();
        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&first_id);
        studio.alpha.tool = alpha::Tool::Points;
        studio.sync_pen();
        assert_eq!(
            studio.pen.target,
            Some((first_id.clone(), None)),
            "precondition: first point target is cached"
        );
        studio.alpha.tool = alpha::Tool::Select;
        studio.select_layer(&second_id);
        assert_eq!(
            studio.pen.target,
            Some((first_id.clone(), None)),
            "Selection tool leaves the inactive point target cached"
        );
        let before = studio.session.snapshot().document;
        let ctx = egui::Context::default();
        let output = stroke_properties(&mut studio, &ctx, vec![]);
        let close = text_center(&output, "Close path");
        click_property_at_width(&mut studio, &ctx, close, 300.);
        let after = studio.session.snapshot().document;
        assert_ne!(after, before);
        assert!(studio.alpha.tool == alpha::Tool::Select);
        assert_eq!(
            studio.pen.target,
            Some((first_id.clone(), None)),
            "closure editing must not retarget the inactive point editor"
        );
        let path_closed = |document: &Document, layer_id: &str| {
            let layer = document
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            document
                .assets
                .iter()
                .find(|asset| Some(asset.id.as_str()) == layer.source.as_deref())
                .unwrap()
                .path_geometry
                .as_ref()
                .unwrap()
                .closed
        };
        assert!(!path_closed(&after, &first_id));
        assert!(path_closed(&after, &second_id));
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after);
    }

    #[test]
    fn inspector_mask_move_remaps_duplicate_mask_target_then_clears_on_history() {
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let duplicate = test_mask(
            Shape {
                kind: "bezier".into(),
                points: curve(),
            },
            "add",
        );
        let other = test_mask(
            Shape {
                kind: "rectangle".into(),
                points: vec![[90., 90.], [150., 150.]],
            },
            "subtract",
        );
        document.composition_mut().layers[0].masks =
            vec![duplicate.clone(), duplicate.clone(), other.clone()];
        editor::feature(&mut document, "bezier-paths.v1");
        editor::feature(&mut document, "shape-masks.v1");
        document.validate().unwrap();

        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, Some(1));
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(1))));
        let before = studio.session.snapshot().document;
        let before_points = studio.pen.points.clone();
        let before_selection = (studio.pen.selected, studio.pen.vertices.clone());
        let ctx = egui::Context::default();
        let frame = mask_controls_frame(&mut studio, &ctx, vec![]);
        let row = text_center(&frame, "Mask 2 · bezier");
        let down = text_center_near_y(&frame, "↓", row.y);
        click_mask_control(&mut studio, &ctx, down, false);

        let moved = studio.session.snapshot().document;
        let moved_masks = &moved.composition().layers[0].masks;
        assert_mask_values_eq(moved_masks, &[duplicate.clone(), other, duplicate.clone()]);
        assert_persistent_mask_identities(moved_masks);
        assert_ne!(moved_masks[0].id, moved_masks[1].id);
        assert_ne!(moved_masks[0].id, moved_masks[2].id);
        assert_eq!(moved_masks[0].name.as_deref(), Some("Mask 1"));
        assert_eq!(moved_masks[1].name.as_deref(), Some("Mask 3"));
        assert_eq!(moved_masks[2].name.as_deref(), Some("Mask 2"));
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(2))));
        assert_eq!(
            studio.pen.mask_target_id.as_ref(),
            moved_masks[2].id.as_ref()
        );
        assert_eq!(studio.pen.points, before_points);
        assert_eq!(studio.pen.selected, before_selection.0);
        assert_eq!(studio.pen.vertices, before_selection.1);
        assert_eq!(studio.pen.revision, studio.session.revision());
        assert_eq!(
            Document::parse(&moved.serialize().unwrap()).unwrap(),
            moved,
            "mask order must survive save/reopen"
        );

        studio.session.undo(studio.session.revision()).unwrap();
        studio.sync_pen();
        assert_eq!(studio.session.snapshot().document, before);
        assert!(studio.pen.target.is_none());
        assert!(studio.pen.points.is_empty());
        assert!(studio
            .pen
            .mask_target_suppressed
            .as_ref()
            .is_some_and(|(layer, session)| layer == &layer_id && *session == studio.pen.session));
        studio.session.redo(studio.session.revision()).unwrap();
        studio.sync_pen();
        assert_eq!(studio.session.snapshot().document, moved);
        assert!(studio.pen.target.is_none());
        assert!(studio.pen.points.is_empty());
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, Some(2));
        assert_eq!(studio.pen.target, Some((layer_id, Some(2))));
        assert_eq!(studio.pen.points, before_points);
    }

    #[test]
    fn inspector_mask_move_rebinds_inactive_cache_and_history_never_reuses_index() {
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let first = test_mask(
            Shape {
                kind: "bezier".into(),
                points: curve(),
            },
            "add",
        );
        let second = test_mask(
            Shape {
                kind: "bezier".into(),
                points: curve()
                    .into_iter()
                    .map(|point| [point[0] + 100., point[1] + 100.])
                    .collect(),
            },
            "subtract",
        );
        document.composition_mut().layers[0].masks = vec![first.clone(), second.clone()];
        editor::feature(&mut document, "bezier-paths.v1");
        editor::feature(&mut document, "shape-masks.v1");
        document.validate().unwrap();
        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, Some(0));
        studio.alpha.tool = alpha::Tool::Select;
        let before = studio.session.snapshot().document;
        let before_points = studio.pen.points.clone();
        let ctx = egui::Context::default();
        let output = mask_controls_frame(&mut studio, &ctx, vec![]);
        let row = text_center(&output, "Mask 1 · bezier");
        let down = text_center_near_y(&output, "↓", row.y);
        click_mask_control(&mut studio, &ctx, down, false);

        let moved = studio.session.snapshot().document;
        let moved_masks = &moved.composition().layers[0].masks;
        assert_mask_values_eq(moved_masks, &[second, first]);
        assert_persistent_mask_identities(moved_masks);
        let ids = moved_masks
            .iter()
            .map(|mask| mask.id.clone().unwrap())
            .collect::<Vec<_>>();
        assert_ne!(ids[0], ids[1]);
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(1))));
        assert_eq!(studio.pen.points, before_points);
        assert!(studio.alpha.tool == alpha::Tool::Select);
        studio.session.undo(studio.session.revision()).unwrap();
        studio.sync_pen();
        assert!(studio.pen.target.is_none());
        assert!(studio.pen.points.is_empty());
        studio.alpha.tool = alpha::Tool::Points;
        studio.sync_pen();
        assert_eq!(studio.session.snapshot().document, before);
        assert!(studio.pen.target.is_none());
        assert!(studio.pen.points.is_empty());
        studio.session.redo(studio.session.revision()).unwrap();
        studio.sync_pen();
        assert_eq!(studio.session.snapshot().document, moved);
        assert!(studio.pen.target.is_none());
        assert!(studio.pen.points.is_empty());
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, Some(1));
        assert_eq!(studio.pen.target, Some((layer_id, Some(1))));
    }

    #[test]
    fn identical_mask_move_materializes_identities_and_tracks_selection() {
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let duplicate = test_mask(
            Shape {
                kind: "bezier".into(),
                points: curve(),
            },
            "add",
        );
        document.composition_mut().layers[0].masks = vec![duplicate.clone(), duplicate.clone()];
        editor::feature(&mut document, "bezier-paths.v1");
        editor::feature(&mut document, "shape-masks.v1");
        document.validate().unwrap();

        let mut studio = studio();
        studio.session = Session::new(document).unwrap();
        studio.select_layer(&layer_id);
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, Some(0));
        let before = studio.session.snapshot().document;
        let revision = studio.session.revision();
        let points = studio.pen.points.clone();
        let selected = studio.pen.selected;
        let vertices = studio.pen.vertices.clone();
        let masks = before.composition().layers[0].masks.clone();

        studio.reorder_mask_stack(&layer_id, masks, 0, 1, revision);

        let after = studio.session.snapshot().document;
        assert_ne!(after, before);
        assert_eq!(studio.session.revision(), revision + 1);
        let moved_masks = &after.composition().layers[0].masks;
        assert_mask_values_eq(moved_masks, &[duplicate.clone(), duplicate.clone()]);
        assert_persistent_mask_identities(moved_masks);
        assert!(after
            .required_features
            .iter()
            .any(|feature| { feature == aetherflow_headless::mask_animation::FEATURE_IDENTITIES }));
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(1))));
        assert_eq!(studio.pen.points, points);
        assert_eq!(studio.pen.selected, selected);
        assert_eq!(studio.pen.vertices, vertices);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after);
    }

    #[test]
    fn known_reorder_on_another_layer_preserves_clean_point_selection() {
        let mut document = editor::blank();
        let mask_layer_id = document.composition().layers[0].id.clone();
        let first = test_mask(
            Shape {
                kind: "rectangle".into(),
                points: vec![[10., 10.], [80., 80.]],
            },
            "add",
        );
        let second = test_mask(
            Shape {
                kind: "rectangle".into(),
                points: vec![[40., 40.], [100., 100.]],
            },
            "subtract",
        );
        document.composition_mut().layers[0].masks = vec![first.clone(), second.clone()];
        editor::feature(&mut document, "shape-masks.v1");
        let (document, (path_layer_id, _)) =
            commit_path_stroke(&document, &curve(), None, false, true).unwrap();
        document.validate().unwrap();

        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&path_layer_id);
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, None);
        studio.pen.selected = Some(2);
        studio.pen.vertices.clear();
        studio.pen.vertices.insert(2);
        let target_before = studio.pen.target.clone();
        let points_before = studio.pen.points.clone();
        let selected_before = studio.pen.selected;
        let vertices_before = studio.pen.vertices.clone();
        let expected_revision = studio.session.revision();
        let masks = studio
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == mask_layer_id)
            .unwrap()
            .masks
            .clone();

        studio.reorder_mask_stack(&mask_layer_id, masks, 0, 1, expected_revision);

        assert_eq!(studio.session.revision(), expected_revision + 1);
        assert_eq!(studio.pen.target, target_before);
        assert_eq!(studio.pen.points, points_before);
        assert_eq!(studio.pen.selected, selected_before);
        assert_eq!(studio.pen.vertices, vertices_before);
        assert_eq!(studio.pen.revision, studio.session.revision());
        studio.sync_pen();
        assert_eq!(studio.pen.target, target_before);
        assert_eq!(studio.pen.selected, selected_before);
        assert_eq!(studio.pen.vertices, vertices_before);
    }

    #[test]
    fn inactive_stale_mask_witness_is_not_advanced_by_another_layer_reorder() {
        let mut document = editor::blank();
        let first_layer_id = document.composition().layers[0].id.clone();
        let first_mask = test_mask(
            Shape {
                kind: "bezier".into(),
                points: curve(),
            },
            "add",
        );
        let second_mask = test_mask(
            Shape {
                kind: "bezier".into(),
                points: curve()
                    .into_iter()
                    .map(|point| [point[0] + 90., point[1] + 80.])
                    .collect(),
            },
            "subtract",
        );
        document.composition_mut().layers[0].masks = vec![first_mask.clone(), second_mask.clone()];
        let mut second_layer = document.composition().layers[0].clone();
        second_layer.id = "mask-reorder-other-layer".into();
        second_layer.name = "Other mask stack".into();
        second_layer.masks = vec![
            test_mask(
                Shape {
                    kind: "rectangle".into(),
                    points: vec![[12., 12.], [50., 50.]],
                },
                "add",
            ),
            test_mask(
                Shape {
                    kind: "rectangle".into(),
                    points: vec![[60., 60.], [100., 100.]],
                },
                "subtract",
            ),
        ];
        let second_layer_id = second_layer.id.clone();
        document
            .composition_mut()
            .layer_order
            .push(second_layer_id.clone());
        document.composition_mut().layers.push(second_layer);
        editor::feature(&mut document, "bezier-paths.v1");
        editor::feature(&mut document, "shape-masks.v1");
        document.validate().unwrap();

        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&first_layer_id);
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, Some(0));
        let first_stack = studio
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == first_layer_id)
            .unwrap()
            .masks
            .clone();
        studio.reorder_mask_stack(
            &first_layer_id,
            first_stack,
            0,
            1,
            studio.session.revision(),
        );
        assert_eq!(studio.pen.target, Some((first_layer_id.clone(), Some(1))));
        studio.alpha.tool = alpha::Tool::Select;

        studio
            .session
            .apply(
                studio.session.revision(),
                &[aetherflow_headless::session::Command::Property {
                    layer: second_layer_id.clone(),
                    property: "opacity".into(),
                    value: serde_json::json!(0.8),
                }],
            )
            .unwrap();
        let second_stack = studio
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == second_layer_id)
            .unwrap()
            .masks
            .clone();
        studio.reorder_mask_stack(
            "mask-reorder-other-layer",
            second_stack,
            0,
            1,
            studio.session.revision(),
        );

        studio.alpha.tool = alpha::Tool::Points;
        studio.sync_pen();
        assert!(studio.pen.target.is_none());
        assert!(studio.pen.points.is_empty());
        assert!(studio
            .pen
            .mask_target_suppressed
            .as_ref()
            .is_some_and(
                |(layer_id, session)| layer_id == &first_layer_id && *session == studio.pen.session
            ));
    }

    #[test]
    fn timeline_mask_row_selects_path_and_refuses_dirty_switch_until_commit_undo() {
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let first = test_mask(
            Shape {
                kind: "bezier".into(),
                points: curve(),
            },
            "add",
        );
        let second = test_mask(
            Shape {
                kind: "rectangle".into(),
                points: vec![[90., 90.], [150., 150.]],
            },
            "subtract",
        );
        document.composition_mut().layers[0].masks = vec![first, second];
        editor::feature(&mut document, "bezier-paths.v1");
        editor::feature(&mut document, "shape-masks.v1");
        editor::materialize_sources(&mut document).unwrap();
        document.validate().unwrap();
        let before = document.clone();
        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        studio.expanded_layers.insert(layer_id.clone());
        let ctx = egui::Context::default();
        let initial = timeline_masks_frame(&mut studio, &ctx, vec![]);
        if !has_text(&initial, "Mask 1 · bezier") {
            click_mask_control(&mut studio, &ctx, text_center(&initial, "Masks · 2"), true);
        }
        let frame = timeline_masks_frame(&mut studio, &ctx, vec![]);
        let arrow = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Mask 1 · bezier" => Some(
                    egui::pos2(text.pos.x - 10., text.pos.y + text.galley.size().y * 0.5),
                ),
                _ => None,
            })
            .unwrap();
        click_mask_control(&mut studio, &ctx, arrow, true);
        assert!(
            studio.pen.target.is_none(),
            "disclosure arrow only expands controls"
        );
        let frame = timeline_masks_frame(&mut studio, &ctx, vec![]);
        click_mask_control(
            &mut studio,
            &ctx,
            text_center(&frame, "Mask 1 · bezier"),
            true,
        );
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(0))));
        let authored = studio.pen.points.clone();
        studio.pen.points[0][0] += 7.0;
        let dirty = studio.pen.points.clone();
        let frame = timeline_masks_frame(&mut studio, &ctx, vec![]);
        click_mask_control(
            &mut studio,
            &ctx,
            text_center(&frame, "Mask 2 · rectangle"),
            true,
        );
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(0))));
        assert_eq!(
            studio.pen.points, dirty,
            "a refused selection must preserve the draft"
        );
        assert!(studio.status.contains("Finish or discard"));
        assert_eq!(studio.session.snapshot().document, before);
        let inspector = mask_controls_frame(&mut studio, &ctx, vec![]);
        click_mask_control(
            &mut studio,
            &ctx,
            text_center(&inspector, "Mask 2 · rectangle"),
            false,
        );
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(0))));
        assert_eq!(
            studio.pen.points, dirty,
            "Properties also protects the current draft"
        );

        studio.pen.points = authored;
        let frame = timeline_masks_frame(&mut studio, &ctx, vec![]);
        click_mask_control(
            &mut studio,
            &ctx,
            text_center(&frame, "Mask 2 · rectangle"),
            true,
        );
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(1))));
        studio.alpha.tool = alpha::Tool::Select;
        studio.pen = State::default();
        let inspector = mask_controls_frame(&mut studio, &ctx, vec![]);
        click_mask_control(
            &mut studio,
            &ctx,
            text_center(&inspector, "Mask 2 · rectangle"),
            false,
        );
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(1))));
        let frame = timeline_masks_frame(&mut studio, &ctx, vec![]);
        click_mask_control(
            &mut studio,
            &ctx,
            text_center(&frame, "Mask 1 · bezier"),
            true,
        );
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(0))));
        studio.pen.points[0][0] += 7.0;
        assert!(studio.commit_pen());
        let committed = studio.session.snapshot().document;
        assert_ne!(committed, before);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, committed);
    }

    #[test]
    fn duplicate_mask_preserves_all_values_selects_copy_and_undo_redo_is_safe() {
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let mut source = test_mask(
            Shape {
                kind: "bezier".into(),
                points: curve(),
            },
            "difference",
        );
        source.inverted = true;
        source.enabled = false;
        source.opacity = 0.37;
        source.feather = 12.5;
        source.expansion = -4.25;
        let other = test_mask(
            Shape {
                kind: "rectangle".into(),
                points: vec![[80., 90.], [150., 160.]],
            },
            "subtract",
        );
        document.composition_mut().layers[0].masks = vec![source.clone(), other.clone()];
        editor::feature(&mut document, "bezier-paths.v1");
        editor::feature(&mut document, "shape-masks.v1");
        document.validate().unwrap();

        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        let before = studio.session.snapshot().document;
        let session = studio.session.snapshot().session_id;
        let revision = studio.session.revision();
        studio.edit_mask_stack(
            &layer_id,
            &before.composition().layers[0].masks,
            0,
            true,
            session,
            revision,
        );

        let duplicated = studio.session.snapshot().document;
        let duplicated_masks = &duplicated.composition().layers[0].masks;
        assert_mask_values_eq(duplicated_masks, &[source.clone(), source.clone(), other]);
        assert_persistent_mask_identities(duplicated_masks);
        assert_ne!(duplicated_masks[0].id, duplicated_masks[1].id);
        assert_eq!(duplicated_masks[0].name.as_deref(), Some("Mask 1"));
        assert_eq!(duplicated_masks[1].name.as_deref(), Some("Mask 1 copy"));
        assert_eq!(duplicated_masks[2].name.as_deref(), Some("Mask 2"));
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(1))));
        assert_eq!(
            studio.pen.points,
            shape_editor_points(&source.shape).unwrap()
        );
        assert_eq!(studio.pen.revision, studio.session.revision());
        assert!(studio.pen.mask_reorder_guard.as_ref().is_some_and(
            |(guard_layer, guard_session, guard_revision)| {
                guard_layer == &layer_id
                    && *guard_session == session
                    && *guard_revision == studio.session.revision()
            }
        ));

        studio.session.undo(studio.session.revision()).unwrap();
        studio.sync_pen();
        assert_eq!(studio.session.snapshot().document, before);
        assert!(
            studio.pen.target.is_none(),
            "undo must not retarget old mask index"
        );
        studio.session.redo(studio.session.revision()).unwrap();
        studio.sync_pen();
        assert_eq!(studio.session.snapshot().document, duplicated);
        assert!(
            studio.pen.target.is_none(),
            "redo waits for explicit path selection"
        );
    }

    #[test]
    fn remove_mask_remaps_later_target_and_clears_removed_target_without_retargeting() {
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let first = test_mask(
            Shape {
                kind: "bezier".into(),
                points: curve(),
            },
            "add",
        );
        let second = test_mask(
            Shape {
                kind: "bezier".into(),
                points: curve()
                    .into_iter()
                    .map(|p| [p[0] + 40., p[1] + 30.])
                    .collect(),
            },
            "subtract",
        );
        let third = test_mask(
            Shape {
                kind: "bezier".into(),
                points: curve()
                    .into_iter()
                    .map(|p| [p[0] + 90., p[1] + 70.])
                    .collect(),
            },
            "difference",
        );
        document.composition_mut().layers[0].masks =
            vec![first.clone(), second.clone(), third.clone()];
        editor::feature(&mut document, "bezier-paths.v1");
        editor::feature(&mut document, "shape-masks.v1");
        document.validate().unwrap();
        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, Some(2));
        let points = studio.pen.points.clone();

        let before = studio.session.snapshot().document;
        let session = studio.session.snapshot().session_id;
        let revision = studio.session.revision();
        studio.edit_mask_stack(
            &layer_id,
            &before.composition().layers[0].masks,
            1,
            false,
            session,
            revision,
        );
        let after_middle_removal_document = studio.session.snapshot().document;
        let after_middle_removal = &after_middle_removal_document.composition().layers[0].masks;
        assert_mask_values_eq(after_middle_removal, &[first.clone(), third.clone()]);
        assert_persistent_mask_identities(after_middle_removal);
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(1))));
        assert_eq!(studio.pen.points, points);

        let middle_removed = after_middle_removal_document;
        let revision = studio.session.revision();
        studio.edit_mask_stack(
            &layer_id,
            &middle_removed.composition().layers[0].masks,
            1,
            false,
            session,
            revision,
        );
        let after_second_removal_document = studio.session.snapshot().document;
        let after_second_removal = &after_second_removal_document.composition().layers[0].masks;
        assert_mask_values_eq(after_second_removal, std::slice::from_ref(&first));
        assert_persistent_mask_identities(after_second_removal);
        assert!(studio.pen.target.is_none());
        assert!(studio.pen.points.is_empty());
        assert!(studio.pen.mask_target_suppressed.as_ref().is_some_and(
            |(suppressed_layer, suppressed_session)| suppressed_layer == &layer_id
                && *suppressed_session == session
        ));

        let selected_removed = studio.session.snapshot().document;
        let revision = studio.session.revision();
        studio.edit_mask_stack(
            &layer_id,
            &selected_removed.composition().layers[0].masks,
            0,
            false,
            session,
            revision,
        );
        assert!(studio.session.snapshot().document.composition().layers[0]
            .masks
            .is_empty());
        let final_removed = studio.session.snapshot().document;
        studio.session.undo(studio.session.revision()).unwrap();
        studio.sync_pen();
        assert_eq!(studio.session.snapshot().document, selected_removed);
        assert!(
            studio.pen.target.is_none(),
            "undo of removal must not retarget a mask"
        );
        studio.session.redo(studio.session.revision()).unwrap();
        studio.sync_pen();
        assert_eq!(studio.session.snapshot().document, final_removed);
        assert!(studio.pen.target.is_none());
    }

    #[test]
    fn mask_stack_actions_refuse_dirty_other_layer_shape_draft_and_wrong_session() {
        let mut document = editor::blank();
        let target_id = document.composition().layers[0].id.clone();
        let mut other_layer = document.composition().layers[0].clone();
        other_layer.id = "mask-draft-layer".into();
        other_layer.shape = Some(Shape {
            kind: "bezier".into(),
            points: curve(),
        });
        document.composition_mut().layers[0].masks = vec![test_mask(
            Shape {
                kind: "rectangle".into(),
                points: vec![[10., 10.], [100., 100.]],
            },
            "add",
        )];
        document.composition_mut().layers.push(other_layer.clone());
        document
            .composition_mut()
            .layer_order
            .push(other_layer.id.clone());
        editor::feature(&mut document, "bezier-paths.v1");
        editor::feature(&mut document, "shape-masks.v1");
        document.validate().unwrap();
        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&other_layer.id);
        let target = studio.layer().unwrap();
        studio.edit_pen_path(&target, None);
        assert_eq!(studio.pen.target, Some((other_layer.id.clone(), None)));
        studio.pen.points[0][0] += 8.;
        let dirty_points = studio.pen.points.clone();
        let before = studio.session.snapshot().document;
        let revision = studio.session.revision();
        let session = studio.session.snapshot().session_id;
        let masks = before
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == target_id)
            .unwrap()
            .masks
            .clone();
        studio.edit_mask_stack(&target_id, &masks, 0, true, session, revision);
        assert_eq!(studio.session.snapshot().document, before);
        assert_eq!(studio.pen.target, Some((other_layer.id.clone(), None)));
        assert_eq!(studio.pen.points, dirty_points);
        assert!(studio.status.contains("unsaved edits"));

        studio.pen = State::default();
        studio.edit_mask_stack(
            &target_id,
            &masks,
            0,
            true,
            session.wrapping_add(1),
            revision,
        );
        assert_eq!(studio.session.snapshot().document, before);
        assert!(studio.status.contains("document changed"));
    }

    #[test]
    fn duplicate_mask_refuses_stack_limit_and_stale_revision() {
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        let mask = test_mask(
            Shape {
                kind: "rectangle".into(),
                points: vec![[10., 10.], [100., 100.]],
            },
            "add",
        );
        document.composition_mut().layers[0].masks = vec![mask; 32];
        editor::feature(&mut document, "shape-masks.v1");
        document.validate().unwrap();
        let mut studio = studio();
        studio.replace_project(document);
        let before = studio.session.snapshot().document;
        let session = studio.session.snapshot().session_id;
        let revision = studio.session.revision();
        studio.edit_mask_stack(
            &layer_id,
            &before.composition().layers[0].masks,
            0,
            true,
            session,
            revision,
        );
        assert_eq!(studio.session.snapshot().document, before);
        assert!(studio.status.contains("limit is 32"));

        studio
            .session
            .apply(
                studio.session.revision(),
                &[aetherflow_headless::session::Command::Property {
                    layer: layer_id.clone(),
                    property: "opacity".into(),
                    value: serde_json::json!(0.75),
                }],
            )
            .unwrap();
        let after_unrelated_edit = studio.session.snapshot().document;
        let current_revision = studio.session.revision();
        studio.edit_mask_stack(
            &layer_id,
            &before.composition().layers[0].masks,
            0,
            false,
            session,
            revision,
        );
        assert_eq!(studio.session.revision(), current_revision);
        assert_eq!(studio.session.snapshot().document, after_unrelated_edit);
        assert!(studio.status.contains("document changed"));
    }

    #[test]
    fn properties_mask_context_menu_duplicates_mask() {
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        document.composition_mut().layers[0].masks = vec![
            test_mask(
                Shape {
                    kind: "bezier".into(),
                    points: curve(),
                },
                "add",
            ),
            test_mask(
                Shape {
                    kind: "rectangle".into(),
                    points: vec![[90., 90.], [150., 150.]],
                },
                "subtract",
            ),
        ];
        editor::feature(&mut document, "bezier-paths.v1");
        editor::feature(&mut document, "shape-masks.v1");
        document.validate().unwrap();
        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        let ctx = egui::Context::default();

        let frame = mask_controls_frame(&mut studio, &ctx, vec![]);
        let menu = context_click_mask_row(
            &mut studio,
            &ctx,
            text_center(&frame, "Mask 1 · bezier"),
            false,
        );
        assert!(
            has_text(&menu, "Duplicate mask"),
            "context menu labels: {:?}",
            menu.shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        );
        click_mask_control(
            &mut studio,
            &ctx,
            text_center(&menu, "Duplicate mask"),
            false,
        );
        assert_eq!(
            studio.session.snapshot().document.composition().layers[0]
                .masks
                .len(),
            3
        );
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(1))));
    }

    #[test]
    fn mask_occlusion_toggle_preserves_mode_and_animation_single_undo() {
        let mut document=editor::blank();let layer_id=document.composition().layers[0].id.clone();
        let mut first=test_mask(Shape{kind:"rectangle".into(),points:vec![[20.,20.],[80.,80.]]},"difference");first.id=Some("blocker".into());first.name=Some("Blocker".into());
        let mut other=test_mask(Shape{kind:"rectangle".into(),points:vec![[90.,90.],[150.,150.]]},"add");other.id=Some("screen".into());other.name=Some("Screen".into());
        document.composition_mut().layers[0].masks=vec![first,other];
        for feature in ["shape-masks.v1",aetherflow_headless::mask_animation::FEATURE_IDENTITIES]{editor::feature(&mut document,feature);}
        document.validate().unwrap();let mut studio=studio();studio.replace_project(document);studio.select_layer(&layer_id);
        let ctx=egui::Context::default();ctx.all_styles_mut(|s|s.animation_time=0.);
        let before=studio.session.snapshot().document;
        let out=mask_controls_frame(&mut studio,&ctx,vec![]);
        let text=text_center(&out,"Blocker · rectangle");
        let font=egui::TextStyle::Button.resolve(&ctx.style_of(ctx.theme()));
        let w=ctx.fonts_mut(|fonts|fonts.layout_no_wrap("Blocker · rectangle".into(),font,Color32::WHITE).size().x);
        let disclosure=egui::pos2(text.x-w*0.5-14.,text.y);
        click_mask_control(&mut studio,&ctx,disclosure,false);
        let out=mask_controls_frame(&mut studio,&ctx,vec![]);
        click_mask_control(&mut studio,&ctx,text_center(&out,"Occlusion"),false);
        let changed=studio.session.snapshot().document;let l=changed.composition().layers.iter().find(|l|l.id==layer_id).unwrap();
        assert!(l.masks[0].is_occlusion());assert_eq!(l.masks[0].ordinary_mode(),"difference");
        let old=before.composition().layers.iter().find(|l|l.id==layer_id).unwrap();
        assert_eq!(l.masks[1],old.masks[1]);assert_eq!(l.tracks,old.tracks);
        assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        studio.session.undo(studio.session.revision()).unwrap();assert_eq!(studio.session.snapshot().document,before);
        studio.session.redo(studio.session.revision()).unwrap();assert_eq!(studio.session.snapshot().document,changed);
        let out=mask_controls_frame(&mut studio,&ctx,vec![]);
        click_mask_control(&mut studio,&ctx,text_center(&out,"Occlusion"),false);
        let restored=studio.session.snapshot().document;
        assert_eq!(restored.composition().layers.iter().find(|l|l.id==layer_id).unwrap().masks,old.masks);
    }

    #[test]
    fn timeline_mask_move_changes_noncommutative_stack_with_expected_coverage() {
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        document.composition_mut().layers[0].masks = vec![
            test_mask(
                Shape {
                    kind: "rectangle".into(),
                    points: vec![[20., 20.], [100., 100.]],
                },
                "add",
            ),
            test_mask(
                Shape {
                    kind: "rectangle".into(),
                    points: vec![[60., 60.], [160., 160.]],
                },
                "subtract",
            ),
        ];
        editor::feature(&mut document, "shape-masks.v1");
        document.validate().unwrap();
        let unmasked = {
            let mut base = document.clone();
            base.composition_mut().layers[0].masks.clear();
            aetherflow_headless::render::at_frame(&base, 0).unwrap()
        };
        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        studio.expanded_layers.insert(layer_id.clone());
        let ctx = egui::Context::default();
        let first = timeline_masks_frame(&mut studio, &ctx, vec![]);
        let mask_row_label = "Mask 1 · rectangle";
        if !has_text(&first, mask_row_label) {
            let masks_header = text_center(&first, "Masks · 2");
            click_mask_control(&mut studio, &ctx, masks_header, true);
        }
        let expanded = timeline_masks_frame(&mut studio, &ctx, vec![]);
        assert!(
            has_text(&expanded, mask_row_label),
            "mask rows should be visible after expanding the actual Timeline disclosure; visible text: {:?}",
            rendered_texts(&expanded)
        );
        let row = text_center(&expanded, mask_row_label);
        let down = text_center_near_y(&expanded, "↓", row.y);
        let before = studio.session.snapshot().document;
        click_mask_control(&mut studio, &ctx, down, true);

        let after = studio.session.snapshot().document;
        let moved_layer = after
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert_eq!(moved_layer.masks[0].mode, "subtract");
        assert_eq!(moved_layer.masks[1].mode, "add");
        let before_frame = aetherflow_headless::render::at_frame(&before, 0).unwrap();
        let after_frame = aetherflow_headless::render::at_frame(&after, 0).unwrap();
        let pixel = 130usize * after_frame.width as usize + 130;
        assert_eq!(
            before_frame.pixels[pixel],
            [0.0, 0.0, 0.0, 0.0],
            "the B-only region is cut out by the second subtract mask before reordering"
        );
        assert_eq!(
            after_frame.pixels[pixel], unmasked.pixels[pixel],
            "after moving subtract first, its B-only region is fully covered as the first mask"
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after);
    }

    #[test]
    fn mask_reorder_refuses_dirty_or_stale_point_drafts() {
        let mut document = editor::blank();
        let layer_id = document.composition().layers[0].id.clone();
        document.composition_mut().layers[0].masks = vec![
            test_mask(
                Shape {
                    kind: "bezier".into(),
                    points: curve(),
                },
                "add",
            ),
            test_mask(
                Shape {
                    kind: "bezier".into(),
                    points: curve()
                        .into_iter()
                        .map(|point| [point[0] + 100., point[1] + 100.])
                        .collect(),
                },
                "subtract",
            ),
        ];
        editor::feature(&mut document, "bezier-paths.v1");
        editor::feature(&mut document, "shape-masks.v1");
        document.validate().unwrap();
        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        let layer = studio.layer().unwrap();
        studio.edit_pen_path(&layer, Some(0));
        let before = studio.session.snapshot().document;
        let masks = before
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .masks
            .clone();
        studio.pen.points[0][0] += 1.;
        let stale_revision = studio.session.revision();
        studio.reorder_mask_stack(&layer_id, masks.clone(), 0, 1, stale_revision);
        assert_eq!(studio.session.snapshot().document, before);
        assert_eq!(studio.pen.target, Some((layer_id.clone(), Some(0))));
        assert_ne!(
            studio.pen.points,
            shape_editor_points(&masks[0].shape).unwrap()
        );

        studio.pen.points = shape_editor_points(&masks[0].shape).unwrap();
        let mut same_frame_changed_masks = masks.clone();
        same_frame_changed_masks[0].opacity = 0.5;
        let unchanged_revision = studio.session.revision();
        let unchanged_document = studio.session.snapshot().document;
        studio.reorder_mask_stack(
            &layer_id,
            same_frame_changed_masks,
            0,
            1,
            unchanged_revision,
        );
        assert_eq!(studio.session.revision(), unchanged_revision);
        assert_eq!(studio.session.snapshot().document, unchanged_document);
        assert!(studio.status.contains("mask values changed"));

        studio
            .session
            .apply(
                studio.session.revision(),
                &[aetherflow_headless::session::Command::Property {
                    layer: layer_id.clone(),
                    property: "opacity".into(),
                    value: serde_json::json!(0.75),
                }],
            )
            .unwrap();
        let after_unrelated_edit = studio.session.snapshot().document;
        let changed_revision = studio.session.revision();
        studio.reorder_mask_stack(&layer_id, masks, 0, 1, stale_revision);
        assert_eq!(studio.session.revision(), changed_revision);
        assert_eq!(studio.session.snapshot().document, after_unrelated_edit);
        assert_eq!(studio.pen.target, Some((layer_id, Some(0))));
        assert!(studio.status.contains("document changed"));
    }

    #[test]
    fn trim_path_stroke_controls_edit_persist_and_undo_as_full_documents() {
        let mut studio = studio();
        let (document, (layer_id, _)) =
            commit_path_stroke(&editor::blank(), &curve(), None, false, true).unwrap();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        let before = studio.session.snapshot().document;
        let layer_color = studio.layer().unwrap().color_linear;
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);

        let initial = stroke_properties_at_width(&mut studio, &ctx, vec![], 220.);
        for shape in &initial.shapes {
            if let egui::Shape::Text(text) = &shape.shape {
                if ["Width", "Color", "Layer color", "Cap", "round", "Join"]
                    .contains(&text.galley.text())
                {
                    assert!(
                        text.pos.x + text.galley.size().x <= 220.,
                        "{} control text overflows a 220 px inspector",
                        text.galley.text()
                    );
                }
            }
        }
        assert!(!initial.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::Shape::Text(text) if text.galley.text() == "Miter limit"
        )));
        let color_y = text_center(&initial, "Color").y;
        click_property_at_width(
            &mut studio,
            &ctx,
            text_center(&initial, "Layer color"),
            220.,
        );
        let open_color_menu = stroke_properties_at_width(&mut studio, &ctx, vec![], 220.);
        let custom = text_center_near_y(&open_color_menu, "Custom", color_y + 34.);
        click_property_at_width(&mut studio, &ctx, custom, 220.);
        let after_custom = studio.session.snapshot().document;
        assert_eq!(
            path_style_for(&after_custom, &layer_id).stroke.color_linear,
            Some(layer_color),
            "Custom starts with the current layer color"
        );
        let custom_rows = stroke_properties_at_width(&mut studio, &ctx, vec![], 220.);
        assert!(custom_rows.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::Shape::Text(text) if text.galley.text() == "Opacity"
        )));

        click_property_at_width(&mut studio, &ctx, text_center(&custom_rows, "Custom"), 220.);
        let open_inherited_menu = stroke_properties_at_width(&mut studio, &ctx, vec![], 220.);
        let inherited = text_center_near_y(&open_inherited_menu, "Layer color", color_y + 34.);
        click_property_at_width(&mut studio, &ctx, inherited, 220.);
        let after_inherited = studio.session.snapshot().document;
        assert_eq!(
            path_style_for(&after_inherited, &layer_id)
                .stroke
                .color_linear,
            None,
            "Layer color mode restores the inherited-color sentinel"
        );

        let cap_row = stroke_properties_at_width(&mut studio, &ctx, vec![], 220.);
        let cap_y = text_center(&cap_row, "Cap").y;
        click_property_at_width(
            &mut studio,
            &ctx,
            text_center_near_y(&cap_row, "round", cap_y),
            220.,
        );
        let cap_menu = stroke_properties_at_width(&mut studio, &ctx, vec![], 220.);
        click_property_at_width(
            &mut studio,
            &ctx,
            text_center_near_y(&cap_menu, "butt", cap_y + 34.),
            220.,
        );
        let after_cap = studio.session.snapshot().document;
        assert_eq!(path_style_for(&after_cap, &layer_id).stroke.cap, "butt");

        let join_row = stroke_properties_at_width(&mut studio, &ctx, vec![], 220.);
        let join_y = text_center(&join_row, "Join").y;
        click_property_at_width(
            &mut studio,
            &ctx,
            text_center_near_y(&join_row, "round", join_y),
            220.,
        );
        let join_menu = stroke_properties_at_width(&mut studio, &ctx, vec![], 220.);
        click_property_at_width(
            &mut studio,
            &ctx,
            text_center_near_y(&join_menu, "miter", join_y + 34.),
            220.,
        );
        let after_miter = studio.session.snapshot().document;
        assert_eq!(path_style_for(&after_miter, &layer_id).stroke.join, "miter");
        let miter_controls = stroke_properties_at_width(&mut studio, &ctx, vec![], 220.);
        assert!(miter_controls.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::Shape::Text(text) if text.galley.text() == "Miter limit"
        )));
        for shape in &miter_controls.shapes {
            if let egui::Shape::Text(text) = &shape.shape {
                if ["Join", "miter", "Miter limit"].contains(&text.galley.text()) {
                    assert!(
                        text.pos.x + text.galley.size().x <= 220.,
                        "{} control text overflows a 220 px inspector",
                        text.galley.text()
                    );
                }
            }
        }

        let join_row = stroke_properties_at_width(&mut studio, &ctx, vec![], 220.);
        let join_y = text_center(&join_row, "Join").y;
        click_property_at_width(
            &mut studio,
            &ctx,
            text_center_near_y(&join_row, "miter", join_y),
            220.,
        );
        let join_menu = stroke_properties_at_width(&mut studio, &ctx, vec![], 220.);
        click_property_at_width(
            &mut studio,
            &ctx,
            text_center_near_y(&join_menu, "bevel", join_y + 34.),
            220.,
        );
        let after_join = studio.session.snapshot().document;
        assert_eq!(path_style_for(&after_join, &layer_id).stroke.join, "bevel");
        assert!(!stroke_properties(&mut studio, &ctx, vec![])
            .shapes
            .iter()
            .any(|shape| matches!(
                &shape.shape,
                egui::Shape::Text(text) if text.galley.text() == "Miter limit"
            )));
        let reopened = Document::parse(&after_join.serialize().unwrap()).unwrap();
        assert_eq!(reopened, after_join);

        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_miter);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_cap);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_inherited);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_custom);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_custom);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_inherited);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_cap);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_miter);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_join);
    }

    #[test]
    fn trim_path_numeric_fields_commit_enter_tab_and_focus_loss_atomically() {
        let (mut document, (layer_id, _)) =
            commit_path_stroke(&editor::blank(), &curve(), None, false, true).unwrap();
        {
            let layer = document
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            let style = layer.path_style.as_mut().unwrap();
            style.stroke.color_linear = Some([0.1, 0.2, 0.3, 1.]);
            style.stroke.join = "miter".into();
        }
        document.validate().unwrap();
        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);

        let before_width = studio.session.snapshot().document;
        type_number_at_width(&mut studio, &ctx, "Width", "6.5", 360.);
        let staged_width = studio.session.snapshot().document;
        assert_eq!(staged_width, before_width, "typing is staged until Enter");
        stroke_properties_at_width(&mut studio, &ctx, vec![number_key(egui::Key::Enter)], 360.);
        let after_width = studio.session.snapshot().document;
        assert_eq!(path_style_for(&after_width, &layer_id).stroke.width, 6.5);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before_width);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_width);

        let before_opacity = studio.session.snapshot().document;
        type_number_at_width(&mut studio, &ctx, "Opacity", "42", 360.);
        stroke_properties_at_width(&mut studio, &ctx, vec![number_key(egui::Key::Tab)], 360.);
        let after_opacity = studio.session.snapshot().document;
        assert_eq!(
            path_style_for(&after_opacity, &layer_id)
                .stroke
                .color_linear
                .unwrap()[3],
            0.42
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before_opacity);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_opacity);

        let before_miter = studio.session.snapshot().document;
        // Tab from Opacity deliberately focuses the next Number widget, Miter
        // limit, so type into that already-open field instead of clicking it.
        stroke_properties_at_width(
            &mut studio,
            &ctx,
            vec![egui::Event::Text("2.5".into())],
            360.,
        );
        let output = stroke_properties_at_width(&mut studio, &ctx, vec![], 360.);
        let width_field = number_center(&ctx, &output, "Width");
        click_property_at_width(&mut studio, &ctx, width_field, 360.);
        let after_miter = studio.session.snapshot().document;
        assert_eq!(
            path_style_for(&after_miter, &layer_id).stroke.miter_limit,
            2.5,
            "clicking another number commits the accepted miter value"
        );
        stroke_properties_at_width(&mut studio, &ctx, vec![number_key(egui::Key::Escape)], 360.);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before_miter);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_miter);

        let before_trim = studio.session.snapshot().document;
        type_number_at_width(&mut studio, &ctx, "Start", "28", 360.);
        stroke_properties_at_width(&mut studio, &ctx, vec![number_key(egui::Key::Enter)], 360.);
        let after_trim = studio.session.snapshot().document;
        assert_eq!(path_style_for(&after_trim, &layer_id).trim_start, 28.);
        assert!(after_trim
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .tracks
            .iter()
            .all(|track| track.property != "pathTrimStart"));
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before_trim);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_trim);

        let mut keyed_document = after_trim.clone();
        let zero = aetherflow_headless::document::Time::new(0, 1).unwrap();
        let end = evaluate::frame_time(keyed_document.composition(), 24).unwrap();
        let cti = evaluate::frame_time(keyed_document.composition(), 12).unwrap();
        keyed_document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .tracks
            .push(aetherflow_headless::document::Track {
                property: "pathTrimStart".into(),
                interpolation: "linear".into(),
                keys: vec![
                    aetherflow_headless::document::Key {
                        tangents: None,
                        time: zero,
                        value: serde_json::json!(10.),
                    },
                    aetherflow_headless::document::Key {
                        tangents: None,
                        time: end,
                        value: serde_json::json!(30.),
                    },
                ],
            });
        keyed_document.validate().unwrap();
        studio.replace_project(keyed_document);
        studio.frame = 12;
        let before_keyed_trim = studio.session.snapshot().document;
        assert_eq!(
            evaluate::value(
                before_keyed_trim
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == layer_id)
                    .unwrap(),
                "pathTrimStart",
                cti,
            )
            .unwrap(),
            serde_json::json!(20.)
        );
        type_number_at_width(&mut studio, &ctx, "Start", "55", 360.);
        stroke_properties_at_width(&mut studio, &ctx, vec![number_key(egui::Key::Tab)], 360.);
        let after_keyed_trim = studio.session.snapshot().document;
        let keyed_layer = after_keyed_trim
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let trim_track = keyed_layer
            .tracks
            .iter()
            .find(|track| track.property == "pathTrimStart")
            .unwrap();
        assert_eq!(trim_track.keys.len(), 3);
        assert_eq!(
            trim_track
                .keys
                .iter()
                .find(|key| key.time == cti)
                .unwrap()
                .value,
            serde_json::json!(55.)
        );
        assert_eq!(
            Document::parse(&after_keyed_trim.serialize().unwrap()).unwrap(),
            after_keyed_trim
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before_keyed_trim);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after_keyed_trim);

        let before_escape = studio.session.snapshot().document;
        type_number_at_width(&mut studio, &ctx, "Width", "123", 360.);
        stroke_properties_at_width(&mut studio, &ctx, vec![number_key(egui::Key::Escape)], 360.);
        assert_eq!(
            studio.session.snapshot().document,
            before_escape,
            "Escape cancels the staged number"
        );
    }

    #[test]
    fn trim_path_number_drag_groups_changed_frames_into_one_undo() {
        let (document, (layer_id, _)) =
            commit_path_stroke(&editor::blank(), &curve(), None, false, true).unwrap();
        let mut studio = studio();
        studio.replace_project(document);
        studio.select_layer(&layer_id);
        let ctx = egui::Context::default();
        let before = studio.session.snapshot().document;
        let initial = stroke_properties_at_width(&mut studio, &ctx, vec![], 360.);
        let origin = number_center(&ctx, &initial, "Width");
        let gesture = 17_001;

        studio.history_user_phase = true;
        studio.history_gesture = Some(gesture);
        stroke_properties_at_width(
            &mut studio,
            &ctx,
            vec![egui::Event::PointerMoved(origin), button(origin, true)],
            360.,
        );
        studio.history_user_phase = true;
        studio.history_gesture = Some(gesture);
        let first_move = origin + egui::vec2(12., 0.);
        stroke_properties_at_width(
            &mut studio,
            &ctx,
            vec![egui::Event::PointerMoved(first_move)],
            360.,
        );
        let after_first_move = studio.session.snapshot().document;
        let first_width = path_style_for(&after_first_move, &layer_id).stroke.width;
        assert!(first_width > path_style_for(&before, &layer_id).stroke.width);

        studio.history_user_phase = true;
        studio.history_gesture = Some(gesture);
        let final_move = origin + egui::vec2(32., 0.);
        stroke_properties_at_width(
            &mut studio,
            &ctx,
            vec![egui::Event::PointerMoved(final_move)],
            360.,
        );
        let after_final_move = studio.session.snapshot().document;
        let final_width = path_style_for(&after_final_move, &layer_id).stroke.width;
        assert!(
            final_width > first_width,
            "drag applies intermediate previews"
        );

        studio.history_user_phase = true;
        studio.history_gesture = Some(gesture);
        stroke_properties_at_width(&mut studio, &ctx, vec![button(final_move, false)], 360.);
        studio.history_user_phase = false;
        studio.history_gesture = None;
        let after = studio.session.snapshot().document;
        assert_eq!(path_style_for(&after, &layer_id).stroke.width, final_width);

        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, after);
    }

    #[test]
    fn custom_path_stroke_color_and_cap_join_reach_renderer() {
        let mut points = vec![
            [12., 16.],
            [12., 16.],
            [18., 16.],
            [24., 16.],
            [30., 16.],
            [30., 16.],
        ];
        let (mut document, (layer_id, _)) =
            commit_path_stroke(&editor::blank(), &points, None, false, true).unwrap();
        {
            let layer = document
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            let style = layer.path_style.as_mut().unwrap();
            style.stroke.width = 8.;
            style.stroke.color_linear = Some([0., 1., 0., 1.]);
            style.stroke.cap = "round".into();
            style.stroke.join = "round".into();
        }
        let round = aetherflow_headless::render::at_frame(&document, 0).unwrap();
        let round_green = round.pixels.iter().map(|pixel| pixel[1]).fold(0., f32::max);
        let round_red = round.pixels.iter().map(|pixel| pixel[0]).fold(0., f32::max);
        assert!(
            round_green > 0.8 && round_red < 0.1,
            "custom color is rendered"
        );

        document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .path_style
            .as_mut()
            .unwrap()
            .stroke
            .cap = "butt".into();
        let butt = aetherflow_headless::render::at_frame(&document, 0).unwrap();
        assert_ne!(round.pixels, butt.pixels, "butt and round caps differ");

        points = vec![
            [8., 24.],
            [8., 24.],
            [8., 19.],
            [8., 8.],
            [8., 13.],
            [13., 8.],
            [24., 8.],
            [19., 8.],
            [24., 8.],
        ];
        let (mut joined, (joined_id, _)) =
            commit_path_stroke(&editor::blank(), &points, None, false, true).unwrap();
        {
            let style = joined
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == joined_id)
                .unwrap()
                .path_style
                .as_mut()
                .unwrap();
            style.fill_enabled = false;
            style.stroke.enabled = true;
            style.stroke.width = 8.;
            style.stroke.color_linear = Some([0., 1., 0., 1.]);
            style.stroke.join = "miter".into();
        }
        let miter = aetherflow_headless::render::at_frame(&joined, 0).unwrap();
        assert!(
            miter.pixels.iter().any(|pixel| pixel[1] > 0.8),
            "the miter fixture must render visible stroke pixels"
        );
        joined
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == joined_id)
            .unwrap()
            .path_style
            .as_mut()
            .unwrap()
            .stroke
            .join = "bevel".into();
        let bevel = aetherflow_headless::render::at_frame(&joined, 0).unwrap();
        assert!(
            bevel.pixels.iter().any(|pixel| pixel[1] > 0.8),
            "the bevel fixture must render visible stroke pixels"
        );
        assert_ne!(miter.pixels, bevel.pixels, "miter and bevel joins differ");
    }

    #[test]
    fn zero_handle_corner_stroke_reports_visibility_and_join_coverage() {
        let points = vec![
            [8., 24.],
            [8., 24.],
            [8., 16.],
            [8., 8.],
            [8., 8.],
            [16., 8.],
            [24., 8.],
            [24., 8.],
            [24., 8.],
        ];
        let (mut base, (layer_id, _)) =
            commit_path_stroke(&editor::blank(), &points, None, false, true).unwrap();
        {
            let layer = base
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            let style = layer.path_style.as_mut().unwrap();
            style.fill_enabled = false;
            style.stroke.enabled = true;
            style.stroke.width = 8.;
            style.stroke.color_linear = None;
            style.stroke.join = "miter".into();
        }
        let background = [0.015_f32, 0.025, 0.065, 1.0];
        let metrics = |image: &aetherflow_headless::render::Image| {
            let visible = image
                .pixels
                .iter()
                .filter(|pixel| {
                    pixel
                        .iter()
                        .zip(background)
                        .any(|(actual, background)| (*actual - background).abs() > 0.002)
                })
                .count();
            let green = image
                .pixels
                .iter()
                .map(|pixel| pixel[1])
                .fold(0.0_f32, f32::max);
            (visible, green)
        };
        let inherited_miter = aetherflow_headless::render::at_frame(&base, 0).unwrap();
        let mut inherited_bevel_doc = base.clone();
        inherited_bevel_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .path_style
            .as_mut()
            .unwrap()
            .stroke
            .join = "bevel".into();
        let inherited_bevel =
            aetherflow_headless::render::at_frame(&inherited_bevel_doc, 0).unwrap();

        let mut custom_miter_doc = base.clone();
        custom_miter_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .path_style
            .as_mut()
            .unwrap()
            .stroke
            .color_linear = Some([0., 1., 0., 1.]);
        let custom_miter = aetherflow_headless::render::at_frame(&custom_miter_doc, 0).unwrap();
        let mut custom_bevel_doc = custom_miter_doc.clone();
        custom_bevel_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .path_style
            .as_mut()
            .unwrap()
            .stroke
            .join = "bevel".into();
        let custom_bevel = aetherflow_headless::render::at_frame(&custom_bevel_doc, 0).unwrap();

        let (inherited_visible, inherited_green) = metrics(&inherited_miter);
        let (custom_visible, custom_green) = metrics(&custom_miter);
        let (_, custom_bevel_green) = metrics(&custom_bevel);
        let differing_join_pixels = custom_miter
            .pixels
            .iter()
            .zip(&custom_bevel.pixels)
            .filter(|(left, right)| left != right)
            .count();
        let inherited_join_difference = inherited_miter
            .pixels
            .iter()
            .zip(&inherited_bevel.pixels)
            .filter(|(left, right)| left != right)
            .count();
        eprintln!(
            "zero-handle stroke metrics: inherited visible={inherited_visible}, max-green={inherited_green}, join-difference-pixels={inherited_join_difference}; custom visible={custom_visible}, miter max-green={custom_green}, bevel max-green={custom_bevel_green}, join-difference-pixels={differing_join_pixels}"
        );
        assert!(inherited_visible > 0, "inherited stroke should be visible");
        assert!(
            custom_visible > 0 && custom_green > 0.8,
            "custom green stroke should be visible"
        );
        assert!(
            differing_join_pixels > 0 && inherited_join_difference > 0,
            "zero-handle right-angle miter and bevel should rasterize differently"
        );
        base.validate().unwrap();
    }

    #[test]
    fn converting_shared_legacy_path_is_unique_and_undoable() {
        let (mut legacy, (first_id, _)) = commit_path(&editor::blank(), &curve(), None).unwrap();
        let mut second = legacy
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == first_id)
            .unwrap()
            .clone();
        second.id = "shared-legacy-instance".into();
        legacy.composition_mut().layer_order.push(second.id.clone());
        legacy.composition_mut().layers.push(second);
        legacy.validate().unwrap();
        let original = legacy.clone();
        let old_source = legacy
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == first_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let path_points = legacy
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == first_id)
            .unwrap()
            .shape
            .as_ref()
            .unwrap()
            .points
            .clone();
        let (converted, _) = commit_path_stroke(
            &legacy,
            &path_points,
            Some((first_id.clone(), None)),
            true,
            true,
        )
        .unwrap();
        let first = converted
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == first_id)
            .unwrap();
        let second = converted
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == "shared-legacy-instance")
            .unwrap();
        assert_ne!(first.source.as_deref(), Some(old_source.as_str()));
        assert!(first.path_style.is_some());
        assert!(second.path_style.is_none());
        assert_eq!(second.source.as_deref(), Some(old_source.as_str()));
        assert!(converted
            .assets
            .iter()
            .find(|asset| asset.id == old_source)
            .unwrap()
            .shape
            .is_some());

        let mut session = Session::new(legacy).unwrap();
        session
            .apply(
                0,
                &[Command::ReplaceDocument {
                    document: converted.clone(),
                }],
            )
            .unwrap();
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, original);
        session.redo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, converted);
    }
}
