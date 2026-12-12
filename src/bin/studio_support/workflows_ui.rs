use super::*;
#[path = "caption_nodes.rs"]
mod caption_nodes;
use aetherflow_headless::workflows as wf;
use std::collections::BTreeMap;
type PendingWorkflowPreview = mpsc::Receiver<(
    String,
    Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>,
)>;

#[cfg(test)]
fn record_workflow_position_x_field(ui: &egui::Ui, response: &egui::Response) {
    let id = egui::Id::new("workflow_transform_position_x_rects");
    let frame = ui.ctx().cumulative_frame_nr();
    ui.ctx().data_mut(|data| {
        let mut rects = data.get_temp::<Vec<Rect>>(id).unwrap_or_default();
        let frame_id = id.with("frame");
        if data.get_temp::<u64>(frame_id).unwrap_or(u64::MAX) != frame {
            rects.clear();
            data.insert_temp(frame_id, frame);
        }
        rects.push(response.rect);
        data.insert_temp(id, rects);
    });
}

fn compact_workflow_transform_controls(
    ui: &mut egui::Ui,
    position: &mut [f64; 2],
    anchor: &mut [f64; 2],
    scale: &mut [f64; 2],
    rotation: &mut f64,
    opacity: &mut f64,
) {
    icons::property_row(ui, "Anchor Point", |ui| {
        let width = icons::property_field_width(ui.available_width(), 2);
        for (axis, value) in ["X ", "Y "].into_iter().zip(anchor) {
            ui.add_sized(
                [width, 20.0],
                icons::Number::new(value)
                    .prefix(axis)
                    .range(-100_000.0..=100_000.0),
            );
        }
    });
    icons::property_row(ui, "Position", |ui| {
        let width = icons::property_field_width(ui.available_width(), 2);
        for (axis, value) in ["X ", "Y "].into_iter().zip(position) {
            let response = ui.add_sized(
                [width, 20.0],
                icons::Number::new(value)
                    .prefix(axis)
                    .range(-100_000.0..=100_000.0),
            );
            #[cfg(test)]
            if axis == "X " {
                record_workflow_position_x_field(ui, &response);
            }
            #[cfg(not(test))]
            let _response = response;
        }
    });
    icons::property_row(ui, "Scale", |ui| {
        let width = icons::property_field_width(ui.available_width(), 2);
        for (axis, value) in ["X ", "Y "].into_iter().zip(scale) {
            let mut percent = *value * 100.0;
            if ui
                .add_sized(
                    [width, 20.0],
                    icons::Number::new(&mut percent)
                        .prefix(axis)
                        .suffix("%")
                        .range(0.01..=100_000.0),
                )
                .changed()
            {
                *value = percent / 100.0;
            }
        }
    });
    icons::property_row(ui, "Rotation", |ui| {
        let width = icons::property_field_width(ui.available_width(), 1);
        ui.add_sized(
            [width, 20.0],
            icons::Number::new(rotation).range(-100_000.0..=100_000.0),
        );
    });
    icons::property_row(ui, "Opacity", |ui| {
        let width = icons::property_field_width(ui.available_width(), 1);
        let mut percent = *opacity * 100.0;
        if ui
            .add_sized(
                [width, 20.0],
                icons::Number::new(&mut percent)
                    .suffix("%")
                    .range(0.0..=100.0),
            )
            .changed()
        {
            *opacity = percent / 100.0;
        }
    });
}

fn render_workflow_preview_gpu(
    document: &Document,
    frame_index: i64,
    cancelled: &dyn Fn() -> bool,
) -> Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String> {
    let time = evaluate::frame_time(document.composition(), frame_index)
        .map_err(|error| error.to_string())?;
    let frame = render::at_time_gpu_cancelable(document, time, cancelled)
        .map_err(|error| error.to_string())?;
    let divisor = frame.width().max(frame.height()).div_ceil(512).max(1);
    aetherflow_headless::gpu_display::prepare_canvas_sized(
        &frame,
        frame.width().div_ceil(divisor),
        frame.height().div_ceil(divisor),
        cancelled,
    )
    .map(Arc::new)
    .map_err(|error| error.to_string())
}

#[derive(Clone, Debug)]
pub(super) struct WorkflowKeySeek {
    pub(super) session_id: u64,
    pub(super) revision: u64,
    pub(super) workflow_id: String,
    pub(super) node_id: String,
    pub(super) property: String,
    pub(super) key_time: Time,
    pub(super) frame: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WorkflowKeyFocus {
    pub(super) session_id: u64,
    pub(super) revision: u64,
    pub(super) workflow_id: String,
    pub(super) node_id: String,
    pub(super) property: String,
}

#[derive(Clone, Debug)]
struct WorkflowKeyDrag {
    target: WorkflowKeyFocus,
    source_time: Time,
    source_times: Vec<Time>,
    original_frame: i64,
    target_frame: i64,
    prior_seek: Option<WorkflowKeySeek>,
    prior_selection: Vec<Time>,
    prior_focus: Option<WorkflowKeyFocus>,
    prior_lane_rect: Option<Rect>,
}

#[derive(Clone, Debug)]
struct WorkflowKeyRangeDrag {
    target: WorkflowKeyFocus,
    start_x: f32,
    current_x: f32,
    additive: bool,
    lane_rect: Rect,
    original_frame: i64,
    prior_seek: Option<WorkflowKeySeek>,
    prior_selection: Vec<Time>,
    prior_focus: Option<WorkflowKeyFocus>,
    prior_lane_rect: Option<Rect>,
}

#[derive(Clone, Debug)]
struct WorkflowKeyValueDraft {
    target: WorkflowKeyFocus,
    time: Time,
    before_track: aetherflow_headless::document::Track,
    before_value: serde_json::Value,
    value: f64,
}

#[derive(Clone, Debug)]
struct WorkflowKeyValueCommit {
    target: WorkflowKeyFocus,
    time: Time,
    before_track: aetherflow_headless::document::Track,
    before_value: serde_json::Value,
    value: f64,
    expected_track: Option<aetherflow_headless::document::Track>,
    preview_frame: i64,
}

#[derive(Default)]
struct WorkflowKeyValueEvent {
    draft: Option<WorkflowKeyValueDraft>,
    commit: Option<WorkflowKeyValueCommit>,
    finish: bool,
    cancel: bool,
    rect: Option<Rect>,
}

#[derive(Clone, Debug, PartialEq)]
struct WorkflowKeyClipboard {
    effect_kind: String,
    plugin_id: Option<String>,
    property: String,
    interpolation: String,
    anchor: Time,
    keys: Vec<aetherflow_headless::document::Key>,
}

#[derive(Default)]
struct WorkflowKeyLaneEvent {
    selected: Option<(String, Time)>,
    toggled: Option<(String, Time)>,
    focused_property: Option<String>,
    clear_selection: bool,
    started: Option<(String, Time, i64)>,
    dragged: Option<(String, Time, i64)>,
    drag_stopped: bool,
    range_started: Option<(String, f32, f32, bool)>,
    range_dragged: Option<(String, f32)>,
    range_stopped: Option<(String, f32, f32, Vec<Time>)>,
    row_rect: Option<Rect>,
    #[cfg(test)]
    marker_positions: Vec<(String, Time, egui::Pos2)>,
}

type WireSocket = (String, usize, bool);

struct WorkflowNodeDrag {
    delta: egui::Vec2,
    revision: u64,
}

#[derive(Default)]
pub struct State {
    pub(super) generation: generation_ui::State,
    pub active: String,
    pub selected: Option<String>,
    pub selected_nodes: std::collections::BTreeSet<String>,
    selected_composition_row: Option<(String, String, String)>,
    pub legacy: bool,
    pub canvas_drop: Option<(Rect, egui::LayerId)>,
    canvas_state: CanvasState,
    session: u64,
    context: String,
    search: String,
    library_drag: Option<String>,
    connection: Option<wf::Link>,
    timeline_reorder_drag: Option<(String, usize)>,
    composition_row_drag: Option<(String, String)>,
    sequencer_reorder_drag: Option<(String, usize)>,
    selected_links: BTreeMap<WireSocket, wf::Link>,
    timeline_wire_drag: Option<(String, usize, u64)>,
    link_marquee: Option<egui::Pos2>,
    node_drag: Option<WorkflowNodeDrag>,
    views: BTreeMap<String, ([f32; 2], f32)>,
    library_width: f32,
    library_hidden: bool,
    inspector_hidden: bool,
    inspector_width: f32,
    caption_replace: bool,
    preview: Option<egui::TextureId>,
    preview_size: [u32; 2],
    pending: Option<PendingWorkflowPreview>,
    preview_pending_key: Option<String>,
    preview_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    preview_key: Option<String>,
    pub(super) preview_frame: i64,
    pub(super) key_seek: Option<WorkflowKeySeek>,
    pub(super) key_selection: Vec<Time>,
    pub(super) key_lane_focus: Option<WorkflowKeyFocus>,
    pub(super) key_lane_rect: Option<Rect>,
    key_lane_owner_rect: Option<Rect>,
    key_value_rect: Option<Rect>,
    key_drag: Option<WorkflowKeyDrag>,
    key_range_drag: Option<WorkflowKeyRangeDrag>,
    key_value_draft: Option<WorkflowKeyValueDraft>,
    key_value_generation: u64,
    #[cfg(test)]
    key_marker_positions: Vec<(String, Time, egui::Pos2)>,
    key_delete_latched: bool,
    key_clipboard: Option<WorkflowKeyClipboard>,
}
impl State {
    pub(super) fn cancel_gpu_preview(&mut self) {
        if let Some(cancel) = &self.preview_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
        self.pending = None;
        self.preview_cancel = None;
        self.preview_pending_key = None;
        self.preview_key = None;
        self.preview = None;
        self.preview_size = [0, 0];
    }

    pub(crate) fn select_bridge_owner(&mut self, workflow_id: &str, node_id: &str) {
        self.active = workflow_id.to_owned();
        self.context = workflow_id.to_owned();
        self.selected = Some(node_id.to_owned());
        self.selected_links.clear();
        self.connection = None;
        self.timeline_reorder_drag = None;
        self.composition_row_drag = None;
        self.sequencer_reorder_drag = None;
        self.node_drag = None;
        self.timeline_wire_drag = None;
        self.key_seek = None;
        self.key_selection.clear();
        self.key_lane_focus = None;
        self.key_lane_rect = None;
        self.key_lane_owner_rect = None;
        self.key_value_rect = None;
        self.key_drag = None;
        self.key_range_drag = None;
        self.key_value_draft = None;
        self.key_value_generation = self.key_value_generation.wrapping_add(1);
        self.key_delete_latched = false;
    }
}
enum TimelineCanvasAction {
    Connect {
        target: String,
        input: usize,
        source: wf::Link,
    },
    Disconnect {
        target: String,
        input: usize,
    },
    Reorder {
        target: String,
        from: usize,
        to: usize,
    },
    ReorderPrecomp {
        target: String,
        from: usize,
        to: usize,
    },
    ConvertOverlay {
        target: String,
        overlay: usize,
        input: usize,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct CompositionNodeRow {
    label: String,
    layer_id: Option<String>,
    socket_slot: Option<usize>,
    stack_index: Option<usize>,
}
fn composition_row_index(rows: &[CompositionNodeRow], layer_id: &str) -> Option<usize> {
    rows.iter()
        .position(|row| row.layer_id.as_deref() == Some(layer_id))
}
fn composition_node_rows(
    document: &Document,
    workflow: &wf::Workflow,
    node: &wf::Node,
    bridges: &[wf::TimelineBridge],
) -> Vec<CompositionNodeRow> {
    let mut rows = Vec::new();
    if let Some(composition) = node.item.as_deref().and_then(|id| {
        document
            .compositions
            .iter()
            .find(|composition| composition.id == id)
    }) {
        // The document stores the stack back-to-front; Timeline presents its
        // topmost layer first. Keep the Composition Input rows in that same
        // visual order while retaining each row's canonical stack index.
        for (stack_index, layer_id) in composition.layer_order.iter().enumerate().rev() {
            let Some(layer) = composition
                .layers
                .iter()
                .find(|layer| &layer.id == layer_id)
            else {
                continue;
            };
            let bridge = bridges.iter().find(|bridge| {
                bridge.workflow_id == workflow.id
                    && bridge.target_node == node.id
                    && bridge.target_composition == composition.id
                    && bridge.layer_id == *layer_id
            });
            let slot = bridge.and_then(|bridge| {
                node.timeline_inputs.iter().position(|link| {
                    link.as_ref()
                        .is_some_and(|link| link.connection_id == bridge.connection_id)
                })
            });
            let label = slot
                .and_then(|slot| node.timeline_inputs[slot].as_ref())
                .and_then(|link| workflow.nodes.iter().find(|source| source.id == link.node))
                .map_or_else(|| layer.name.clone(), |source| source.name.clone());
            rows.push(CompositionNodeRow {
                label,
                layer_id: Some(layer.id.clone()),
                socket_slot: slot,
                stack_index: Some(stack_index),
            });
        }
    }
    for (slot, link) in node.timeline_inputs.iter().enumerate() {
        if rows.iter().any(|row| row.socket_slot == Some(slot)) {
            continue;
        }
        let label = link
            .as_ref()
            .and_then(|link| workflow.nodes.iter().find(|source| source.id == link.node))
            .map_or_else(
                || format!("Add Layer {}", slot + 1),
                |source| source.name.clone(),
            );
        rows.push(CompositionNodeRow {
            label,
            layer_id: None,
            socket_slot: Some(slot),
            stack_index: None,
        });
    }
    rows
}
fn inspector_number_row<N: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: icons::Number<'_, N>,
) -> egui::Response {
    icons::property_row(ui, label, |ui| ui.add(value))
}
fn workflow_frame_control(ui: &mut egui::Ui, frame: &mut i64, frames: i64) {
    let last = frames.saturating_sub(1).max(0);
    *frame = (*frame).clamp(0, last);
    inspector_number_row(ui, "Frame", icons::Number::new(frame).range(0..=last));
}

fn workflow_key_frame(time: Time, fps: i64, frames: i64) -> (i64, bool) {
    let last = frames.saturating_sub(1).max(0);
    let numerator = time.num as i128 * fps as i128;
    let denominator = time.den as i128;
    let rounded = if numerator >= 0 {
        (numerator + denominator / 2) / denominator
    } else {
        (numerator - denominator / 2) / denominator
    };
    let frame = (rounded.clamp(0, last as i128)) as i64;
    let exact = numerator.rem_euclid(denominator) == 0
        && Time::new(frame, fps).is_ok_and(|frame_time| frame_time.compare(time).is_eq());
    (frame, exact)
}

fn workflow_drag_frame(x: f32, plot_left: f32, plot_right: f32, frames: i64) -> i64 {
    let last = frames.saturating_sub(1).max(0);
    if last == 0 || plot_right <= plot_left {
        return 0;
    }
    let fraction = ((x - plot_left) / (plot_right - plot_left)).clamp(0., 1.);
    (fraction * last as f32).round().clamp(0., last as f32) as i64
}

fn workflow_drag_is_noop(source: Time, target_frame: i64, fps: i64, frames: i64) -> bool {
    workflow_key_frame(source, fps, frames).0 == target_frame
}

fn workflow_key_neighbor(keys: &[Time], anchor: Time, forward: bool) -> Option<Time> {
    if forward {
        keys.iter()
            .copied()
            .filter(|key| key.compare(anchor).is_gt())
            .min_by(|left, right| left.compare(*right))
    } else {
        keys.iter()
            .copied()
            .filter(|key| key.compare(anchor).is_lt())
            .max_by(|left, right| left.compare(*right))
    }
}

fn shift_workflow_time(time: Time, from: Time, to: Time) -> Result<Time, String> {
    let delta_num = (to.num as i128)
        .checked_mul(from.den as i128)
        .and_then(|left| {
            (from.num as i128)
                .checked_mul(to.den as i128)
                .and_then(|right| left.checked_sub(right))
        })
        .ok_or("Workflow key time delta overflow")?;
    let delta_den = (to.den as i128)
        .checked_mul(from.den as i128)
        .ok_or("Workflow key time delta overflow")?;
    let numerator = (time.num as i128)
        .checked_mul(delta_den)
        .and_then(|value| value.checked_add(delta_num.checked_mul(time.den as i128)?))
        .ok_or("Workflow key time overflow")?;
    let denominator = (time.den as i128)
        .checked_mul(delta_den)
        .ok_or("Workflow key time overflow")?;
    Time::wide(numerator, denominator).map_err(|error| error.to_string())
}

fn move_workflow_effect_keys(
    effect: &mut aetherflow_headless::document::Effect,
    property: &str,
    sources: &[Time],
    source_anchor: Time,
    target_anchor: Time,
) -> Result<bool, String> {
    if sources.is_empty() || source_anchor.compare(target_anchor).is_eq() {
        return Ok(false);
    }
    let mut candidate = effect.clone();
    let track = candidate
        .animation
        .get_mut(property)
        .ok_or_else(|| format!("The {property} key track no longer exists"))?;
    let mut moved = Vec::with_capacity(sources.len());
    for source in sources {
        let index = track
            .keys
            .iter()
            .position(|key| key.time.compare(*source).is_eq())
            .ok_or_else(|| format!("The selected {property} key no longer exists"))?;
        let mut key = track.keys[index].clone();
        key.time = shift_workflow_time(*source, source_anchor, target_anchor)?;
        if key.time.seconds().abs() > 86400. {
            return Err(format!("Cannot move {property} keys beyond 86400 seconds"));
        }
        moved.push((index, key));
    }
    let mut output_times = Vec::with_capacity(moved.len());
    for (_, key) in &moved {
        if output_times
            .iter()
            .any(|time: &Time| time.compare(key.time).is_eq())
        {
            return Err("Cannot move selected keys: destination times overlap".into());
        }
        output_times.push(key.time);
    }
    moved.sort_by_key(|(index, _)| *index);
    for (index, _) in moved.iter().rev() {
        track.keys.remove(*index);
    }
    for (_, key) in moved {
        if track
            .keys
            .iter()
            .any(|existing| existing.time.compare(key.time).is_eq())
        {
            return Err(format!(
                "Cannot move {property} keys: a key already exists at {}/{} s",
                key.time.num, key.time.den
            ));
        }
        track.keys.push(key);
    }
    track
        .keys
        .sort_by(|left, right| left.time.compare(right.time));
    if !aetherflow_headless::effects::valid(&candidate) {
        return Err("Moved effect keys are not valid for this effect".into());
    }
    *effect = candidate;
    Ok(true)
}

fn remove_workflow_effect_keys(
    effect: &mut aetherflow_headless::document::Effect,
    property: &str,
    times: &[Time],
    sample_time: Time,
) -> Result<bool, String> {
    if times.is_empty() {
        return Ok(false);
    }
    let mut candidate = effect.clone();
    let sampled = aetherflow_headless::effects::animated(&candidate, sample_time);
    let sampled_value = if property == "amount" {
        sampled.amount
    } else {
        aetherflow_headless::effects::parameter(&sampled, property)
    };
    let track = candidate
        .animation
        .get_mut(property)
        .ok_or_else(|| format!("The {property} key track no longer exists"))?;
    for time in times {
        let Some(index) = track
            .keys
            .iter()
            .position(|key| key.time.compare(*time).is_eq())
        else {
            return Err(format!("The selected {property} key no longer exists"));
        };
        track.keys.remove(index);
    }
    if track.keys.is_empty() {
        candidate.animation.remove(property);
        if property == "amount" {
            candidate.amount = sampled_value;
        } else {
            candidate.params.insert(property.to_owned(), sampled_value);
        }
    }
    if !aetherflow_headless::effects::valid(&candidate) {
        return Err("Deleted effect keys leave invalid effect data".into());
    }
    *effect = candidate;
    Ok(true)
}

fn workflow_effect_plugin_id(effect: &aetherflow_headless::document::Effect) -> Option<String> {
    aetherflow_headless::plugin_api::bundled_manifest(&effect.kind)
        .map(|manifest| manifest.id.clone())
        .or_else(|| {
            aetherflow_headless::plugin_api::external_effect_manifest(&effect.kind)
                .map(|manifest| manifest.id.clone())
        })
}

fn workflow_effect_key_clipboard(
    effect: &aetherflow_headless::document::Effect,
    property: &str,
    selected_times: &[Time],
) -> Result<Option<WorkflowKeyClipboard>, String> {
    if selected_times.is_empty() {
        return Ok(None);
    }
    let Some(track) = effect.animation.get(property) else {
        return Err(format!("The {property} key track no longer exists"));
    };
    let mut keys = track
        .keys
        .iter()
        .filter(|key| {
            selected_times
                .iter()
                .any(|time| time.compare(key.time).is_eq())
        })
        .cloned()
        .collect::<Vec<_>>();
    keys.sort_by(|left, right| left.time.compare(right.time));
    if keys.len() != selected_times.len() {
        return Err("Selected effect keys changed; select them again before copying".into());
    }
    let anchor = keys
        .first()
        .map(|key| key.time)
        .ok_or_else(|| "Select effect keys to copy".to_owned())?;
    Ok(Some(WorkflowKeyClipboard {
        effect_kind: effect.kind.clone(),
        plugin_id: workflow_effect_plugin_id(effect),
        property: property.to_owned(),
        interpolation: track.interpolation.clone(),
        anchor,
        keys,
    }))
}

fn paste_workflow_effect_keys(
    effect: &mut aetherflow_headless::document::Effect,
    property: &str,
    target_anchor: Time,
    clipboard: &WorkflowKeyClipboard,
) -> Result<Vec<Time>, String> {
    if effect.kind != clipboard.effect_kind
        || workflow_effect_plugin_id(effect) != clipboard.plugin_id
        || property != clipboard.property
    {
        return Err("Copied key is incompatible with this effect property".into());
    }
    let mut candidate = effect.clone();
    let mut keys = Vec::with_capacity(clipboard.keys.len());
    let mut target_times = Vec::with_capacity(clipboard.keys.len());
    for source_key in &clipboard.keys {
        let mut key = source_key.clone();
        key.time = shift_workflow_time(source_key.time, clipboard.anchor, target_anchor)?;
        if key.time.seconds().abs() > 86400. {
            return Err(format!("Cannot paste {property} keys beyond 86400 seconds"));
        }
        if target_times
            .iter()
            .any(|time: &Time| time.compare(key.time).is_eq())
        {
            return Err("Copied keys have duplicate destination times".into());
        }
        target_times.push(key.time);
        keys.push(key);
    }
    if let Some(track) = candidate.animation.get_mut(property) {
        if keys.iter().any(|key| {
            track
                .keys
                .iter()
                .any(|existing| existing.time.compare(key.time).is_eq())
        }) {
            return Err(format!(
                "Cannot paste {property} keys: a key already exists at one or more destination times"
            ));
        }
        track.keys.extend(keys);
        track
            .keys
            .sort_by(|left, right| left.time.compare(right.time));
    } else {
        candidate.animation.insert(
            property.to_owned(),
            aetherflow_headless::document::Track {
                property: property.to_owned(),
                interpolation: clipboard.interpolation.clone(),
                keys,
            },
        );
    }
    if !aetherflow_headless::effects::valid(&candidate) {
        return Err("Pasted effect keys are not valid for this effect".into());
    }
    *effect = candidate;
    Ok(target_times)
}

fn duplicate_workflow_effect_keys(
    effect: &mut aetherflow_headless::document::Effect,
    property: &str,
    selected_times: &[Time],
    fps: i64,
) -> Result<Vec<Time>, String> {
    let Some(clipboard) = workflow_effect_key_clipboard(effect, property, selected_times)? else {
        return Ok(Vec::new());
    };
    let Some(last_key) = clipboard.keys.last() else {
        return Ok(Vec::new());
    };
    let next_frame = Time::new(1, fps).map_err(|error| error.to_string())?;
    let target_anchor = shift_workflow_time(last_key.time, Time::new(0, 1).unwrap(), next_frame)?;
    paste_workflow_effect_keys(effect, property, target_anchor, &clipboard)
}

#[allow(clippy::too_many_arguments)] // Carries workflow clock and property identity into each shared effect row.
fn workflow_effect_lane(
    ui: &mut egui::Ui,
    identity: egui::Id,
    effect: &aetherflow_headless::document::Effect,
    property: &str,
    fps: i64,
    frames: i64,
    navigation_time: Time,
    active_drag: Option<Time>,
    active_range: Option<(f32, f32)>,
    selected_keys: &[Time],
    focused: bool,
    interaction: &mut WorkflowKeyLaneEvent,
) -> Rect {
    let mut keys: Vec<_> = effect
        .animation
        .get(property)
        .into_iter()
        .flat_map(|track| track.keys.iter().map(|key| key.time))
        .collect();
    keys.sort_by(|left, right| left.compare(*right));
    keys.dedup_by(|left, right| left.compare(*right).is_eq());
    let previous = workflow_key_neighbor(&keys, navigation_time, false);
    let next = workflow_key_neighbor(&keys, navigation_time, true);
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        let prev = ui
            .add_enabled(previous.is_some(), egui::Button::new("‹").frame(false))
            .on_hover_text(previous.map_or_else(
                || format!("No previous {property} key"),
                |key| workflow_key_tooltip(key, fps, frames),
            ));
        if prev.clicked() {
            interaction.selected = previous.map(|time| (property.to_owned(), time));
        }
        let (lane, lane_response) = ui.allocate_exact_size(
            egui::vec2((ui.available_width() - 22.).max(1.), 20.),
            egui::Sense::click_and_drag(),
        );
        ui.painter()
            .rect_filled(lane, 2., Color32::from_rgb(27, 30, 38));
        if focused {
            ui.painter().rect_stroke(
                lane,
                2.,
                egui::Stroke::new(1., Color32::from_rgb(93, 157, 220)),
                egui::StrokeKind::Inside,
            );
        }
        let line_inset = (lane.width() * 0.5).min(5.);
        ui.painter().line_segment(
            [
                egui::pos2(lane.left() + line_inset, lane.center().y),
                egui::pos2(lane.right() - line_inset, lane.center().y),
            ],
            egui::Stroke::new(1., Color32::from_rgb(78, 86, 101)),
        );
        let last = frames.saturating_sub(1).max(0);
        let first_time = Time::new(0, 1).expect("zero is a valid time");
        let last_time = Time::new(last, fps).expect("valid workflow frame time");
        let left_clipped: Vec<_> = keys
            .iter()
            .copied()
            .filter(|key| key.compare(first_time).is_lt())
            .collect();
        let right_clipped: Vec<_> = keys
            .iter()
            .copied()
            .filter(|key| key.compare(last_time).is_gt())
            .collect();
        let left_reserve = if left_clipped.is_empty() { 5. } else { 25. };
        let right_reserve = if right_clipped.is_empty() { 5. } else { 25. };
        let plot_left = (lane.left() + left_reserve).clamp(lane.left(), lane.right());
        let plot_right = (lane.right() - right_reserve).clamp(plot_left, lane.right());
        let mut visible_centers = Vec::new();
        for key in keys
            .iter()
            .copied()
            .filter(|key| key.compare(first_time).is_ge() && key.compare(last_time).is_le())
        {
            let key_frame = key.seconds() * fps as f64;
            let fraction = if last == 0 {
                0.5
            } else {
                (key_frame / last as f64).clamp(0., 1.)
            };
            let center = egui::pos2(
                plot_left + (plot_right - plot_left).max(0.) * fraction as f32,
                lane.center().y,
            );
            #[cfg(test)]
            interaction
                .marker_positions
                .push((property.to_owned(), key, center));
            let current = key.compare(navigation_time).is_eq();
            let selected = selected_keys
                .iter()
                .any(|selected| selected.compare(key).is_eq());
            visible_centers.push((key, center));
            ui.painter().circle_filled(
                center,
                if selected { 7. } else { 6. },
                if selected {
                    Color32::from_rgb(202, 132, 59)
                } else if current {
                    Color32::from_rgb(79, 91, 111)
                } else {
                    Color32::from_rgb(45, 51, 62)
                },
            );
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                "◆",
                egui::FontId::proportional(13.),
                Color32::from_rgb(214, 220, 230),
            );
        }
        let hovered_key = ui
            .input(|input| input.pointer.hover_pos())
            .and_then(|pointer| {
                visible_centers
                    .iter()
                    .min_by(|left, right| {
                        left.1
                            .distance_sq(pointer)
                            .total_cmp(&right.1.distance_sq(pointer))
                    })
                    .map(|(key, _)| *key)
            });
        let lane_response = lane_response.on_hover_text(hovered_key.map_or_else(
            || format!("{property} keys · click a marker to seek"),
            |key| workflow_key_tooltip(key, fps, frames),
        ));
        let pointer = ui
            .input(|input| input.pointer.interact_pos())
            .or_else(|| lane_response.interact_pointer_pos());
        let mut range_visual = active_range.map(|(start, current)| {
            (
                start.clamp(plot_left, plot_right),
                current.clamp(plot_left, plot_right),
            )
        });
        let mut range_gesture_active = active_range.is_some();
        if lane_response.drag_started() {
            if let Some(pointer) = pointer {
                let origin = ui
                    .input(|input| input.pointer.press_origin())
                    .filter(|origin| lane.contains(*origin))
                    .unwrap_or(pointer);
                let in_plot = origin.x >= plot_left && origin.x <= plot_right;
                let near_marker = visible_centers
                    .iter()
                    .any(|(_, center)| (center.x - origin.x).abs() <= 10.);
                if in_plot && plot_right - plot_left > 1. && !near_marker {
                    let start_x = origin.x.clamp(plot_left, plot_right);
                    let current_x = pointer.x.clamp(plot_left, plot_right);
                    interaction.range_started = Some((
                        property.to_owned(),
                        start_x,
                        current_x,
                        ui.input(|input| input.modifiers.shift),
                    ));
                    range_visual = Some((start_x, current_x));
                    range_gesture_active = true;
                } else if let Some((key, center)) = visible_centers.iter().min_by(|left, right| {
                    left.1
                        .distance_sq(origin)
                        .total_cmp(&right.1.distance_sq(origin))
                }) {
                    if center.distance(origin) <= 10. {
                        interaction.started = Some((
                            property.to_owned(),
                            *key,
                            workflow_drag_frame(pointer.x, plot_left, plot_right, frames),
                        ));
                    }
                }
            }
        }
        if range_gesture_active && (lane_response.dragged() || lane_response.drag_stopped()) {
            if let Some(current_x) = pointer
                .map(|pointer| pointer.x.clamp(plot_left, plot_right))
                .or_else(|| range_visual.map(|(_, current)| current))
            {
                let start_x = range_visual.map_or(current_x, |(start, _)| start);
                interaction.range_dragged = Some((property.to_owned(), current_x));
                range_visual = Some((start_x, current_x));
                if lane_response.drag_stopped() {
                    interaction.range_stopped = Some((
                        property.to_owned(),
                        start_x,
                        current_x,
                        workflow_range_key_times(&visible_centers, start_x, current_x),
                    ));
                }
            }
        }
        let drag_source = interaction
            .started
            .as_ref()
            .filter(|(drag_property, _, _)| drag_property == property)
            .map(|(_, source, _)| *source)
            .or(active_drag);
        if !range_gesture_active && (lane_response.dragged() || lane_response.drag_stopped()) {
            if let (Some(source), Some(pointer)) = (drag_source, pointer) {
                interaction.dragged = Some((
                    property.to_owned(),
                    source,
                    workflow_drag_frame(pointer.x, plot_left, plot_right, frames),
                ));
                interaction.drag_stopped = lane_response.drag_stopped();
            }
        }
        if !range_gesture_active
            && lane_response.clicked()
            && !lane_response.dragged()
            && !lane_response.drag_stopped()
            && interaction.started.is_none()
        {
            interaction.focused_property = Some(property.to_owned());
            if let Some(pointer) = pointer {
                if let Some((key, center)) = visible_centers.iter().min_by(|left, right| {
                    left.1
                        .distance_sq(pointer)
                        .total_cmp(&right.1.distance_sq(pointer))
                }) {
                    if center.distance(pointer) <= 10. {
                        let shift = ui.input(|input| input.modifiers.shift);
                        if shift {
                            interaction.toggled = Some((property.to_owned(), *key));
                        } else {
                            interaction.selected = Some((property.to_owned(), *key));
                        }
                    } else {
                        interaction.clear_selection = true;
                    }
                } else {
                    interaction.clear_selection = true;
                }
            }
        }
        if let Some((start_x, current_x)) = range_visual {
            let selection_rect = Rect::from_x_y_ranges(
                start_x.min(current_x)..=start_x.max(current_x),
                lane.top()..=lane.bottom(),
            )
            .intersect(lane)
            .intersect(ui.clip_rect());
            ui.painter()
                .with_clip_rect(lane.intersect(ui.clip_rect()))
                .rect_filled(
                    selection_rect,
                    1.,
                    Color32::from_rgba_unmultiplied(74, 132, 196, 55),
                );
            ui.painter()
                .with_clip_rect(lane.intersect(ui.clip_rect()))
                .rect_stroke(
                    selection_rect,
                    1.,
                    egui::Stroke::new(1., Color32::from_rgb(108, 170, 231)),
                    egui::StrokeKind::Inside,
                );
        }
        if let Some((_, source_anchor, target_frame)) = interaction
            .dragged
            .as_ref()
            .filter(|(drag_property, _, _)| drag_property == property)
        {
            let last = frames.saturating_sub(1).max(0);
            let ghost_color = Color32::from_rgb(238, 166, 82);
            let source_times = if selected_keys
                .iter()
                .any(|time| time.compare(*source_anchor).is_eq())
            {
                selected_keys.to_vec()
            } else {
                vec![*source_anchor]
            };
            let target_anchor = Time::new(*target_frame, fps).ok();
            for source in source_times {
                let target = target_anchor
                    .and_then(|target| shift_workflow_time(source, *source_anchor, target).ok());
                let Some(target) = target else { continue };
                let target_frame = workflow_key_frame(target, fps, frames).0;
                let fraction = if last == 0 {
                    0.5
                } else {
                    (target_frame as f32 / last as f32).clamp(0., 1.)
                };
                let center = egui::pos2(
                    plot_left + (plot_right - plot_left).max(0.) * fraction,
                    lane.center().y,
                );
                let radius = 6.;
                let points = vec![
                    egui::pos2(center.x, center.y - radius),
                    egui::pos2(center.x + radius, center.y),
                    egui::pos2(center.x, center.y + radius),
                    egui::pos2(center.x - radius, center.y),
                ];
                ui.painter()
                    .with_clip_rect(lane.intersect(ui.clip_rect()))
                    .add(egui::Shape::convex_polygon(
                        points,
                        ghost_color,
                        egui::Stroke::new(1., Color32::WHITE),
                    ));
            }
        }
        for (clipped, left) in [(&left_clipped, true), (&right_clipped, false)] {
            if clipped.is_empty() {
                continue;
            }
            let rect = Rect::from_min_size(
                egui::pos2(
                    if left {
                        lane.left()
                    } else {
                        lane.right() - 24.
                    },
                    lane.top(),
                ),
                egui::vec2(24., lane.height()),
            )
            .intersect(lane)
            .intersect(ui.clip_rect());
            let badge = if left { "−" } else { "+" };
            let tooltip = clipped
                .iter()
                .map(|key| workflow_key_tooltip(*key, fps, frames))
                .collect::<Vec<_>>()
                .join("\n");
            let tooltip = format!("{} clipped keys\n{tooltip}", clipped.len());
            let target = if left {
                *clipped.last().expect("nonempty clipped keys")
            } else {
                clipped[0]
            };
            let response = ui
                .interact(
                    rect,
                    identity.with(("workflow-effect-key-edge", property, left)),
                    egui::Sense::click(),
                )
                .on_hover_text(tooltip);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                badge,
                egui::FontId::proportional(13.),
                Color32::from_rgb(214, 220, 230),
            );
            if response.clicked() {
                interaction.selected = Some((property.to_owned(), target));
            }
        }
        let forward = ui
            .add_enabled(next.is_some(), egui::Button::new("›").frame(false))
            .on_hover_text(next.map_or_else(
                || format!("No next {property} key"),
                |key| workflow_key_tooltip(key, fps, frames),
            ));
        if forward.clicked() {
            interaction.selected = next.map(|time| (property.to_owned(), time));
        }
        if interaction.selected.is_some() {
            interaction.focused_property = Some(property.to_owned());
        }
    });
    interaction.row_rect = Some(row.response.rect);
    row.response.rect
}

fn workflow_effect_key_value_bounds(
    effect: &aetherflow_headless::document::Effect,
    property: &str,
) -> Option<(f64, f64, bool)> {
    let (minimum, maximum) = if property == "amount" {
        let range = aetherflow_headless::effects::range(&effect.kind);
        (*range.start(), *range.end())
    } else if let Some((_, _, _, minimum, maximum)) =
        aetherflow_headless::effects::parameters(&effect.kind)
            .into_iter()
            .find(|(id, _, _, _, _)| *id == property)
    {
        (minimum, maximum)
    } else if let Some(parameter) = aetherflow_headless::plugin_api::bundled_manifest(&effect.kind)
        .and_then(|manifest| {
            manifest
                .parameters
                .iter()
                .find(|parameter| parameter.id == property)
        })
    {
        (
            parameter.minimum.as_ref()?.as_f64()?,
            parameter.maximum.as_ref()?.as_f64()?,
        )
    } else if let Some(parameter) = aetherflow_headless::plugin_api::external_effect_manifest(
        &effect.kind,
    )
    .and_then(|manifest| {
        manifest
            .parameters
            .into_iter()
            .find(|parameter| parameter.id == property)
    }) {
        (parameter.minimum?.as_f64()?, parameter.maximum?.as_f64()?)
    } else {
        return None;
    };
    (minimum.is_finite() && maximum.is_finite() && minimum <= maximum).then_some((
        minimum,
        maximum,
        aetherflow_headless::effects::parameter_is_integer(&effect.kind, property),
    ))
}

#[allow(clippy::too_many_arguments)] // Carries the selected key and workflow UI context into the inline row.
fn workflow_effect_key_value_editor(
    ui: &mut egui::Ui,
    identity: egui::Id,
    effect: &aetherflow_headless::document::Effect,
    property: &str,
    fps: i64,
    frames: i64,
    selected: &[Time],
    focus: Option<&WorkflowKeyFocus>,
    draft: Option<&WorkflowKeyValueDraft>,
    generation: u64,
    modal_open: bool,
) -> WorkflowKeyValueEvent {
    let mut event = WorkflowKeyValueEvent::default();
    if let Some(draft) = draft {
        if modal_open {
            event.cancel = true;
            return event;
        }
        let same_property =
            draft.target.property == property && focus.is_some_and(|focus| focus == &draft.target);
        if !same_property {
            return event;
        }
        let track = effect.animation.get(property);
        if track != Some(&draft.before_track)
            || !track.is_some_and(|track| {
                track.keys.iter().any(|key| {
                    key.time.compare(draft.time).is_eq() && key.value == draft.before_value
                })
            })
        {
            event.cancel = true;
            return event;
        }
    }
    if modal_open {
        return event;
    }
    let target = if let Some(draft) = draft.filter(|draft| draft.target.property == property) {
        Some((draft.target.clone(), draft.time))
    } else if selected.len() == 1 {
        focus
            .filter(|focus| focus.property == property)
            .map(|focus| (focus.clone(), selected[0]))
    } else {
        None
    };
    let Some((target, key_time)) = target else {
        return event;
    };
    let Some((minimum, maximum, integer)) = workflow_effect_key_value_bounds(effect, property)
    else {
        return event;
    };
    let Some(track) = effect.animation.get(property) else {
        return event;
    };
    let Some(key) = track
        .keys
        .iter()
        .find(|key| key.time.compare(key_time).is_eq())
    else {
        return event;
    };
    let Some(stored_value) = key.value.as_f64() else {
        return event;
    };
    let (before_track, before_value) = draft
        .filter(|draft| draft.target == target && draft.time.compare(key_time).is_eq())
        .map(|draft| (draft.before_track.clone(), draft.before_value.clone()))
        .unwrap_or_else(|| (track.clone(), key.value.clone()));
    let mut value = draft
        .filter(|draft| draft.target == target && draft.time.compare(key_time).is_eq())
        .map_or(stored_value, |draft| draft.value);

    ui.horizontal(|ui| {
        let label = ui.label("Key value");
        label.on_hover_text(format!(
            "Edits this stored key · {}",
            workflow_key_tooltip(key_time, fps, frames)
        ));
        let widget_id = identity.with((
            "workflow-key-value",
            &target.workflow_id,
            &target.node_id,
            property,
            key_time.num,
            key_time.den,
            generation,
        ));
        let response = ui
            .push_id(widget_id, |ui| {
                if integer {
                    let mut integer_value = value.round().clamp(minimum, maximum) as i64;
                    let response = ui.add(
                        icons::Number::new(&mut integer_value)
                            .range(minimum.ceil() as i64..=maximum.floor() as i64)
                            .speed(1.0),
                    );
                    value = integer_value as f64;
                    response
                } else {
                    ui.add(
                        icons::Number::new(&mut value)
                            .range(minimum..=maximum)
                            .speed(((maximum - minimum) * 0.01).max(0.001)),
                    )
                }
            })
            .inner;
        event.rect = Some(response.rect);
        let pressed_outside = ui.input(|input| input.pointer.primary_pressed())
            && ui
                .input(|input| input.pointer.interact_pos())
                .is_some_and(|position| !response.rect.contains(position));
        if draft.is_some_and(|draft| draft.target == target)
            && pressed_outside
            && !response.changed()
        {
            event.cancel = true;
            return;
        }
        let editing_started = response.clicked() || response.drag_started() || response.has_focus();
        let drag_active = response.dragged() && !response.drag_stopped();
        let accepted_without_change = ui.input(|input| {
            input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Tab)
        });
        if ui.input(|input| input.key_pressed(egui::Key::Escape))
            && draft.is_some_and(|draft| draft.target == target)
        {
            event.cancel = true;
        } else if draft.is_some_and(|draft| draft.target == target)
            && !response.changed()
            && (response.lost_focus() || accepted_without_change)
        {
            // A no-op Enter/Tab/blur still ends Number's private edit session.
            // Drop our matching draft too, so it cannot keep exposing a
            // single-key editor after selection changes.
            event.finish = true;
        } else if value.is_finite() && value >= minimum && value <= maximum {
            let candidate = WorkflowKeyValueDraft {
                target: target.clone(),
                time: key_time,
                before_track: before_track.clone(),
                before_value: before_value.clone(),
                value,
            };
            if response.drag_stopped() {
                event.commit = Some(WorkflowKeyValueCommit {
                    target: candidate.target,
                    time: candidate.time,
                    before_track: candidate.before_track,
                    before_value: candidate.before_value,
                    value: candidate.value,
                    expected_track: None,
                    preview_frame: 0,
                });
            } else if drag_active || (response.changed() && !response.dragged()) {
                if response.dragged() {
                    event.draft = Some(candidate);
                } else {
                    event.commit = Some(WorkflowKeyValueCommit {
                        target: candidate.target,
                        time: candidate.time,
                        before_track: candidate.before_track,
                        before_value: candidate.before_value,
                        value: candidate.value,
                        expected_track: None,
                        preview_frame: 0,
                    });
                }
            } else if editing_started {
                event.draft = Some(candidate);
            }
        }
    });
    event
}

fn workflow_range_key_times(centers: &[(Time, egui::Pos2)], start_x: f32, end_x: f32) -> Vec<Time> {
    let left = start_x.min(end_x);
    let right = start_x.max(end_x);
    let mut times = centers
        .iter()
        .filter_map(|(time, center)| (center.x >= left && center.x <= right).then_some(*time))
        .collect::<Vec<_>>();
    times.sort_by(|left, right| left.compare(*right));
    times.dedup_by(|left, right| left.compare(*right).is_eq());
    times
}

fn workflow_range_selection(prior: &[Time], selected: &[Time], additive: bool) -> Vec<Time> {
    let mut times = if additive { prior.to_vec() } else { Vec::new() };
    times.extend_from_slice(selected);
    times.sort_by(|left, right| left.compare(*right));
    times.dedup_by(|left, right| left.compare(*right).is_eq());
    times
}

#[cfg(test)]
#[test]
fn workflow_range_selection_replaces_or_unions_in_time_order() {
    let first = Time::new(1, 4).unwrap();
    let second = Time::new(1, 2).unwrap();
    let third = Time::new(3, 4).unwrap();
    let replaced = workflow_range_selection(&[first, second], &[third], false);
    assert_eq!(replaced, vec![third]);
    let union = workflow_range_selection(&[second, first], &[third, first], true);
    assert_eq!(union, vec![first, second, third]);
}

fn workflow_key_tooltip(time: Time, fps: i64, frames: i64) -> String {
    let (frame, exact) = workflow_key_frame(time, fps, frames);
    let last = Time::new(frames.saturating_sub(1).max(0), fps).expect("valid workflow frame time");
    if time.num < 0 || time.compare(last).is_gt() {
        return format!(
            "Key at {}/{} s is outside the workflow range · preview clamps to frame {frame}; key time stays unchanged; edits use the preview frame",
            time.num, time.den
        );
    }
    if exact {
        format!(
            "Key at {}/{} s · workflow frame {frame}; edits use the preview frame",
            time.num, time.den
        )
    } else {
        format!(
            "Key at {}/{} s · nearest workflow frame {frame}; key time stays unchanged; edits use the preview frame",
            time.num, time.den
        )
    }
}
fn inspector_fit_label(text: &str, width: f32) -> String {
    let max_chars = ((width - 58.).max(0.) / 7.).floor() as usize;
    let chars: Vec<_> = text.chars().collect();
    if chars.len() <= max_chars {
        text.to_owned()
    } else if max_chars <= 1 {
        "…".into()
    } else {
        chars[..max_chars - 1].iter().collect::<String>() + "…"
    }
}
fn port_color(port: &str) -> Color32 {
    match port {
        "Captions" => Color32::from_rgb(103, 194, 217),
        "Audio" => Color32::from_rgb(235, 184, 95),
        "Geometry" => Color32::from_rgb(106, 195, 150),
        _ => Color32::from_rgb(112, 140, 160),
    }
}
impl Studio {
    #[cfg(any(target_os = "macos", test))]
    pub(super) fn workflow_effect_key_duplicate_state(
        &self,
        session_id: u64,
        revision: u64,
    ) -> (bool, bool) {
        let state = &self.authoring.nodes.workflows;
        let focused = state.key_drag.is_none()
            && state.key_range_drag.is_none()
            && !state.legacy
            && state.key_lane_focus.as_ref().is_some_and(|focus| {
                focus.session_id == session_id
                    && focus.revision == revision
                    && focus.session_id == self.session.session_id()
                    && focus.revision == self.session.revision()
                    && focus.workflow_id == state.active
                    && state.selected.as_deref() == Some(focus.node_id.as_str())
            });
        (focused, focused && !state.key_selection.is_empty())
    }

    #[cfg(any(target_os = "macos", test))]
    pub(super) fn workflow_effect_key_cut_enabled(&self, session_id: u64, revision: u64) -> bool {
        let state = &self.authoring.nodes.workflows;
        state.key_drag.is_none()
            && state.key_range_drag.is_none()
            && !state.legacy
            && !state.key_selection.is_empty()
            && state.key_lane_focus.as_ref().is_some_and(|focus| {
                focus.session_id == session_id
                    && focus.revision == revision
                    && focus.session_id == self.session.session_id()
                    && focus.revision == self.session.revision()
                    && focus.workflow_id == state.active
                    && state.selected.as_deref() == Some(focus.node_id.as_str())
            })
    }

    pub(super) fn workflow_effect_key_shortcut(&mut self, ctx: &egui::Context) -> bool {
        self.workflow_effect_key_action_inner(ctx, None)
    }

    pub(super) fn workflow_effect_key_action(&mut self, ctx: &egui::Context, action: &str) -> bool {
        self.workflow_effect_key_action_inner(ctx, Some(action))
    }

    fn workflow_effect_key_action_inner(
        &mut self,
        ctx: &egui::Context,
        requested_action: Option<&str>,
    ) -> bool {
        let modal_open = self.dialog_open();
        let snapshot = self.session.snapshot();
        let (primary_pressed, pointer_pos) = ctx.input(|input| {
            (
                input.pointer.button_pressed(egui::PointerButton::Primary),
                input.pointer.interact_pos(),
            )
        });
        let native_menus = self.native_menus();
        let state = &mut self.authoring.nodes.workflows;
        let had_lane_target = state.key_lane_focus.is_some();
        let duplicate_intent = requested_action == Some("duplicate")
            || (requested_action.is_none()
                && !native_menus
                && ctx.input(|input| {
                    input.modifiers.command
                        && !input.modifiers.shift
                        && input.key_pressed(egui::Key::D)
                }));
        let drag_stale = state.key_drag.as_ref().is_some_and(|drag| {
            drag.target.session_id != snapshot.session_id
                || drag.target.revision != snapshot.revision
                || drag.target.workflow_id != state.active
                || state.selected.as_deref() != Some(drag.target.node_id.as_str())
        });
        let range_stale = state.key_range_drag.as_ref().is_some_and(|range| {
            range.target.session_id != snapshot.session_id
                || range.target.revision != snapshot.revision
                || range.target.workflow_id != state.active
                || state.selected.as_deref() != Some(range.target.node_id.as_str())
                || state.preview_frame != range.original_frame
        });
        let focus_stale = state.key_lane_focus.as_ref().is_some_and(|focus| {
            focus.session_id != snapshot.session_id
                || focus.revision != snapshot.revision
                || focus.workflow_id != state.active
                || state.legacy
                || state.selected.as_deref() != Some(focus.node_id.as_str())
        });
        let stale_duplicate_target =
            duplicate_intent && had_lane_target && (drag_stale || range_stale || focus_stale);
        if drag_stale || range_stale {
            state.key_drag = None;
            state.key_range_drag = None;
            state.key_lane_focus = None;
            state.key_selection.clear();
            state.key_lane_rect = None;
            state.key_lane_owner_rect = None;
            state.key_seek = None;
        }
        if modal_open {
            state.key_range_drag = None;
            if let Some(drag) = state.key_drag.take() {
                state.preview_frame = drag.original_frame;
                state.key_seek = drag.prior_seek;
            }
            state.key_lane_focus = None;
            state.key_lane_rect = None;
            state.key_lane_owner_rect = None;
            state.key_selection.clear();
            state.key_delete_latched = false;
            return false;
        }
        if requested_action.is_none()
            && ctx.input(|input| input.key_pressed(egui::Key::Escape))
            && (state.key_drag.is_some() || state.key_range_drag.is_some())
            && !ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if let Some(range) = state.key_range_drag.take() {
                state.preview_frame = range.original_frame;
                state.key_seek = range.prior_seek;
                state.key_selection = range.prior_selection;
                state.key_lane_focus = range.prior_focus;
                state.key_lane_rect = range.prior_lane_rect;
            }
            if let Some(drag) = state.key_drag.take() {
                state.preview_frame = drag.original_frame;
                state.key_seek = drag.prior_seek;
                state.key_selection = drag.prior_selection;
                state.key_lane_focus = drag.prior_focus;
                state.key_lane_rect = drag.prior_lane_rect;
            }
            return true;
        }

        if ctx.egui_wants_keyboard_input() {
            state.key_delete_latched = false;
            state.key_range_drag = None;
            if let Some(drag) = state.key_drag.take() {
                state.preview_frame = drag.original_frame;
                state.key_seek = drag.prior_seek;
                state.key_selection = drag.prior_selection;
                state.key_lane_focus = drag.prior_focus;
                state.key_lane_rect = drag.prior_lane_rect;
            }
            if state.key_value_draft.is_some()
                && (!primary_pressed
                    || pointer_pos.is_some_and(|pointer| {
                        state
                            .key_lane_owner_rect
                            .or(state.key_lane_rect)
                            .is_some_and(|rect| rect.contains(pointer))
                    }))
            {
                // The inline key editor owns this text focus. Keep its
                // selection and layout through same-Inspector pointer blur so
                // the clicked control/lane can receive the event.
                return false;
            }
            if state.key_value_draft.is_some() && primary_pressed {
                state.key_value_draft = None;
                state.key_value_generation = state.key_value_generation.wrapping_add(1);
            }
            state.key_seek = None;
            state.key_selection.clear();
            state.key_lane_focus = None;
            state.key_lane_rect = None;
            state.key_lane_owner_rect = None;
            return false;
        }

        if requested_action.is_none() && primary_pressed {
            if let (Some(rect), Some(pointer)) = (
                state.key_lane_owner_rect.or(state.key_lane_rect),
                pointer_pos,
            ) {
                if !rect.contains(pointer) {
                    state.key_range_drag = None;
                    if let Some(drag) = state.key_drag.take() {
                        state.preview_frame = drag.original_frame;
                        state.key_seek = drag.prior_seek;
                    }
                    state.key_lane_focus = None;
                    state.key_selection.clear();
                    state.key_lane_rect = None;
                    state.key_lane_owner_rect = None;
                }
            }
        }

        if state.key_range_drag.is_some() {
            if matches!(
                requested_action,
                Some("copy" | "cut" | "paste" | "select_all" | "delete" | "duplicate")
            ) {
                return true;
            }
            let consumed = ctx.input_mut(|input| {
                let command = input.modifiers.command;
                let mut consumed = input.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                    || input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace);
                if command {
                    consumed |= input.consume_key(input.modifiers, egui::Key::C);
                    consumed |= input.consume_key(input.modifiers, egui::Key::X);
                    consumed |= input.consume_key(input.modifiers, egui::Key::V);
                    consumed |= input.consume_key(input.modifiers, egui::Key::A);
                    consumed |= input.consume_key(input.modifiers, egui::Key::D);
                }
                consumed
            });
            if consumed {
                return true;
            }
        }

        let delete_down = ctx.input(|input| {
            input.key_down(egui::Key::Delete) || input.key_down(egui::Key::Backspace)
        });
        if requested_action.is_none() && state.key_delete_latched {
            if !delete_down {
                state.key_delete_latched = false;
            } else {
                ctx.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Delete);
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace);
                });
                return true;
            }
        }

        let Some(focus) = state.key_lane_focus.clone() else {
            if stale_duplicate_target {
                if requested_action.is_none() {
                    ctx.input_mut(|input| {
                        input.consume_key(input.modifiers, egui::Key::D);
                    });
                }
                return true;
            }
            return false;
        };
        if focus.session_id != snapshot.session_id
            || focus.revision != snapshot.revision
            || focus.workflow_id != state.active
            || state.legacy
            || state.selected.as_deref() != Some(focus.node_id.as_str())
        {
            state.key_seek = None;
            state.key_selection.clear();
            state.key_lane_focus = None;
            state.key_lane_rect = None;
            state.key_lane_owner_rect = None;
            state.key_drag = None;
            state.key_range_drag = None;
            if duplicate_intent {
                if requested_action.is_none() {
                    ctx.input_mut(|input| {
                        input.consume_key(input.modifiers, egui::Key::D);
                    });
                }
                return true;
            }
            return false;
        }

        let action = if let Some(action) = requested_action {
            Some(action)
        } else if native_menus {
            None
        } else {
            ctx.input_mut(|input| {
                let command = input.modifiers.command;
                if !command {
                    return None;
                }
                if input.consume_key(input.modifiers, egui::Key::C) {
                    Some("copy")
                } else if input.consume_key(input.modifiers, egui::Key::X) {
                    Some("cut")
                } else if input.consume_key(input.modifiers, egui::Key::V) {
                    Some("paste")
                } else if input.consume_key(input.modifiers, egui::Key::A) {
                    Some("select_all")
                } else if !input.modifiers.shift && input.consume_key(input.modifiers, egui::Key::D)
                {
                    Some("duplicate")
                } else {
                    None
                }
            })
        };
        if state.key_drag.is_some()
            && matches!(
                action,
                Some("cut" | "copy" | "paste" | "select_all" | "duplicate")
            )
        {
            return true;
        }
        if action == Some("duplicate") && state.key_selection.is_empty() {
            return true;
        }
        if matches!(
            action,
            Some("copy" | "cut" | "paste" | "select_all" | "duplicate")
        ) {
            let mut book = match wf::read(&snapshot.document) {
                Ok(book) => book,
                Err(_) => return true,
            };
            let Some(effect) = book
                .workflows
                .iter()
                .find(|workflow| workflow.id == focus.workflow_id)
                .and_then(|workflow| {
                    workflow
                        .nodes
                        .iter()
                        .find(|node| node.id == focus.node_id && node.kind == "effect")
                })
                .and_then(|node| node.effect.as_ref())
            else {
                state.key_lane_focus = None;
                state.key_lane_rect = None;
                state.key_lane_owner_rect = None;
                state.key_seek = None;
                state.key_selection.clear();
                return true;
            };
            if action == Some("select_all") {
                let mut times = effect
                    .animation
                    .get(&focus.property)
                    .into_iter()
                    .flat_map(|track| track.keys.iter().map(|key| key.time))
                    .collect::<Vec<_>>();
                times.sort_by(|left, right| left.compare(*right));
                state.key_selection = times;
                self.status = format!(
                    "Selected {} {} effect key(s)",
                    state.key_selection.len(),
                    focus.property
                );
                return true;
            }
            if action == Some("copy") {
                match workflow_effect_key_clipboard(effect, &focus.property, &state.key_selection) {
                    Ok(Some(clipboard)) => {
                        let count = clipboard.keys.len();
                        state.key_clipboard = Some(clipboard);
                        self.status = format!("Copied {count} selected {} key(s)", focus.property);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        state.key_selection.clear();
                        state.key_seek = None;
                        self.status = error;
                    }
                }
                return true;
            }
            if action == Some("cut") {
                let clipboard = match workflow_effect_key_clipboard(
                    effect,
                    &focus.property,
                    &state.key_selection,
                ) {
                    Ok(Some(clipboard)) => clipboard,
                    Ok(None) => return true,
                    Err(error) => {
                        self.status = error;
                        return true;
                    }
                };
                let selected_times = state.key_selection.clone();
                let preview_frame = state.preview_frame;
                let Some(workflow) = book
                    .workflows
                    .iter_mut()
                    .find(|workflow| workflow.id == focus.workflow_id)
                else {
                    return true;
                };
                let sample_time = Time::new(
                    (workflow.frames as i64 - 1).min(preview_frame.max(0)),
                    workflow.fps as i64,
                )
                .unwrap_or_else(|_| Time::new(0, 1).expect("zero time"));
                let Some(effect) = workflow
                    .nodes
                    .iter_mut()
                    .find(|node| node.id == focus.node_id && node.kind == "effect")
                    .and_then(|node| node.effect.as_mut())
                else {
                    return true;
                };
                match remove_workflow_effect_keys(
                    effect,
                    &focus.property,
                    &selected_times,
                    sample_time,
                ) {
                    Ok(true) => {
                        let mut next = snapshot.document.clone();
                        match wf::store(&mut next, &book) {
                            Ok(()) => {
                                let revision_before = snapshot.revision;
                                self.replace_project(next);
                                let accepted = self.session.snapshot();
                                let removed = wf::read(&accepted.document).is_ok_and(|book| {
                                    book.workflows
                                        .iter()
                                        .find(|workflow| workflow.id == focus.workflow_id)
                                        .and_then(|workflow| {
                                            workflow.nodes.iter().find(|node| {
                                                node.id == focus.node_id && node.kind == "effect"
                                            })
                                        })
                                        .and_then(|node| node.effect.as_ref())
                                        .is_some_and(|effect| {
                                            effect.animation.get(&focus.property).is_none_or(
                                                |track| {
                                                    selected_times.iter().all(|time| {
                                                        track.keys.iter().all(|key| {
                                                            !key.time.compare(*time).is_eq()
                                                        })
                                                    })
                                                },
                                            )
                                        })
                                });
                                if accepted.revision > revision_before && removed {
                                    let workflow_state = &mut self.authoring.nodes.workflows;
                                    workflow_state.key_clipboard = Some(clipboard);
                                    workflow_state.key_selection.clear();
                                    workflow_state.key_seek = None;
                                    workflow_state.key_drag = None;
                                    workflow_state.key_range_drag = None;
                                    let mut accepted_focus = focus.clone();
                                    accepted_focus.session_id = accepted.session_id;
                                    accepted_focus.revision = accepted.revision;
                                    workflow_state.key_lane_focus = Some(accepted_focus);
                                    self.status = format!(
                                        "Cut {} {} effect key(s)",
                                        selected_times.len(),
                                        focus.property
                                    );
                                }
                            }
                            Err(error) => self.status = error,
                        }
                    }
                    Ok(false) => {}
                    Err(error) => self.status = error,
                }
                return true;
            }
            let duplicate = action == Some("duplicate");
            let clipboard = if duplicate {
                None
            } else if let Some(clipboard) = state.key_clipboard.clone() {
                Some(clipboard)
            } else {
                return true;
            };
            let Some(workflow) = book
                .workflows
                .iter_mut()
                .find(|workflow| workflow.id == focus.workflow_id)
            else {
                return true;
            };
            let target_frame_count = workflow.frames as i64;
            let workflow_fps = workflow.fps as i64;
            let Some(effect) = workflow
                .nodes
                .iter_mut()
                .find(|node| node.id == focus.node_id && node.kind == "effect")
                .and_then(|node| node.effect.as_mut())
            else {
                return true;
            };
            let result = if duplicate {
                duplicate_workflow_effect_keys(
                    effect,
                    &focus.property,
                    &state.key_selection,
                    workflow_fps,
                )
            } else {
                let target = Time::new(state.preview_frame, workflow_fps)
                    .expect("validated workflow frame and FPS");
                paste_workflow_effect_keys(
                    effect,
                    &focus.property,
                    target,
                    clipboard.as_ref().expect("paste has a clipboard"),
                )
            };
            match result {
                Ok(targets) => {
                    let mut next = snapshot.document;
                    match wf::store(&mut next, &book) {
                        Ok(()) => {
                            let revision_before = snapshot.revision;
                            self.replace_project(next);
                            let accepted = self.session.snapshot();
                            let persisted = wf::read(&accepted.document).is_ok_and(|book| {
                                book.workflows
                                    .iter()
                                    .find(|workflow| workflow.id == focus.workflow_id)
                                    .and_then(|workflow| {
                                        workflow.nodes.iter().find(|node| node.id == focus.node_id)
                                    })
                                    .and_then(|node| node.effect.as_ref())
                                    .and_then(|effect| effect.animation.get(&focus.property))
                                    .is_some_and(|track| {
                                        targets.iter().all(|target| {
                                            track
                                                .keys
                                                .iter()
                                                .any(|key| key.time.compare(*target).is_eq())
                                        })
                                    })
                            });
                            if accepted.revision > revision_before && persisted {
                                let (seek_frame, _) = if duplicate {
                                    workflow_key_frame(targets[0], workflow_fps, target_frame_count)
                                } else {
                                    (self.authoring.nodes.workflows.preview_frame, true)
                                };
                                if duplicate {
                                    self.authoring.nodes.workflows.preview_frame = seek_frame;
                                }
                                let mut accepted_focus = focus;
                                accepted_focus.session_id = accepted.session_id;
                                accepted_focus.revision = accepted.revision;
                                self.authoring.nodes.workflows.key_lane_focus =
                                    Some(accepted_focus.clone());
                                self.authoring.nodes.workflows.key_selection = targets.clone();
                                self.authoring.nodes.workflows.key_seek = Some(WorkflowKeySeek {
                                    session_id: accepted.session_id,
                                    revision: accepted.revision,
                                    workflow_id: accepted_focus.workflow_id,
                                    node_id: accepted_focus.node_id,
                                    property: accepted_focus.property,
                                    key_time: targets[0],
                                    frame: seek_frame,
                                });
                                self.status = if duplicate {
                                    format!("Duplicated {} effect key(s)", targets.len())
                                } else {
                                    format!("Pasted {} effect key(s)", targets.len())
                                };
                            }
                        }
                        Err(error) => self.status = error,
                    }
                }
                Err(error) => self.status = error,
            }
            return true;
        }

        let selected_times = state.key_selection.clone();
        if selected_times.is_empty() {
            let delete = if requested_action == Some("delete") {
                true
            } else if requested_action.is_none() {
                ctx.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                        || input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
                })
            } else {
                false
            };
            if delete {
                if requested_action.is_none() {
                    state.key_delete_latched = true;
                }
                return true;
            }
            return false;
        }

        let mut book = match wf::read(&snapshot.document) {
            Ok(book) => book,
            Err(_) => return false,
        };
        let key_count_matches = book
            .workflows
            .iter()
            .find(|workflow| workflow.id == focus.workflow_id)
            .and_then(|workflow| {
                workflow
                    .nodes
                    .iter()
                    .find(|node| node.id == focus.node_id && node.kind == "effect")
            })
            .and_then(|node| node.effect.as_ref())
            .and_then(|effect| effect.animation.get(&focus.property))
            .is_some_and(|track| {
                selected_times
                    .iter()
                    .all(|time| track.keys.iter().any(|key| key.time.compare(*time).is_eq()))
            });
        if !key_count_matches {
            state.key_selection.clear();
            state.key_seek = None;
            state.key_lane_focus = None;
            state.key_lane_rect = None;
            state.key_lane_owner_rect = None;
            return false;
        }
        let delete = if requested_action == Some("delete") {
            true
        } else if requested_action.is_none() {
            ctx.input_mut(|input| {
                input.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                    || input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
            })
        } else {
            false
        };
        if !delete {
            return false;
        }
        if requested_action.is_none() {
            state.key_delete_latched = true;
        }

        let workflow = book
            .workflows
            .iter_mut()
            .find(|workflow| workflow.id == focus.workflow_id)
            .expect("validated workflow key owner");
        let effect = workflow
            .nodes
            .iter_mut()
            .find(|node| node.id == focus.node_id)
            .and_then(|node| node.effect.as_mut())
            .expect("validated workflow effect owner");
        let sample_time = Time::new(
            (workflow.frames as i64 - 1).min(state.preview_frame.max(0)),
            workflow.fps as i64,
        )
        .unwrap_or_else(|_| Time::new(0, 1).expect("zero time"));
        match remove_workflow_effect_keys(effect, &focus.property, &selected_times, sample_time) {
            Ok(true) => {
                let mut next = snapshot.document;
                match wf::store(&mut next, &book) {
                    Ok(()) => {
                        state.key_seek = None;
                        state.key_selection.clear();
                        state.key_lane_focus = None;
                        state.key_lane_rect = None;
                        state.key_lane_owner_rect = None;
                        state.key_drag = None;
                        state.key_range_drag = None;
                        self.replace_project(next);
                    }
                    Err(error) => self.status = error,
                }
            }
            Ok(false) => {}
            Err(error) => self.status = error,
        }
        true
    }

    fn queue_workflow_outputs(&mut self, workflow: &wf::Workflow) -> Result<(), String> {
        if workflow.frames as i64 > export::MAX_EXPORT_FRAMES {
            return Err("Workflow exceeds the render queue frame limit".into());
        }
        let snapshot = self.session.snapshot();
        let batch = wf::render_batch(&snapshot.document, workflow)?;
        if self.alpha.queue.len() + batch.len() > 32 {
            return Err("Render queue cannot hold the complete batch".into());
        }
        let settings = self.ux.prefs.render_defaults.clone().unwrap_or_default();
        if !settings.folder.is_dir() {
            return Err("Set an existing output folder in Render Queue settings first".into());
        }
        let mut jobs = vec![];
        for (name, mut document) in batch {
            let path = settings.folder.join(name);
            if path.exists() || self.alpha.queue.iter().any(|job| job.path == path) {
                return Err(format!(
                    "Output destination already exists or is queued: {}",
                    path.display()
                ));
            }
            export::set_image_format(&mut document, settings.image_format);
            aetherflow_headless::provenance::attach(
                &mut document,
                std::path::Path::new(&self.path),
                self.ux.prefs.embed_project_path,
            );
            jobs.push(alpha::QueuedRender {
                enabled: true,
                document,
                revision: snapshot.revision,
                path,
                first: 0,
                last: workflow.frames as i64 - 1,
                movie: settings.movie,
                codec: settings.codec,
                keep_sequence: settings.keep_sequence,
            });
        }
        let count = jobs.len();
        self.alpha.queue.extend(jobs);
        self.show_render_queue();
        self.status = format!("Queued {count} named outputs from one project revision");
        Ok(())
    }

    fn save_workflows(&mut self, book: &wf::Book) {
        let mut doc = self.session.snapshot().document;
        for effect in book
            .workflows
            .iter()
            .flat_map(|workflow| &workflow.nodes)
            .filter_map(|node| node.effect.as_ref())
        {
            editor::admit_particle_appearance_features(&mut doc, effect);
        }
        match wf::store(&mut doc, book) {
            Ok(()) => self.replace_project(doc),
            Err(e) => self.status = e,
        }
    }
    fn commit_timeline_action(
        &mut self,
        workflow_id: &str,
        action: TimelineCanvasAction,
    ) -> Result<wf::Book, String> {
        let document = self.session.snapshot().document;
        let next = match action {
            TimelineCanvasAction::Connect {
                target,
                input,
                source,
            } => wf::connect_timeline_input(
                &document,
                workflow_id,
                &target,
                input,
                &source.node,
                &source.port,
            )?,
            TimelineCanvasAction::Disconnect { target, input } => {
                wf::disconnect_timeline_input(&document, workflow_id, &target, input)?
            }
            TimelineCanvasAction::Reorder { target, from, to } => {
                wf::reorder_composition_rows(&document, workflow_id, &target, from, to)?
            }
            TimelineCanvasAction::ReorderPrecomp { target, from, to } => {
                let mut book = wf::read(&document)?;
                let node = book
                    .workflows
                    .iter_mut()
                    .find(|workflow| workflow.id == workflow_id)
                    .and_then(|workflow| {
                        workflow
                            .nodes
                            .iter_mut()
                            .find(|node| node.id == target && node.kind == "precomp")
                    })
                    .ok_or("Pre-comp node missing")?;
                wf::reorder_precomp_inputs(node, from, to)?;
                let mut next = document.clone();
                wf::store(&mut next, &book)?;
                next
            }
            TimelineCanvasAction::ConvertOverlay {
                target,
                overlay,
                input,
            } => wf::convert_overlay_to_timeline(&document, workflow_id, &target, overlay, input)?,
        };
        let book = wf::read(&next)?;
        self.replace_project(next);
        Ok(book)
    }
    pub(super) fn delete_workflow_node(&mut self) {
        if self.authoring.nodes.workflows.legacy {
            return;
        }
        let document = self.session.snapshot().document;
        let Ok(mut book) = wf::read(&document) else {
            return;
        };
        let node_canvas_focused = self.smart_viewer_canvas_focused();
        let state = &mut self.authoring.nodes.workflows;
        if let Some(w) = book.workflows.iter_mut().find(|w| w.id == state.active) {
            if !state.selected_links.is_empty() && !node_canvas_focused {
                let selected = std::mem::take(&mut state.selected_links);
                let workflow_id = w.id.clone();
                let mut next = document.clone();
                let mut changed = false;
                for ((id, index, timeline), expected) in selected {
                    if timeline {
                        let link = w
                            .nodes
                            .iter()
                            .find(|node| node.id == id)
                            .and_then(|node| node.timeline_inputs.get(index))
                            .and_then(Option::as_ref);
                        if link.is_some_and(|link| {
                            link.node == expected.node && link.port == expected.port
                        }) {
                            match wf::disconnect_timeline_input(&next, &workflow_id, &id, index) {
                                Ok(document) => {
                                    next = document;
                                    changed = true;
                                }
                                Err(error) => {
                                    self.status = error;
                                    return;
                                }
                            }
                        }
                    } else if let Some(input) = w
                        .nodes
                        .iter_mut()
                        .find(|node| node.id == id)
                        .and_then(|node| node.inputs.get_mut(index))
                    {
                        if input.as_ref() == Some(&expected) {
                            *input = None;
                            changed = true;
                        }
                    }
                }
                if changed {
                    let Ok(mut updated) = wf::read(&next) else {
                        return;
                    };
                    if let Some(workflow) = updated
                        .workflows
                        .iter_mut()
                        .find(|item| item.id == workflow_id)
                    {
                        for node in &mut workflow.nodes {
                            if let Some(previous) = w.nodes.iter().find(|item| item.id == node.id) {
                                node.inputs.clone_from(&previous.inputs);
                            }
                        }
                    }
                    match wf::store(&mut next, &updated) {
                        Ok(()) => self.replace_project(next),
                        Err(error) => self.status = error,
                    }
                }
                return;
            }
            if let Some(id) = state.selected.take() {
                if w.nodes
                    .iter()
                    .any(|n| n.id == id && n.kind == "image_output")
                {
                    self.status = "Each workflow keeps its Viewer output".into();
                    return;
                }
                let ids = if node_canvas_focused
                    && state.canvas_state.workflow == w.id
                    && state.canvas_state.selected.contains(&id)
                {
                    state.canvas_state.selected.clone()
                } else {
                    std::collections::BTreeSet::from([id])
                };
                // Use the document-level operation so Composition Input and
                // upstream source deletion also removes owned timeline bridge
                // rows, graph bindings, and sockets in the same undo step.
                let workflow_id = w.id.clone();
                let deletions: Vec<_> = ids
                    .into_iter()
                    .filter(|node_id| {
                        w.nodes
                            .iter()
                            .any(|node| node.id == *node_id && node.kind != "image_output")
                    })
                    .collect();
                let mut updated = document.clone();
                for node_id in deletions {
                    match wf::remove_workflow_node(&updated, &workflow_id, &node_id) {
                        Ok(next) => updated = next,
                        Err(error) => {
                            self.status = error;
                            return;
                        }
                    }
                }
                state.canvas_state.selected.clear();
                state.canvas_state.primary_seen = None;
                state.canvas_state.drag = None;
                self.replace_project(updated);
            }
        }
    }
    pub(super) fn node_editor(&mut self, ui: &mut egui::Ui) {
        if self.authoring.nodes.workflows.legacy {
            if ui.small_button("‹ Workflows").clicked() {
                self.authoring.nodes.workflows.legacy = false;
            }
            self.legacy_node_editor(ui);
            return;
        }
        let snap = self.session.snapshot();
        let doc = &snap.document;
        let mut book = match wf::read(doc) {
            Ok(b) => b,
            Err(e) => {
                ui.label(e);
                return;
            }
        };
        let mut before = book.clone();
        let mut completed_key_move: Option<(WorkflowKeyFocus, Vec<Time>, Time, i64)> = None;
        let mut completed_key_value: Option<WorkflowKeyValueCommit> = None;
        for w in &mut book.workflows {
            ensure_viewer(w);
        }
        let key_value_book_baseline = book.clone();
        if self.authoring.nodes.workflows.session != snap.session_id {
            self.authoring.nodes.workflows = State {
                session: snap.session_id,
                ..Default::default()
            };
        }
        if !book
            .workflows
            .iter()
            .any(|w| w.id == self.authoring.nodes.workflows.active)
        {
            self.authoring.nodes.workflows.active = book.workflows[0].id.clone();
        }
        let active = self.authoring.nodes.workflows.active.clone();
        let modal_open = self.dialog_open();
        if self
            .authoring
            .nodes
            .workflows
            .key_value_draft
            .as_ref()
            .is_some_and(|draft| {
                draft.target.session_id != snap.session_id
                    || draft.target.revision != snap.revision
                    || draft.target.workflow_id != active
                    || self.authoring.nodes.workflows.selected.as_deref()
                        != Some(draft.target.node_id.as_str())
                    || modal_open
            })
        {
            self.authoring.nodes.workflows.key_value_draft = None;
            self.authoring.nodes.workflows.key_value_generation = self
                .authoring
                .nodes
                .workflows
                .key_value_generation
                .wrapping_add(1);
        }
        let mut queue_all = false;
        ui.horizontal(|ui| {
            ui.menu_button("Workflow", |ui| {
                if ui.button("Queue all Render outputs").clicked() {
                    queue_all = true;
                    ui.close();
                }
                if ui.button("New workflow").clicked() {
                    self.add_workflow(&mut book, None);
                    ui.close();
                }
                if ui.button("Duplicate workflow").clicked() {
                    let copy = book.workflows.iter().find(|w| w.id == active).cloned();
                    self.add_workflow(&mut book, copy);
                    ui.close();
                }
                if ui.button("Save preset…").clicked() {
                    if let Some(w) = book.workflows.iter().find(|w| w.id == active) {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Workflow", &["json"])
                            .set_file_name("Workflow.workflow.json")
                            .save_file()
                        {
                            self.status = wf::preset(w)
                                .and_then(|bytes| {
                                    storage::atomic_write(&path, &bytes, storage::Fault::None)
                                        .map_err(|e| e.to_string())
                                })
                                .map_or_else(|e| e, |_| "Workflow preset saved".into());
                        }
                    }
                    ui.close();
                }
                if ui.button("Load preset…").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Workflow", &["json"])
                        .pick_file()
                    {
                        let result = std::fs::metadata(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|m| {
                                if m.len() > 1_048_576 {
                                    Err("Preset exceeds 1 MiB".into())
                                } else {
                                    std::fs::read(&path).map_err(|e| e.to_string())
                                }
                            })
                            .and_then(|b| wf::import(&b, doc));
                        match result {
                            Ok(w) => self.add_workflow(&mut book, Some(w)),
                            Err(e) => self.status = e,
                        }
                    }
                    ui.close();
                }
                if ui.button("Delete workflow").clicked() {
                    book.workflows.retain(|w| w.id != active);
                    if book.workflows.is_empty() {
                        book.workflows
                            .push(wf::new_workflow("workflow-1", "Workflow 1"));
                    }
                    self.authoring.nodes.workflows.active = book.workflows[0].id.clone();
                    ui.close();
                }
                ui.separator();
                if ui.button("Existing layer / composition graphs…").clicked() {
                    self.authoring.nodes.workflows.legacy = true;
                    ui.close();
                }
            });
            egui::ScrollArea::horizontal()
                .id_salt("workflow-tabs")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for w in &book.workflows {
                            if ui
                                .selectable_label(
                                    self.authoring.nodes.workflows.active == w.id,
                                    &w.name,
                                )
                                .clicked()
                            {
                                self.authoring.nodes.workflows.active = w.id.clone();
                            }
                        }
                    });
                });
        });
        let index = book
            .workflows
            .iter()
            .position(|w| w.id == self.authoring.nodes.workflows.active)
            .unwrap_or(0);
        let w = &mut book.workflows[index];
        if self.authoring.nodes.workflows.context != w.id {
            let state = &mut self.authoring.nodes.workflows;
            state.context = w.id.clone();
            state.selected_links.clear();
            state.link_marquee = None;
            state.sequencer_reorder_drag = None;
            state.selected = None;
            state.selected_nodes.clear();
            state.connection = None;
            state.node_drag = None;
            state.timeline_wire_drag = None;
            state.preview = None;
            state.preview_key = None;
            state.preview_frame = 0;
            state.key_seek = None;
            state.key_selection.clear();
            state.key_lane_focus = None;
            state.key_lane_rect = None;
            state.key_lane_owner_rect = None;
            state.key_drag = None;
            state.key_range_drag = None;
        }
        if self
            .authoring
            .nodes
            .workflows
            .key_lane_focus
            .as_ref()
            .is_some_and(|focus| {
                focus.session_id != snap.session_id
                    || focus.revision != snap.revision
                    || focus.workflow_id != w.id
                    || self.authoring.nodes.workflows.selected.as_deref()
                        != Some(focus.node_id.as_str())
            })
        {
            let state = &mut self.authoring.nodes.workflows;
            state.key_seek = None;
            state.key_selection.clear();
            state.key_lane_focus = None;
            state.key_lane_rect = None;
            state.key_lane_owner_rect = None;
            state.key_drag = None;
            state.key_range_drag = None;
        } else if self
            .authoring
            .nodes
            .workflows
            .key_seek
            .as_ref()
            .is_some_and(|seek| seek.frame != self.authoring.nodes.workflows.preview_frame)
        {
            self.authoring.nodes.workflows.key_seek = None;
        }
        let preview_key = format!(
            "{}:{}:{}:{}",
            snap.session_id, snap.revision, w.id, self.authoring.nodes.workflows.preview_frame
        );
        if self.authoring.nodes.workflows.preview_pending_key.as_ref() != Some(&preview_key) {
            if let Some(cancel) = &self.authoring.nodes.workflows.preview_cancel {
                cancel.store(true, std::sync::atomic::Ordering::Release);
            }
        }
        if let Some(rx) = &self.authoring.nodes.workflows.pending {
            match rx.try_recv() {
                Ok((key, result)) => {
                    self.authoring.nodes.workflows.pending = None;
                    self.authoring.nodes.workflows.preview_pending_key = None;
                    self.authoring.nodes.workflows.preview_cancel = None;
                    if key == preview_key && self.gpu_device_lost.is_none() {
                        match result {
                            Ok(output) => {
                                let preview_size = [output.width(), output.height()];
                                match self.present_workflow_gpu_preview(output) {
                                    Ok(texture_id) => {
                                        self.authoring.nodes.workflows.preview = Some(texture_id);
                                        self.authoring.nodes.workflows.preview_size = preview_size;
                                        self.authoring.nodes.workflows.preview_key = Some(key);
                                    }
                                    Err(error) => self.status = error,
                                }
                            }
                            Err(e) => self.status = e,
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.authoring.nodes.workflows.pending = None;
                    self.authoring.nodes.workflows.preview_pending_key = None;
                    self.authoring.nodes.workflows.preview_cancel = None;
                }
                Err(_) => ui.ctx().request_repaint_after(Duration::from_millis(30)),
            }
        }
        let bounds = ui.available_rect_before_wrap();
        let state = &mut self.authoring.nodes.workflows;
        if state.library_width == 0. {
            state.library_width = 160.;
        }
        if state.inspector_width == 0. {
            state.inspector_width = 230.;
        }
        let left = if state.library_hidden {
            18.
        } else {
            state.library_width.min((bounds.width() * 0.25).max(80.))
        };
        let right = if state.inspector_hidden {
            18.
        } else {
            state.inspector_width.min((bounds.width() * 0.32).max(100.))
        };
        let library = Rect::from_min_max(
            bounds.min,
            egui::pos2(bounds.left() + left, bounds.bottom()),
        );
        let inspector =
            Rect::from_min_max(egui::pos2(bounds.right() - right, bounds.top()), bounds.max);
        let canvas = Rect::from_min_max(
            egui::pos2(library.right() + 5., bounds.top()),
            egui::pos2(inspector.left() - 5., bounds.bottom()),
        );
        ui.painter()
            .rect_filled(bounds, 0., Color32::from_rgb(24, 27, 34));
        let state = &mut self.authoring.nodes.workflows;
        let left_toggle = Rect::from_center_size(
            egui::pos2(library.right() - 8., bounds.center().y),
            egui::vec2(16., 32.),
        );
        let right_toggle = Rect::from_center_size(
            egui::pos2(inspector.left() + 8., bounds.center().y),
            egui::vec2(16., 32.),
        );
        if ui
            .put(
                left_toggle,
                egui::Button::new(if state.library_hidden { "›" } else { "‹" }).frame(false),
            )
            .on_hover_text("Collapse / expand Node Library")
            .clicked()
        {
            state.library_hidden = !state.library_hidden;
        }
        if ui
            .put(
                right_toggle,
                egui::Button::new(if state.inspector_hidden { "‹" } else { "›" }).frame(false),
            )
            .on_hover_text("Collapse / expand Inspector")
            .clicked()
        {
            state.inspector_hidden = !state.inspector_hidden;
        }
        let mut add = None;
        if !self.authoring.nodes.workflows.library_hidden {
            let mut lib = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("workflow-library")
                    .max_rect(Rect::from_min_max(
                        library.min + egui::vec2(5., 5.),
                        library.max - egui::vec2(18., 5.),
                    ))
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            lib.set_clip_rect(lib.max_rect().intersect(ui.clip_rect()));
            lib.strong("Node Library");
            lib.add(
                egui::TextEdit::singleline(&mut self.authoring.nodes.workflows.search)
                    .hint_text("Search nodes")
                    .desired_width(left - 12.),
            );
            let filter = self.authoring.nodes.workflows.search.to_lowercase();
            egui::ScrollArea::vertical()
                .id_salt("workflow-library-scroll")
                .show(&mut lib, |ui| {
                    let entries: Vec<_> = [
                        (
                            "video_generate".into(),
                            "Video Generation".into(),
                            "Generation",
                        ),
                        (
                            "image_generate".into(),
                            "Image Generator".into(),
                            "Generation",
                        ),
                        (
                            "hdri_generate".into(),
                            "HDRI Generator".into(),
                            "Generation",
                        ),
                        ("captions".into(), "Caption Source".into(), "Captions"),
                        ("caption_style".into(), "Caption Style".into(), "Captions"),
                        (
                            "caption_publish".into(),
                            "Publish Captions".into(),
                            "Captions",
                        ),
                        (
                            "texture_maps".into(),
                            "Generate Texture Maps".into(),
                            "Materials",
                        ),
                        ("material".into(), "Material".into(), "Materials"),
                        ("mesh_material".into(), "Mesh Material".into(), "Materials"),
                        ("scene".into(), "Shared 3D Scene".into(), "Materials"),
                        ("object".to_string(), "Object".to_string(), "Inputs"),
                        ("composition".into(), "Composition Input".into(), "Inputs"),
                        ("text_input".into(), "Text Input".into(), "Text"),
                        ("sequence".into(), "Picture Sequence".into(), "Sequencing"),
                        ("sequencer".into(), "Sequencer".into(), "Sequencing"),
                        ("precomp".into(), "Pre-comp".into(), "Layers"),
                        ("layer_transform".into(), "Layer Transform".into(), "Layers"),
                        ("canvas".into(), "Composition".into(), "Layers"),
                        ("image_output".into(), "Viewer".into(), "Outputs"),
                        ("render_output".into(), "Render".into(), "Outputs"),
                        ("audio_output".into(), "Audio Output".into(), "Outputs"),
                        ("geometry_output".into(), "3D Output".into(), "Outputs"),
                        ("composite".into(), "Composite".into(), "Compositing"),
                        ("matte".into(), "Matte".into(), "Compositing"),
                    ]
                    .into_iter()
                    .chain(
                        aetherflow_headless::effects::CATALOG
                            .iter()
                            .filter(|e| e.0 != "roto_brush")
                            .map(|(k, n, _)| (format!("effect:{k}"), (*n).into(), "Effects")),
                    )
                    .collect();
                    for category in [
                        "Generation",
                        "Materials",
                        "Inputs",
                        "Captions",
                        "Text",
                        "Compositing",
                        "Layers",
                        "Sequencing",
                        "Outputs",
                        "Effects",
                    ] {
                        let group: Vec<_> = entries
                            .iter()
                            .filter(|(_, label, c)| {
                                *c == category
                                    && format!("{label} {category}")
                                        .to_lowercase()
                                        .contains(&filter)
                            })
                            .collect();
                        if group.is_empty() {
                            continue;
                        }
                        egui::CollapsingHeader::new(category)
                            .id_salt(("node-category", category))
                            .default_open(true)
                            .show(ui, |ui| {
                                for (kind, label, _) in group {
                                    let r = ui.add_sized(
                                        [ui.available_width(), 32.],
                                        egui::Button::new("")
                                            .left_text(label)
                                            .fill(Color32::from_rgb(38, 41, 53))
                                            .stroke(egui::Stroke::new(
                                                1.,
                                                Color32::from_rgb(70, 72, 88),
                                            ))
                                            .corner_radius(4.)
                                            .sense(egui::Sense::click_and_drag()),
                                    );
                                    let accent = if category == "Inputs" {
                                        Color32::from_rgb(104, 187, 163)
                                    } else if category == "Outputs" {
                                        Color32::from_rgb(225, 177, 103)
                                    } else {
                                        Color32::from_rgb(112, 140, 160)
                                    };
                                    ui.painter().line_segment(
                                        [
                                            r.rect.left_top() + egui::vec2(1., 5.),
                                            r.rect.left_bottom() + egui::vec2(1., -5.),
                                        ],
                                        egui::Stroke::new(2., accent),
                                    );
                                    if r.drag_started() {
                                        self.authoring.nodes.workflows.library_drag =
                                            Some(kind.clone());
                                    }
                                    if r.double_clicked() {
                                        add = Some((kind.clone(), canvas.center()));
                                    }
                                    r.on_hover_text(format!(
                                        "{category} · Drag into workflow, or double-click"
                                    ));
                                }
                            });
                    }
                });
        }
        let mut rebound = None;
        let mut text_source_edit = None;
        let mut new_text_node = None;
        let mut composition_document_edit = None;
        let mut run = None;
        let mut overlay_conversion = None;
        let mut inspector_disconnect = None;
        let mut bound_layer_selection = None;
        let mut selected_layer_start_frame = None;
        let mut selected_authored_layer_edit = None;
        let mut sequencer_reorder = None;
        let mut new_precomp_compositions = Vec::new();
        let mut publish_captions = None;
        let mut generate = None;
        let mut queue_output = false;
        if !self.authoring.nodes.workflows.inspector_hidden {
            let mut inspect = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("workflow-inspector")
                    .max_rect(Rect::from_min_max(
                        inspector.min + egui::vec2(18., 6.),
                        inspector.max - egui::vec2(6., 6.),
                    ))
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            inspect.set_clip_rect(inspect.max_rect().intersect(ui.clip_rect()));
            let caption_preview = self
                .authoring
                .nodes
                .workflows
                .selected
                .as_deref()
                .filter(|id| {
                    w.nodes.iter().any(|n| {
                        n.id == *id
                            && ["captions", "caption_style", "caption_publish"]
                                .contains(&n.kind.as_str())
                    })
                })
                .map(|id| aetherflow_headless::caption_graph::evaluate(doc, w, id));
            let inspector_workflow_snapshot = w.clone();
            let inspector_node_names: std::collections::BTreeMap<_, _> = w
                .nodes
                .iter()
                .map(|node| (node.id.clone(), node.item_name.clone()))
                .collect();
            egui::ScrollArea::vertical().id_salt("workflow-inspector-scroll").show(&mut inspect,|ui|{
            ui.strong("Inspector");
            // Selecting a connected row keeps the Composition Input node selected,
            // but exposes the source instance settings for that exact bridge here.
            if let Some((_, target_node, layer_id)) = self
                .authoring
                .nodes
                .workflows
                .selected_composition_row
                .clone()
                .filter(|(workflow, owner, layer)| {
                    workflow == &w.id
                        && self.authoring.nodes.workflows.selected.as_deref()
                            == Some(owner.as_str())
                        && self.selected.as_str() == layer.as_str()
                })
            {
                let mut has_bridge_inspector = false;
                if let Ok(bridge_book) = wf::timeline_bridges(doc) {
                    if let Some(bridge) = bridge_book.bridges.iter().find(|bridge| {
                        bridge.workflow_id == w.id
                            && bridge.target_node == target_node
                            && bridge.layer_id == layer_id
                    }) {
                        has_bridge_inspector = true;
                        let source_node_id = bridge.source_node.clone();
                        let bridge_layer_id = bridge.layer_id.clone();
                        let target_composition = bridge.target_composition.clone();
                        ui.separator();
                        ui.strong("Selected composition layer");
                        if let Some(source_node) = w.nodes.iter_mut().find(|node| node.id == source_node_id) {
                            ui.label(inspector_fit_label(&source_node.item_name, ui.available_width()));
                            egui::CollapsingHeader::new("Transform")
                                .id_salt(("workflow-bridge-transform", &bridge_layer_id))
                                .default_open(true)
                                .show(ui, |ui| {
                                    compact_workflow_transform_controls(
                                        ui,
                                        &mut source_node.instance.offset,
                                        &mut source_node.instance.transform.anchor,
                                        &mut source_node.instance.transform.scale,
                                        &mut source_node.instance.transform.rotation,
                                        &mut source_node.instance.opacity,
                                    );
                                });

                            let timing = doc.compositions.iter()
                                .find(|composition| composition.id == target_composition)
                                .and_then(|composition| composition.layers.iter().find(|layer| layer.id == bridge_layer_id).map(|layer| (composition.fps, composition.duration, layer.timing.clone())));
                            if let Some((fps, duration, timing)) = timing {
                                let mut start_frame = timing.as_ref().map_or(0, |timing| {
                                    (timing.start.seconds() * fps.seconds()).round() as i64
                                });
                                ui.separator();
                                let response = inspector_number_row(ui, "Start frame", icons::Number::new(&mut start_frame).range(-216000..=216000));
                                ui.small("Moves where this layer starts in the composition.");
                                if response.changed() {
                                    selected_layer_start_frame = Some((bridge_layer_id, target_composition, start_frame, fps, duration));
                                }
                            }
                        }
                    }
                }
                // A Composition Input can also expose rows already authored in its
                // bound composition. Those rows have no workflow bridge, so edit the
                // document layer directly while leaving bridge-owned rows on the
                // source-node inspector above.
                if !has_bridge_inspector {
                    let target_composition = w
                        .nodes
                        .iter()
                        .find(|node| node.id == target_node && node.kind == "composition")
                        .and_then(|node| node.item.as_deref());
                    if let Some((composition_id, layer)) = target_composition.and_then(|id| {
                        doc.compositions
                            .iter()
                            .find(|composition| composition.id == id)
                            .and_then(|composition| {
                                composition
                                    .layers
                                    .iter()
                                    .find(|layer| layer.id == layer_id)
                                    .map(|layer| (id.to_owned(), layer.clone()))
                            })
                    }) {
                        let mut edited = layer;
                        ui.separator();
                        ui.strong("Selected composition layer");
                        ui.label(inspector_fit_label(&edited.name, ui.available_width()));
                        let timing = doc
                            .compositions
                            .iter()
                            .find(|composition| composition.id == composition_id)
                            .map(|composition| {
                                (composition.fps, composition.duration, edited.timing.clone())
                            });
                        if let Some((fps, duration, timing)) = timing {
                            let mut start_frame = timing.as_ref().map_or(0, |timing| {
                                (timing.start.seconds() * fps.seconds()).round() as i64
                            });
                            let response = inspector_number_row(
                                ui,
                                "Start frame",
                                icons::Number::new(&mut start_frame).range(-216000..=216000),
                            );
                            ui.small("Moves where this layer starts in the composition.");
                            if response.changed() {
                                if let Ok(start) = aetherflow_headless::document::Time::new(
                                    start_frame.saturating_mul(fps.den),
                                    fps.num,
                                ) {
                                    let timing = edited.timing.get_or_insert_with(|| {
                                        aetherflow_headless::document::LayerTiming {
                                            start: aetherflow_headless::document::Time::new(0, 1)
                                                .expect("zero time is valid"),
                                            in_point: aetherflow_headless::document::Time::new(0, 1)
                                                .expect("zero time is valid"),
                                            out_point: duration,
                                        }
                                    });
                                    timing.start = start;
                                }
                            }
                        }
                        egui::CollapsingHeader::new("Transform")
                            .id_salt(("workflow-authored-layer-transform", &layer_id))
                            .default_open(true)
                            .show(ui, |ui| {
                                compact_workflow_transform_controls(
                                    ui,
                                    &mut edited.position,
                                    &mut edited.transform.anchor,
                                    &mut edited.transform.scale,
                                    &mut edited.transform.rotation,
                                    &mut edited.opacity,
                                );
                            });
                        if edited != *doc
                            .compositions
                            .iter()
                            .find(|composition| composition.id == composition_id)
                            .and_then(|composition| {
                                composition.layers.iter().find(|layer| layer.id == layer_id)
                            })
                            .expect("selected bound layer remains in document")
                        {
                            selected_authored_layer_edit = Some((composition_id, edited));
                        }
                    }
                }
            }
            if let Some(n)=w.nodes.iter_mut().find(|n|Some(&n.id)==self.authoring.nodes.workflows.selected.as_ref()){
                ui.add(
                    egui::TextEdit::singleline(&mut n.name)
                        .desired_width((ui.available_width() - 12.).max(32.))
                        .clip_text(true),
                );
                if matches!(n.kind.as_str(), "object" | "composition" | "text_input") {
                    let composition_input = n.kind == "composition";
                    let text_input = n.kind == "text_input";
                    let item_label=if n.item.is_some(){n.item_name.as_str()}else{"Choose Project item…"};
                    let item_label=inspector_fit_label(item_label,ui.available_width());
                    egui::ComboBox::from_id_salt("object-input").width((ui.available_width()-24.).max(30.)).selected_text(item_label).show_ui(ui,|ui|{
                        let items = doc.assets.iter()
                            .filter(|item| !composition_input && (!text_input || item.kind == "text"))
                            .map(|item| (&item.id, &item.name))
                            .chain(doc.compositions.iter().filter(|_| !text_input).map(|comp| (&comp.id, &comp.name)));
                        for (id, name) in items {
                            if ui.selectable_label(n.item.as_ref() == Some(id), name).clicked() {
                                match wf::bind(doc, n, id) {
                                    Ok(()) => rebound = Some(n.id.clone()),
                                    Err(error) => self.status = error,
                                }
                            }
                        }
                    });
                    if n.kind == "object" {
                        if let Some(comp) = doc.compositions.iter().find(|comp| Some(&comp.id) == n.item.as_ref()) {
                            let selected = n.object_layer.as_ref().map_or("Entire composition", |id| {
                                comp.layers.iter().find(|layer| &layer.id == id)
                                    .map_or("Missing layer", |layer| layer.name.as_str())
                            });
                            egui::ComboBox::from_id_salt(("object-source-layer", &n.id))
                                .selected_text(inspector_fit_label(selected, ui.available_width()))
                                .width((ui.available_width() - 24.).max(30.))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut n.object_layer, None, "Entire composition");
                                    for id in comp.layer_order.iter().rev() {
                                        if let Some(layer) = comp.layers.iter().find(|layer| &layer.id == id) {
                                            let supported = wf::object_layer_supported(doc, layer);
                                            let response = ui.add_enabled(supported, egui::Button::selectable(
                                                n.object_layer.as_ref() == Some(id), &layer.name,
                                            ));
                                            if response.clicked() {
                                                n.object_layer = Some(id.clone());
                                            }
                                            if !supported {
                                                response.on_disabled_hover_text("This layer requires its source composition");
                                            }
                                        }
                                    }
                                });
                        }
                    }
                    if n.kind != "composition" {
                        let text_id = if let Some(layer_id) = &n.object_layer {
                            doc.compositions.iter().find(|comp| Some(&comp.id) == n.item.as_ref())
                                .and_then(|comp| comp.layers.iter().find(|layer| &layer.id == layer_id))
                                .and_then(|layer| layer.source.as_ref())
                        } else {
                            n.item.as_ref()
                        };
                        if let Some(mut draft) = text_id.and_then(|id| {
                            let mut draft = aetherflow_headless::text::source(doc, id)?;
                            draft.source = Some(id.clone());
                            Some(draft)
                        }) {
                            let draft_id = ui.id().with(("workflow-text-draft", &n.id, &draft.source, self.session.revision()));
                            draft = ui.data(|data| data.get_temp(draft_id)).unwrap_or(draft);
                            egui::CollapsingHeader::new("Text Properties").default_open(text_input).show(ui, |ui| {
                                let mut changed = ui
                                    .add(
                                        egui::TextEdit::multiline(&mut draft.content)
                                            .id(ui.make_persistent_id((
                                                "workflow-text-content",
                                                &n.id,
                                                &draft.source,
                                            )))
                                            .desired_width(ui.available_width()),
                                    )
                                    .changed();
                                changed |= self.font_fields(ui, &mut draft);
                                if changed {
                                    text_source_edit = Some((n.id.clone(), draft.clone()));
                                }
                            });
                            ui.data_mut(|data| data.insert_temp(draft_id, draft));
                        } else if text_input && ui.button("Create Text").clicked() {
                            text_source_edit = Some((n.id.clone(), aetherflow_headless::text::TextSource::default()));
                        }
                    } else if let Some(composition_id) = n.item.as_deref() {
                        let mut edited_document = composition_document_edit
                            .take()
                            .unwrap_or_else(|| doc.clone());
                        if super::project_properties::composition_properties(
                            ui,
                            &mut edited_document,
                            composition_id,
                        ) {
                            if let Some(composition) = edited_document
                                .compositions
                                .iter()
                                .find(|composition| composition.id == composition_id)
                            {
                                n.item_name = composition.name.clone();
                            }
                            composition_document_edit = Some(edited_document);
                        }
                    }
                    if n.item.is_none(){ui.colored_label(Color32::from_rgb(235,184,95),format!("Relink input: {}",n.item_name));}
                    ui.small(format!("Outputs: {}",wf::outputs(n).join(", ")));
                    if n.kind=="composition" {
                        let mut layers=n.timeline_inputs.len();icons::property_row(ui,"Timeline Layers",|ui|{if ui.add(icons::Number::new(&mut layers).range(1..=8)).changed(){n.timeline_inputs.resize(layers,None);}});
                        ui.small("Connect Image or Layer outputs. Drag rows to reorder, or drag an occupied socket away to disconnect.");
                        for (slot, link) in n.timeline_inputs.iter().enumerate() {
                            if link.is_some() {
                                ui.horizontal(|ui| {
                                    ui.label(format!("Layers {} · connected", slot + 1));
                                    if ui.small_button("Disconnect").clicked() {
                                        inspector_disconnect = Some((n.id.clone(), slot));
                                    }
                                });
                            }
                        }
                        if let Some(bound) = n
                            .item
                            .as_deref()
                            .and_then(|id| doc.compositions.iter().find(|comp| comp.id == id))
                        {
                            let owned: std::collections::BTreeSet<_> =
                                wf::timeline_bridges(doc)
                                    .map(|book| {
                                        book.bridges
                                            .into_iter()
                                            .filter(|bridge| {
                                                bridge.target_composition == bound.id
                                            })
                                            .map(|bridge| bridge.layer_id)
                                            .collect()
                                    })
                                    .unwrap_or_default();
                            egui::CollapsingHeader::new("Bound composition layer order")
                                .default_open(true)
                                .show(ui, |ui| {
                                for layer_id in bound.layer_order.iter().rev() {
                                    if let Some(layer) =
                                        bound.layers.iter().find(|layer| &layer.id == layer_id)
                                    {
                                        ui.horizontal(|ui| {
                                            if ui
                                                .selectable_label(
                                                    self.authoring
                                                        .nodes
                                                        .workflows
                                                        .selected_composition_row
                                                        .as_ref()
                                                        .is_some_and(|(workflow, owner, selected_layer)| {
                                                            workflow == &w.id
                                                                && owner == &n.id
                                                                && selected_layer == &layer.id
                                                        }),
                                                    &layer.name,
                                                )
                                                .clicked()
                                            {
                                                self.authoring.nodes.workflows.selected_composition_row =
                                                    Some((w.id.clone(), n.id.clone(), layer.id.clone()));
                                                bound_layer_selection = Some(layer.id.clone());
                                            }
                                            if owned.contains(layer_id) {
                                                ui.small("Connected here");
                                            }
                                        });
                                    }
                                }
                                });
                        }
                        for (overlay, link) in n.inputs.iter().enumerate() {
                            if link.is_some() {
                                let slot = n.timeline_inputs.iter().position(Option::is_none).unwrap_or(n.timeline_inputs.len());
                                let destination = if slot < 8 { format!("Layers {}", slot + 1) } else { "add a Layers socket first".into() };
                                if ui.button(format!("Convert Overlay {} → {destination}", overlay + 1)).clicked() && slot < 8 {
                                    overlay_conversion = Some((n.id.clone(), overlay, slot));
                                }
                            }
                        }
                    }
                }
                if n.kind=="captions" || n.kind=="caption_publish" {
                    ui.label(if n.kind=="captions"{"Source composition"}else{"Target composition"});
                    egui::ComboBox::from_id_salt("caption-comp").selected_text(doc.compositions.iter().find(|c|Some(&c.id)==n.item.as_ref()).map(|c|c.name.as_str()).unwrap_or("Choose composition…")).show_ui(ui,|ui|{for c in &doc.compositions{ui.selectable_value(&mut n.item,Some(c.id.clone()),&c.name);}});
                    if n.kind=="captions" {
                        egui::ComboBox::from_id_salt("caption-language").selected_text(&n.mode).show_ui(ui,|ui|{ui.selectable_value(&mut n.mode,"current".into(),"Current saved language");if let Some(id)=&n.item{if let Ok(t)=aetherflow_headless::captions::read_for(doc,id){for language in t.versions.keys(){ui.selectable_value(&mut n.mode,language.clone(),language);}}}});
                        ui.small("Live saved caption data. Save text corrections in Captions; changes flow to this reference.");
                    } else {
                        ui.small("Publishes ordinary editable text into a separate composition. Create a target in the Composition menu first. Evaluation never creates layers.");
                        ui.checkbox(&mut self.authoring.nodes.workflows.caption_replace,"Replace manual caption changes in target");
                        if ui.button("Publish / Update captions").clicked(){publish_captions=Some(n.id.clone());}
                    }
                }
                if self.generation_controls(ui, doc, n) { generate=Some(n.id.clone()); }
                if let Some(material)=&mut n.material {
                    icons::property_row(ui,"Base color",|ui|{icons::color_picker(ui,&mut material.color);});
                    for (name,value,max) in [("Roughness",&mut material.roughness,1.),("Metallic",&mut material.metallic,1.),("Emission",&mut material.emission,8.)] {icons::property_row(ui,name,|ui|{ui.add(icons::Number::new(value).range(0. ..=max).speed(0.01));});}
                    icons::property_row(ui,"Displacement",|ui|{ui.add(icons::Number::new(&mut material.maps.displacement).range(-100. ..=100.).speed(0.01));});
                    ui.checkbox(&mut material.smooth,"Smooth primitive normals");
                    ui.small("Geometry + optional image/maps → rendered Image. Map inputs accept matching Texture Maps outputs or raw image Objects. This is the 3D-to-image boundary.");
                }
                if let Some(settings)=&mut n.maps {
                    ui.small("Local image-detail derivation; not measured material recovery.");
                    for (name,value,max) in [("Normal strength",&mut settings.normal_strength,8.),("Roughness",&mut settings.roughness,1.),("Variation",&mut settings.variation,1.),("Height",&mut settings.height,1.),("Metallic",&mut settings.metallic,1.),("Occlusion",&mut settings.occlusion,1.)] {icons::property_row(ui,name,|ui|{ui.add(icons::Number::new(value).range(0. ..=max).speed(0.01));});}
                    ui.checkbox(&mut settings.invert,"Invert height");
                    ui.small("Connect a map output directly to Viewer or Render. Maps export as non-color data.");
                }
                if n.kind=="caption_style" {if let Some(style)=&mut n.caption_style{self.font_fields(ui,style);}ui.small("Local style override; the source composition stays unchanged.");}
                if let Some(result)=&caption_preview {match result{Ok(value)=>{ui.small(format!("{} cues · {} · editable caption data",value.cues.len(),value.language));ui.collapsing("Caption preview",|ui|{for cue in value.cues.iter().take(8){ui.label(format!("{}–{} ms · {}",cue.start_ms,cue.end_ms,cue.text));}});},Err(error)=>{ui.small(error);}}}
                if n.kind=="canvas" {ui.label("Workflow composition settings");inspector_number_row(ui,"Width",icons::Number::new(&mut w.width).range(1..=1920));inspector_number_row(ui,"Height",icons::Number::new(&mut w.height).range(1..=1920));inspector_number_row(ui,"FPS",icons::Number::new(&mut w.fps).range(1..=240));inspector_number_row(ui,"Frames",icons::Number::new(&mut w.frames).range(1..=216000));}
                if n.kind == "precomp" {
                    ui.separator();
                    ui.strong("Layer stack");
                    ui.small("Rows follow the order inside this Pre-comp. Drag rows on the node to reorder.");
                    ui.horizontal(|ui| {
                        if ui.add_enabled(n.inputs.len() < 8, egui::Button::new("Add Layer Input")).clicked() {
                            n.inputs.push(None);
                        }
                        if ui.add_enabled(n.inputs.len() > 1 && n.inputs.last().is_some_and(Option::is_none), egui::Button::new("Remove Empty Slot")).clicked() {
                            n.inputs.pop();
                        }
                    });
                }
                if n.kind=="layer_stack" {let mut count=n.inputs.len();icons::property_row(ui,"Legacy Layers",|ui|{if ui.add(icons::Number::new(&mut count).range(1..=8)).changed(){n.inputs.resize(count,None);}});ui.small("Legacy image stack. Use Pre-comp for new layer-based projects.");}
                if n.kind=="scene" {let mut count=n.inputs.len()/2;icons::property_row(ui,"Geometry/material pairs",|ui|{if ui.add(icons::Number::new(&mut count).range(1..=4)).changed(){n.inputs.resize(count.saturating_mul(2),None);}});ui.small("Each pair is Geometry then Material. The scene renders all connected meshes through one shared depth-aware composition.");}
                if matches!(n.kind.as_str(), "object" | "text_input" | "composition" | "layer_transform") {
                    let input_transform_label = if self
                        .authoring
                        .nodes
                        .workflows
                        .selected_composition_row
                        .as_ref()
                        .is_some_and(|(workflow, owner, layer)| {
                            workflow == &w.id
                                && owner == &n.id
                                && self.selected.as_str() == layer.as_str()
                        })
                    {
                        "Composition Input Placement"
                    } else {
                        "Transform"
                    };
                    egui::CollapsingHeader::new(input_transform_label)
                        .id_salt(("workflow-instance-transform", &n.id))
                        .default_open(true)
                        .show(ui, |ui| {
                            compact_workflow_transform_controls(
                                ui,
                                &mut n.instance.offset,
                                &mut n.instance.transform.anchor,
                                &mut n.instance.transform.scale,
                                &mut n.instance.transform.rotation,
                                &mut n.instance.opacity,
                            );
                        });
                }
                if n.kind=="sequence" {
                    ui.checkbox(&mut n.sequence_audio,"Include source audio (direct output)");ui.small("Centered at native size. Audio follows trims in movie export; connect directly to Viewer/Render. Muted by default for existing sequences.");
                    icons::property_row(ui,"Overlap fade (frames)",|ui|{ui.add(icons::Number::new(&mut n.overlap_frames).range(0..=108000));});ui.small("Incoming picture fades over the outgoing image; audio crossfades linearly. Overlap shortens the sequence. Maximum half the shortest segment.");
                    let mut count=n.segments.len();
                    icons::property_row(ui,"Segments",|ui|{if ui.add(icons::Number::new(&mut count).range(1..=8)).changed(){n.inputs.resize(count,None);n.segments.resize(count,wf::Segment{trim:0,frames:24});}});
                    for (i,segment) in n.segments.iter_mut().enumerate(){ui.label(format!("Input {}",i+1));icons::property_row(ui,"Trim",|ui|{ui.add(icons::Number::new(&mut segment.trim).range(0..=216000));});icons::property_row(ui,"Frames",|ui|{ui.add(icons::Number::new(&mut segment.frames).range(1..=216000));});}
                    ui.small("Trim and length use output-FPS frames. Connect Object or Composition Input nodes in playback order. Set output Frames to the total; extra frames show background.");
                }
                if n.kind=="sequencer" {
                    ui.small("Composition-only v1: each source plays for its full duration, in slot order, with no overlap by default.");
                    let mut count=n.inputs.len();
                    icons::property_row(ui,"Composition slots",|ui|{
                        if ui.add(icons::Number::new(&mut count).range(1..=8)).changed(){
                            n.inputs.resize(count,None);
                            n.sequencer_slots.resize(count,wf::SequencerSlot::default());
                        }
                    });
                    let schedule=wf::sequencer_schedule(doc,&inspector_workflow_snapshot,n).ok();
                    for index in 0..n.inputs.len(){
                        let source_name=n.inputs[index].as_ref().and_then(|link|inspector_node_names.get(&link.node)).map(String::as_str).unwrap_or("Connect a Composition Input");
                        let row=ui.add_sized(
                            [ui.available_width(),24.],
                            egui::Button::new(format!("↕  Slot {} · {}",index+1,source_name))
                                .sense(egui::Sense::click_and_drag()),
                        ).on_hover_text("Drag this row to change playback order");
                        if row.drag_started(){
                            self.authoring.nodes.workflows.sequencer_reorder_drag=Some((n.id.clone(),index));
                        }
                        if ui.input(|input|input.pointer.primary_released())
                            && ui.ctx().pointer_hover_pos().is_some_and(|position|row.rect.contains(position))
                        {
                            if let Some((node,from))=self.authoring.nodes.workflows.sequencer_reorder_drag.take(){
                                if node==n.id && from!=index {sequencer_reorder=Some((node,from,index));}
                            }
                        }
                        icons::property_row(ui,"Frame offset",|ui|{
                            ui.add(icons::Number::new(&mut n.sequencer_slots[index].frame_offset).range(-216000..=216000));
                        });
                        if let Some(timing)=schedule.as_ref().and_then(|schedule|schedule.get(index)){
                            ui.small(format!(
                                "Start {:.3}s · End {:.3}s · Full duration {:.3}s",
                                timing.start.seconds(),timing.end.seconds(),timing.source_duration.seconds()
                            ));
                        }
                    }
                    ui.small("Offsets use workflow FPS frames: negative clips the source at output time zero; positive creates a gap. In/out trims remain the full source composition duration.");
                }
                if let Some(effect) = &mut n.effect {
                    if icons::visibility(ui, effect.enabled).clicked() {
                        effect.enabled = !effect.enabled;
                    }
                    let identity = ui.id().with((
                        "curves-editor",
                        self.session.snapshot().session_id,
                        "workflow",
                        n.id.clone(),
                        self.session.revision(),
                    ));
                    if n.kind == "effect" {
                        workflow_frame_control(
                            ui,
                            &mut self.authoring.nodes.workflows.preview_frame,
                            w.frames as i64,
                        );
                        let frame = self.authoring.nodes.workflows.preview_frame;
                        let fps = w.fps as i64;
                        let frames = w.frames as i64;
                        let time = aetherflow_headless::document::Time::new(
                            frame,
                            fps,
                        )
                        .expect("workflow fps and preview frame are validated");
                        let workflow_id = w.id.clone();
                        let node_id = n.id.clone();
                        let snapshot = self.session.snapshot();
                        let modal_open = self.dialog_open();
                        let state = &mut self.authoring.nodes.workflows;
                        if state.key_seek.as_ref().is_some_and(|seek| {
                            seek.session_id != snapshot.session_id
                                || seek.revision != snapshot.revision
                                || seek.workflow_id != workflow_id
                                || seek.node_id != node_id
                        }) {
                            state.key_seek = None;
                            state.key_selection.clear();
                            state.key_lane_focus = None;
                            state.key_lane_rect = None;
                            state.key_lane_owner_rect = None;
                            state.key_drag = None;
                            state.key_range_drag = None;
                        } else if state
                            .key_seek
                            .as_ref()
                            .is_some_and(|seek| seek.frame != frame)
                        {
                            state.key_seek = None;
                        }
                        if state.key_drag.as_ref().is_some_and(|drag| {
                            drag.target.session_id != snapshot.session_id
                                || drag.target.revision != snapshot.revision
                                || drag.target.workflow_id != workflow_id
                                || drag.target.node_id != node_id
                        }) {
                            state.key_drag = None;
                            state.key_range_drag = None;
                        }
                        if state.key_range_drag.as_ref().is_some_and(|range| {
                            range.target.session_id != snapshot.session_id
                                || range.target.revision != snapshot.revision
                                || range.target.workflow_id != workflow_id
                                || range.target.node_id != node_id
                                || range.original_frame != frame
                        }) {
                            state.key_range_drag = None;
                        }
                        let active_seek = state.key_seek.clone();
                        let active_drag = state.key_drag.clone();
                        let active_range = state.key_range_drag.clone();
                        let active_selection = state.key_selection.clone();
                        let active_focus = state.key_lane_focus.clone();
                        let active_key_value_draft = state.key_value_draft.clone();
                        let active_key_value_generation = state.key_value_generation;
                        let mut lane_rects = BTreeMap::new();
                        let mut focus_rects = BTreeMap::new();
                        let mut value_rects = BTreeMap::new();
                        #[cfg(test)]
                        let mut key_marker_positions = Vec::new();
                        let mut lane_interaction = None;
                        let mut key_value_event = None;
                        let mut changed = false;
                        let key_lane_owner_rect = ui.clip_rect();
                        let controls_width = (ui.available_width() * 0.58).clamp(1., 360.);
                        let input_link = n
                            .inputs
                            .iter()
                            .flatten()
                            .next()
                            .map(|link| (link.node.clone(), link.port.clone()));
                        let input_target_node = n.id.clone();
                        let input_source = input_link.as_ref().map(|(source_node, source_port)| {
                            super::color_adjustments_ui::InputSource::Workflow {
                                document: doc,
                                workflow: &inspector_workflow_snapshot,
                                target_node: &input_target_node,
                                source_node,
                                source_port,
                            }
                        });
                        workspace::effect_parameters_with_context_at_time_and_lane(
                            ui,
                            effect,
                            &mut changed,
                            identity,
                            time,
                            controls_width,
                            input_source,
                            snapshot.session_id,
                            snapshot.revision,
                            aetherflow_headless::precision::depth(&snapshot.document),
                            &mut self.color_adjustments,
                            |lane_ui, lane_effect, property| {
                                let mut row_event = WorkflowKeyLaneEvent::default();
                                let navigation_time = active_seek
                                    .as_ref()
                                    .filter(|seek| seek.property == property)
                                    .map_or(time, |seek| seek.key_time);
                                let drag_source = active_drag
                                    .as_ref()
                                    .filter(|drag| drag.target.property == property)
                                    .map(|drag| drag.source_time);
                                let range_band = active_range
                                    .as_ref()
                                    .filter(|range| range.target.property == property)
                                    .map(|range| (range.start_x, range.current_x));
                                let row_rect = workflow_effect_lane(
                                    lane_ui,
                                    identity,
                                    lane_effect,
                                    property,
                                    fps,
                                    frames,
                                    navigation_time,
                                    drag_source,
                                    range_band,
                                    if active_focus.as_ref().is_some_and(|focus| {
                                        focus.workflow_id == workflow_id
                                            && focus.node_id == node_id
                                            && focus.property == property
                                    }) {
                                        &active_selection
                                    } else {
                                        &[]
                                    },
                                    active_focus.as_ref().is_some_and(|focus| {
                                        focus.workflow_id == workflow_id
                                            && focus.node_id == node_id
                                            && focus.property == property
                                    }),
                                    &mut row_event,
                                );
                                #[cfg(test)]
                                key_marker_positions.extend(row_event.marker_positions.iter().cloned());
                                let selected_for_value = if active_focus.as_ref().is_some_and(|focus| {
                                    focus.workflow_id == workflow_id
                                        && focus.node_id == node_id
                                        && focus.property == property
                                }) {
                                    &active_selection[..]
                                } else {
                                    &[]
                                };
                                let draft_focus = active_key_value_draft
                                    .as_ref()
                                    .filter(|draft| {
                                        draft.target.session_id == snapshot.session_id
                                            && draft.target.revision == snapshot.revision
                                            && draft.target.workflow_id == workflow_id
                                            && draft.target.node_id == node_id
                                            && draft.target.property == property
                                    })
                                    .map(|draft| draft.target.clone());
                                let value_focus = active_focus
                                    .as_ref()
                                    .filter(|focus| {
                                        focus.session_id == snapshot.session_id
                                            && focus.revision == snapshot.revision
                                            && focus.workflow_id == workflow_id
                                            && focus.node_id == node_id
                                            && focus.property == property
                                    })
                                    .cloned()
                                    .or(draft_focus);
                                let value_event = workflow_effect_key_value_editor(
                                    lane_ui,
                                    identity.with(("workflow-key-value-row", &workflow_id, &node_id, property)),
                                    lane_effect,
                                    property,
                                    fps,
                                    frames,
                                    selected_for_value,
                                    value_focus.as_ref(),
                                    active_key_value_draft.as_ref(),
                                    active_key_value_generation,
                                    modal_open,
                                );
                                focus_rects.insert(
                                    property.to_owned(),
                                    value_event.rect.map_or(row_rect, |rect| row_rect.union(rect)),
                                );
                                if let Some(rect) = value_event.rect {
                                    value_rects.insert(property.to_owned(), rect);
                                }
                                if value_event.draft.is_some()
                                    || value_event.commit.is_some()
                                    || value_event.finish
                                    || value_event.cancel
                                {
                                    key_value_event = Some(value_event);
                                }
                                lane_rects.insert(property.to_owned(), row_rect);
                                if row_event.selected.is_some()
                                    || row_event.toggled.is_some()
                                    || row_event.focused_property.is_some()
                                    || row_event.clear_selection
                                    || row_event.started.is_some()
                                    || row_event.dragged.is_some()
                                    || row_event.range_started.is_some()
                                    || row_event.range_dragged.is_some()
                                    || row_event.range_stopped.is_some()
                                {
                                    lane_interaction = Some(row_event);
                                }
                            },
                        );
                        #[cfg(test)]
                        {
                            state.key_marker_positions = key_marker_positions;
                        }
                        if state.key_range_drag.as_ref().is_some_and(|range| {
                            !lane_rects
                                .get(&range.target.property)
                                .is_some_and(|rect| *rect == range.lane_rect)
                        }) {
                            state.key_range_drag = None;
                        }
                        if let Some(focus) = active_focus.as_ref().filter(|focus| {
                            focus.session_id == snapshot.session_id
                                && focus.revision == snapshot.revision
                                && focus.workflow_id == workflow_id
                                && focus.node_id == node_id
                        }) {
                            if let Some(rect) = focus_rects.get(&focus.property) {
                                state.key_lane_rect = Some(*rect);
                            }
                            state.key_value_rect = value_rects.get(&focus.property).copied();
                        }
                        let mut key_status = None;
                        if let Some(mut event) = lane_interaction {
                            if let Some((property, start_x, current_x, shift)) =
                                event.range_started.take()
                            {
                                let target = WorkflowKeyFocus {
                                    session_id: snapshot.session_id,
                                    revision: snapshot.revision,
                                    workflow_id: workflow_id.clone(),
                                    node_id: node_id.clone(),
                                    property: property.clone(),
                                };
                                let prior_focus = state.key_lane_focus.clone();
                                let additive = shift && prior_focus.as_ref() == Some(&target);
                                state.key_range_drag = Some(WorkflowKeyRangeDrag {
                                    target: target.clone(),
                                    start_x,
                                    current_x,
                                    additive,
                                    lane_rect: lane_rects[&property],
                                    original_frame: state.preview_frame,
                                    prior_seek: state.key_seek.clone(),
                                    prior_selection: state.key_selection.clone(),
                                    prior_focus,
                                    prior_lane_rect: state.key_lane_rect,
                                });
                                state.key_lane_focus = Some(target);
                                state.key_lane_rect = focus_rects.get(&property).copied();
                                ui.ctx().request_repaint();
                            }
                            if let Some((property, current_x)) = event.range_dragged.as_ref() {
                                if let Some(range) = state
                                    .key_range_drag
                                    .as_mut()
                                    .filter(|range| range.target.property == *property)
                                {
                                    range.current_x = *current_x;
                                    ui.ctx().request_repaint();
                                }
                            }
                            if let Some((property, _start_x, _current_x, selected)) =
                                event.range_stopped.take()
                            {
                                if let Some(range) = state
                                    .key_range_drag
                                    .take()
                                    .filter(|range| range.target.property == property)
                                {
                                    let selection = workflow_range_selection(
                                        &range.prior_selection,
                                        &selected,
                                        range.additive,
                                    );
                                    state.key_selection = selection;
                                    state.key_seek = None;
                                    state.key_lane_focus = Some(range.target.clone());
                                    state.key_lane_rect = focus_rects.get(&property).copied();
                                    ui.ctx().request_repaint();
                                }
                            }
                            if event.started.is_none() {
                                if let Some(property) = event.focused_property.as_ref() {
                                    state.key_lane_focus = Some(WorkflowKeyFocus {
                                        session_id: snapshot.session_id,
                                        revision: snapshot.revision,
                                        workflow_id: workflow_id.clone(),
                                        node_id: node_id.clone(),
                                        property: property.clone(),
                                    });
                                    state.key_lane_rect = focus_rects.get(property).copied();
                                }
                                if let Some((property, key_time)) = event.selected.take() {
                                    let (seek_frame, _) = workflow_key_frame(key_time, fps, frames);
                                    let focus = WorkflowKeyFocus {
                                        session_id: snapshot.session_id,
                                        revision: snapshot.revision,
                                        workflow_id: workflow_id.clone(),
                                        node_id: node_id.clone(),
                                        property: property.clone(),
                                    };
                                    state.preview_frame = seek_frame;
                                    state.key_selection = vec![key_time];
                                    state.key_seek = Some(WorkflowKeySeek {
                                        session_id: snapshot.session_id,
                                        revision: snapshot.revision,
                                        workflow_id: workflow_id.clone(),
                                        node_id: node_id.clone(),
                                        property,
                                        key_time,
                                        frame: seek_frame,
                                    });
                                    state.key_lane_rect = focus_rects.get(&focus.property).copied();
                                    state.key_lane_focus = Some(focus);
                                    ui.ctx().request_repaint();
                                } else if let Some((property, key_time)) = event.toggled.take() {
                                    let (seek_frame, _) = workflow_key_frame(key_time, fps, frames);
                                    let focus = WorkflowKeyFocus {
                                        session_id: snapshot.session_id,
                                        revision: snapshot.revision,
                                        workflow_id: workflow_id.clone(),
                                        node_id: node_id.clone(),
                                        property: property.clone(),
                                    };
                                    if active_focus.as_ref() != Some(&focus) {
                                        state.key_selection.clear();
                                    }
                                    if let Some(index) = state.key_selection.iter().position(|time| {
                                        time.compare(key_time).is_eq()
                                    }) {
                                        state.key_selection.remove(index);
                                    } else {
                                        state.key_selection.push(key_time);
                                    }
                                    state.key_selection.sort_by(|left, right| left.compare(*right));
                                    state.preview_frame = seek_frame;
                                    state.key_seek = Some(WorkflowKeySeek {
                                        session_id: snapshot.session_id,
                                        revision: snapshot.revision,
                                        workflow_id: workflow_id.clone(),
                                        node_id: node_id.clone(),
                                        property: property.clone(),
                                        key_time,
                                        frame: seek_frame,
                                    });
                                    state.key_lane_rect = focus_rects.get(&property).copied();
                                    state.key_lane_focus = Some(focus);
                                    ui.ctx().request_repaint();
                                } else if event.clear_selection {
                                    state.key_seek = None;
                                    state.key_selection.clear();
                                    if event.focused_property.is_none() {
                                        state.key_lane_focus = None;
                                        state.key_lane_rect = None;
                                        state.key_lane_owner_rect = None;
                                    }
                                }
                            }
                            if let Some((property, source_time, target_frame)) = event.started {
                                let focus = WorkflowKeyFocus {
                                    session_id: snapshot.session_id,
                                    revision: snapshot.revision,
                                    workflow_id: workflow_id.clone(),
                                    node_id: node_id.clone(),
                                    property: property.clone(),
                                };
                                let snapped_source = workflow_key_frame(source_time, fps, frames).0;
                                let source_times = if state
                                    .key_lane_focus
                                    .as_ref()
                                    .is_some_and(|existing| existing == &focus)
                                    && state.key_selection.iter().any(|time| {
                                        time.compare(source_time).is_eq()
                                    })
                                {
                                    state.key_selection.clone()
                                } else {
                                    vec![source_time]
                                };
                                let prior_selection = state.key_selection.clone();
                                state.key_selection = source_times.clone();
                                let drag = WorkflowKeyDrag {
                                    target: focus.clone(),
                                    source_time,
                                    source_times,
                                    original_frame: state.preview_frame,
                                    target_frame: snapped_source,
                                    prior_seek: state.key_seek.clone(),
                                    prior_selection,
                                    prior_focus: state.key_lane_focus.clone(),
                                    prior_lane_rect: state.key_lane_rect,
                                };
                                state.key_drag = Some(drag);
                                state.key_lane_focus = Some(focus.clone());
                                state.key_lane_rect = focus_rects.get(&property).copied();
                                state.key_seek = Some(WorkflowKeySeek {
                                    session_id: snapshot.session_id,
                                    revision: snapshot.revision,
                                    workflow_id: workflow_id.clone(),
                                    node_id: node_id.clone(),
                                    property,
                                    key_time: source_time,
                                    frame: snapped_source,
                                });
                                state.preview_frame = target_frame;
                            }
                            if let Some((property, source_time, target_frame)) = event.dragged {
                                if let Some(drag) = state.key_drag.as_mut().filter(|drag| {
                                    drag.target.property == property
                                        && drag.source_time.compare(source_time).is_eq()
                                }) {
                                    drag.target_frame = target_frame;
                                    state.preview_frame = target_frame;
                                    if let Some(seek) = state.key_seek.as_mut() {
                                        seek.frame = target_frame;
                                    }
                                }
                            }
                            if event.drag_stopped {
                                if let Some(drag) = state.key_drag.take() {
                                    if workflow_drag_is_noop(
                                        drag.source_time,
                                        drag.target_frame,
                                        fps,
                                        frames,
                                    ) {
                                        state.preview_frame = drag.target_frame;
                                        state.key_seek = Some(WorkflowKeySeek {
                                            session_id: drag.target.session_id,
                                            revision: drag.target.revision,
                                            workflow_id: drag.target.workflow_id.clone(),
                                            node_id: drag.target.node_id.clone(),
                                            property: drag.target.property.clone(),
                                            key_time: drag.source_time,
                                            frame: drag.target_frame,
                                        });
                                    } else {
                                        let target_time = Time::new(drag.target_frame, fps)
                                            .expect("workflow frame produces valid key time");
                                        let moved_times = drag.source_times.iter().map(|source| {
                                            shift_workflow_time(*source, drag.source_time, target_time)
                                        }).collect::<Result<Vec<_>, _>>();
                                        match moved_times.and_then(|moved_times| {
                                            move_workflow_effect_keys(
                                            effect,
                                            &drag.target.property,
                                            &drag.source_times,
                                            drag.source_time,
                                            target_time,
                                            ).map(|moved| (moved, moved_times))
                                        }) {
                                            Ok((moved, moved_times)) => {
                                                if moved {
                                                    completed_key_move = Some((
                                                        drag.target.clone(),
                                                        moved_times.clone(),
                                                        target_time,
                                                        drag.target_frame,
                                                    ));
                                                    state.key_selection = moved_times;
                                                }
                                                state.preview_frame = drag.target_frame;
                                                state.key_seek = Some(WorkflowKeySeek {
                                                    session_id: drag.target.session_id,
                                                    revision: drag.target.revision,
                                                    workflow_id: drag.target.workflow_id.clone(),
                                                    node_id: drag.target.node_id.clone(),
                                                    property: drag.target.property.clone(),
                                                    key_time: target_time,
                                                    frame: drag.target_frame,
                                                });
                                                state.key_lane_focus = Some(drag.target.clone());
                                            }
                                            Err(error) => {
                                                state.preview_frame = drag.original_frame;
                                                state.key_seek = drag.prior_seek;
                                                state.key_selection = drag.prior_selection;
                                                state.key_lane_focus = drag.prior_focus;
                                                state.key_lane_rect = drag.prior_lane_rect;
                                                key_status = Some(error);
                                            }
                                        }
                                    }
                                    ui.ctx().request_repaint();
                                }
                            }
                        }
                        if let Some(event) = key_value_event {
                            if event.cancel || event.finish {
                                state.key_value_draft = None;
                                state.key_value_generation =
                                    state.key_value_generation.wrapping_add(1);
                            } else if let Some(draft) = event.draft {
                                state.key_value_draft = Some(draft);
                            }
                            if let Some(commit) = event.commit {
                                state.key_value_draft = None;
                                completed_key_value = Some(commit);
                            }
                        }
                        if let Some(message) = key_status {
                            self.status = message;
                        }
                        if state.key_lane_focus.as_ref().is_some_and(|focus| {
                            focus.session_id == snapshot.session_id
                                && focus.revision == snapshot.revision
                                && focus.workflow_id == workflow_id
                                && focus.node_id == node_id
                        }) {
                            state.key_lane_owner_rect = Some(key_lane_owner_rect);
                        } else {
                            state.key_lane_owner_rect = None;
                        }
                    } else {
                        workspace::effect_parameters_with_identity(
                            ui,
                            effect,
                            &mut false,
                            identity,
                        );
                    }
                }
                if n.kind=="composite" || n.kind=="matte"{egui::ComboBox::from_id_salt("workflow-mode").selected_text(&n.mode).show_ui(ui,|ui|{for mode in if n.kind=="composite"{aetherflow_headless::document::BLEND_MODES.as_slice()}else{aetherflow_headless::document::MATTE_MODES.as_slice()}{ui.selectable_value(&mut n.mode,(*mode).into(),*mode);}});}
                if n.kind.ends_with("_output"){
                    ui.separator();ui.label("Output settings");ui.add(egui::TextEdit::singleline(&mut w.name).desired_width(ui.available_width()));
                    inspector_number_row(ui,"Width",icons::Number::new(&mut w.width).range(1..=1920));
                    inspector_number_row(ui,"Height",icons::Number::new(&mut w.height).range(1..=1920));
                    inspector_number_row(ui,"FPS",icons::Number::new(&mut w.fps).range(1..=240));
                    inspector_number_row(ui,"Frames",icons::Number::new(&mut w.frames).range(1..=216000));
                    if ui.button("Create composition").clicked(){run=Some((n.id.clone(),false));}
                    if n.kind=="render_output" && ui.button("Add to render queue").clicked(){run=Some((n.id.clone(),false));queue_output=true;}
                    if n.kind=="image_output" || n.kind=="render_output"{
                        workflow_frame_control(
                            ui,
                            &mut self.authoring.nodes.workflows.preview_frame,
                            w.frames as i64,
                        );
                        if ui
                            .add_enabled(
                                self.authoring.nodes.workflows.pending.is_none(),
                                egui::Button::new("Preview output"),
                            )
                            .clicked()
                        {
                            run = Some((n.id.clone(), true));
                        }
                    }else{ui.small("Create a composition to play and render this output.");}
                }
            }else{ui.label("Select a node to edit its settings.");ui.separator();ui.label("Workflow name");ui.add(egui::TextEdit::singleline(&mut w.name).desired_width(ui.available_width()));ui.small("Independent of the active composition. Object nodes bind to project items or to a layer inside a composition.");}
            if self.authoring.nodes.workflows.pending.is_some(){ui.spinner();}
            if let Some(texture_id) = self.authoring.nodes.workflows.preview {
                if self.authoring.nodes.workflows.preview_key.as_ref() == Some(&preview_key) {
                    ui.image((
                        texture_id,
                        egui::vec2(
                            ui.available_width(),
                            ui.available_width()
                                * self.authoring.nodes.workflows.preview_size[1] as f32
                                / self.authoring.nodes.workflows.preview_size[0].max(1) as f32,
                        ),
                    ));
                }
            }
        });
        }
        if let Some((node_id, from, to)) = sequencer_reorder {
            if let Some(node) = w
                .nodes
                .iter_mut()
                .find(|node| node.id == node_id && node.kind == "sequencer")
            {
                if let Err(error) = wf::reorder_sequencer_slots(node, from, to) {
                    self.status = error;
                }
            }
        }
        if let Some(id) = rebound {
            if self
                .authoring
                .nodes
                .workflows
                .selected_composition_row
                .as_ref()
                .is_some_and(|(_, owner, _)| owner == &id)
            {
                self.authoring.nodes.workflows.selected_composition_row = None;
            }
            let source = w.nodes.iter().find(|node| node.id == id).cloned();
            for n in &mut w.nodes {
                for input in &mut n.inputs {
                    if input.as_ref().is_some_and(|l| {
                        l.node == id
                            && source
                                .as_ref()
                                .is_none_or(|source| !wf::source_has_port(source, &l.port))
                    }) {
                        *input = None;
                    }
                }
            }
        }
        self.authoring.nodes.workflows.canvas_drop = Some((canvas, ui.layer_id()));
        if let Some(layer_id) = bound_layer_selection {
            self.selected = layer_id.clone();
            self.ux.selected.clear();
            self.ux.selected.insert(layer_id);
        }
        let mut timeline_action = None;
        let mut canvas_bound_layer_selection = None;
        self.workflow_canvas(
            ui,
            w,
            canvas,
            &mut add,
            &mut timeline_action,
            &mut canvas_bound_layer_selection,
        );
        if let Some(layer_id) = canvas_bound_layer_selection {
            self.selected = layer_id.clone();
            self.ux.selected.clear();
            self.ux.selected.insert(layer_id);
        }
        if timeline_action.is_none() {
            if let Some((target, input)) = inspector_disconnect {
                timeline_action = Some(TimelineCanvasAction::Disconnect { target, input });
            }
        }
        if timeline_action.is_none() {
            if let Some((target, overlay, input)) = overlay_conversion {
                timeline_action = Some(TimelineCanvasAction::ConvertOverlay {
                    target,
                    overlay,
                    input,
                });
            }
        }
        if let Some(action) = timeline_action {
            let selected_target = match &action {
                TimelineCanvasAction::Connect { target, .. } => Some(target.clone()),
                TimelineCanvasAction::ConvertOverlay { target, .. } => Some(target.clone()),
                TimelineCanvasAction::Disconnect { target, .. }
                | TimelineCanvasAction::Reorder { target, .. }
                | TimelineCanvasAction::ReorderPrecomp { target, .. } => Some(target.clone()),
            };
            match self.commit_timeline_action(&w.id, action) {
                Ok(updated) => {
                    if let Some(updated_workflow) = updated
                        .workflows
                        .into_iter()
                        .find(|candidate| candidate.id == w.id)
                    {
                        *w = updated_workflow;
                        before.workflows[index] = w.clone();
                    }
                    if let Some(target) = selected_target {
                        self.authoring.nodes.workflows.selected = Some(target);
                    }
                }
                Err(error) => self.status = error,
            }
        }
        if let Some((kind, p)) = add {
            if kind == "image_output" && w.nodes.iter().any(|n| n.kind == "image_output") {
                self.status = "The workflow already has a Viewer output".into();
            } else if w.nodes.len() < 64 {
                let mut n = wf::new_node(w, &kind);
                if n.kind == "text_input" {
                    new_text_node = Some(n.id.clone());
                    text_source_edit = Some((
                        n.id.clone(),
                        aetherflow_headless::text::TextSource::default(),
                    ));
                }
                if kind == "precomp" {
                    let mut binding_document = doc.clone();
                    let mut composition = editor::blank().compositions.remove(0);
                    composition.id = editor::unique_layer_id(&binding_document);
                    composition.name =
                        format!("Pre-comp {}", binding_document.compositions.len() + 1);
                    let active = binding_document.composition();
                    composition.width = active.width;
                    composition.height = active.height;
                    composition.fps = active.fps;
                    composition.duration = active.duration;
                    binding_document.compositions.push(composition.clone());
                    let background_id = editor::unique_layer_id(&binding_document);
                    if let Some(background) = binding_document
                        .compositions
                        .last_mut()
                        .and_then(|composition| composition.layers.first_mut())
                    {
                        background.id = background_id.clone();
                        background.name = "Background".into();
                        background.visible = false;
                    }
                    if let Some(composition) = binding_document.compositions.last_mut() {
                        composition.layer_order = vec![background_id];
                    }
                    let project_composition = binding_document
                        .compositions
                        .last()
                        .cloned()
                        .expect("new Pre-comp composition exists");
                    wf::bind(&binding_document, &mut n, &project_composition.id)
                        .expect("new Pre-comp composition must bind");
                    new_precomp_compositions.push(project_composition);
                }
                let (pan, zoom) = self
                    .authoring
                    .nodes
                    .workflows
                    .views
                    .get(&w.id)
                    .copied()
                    .unwrap_or(([0.; 2], 1.));
                n.position = [
                    (p.x - canvas.left() - pan[0]) / zoom,
                    (p.y - canvas.top() - pan[1]) / zoom,
                ];
                self.authoring.nodes.workflows.selected = Some(n.id.clone());
                w.nodes.push(n);
            } else {
                self.status = "Workflow node limit: 64".into();
            }
        }
        if let Some((layer_id, target_composition, start_frame, fps, duration)) =
            selected_layer_start_frame
        {
            let mut next = self.session.snapshot().document;
            let Some(layer) = next
                .compositions
                .iter_mut()
                .find(|composition| composition.id == target_composition)
                .and_then(|composition| {
                    composition
                        .layers
                        .iter_mut()
                        .find(|layer| layer.id == layer_id)
                })
            else {
                self.status = "Selected composition layer no longer exists".into();
                return;
            };
            let start = match aetherflow_headless::document::Time::new(
                start_frame.saturating_mul(fps.den),
                fps.num,
            ) {
                Ok(start) => start,
                Err(error) => {
                    self.status = error.to_string();
                    return;
                }
            };
            let timing =
                layer
                    .timing
                    .get_or_insert_with(|| aetherflow_headless::document::LayerTiming {
                        start: aetherflow_headless::document::Time::new(0, 1)
                            .expect("zero time is valid"),
                        in_point: aetherflow_headless::document::Time::new(0, 1)
                            .expect("zero time is valid"),
                        out_point: duration,
                    });
            timing.start = start;
            self.replace_project(next);
        }
        if let Some((composition_id, edited_layer)) = selected_authored_layer_edit {
            let mut next = self.session.snapshot().document;
            if let Some(layer) = next
                .compositions
                .iter_mut()
                .find(|composition| composition.id == composition_id)
                .and_then(|composition| {
                    composition
                        .layers
                        .iter_mut()
                        .find(|layer| layer.id == edited_layer.id)
                })
            {
                *layer = edited_layer;
                if layer.timing.is_some()
                    && !next
                        .required_features
                        .iter()
                        .any(|feature| feature == "layer-timing.v1")
                {
                    editor::feature(&mut next, "layer-timing.v1");
                }
                self.replace_project(next);
            }
        }
        if completed_key_value
            .as_ref()
            .is_some_and(|edit| edit.target.workflow_id == w.id)
        {
            let mut edit = completed_key_value.take().expect("matching key value edit");
            let current = self.session.snapshot();
            let baseline = key_value_book_baseline
                .workflows
                .iter()
                .find(|workflow| workflow.id == w.id);
            let modal_open = self.dialog_open();
            let state = &mut self.authoring.nodes.workflows;
            let context_valid = current.session_id == edit.target.session_id
                && current.revision == edit.target.revision
                && state.active == edit.target.workflow_id
                && state.selected.as_deref() == Some(edit.target.node_id.as_str())
                && !modal_open;
            if !context_valid || baseline != Some(&*w) {
                state.key_value_draft = None;
                self.status =
                    "Workflow key changed before the value edit could be committed".into();
            } else {
                let result = w
                    .nodes
                    .iter_mut()
                    .find(|node| node.id == edit.target.node_id && node.kind == "effect")
                    .and_then(|node| node.effect.as_mut())
                    .ok_or_else(|| "Workflow effect key owner no longer exists".to_owned())
                    .and_then(|effect| {
                        let (minimum, maximum, integer) =
                            workflow_effect_key_value_bounds(effect, &edit.target.property)
                                .ok_or_else(|| {
                                    "Workflow key property is not an editable number".to_owned()
                                })?;
                        if !edit.value.is_finite()
                            || edit.value < minimum
                            || edit.value > maximum
                            || (integer && edit.value.fract() != 0.)
                        {
                            return Err("Workflow key value is outside the property range".into());
                        }
                        let track = effect
                            .animation
                            .get_mut(&edit.target.property)
                            .ok_or_else(|| "Workflow key track no longer exists".to_owned())?;
                        if *track != edit.before_track {
                            return Err("Workflow key track changed before the value edit".into());
                        }
                        let key = track
                            .keys
                            .iter_mut()
                            .find(|key| key.time.compare(edit.time).is_eq())
                            .ok_or_else(|| "Workflow key no longer exists".to_owned())?;
                        if key.value != edit.before_value {
                            return Err("Workflow key value changed before the edit".into());
                        }
                        if key.value.as_f64() == Some(edit.value) {
                            edit.expected_track = Some(track.clone());
                            edit.preview_frame = state.preview_frame;
                            return Ok(());
                        }
                        key.value = if integer {
                            serde_json::json!(edit.value as i64)
                        } else {
                            serde_json::json!(edit.value)
                        };
                        edit.expected_track = Some(track.clone());
                        edit.preview_frame = state.preview_frame;
                        Ok(())
                    });
                match result {
                    Ok(()) => {
                        completed_key_value = Some(edit);
                        state.key_value_draft = None;
                    }
                    Err(error) => {
                        state.key_value_draft = None;
                        self.status = error;
                    }
                }
            }
        }
        let text_document = text_source_edit.and_then(|(node_id, draft)| {
            if !self.flush_fields() {
                return None;
            }
            let mut current = composition_document_edit
                .clone()
                .unwrap_or_else(|| self.session.snapshot().document);
            match super::authoring::build_text_asset(
                &mut current,
                &draft,
                &aetherflow_headless::media::media_directory(&self.path),
            )
            .and_then(|asset| {
                let node = w
                    .nodes
                    .iter_mut()
                    .find(|node| node.id == node_id)
                    .ok_or("The text node was removed")?;
                if draft.source.is_none() {
                    wf::bind(&current, node, &asset)?;
                }
                Ok(())
            }) {
                Ok(()) => Some(current),
                Err(error) => {
                    self.status = error;
                    None
                }
            }
        });
        if let Some(node_id) = new_text_node.filter(|_| text_document.is_none()) {
            w.nodes.retain(|node| node.id != node_id);
            self.authoring.nodes.workflows.selected = None;
        }
        let runnable = w.clone();
        if book != before
            || !new_precomp_compositions.is_empty()
            || text_document.is_some()
            || composition_document_edit.is_some()
        {
            let mut next = text_document.unwrap_or_else(|| {
                composition_document_edit.unwrap_or_else(|| self.session.snapshot().document)
            });
            next.compositions.extend(new_precomp_compositions);
            if !next
                .required_features
                .iter()
                .any(|feature| feature == "composition-instances.v1")
            {
                editor::feature(&mut next, "composition-instances.v1");
            }
            for effect in book
                .workflows
                .iter()
                .flat_map(|workflow| &workflow.nodes)
                .filter_map(|node| node.effect.as_ref())
            {
                editor::admit_particle_appearance_features(&mut next, effect);
            }
            match wf::store(&mut next, &book) {
                Ok(()) => {
                    let validation_ok = if completed_key_value.is_some() {
                        match next.validate() {
                            Ok(()) => true,
                            Err(error) => {
                                self.status = error.to_string();
                                completed_key_value = None;
                                false
                            }
                        }
                    } else {
                        true
                    };
                    if validation_ok {
                        let revision_before = self.session.revision();
                        self.replace_project(next);
                        if let Some((mut focus, key_times, key_time, frame)) = completed_key_move {
                            let accepted = self.session.snapshot();
                            let persisted =
                                wf::read(&accepted.document).is_ok_and(|accepted_book| {
                                    accepted_book
                                        .workflows
                                        .iter()
                                        .find(|workflow| workflow.id == focus.workflow_id)
                                        .and_then(|workflow| {
                                            workflow
                                                .nodes
                                                .iter()
                                                .find(|node| node.id == focus.node_id)
                                        })
                                        .and_then(|node| node.effect.as_ref())
                                        .and_then(|effect| effect.animation.get(&focus.property))
                                        .is_some_and(|track| {
                                            key_times.iter().all(|time| {
                                                track
                                                    .keys
                                                    .iter()
                                                    .any(|key| key.time.compare(*time).is_eq())
                                            })
                                        })
                                });
                            let state = &mut self.authoring.nodes.workflows;
                            if accepted.revision > revision_before
                                && persisted
                                && state.active == focus.workflow_id
                                && state.selected.as_deref() == Some(focus.node_id.as_str())
                            {
                                focus.revision = accepted.revision;
                                focus.session_id = accepted.session_id;
                                state.key_lane_focus = Some(focus.clone());
                                state.key_selection = key_times.clone();
                                state.key_seek = Some(WorkflowKeySeek {
                                    session_id: focus.session_id,
                                    revision: focus.revision,
                                    workflow_id: focus.workflow_id,
                                    node_id: focus.node_id,
                                    property: focus.property,
                                    key_time,
                                    frame,
                                });
                            } else {
                                state.key_lane_focus = None;
                                state.key_seek = None;
                                state.key_selection.clear();
                            }
                        }
                        if let Some(edit) = completed_key_value.take() {
                            let accepted = self.session.snapshot();
                            let persisted =
                                wf::read(&accepted.document).is_ok_and(|accepted_book| {
                                    accepted_book
                                        .workflows
                                        .iter()
                                        .find(|workflow| workflow.id == edit.target.workflow_id)
                                        .and_then(|workflow| {
                                            workflow
                                                .nodes
                                                .iter()
                                                .find(|node| node.id == edit.target.node_id)
                                        })
                                        .and_then(|node| node.effect.as_ref())
                                        .and_then(|effect| {
                                            effect.animation.get(&edit.target.property)
                                        })
                                        .is_some_and(|track| {
                                            Some(track) == edit.expected_track.as_ref()
                                        })
                                });
                            if accepted.revision > revision_before && persisted {
                                let state = &mut self.authoring.nodes.workflows;
                                let owner_active = state.active == edit.target.workflow_id
                                    && state.selected.as_deref()
                                        == Some(edit.target.node_id.as_str());
                                let current_focus = state.key_lane_focus.clone().filter(|focus| {
                                    focus.session_id == edit.target.session_id
                                        && focus.revision == edit.target.revision
                                        && focus.workflow_id == edit.target.workflow_id
                                        && focus.node_id == edit.target.node_id
                                });
                                let current_selection = state.key_selection.clone();
                                let current_focus_persisted =
                                    current_focus.as_ref().is_some_and(|focus| {
                                        !current_selection.is_empty()
                                            && wf::read(&accepted.document).is_ok_and(
                                                |accepted_book| {
                                                    accepted_book
                                                        .workflows
                                                        .iter()
                                                        .find(|workflow| {
                                                            workflow.id == focus.workflow_id
                                                        })
                                                        .and_then(|workflow| {
                                                            workflow.nodes.iter().find(|node| {
                                                                node.id == focus.node_id
                                                            })
                                                        })
                                                        .and_then(|node| node.effect.as_ref())
                                                        .and_then(|effect| {
                                                            effect.animation.get(&focus.property)
                                                        })
                                                        .is_some_and(|track| {
                                                            current_selection.iter().all(|time| {
                                                                track.keys.iter().any(|key| {
                                                                    key.time.compare(*time).is_eq()
                                                                })
                                                            })
                                                        })
                                                },
                                            )
                                    });
                                if owner_active && current_focus_persisted {
                                    let mut focus = current_focus.expect("validated focus");
                                    focus.session_id = accepted.session_id;
                                    focus.revision = accepted.revision;
                                    state.key_lane_focus = Some(focus.clone());
                                    if let Some(seek) = state.key_seek.as_mut().filter(|seek| {
                                        seek.workflow_id == focus.workflow_id
                                            && seek.node_id == focus.node_id
                                            && seek.property == focus.property
                                    }) {
                                        seek.session_id = accepted.session_id;
                                        seek.revision = accepted.revision;
                                    }
                                } else if owner_active
                                    && current_focus.is_some()
                                    && current_selection.is_empty()
                                {
                                    let mut focus = current_focus.expect("empty lane focus");
                                    focus.session_id = accepted.session_id;
                                    focus.revision = accepted.revision;
                                    state.key_lane_focus = Some(focus);
                                    state.key_selection.clear();
                                    state.key_seek = None;
                                } else if owner_active {
                                    let mut focus = edit.target.clone();
                                    focus.session_id = accepted.session_id;
                                    focus.revision = accepted.revision;
                                    state.key_lane_focus = Some(focus.clone());
                                    state.key_selection = vec![edit.time];
                                    state.key_seek = Some(WorkflowKeySeek {
                                        session_id: accepted.session_id,
                                        revision: accepted.revision,
                                        workflow_id: focus.workflow_id,
                                        node_id: focus.node_id,
                                        property: focus.property,
                                        key_time: edit.time,
                                        frame: edit.preview_frame,
                                    });
                                }
                            } else {
                                self.status = "Workflow key value was not accepted".into();
                            }
                        }
                    }
                }
                Err(error) => self.status = error,
            }
        }
        if let Some(id) = generate {
            self.start_generation(&runnable.id, &id);
        }
        if let Some(id) = publish_captions {
            let replace = self.authoring.nodes.workflows.caption_replace;
            self.authoring.nodes.workflows.caption_replace = false;
            let snapshot = self.session.snapshot();
            match caption_nodes::publish(
                &snapshot.document,
                &runnable,
                &id,
                &aetherflow_headless::media::media_directory(&self.path),
                replace,
            ) {
                Ok(document) => {
                    self.replace_project(document);
                    self.status="Caption workflow published · open the target composition to view or render".into();
                }
                Err(error) => self.status = error,
            }
        }
        if queue_all {
            if let Err(error) = self.queue_workflow_outputs(&runnable) {
                self.status = error;
            }
        }
        if let Some((output, preview)) = run {
            match wf::build(&self.session.snapshot().document, &runnable, &output) {
                Ok((document, cid)) => {
                    if preview && self.gpu_device_lost.is_none() {
                        let (tx, rx) = mpsc::sync_channel(1);
                        let frame = self.authoring.nodes.workflows.preview_frame;
                        let repaint = ui.ctx().clone();
                        let key = format!(
                            "{}:{}:{}:{}",
                            self.session.snapshot().session_id,
                            self.session.revision(),
                            runnable.id,
                            frame
                        );
                        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                        self.authoring.nodes.workflows.preview_pending_key = Some(key.clone());
                        self.authoring.nodes.workflows.preview_cancel = Some(cancel.clone());
                        self.authoring.nodes.workflows.pending = Some(rx);
                        std::thread::spawn(move || {
                            let is_cancelled = || cancel.load(std::sync::atomic::Ordering::Acquire);
                            let result =
                                render_workflow_preview_gpu(&document, frame, &is_cancelled);
                            let _ = tx.send((key, result));
                            repaint.request_repaint();
                        });
                    } else {
                        self.replace_project(document);
                        self.activate_comp(&cid);
                        if queue_output {
                            let (first, last) =
                                timeline_layout::work_area(&self.session.snapshot().document);
                            self.export_first = first;
                            self.export_last = last.min(first + export::MAX_EXPORT_FRAMES - 1);
                            self.enqueue_composition();
                        }
                        self.status =
                            format!("Created composition from workflow: {}", runnable.name);
                    }
                }
                Err(e) => self.status = e,
            }
        }
        for (x, left) in [(library.right() + 2., true), (inspector.left() - 2., false)] {
            let r = Rect::from_min_max(
                egui::pos2(x - 2., bounds.top()),
                egui::pos2(x + 2., bounds.bottom()),
            );
            let response = ui
                .interact(
                    r,
                    ui.id().with(("workflow-split", left)),
                    egui::Sense::drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if response.dragged() {
                let state = &mut self.authoring.nodes.workflows;
                if left {
                    state.library_width =
                        (state.library_width + ui.input(|i| i.pointer.delta().x)).clamp(100., 300.);
                } else {
                    state.inspector_width = (state.inspector_width
                        - ui.input(|i| i.pointer.delta().x))
                    .clamp(170., 400.);
                }
            }
        }
        ui.allocate_rect(bounds, egui::Sense::hover());
    }
    fn add_workflow(&mut self, book: &mut wf::Book, copy: Option<wf::Workflow>) {
        if book.workflows.len() >= 32 {
            self.status = "Workflow limit: 32".into();
            return;
        }
        let mut i = 1;
        while book
            .workflows
            .iter()
            .any(|w| w.id == format!("workflow-{i}"))
        {
            i += 1;
        }
        let id = format!("workflow-{i}");
        let mut w = copy.unwrap_or_else(|| wf::new_workflow(&id, &format!("Workflow {i}")));
        w.id = id.clone();
        book.workflows.push(w);
        self.authoring.nodes.workflows.active = id;
    }
    fn workflow_canvas(
        &mut self,
        ui: &mut egui::Ui,
        w: &mut wf::Workflow,
        canvas: Rect,
        add: &mut Option<(String, egui::Pos2)>,
        timeline_action: &mut Option<TimelineCanvasAction>,
        bound_layer_selection: &mut Option<String>,
    ) {
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("workflow-canvas")
                .max_rect(canvas),
        );
        ui.set_clip_rect(canvas.intersect(ui.clip_rect()));
        let p = ui.painter().clone();
        p.rect_filled(canvas, 0., Color32::from_rgb(17, 20, 26));
        let timeline_document = self.session.snapshot().document;
        let bridges = wf::timeline_bridges(&timeline_document)
            .map(|book| book.bridges)
            .unwrap_or_default();
        let timeline_layer_by_connection: BTreeMap<String, String> = bridges
            .iter()
            .map(|bridge| (bridge.connection_id.clone(), bridge.layer_id.clone()))
            .collect();
        let composition_rows: BTreeMap<String, Vec<CompositionNodeRow>> = w
            .nodes
            .iter()
            .filter(|node| node.kind == "composition")
            .map(|node| {
                (
                    node.id.clone(),
                    composition_node_rows(&timeline_document, w, node, &bridges),
                )
            })
            .collect();
        let composition_input_rows: BTreeMap<(String, usize), usize> = composition_rows
            .iter()
            .flat_map(|(node_id, rows)| {
                rows.iter().enumerate().filter_map(move |(row, entry)| {
                    entry.socket_slot.map(|slot| ((node_id.clone(), slot), row))
                })
            })
            .collect();
        let nav = self
            .authoring
            .nodes
            .workflows
            .views
            .entry(w.id.clone())
            .or_insert(([0.; 2], 1.));
        let background = ui.interact(
            canvas,
            ui.id().with("background"),
            egui::Sense::click_and_drag(),
        );
        let hand = ui.input(|i| {
            i.pointer.middle_down() || (i.modifiers.alt && i.key_down(egui::Key::Space))
        });
        if background.contains_pointer() {
            let scroll = ui.input(|i| i.smooth_scroll_delta);
            if !ui.input(|i| i.modifiers.shift) {
                if scroll.y != 0. {
                    let old = nav.1;
                    nav.1 = (old * (scroll.y * 0.005).exp()).clamp(0.3, 2.);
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
                let stroke =
                    egui::Stroke::new(0.5, Color32::from_gray(if major { 49 } else { 31 }));
                if axis == 0 {
                    p.vline(canvas.left() + offset, canvas.y_range(), stroke);
                } else {
                    p.hline(canvas.x_range(), canvas.top() + offset, stroke);
                }
            }
        }
        if let Some(kind) = &self.authoring.nodes.workflows.library_drag {
            if let Some(pos) = ui.ctx().pointer_hover_pos() {
                p.text(
                    pos,
                    egui::Align2::LEFT_BOTTOM,
                    kind,
                    egui::FontId::proportional(12.),
                    Color32::LIGHT_BLUE,
                );
                if ui.input(|i| i.pointer.primary_released()) && canvas.contains(pos) {
                    *add = Some((kind.clone(), pos));
                }
            }
        }
        if ui.input(|i| i.pointer.primary_released()) {
            self.authoring.nodes.workflows.library_drag = None;
        }
        let mut rects = BTreeMap::new();
        for n in &w.nodes {
            let position = self
                .authoring
                .nodes
                .workflows
                .node_drag
                .as_ref()
                .filter(|_| {
                    self.authoring
                        .nodes
                        .workflows
                        .selected_nodes
                        .contains(&n.id)
                })
                .map_or(n.position, |drag| {
                    [n.position[0] + drag.delta.x, n.position[1] + drag.delta.y]
                });
            let composition_rows_len = composition_rows.get(&n.id).map_or(0, Vec::len);
            let rows = (wf::inputs(n).len() + n.timeline_inputs.len())
                .max(composition_rows_len)
                .max(wf::outputs(n).len())
                .max(1);
            rects.insert(
                n.id.clone(),
                Rect::from_min_size(
                    origin + egui::vec2(position[0], position[1]) * zoom,
                    egui::vec2(180., 40. + rows as f32 * 22.) * zoom,
                ),
            );
        }
        let mut wires = vec![];
        for n in &w.nodes {
            for (index, link) in n.inputs.iter().enumerate() {
                if let Some(link) = link {
                    if let (Some(from), Some(to), Some(source)) = (
                        rects.get(&link.node),
                        rects.get(&n.id),
                        w.nodes.iter().find(|n| n.id == link.node),
                    ) {
                        let out = wf::outputs(source)
                            .iter()
                            .position(|port| *port == link.port)
                            .unwrap_or(0);
                        let a =
                            egui::pos2(from.right(), from.top() + (40. + out as f32 * 22.) * zoom);
                        let input_row = if n.kind == "composition" {
                            composition_input_rows
                                .get(&(n.id.clone(), index))
                                .copied()
                                .unwrap_or(index)
                        } else {
                            index
                        };
                        let b =
                            egui::pos2(to.left(), to.top() + (40. + input_row as f32 * 22.) * zoom);
                        let points = [
                            a,
                            a + egui::vec2(60. * zoom, 0.),
                            b - egui::vec2(60. * zoom, 0.),
                            b,
                        ];
                        wires.push((
                            (n.id.clone(), index, false),
                            link.clone(),
                            wire_points(points),
                        ));
                        let selected = self.authoring.nodes.workflows.selected_links.get(&(
                            n.id.clone(),
                            index,
                            false,
                        )) == Some(link);
                        p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                            [
                                a,
                                a + egui::vec2(60. * zoom, 0.),
                                b - egui::vec2(60. * zoom, 0.),
                                b,
                            ],
                            false,
                            Color32::TRANSPARENT,
                            egui::Stroke::new(
                                if selected { 3.5 } else { 1.7 },
                                if selected {
                                    Color32::WHITE
                                } else {
                                    port_color(&link.port)
                                },
                            ),
                        ));
                    }
                }
            }
        }
        for n in &w.nodes {
            for (slot, link) in n.timeline_inputs.iter().enumerate() {
                let Some(link) = link else { continue };
                let (Some(from), Some(to), Some(source)) = (
                    rects.get(&link.node),
                    rects.get(&n.id),
                    w.nodes.iter().find(|candidate| candidate.id == link.node),
                ) else {
                    continue;
                };
                let output = wf::outputs(source)
                    .iter()
                    .position(|port| *port == link.port)
                    .unwrap_or(0);
                let row = composition_input_rows
                    .get(&(n.id.clone(), slot))
                    .copied()
                    .unwrap_or(slot);
                let a = egui::pos2(
                    from.right(),
                    from.top() + (40. + output as f32 * 22.) * zoom,
                );
                let b = egui::pos2(to.left(), to.top() + (40. + row as f32 * 22.) * zoom);
                let key = (n.id.clone(), slot, true);
                let wire = wf::Link {
                    node: link.node.clone(),
                    port: link.port.clone(),
                };
                let points = [
                    a,
                    a + egui::vec2(60. * zoom, 0.),
                    b - egui::vec2(60. * zoom, 0.),
                    b,
                ];
                let selected =
                    self.authoring.nodes.workflows.selected_links.get(&key) == Some(&wire);
                wires.push((key, wire, wire_points(points)));
                let detached = self
                    .authoring
                    .nodes
                    .workflows
                    .timeline_wire_drag
                    .as_ref()
                    .is_some_and(|(target, input, _)| target == &n.id && *input == slot);
                let points = if detached {
                    let end = ui.ctx().pointer_hover_pos().unwrap_or(b);
                    [a, points[1], end - egui::vec2(60. * zoom, 0.), end]
                } else {
                    points
                };
                p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    points,
                    false,
                    Color32::TRANSPARENT,
                    egui::Stroke::new(
                        if selected || detached { 3.5 } else { 2. },
                        if selected || detached {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(110, 193, 148)
                        },
                    ),
                ));
            }
        }
        let mut connection = None;
        for n in &w.nodes {
            let r = rects[&n.id];
            let selected = self
                .authoring
                .nodes
                .workflows
                .selected_nodes
                .contains(&n.id)
                || self.authoring.nodes.workflows.selected.as_ref() == Some(&n.id);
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
            let response = ui.interact(
                header,
                ui.id().with((&n.id, "header")),
                egui::Sense::click_and_drag(),
            );
            if response.clicked() {
                self.authoring.nodes.workflows.selected_links.clear();
                self.authoring.nodes.workflows.selected_composition_row = None;
                let modifiers = ui.input(|input| input.modifiers);
                let state = &mut self.authoring.nodes.workflows;
                if modifiers.command || modifiers.ctrl || modifiers.shift {
                    if !state.selected_nodes.remove(&n.id) {
                        state.selected_nodes.insert(n.id.clone());
                    }
                    state.selected = state
                        .selected_nodes
                        .contains(&n.id)
                        .then(|| n.id.clone())
                        .or_else(|| state.selected_nodes.iter().next().cloned());
                } else {
                    state.selected_nodes.clear();
                    state.selected_nodes.insert(n.id.clone());
                    state.selected = Some(n.id.clone());
                }
            }
            if response.drag_started() && !hand {
                self.authoring.nodes.workflows.selected_links.clear();
                self.authoring.nodes.workflows.selected = Some(n.id.clone());
                if !self
                    .authoring
                    .nodes
                    .workflows
                    .selected_nodes
                    .contains(&n.id)
                {
                    self.authoring.nodes.workflows.selected_nodes.clear();
                    self.authoring
                        .nodes
                        .workflows
                        .selected_nodes
                        .insert(n.id.clone());
                }
                self.authoring.nodes.workflows.selected_composition_row = None;
                self.authoring.nodes.workflows.node_drag = Some(WorkflowNodeDrag {
                    delta: egui::Vec2::ZERO,
                    revision: self.session.revision(),
                });
            }
            if response.dragged() && !hand {
                if let Some(drag) = &mut self.authoring.nodes.workflows.node_drag {
                    drag.delta = response.total_drag_delta().unwrap_or_default() / zoom;
                }
            }
            p.text(
                header.min + egui::vec2(8., 6.) * zoom,
                egui::Align2::LEFT_TOP,
                n.name.chars().take(24).collect::<String>(),
                egui::FontId::proportional(11. * zoom),
                Color32::WHITE,
            );
            for (left, ports) in [(true, wf::inputs(n)), (false, wf::outputs(n))] {
                for (i, port) in ports.iter().enumerate() {
                    // Saved legacy composition overlays remain migratable in
                    // the Inspector, but are not exposed as normal graph inputs.
                    if left && n.kind == "composition" {
                        continue;
                    }
                    if left && aetherflow_headless::generation::is_video_kind(&n.kind) {
                        let unsupported = n
                            .generation
                            .as_ref()
                            .and_then(|settings| {
                                aetherflow_headless::generation::video_provider(&n.kind, settings)
                            })
                            .and_then(|provider| provider.inputs.get(i))
                            .is_some_and(|input| !input.supported);
                        if unsupported && n.inputs.get(i).is_none_or(Option::is_none) {
                            continue;
                        }
                    }
                    let row = if left && n.kind == "composition" {
                        n.timeline_inputs.len() + i
                    } else {
                        i
                    };
                    let point = egui::pos2(
                        if left { r.left() } else { r.right() },
                        r.top() + (40. + row as f32 * 22.) * zoom,
                    );
                    let socket =
                        Rect::from_center_size(point, egui::Vec2::splat(15. * zoom.max(0.7)));
                    let response = ui.interact(
                        socket,
                        ui.id().with((&n.id, left, i)),
                        egui::Sense::click_and_drag(),
                    );
                    let label = if left && n.kind == "composite" {
                        if i == 0 {
                            "Background".to_owned()
                        } else {
                            "Foreground".to_owned()
                        }
                    } else if left && aetherflow_headless::generation::is_video_kind(&n.kind) {
                        n.generation
                            .as_ref()
                            .and_then(|settings| {
                                aetherflow_headless::generation::video_provider(&n.kind, settings)
                            })
                            .and_then(|provider| provider.inputs.get(i))
                            .map_or_else(
                                || (*port).to_owned(),
                                |input| {
                                    if input.supported {
                                        format!(
                                            "{}{}",
                                            input.label,
                                            if input.required { " *" } else { "" }
                                        )
                                    } else {
                                        format!("{} (unsupported)", input.label)
                                    }
                                },
                            )
                    } else if left && n.kind == "matte" && i == 1 {
                        "Matte".to_owned()
                    } else if left && n.kind == "composition" {
                        // These pre-timeline inputs are retained for saved workflows that
                        // intentionally composite an output over the bound composition.
                        format!("Overlay {}", i + 1)
                    } else {
                        (*port).to_owned()
                    };
                    if left && n.kind == "precomp" {
                        let module = Rect::from_center_size(
                            egui::pos2(r.center().x, point.y),
                            egui::vec2((r.width() - 10. * zoom).max(24. * zoom), 20. * zoom),
                        );
                        let module_response = ui
                            .interact(
                                module,
                                ui.id().with((&n.id, "precomp-layer-module", i)),
                                egui::Sense::click_and_drag(),
                            )
                            .on_hover_text("Drag this layer row to reorder the Pre-comp stack");
                        p.rect_filled(
                            module,
                            3.,
                            if module_response.hovered() {
                                Color32::from_rgb(48, 56, 65)
                            } else {
                                Color32::from_rgb(38, 44, 53)
                            },
                        );
                        p.rect_stroke(
                            module,
                            3.,
                            egui::Stroke::new(0.7, Color32::from_rgb(74, 86, 97)),
                            egui::StrokeKind::Inside,
                        );
                        let row_label = n.inputs[i]
                            .as_ref()
                            .and_then(|link| w.nodes.iter().find(|source| source.id == link.node))
                            .map_or_else(
                                || format!("Layer {}", i + 1),
                                |source| source.name.clone(),
                            );
                        p.circle_filled(point, 4. * zoom, port_color(port));
                        p.text(
                            module.left_center() + egui::vec2(11. * zoom, 0.),
                            egui::Align2::LEFT_CENTER,
                            row_label,
                            egui::FontId::proportional(9.5 * zoom),
                            Color32::LIGHT_GRAY,
                        );
                        if module_response.drag_started() {
                            self.authoring.nodes.workflows.timeline_reorder_drag =
                                Some((n.id.clone(), i));
                        }
                        if ui.input(|input| input.pointer.primary_released())
                            && ui
                                .ctx()
                                .pointer_hover_pos()
                                .is_some_and(|position| module.contains(position))
                        {
                            if let Some((target, from)) =
                                self.authoring.nodes.workflows.timeline_reorder_drag.take()
                            {
                                if target == n.id && from != i {
                                    *timeline_action = Some(TimelineCanvasAction::ReorderPrecomp {
                                        target: n.id.clone(),
                                        from,
                                        to: i,
                                    });
                                }
                            }
                        }
                    } else {
                        p.circle_filled(point, 4. * zoom, port_color(port));
                        p.text(
                            point + egui::vec2(if left { 8. } else { -8. }, 0.) * zoom,
                            if left {
                                egui::Align2::LEFT_CENTER
                            } else {
                                egui::Align2::RIGHT_CENTER
                            },
                            label,
                            egui::FontId::proportional(10. * zoom),
                            Color32::LIGHT_GRAY,
                        );
                    }
                    if !left && (response.clicked() || response.drag_started()) {
                        self.authoring.nodes.workflows.connection = Some(wf::Link {
                            node: n.id.clone(),
                            port: (*port).into(),
                        });
                    }
                    if left
                        && (response.clicked()
                            || (ui.input(|i| i.pointer.primary_released())
                                && ui
                                    .ctx()
                                    .pointer_hover_pos()
                                    .is_some_and(|p| socket.contains(p) && canvas.contains(p))))
                    {
                        if let Some(link) = self.authoring.nodes.workflows.connection.take() {
                            connection = Some((n.id.clone(), i, Some(link)));
                        }
                    }
                    if left {
                        response.context_menu(|ui| {
                            if ui.button("Disconnect").clicked() {
                                connection = Some((n.id.clone(), i, None));
                                ui.close();
                            }
                        });
                    }
                }
            }
            if n.kind == "composition" {
                for (row, entry) in composition_rows
                    .get(&n.id)
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    let slot = entry.socket_slot;
                    let link = slot.and_then(|slot| n.timeline_inputs[slot].as_ref());
                    let point = egui::pos2(r.left(), r.top() + (40. + row as f32 * 22.) * zoom);
                    let module = Rect::from_center_size(
                        egui::pos2(r.center().x, point.y),
                        egui::vec2((r.width() - 8. * zoom).max(24. * zoom), 20. * zoom),
                    );
                    let linked_layer = link
                        .as_ref()
                        .and_then(|link| timeline_layer_by_connection.get(&link.connection_id));
                    let layer_selected = linked_layer.is_some_and(|id| self.selected == *id);
                    if let Some(slot) = slot {
                        let row_response = ui
                            .interact(
                                module,
                                ui.id().with((&n.id, "timeline-module", slot)),
                                egui::Sense::click_and_drag(),
                            )
                            .on_hover_text(if link.is_some() {
                                "Select this layer to edit it in the Inspector. Drag the row to reorder it."
                            } else {
                                "Connect an Image or Layer output to add it to the composition."
                            });
                        p.rect_filled(
                            module,
                            3.,
                            if layer_selected {
                                Color32::from_rgb(59, 82, 91)
                            } else if row_response.hovered() {
                                Color32::from_rgb(48, 56, 65)
                            } else {
                                Color32::from_rgb(38, 44, 53)
                            },
                        );
                        p.rect_stroke(
                            module,
                            3.,
                            egui::Stroke::new(
                                if layer_selected { 1.2 } else { 0.7 },
                                if layer_selected {
                                    Color32::from_rgb(165, 220, 210)
                                } else {
                                    Color32::from_rgb(74, 86, 97)
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        let released_on_row = ui.input(|input| input.pointer.primary_released())
                            && ui
                                .ctx()
                                .pointer_hover_pos()
                                .is_some_and(|position| module.contains(position));
                        if row_response.clicked() || released_on_row {
                            if let Some(layer_id) = entry.layer_id.as_ref() {
                                *bound_layer_selection = Some(layer_id.clone());
                            }
                            self.authoring.nodes.workflows.selected_composition_row = entry
                                .layer_id
                                .as_ref()
                                .map(|layer_id| (w.id.clone(), n.id.clone(), layer_id.clone()));
                            let state = &mut self.authoring.nodes.workflows;
                            state.selected = Some(n.id.clone());
                            state.selected_nodes.clear();
                            state.selected_nodes.insert(n.id.clone());
                            state.selected_links.clear();
                        }
                        if let (Some(layer_id), true) =
                            (entry.layer_id.as_ref(), row_response.drag_started())
                        {
                            self.authoring.nodes.workflows.composition_row_drag =
                                Some((n.id.clone(), layer_id.clone()));
                        }
                        if entry.layer_id.is_some()
                            && ui.input(|input| input.pointer.primary_released())
                            && ui
                                .ctx()
                                .pointer_hover_pos()
                                .is_some_and(|position| module.contains(position))
                        {
                            if let Some((drag_target, source_layer_id)) =
                                self.authoring.nodes.workflows.composition_row_drag.take()
                            {
                                if drag_target == n.id {
                                    if let Some(rows) = composition_rows.get(&n.id) {
                                        let from = composition_row_index(rows, &source_layer_id)
                                            .and_then(|display_row| rows[display_row].stack_index);
                                        let to = rows.get(row).and_then(|entry| entry.stack_index);
                                        if let (Some(from), Some(to)) = (from, to) {
                                            if from != to {
                                                *timeline_action =
                                                    Some(TimelineCanvasAction::Reorder {
                                                        target: n.id.clone(),
                                                        from,
                                                        to,
                                                    });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let socket =
                            Rect::from_center_size(point, egui::Vec2::splat(15. * zoom.max(0.7)));
                        let response = ui
                            .interact(
                                socket,
                                ui.id().with((&n.id, "timeline-input", slot)),
                                egui::Sense::click_and_drag(),
                            )
                            .on_hover_text(if link.is_some() {
                                "Drag the socket away to disconnect. Drag the layer row to reorder."
                            } else {
                                "Connect an Image or Layer output"
                            });
                        p.circle_filled(point, 4. * zoom, Color32::from_rgb(110, 193, 148));
                        p.text(
                            point + egui::vec2(8. * zoom, 0.),
                            egui::Align2::LEFT_CENTER,
                            &entry.label,
                            egui::FontId::proportional(10. * zoom),
                            Color32::LIGHT_GRAY,
                        );
                        if response.clicked()
                            || (ui.input(|input| input.pointer.primary_released())
                                && ui.ctx().pointer_hover_pos().is_some_and(|pos| {
                                    socket.contains(pos) && canvas.contains(pos)
                                }))
                        {
                            if let Some(source) = self.authoring.nodes.workflows.connection.take() {
                                *timeline_action = Some(TimelineCanvasAction::Connect {
                                    target: n.id.clone(),
                                    input: slot,
                                    source,
                                });
                            }
                        }
                        if link.is_some()
                            && !hand
                            && self.authoring.nodes.workflows.connection.is_none()
                            && ui.input(|input| {
                                input.pointer.primary_pressed()
                                    && input
                                        .pointer
                                        .press_origin()
                                        .is_some_and(|pos| socket.contains(pos))
                            })
                            && response.contains_pointer()
                        {
                            self.authoring.nodes.workflows.timeline_wire_drag =
                                Some((n.id.clone(), slot, self.session.revision()));
                        }
                        if link.is_some() && response.secondary_clicked() {
                            *timeline_action = Some(TimelineCanvasAction::Disconnect {
                                target: n.id.clone(),
                                input: slot,
                            });
                        }
                        if link.is_some() {
                            response.context_menu(|ui| {
                                if ui.button("Disconnect Layers").clicked() {
                                    *timeline_action = Some(TimelineCanvasAction::Disconnect {
                                        target: n.id.clone(),
                                        input: slot,
                                    });
                                    ui.close();
                                }
                            });
                        }
                    } else {
                        let response = ui
                            .interact(
                                module,
                                ui.id()
                                    .with((&n.id, "existing-layer", entry.layer_id.as_deref())),
                                egui::Sense::click_and_drag(),
                            )
                            .on_hover_text(
                                "Existing layer in the bound composition · drag to reorder",
                            );
                        let layer_selected = entry
                            .layer_id
                            .as_deref()
                            .is_some_and(|id| self.selected == id);
                        p.rect_filled(
                            module,
                            3.,
                            if layer_selected {
                                Color32::from_rgb(59, 82, 91)
                            } else if response.hovered() {
                                Color32::from_rgb(40, 44, 51)
                            } else {
                                Color32::from_rgb(29, 33, 40)
                            },
                        );
                        p.rect_stroke(
                            module,
                            3.,
                            egui::Stroke::new(
                                if layer_selected { 1.2 } else { 0.6 },
                                if layer_selected {
                                    Color32::from_rgb(165, 220, 210)
                                } else {
                                    Color32::from_rgb(62, 68, 77)
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        if response.clicked() {
                            *bound_layer_selection = entry.layer_id.clone();
                            self.authoring.nodes.workflows.selected_composition_row = entry
                                .layer_id
                                .as_ref()
                                .map(|layer_id| (w.id.clone(), n.id.clone(), layer_id.clone()));
                            let state = &mut self.authoring.nodes.workflows;
                            state.selected = Some(n.id.clone());
                            state.selected_nodes.clear();
                            state.selected_nodes.insert(n.id.clone());
                            state.selected_links.clear();
                        }
                        if response.drag_started() {
                            if let Some(layer_id) = entry.layer_id.as_ref() {
                                self.authoring.nodes.workflows.composition_row_drag =
                                    Some((n.id.clone(), layer_id.clone()));
                            }
                        }
                        if ui.input(|input| input.pointer.primary_released())
                            && ui.ctx().pointer_hover_pos().is_some_and(|position| {
                                module.contains(position) && entry.layer_id.is_some()
                            })
                        {
                            if let Some((drag_target, source_layer_id)) =
                                self.authoring.nodes.workflows.composition_row_drag.take()
                            {
                                if drag_target == n.id {
                                    if let Some(rows) = composition_rows.get(&n.id) {
                                        let from = composition_row_index(rows, &source_layer_id)
                                            .and_then(|display_row| rows[display_row].stack_index);
                                        let to = rows.get(row).and_then(|entry| entry.stack_index);
                                        if let (Some(from), Some(to)) = (from, to) {
                                            if from != to {
                                                *timeline_action =
                                                    Some(TimelineCanvasAction::Reorder {
                                                        target: n.id.clone(),
                                                        from,
                                                        to,
                                                    });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        p.text(
                            module.left_center() + egui::vec2(7. * zoom, 0.),
                            egui::Align2::LEFT_CENTER,
                            &entry.label,
                            egui::FontId::proportional(9.5 * zoom),
                            Color32::from_gray(123),
                        );
                    }
                }
            }
        }
        if let Some((id, input, link)) = connection {
            if let Err(e) = wf::connect_in_document(&timeline_document, w, &id, input, link) {
                self.status = e;
            }
        }
        if let Some(link) = &self.authoring.nodes.workflows.connection {
            if let (Some(r), Some(pos)) = (rects.get(&link.node), ui.ctx().pointer_hover_pos()) {
                p.line_segment(
                    [r.right_center(), pos],
                    egui::Stroke::new(1., port_color(&link.port)),
                );
            }
        }
        if ui.input(|i| i.pointer.primary_released()) {
            self.authoring.nodes.workflows.timeline_reorder_drag = None;
            self.authoring.nodes.workflows.composition_row_drag = None;
            self.authoring.nodes.workflows.sequencer_reorder_drag = None;
            let state = &mut self.authoring.nodes.workflows;
            if let Some((target, input, revision)) = state.timeline_wire_drag.take() {
                if revision == self.session.revision()
                    && ui.input(|i| i.focused && !i.key_pressed(egui::Key::Escape))
                    && ui.ctx().pointer_hover_pos().is_some_and(|point| {
                        canvas.contains(point)
                            && !rects
                                .get(&target)
                                .is_some_and(|rect| rect.expand(12. * zoom).contains(point))
                    })
                {
                    *timeline_action = Some(TimelineCanvasAction::Disconnect { target, input });
                }
            }
            if let Some(drag) = state.node_drag.take() {
                if drag.revision == self.session.revision()
                    && ui.input(|i| i.focused && !i.key_pressed(egui::Key::Escape))
                {
                    for node in w
                        .nodes
                        .iter_mut()
                        .filter(|node| state.selected_nodes.contains(&node.id))
                    {
                        node.position[0] += drag.delta.x;
                        node.position[1] += drag.delta.y;
                    }
                }
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            self.authoring.nodes.workflows.node_drag = None;
            self.authoring.nodes.workflows.timeline_wire_drag = None;
            self.authoring.nodes.workflows.connection = None;
            self.authoring.nodes.workflows.library_drag = None;
            self.authoring.nodes.workflows.timeline_reorder_drag = None;
            self.authoring.nodes.workflows.composition_row_drag = None;
            self.authoring.nodes.workflows.sequencer_reorder_drag = None;
        }
        let state = &mut self.authoring.nodes.workflows;
        if hand || ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            state.link_marquee = None;
        }
        if !hand && background.drag_started() {
            if let Some(start) = ui
                .input(|i| i.pointer.press_origin())
                .filter(|p| !rects.values().any(|r| r.contains(*p)))
            {
                state.link_marquee = Some(start);
            }
        }
        if let Some(start) = state.link_marquee {
            if let Some(end) = ui.ctx().pointer_hover_pos() {
                let selection = Rect::from_two_pos(start, end);
                p.rect_stroke(
                    selection,
                    0.,
                    egui::Stroke::new(1., Color32::LIGHT_BLUE),
                    egui::StrokeKind::Inside,
                );
                if ui.input(|i| i.pointer.primary_released()) {
                    if !ui.input(|i| i.modifiers.shift) {
                        state.selected_links.clear();
                        state.selected_nodes.clear();
                    }
                    let nodes: Vec<_> = rects
                        .iter()
                        .filter(|(_, rect)| selection.intersects(**rect))
                        .map(|(id, _)| id.clone())
                        .collect();
                    if nodes.is_empty() {
                        for (key, link, points) in &wires {
                            if points
                                .windows(2)
                                .any(|p| selection.intersects(Rect::from_two_pos(p[0], p[1])))
                            {
                                state.selected_links.insert(key.clone(), link.clone());
                            }
                        }
                    } else {
                        state.selected_links.clear();
                        state.selected_nodes.extend(nodes);
                    }
                    state.selected = state.selected_nodes.iter().next().cloned();
                    state.link_marquee = None;
                }
            }
        } else if background.clicked() && !hand {
            if let Some(pos) = ui
                .ctx()
                .pointer_hover_pos()
                .filter(|p| !rects.values().any(|r| r.contains(*p)))
            {
                let hit = wires
                    .iter()
                    .filter_map(|(key, link, points)| {
                        let distance = wire_distance(points, pos);
                        (distance <= 6.).then_some((distance, key, link))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let shift = ui.input(|i| i.modifiers.shift);
                if !shift {
                    state.selected_links.clear();
                }
                if let Some((_, key, link)) = hit {
                    if shift && state.selected_links.contains_key(key) {
                        state.selected_links.remove(key);
                    } else {
                        state.selected_links.insert(key.clone(), link.clone());
                    }
                }
                state.selected = None;
                state.selected_nodes.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_loss_cancels_and_forgets_pending_workflow_gpu_preview() {
        let mut state = State::default();
        let (tx, rx) = mpsc::sync_channel(1);
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        state.pending = Some(rx);
        state.preview_cancel = Some(cancel.clone());
        state.preview_pending_key = Some("pending".into());
        state.preview_key = Some("shown".into());
        state.preview_size = [32, 18];
        drop(tx);

        state.cancel_gpu_preview();

        assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
        assert!(state.pending.is_none());
        assert!(state.preview_cancel.is_none());
        assert!(state.preview_pending_key.is_none());
        assert!(state.preview_key.is_none());
        assert!(state.preview.is_none());
        assert_eq!(state.preview_size, [0, 0]);
    }

    #[test]
    #[ignore = "requires native GPU; checks the production workflow preview pixel boundary"]
    fn workflow_preview_stays_on_gpu_until_native_display_texture() {
        let mut document = editor::blank();
        document.composition_mut().width = 640;
        document.composition_mut().height = 360;
        document.validate().unwrap();
        aetherflow_headless::render::reset_cpu_pixel_path_counters();

        let display = render_workflow_preview_gpu(&document, 0, &|| false).unwrap();
        assert!(display.width() <= 512 && display.height() <= 512);
        assert_eq!(
            aetherflow_headless::render::cpu_pixel_path_counters(),
            aetherflow_headless::render::CpuPixelPathCounters::default(),
            "workflow preview should not render, quantize, or pack pixels on the CPU"
        );
    }

    #[test]
    fn workflow_key_clipboard_preserves_keys_and_rejects_collisions_atomically() {
        use aetherflow_headless::document::{Key, TemporalTangents, Track};

        let mut source = aetherflow_headless::effects::default_effect("invert");
        let source_key = Key {
            time: Time::new(1, 100).unwrap(),
            value: serde_json::json!(0.625),
            tangents: Some(TemporalTangents {
                incoming: [0.2, 0.3],
                outgoing: [0.4, 0.5],
            }),
        };
        let second_key = Key {
            time: Time::new(2, 100).unwrap(),
            value: serde_json::json!(0.875),
            tangents: None,
        };
        source.animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: "hold".into(),
                keys: vec![source_key.clone(), second_key.clone()],
            },
        );
        let clipboard = WorkflowKeyClipboard {
            effect_kind: source.kind.clone(),
            plugin_id: workflow_effect_plugin_id(&source),
            property: "amount".into(),
            interpolation: "hold".into(),
            anchor: source_key.time,
            keys: vec![source_key.clone(), second_key.clone()],
        };

        let mut target = aetherflow_headless::effects::default_effect("invert");
        target.animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: "linear".into(),
                keys: vec![Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.1),
                    tangents: None,
                }],
            },
        );
        let paste_time = Time::new(3, 12).unwrap();
        let targets =
            paste_workflow_effect_keys(&mut target, "amount", paste_time, &clipboard).unwrap();
        let track = &target.animation["amount"];
        assert_eq!(track.interpolation, "linear");
        let pasted = track
            .keys
            .iter()
            .find(|key| key.time == paste_time)
            .unwrap();
        assert_eq!(pasted.value, source_key.value);
        assert_eq!(pasted.tangents, source_key.tangents);
        assert!(targets[1].compare(Time::new(13, 50).unwrap()).is_eq());
        assert_eq!(track.keys[2].value, second_key.value);

        let before_collision = target.clone();
        assert!(paste_workflow_effect_keys(&mut target, "amount", paste_time, &clipboard).is_err());
        assert_eq!(target, before_collision);

        let mut absent_track = aetherflow_headless::effects::default_effect("invert");
        paste_workflow_effect_keys(&mut absent_track, "amount", paste_time, &clipboard).unwrap();
        assert_eq!(absent_track.animation["amount"].interpolation, "hold");
        assert_eq!(absent_track.animation["amount"].keys[0].time, paste_time);
        assert!(
            paste_workflow_effect_keys(&mut absent_track, "redA", paste_time, &clipboard).is_err()
        );
        assert!(paste_workflow_effect_keys(
            &mut aetherflow_headless::effects::default_effect("blur"),
            "amount",
            paste_time,
            &clipboard
        )
        .is_err());
        let mut wrong_plugin = clipboard.clone();
        wrong_plugin.plugin_id = Some("com.example.other-plugin".into());
        assert!(paste_workflow_effect_keys(
            &mut aetherflow_headless::effects::default_effect("invert"),
            "amount",
            paste_time,
            &wrong_plugin
        )
        .is_err());
        let mut bounded = aetherflow_headless::effects::default_effect("invert");
        let before_bound_refusal = bounded.clone();
        let bounded_clipboard = WorkflowKeyClipboard {
            effect_kind: "invert".into(),
            plugin_id: workflow_effect_plugin_id(&bounded),
            property: "amount".into(),
            interpolation: "linear".into(),
            anchor: Time::new(-86400, 1).unwrap(),
            keys: vec![
                Key {
                    time: Time::new(-86400, 1).unwrap(),
                    value: serde_json::json!(0.2),
                    tangents: None,
                },
                Key {
                    time: Time::new(86400, 1).unwrap(),
                    value: serde_json::json!(0.8),
                    tangents: None,
                },
            ],
        };
        assert!(paste_workflow_effect_keys(
            &mut bounded,
            "amount",
            Time::new(3600, 1).unwrap(),
            &bounded_clipboard,
        )
        .is_err());
        assert_eq!(bounded, before_bound_refusal);

        let mut duplicate_source = source.clone();
        let duplicated = duplicate_workflow_effect_keys(
            &mut duplicate_source,
            "amount",
            &[source_key.time, second_key.time],
            12,
        )
        .unwrap();
        assert!(duplicated[0].compare(Time::new(31, 300).unwrap()).is_eq());
        assert!(duplicated[1].compare(Time::new(17, 150).unwrap()).is_eq());
        assert_eq!(duplicate_source.animation["amount"].interpolation, "hold");
        for (copied, original) in duplicate_source.animation["amount"]
            .keys
            .iter()
            .filter(|key| duplicated.iter().any(|time| time.compare(key.time).is_eq()))
            .zip([&source_key, &second_key])
        {
            assert_eq!(copied.value, original.value);
            assert_eq!(copied.tangents, original.tangents);
        }

        let mut duplicate_collision = source.clone();
        duplicate_collision
            .animation
            .get_mut("amount")
            .unwrap()
            .keys
            .push(Key {
                time: duplicated[0],
                value: serde_json::json!(0.4),
                tangents: None,
            });
        let before_duplicate_collision = duplicate_collision.clone();
        assert!(duplicate_workflow_effect_keys(
            &mut duplicate_collision,
            "amount",
            &[source_key.time, second_key.time],
            12,
        )
        .is_err());
        assert_eq!(duplicate_collision, before_duplicate_collision);

        let mut duplicate_bound = source.clone();
        duplicate_bound.animation.get_mut("amount").unwrap().keys = vec![Key {
            time: Time::new(86400, 1).unwrap(),
            value: serde_json::json!(0.4),
            tangents: None,
        }];
        let before_duplicate_bound = duplicate_bound.clone();
        assert!(duplicate_workflow_effect_keys(
            &mut duplicate_bound,
            "amount",
            &[Time::new(86400, 1).unwrap()],
            12,
        )
        .is_err());
        assert_eq!(duplicate_bound, before_duplicate_bound);

        let mut duplicate_limit = aetherflow_headless::effects::default_effect("invert");
        duplicate_limit.animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: "linear".into(),
                keys: (0..256)
                    .map(|frame| Key {
                        time: Time::new(frame, 12).unwrap(),
                        value: serde_json::json!(0.5),
                        tangents: None,
                    })
                    .collect(),
            },
        );
        let before_duplicate_limit = duplicate_limit.clone();
        assert!(duplicate_workflow_effect_keys(
            &mut duplicate_limit,
            "amount",
            &[Time::new(255, 12).unwrap()],
            12,
        )
        .is_err());
        assert_eq!(duplicate_limit, before_duplicate_limit);
    }

    #[test]
    fn focused_workflow_duplicate_dispatch_and_raw_shortcut_duplicate_keys_only() {
        use aetherflow_headless::document::{Key, TemporalTangents, Track};

        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut document = studio.session.snapshot().document;
        editor::feature(&mut document, "color-effects.v1");
        let mut workflow = wf::new_workflow("key-duplicate", "Key duplicate");
        workflow.fps = 12;
        workflow.frames = 12;
        let mut source = wf::new_node(&workflow, "composition");
        wf::bind(&document, &mut source, &document.composition().id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);

        let mut effect_node = wf::new_node(&workflow, "effect:invert");
        effect_node.inputs = vec![None];
        let effect_id = effect_node.id.clone();
        let effect = effect_node.effect.as_mut().unwrap();
        effect.animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: "hold".into(),
                keys: vec![
                    Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(0.25),
                        tangents: Some(TemporalTangents {
                            incoming: [0.1, 0.2],
                            outgoing: [0.3, 0.4],
                        }),
                    },
                    Key {
                        time: Time::new(1, 2).unwrap(),
                        value: serde_json::json!(0.75),
                        tangents: Some(TemporalTangents {
                            incoming: [0.5, 0.6],
                            outgoing: [0.7, 0.8],
                        }),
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
            &mut document,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        studio.replace_project(document);
        let snapshot = studio.session.snapshot();
        let source_times = [Time::new(0, 1).unwrap(), Time::new(1, 2).unwrap()];
        let source_book = wf::read(&snapshot.document).unwrap();
        let source_effect = source_book.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap();
        {
            let state = &mut studio.authoring.nodes.workflows;
            state.session = snapshot.session_id;
            state.active = workflow.id.clone();
            state.selected = Some(effect_id.clone());
            state.preview_frame = 3;
            state.key_selection = source_times.to_vec();
            state.key_lane_focus = Some(WorkflowKeyFocus {
                session_id: snapshot.session_id,
                revision: snapshot.revision,
                workflow_id: workflow.id.clone(),
                node_id: effect_id.clone(),
                property: "amount".into(),
            });
            state.key_clipboard =
                workflow_effect_key_clipboard(source_effect, "amount", &source_times).unwrap();
        }
        let original_document = studio.session.snapshot().document;
        let original_layer_count = original_document.composition().layers.len();
        let original_history = studio.session.history().current;
        let clipboard_before = studio.authoring.nodes.workflows.key_clipboard.clone();
        let eligibility = studio.session.snapshot();
        assert_eq!(
            studio
                .workflow_effect_key_duplicate_state(eligibility.session_id, eligibility.revision),
            (true, true)
        );

        let context = egui::Context::default();
        studio.dispatch("duplicate", &context);
        assert_eq!(studio.session.history().current, original_history + 1);
        assert_eq!(
            studio
                .session
                .snapshot()
                .document
                .composition()
                .layers
                .len(),
            original_layer_count,
            "native Duplicate must not duplicate a composition layer"
        );
        assert_eq!(
            studio.authoring.nodes.workflows.key_selection,
            vec![Time::new(7, 12).unwrap(), Time::new(13, 12).unwrap()]
        );
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 7);
        assert_eq!(
            studio.authoring.nodes.workflows.key_clipboard, clipboard_before,
            "Duplicate must leave the reusable clipboard untouched"
        );
        let duplicated_document = studio.session.snapshot().document;
        let duplicated_effect = wf::read(&duplicated_document).unwrap().workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .clone();
        let track = &duplicated_effect.animation["amount"];
        assert_eq!(track.interpolation, "hold");
        for (copied_time, source_time) in [
            (Time::new(7, 12).unwrap(), source_times[0]),
            (Time::new(13, 12).unwrap(), source_times[1]),
        ] {
            let copied = track
                .keys
                .iter()
                .find(|key| key.time.compare(copied_time).is_eq())
                .unwrap();
            let source = track
                .keys
                .iter()
                .find(|key| key.time.compare(source_time).is_eq())
                .unwrap();
            assert_eq!(copied.value, source.value);
            assert_eq!(copied.tangents, source.tangents);
        }
        let reopened = aetherflow_headless::document::Document::parse(
            &duplicated_document.serialize().unwrap(),
        )
        .unwrap();
        assert_eq!(
            wf::read(&reopened).unwrap().workflows[0]
                .nodes
                .iter()
                .find(|node| node.id == effect_id)
                .unwrap()
                .effect
                .as_ref()
                .unwrap()
                .animation["amount"],
            *track
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, original_document);
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, duplicated_document);

        let accepted = studio.session.snapshot();
        {
            let state = &mut studio.authoring.nodes.workflows;
            state.key_selection = source_times.to_vec();
            state.key_lane_focus.as_mut().unwrap().revision = accepted.revision.saturating_sub(1);
        }
        let before_stale_native = studio.session.snapshot().document;
        let stale_native_history = studio.session.history().current;
        studio.dispatch("duplicate", &context);
        assert_eq!(studio.session.snapshot().document, before_stale_native);
        assert_eq!(studio.session.history().current, stale_native_history);
        assert!(studio.authoring.nodes.workflows.key_lane_focus.is_none());
        assert_eq!(
            studio
                .session
                .snapshot()
                .document
                .composition()
                .layers
                .len(),
            original_layer_count,
            "a stale native Duplicate Keys target must not fall through to layer duplication"
        );

        {
            let state = &mut studio.authoring.nodes.workflows;
            state.key_selection = source_times.to_vec();
            state.key_lane_focus = Some(WorkflowKeyFocus {
                session_id: accepted.session_id,
                revision: accepted.revision.saturating_sub(1),
                workflow_id: workflow.id.clone(),
                node_id: effect_id.clone(),
                property: "amount".into(),
            });
        }
        let stale_raw_context = egui::Context::default();
        let stale_raw_history = studio.session.history().current;
        let before_stale_raw = studio.session.snapshot().document;
        let mut stale_raw_output = stale_raw_context.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800., 600.),
                )),
                events: vec![
                    egui::Event::ModifiersChanged(egui::Modifiers {
                        command: true,
                        ctrl: true,
                        ..egui::Modifiers::NONE
                    }),
                    egui::Event::Key {
                        key: egui::Key::D,
                        physical_key: Some(egui::Key::D),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers {
                            command: true,
                            ctrl: true,
                            ..egui::Modifiers::NONE
                        },
                    },
                ],
                ..Default::default()
            },
            |ui| studio.app_shortcuts(ui.ctx()),
        );
        stale_raw_output.textures_delta.clear();
        assert_eq!(studio.session.snapshot().document, before_stale_raw);
        assert_eq!(studio.session.history().current, stale_raw_history);
        assert!(studio.authoring.nodes.workflows.key_lane_focus.is_none());
        assert!(!stale_raw_context.input(|input| input.key_pressed(egui::Key::D)));
        assert_eq!(
            studio
                .session
                .snapshot()
                .document
                .composition()
                .layers
                .len(),
            original_layer_count,
            "a stale raw Cmd+D target must be consumed before generic duplication"
        );

        let accepted = studio.session.snapshot();
        {
            let state = &mut studio.authoring.nodes.workflows;
            state.key_selection = vec![Time::new(7, 12).unwrap(), Time::new(13, 12).unwrap()];
            state.key_lane_focus = Some(WorkflowKeyFocus {
                session_id: accepted.session_id,
                revision: accepted.revision,
                workflow_id: workflow.id.clone(),
                node_id: effect_id.clone(),
                property: "amount".into(),
            });
        }
        let before_raw_shortcut = studio.session.snapshot().document;
        let raw_history = studio.session.history().current;
        let mut raw_output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800., 600.),
                )),
                events: vec![
                    egui::Event::ModifiersChanged(egui::Modifiers {
                        command: true,
                        ctrl: true,
                        ..egui::Modifiers::NONE
                    }),
                    egui::Event::Key {
                        key: egui::Key::D,
                        physical_key: Some(egui::Key::D),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers {
                            command: true,
                            ctrl: true,
                            ..egui::Modifiers::NONE
                        },
                    },
                ],
                ..Default::default()
            },
            |ui| studio.app_shortcuts(ui.ctx()),
        );
        raw_output.textures_delta.clear();
        assert_eq!(studio.session.history().current, raw_history + 1);
        assert_eq!(
            studio
                .session
                .snapshot()
                .document
                .composition()
                .layers
                .len(),
            original_layer_count,
            "raw Cmd+D must not fall through to layer duplication"
        );
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 11);
        assert_eq!(
            studio.authoring.nodes.workflows.key_selection,
            vec![Time::new(14, 12).unwrap(), Time::new(20, 12).unwrap()]
        );
        assert!(!context.input(|input| input.key_pressed(egui::Key::D)));
        assert_ne!(studio.session.snapshot().document, before_raw_shortcut);

        let accepted = studio.session.snapshot();
        {
            studio.authoring.nodes.workflows.key_lane_focus = Some(WorkflowKeyFocus {
                session_id: accepted.session_id,
                revision: accepted.revision,
                workflow_id: workflow.id.clone(),
                node_id: effect_id.clone(),
                property: "amount".into(),
            });
        }
        studio.authoring.nodes.workflows.key_selection = source_times.to_vec();
        let before_collision = studio.session.snapshot().document;
        let before_collision_history = studio.session.history().current;
        studio.dispatch("duplicate", &context);
        assert_eq!(studio.session.snapshot().document, before_collision);
        assert_eq!(
            studio.session.history().current,
            before_collision_history,
            "occupied destination must refuse the whole duplicate"
        );
        assert!(studio.status.contains("already exists"));

        studio.authoring.nodes.workflows.key_selection.clear();
        let before_empty = studio.session.snapshot().document;
        let history_before_empty = studio.session.history().current;
        let eligible = studio.session.snapshot();
        assert_eq!(
            studio.workflow_effect_key_duplicate_state(eligible.session_id, eligible.revision),
            (true, false),
            "an empty but focused lane remains the selected Duplicate Keys target"
        );
        studio.dispatch("duplicate", &context);
        assert_eq!(studio.session.snapshot().document, before_empty);
        assert_eq!(studio.session.history().current, history_before_empty);

        let text_context = egui::Context::default();
        let mut text_buffer = String::new();
        let mut text_output = text_context.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400., 200.),
                )),
                ..Default::default()
            },
            |ui| {
                ui.add(egui::TextEdit::singleline(&mut text_buffer))
                    .request_focus();
            },
        );
        text_output.textures_delta.clear();
        assert!(text_context.egui_wants_keyboard_input());
        let before_text = studio.session.snapshot().document;
        let history_before_text = studio.session.history().current;
        studio.dispatch("duplicate", &text_context);
        assert_eq!(studio.session.snapshot().document, before_text);
        assert_eq!(studio.session.history().current, history_before_text);

        studio.open_settings();
        let before_modal = studio.session.snapshot().document;
        let history_before_modal = studio.session.history().current;
        studio.dispatch("duplicate", &context);
        assert_eq!(studio.session.snapshot().document, before_modal);
        assert_eq!(studio.session.history().current, history_before_modal);
    }

    #[test]
    fn composition_row_drag_resolves_source_by_layer_identity() {
        let rows = vec![
            CompositionNodeRow {
                label: "Other".into(),
                layer_id: Some("other".into()),
                socket_slot: None,
                stack_index: Some(0),
            },
            CompositionNodeRow {
                label: "Moved".into(),
                layer_id: Some("moved".into()),
                socket_slot: Some(0),
                stack_index: Some(1),
            },
        ];
        assert_eq!(composition_row_index(&rows, "moved"), Some(1));
        assert_eq!(composition_row_index(&rows[..1], "moved"), None);
    }

    #[test]
    fn workflow_effect_lane_advances_between_off_grid_keys_without_overflow() {
        use aetherflow_headless::document::{Key, Time, Track};

        let mut effect = aetherflow_headless::effects::default_effect("invert");
        let source_times = [
            Time::new(1, 100).unwrap(),
            Time::new(2, 100).unwrap(),
            Time::new(20, 12).unwrap(),
            Time::new(21, 12).unwrap(),
        ];
        effect.animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: "linear".into(),
                keys: source_times
                    .into_iter()
                    .map(|time| Key {
                        tangents: None,
                        time,
                        value: serde_json::json!(0.5),
                    })
                    .collect(),
            },
        );
        assert_eq!(
            workflow_key_frame(Time::new(1, 100).unwrap(), 12, 12),
            (0, false)
        );
        assert_eq!(
            workflow_key_frame(Time::new(2, 100).unwrap(), 12, 12),
            (0, false)
        );
        assert_eq!(
            workflow_key_frame(Time::new(11, 12).unwrap(), 12, 12),
            (11, true)
        );
        assert_eq!(
            workflow_key_frame(Time::new(23, 24).unwrap(), 12, 12),
            (11, false)
        );
        assert_eq!(
            workflow_key_frame(Time::new(20, 12).unwrap(), 12, 12),
            (11, false)
        );
        assert!(workflow_key_tooltip(Time::new(20, 12).unwrap(), 12, 12)
            .contains("outside the workflow range"));

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let mut frame = 0;
        let mut selected: Option<Time> = None;
        let run = |frame: i64, selected: Option<Time>, width: f32| {
            let mut event = WorkflowKeyLaneEvent::default();
            let current = Time::new(frame, 12).unwrap();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 48.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    workflow_effect_lane(
                        ui,
                        egui::Id::new("workflow-off-grid"),
                        &effect,
                        "amount",
                        12,
                        12,
                        selected.unwrap_or(current),
                        None,
                        None,
                        &[],
                        false,
                        &mut event,
                    );
                },
            );
            output.textures_delta.clear();
            (output, event.selected)
        };
        let click = |position: egui::Pos2, frame: &mut i64, selected: &mut Option<Time>| {
            for pressed in [true, false] {
                let mut event = WorkflowKeyLaneEvent::default();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(220., 48.),
                        )),
                        events: vec![
                            egui::Event::PointerMoved(position),
                            egui::Event::PointerButton {
                                pos: position,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ui| {
                        let current = Time::new(*frame, 12).unwrap();
                        workflow_effect_lane(
                            ui,
                            egui::Id::new("workflow-off-grid"),
                            &effect,
                            "amount",
                            12,
                            12,
                            selected.unwrap_or(current),
                            None,
                            None,
                            &[],
                            false,
                            &mut event,
                        );
                    },
                );
                output.textures_delta.clear();
                if let Some((_, time)) = event.selected {
                    *selected = Some(time);
                    *frame = workflow_key_frame(time, 12, 12).0;
                }
            }
        };
        let (initial, _) = run(frame, selected, 220.);
        let mut markers: Vec<_> = initial
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "◆" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .collect();
        markers.sort_by(|left, right| left.x.total_cmp(&right.x));
        assert_eq!(markers.len(), 2);
        click(markers[0], &mut frame, &mut selected);
        assert_eq!(frame, 0);
        assert_eq!(selected, Some(Time::new(1, 100).unwrap()));

        let (after_first, _) = run(frame, selected, 220.);
        let next = after_first
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "›" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("next-key control is visible");
        click(next, &mut frame, &mut selected);
        assert_eq!(
            frame, 0,
            "both subframe keys seek to the same display frame"
        );
        assert_eq!(selected, Some(Time::new(1, 50).unwrap()));
        assert_eq!(
            workflow_key_neighbor(
                &[
                    Time::new(1, 100).unwrap(),
                    Time::new(1, 50).unwrap(),
                    Time::new(20, 12).unwrap(),
                    Time::new(7, 4).unwrap(),
                ],
                Time::new(1, 50).unwrap(),
                true,
            ),
            Some(Time::new(20, 12).unwrap()),
            "navigation reaches the first out-of-range key"
        );

        let (after_clipped, _) = run(frame, selected, 220.);
        assert!(after_clipped.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) => text.galley.text() == "+",
            _ => false,
        }));
        let next = after_clipped
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "›" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("next-key control remains available for clipped keys");
        click(next, &mut frame, &mut selected);
        assert_eq!(frame, 11);
        assert_eq!(selected, Some(Time::new(5, 3).unwrap()));
        let next = run(frame, selected, 220.)
            .0
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "›" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("navigation advances between keys clamped to one frame");
        click(next, &mut frame, &mut selected);
        assert_eq!(frame, 11);
        assert_eq!(selected, Some(Time::new(7, 4).unwrap()));
        assert_eq!(
            effect.animation["amount"]
                .keys
                .iter()
                .map(|key| key.time)
                .collect::<Vec<_>>(),
            source_times,
            "navigation leaves authored rational key times unchanged"
        );

        let (narrow, _) = run(frame, selected, 120.);
        for center in narrow.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.pos + text.galley.size() * 0.5),
            _ => None,
        }) {
            assert!(
                center.x >= 0. && center.x <= 120.,
                "lane text overflowed: {center:?}"
            );
        }
    }

    #[test]
    fn workflow_effect_key_move_is_exact_and_collision_safe() {
        use aetherflow_headless::document::{Key, Time, Track};

        let mut effect = aetherflow_headless::effects::default_effect("gradient");
        for property in ["amount", "redA"] {
            effect.animation.insert(
                property.into(),
                Track {
                    property: property.into(),
                    interpolation: "linear".into(),
                    keys: vec![
                        Key {
                            time: Time::new(1, 100).unwrap(),
                            value: serde_json::json!(0.25),
                            tangents: None,
                        },
                        Key {
                            time: Time::new(2, 100).unwrap(),
                            value: serde_json::json!(0.75),
                            tangents: None,
                        },
                    ],
                },
            );
        }
        let original = effect.clone();
        let moved_to = Time::new(1, 12).unwrap();
        assert!(move_workflow_effect_keys(
            &mut effect,
            "amount",
            &[Time::new(1, 100).unwrap()],
            Time::new(1, 100).unwrap(),
            moved_to
        )
        .unwrap());
        let moved_key = effect.animation["amount"]
            .keys
            .iter()
            .find(|key| key.time.compare(moved_to).is_eq())
            .unwrap();
        assert_eq!(moved_key.value, serde_json::json!(0.25));
        assert_eq!(effect.animation["redA"], original.animation["redA"]);

        let before_collision = effect.clone();
        assert!(move_workflow_effect_keys(
            &mut effect,
            "amount",
            &[moved_to],
            moved_to,
            Time::new(2, 100).unwrap()
        )
        .is_err());
        assert_eq!(effect, before_collision, "collision refusal is atomic");

        let mut group = aetherflow_headless::effects::default_effect("gradient");
        group.animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: "hold".into(),
                keys: vec![
                    Key {
                        time: Time::new(1, 100).unwrap(),
                        value: serde_json::json!(0.2),
                        tangents: None,
                    },
                    Key {
                        time: Time::new(2, 100).unwrap(),
                        value: serde_json::json!(0.4),
                        tangents: None,
                    },
                    Key {
                        time: Time::new(1, 2).unwrap(),
                        value: serde_json::json!(0.7),
                        tangents: None,
                    },
                ],
            },
        );
        let group_before_collision = group.clone();
        assert!(move_workflow_effect_keys(
            &mut group,
            "amount",
            &[Time::new(1, 100).unwrap(), Time::new(2, 100).unwrap()],
            Time::new(1, 100).unwrap(),
            Time::new(1, 2).unwrap(),
        )
        .is_err());
        assert_eq!(group, group_before_collision, "group collision is atomic");
        assert!(move_workflow_effect_keys(
            &mut group,
            "amount",
            &[Time::new(1, 100).unwrap(), Time::new(2, 100).unwrap()],
            Time::new(1, 100).unwrap(),
            Time::new(1, 4).unwrap(),
        )
        .unwrap());
        let moved_times = group.animation["amount"]
            .keys
            .iter()
            .map(|key| key.time)
            .collect::<Vec<_>>();
        assert_eq!(
            moved_times,
            vec![
                Time::new(25, 100).unwrap(),
                Time::new(26, 100).unwrap(),
                Time::new(1, 2).unwrap()
            ]
        );
        assert_eq!(group.animation["amount"].interpolation, "hold");

        let mut preview_edge = aetherflow_headless::effects::default_effect("gradient");
        preview_edge.animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: "linear".into(),
                keys: vec![
                    Key {
                        time: Time::new(-86400, 1).unwrap(),
                        value: serde_json::json!(0.2),
                        tangents: None,
                    },
                    Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(0.5),
                        tangents: None,
                    },
                ],
            },
        );
        assert!(move_workflow_effect_keys(
            &mut preview_edge,
            "amount",
            &[Time::new(-86400, 1).unwrap(), Time::new(0, 1).unwrap()],
            Time::new(0, 1).unwrap(),
            Time::new(1, 4).unwrap(),
        )
        .unwrap());
        assert!(preview_edge.animation["amount"]
            .keys
            .iter()
            .any(|key| key.time.compare(Time::new(-345599, 4).unwrap()).is_eq()));
        assert!(aetherflow_headless::effects::valid(&preview_edge));

        let mut day_bound = aetherflow_headless::effects::default_effect("gradient");
        day_bound.animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: "linear".into(),
                keys: vec![
                    Key {
                        time: Time::new(-86400, 1).unwrap(),
                        value: serde_json::json!(0.2),
                        tangents: None,
                    },
                    Key {
                        time: Time::new(86400, 1).unwrap(),
                        value: serde_json::json!(0.8),
                        tangents: None,
                    },
                ],
            },
        );
        let day_bound_before = day_bound.clone();
        assert!(move_workflow_effect_keys(
            &mut day_bound,
            "amount",
            &[Time::new(-86400, 1).unwrap(), Time::new(86400, 1).unwrap()],
            Time::new(-86400, 1).unwrap(),
            Time::new(3600, 1).unwrap(),
        )
        .is_err());
        assert_eq!(
            day_bound, day_bound_before,
            "24-hour bound refusal is atomic"
        );

        let off_grid = Time::new(7, 100).unwrap();
        assert!(workflow_drag_is_noop(off_grid, 1, 12, 12));
        assert!(!workflow_drag_is_noop(off_grid, 2, 12, 12));
    }

    #[test]
    fn workflow_key_range_cancels_for_stale_context_text_and_modal() {
        use aetherflow_headless::document::Time;

        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let snapshot = studio.session.snapshot();
        let target = WorkflowKeyFocus {
            session_id: snapshot.session_id,
            revision: snapshot.revision,
            workflow_id: "workflow-range-cancel".into(),
            node_id: "effect-range-cancel".into(),
            property: "amount".into(),
        };
        let lane_rect = Rect::from_min_size(egui::pos2(20., 30.), egui::vec2(120., 20.));
        let selected = Time::new(1, 4).unwrap();
        let prior = Time::new(0, 1).unwrap();
        let seed = |studio: &mut Studio| {
            let state = &mut studio.authoring.nodes.workflows;
            state.active = target.workflow_id.clone();
            state.context = target.workflow_id.clone();
            state.selected = Some(target.node_id.clone());
            state.preview_frame = 4;
            state.key_lane_focus = Some(target.clone());
            state.key_lane_rect = Some(lane_rect);
            state.key_selection = vec![selected];
            state.key_seek = Some(WorkflowKeySeek {
                session_id: target.session_id,
                revision: target.revision,
                workflow_id: target.workflow_id.clone(),
                node_id: target.node_id.clone(),
                property: target.property.clone(),
                key_time: selected,
                frame: 4,
            });
            state.key_range_drag = Some(WorkflowKeyRangeDrag {
                target: target.clone(),
                start_x: 40.,
                current_x: 80.,
                additive: false,
                lane_rect,
                original_frame: 4,
                prior_seek: Some(WorkflowKeySeek {
                    session_id: target.session_id,
                    revision: target.revision,
                    workflow_id: target.workflow_id.clone(),
                    node_id: target.node_id.clone(),
                    property: target.property.clone(),
                    key_time: prior,
                    frame: 0,
                }),
                prior_selection: vec![prior],
                prior_focus: Some(target.clone()),
                prior_lane_rect: Some(lane_rect),
            });
        };
        let document = snapshot.document;
        let history = studio.session.history().current;
        let ctx = egui::Context::default();

        seed(&mut studio);
        studio.authoring.nodes.workflows.active = "another-workflow".into();
        let mut stale_output = ctx.run_ui(Default::default(), |ui| {
            assert!(!studio.workflow_effect_key_shortcut(ui.ctx()));
        });
        stale_output.textures_delta.clear();
        assert!(studio.authoring.nodes.workflows.key_range_drag.is_none());
        assert!(studio.authoring.nodes.workflows.key_selection.is_empty());
        assert!(studio.authoring.nodes.workflows.key_lane_focus.is_none());
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 4);

        seed(&mut studio);
        let text_id = egui::Id::new("workflow-range-text-input");
        ctx.memory_mut(|memory| memory.request_focus(text_id));
        let mut text = String::new();
        let mut text_consumed = true;
        let mut text_output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(300., 100.),
                )),
                ..Default::default()
            },
            |ui| {
                ui.add(egui::TextEdit::singleline(&mut text).id(text_id));
                text_consumed = studio.workflow_effect_key_shortcut(ui.ctx());
            },
        );
        text_output.textures_delta.clear();
        assert!(!text_consumed);
        assert!(studio.authoring.nodes.workflows.key_range_drag.is_none());
        assert!(studio.authoring.nodes.workflows.key_selection.is_empty());
        assert!(studio.authoring.nodes.workflows.key_lane_focus.is_none());
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 4);

        seed(&mut studio);
        studio.show_splash = true;
        let mut modal_output = ctx.run_ui(Default::default(), |ui| {
            assert!(!studio.workflow_effect_key_shortcut(ui.ctx()));
        });
        modal_output.textures_delta.clear();
        assert!(studio.authoring.nodes.workflows.key_range_drag.is_none());
        assert!(studio.authoring.nodes.workflows.key_selection.is_empty());
        assert!(studio.authoring.nodes.workflows.key_lane_focus.is_none());
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 4);
        assert_eq!(studio.session.snapshot().document, document);
        assert_eq!(studio.session.history().current, history);
    }

    #[test]
    fn workflow_effect_inspector_authors_sampled_keys_on_workflow_clock() {
        use aetherflow_headless::document::{Key, Time, Track};

        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut document = studio.session.snapshot().document;
        let timeline_fps = document.composition().fps;
        editor::feature(&mut document, "image-effects.v1");
        editor::feature(&mut document, "color-effects.v1");

        let mut workflow = wf::new_workflow("animated-effect-ui", "Animated effect UI");
        workflow.width = 16;
        workflow.height = 16;
        workflow.fps = 12;
        workflow.frames = 12;
        let mut source = wf::new_node(&workflow, "composition");
        wf::bind(&document, &mut source, &document.composition().id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);

        let mut effect_node = wf::new_node(&workflow, "effect:gradient");
        effect_node.inputs = vec![None];
        let effect_id = effect_node.id.clone();
        let effect = effect_node.effect.as_mut().unwrap();
        for (property, start, end) in [
            ("amount", 0.2, 0.8),
            ("redA", 0.0, 1.0),
            ("greenA", 1.0, 0.0),
            ("blueA", 0.25, 0.75),
        ] {
            effect.animation.insert(
                property.into(),
                Track {
                    property: property.into(),
                    interpolation: "linear".into(),
                    keys: vec![
                        Key {
                            time: Time::new(0, 1).unwrap(),
                            value: serde_json::json!(start),
                            tangents: None,
                        },
                        Key {
                            time: Time::new(6, 12).unwrap(),
                            value: serde_json::json!(end),
                            tangents: None,
                        },
                    ],
                },
            );
        }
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

        let mut untouched_effect = wf::new_node(&workflow, "effect:invert");
        let untouched_id = untouched_effect.id.clone();
        untouched_effect.effect.as_mut().unwrap().amount = 0.37;
        workflow.nodes.push(untouched_effect);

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
            &mut document,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        studio.replace_project(document.clone());
        let snapshot = studio.session.snapshot();
        studio.authoring.nodes.workflows.session = snapshot.session_id;
        studio.authoring.nodes.workflows.context = workflow.id.clone();
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.selected = Some(effect_id.clone());
        studio.authoring.nodes.workflows.preview_frame = 3;
        studio.authoring.nodes.workflows.inspector_width = 400.;

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let run = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| studio.node_editor(ui),
            );
            output.textures_delta.clear();
            output
        };
        let key_button_position = |ctx: &egui::Context, output: &egui::FullOutput, label: &str| {
            let (label_x, label_y, row_clip) = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        let center = text.pos + text.galley.size() * 0.5;
                        Some((center.x, center.y, shape.clip_rect))
                    }
                    _ => None,
                })
                .min_by(|left, right| left.1.total_cmp(&right.1))
                .unwrap_or_else(|| panic!("missing inspector label {label}"));
            let lane_start = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text)
                        if text.galley.text() == "‹" && shape.clip_rect.intersects(row_clip) =>
                    {
                        let center = text.pos + text.galley.size() * 0.5;
                        ((center.y - label_y).abs() < 10. && center.x > label_x).then_some(center.x)
                    }
                    _ => None,
                })
                .min_by(f32::total_cmp)
                .unwrap_or_else(|| panic!("missing previous-key control beside {label}"));
            let key_rects = ctx.data(|data| {
                data.get_temp::<Vec<Rect>>(egui::Id::new("compact_transform_key_rects"))
                    .unwrap_or_default()
            });
            key_rects
                .into_iter()
                .filter_map(|rect| {
                    let center = rect.center();
                    (row_clip.intersects(rect)
                        && (center.y - label_y).abs() < 10.
                        && center.x < label_x
                        && center.x < lane_start)
                        .then_some(((center.y - label_y).abs(), center))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, center)| center)
                .unwrap_or_else(|| panic!("missing key toggle beside {label}"))
        };
        let row_symbols = |output: &egui::FullOutput, label: &str, symbol: &str| {
            let labels = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        let center = text.pos + text.galley.size() * 0.5;
                        Some((center, shape.clip_rect))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let arrow_shapes = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == "‹" => {
                        let center = text.pos + text.galley.size() * 0.5;
                        Some((center, shape.clip_rect))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let (label_y, row_clip) = labels
                .iter()
                .filter_map(|(center, clip)| {
                    let nearest = arrow_shapes
                        .iter()
                        .filter(|(arrow, arrow_clip)| {
                            arrow_clip.intersects(*clip)
                                && arrow.x > center.x
                                && (arrow.y - center.y).abs() < 10.
                        })
                        .map(|(arrow, _)| (arrow.y - center.y).abs())
                        .min_by(f32::total_cmp)?;
                    (nearest < 10.).then_some((nearest, center.y, *clip))
                })
                .min_by(|left, right| left.0.total_cmp(&right.0))
                .map(|(_, y, clip)| (y, clip))
                .unwrap_or_else(|| panic!("missing inspector label {label} beside a key lane"));
            let lane_left = arrow_shapes
                .iter()
                .filter_map(|(center, _)| {
                    (center.x > row_clip.left() && (center.y - label_y).abs() < 10.)
                        .then_some(center.x)
                })
                .min_by(f32::total_cmp)
                .unwrap_or_else(|| {
                    panic!(
                        "missing previous-key control beside {label}; label_y={label_y}, row_clip={row_clip:?}, arrows={arrow_shapes:?}"
                    )
                });
            let mut positions: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text)
                        if text.galley.text() == symbol && shape.clip_rect.intersects(row_clip) =>
                    {
                        let center = text.pos + text.galley.size() * 0.5;
                        let in_lane = !matches!(symbol, "◆" | "+" | "−") || center.x > lane_left;
                        ((center.y - label_y).abs() < 10. && in_lane).then_some(center)
                    }
                    _ => None,
                })
                .collect();
            positions.sort_by(|left, right| left.x.total_cmp(&right.x));
            positions
        };
        let lane_symbols = |output: &egui::FullOutput, lane: Rect, symbol: &str| {
            let mut positions: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == symbol => {
                        let center = text.pos + text.galley.size() * 0.5;
                        lane.contains(center).then_some(center)
                    }
                    _ => None,
                })
                .collect();
            positions.sort_by(|left, right| left.x.total_cmp(&right.x));
            positions
        };
        let click = |studio: &mut Studio, position: egui::Pos2| {
            for pressed in [true, false] {
                run(
                    studio,
                    vec![
                        egui::Event::PointerMoved(position),
                        egui::Event::PointerButton {
                            pos: position,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        let shift_click = |studio: &mut Studio, position: egui::Pos2| {
            let modifiers = egui::Modifiers {
                shift: true,
                ..egui::Modifiers::NONE
            };
            for pressed in [true, false] {
                run(
                    studio,
                    vec![
                        egui::Event::ModifiersChanged(modifiers),
                        egui::Event::PointerMoved(position),
                        egui::Event::PointerButton {
                            pos: position,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers,
                        },
                    ],
                );
            }
        };
        let shortcut = |studio: &mut Studio, key: egui::Key| {
            let modifiers = if matches!(
                key,
                egui::Key::A | egui::Key::C | egui::Key::V | egui::Key::X
            ) {
                egui::Modifiers {
                    ctrl: true,
                    command: true,
                    ..egui::Modifiers::NONE
                }
            } else {
                egui::Modifiers::NONE
            };
            let mut consumed = false;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 900.),
                    )),
                    events: vec![
                        egui::Event::ModifiersChanged(modifiers),
                        egui::Event::Key {
                            key,
                            physical_key: Some(key),
                            pressed: true,
                            repeat: false,
                            modifiers,
                        },
                    ],
                    ..Default::default()
                },
                |ui| consumed = studio.workflow_effect_key_shortcut(ui.ctx()),
            );
            output.textures_delta.clear();
            consumed
        };
        let dispatch = |studio: &mut Studio, action: &str| {
            studio.dispatch(action, &ctx);
        };

        let mut initial_output = run(&mut studio, vec![]);
        assert!(
            initial_output
                .shapes
                .iter()
                .any(|shape| match &shape.shape {
                    egui::Shape::Text(text) => text.galley.text() == "50%",
                    _ => false,
                }),
            "amount field should display the value sampled at frame 3"
        );
        let history_before_copy = studio.session.history().current;
        let document_before_copy = studio.session.snapshot().document;
        let initial_amount_markers = row_symbols(&initial_output, "Blend With Original", "◆");
        assert_eq!(initial_amount_markers.len(), 2);
        click(&mut studio, initial_amount_markers[0]);
        let after_first_select = run(&mut studio, vec![]);
        shift_click(
            &mut studio,
            *row_symbols(&after_first_select, "Blend With Original", "◆")
                .last()
                .unwrap(),
        );
        assert_eq!(studio.authoring.nodes.workflows.key_selection.len(), 2);
        let selected_again = run(&mut studio, vec![]);
        shift_click(
            &mut studio,
            *row_symbols(&selected_again, "Blend With Original", "◆")
                .last()
                .unwrap(),
        );
        assert_eq!(studio.authoring.nodes.workflows.key_selection.len(), 1);
        let selected_once = run(&mut studio, vec![]);
        shift_click(
            &mut studio,
            *row_symbols(&selected_once, "Blend With Original", "◆")
                .last()
                .unwrap(),
        );
        assert_eq!(studio.authoring.nodes.workflows.key_selection.len(), 2);
        studio.authoring.nodes.workflows.preview_frame = 3;
        let _ = run(&mut studio, vec![]);
        let before_select_all = studio.session.snapshot().document;
        let select_all_history = studio.session.history().current;
        let seek_before_select_all = studio
            .authoring
            .nodes
            .workflows
            .key_seek
            .as_ref()
            .map(|seek| (seek.key_time, seek.frame));
        let eligibility_snapshot = studio.session.snapshot();
        assert!(studio.workflow_effect_key_cut_enabled(
            eligibility_snapshot.session_id,
            eligibility_snapshot.revision
        ));
        assert!(shortcut(&mut studio, egui::Key::A));
        assert_eq!(studio.authoring.nodes.workflows.key_selection.len(), 2);
        assert_eq!(
            studio.authoring.nodes.workflows.key_selection,
            vec![Time::new(0, 1).unwrap(), Time::new(6, 12).unwrap()]
        );
        dispatch(&mut studio, "select_all");
        assert_eq!(studio.authoring.nodes.workflows.key_selection.len(), 2);
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 3);
        assert_eq!(studio.session.history().current, select_all_history);
        assert_eq!(studio.session.snapshot().document, before_select_all);
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .map(|seek| (seek.key_time, seek.frame)),
            seek_before_select_all
        );
        dispatch(&mut studio, "copy");
        assert_eq!(studio.session.history().current, history_before_copy);
        assert_eq!(studio.session.snapshot().document, document_before_copy);
        assert!(studio.authoring.nodes.workflows.key_seek.is_none());
        assert!(studio.authoring.nodes.workflows.key_lane_focus.is_some());
        let clipboard_before_refusal = studio
            .authoring
            .nodes
            .workflows
            .key_clipboard
            .as_ref()
            .unwrap()
            .keys
            .clone();
        let cut_revision = studio.session.history().current;
        studio.authoring.nodes.workflows.key_selection = vec![Time::new(3, 12).unwrap()];
        dispatch(&mut studio, "cut");
        assert_eq!(studio.session.history().current, cut_revision);
        assert_eq!(studio.session.snapshot().document, document_before_copy);
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_clipboard
                .as_ref()
                .unwrap()
                .keys,
            clipboard_before_refusal,
            "a stale partial selection must not replace the internal clipboard"
        );
        studio.authoring.nodes.workflows.key_selection =
            vec![Time::new(0, 1).unwrap(), Time::new(6, 12).unwrap()];
        let cut_history = studio.session.history().current;
        dispatch(&mut studio, "cut");
        assert_eq!(studio.session.history().current, cut_history + 1);
        assert!(studio.authoring.nodes.workflows.key_selection.is_empty());
        assert!(studio.authoring.nodes.workflows.key_seek.is_none());
        let cut_focus = studio
            .authoring
            .nodes
            .workflows
            .key_lane_focus
            .as_ref()
            .expect("Cut keeps the destination lane focused");
        assert_eq!(cut_focus.revision, studio.session.snapshot().revision);
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_clipboard
                .as_ref()
                .unwrap()
                .keys
                .len(),
            2
        );
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_clipboard
                .as_ref()
                .unwrap()
                .property,
            "amount"
        );
        let eligibility_snapshot = studio.session.snapshot();
        assert!(!studio.workflow_effect_key_cut_enabled(
            eligibility_snapshot.session_id,
            eligibility_snapshot.revision
        ));
        let before_empty_select_all = studio.session.snapshot().document;
        let empty_select_all_history = studio.session.history().current;
        dispatch(&mut studio, "select_all");
        assert!(studio.authoring.nodes.workflows.key_selection.is_empty());
        assert_eq!(studio.session.snapshot().document, before_empty_select_all);
        assert_eq!(studio.session.history().current, empty_select_all_history);
        assert!(studio.authoring.nodes.workflows.key_lane_focus.is_some());
        let cut_effect = wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .clone();
        assert!(!cut_effect.animation.contains_key("amount"));
        assert_eq!(cut_effect.amount, 0.5);
        studio.session.undo(studio.session.revision()).unwrap();
        studio.authoring.nodes.workflows.key_selection = vec![Time::new(0, 1).unwrap()];
        assert!(
            !studio.workflow_effect_key_cut_enabled(
                studio.session.session_id(),
                studio.session.revision()
            ),
            "native Cut eligibility rejects a lane focus from an older revision"
        );
        assert!(wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation
            .contains_key("amount"));
        studio.session.redo(studio.session.revision()).unwrap();
        assert!(!wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation
            .contains_key("amount"));
        studio.session.undo(studio.session.revision()).unwrap();
        let restored_cut_output = run(&mut studio, vec![]);
        let restored_cut_markers = row_symbols(&restored_cut_output, "Blend With Original", "◆");
        click(&mut studio, restored_cut_markers[0]);
        let reselected_cut_output = run(&mut studio, vec![]);
        shift_click(
            &mut studio,
            *row_symbols(&reselected_cut_output, "Blend With Original", "◆")
                .last()
                .unwrap(),
        );
        let raw_cut_history = studio.session.history().current;
        assert!(shortcut(&mut studio, egui::Key::X));
        assert_eq!(studio.session.history().current, raw_cut_history + 1);
        assert!(!wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation
            .contains_key("amount"));
        studio.session.undo(studio.session.revision()).unwrap();
        let raw_cut_undo_output = run(&mut studio, vec![]);
        click(
            &mut studio,
            row_symbols(&raw_cut_undo_output, "Blend With Original", "◆")[0],
        );
        let raw_cut_reselected = run(&mut studio, vec![]);
        shift_click(
            &mut studio,
            *row_symbols(&raw_cut_reselected, "Blend With Original", "◆")
                .last()
                .unwrap(),
        );
        studio.authoring.nodes.workflows.preview_frame = 3;
        let history_before_group_delete = studio.session.history().current;
        dispatch(&mut studio, "delete");
        assert_eq!(
            studio.session.history().current,
            history_before_group_delete + 1
        );
        let after_group_delete = wf::read(&studio.session.snapshot().document).unwrap();
        let deleted_track = &after_group_delete.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation;
        assert!(!deleted_track.contains_key("amount"));
        assert_eq!(
            after_group_delete.workflows[0]
                .nodes
                .iter()
                .find(|node| node.id == effect_id)
                .unwrap()
                .effect
                .as_ref()
                .unwrap()
                .amount,
            0.5,
            "deleting the whole track samples its base at the current preview time"
        );
        studio.session.undo(studio.session.revision()).unwrap();
        let after_delete_undo = run(&mut studio, vec![]);
        let restored_markers = row_symbols(&after_delete_undo, "Blend With Original", "◆");
        click(
            &mut studio,
            egui::pos2(
                (restored_markers[0].x + restored_markers[1].x) * 0.5,
                restored_markers[0].y,
            ),
        );
        assert!(studio.authoring.nodes.workflows.key_selection.is_empty());
        let before_empty_delete = studio.session.snapshot().document;
        let history_before_empty_delete = studio.session.history().current;
        dispatch(&mut studio, "delete");
        assert_eq!(studio.session.snapshot().document, before_empty_delete);
        assert_eq!(
            studio.session.history().current,
            history_before_empty_delete
        );
        let before_empty_cut = studio.session.snapshot().document;
        let history_before_empty_cut = studio.session.history().current;
        assert!(shortcut(&mut studio, egui::Key::X));
        assert_eq!(studio.session.snapshot().document, before_empty_cut);
        assert_eq!(studio.session.history().current, history_before_empty_cut);
        dispatch(&mut studio, "cut");
        assert_eq!(studio.session.snapshot().document, before_empty_cut);
        dispatch(&mut studio, "copy");
        let history_before_paste = studio.session.history().current;
        dispatch(&mut studio, "paste");
        assert_eq!(studio.session.history().current, history_before_paste + 1);
        assert_eq!(studio.authoring.nodes.workflows.key_selection.len(), 2);
        let paste_time = Time::new(3, workflow.fps as i64).unwrap();
        let second_paste_time = Time::new(9, workflow.fps as i64).unwrap();
        let pasted_effect = wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .clone();
        assert_eq!(
            pasted_effect.animation["amount"]
                .keys
                .iter()
                .find(|key| key.time == paste_time)
                .unwrap()
                .value,
            serde_json::json!(0.2)
        );
        assert_eq!(
            pasted_effect.animation["amount"]
                .keys
                .iter()
                .find(|key| key.time == second_paste_time)
                .unwrap()
                .value,
            serde_json::json!(0.8)
        );
        let reopened = aetherflow_headless::document::Document::parse(
            &studio.session.snapshot().document.serialize().unwrap(),
        )
        .unwrap();
        assert!(wf::read(&reopened).unwrap().workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time == paste_time && key.value == serde_json::json!(0.2)));
        assert!(wf::read(&reopened).unwrap().workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time == second_paste_time && key.value == serde_json::json!(0.8)));
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .unwrap()
                .key_time,
            paste_time
        );
        studio.authoring.nodes.workflows.preview_frame = 6;
        let _ = run(&mut studio, vec![]);
        let before_collision = studio.session.snapshot().document;
        let collision_history = studio.session.history().current;
        dispatch(&mut studio, "paste");
        assert_eq!(studio.session.snapshot().document, before_collision);
        assert_eq!(studio.session.history().current, collision_history);
        assert!(studio.status.contains("already exists"));
        studio.session.undo(studio.session.revision()).unwrap();
        assert!(!wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time == paste_time));
        assert!(!wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time == second_paste_time));
        studio.session.redo(studio.session.revision()).unwrap();
        assert!(wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes[1]
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time == paste_time));
        studio.session.undo(studio.session.revision()).unwrap();
        initial_output = run(&mut studio, vec![]);
        click(&mut studio, row_symbols(&initial_output, "R", "◆")[0]);
        let rgb_history = studio.session.history().current;
        assert!(shortcut(&mut studio, egui::Key::C));
        assert_eq!(studio.session.history().current, rgb_history);
        studio.authoring.nodes.workflows.preview_frame = 3;
        let _ = run(&mut studio, vec![]);
        assert!(shortcut(&mut studio, egui::Key::C));
        assert!(shortcut(&mut studio, egui::Key::V));
        let rgb_effect = wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .clone();
        assert_eq!(
            rgb_effect.animation["redA"]
                .keys
                .iter()
                .find(|key| key.time == paste_time)
                .unwrap()
                .value,
            serde_json::json!(0.0)
        );
        assert_eq!(studio.session.history().current, rgb_history + 1);
        studio.session.undo(studio.session.revision()).unwrap();
        studio.session.redo(studio.session.revision()).unwrap();
        studio.session.undo(studio.session.revision()).unwrap();
        studio.authoring.nodes.workflows.preview_frame = 3;
        let _ = run(&mut studio, vec![]);
        let before_narrow_draw = studio.session.snapshot().document;
        let history_before_narrow_draw = studio.session.history().current;
        studio.authoring.nodes.workflows.inspector_width = 220.;
        let narrow_output = run(&mut studio, vec![]);
        let inspector_clip = narrow_output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Blend With Original" => {
                    Some(shape.clip_rect)
                }
                _ => None,
            })
            .expect("Amount control is clipped to the workflow Inspector");
        let narrow_markers: Vec<_> = narrow_output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == "◆" && shape.clip_rect == inspector_clip =>
                {
                    Some((text.pos + text.galley.size() * 0.5, text.galley.size()))
                }
                _ => None,
            })
            .collect();
        let narrow_controls: Vec<_> = narrow_output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if ["Blend With Original", "R", "G", "B", "‹", "›"]
                        .contains(&text.galley.text())
                        && shape.clip_rect == inspector_clip =>
                {
                    Some((text.galley.text().to_string(), text.pos, text.galley.size()))
                }
                _ => None,
            })
            .collect();
        assert!(
            narrow_markers.len() >= 8,
            "narrow inspector keeps Amount and RGB key lanes visible"
        );
        for (center, size) in narrow_markers {
            assert!(
                center.x - size.x * 0.5 >= inspector_clip.left()
                    && center.x + size.x * 0.5 <= inspector_clip.right(),
                "narrow workflow key marker escaped inspector bounds: {center:?} {size:?}"
            );
        }
        for (label, pos, size) in narrow_controls {
            assert!(
                pos.x >= inspector_clip.left() && pos.x + size.x <= inspector_clip.right(),
                "narrow workflow control {label:?} escaped inspector bounds: {pos:?} {size:?}"
            );
        }
        assert_eq!(studio.session.snapshot().document, before_narrow_draw);
        assert_eq!(studio.session.history().current, history_before_narrow_draw);
        studio.authoring.nodes.workflows.inspector_width = 400.;
        initial_output = run(&mut studio, vec![]);
        assert_ne!(
            Time::new(3, workflow.fps as i64).unwrap(),
            aetherflow_headless::evaluate::frame_time(
                studio.session.snapshot().document.composition(),
                3,
            )
            .unwrap(),
            "workflow frame clock must differ from the active timeline clock in this fixture"
        );
        let before_seek = studio.session.snapshot().document;
        let history_before_seek = studio.session.history().current;
        let amount_markers = row_symbols(&initial_output, "Blend With Original", "◆");
        assert_eq!(amount_markers.len(), 2, "amount keys have a visible lane");
        click(&mut studio, amount_markers[1]);
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 6);
        assert_eq!(studio.session.history().current, history_before_seek);
        assert_eq!(studio.session.snapshot().document, before_seek);

        let after_amount_seek = run(&mut studio, vec![]);
        let previous_button = row_symbols(&after_amount_seek, "Blend With Original", "‹")[0];
        click(&mut studio, previous_button);
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 0);
        let after_previous = run(&mut studio, vec![]);
        let next_button = row_symbols(&after_previous, "Blend With Original", "›")[0];
        click(&mut studio, next_button);
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 6);

        let after_amount_navigation = run(&mut studio, vec![]);
        let red_markers = row_symbols(&after_amount_navigation, "R", "◆");
        assert!(
            red_markers.len() >= 2,
            "RGB channels have visible key lanes"
        );
        click(&mut studio, *red_markers.last().unwrap());
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 6);
        assert_eq!(studio.session.history().current, history_before_seek);
        assert_eq!(studio.session.snapshot().document, before_seek);
        studio.authoring.nodes.workflows.selected = Some(untouched_id.clone());
        let _ = run(&mut studio, vec![]);
        assert!(studio.authoring.nodes.workflows.key_seek.is_none());
        studio.authoring.nodes.workflows.selected = Some(effect_id.clone());
        let _ = run(&mut studio, vec![]);
        studio.authoring.nodes.workflows.preview_frame = 3;
        initial_output = run(&mut studio, vec![]);

        let key_time = Time::new(3, workflow.fps as i64).unwrap();
        assert_ne!(workflow.fps as i64, timeline_fps.num / timeline_fps.den);
        let history_before_add = studio.session.history().current;

        click(
            &mut studio,
            key_button_position(&ctx, &initial_output, "Blend With Original"),
        );
        assert_eq!(
            studio.session.history().current,
            history_before_add + 1,
            "one key-toggle gesture should be a single undoable edit"
        );
        let after_add = studio.session.snapshot().document;
        let stored_book = wf::read(&after_add).unwrap();
        let stored_workflow = stored_book
            .workflows
            .iter()
            .find(|candidate| candidate.id == workflow.id)
            .unwrap();
        let stored_effect = stored_workflow
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap();
        let middle_key = stored_effect.animation["amount"]
            .keys
            .iter()
            .find(|key| key.time == key_time)
            .unwrap();
        assert_eq!(middle_key.value, serde_json::json!(0.5));
        assert_eq!(
            stored_workflow
                .nodes
                .iter()
                .find(|node| node.id == untouched_id)
                .unwrap()
                .effect
                .as_ref()
                .unwrap()
                .amount,
            0.37
        );
        let reopened =
            aetherflow_headless::document::Document::parse(&after_add.serialize().unwrap())
                .unwrap();
        let reopened_book = wf::read(&reopened).unwrap();
        let (rebuilt, rebuilt_composition_id) = wf::build(
            &reopened,
            reopened_book
                .workflows
                .iter()
                .find(|candidate| candidate.id == workflow.id)
                .unwrap(),
            &output_id,
        )
        .unwrap();
        let rebuilt_graph =
            aetherflow_headless::node_graph::get_for_composition(&rebuilt, &rebuilt_composition_id)
                .unwrap();
        assert_eq!(
            rebuilt_graph
                .nodes
                .iter()
                .find(|node| node.id == effect_id)
                .unwrap()
                .effect
                .as_ref()
                .unwrap()
                .animation["amount"]
                .keys
                .iter()
                .find(|key| key.time == key_time)
                .unwrap()
                .value,
            serde_json::json!(0.5)
        );

        let added_revision = studio.session.revision();
        studio.session.undo(added_revision).unwrap();
        let after_undo_add = studio.session.snapshot().document;
        assert!(!wf::read(&after_undo_add).unwrap().workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time == key_time));

        let history_before_color_add = studio.session.history().current;
        for (label, property, expected) in [
            ("R", "redA", 0.5),
            ("G", "greenA", 0.5),
            ("B", "blueA", 0.5),
        ] {
            let color_output = run(&mut studio, vec![]);
            click(&mut studio, key_button_position(&ctx, &color_output, label));
            let color_effect = wf::read(&studio.session.snapshot().document)
                .unwrap()
                .workflows[0]
                .nodes
                .iter()
                .find(|node| node.id == effect_id)
                .unwrap()
                .effect
                .as_ref()
                .unwrap()
                .clone();
            assert_eq!(
                color_effect.animation[property]
                    .keys
                    .iter()
                    .find(|key| key.time == key_time)
                    .unwrap()
                    .value,
                serde_json::json!(expected),
                "the sampled Start color should be keyed at the workflow frame"
            );
        }
        assert_eq!(
            studio.session.history().current,
            history_before_color_add + 3,
            "each RGB channel key toggle is a normal undoable workflow edit"
        );
        for _ in 0..3 {
            studio.session.undo(studio.session.revision()).unwrap();
        }
        let after_undo_color = studio.session.snapshot().document;
        let undone_color_book = wf::read(&after_undo_color).unwrap();
        let undone_color_effect = undone_color_book.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap();
        assert!(["redA", "greenA", "blueA"].iter().all(|property| {
            !undone_color_effect.animation[*property]
                .keys
                .iter()
                .any(|key| key.time == key_time)
        }));

        let history_before_amount_add = studio.session.history().current;
        let empty_output = run(&mut studio, vec![]);
        let empty_button = key_button_position(&ctx, &empty_output, "Blend With Original");
        click(&mut studio, empty_button);
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 3);
        assert_eq!(
            studio.session.history().current,
            history_before_amount_add + 1
        );
        let filled_output = run(&mut studio, vec![]);
        let filled_button = key_button_position(&ctx, &filled_output, "Blend With Original");
        click(&mut studio, filled_button);
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 3);
        assert_eq!(
            studio.session.history().current,
            history_before_amount_add + 2
        );
        let after_remove = studio.session.snapshot().document;
        assert!(!wf::read(&after_remove).unwrap().workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time == key_time));
        studio.session.undo(studio.session.revision()).unwrap();
        assert!(wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time == key_time));
        studio.session.undo(studio.session.revision()).unwrap();
        assert!(!wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time == key_time));

        let focused_key_time = Time::new(6, 12).unwrap();
        let focused_snapshot = studio.session.snapshot();
        let focused_target = WorkflowKeyFocus {
            session_id: focused_snapshot.session_id,
            revision: focused_snapshot.revision,
            workflow_id: workflow.id.clone(),
            node_id: effect_id.clone(),
            property: "amount".into(),
        };
        {
            let state = &mut studio.authoring.nodes.workflows;
            state.key_lane_focus = Some(focused_target.clone());
            state.key_selection = vec![focused_key_time];
            state.key_seek = Some(WorkflowKeySeek {
                session_id: focused_snapshot.session_id,
                revision: focused_snapshot.revision,
                workflow_id: workflow.id.clone(),
                node_id: effect_id.clone(),
                property: "amount".into(),
                key_time: focused_key_time,
                frame: 6,
            });
        }
        let text_id = egui::Id::new("workflow-key-shortcut-text-focus");
        ctx.memory_mut(|memory| memory.request_focus(text_id));
        let mut text = "7".to_owned();
        let mut text_shortcut_consumed = true;
        let clipboard_before_text = studio
            .authoring
            .nodes
            .workflows
            .key_clipboard
            .as_ref()
            .and_then(|clipboard| clipboard.keys.first())
            .map(|key| key.value.clone());
        let text_before = studio.session.snapshot().document;
        let mut text_output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Delete,
                    physical_key: Some(egui::Key::Delete),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                ui.add(egui::TextEdit::singleline(&mut text).id(text_id));
                text_shortcut_consumed = studio.workflow_effect_key_shortcut(ui.ctx());
                studio.dispatch("copy", ui.ctx());
                studio.dispatch("delete", ui.ctx());
            },
        );
        text_output.textures_delta.clear();
        assert!(!text_shortcut_consumed, "text focus owns Delete");
        assert_eq!(text, "7");
        assert_eq!(studio.session.snapshot().document, text_before);
        assert!(studio.authoring.nodes.workflows.key_seek.is_none());
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_clipboard
                .as_ref()
                .and_then(|clipboard| clipboard.keys.first())
                .map(|key| key.value.clone()),
            clipboard_before_text
        );
        let text_selection_before_select_all =
            studio.authoring.nodes.workflows.key_selection.clone();
        let layer_selection_before_select_all = studio.ux.selected.clone();
        let text_select_all_document = studio.session.snapshot().document;
        let text_select_all_history = studio.session.history().current;
        let mut native_text_select_all_queued = false;
        let mut select_all_text_output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                ..Default::default()
            },
            |ui| {
                studio.dispatch("select_all", ui.ctx());
                native_text_select_all_queued = ui.ctx().input(|input| {
                    input.events.iter().any(|event| {
                        matches!(event, egui::Event::Key {
                            key: egui::Key::A,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.command)
                    })
                });
                ui.add(egui::TextEdit::singleline(&mut text).id(text_id));
            },
        );
        select_all_text_output.textures_delta.clear();
        assert!(native_text_select_all_queued);
        assert_eq!(text, "7");
        assert_eq!(
            studio.authoring.nodes.workflows.key_selection,
            text_selection_before_select_all
        );
        assert_eq!(studio.ux.selected, layer_selection_before_select_all);
        assert_eq!(studio.session.snapshot().document, text_select_all_document);
        assert_eq!(studio.session.history().current, text_select_all_history);
        ctx.memory_mut(|memory| memory.surrender_focus(text_id));
        studio.ux.hover_panel = "Node Editor".into();
        assert!(!studio.workflow_effect_key_action(&ctx, "copy"));
        studio.dispatch("copy", &ctx);
        assert!(studio.authoring.nodes.workflow_clipboard.is_some());
        let ordinary_layers = studio
            .session
            .snapshot()
            .document
            .composition()
            .layer_order
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        studio.dispatch("select_all", &ctx);
        assert_eq!(studio.ux.selected, ordinary_layers);

        let modal_snapshot = studio.session.snapshot();
        studio.authoring.nodes.workflows.key_lane_focus = Some(WorkflowKeyFocus {
            session_id: modal_snapshot.session_id,
            revision: modal_snapshot.revision,
            workflow_id: workflow.id.clone(),
            node_id: effect_id.clone(),
            property: "amount".into(),
        });
        studio.authoring.nodes.workflows.key_selection =
            vec![Time::new(0, 1).unwrap(), Time::new(6, 12).unwrap()];
        let modal_key_selection = studio.authoring.nodes.workflows.key_selection.clone();
        let modal_layer_selection = studio.ux.selected.clone();
        let modal_document = studio.session.snapshot().document;
        let modal_history = studio.session.history().current;
        studio.show_splash = true;
        let mut modal_select_all_queued = false;
        let mut modal_output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                ..Default::default()
            },
            |ui| {
                studio.dispatch("select_all", ui.ctx());
                modal_select_all_queued = ui.ctx().input(|input| {
                    input.events.iter().any(|event| {
                        matches!(event, egui::Event::Key {
                            key: egui::Key::A,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.command)
                    })
                });
            },
        );
        modal_output.textures_delta.clear();
        assert!(!modal_select_all_queued);
        assert_eq!(
            studio.authoring.nodes.workflows.key_selection,
            modal_key_selection
        );
        assert_eq!(studio.ux.selected, modal_layer_selection);
        assert_eq!(studio.session.snapshot().document, modal_document);
        assert_eq!(studio.session.history().current, modal_history);
        studio.show_splash = false;
        studio.authoring.nodes.workflows.key_selection.clear();
        studio.authoring.nodes.workflows.key_lane_focus = None;

        studio.authoring.nodes.workflows.preview_frame = 6;
        let delete_snapshot = studio.session.snapshot();
        studio.authoring.nodes.workflows.key_lane_focus = Some(WorkflowKeyFocus {
            session_id: delete_snapshot.session_id,
            revision: delete_snapshot.revision,
            workflow_id: workflow.id.clone(),
            node_id: effect_id.clone(),
            property: "amount".into(),
        });
        studio.authoring.nodes.workflows.key_selection = vec![focused_key_time];
        studio.authoring.nodes.workflows.key_seek = Some(WorkflowKeySeek {
            session_id: delete_snapshot.session_id,
            revision: delete_snapshot.revision,
            workflow_id: workflow.id.clone(),
            node_id: effect_id.clone(),
            property: "amount".into(),
            key_time: focused_key_time,
            frame: 6,
        });
        let delete_history = studio.session.history().current;
        dispatch(&mut studio, "delete");
        assert_eq!(studio.session.history().current, delete_history + 1);
        let after_menu_delete = wf::read(&studio.session.snapshot().document).unwrap();
        let deleted_effect_node = after_menu_delete.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap();
        assert!(
            !deleted_effect_node.effect.as_ref().unwrap().animation["amount"]
                .keys
                .iter()
                .any(|key| key.time == focused_key_time)
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert!(wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time == focused_key_time));
        studio.authoring.nodes.workflows.preview_frame = 3;

        let before_drag_history = studio.session.history().current;
        let lane_output = run(&mut studio, vec![]);
        let first_amount_markers = row_symbols(&lane_output, "Blend With Original", "◆");
        click(&mut studio, first_amount_markers[0]);
        let selected_first = run(&mut studio, vec![]);
        shift_click(
            &mut studio,
            *row_symbols(&selected_first, "Blend With Original", "◆")
                .last()
                .unwrap(),
        );
        assert_eq!(studio.authoring.nodes.workflows.key_selection.len(), 2);
        let amount_markers = row_symbols(&run(&mut studio, vec![]), "Blend With Original", "◆");
        assert_eq!(amount_markers.len(), 2);
        let drag_origin = amount_markers[1];
        let drag_target = egui::pos2(
            amount_markers[0].x + (amount_markers[1].x - amount_markers[0].x) * (8. / 6.),
            amount_markers[1].y,
        );
        run(
            &mut studio,
            vec![
                egui::Event::PointerMoved(drag_origin),
                egui::Event::PointerButton {
                    pos: drag_origin,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        run(&mut studio, vec![egui::Event::PointerMoved(drag_target)]);
        let mut group_preview = run(&mut studio, vec![]);
        let group_ghosts = group_preview
            .shapes
            .iter()
            .filter(|shape| matches!(&shape.shape, egui::Shape::Path(path) if path.closed && path.fill == Color32::from_rgb(238, 166, 82)))
            .count();
        assert_eq!(
            group_ghosts, 2,
            "both selected keys show their drag targets"
        );
        assert_eq!(studio.session.history().current, before_drag_history);
        group_preview.textures_delta.clear();
        run(
            &mut studio,
            vec![egui::Event::PointerButton {
                pos: drag_target,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let moved_time = Time::new(8, 12).unwrap();
        let moved_first_time = Time::new(2, 12).unwrap();
        let moved_document = studio.session.snapshot().document;
        let moved_book = wf::read(&moved_document).unwrap();
        let moved_effect = moved_book.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap();
        assert!(moved_effect.animation["amount"]
            .keys
            .iter()
            .any(|key| key.time.compare(moved_time).is_eq()));
        assert!(moved_effect.animation["amount"]
            .keys
            .iter()
            .any(|key| key.time.compare(moved_first_time).is_eq()));
        assert!(!moved_effect.animation["amount"]
            .keys
            .iter()
            .any(|key| key.time.compare(focused_key_time).is_eq()));
        assert!(!moved_effect.animation["amount"]
            .keys
            .iter()
            .any(|key| key.time.compare(Time::new(0, 1).unwrap()).is_eq()));
        assert_eq!(studio.session.history().current, before_drag_history + 1);
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 8);
        assert_eq!(studio.authoring.nodes.workflows.key_selection.len(), 2);
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .unwrap()
                .key_time,
            moved_time,
            "accepted drag retains exact-key focus at the new document revision"
        );

        let moved_markers = row_symbols(&run(&mut studio, vec![]), "Blend With Original", "◆");
        click(&mut studio, moved_markers[1]);
        let collision_output = run(&mut studio, vec![]);
        let collision_markers = row_symbols(&collision_output, "Blend With Original", "◆");
        assert_eq!(collision_markers.len(), 2);
        let collision_history = studio.session.history().current;
        let collision_frame = studio.authoring.nodes.workflows.preview_frame;
        run(
            &mut studio,
            vec![
                egui::Event::PointerMoved(collision_markers[1]),
                egui::Event::PointerButton {
                    pos: collision_markers[1],
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let zero_target = collision_markers[0];
        run(&mut studio, vec![egui::Event::PointerMoved(zero_target)]);
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_drag
                .as_ref()
                .map(|drag| drag.source_time),
            Some(moved_time)
        );
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_drag
                .as_ref()
                .map(|drag| drag.original_frame),
            Some(collision_frame)
        );
        run(
            &mut studio,
            vec![egui::Event::PointerButton {
                pos: zero_target,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(studio.session.history().current, collision_history);
        assert_eq!(
            studio.authoring.nodes.workflows.preview_frame,
            collision_frame
        );
        assert!(wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time.compare(moved_time).is_eq()));
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .unwrap()
                .key_time,
            moved_time
        );

        let cancel_output = run(&mut studio, vec![]);
        let cancel_markers = row_symbols(&cancel_output, "Blend With Original", "◆");
        let cancel_origin = cancel_markers[1];
        let cancel_target = egui::pos2(
            cancel_markers[0].x + (cancel_markers[1].x - cancel_markers[0].x) * (8. / 6.),
            cancel_origin.y,
        );
        let cancel_history = studio.session.history().current;
        let prior_seek = studio.authoring.nodes.workflows.key_seek.clone();
        run(
            &mut studio,
            vec![
                egui::Event::PointerMoved(cancel_origin),
                egui::Event::PointerButton {
                    pos: cancel_origin,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        run(&mut studio, vec![egui::Event::PointerMoved(cancel_target)]);
        assert_eq!(
            studio.authoring.nodes.workflows.preview_frame, 10,
            "drag preview follows its snapped workflow frame"
        );
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_drag
                .as_ref()
                .map(|drag| drag.source_time),
            Some(moved_time)
        );
        let drag_preview_document = studio.session.snapshot().document;
        let drag_preview_history = studio.session.history().current;
        let mut preview_output = run(&mut studio, vec![]);
        let ghost_color = Color32::from_rgb(238, 166, 82);
        let ghost = preview_output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Path(path) if path.closed && path.fill == ghost_color => {
                    Some((shape, path))
                }
                _ => None,
            })
            .expect("active drag paints a snapped ghost key");
        assert!(ghost
            .1
            .points
            .iter()
            .all(|point| ghost.0.clip_rect.contains(*point)));
        assert_eq!(studio.session.snapshot().document, drag_preview_document);
        assert_eq!(studio.session.history().current, drag_preview_history);
        preview_output.textures_delta.clear();
        let mut escape_consumed = false;
        let mut escape_output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: Some(egui::Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                escape_consumed = studio.workflow_effect_key_shortcut(ui.ctx());
                studio.node_editor(ui);
            },
        );
        escape_output.textures_delta.clear();
        assert!(escape_consumed, "Escape cancels an active key drag");
        assert_eq!(studio.session.history().current, cancel_history);
        assert_eq!(
            studio.authoring.nodes.workflows.preview_frame,
            collision_frame
        );
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .unwrap()
                .key_time,
            moved_time
        );
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .unwrap()
                .frame,
            prior_seek.as_ref().unwrap().frame
        );
        assert!(wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time.compare(moved_time).is_eq()));

        let before_blank_click = run(&mut studio, vec![]);
        let before_blank_markers = row_symbols(&before_blank_click, "Blend With Original", "◆");
        let blank_lane = egui::pos2(
            (before_blank_markers[0].x + before_blank_markers[1].x) * 0.5,
            before_blank_markers[0].y,
        );
        click(&mut studio, blank_lane);
        assert!(studio.authoring.nodes.workflows.key_seek.is_none());
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_lane_focus
                .as_ref()
                .map(|focus| focus.property.as_str()),
            Some("amount")
        );
        let after_blank_click = run(&mut studio, vec![]);
        let selected_key = row_symbols(&after_blank_click, "Blend With Original", "◆")[1];
        click(&mut studio, selected_key);
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .unwrap()
                .key_time,
            moved_time,
            "clicking a marker explicitly restores the exact key selection"
        );

        let inspector_width = studio.authoring.nodes.workflows.inspector_width;
        studio.authoring.nodes.workflows.inspector_width = 220.;
        let first_key_time = Time::new(2, 12).unwrap();
        let first_marker_output = run(&mut studio, vec![]);
        let first_marker = lane_symbols(
            &first_marker_output,
            studio.authoring.nodes.workflows.key_lane_rect.unwrap(),
            "◆",
        )[0];
        click(&mut studio, first_marker);
        let range_before = run(&mut studio, vec![]);
        let range_markers = lane_symbols(
            &range_before,
            studio.authoring.nodes.workflows.key_lane_rect.unwrap(),
            "◆",
        );
        let range_start = egui::pos2(
            (range_markers[0].x + range_markers[1].x) * 0.5,
            range_markers[0].y + 7.,
        );
        let range_end = egui::pos2(range_markers[1].x + 12., range_markers[1].y - 7.);
        let range_frame = studio.authoring.nodes.workflows.preview_frame;
        let range_selection = studio.authoring.nodes.workflows.key_selection.clone();
        let range_document = studio.session.snapshot().document;
        let range_history = studio.session.history().current;
        run(
            &mut studio,
            vec![
                egui::Event::ModifiersChanged(egui::Modifiers {
                    shift: true,
                    ..egui::Modifiers::NONE
                }),
                egui::Event::PointerMoved(range_start),
                egui::Event::PointerButton {
                    pos: range_start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers {
                        shift: true,
                        ..egui::Modifiers::NONE
                    },
                },
            ],
        );
        let mut range_preview = run(&mut studio, vec![egui::Event::PointerMoved(range_end)]);
        assert!(studio.authoring.nodes.workflows.key_range_drag.is_some());
        assert_eq!(
            studio.authoring.nodes.workflows.key_selection, range_selection,
            "marquee selection remains provisional until release"
        );
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, range_frame);
        assert_eq!(studio.session.snapshot().document, range_document);
        assert_eq!(studio.session.history().current, range_history);
        let range_band_color = Color32::from_rgba_unmultiplied(74, 132, 196, 55);
        let band = range_preview
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == range_band_color => {
                    Some((rect.rect, shape.clip_rect))
                }
                _ => None,
            })
            .expect("active range paints a visible selection band");
        assert!(band.0.left() >= band.1.left() && band.0.right() <= band.1.right());
        assert!(band.0.top() >= band.1.top() && band.0.bottom() <= band.1.bottom());
        range_preview.textures_delta.clear();
        run(
            &mut studio,
            vec![
                egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                egui::Event::PointerMoved(range_end),
                egui::Event::PointerButton {
                    pos: range_end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert_eq!(
            studio.authoring.nodes.workflows.key_selection,
            vec![first_key_time, moved_time],
            "Shift-drag adds exact selected property keys in time order"
        );
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, range_frame);
        assert!(studio.authoring.nodes.workflows.key_seek.is_none());
        assert_eq!(studio.session.snapshot().document, range_document);
        assert_eq!(studio.session.history().current, range_history);

        let escape_before = run(&mut studio, vec![]);
        let escape_markers = lane_symbols(
            &escape_before,
            studio.authoring.nodes.workflows.key_lane_rect.unwrap(),
            "◆",
        );
        let escape_start = egui::pos2(
            (escape_markers[0].x + escape_markers[1].x) * 0.5,
            escape_markers[0].y - 7.,
        );
        let escape_end = egui::pos2(escape_markers[0].x + 4., escape_markers[0].y + 7.);
        run(
            &mut studio,
            vec![
                egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                egui::Event::PointerMoved(escape_start),
                egui::Event::PointerButton {
                    pos: escape_start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        run(&mut studio, vec![egui::Event::PointerMoved(escape_end)]);
        let selection_before_escape = studio.authoring.nodes.workflows.key_selection.clone();
        let focus_before_escape = studio.authoring.nodes.workflows.key_lane_focus.clone();
        let seek_before_escape = studio.authoring.nodes.workflows.key_seek.clone();
        let preview_before_escape = studio.authoring.nodes.workflows.preview_frame;
        assert!(studio.authoring.nodes.workflows.key_range_drag.is_some());
        let mut range_escape_consumed = false;
        let mut range_escape_output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: Some(egui::Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                range_escape_consumed = studio.workflow_effect_key_shortcut(ui.ctx());
                studio.node_editor(ui);
            },
        );
        range_escape_output.textures_delta.clear();
        assert!(range_escape_consumed);
        assert!(studio.authoring.nodes.workflows.key_range_drag.is_none());
        assert_eq!(
            studio.authoring.nodes.workflows.key_selection,
            selection_before_escape
        );
        assert_eq!(
            studio.authoring.nodes.workflows.key_lane_focus,
            focus_before_escape
        );
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .map(|seek| (&seek.property, seek.key_time, seek.frame)),
            seek_before_escape
                .as_ref()
                .map(|seek| (&seek.property, seek.key_time, seek.frame))
        );
        assert_eq!(
            studio.authoring.nodes.workflows.preview_frame,
            preview_before_escape
        );
        assert_eq!(studio.session.snapshot().document, range_document);
        assert_eq!(studio.session.history().current, range_history);

        studio.authoring.nodes.workflows.inspector_width = inspector_width;
        let restore_marker_output = run(&mut studio, vec![]);
        let restore_marker = row_symbols(&restore_marker_output, "Blend With Original", "◆")[1];
        click(&mut studio, restore_marker);

        run(
            &mut studio,
            vec![egui::Event::PointerMoved(egui::pos2(10., 10.))],
        );
        assert_eq!(
            studio.authoring.nodes.workflows.key_lane_focus,
            Some(WorkflowKeyFocus {
                revision: studio.session.revision(),
                ..focused_target
            }),
            "hovering away does not clear explicit lane focus"
        );
        let mut delete_consumed = false;
        let mut delete_output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Delete,
                    physical_key: Some(egui::Key::Delete),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                delete_consumed = studio.workflow_effect_key_shortcut(ui.ctx());
                studio.node_editor(ui);
            },
        );
        delete_output.textures_delta.clear();
        assert!(delete_consumed);
        let after_delete = wf::read(&studio.session.snapshot().document).unwrap();
        let after_delete_workflow = after_delete
            .workflows
            .iter()
            .find(|candidate| candidate.id == workflow.id)
            .unwrap();
        assert!(
            after_delete_workflow
                .nodes
                .iter()
                .any(|node| node.id == effect_id),
            "Delete must not remove the effect node"
        );
        assert!(!after_delete_workflow
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time.compare(moved_time).is_eq()));
        let mut repeat_consumed = false;
        let mut repeat_output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Delete,
                    physical_key: Some(egui::Key::Delete),
                    pressed: true,
                    repeat: true,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                repeat_consumed = studio.workflow_effect_key_shortcut(ui.ctx());
                studio.node_editor(ui);
            },
        );
        repeat_output.textures_delta.clear();
        assert!(
            repeat_consumed,
            "held Delete remains consumed after removing the key"
        );
        assert!(wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .any(|node| node.id == effect_id));
        let after_drag_delete_revision = studio.session.revision();
        studio.session.undo(after_drag_delete_revision).unwrap();
        assert!(wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time.compare(moved_time).is_eq()));
        studio.session.undo(studio.session.revision()).unwrap();
        assert!(wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .keys
            .iter()
            .any(|key| key.time.compare(focused_key_time).is_eq()));
    }

    #[test]
    fn workflow_effect_key_value_edits_exact_off_grid_keys() {
        use aetherflow_headless::document::{Key, TemporalTangents, Time, Track};

        // This test deliberately uses the CPU reference renderer for exact
        // authored keyframe/pixel assertions. Protect it from concurrent tests
        // that temporarily enable strict GPU effect packages.
        let _cpu_reference_effects = crate::isolate_external_effects_for_cpu_reference_tests();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut document = studio.session.snapshot().document;
        editor::feature(&mut document, "image-effects.v1");
        editor::feature(&mut document, "color-effects.v1");

        let mut workflow = wf::new_workflow("key-value", "Key value");
        workflow.width = 16;
        workflow.height = 16;
        workflow.fps = 12;
        workflow.frames = 12;
        let mut source = wf::new_node(&workflow, "composition");
        wf::bind(&document, &mut source, &document.composition().id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);

        let key_time = Time::new(7, 100).unwrap();
        let neighbor_time = Time::new(1, 2).unwrap();
        let mut effect_node = wf::new_node(&workflow, "effect:gradient");
        effect_node.inputs = vec![None];
        let effect_id = effect_node.id.clone();
        let effect = effect_node.effect.as_mut().unwrap();
        effect.amount = 0.22;
        for (property, start, end) in [
            ("amount", 0.31, 0.82),
            ("redA", 0.12, 0.9),
            ("greenA", 0.24, 0.8),
            ("blueA", 0.36, 0.7),
        ] {
            effect.animation.insert(
                property.into(),
                Track {
                    property: property.into(),
                    interpolation: "weighted".into(),
                    keys: vec![
                        Key {
                            time: key_time,
                            value: serde_json::json!(start),
                            tangents: Some(TemporalTangents::default()),
                        },
                        Key {
                            time: neighbor_time,
                            value: serde_json::json!(end),
                            tangents: Some(TemporalTangents::default()),
                        },
                    ],
                },
            );
        }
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
            &mut document,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        let stored_before_ui = wf::read(&document).unwrap();
        let stored_effect = stored_before_ui.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap();
        for property in ["amount", "redA", "greenA", "blueA"] {
            assert_eq!(stored_effect.animation[property].keys.len(), 2);
        }
        let image_before = render::rgba8(
            &wf::evaluate_image_branch(&document, &workflow, &effect_id, "Image", key_time)
                .unwrap(),
        );
        let composition_fps = document.composition().fps;
        assert_ne!(
            composition_fps.num / composition_fps.den,
            workflow.fps as i64
        );
        studio.replace_project(document);
        studio.authoring.nodes.workflows.session = studio.session.session_id();
        studio.authoring.nodes.workflows.context = workflow.id.clone();
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.selected = Some(effect_id.clone());
        studio.authoring.nodes.workflows.preview_frame = 3;

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let run = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    studio.app_shortcuts(ui.ctx());
                    studio.node_editor(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        let click = |studio: &mut Studio, position: egui::Pos2| {
            run(
                studio,
                vec![
                    egui::Event::PointerMoved(position),
                    egui::Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        };
        let click_key_marker = |studio: &mut Studio, property: &str, time: Time| {
            run(studio, vec![]);
            let marker = studio
                .authoring
                .nodes
                .workflows
                .key_marker_positions
                .iter()
                .find(|(candidate, candidate_time, _)| {
                    candidate == property && candidate_time.compare(time).is_eq()
                })
                .map(|(_, _, center)| *center)
                .unwrap_or_else(|| panic!("missing painted {property} marker at {time:?}"));
            click(studio, marker);
            run(studio, vec![]);
            assert!(
                studio
                    .authoring
                    .nodes
                    .workflows
                    .key_lane_focus
                    .as_ref()
                    .is_some_and(|focus| focus.property == property),
                "marker for {property} at {time:?} focused {:?}",
                studio.authoring.nodes.workflows.key_lane_focus
            );
            assert!(studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .is_some_and(|seek| seek.key_time.compare(time).is_eq()));
        };

        click_key_marker(&mut studio, "amount", key_time);
        let output = run(&mut studio, vec![]);
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .unwrap()
                .key_time,
            key_time
        );
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .unwrap()
                .frame,
            1
        );
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 1);
        let selected_amount_value_rect = studio.authoring.nodes.workflows.key_value_rect.unwrap();
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Key value" => {
                (text.pos.y - selected_amount_value_rect.center().y).abs() < 10.
            }
            _ => false,
        }));
        let amount_track_before = wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"]
            .clone();
        let amount_history = studio.session.history().current;
        let preview_before_amount = studio.authoring.nodes.workflows.preview_frame;
        let number_rect = studio.authoring.nodes.workflows.key_value_rect.unwrap();
        let origin = number_rect.center();
        run(
            &mut studio,
            vec![
                egui::Event::PointerMoved(origin),
                egui::Event::PointerButton {
                    pos: origin,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(origin + egui::vec2(20., 0.))],
        );
        run(
            &mut studio,
            vec![egui::Event::PointerButton {
                pos: origin + egui::vec2(20., 0.),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(studio.session.history().current, amount_history + 1);
        assert_eq!(
            studio.authoring.nodes.workflows.preview_frame,
            preview_before_amount
        );
        let after_amount = wf::read(&studio.session.snapshot().document).unwrap();
        let amount_effect = after_amount.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap();
        let amount_track = &amount_effect.animation["amount"];
        assert!(
            (amount_track.keys[0].value.as_f64().unwrap() - 0.51).abs() < 1e-9,
            "drag edits the selected off-grid key value"
        );
        assert_eq!(amount_track.keys[0].time, key_time);
        assert_eq!(
            amount_track.keys[0].tangents,
            amount_track_before.keys[0].tangents
        );
        assert_eq!(amount_track.keys[1], amount_track_before.keys[1]);
        assert_eq!(
            amount_track.interpolation,
            amount_track_before.interpolation
        );
        assert_eq!(amount_effect.amount, 0.22, "base amount remains unchanged");

        // A valid text value is accepted when the user clicks another
        // ordinary effect property in this same Inspector.
        click_key_marker(&mut studio, "amount", key_time);
        let amount_value_rect = studio.authoring.nodes.workflows.key_value_rect.unwrap();
        click(&mut studio, amount_value_rect.center());
        run(&mut studio, vec![egui::Event::Text("0.62".into())]);
        let blur_history = studio.session.history().current;
        click_key_marker(&mut studio, "redA", key_time);
        assert_eq!(studio.session.history().current, blur_history + 1);
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_lane_focus
                .as_ref()
                .unwrap()
                .property,
            "redA",
            "the next property lane receives the click"
        );
        assert!(studio.authoring.nodes.workflows.key_value_draft.is_none());
        let blurred_amount = wf::read(&studio.session.snapshot().document).unwrap();
        let blurred_amount = &blurred_amount.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
            .animation["amount"];
        assert_eq!(
            blurred_amount.keys[0].value,
            serde_json::json!(0.62),
            "valid text survives same-owner pointer blur"
        );

        // A valid blur onto blank lane space preserves the deliberate empty
        // lane focus; Delete there is consumed without deleting the node/key.
        click_key_marker(&mut studio, "amount", key_time);
        let amount_value_rect = studio.authoring.nodes.workflows.key_value_rect.unwrap();
        click(&mut studio, amount_value_rect.center());
        run(&mut studio, vec![egui::Event::Text("0.64".into())]);
        run(&mut studio, vec![]);
        let amount_markers: Vec<_> = studio
            .authoring
            .nodes
            .workflows
            .key_marker_positions
            .iter()
            .filter(|(property, _, _)| property == "amount")
            .map(|(_, _, center)| *center)
            .collect();
        assert_eq!(amount_markers.len(), 2);
        let blank_key_lane = egui::pos2(
            (amount_markers[0].x + amount_markers[1].x) * 0.5,
            amount_markers[0].y,
        );
        assert!(studio
            .authoring
            .nodes
            .workflows
            .key_lane_rect
            .is_some_and(|rect| rect.contains(blank_key_lane)));
        click(&mut studio, blank_key_lane);
        assert!(studio.authoring.nodes.workflows.key_selection.is_empty());
        assert!(studio.authoring.nodes.workflows.key_seek.is_none());
        let blank_focus = studio
            .authoring
            .nodes
            .workflows
            .key_lane_focus
            .as_ref()
            .expect("blank lane keeps a paste/Delete target");
        assert_eq!(blank_focus.property, "amount");
        assert_eq!(
            blank_focus.revision,
            studio.session.revision(),
            "accepted blur rebinds the empty lane focus"
        );
        assert_eq!(studio.session.history().current, blur_history + 2);
        let blank_amount = wf::read(&studio.session.snapshot().document).unwrap();
        assert_eq!(
            blank_amount.workflows[0]
                .nodes
                .iter()
                .find(|node| node.id == effect_id)
                .unwrap()
                .effect
                .as_ref()
                .unwrap()
                .animation["amount"]
                .keys[0]
                .value,
            serde_json::json!(0.64),
            "blank-lane blur commits the valid text exactly once"
        );
        let blank_committed = studio.session.snapshot().document;
        let blank_history = studio.session.history().current;
        let after_blank_delete = run(
            &mut studio,
            vec![egui::Event::Key {
                key: egui::Key::Delete,
                physical_key: Some(egui::Key::Delete),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(studio.session.snapshot().document, blank_committed);
        assert_eq!(studio.session.history().current, blank_history);
        assert!(wf::read(&studio.session.snapshot().document)
            .unwrap()
            .workflows[0]
            .nodes
            .iter()
            .any(|node| node.id == effect_id));
        drop(after_blank_delete);

        let enter_text_value = |studio: &mut Studio,
                                property: &str,
                                value: &str,
                                accept: egui::Key| {
            click_key_marker(studio, property, key_time);
            let rect = studio.authoring.nodes.workflows.key_value_rect.unwrap_or_else(|| {
                    panic!("{property} marker click did not activate key-value field; focus={:?}, seek={:?}", studio.authoring.nodes.workflows.key_lane_focus, studio.authoring.nodes.workflows.key_seek)
                });
            let position = rect.center();
            click(studio, position);
            let mut typed = run(
                studio,
                vec![
                    egui::Event::Text(value.to_owned()),
                    egui::Event::Key {
                        key: accept,
                        physical_key: Some(accept),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            typed.textures_delta.clear();
            let stored = wf::read(&studio.session.snapshot().document).unwrap();
            let effect = stored.workflows[0]
                .nodes
                .iter()
                .find(|node| node.id == effect_id)
                .unwrap()
                .effect
                .as_ref()
                .unwrap();
            let key = effect.animation[property]
                .keys
                .iter()
                .find(|key| key.time.compare(key_time).is_eq())
                .unwrap();
            assert_eq!(key.value, serde_json::json!(value.parse::<f64>().unwrap()));
            assert_eq!(key.time, key_time);
            assert_eq!(
                studio
                    .authoring
                    .nodes
                    .workflows
                    .key_seek
                    .as_ref()
                    .unwrap()
                    .key_time,
                key_time
            );
            effect.animation[property].clone()
        };
        for (property, text, original) in [
            ("redA", "1.0", 0.12),
            ("greenA", "0.0", 0.24),
            ("blueA", "0.42", 0.36),
        ] {
            let before_track = wf::read(&studio.session.snapshot().document)
                .unwrap()
                .workflows[0]
                .nodes
                .iter()
                .find(|node| node.id == effect_id)
                .unwrap()
                .effect
                .as_ref()
                .unwrap()
                .animation[property]
                .clone();
            let history = studio.session.history().current;
            let preview = studio.authoring.nodes.workflows.preview_frame;
            let accept = if property == "greenA" {
                egui::Key::Tab
            } else {
                egui::Key::Enter
            };
            let edited = enter_text_value(&mut studio, property, text, accept);
            assert_eq!(studio.session.history().current, history + 1);
            assert_eq!(studio.authoring.nodes.workflows.preview_frame, preview);
            assert_eq!(
                edited.keys[0].value,
                serde_json::json!(text.parse::<f64>().unwrap())
            );
            assert_eq!(edited.keys[0].time, key_time);
            assert_eq!(edited.keys[0].tangents, before_track.keys[0].tangents);
            assert_eq!(edited.keys[1], before_track.keys[1]);
            assert_eq!(edited.interpolation, before_track.interpolation);
            assert!((original - before_track.keys[0].value.as_f64().unwrap()).abs() < 1e-9);
        }

        // A drag released at the already-stored upper bound is a no-op transaction.
        click_key_marker(&mut studio, "redA", key_time);
        let bound_rect = studio.authoring.nodes.workflows.key_value_rect.unwrap();
        let bound_origin = bound_rect.center();
        let bound_document = studio.session.snapshot().document;
        let bound_history = studio.session.history().current;
        run(
            &mut studio,
            vec![
                egui::Event::PointerMoved(bound_origin),
                egui::Event::PointerButton {
                    pos: bound_origin,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(
                bound_origin + egui::vec2(20., 0.),
            )],
        );
        run(
            &mut studio,
            vec![egui::Event::PointerButton {
                pos: bound_origin + egui::vec2(20., 0.),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(studio.session.snapshot().document, bound_document);
        assert_eq!(studio.session.history().current, bound_history);

        let committed = studio.session.snapshot().document;
        let reopened =
            aetherflow_headless::document::Document::parse(&committed.serialize().unwrap())
                .unwrap();
        let reopened_book = wf::read(&reopened).unwrap();
        let reopened_effect = reopened_book.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap();
        let image_after = render::rgba8(
            &wf::evaluate_image_branch(
                &reopened,
                &reopened_book.workflows[0],
                &effect_id,
                "Image",
                key_time,
            )
            .unwrap(),
        );
        assert_ne!(
            image_before, image_after,
            "exact-key edits affect workflow rendering"
        );
        for (property, expected) in [
            ("amount", 0.64),
            ("redA", 1.0),
            ("greenA", 0.0),
            ("blueA", 0.42),
        ] {
            assert_eq!(
                reopened_effect.animation[property].keys[0].value,
                serde_json::json!(expected)
            );
        }
        let (built, composition_id) = wf::build(
            &reopened,
            reopened_book
                .workflows
                .iter()
                .find(|item| item.id == workflow.id)
                .unwrap(),
            &output_id,
        )
        .unwrap();
        let graph =
            aetherflow_headless::node_graph::get_for_composition(&built, &composition_id).unwrap();
        let mirror = graph
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap();
        assert_eq!(mirror.animation, reopened_effect.animation);

        let last_history = studio.session.history().current;
        studio.session.undo(studio.session.revision()).unwrap();
        let undone = wf::read(&studio.session.snapshot().document).unwrap();
        assert_eq!(
            undone.workflows[0]
                .nodes
                .iter()
                .find(|node| node.id == effect_id)
                .unwrap()
                .effect
                .as_ref()
                .unwrap()
                .animation["blueA"]
                .keys[0]
                .value,
            serde_json::json!(0.36)
        );
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.history().current, last_history);
        assert_eq!(
            wf::read(&studio.session.snapshot().document)
                .unwrap()
                .workflows[0]
                .nodes
                .iter()
                .find(|node| node.id == effect_id)
                .unwrap()
                .effect
                .as_ref()
                .unwrap()
                .animation["blueA"]
                .keys[0]
                .value,
            serde_json::json!(0.42)
        );

        // Escape drops an unaccepted draft without changing the canonical key.
        let select_blue_key = |studio: &mut Studio| {
            click_key_marker(studio, "blueA", key_time);
            let rect = studio.authoring.nodes.workflows.key_value_rect.unwrap();
            click(studio, rect.center());
        };
        select_blue_key(&mut studio);
        run(&mut studio, vec![egui::Event::Text("0.55".into())]);
        let before_escape = studio.session.snapshot().document;
        let history_before_escape = studio.session.history().current;
        run(
            &mut studio,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(studio.authoring.nodes.workflows.key_value_draft.is_none());
        assert_eq!(studio.session.snapshot().document, before_escape);
        assert_eq!(studio.session.history().current, history_before_escape);

        // A revision change invalidates a fresh draft before the same key can be selected again.
        select_blue_key(&mut studio);
        run(&mut studio, vec![egui::Event::Text("0.55".into())]);
        assert!(studio.authoring.nodes.workflows.key_value_draft.is_some());
        studio.session.undo(studio.session.revision()).unwrap();
        let after_stale_undo = studio.session.snapshot().document;
        let stale_history = studio.session.history().current;
        run(&mut studio, vec![]);
        assert!(studio.authoring.nodes.workflows.key_value_draft.is_none());
        assert_eq!(studio.session.snapshot().document, after_stale_undo);
        assert_eq!(studio.session.history().current, stale_history);
        select_blue_key(&mut studio);
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .key_seek
                .as_ref()
                .unwrap()
                .key_time,
            key_time
        );
        let stale_buffer_doc = studio.session.snapshot().document;
        let stale_buffer_history = studio.session.history().current;
        run(
            &mut studio,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: Some(egui::Key::Enter),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(studio.session.snapshot().document, stale_buffer_doc);
        assert_eq!(studio.session.history().current, stale_buffer_history);

        // Malformed text is rejected without changing the key or history.
        click_key_marker(&mut studio, "blueA", key_time);
        let rect = studio.authoring.nodes.workflows.key_value_rect.unwrap();
        click(&mut studio, rect.center());
        let invalid_doc = studio.session.snapshot().document;
        let invalid_history = studio.session.history().current;
        run(
            &mut studio,
            vec![
                egui::Event::Text("not-a-number".into()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: Some(egui::Key::Enter),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert_eq!(studio.session.snapshot().document, invalid_doc);
        assert_eq!(studio.session.history().current, invalid_history);

        // A clean Enter ends the single-key editor even when Number reports
        // no value change; the remaining selection cannot keep it mounted.
        click_key_marker(&mut studio, "blueA", key_time);
        let clean_editor = studio.authoring.nodes.workflows.key_value_rect.unwrap();
        click(&mut studio, clean_editor.center());
        let clean_doc = studio.session.snapshot().document;
        let clean_history = studio.session.history().current;
        run(
            &mut studio,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: Some(egui::Key::Enter),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(studio.authoring.nodes.workflows.key_value_draft.is_none());
        assert_eq!(studio.session.snapshot().document, clean_doc);
        assert_eq!(studio.session.history().current, clean_history);

        let unchanged = studio.session.snapshot().document;
        let history = studio.session.history().current;
        studio.authoring.nodes.workflows.key_selection = vec![key_time, neighbor_time];
        let _no_multi_value = run(&mut studio, vec![]);
        assert!(
            studio.authoring.nodes.workflows.key_value_rect.is_none(),
            "multi-selection displayed a value editor: focus={:?}, selection={:?}, draft={:?}",
            studio.authoring.nodes.workflows.key_lane_focus,
            studio.authoring.nodes.workflows.key_selection,
            studio.authoring.nodes.workflows.key_value_draft
        );
        assert_eq!(studio.session.snapshot().document, unchanged);
        assert_eq!(studio.session.history().current, history);
    }

    #[test]
    fn particle_appearance_workflow_edit_admits_features_builds_and_undoes() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let before = studio.session.snapshot();

        let mut workflow = wf::new_workflow("particle-workflow", "Particle workflow");
        workflow.width = 8;
        workflow.height = 8;
        workflow.frames = 2;
        let mut source = wf::new_node(&workflow, "composition");
        wf::bind(
            &before.document,
            &mut source,
            &before.document.composition().id,
        )
        .unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);

        let mut effect_node = wf::new_node(&workflow, "effect:particles");
        effect_node.inputs = vec![None];
        let effect_id = effect_node.id.clone();
        let effect = effect_node.effect.as_mut().unwrap();
        effect.params.insert("particle_system_version".into(), 1.0);
        effect.particle_appearance =
            Some(aetherflow_headless::document::ParticleAppearanceV1::identity());
        effect.particle_over_life = Some(aetherflow_headless::document::ParticleOverLifeV1 {
            size: Some(vec![[0.0, 1.0], [1.0, 0.75]]),
            opacity: Some(vec![[0.0, 1.0], [1.0, 0.5]]),
            red: None,
            green: None,
            blue: None,
        });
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
                node: effect_id,
                port: "Image".into(),
            }),
        )
        .unwrap();

        studio.save_workflows(&wf::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        });
        let saved = studio.session.snapshot();
        assert!(saved
            .document
            .required_features
            .iter()
            .any(|feature| feature == "particle-appearance.v1"));
        assert!(saved
            .document
            .required_features
            .iter()
            .any(|feature| feature == "particle-over-life.v1"));
        saved.document.validate().unwrap();

        let (built, composition_id) = wf::build(&saved.document, &workflow, &output_id).unwrap();
        built.validate().unwrap();
        assert_eq!(built.composition().id, composition_id);
        let rendered = render::at_frame(&built, 0).unwrap();
        assert_eq!((rendered.width, rendered.height), (8, 8));

        studio.session.undo(studio.session.revision()).unwrap();
        let undone = studio.session.snapshot();
        assert!(!undone
            .document
            .required_features
            .iter()
            .any(|feature| feature == "particle-appearance.v1"));
        assert!(!undone
            .document
            .required_features
            .iter()
            .any(|feature| feature == "particle-over-life.v1"));
    }

    #[test]
    fn batch_queue_is_atomic_and_preserves_editor_state() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut d = s.session.snapshot().document;
        editor::materialize_sources(&mut d).unwrap();
        s.replace_project(d.clone());
        let before = s.session.snapshot();
        let mut w = wf::new_workflow("batch-test", "Batch test");
        w.frames = 2;
        w.width = 4;
        w.height = 4;
        let mut source = wf::new_node(&w, "composition");
        wf::bind(&d, &mut source, &d.composition().id).unwrap();
        w.nodes.push(source);
        for _ in 0..2 {
            let n = wf::new_node(&w, "render_output");
            let id = n.id.clone();
            w.nodes.push(n);
            wf::connect(
                &mut w,
                &id,
                0,
                Some(wf::Link {
                    node: "node-1".into(),
                    port: "Image".into(),
                }),
            )
            .unwrap();
        }
        let folder = std::env::temp_dir().join(format!(
            "afs-batch-{}-{}",
            std::process::id(),
            before.session_id
        ));
        std::fs::create_dir_all(&folder).unwrap();
        s.ux.prefs.render_defaults = Some(alpha::RenderDefaults {
            folder: folder.clone(),
            movie: false,
            keep_sequence: true,
            ..Default::default()
        });
        let mut broken = w.clone();
        broken.nodes.last_mut().unwrap().inputs[0] = None;
        assert!(s.queue_workflow_outputs(&broken).is_err());
        assert!(s.alpha.queue.is_empty());
        s.queue_workflow_outputs(&w).unwrap();
        assert_eq!(s.alpha.queue.len(), 2);
        assert_eq!(s.session.snapshot().document, before.document);
        assert_eq!(s.session.revision(), before.revision);
        assert!(s
            .alpha
            .queue
            .iter()
            .all(|job| job.revision == before.revision && job.first == 0 && job.last == 1));
        assert!(s.queue_workflow_outputs(&w).is_err());
        assert_eq!(s.alpha.queue.len(), 2);
        let expected: Vec<_> = s
            .alpha
            .queue
            .iter()
            .map(|job| {
                (
                    job.path.clone(),
                    render::rgba8(&render::at_frame(&job.document, 1).unwrap()),
                )
            })
            .collect();
        let ctx = egui::Context::default();
        s.alpha.queue_running = true;
        let started = Instant::now();
        while s.alpha.queue_running || s.export_job.is_some() {
            s.poll_export(&ctx);
            s.run_queue(&ctx);
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(s.alpha.render_history.len(), 2);
        for (path, pixels) in expected {
            let actual = image::open(path.join("frame-000001.png"))
                .unwrap()
                .to_rgba8();
            assert_eq!(actual.into_raw(), pixels);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn connection_click_marquee_delete_and_undo_preserve_nodes() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = s.session.snapshot().document;
        editor::materialize_sources(&mut doc).unwrap();
        let mut w = wf::new_workflow("links", "Connections");
        let mut source = wf::new_node(&w, "object");
        wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        source.position = [20., 50.];
        let sid = source.id.clone();
        w.nodes.push(source);
        for (i, kind) in ["image_output", "render_output"].iter().enumerate() {
            let mut node = wf::new_node(&w, kind);
            node.position = [370., 50. + i as f32 * 170.];
            let id = node.id.clone();
            w.nodes.push(node);
            wf::connect(
                &mut w,
                &id,
                0,
                Some(wf::Link {
                    node: sid.clone(),
                    port: "Image".into(),
                }),
            )
            .unwrap();
        }
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![w],
            },
        )
        .unwrap();
        s.replace_project(doc.clone());
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let run = |s: &mut Studio, mut events: Vec<egui::Event>, modifiers| {
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| s.node_editor(ui),
            );
            out.textures_delta.clear();
            out
        };
        let out = run(&mut s, vec![], egui::Modifiers::NONE);
        let wires: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::CubicBezier(b) = &shape.shape {
                    Some(wire_points(b.points))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(wires.len(), 2);
        let button = |pos, pressed, modifiers| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        for (i, wire) in wires.iter().enumerate() {
            let p = wire[32];
            let modifiers = if i == 0 {
                egui::Modifiers::NONE
            } else {
                egui::Modifiers::SHIFT
            };
            for pressed in [true, false] {
                run(
                    &mut s,
                    vec![egui::Event::PointerMoved(p), button(p, pressed, modifiers)],
                    modifiers,
                );
            }
        }
        assert_eq!(s.authoring.nodes.workflows.selected_links.len(), 2);
        s.ux.hover_panel = "Node Editor".into();
        s.delete_workflow_node();
        let book = wf::read(&s.session.snapshot().document).unwrap();
        assert_eq!(book.workflows[0].nodes.len(), 3);
        assert!(book.workflows[0]
            .nodes
            .iter()
            .all(|n| n.inputs.iter().all(Option::is_none)));
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, doc);
        run(&mut s, vec![], egui::Modifiers::NONE);
        let start = wires[0][32] - egui::vec2(8., 20.);
        let end = wires[1][32] + egui::vec2(8., 20.);
        run(
            &mut s,
            vec![
                egui::Event::PointerMoved(start),
                button(start, true, egui::Modifiers::NONE),
            ],
            egui::Modifiers::NONE,
        );
        run(
            &mut s,
            vec![egui::Event::PointerMoved(end)],
            egui::Modifiers::NONE,
        );
        run(
            &mut s,
            vec![button(end, false, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert_eq!(s.authoring.nodes.workflows.selected_links.len(), 2);
        assert!(wire_distance(&wires[0], wires[0][32] + egui::vec2(0., 20.)) > 6.);
    }
    #[test]
    fn workflow_marquee_moves_nodes_together_and_undoes_once() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.snapshot().document;
        let mut workflow = wf::new_workflow("group-drag", "Group Drag");
        for (kind, position) in [
            ("object", [100., 100.]),
            ("object", [320., 135.]),
            ("image_output", [650., 150.]),
        ] {
            let mut node = wf::new_node(&workflow, kind);
            node.position = position;
            workflow.nodes.push(node);
        }
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        studio.replace_project(doc.clone());
        let ctx = egui::Context::default();
        let canvas = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 500.));
        let mut draw = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ui| {
                    studio.workflow_canvas(
                        ui,
                        &mut workflow,
                        canvas,
                        &mut None,
                        &mut None,
                        &mut None,
                    )
                },
            );
            out.textures_delta.clear();
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        draw(vec![]);
        let a = egui::pos2(60., 80.);
        let b = egui::pos2(530., 210.);
        draw(vec![egui::Event::PointerMoved(a), button(a, true)]);
        draw(vec![egui::Event::PointerMoved(b)]);
        draw(vec![button(b, false)]);
        let a = egui::pos2(130., 110.);
        let b = a + egui::vec2(60., 28.);
        draw(vec![egui::Event::PointerMoved(a), button(a, true)]);
        draw(vec![egui::Event::PointerMoved(b)]);
        draw(vec![button(b, false)]);
        assert_eq!(studio.authoring.nodes.workflows.selected_nodes.len(), 2);
        assert_eq!(workflow.nodes[0].position, [160., 128.]);
        assert_eq!(workflow.nodes[1].position, [380., 163.]);
        assert_eq!(workflow.nodes[2].position, [650., 150.]);
        studio.save_workflows(&wf::Book {
            version: 1,
            workflows: vec![workflow],
        });
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, doc);
    }

    #[test]
    fn timeline_layers_socket_connects_disconnects_and_undoes_canonical_layer() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.snapshot().document;
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("timeline-ui", "Timeline UI");
        let mut source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        source.position = [60., 70.];
        let source_id = source.id.clone();
        workflow.nodes.push(source);
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        target.position = [400., 70.];
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        studio.replace_project(doc.clone());

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let canvas = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 500.));
        let button = |pos, pressed, button| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let run = |studio: &mut Studio, workflow: &mut wf::Workflow, events: Vec<egui::Event>| {
            let mut action = None;
            let mut add = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut selected_layer = None;
                    studio.workflow_canvas(
                        ui,
                        workflow,
                        canvas,
                        &mut add,
                        &mut action,
                        &mut selected_layer,
                    )
                },
            );
            output.textures_delta.clear();
            (action, output.shapes)
        };
        let (_, shapes) = run(&mut studio, &mut workflow, vec![]);
        let center = |color: Color32| {
            shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Circle(circle) if circle.fill == color => Some(circle.center),
                    _ => None,
                })
                .expect("workflow socket should be painted")
        };
        let source_socket = center(Color32::from_rgb(112, 140, 160));
        let layer_socket = center(Color32::from_rgb(110, 193, 148));
        for pressed in [true, false] {
            run(
                &mut studio,
                &mut workflow,
                vec![
                    egui::Event::PointerMoved(source_socket),
                    button(source_socket, pressed, egui::PointerButton::Primary),
                ],
            );
        }
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .connection
                .as_ref()
                .map(|link| link.node.as_str()),
            Some(source_id.as_str())
        );
        assert!(run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(layer_socket),
                button(layer_socket, true, egui::PointerButton::Primary),
            ]
        )
        .0
        .is_none());
        let action = run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(layer_socket),
                button(layer_socket, false, egui::PointerButton::Primary),
            ],
        )
        .0
        .expect("clicking the Layers socket must submit a timeline connection");
        let TimelineCanvasAction::Connect {
            target,
            input,
            source,
        } = action
        else {
            panic!("expected timeline connect")
        };
        studio
            .commit_timeline_action(
                &workflow.id,
                TimelineCanvasAction::Connect {
                    target,
                    input,
                    source,
                },
            )
            .unwrap();
        let connected_doc = studio.session.snapshot().document;
        let bridges = wf::timeline_bridges(&connected_doc).unwrap();
        assert_eq!(bridges.bridges.len(), 1);
        let bridge = &bridges.bridges[0];
        assert_eq!(bridge.target_node, target_id);
        let layer = connected_doc
            .compositions
            .iter()
            .find(|composition| composition.id == target_composition)
            .unwrap()
            .layers
            .iter()
            .find(|layer| layer.id == bridge.layer_id)
            .unwrap();
        assert_eq!(
            layer.source.as_deref(),
            Some(bridge.generated_composition.as_str())
        );
        let rendered = render::at_frame(&connected_doc, 0).unwrap();
        assert_eq!(
            (rendered.width, rendered.height),
            (
                connected_doc.composition().width,
                connected_doc.composition().height
            )
        );

        let mut connected_workflow = wf::read(&connected_doc).unwrap().workflows.remove(0);
        let (_, shapes) = run(&mut studio, &mut connected_workflow, vec![]);
        let wire = shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::CubicBezier(bezier) => Some(wire_points(bezier.points)[32]),
                _ => None,
            })
            .unwrap();
        let primary = egui::PointerButton::Primary;
        for pressed in [true, false] {
            run(
                &mut studio,
                &mut connected_workflow,
                vec![
                    egui::Event::PointerMoved(wire),
                    button(wire, pressed, primary),
                ],
            );
        }
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        assert_eq!(studio.authoring.nodes.workflows.selected_links.len(), 1);
        studio.delete_workflow_node();
        let disconnected = studio.session.snapshot().document;
        assert!(wf::timeline_bridges(&disconnected)
            .unwrap()
            .bridges
            .is_empty());
        let disconnected_workflow = wf::read(&disconnected).unwrap().workflows.remove(0);
        let target = disconnected_workflow
            .nodes
            .iter()
            .find(|node| node.id == target_id)
            .unwrap();
        assert_eq!(target.timeline_inputs, vec![None]);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, connected_doc);

        let (_, shapes) = run(&mut studio, &mut connected_workflow, vec![]);
        let layer_socket = shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::CubicBezier(bezier) => Some(bezier.points[3]),
                _ => None,
            })
            .unwrap();
        let away = layer_socket - egui::vec2(45., 0.);
        run(
            &mut studio,
            &mut connected_workflow,
            vec![
                egui::Event::PointerMoved(layer_socket),
                button(layer_socket, true, primary),
            ],
        );
        run(
            &mut studio,
            &mut connected_workflow,
            vec![egui::Event::PointerMoved(away)],
        );
        let action = run(
            &mut studio,
            &mut connected_workflow,
            vec![
                egui::Event::PointerMoved(away),
                button(away, false, primary),
            ],
        )
        .0
        .expect("dragging the input socket off the node disconnects the wire");
        let TimelineCanvasAction::Disconnect { target, input } = action else {
            panic!("expected socket disconnection");
        };
        assert_eq!((target, input), (target_id.clone(), 0));
        let secondary = egui::PointerButton::Secondary;
        assert!(run(
            &mut studio,
            &mut connected_workflow,
            vec![
                egui::Event::PointerMoved(layer_socket),
                button(layer_socket, true, secondary),
            ]
        )
        .0
        .is_none());
        let action = run(
            &mut studio,
            &mut connected_workflow,
            vec![
                egui::Event::PointerMoved(layer_socket),
                button(layer_socket, false, secondary),
            ],
        )
        .0
        .expect("secondary-click on a connected Layers socket must disconnect it");
        let TimelineCanvasAction::Disconnect { target, input } = action else {
            panic!("expected timeline disconnect")
        };
        studio
            .commit_timeline_action(
                &workflow.id,
                TimelineCanvasAction::Disconnect { target, input },
            )
            .unwrap();
        assert!(
            wf::timeline_bridges(&studio.session.snapshot().document)
                .unwrap()
                .bridges
                .is_empty(),
            "status: {}",
            studio.status
        );
        studio.session.undo(studio.session.revision()).unwrap();
        let undone = studio.session.snapshot().document;
        assert_eq!(wf::timeline_bridges(&undone).unwrap().bridges.len(), 1);
        assert!(undone
            .compositions
            .iter()
            .find(|composition| composition.id == target_composition)
            .unwrap()
            .layers
            .iter()
            .any(|layer| layer.id == bridge.layer_id));
    }

    #[test]
    fn image_generator_image_port_routes_through_timeline_connect_action() {
        use aetherflow_headless::generation;

        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.snapshot().document;
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("generated-timeline-ui", "Generated Timeline UI");
        let generator = wf::new_node(&workflow, "image_generate");
        let generator_id = generator.id.clone();
        workflow.nodes.push(generator);
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        let directory = std::env::temp_dir().join(format!(
            "afs-generated-timeline-ui-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let output = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("examples/media/Gradient.png");
        doc = generation::accept(
            &doc,
            &workflow.id,
            &generator_id,
            &output,
            &directory,
            "test-provider",
        )
        .unwrap();
        workflow = wf::read(&doc).unwrap().workflows.remove(0);
        studio.replace_project(doc);
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.session = studio.session.snapshot().session_id;

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let canvas = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 500.));
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let run = |studio: &mut Studio, workflow: &mut wf::Workflow, events: Vec<egui::Event>| {
            let mut action = None;
            let mut add = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut selected_layer = None;
                    studio.workflow_canvas(
                        ui,
                        workflow,
                        canvas,
                        &mut add,
                        &mut action,
                        &mut selected_layer,
                    )
                },
            );
            output.textures_delta.clear();
            action
        };
        let shapes = {
            let mut add = None;
            let mut action = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    ..Default::default()
                },
                |ui| {
                    let mut selected_layer = None;
                    studio.workflow_canvas(
                        ui,
                        &mut workflow,
                        canvas,
                        &mut add,
                        &mut action,
                        &mut selected_layer,
                    )
                },
            );
            output.textures_delta.clear();
            output.shapes
        };
        let center = |color: Color32| {
            shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Circle(circle) if circle.fill == color => Some(circle.center),
                    _ => None,
                })
                .expect("workflow socket should be painted")
        };
        let image_socket = center(Color32::from_rgb(112, 140, 160));
        let timeline_socket = center(Color32::from_rgb(110, 193, 148));
        for pressed in [true, false] {
            run(
                &mut studio,
                &mut workflow,
                vec![
                    egui::Event::PointerMoved(image_socket),
                    button(image_socket, pressed),
                ],
            );
        }
        assert_eq!(
            studio
                .authoring
                .nodes
                .workflows
                .connection
                .as_ref()
                .map(|link| { (link.node.as_str(), link.port.as_str()) }),
            Some((generator_id.as_str(), "Image"))
        );
        run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(timeline_socket),
                button(timeline_socket, true),
            ],
        );
        let action = run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(timeline_socket),
                button(timeline_socket, false),
            ],
        )
        .expect("Composition Input must accept the Image Generator's Image port");
        let TimelineCanvasAction::Connect {
            target,
            input,
            source,
        } = action
        else {
            panic!("expected timeline connect action")
        };
        assert_eq!(target, target_id);
        assert_eq!(source.node, generator_id);
        assert_eq!(source.port, "Image");
        studio
            .commit_timeline_action(
                &workflow.id,
                TimelineCanvasAction::Connect {
                    target,
                    input,
                    source,
                },
            )
            .unwrap();
        let connected = studio.session.snapshot().document;
        let bridge = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
        assert_eq!(bridge.source_port, "Image");
        assert_eq!(bridge.target_composition, target_composition);
        studio.session.undo(studio.session.revision()).unwrap();
        assert!(wf::timeline_bridges(&studio.session.snapshot().document)
            .unwrap()
            .bridges
            .is_empty());
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(
            wf::timeline_bridges(&studio.session.snapshot().document)
                .unwrap()
                .bridges[0]
                .connection_id,
            bridge.connection_id
        );
        std::fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn semantic_upstream_edit_refreshes_pixels_and_undo_restores_workflow_and_output() {
        // Pixel assertions use the CPU reference renderer; isolate the shared
        // test plug-in registry from concurrent GPU-package setup.
        let _cpu_reference_effects = crate::isolate_external_effects_for_cpu_reference_tests();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("live-timeline", "Live timeline");
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        let target_node = target.id.clone();
        workflow.nodes.push(target);
        let mut source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_node = source.id.clone();
        workflow.nodes.push(source);
        let mut invert = wf::new_node(&workflow, "effect:invert");
        invert.inputs = vec![Some(wf::Link {
            node: source_node,
            port: "Image".into(),
        })];
        let effect_node = invert.id.clone();
        workflow.nodes.push(invert);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        let connected =
            wf::connect_timeline_input(&doc, &workflow.id, &target_node, 0, &effect_node, "Image")
                .unwrap();
        let before_pixels = render::rgba8(&render::at_frame(&connected, 0).unwrap());
        studio.replace_project(connected.clone());

        let mut changed_book = wf::read(&connected).unwrap();
        changed_book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_node)
            .unwrap()
            .effect
            .as_mut()
            .unwrap()
            .enabled = false;
        studio.save_workflows(&changed_book);
        let changed = studio.session.snapshot().document;
        let after_pixels = render::rgba8(&render::at_frame(&changed, 0).unwrap());
        assert_ne!(before_pixels, after_pixels);
        assert_eq!(
            wf::timeline_bridges(&changed).unwrap().bridges[0].layer_id,
            wf::timeline_bridges(&connected).unwrap().bridges[0].layer_id
        );
        studio.session.undo(studio.session.revision()).unwrap();
        let undone = studio.session.snapshot().document;
        assert_eq!(undone, connected);
        assert_eq!(
            render::rgba8(&render::at_frame(&undone, 0).unwrap()),
            before_pixels
        );
    }

    #[test]
    fn selecting_generator_versions_refreshes_only_the_connected_bridge() {
        use aetherflow_headless::generation;

        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        doc.composition_mut().width = 32;
        doc.composition_mut().height = 32;
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("generator-version-ui", "Generator versions");
        let mut generator_a = wf::new_node(&workflow, "image_generate");
        generator_a.name = "Generator A".into();
        generator_a.position = [40.0, 40.0];
        let generator_a_id = generator_a.id.clone();
        workflow.nodes.push(generator_a);
        let mut generator_b = wf::new_node(&workflow, "image_generate");
        generator_b.name = "Generator B".into();
        generator_b.position = [40.0, 240.0];
        let generator_b_id = generator_b.id.clone();
        workflow.nodes.push(generator_b);
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        target.position = [460.0, 100.0];
        target.timeline_inputs.resize(2, None);
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();

        let scratch = std::env::temp_dir().join(format!(
            "afs-generator-version-ui-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&scratch).unwrap();
        let gradient =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/media/Gradient.png");
        let astronaut =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/roto/astronaut.png");
        doc = generation::accept(
            &doc,
            &workflow.id,
            &generator_a_id,
            &gradient,
            &scratch,
            "selection-fixture",
        )
        .unwrap();
        doc = generation::accept(
            &doc,
            &workflow.id,
            &generator_a_id,
            &astronaut,
            &scratch,
            "selection-fixture",
        )
        .unwrap();
        doc = generation::accept(
            &doc,
            &workflow.id,
            &generator_b_id,
            &astronaut,
            &scratch,
            "selection-fixture",
        )
        .unwrap();
        doc = generation::accept(
            &doc,
            &workflow.id,
            &generator_b_id,
            &gradient,
            &scratch,
            "selection-fixture",
        )
        .unwrap();
        doc =
            wf::connect_timeline_input(&doc, &workflow.id, &target_id, 0, &generator_a_id, "Image")
                .unwrap();
        doc =
            wf::connect_timeline_input(&doc, &workflow.id, &target_id, 1, &generator_b_id, "Image")
                .unwrap();

        let initial_bridges = wf::timeline_bridges(&doc).unwrap().bridges;
        let bridge_a = initial_bridges
            .iter()
            .find(|bridge| bridge.source_node == generator_a_id)
            .unwrap()
            .clone();
        let bridge_b = initial_bridges
            .iter()
            .find(|bridge| bridge.source_node == generator_b_id)
            .unwrap()
            .clone();
        let target = doc
            .compositions
            .iter_mut()
            .find(|composition| composition.id == target_composition)
            .unwrap();
        let layer_a = target
            .layers
            .iter_mut()
            .find(|layer| layer.id == bridge_a.layer_id)
            .unwrap();
        layer_a.position = [3.0, 5.0];
        layer_a.opacity = 0.65;
        layer_a.transform.rotation = 12.0;
        layer_a.transform.scale = [1.2, 0.8];
        layer_a.transform.anchor = [4.0, 6.0];
        layer_a.timing = Some(aetherflow_headless::document::LayerTiming {
            start: aetherflow_headless::document::Time::new(1, 24).unwrap(),
            in_point: aetherflow_headless::document::Time::new(0, 1).unwrap(),
            out_point: aetherflow_headless::document::Time::new(3, 1).unwrap(),
        });
        let layer_b = target
            .layers
            .iter_mut()
            .find(|layer| layer.id == bridge_b.layer_id)
            .unwrap();
        layer_b.position = [11.0, 7.0];
        layer_b.opacity = 0.8;
        layer_b.transform.rotation = -7.0;
        layer_b.transform.scale = [0.9, 1.1];
        layer_b.transform.anchor = [2.0, 5.0];
        layer_b.timing = Some(aetherflow_headless::document::LayerTiming {
            start: aetherflow_headless::document::Time::new(2, 24).unwrap(),
            in_point: aetherflow_headless::document::Time::new(0, 1).unwrap(),
            out_point: aetherflow_headless::document::Time::new(3, 1).unwrap(),
        });
        editor::feature(&mut doc, "layer-timing.v1");
        editor::feature(&mut doc, "transform-2d.v1");
        doc.validate().unwrap();
        studio.replace_project(doc);
        let initial = studio.session.snapshot().document;
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.context = workflow.id.clone();
        studio.authoring.nodes.workflows.session = studio.session.snapshot().session_id;

        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0));
        let run = |studio: &mut Studio, events| {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| studio.node_editor(ui),
            );
            output.textures_delta.clear();
            output
        };
        let label_position = |output: &egui::FullOutput, prefix: &str| {
            output.shapes.iter().find_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    text.galley
                        .text()
                        .starts_with(prefix)
                        .then_some(text.pos + text.galley.size() * 0.5)
                } else {
                    None
                }
            })
        };
        let click = |studio: &mut Studio, position| {
            let button = |pressed| egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            run(
                studio,
                vec![egui::Event::PointerMoved(position), button(true)],
            );
            run(
                studio,
                vec![egui::Event::PointerMoved(position), button(false)],
            )
        };
        let select_version_one = |studio: &mut Studio, node_id: &str, asset_prefix: &str| {
            studio.authoring.nodes.workflows.selected = Some(node_id.to_owned());
            let frame = run(studio, vec![]);
            let combo = label_position(&frame, "Version 2")
                .expect("the selected generator exposes its current output version");
            click(studio, combo);
            let popup = run(studio, vec![]);
            let option = label_position(&popup, asset_prefix)
                .expect("the retained Version 1 option is visible in the version menu");
            click(studio, option);
        };

        select_version_one(
            &mut studio,
            &generator_a_id,
            "Version 1 · Generator A · version 1",
        );
        let after_a = studio.session.snapshot().document;
        let book_a = wf::read(&after_a).unwrap();
        let node_a = book_a.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == generator_a_id)
            .unwrap();
        let node_b = book_a.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == generator_b_id)
            .unwrap();
        let versions_a = &node_a.generation.as_ref().unwrap().versions;
        let versions_b = &node_b.generation.as_ref().unwrap().versions;
        assert_eq!(node_a.item.as_deref(), Some(versions_a[0].asset.as_str()));
        let selected_a = after_a
            .assets
            .iter()
            .find(|asset| asset.id == versions_a[0].asset)
            .unwrap();
        assert_eq!(node_a.item_name, selected_a.name);
        assert_eq!(node_a.item_kind, selected_a.kind);
        assert_eq!(node_b.item.as_deref(), Some(versions_b[1].asset.as_str()));
        assert!(!studio.authoring.nodes.workflows.generation.is_running());
        let bridges_a = wf::timeline_bridges(&after_a).unwrap().bridges;
        let updated_bridge_a = bridges_a
            .iter()
            .find(|bridge| bridge.source_node == generator_a_id)
            .unwrap();
        let unchanged_bridge_b = bridges_a
            .iter()
            .find(|bridge| bridge.source_node == generator_b_id)
            .unwrap();
        assert_eq!(updated_bridge_a.connection_id, bridge_a.connection_id);
        assert_eq!(updated_bridge_a.layer_id, bridge_a.layer_id);
        assert_eq!(
            updated_bridge_a.generated_composition,
            bridge_a.generated_composition
        );
        assert_eq!(unchanged_bridge_b, &bridge_b);
        let target_after_a = after_a
            .compositions
            .iter()
            .find(|composition| composition.id == target_composition)
            .unwrap();
        assert_eq!(
            target_after_a.layer_order,
            initial
                .compositions
                .iter()
                .find(|composition| composition.id == target_composition)
                .unwrap()
                .layer_order
        );
        for bridge in [&bridge_a, &bridge_b] {
            let before_layer = initial
                .compositions
                .iter()
                .find(|composition| composition.id == target_composition)
                .unwrap()
                .layers
                .iter()
                .find(|layer| layer.id == bridge.layer_id)
                .unwrap();
            let after_layer = target_after_a
                .layers
                .iter()
                .find(|layer| layer.id == bridge.layer_id)
                .unwrap();
            assert_eq!(after_layer.position, before_layer.position);
            assert_eq!(after_layer.opacity, before_layer.opacity);
            assert_eq!(after_layer.timing, before_layer.timing);
            assert_eq!(after_layer.transform, before_layer.transform);
        }
        // CPU reference-render oracle only; it checks selected source pixels,
        // while the native GPU production path is covered by separate tests.
        let cpu_reference_output = |document: &Document, bridge: &wf::TimelineBridge| {
            let mut preview = document.clone();
            preview.active_composition = Some(bridge.generated_composition.clone());
            render::rgba8(&render::at_frame(&preview, 0).unwrap())
        };
        let a_before = cpu_reference_output(&initial, &bridge_a);
        let a_after = cpu_reference_output(&after_a, updated_bridge_a);
        assert_ne!(
            a_before, a_after,
            "selecting Version 1 changes Generator A pixels"
        );
        assert_eq!(
            cpu_reference_output(&initial, &bridge_b),
            cpu_reference_output(&after_a, unchanged_bridge_b),
            "selecting Generator A leaves Generator B pixels unchanged"
        );
        studio.session.undo(studio.session.revision()).unwrap();
        let undone_a = studio.session.snapshot().document;
        let undone_book = wf::read(&undone_a).unwrap();
        let undone_a_node = undone_book.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == generator_a_id)
            .unwrap();
        assert_eq!(
            undone_a_node.item.as_deref(),
            Some(versions_a[1].asset.as_str()),
            "Undo restores Generator A's prior selected version"
        );
        assert_eq!(
            wf::timeline_bridges(&undone_a).unwrap().bridges,
            initial_bridges
        );
        assert_eq!(
            cpu_reference_output(&undone_a, &bridge_a),
            cpu_reference_output(&initial, &bridge_a)
        );
        studio.session.redo(studio.session.revision()).unwrap();
        let redone_a = studio.session.snapshot().document;
        assert_eq!(wf::timeline_bridges(&redone_a).unwrap().bridges, bridges_a);
        assert_eq!(
            cpu_reference_output(&redone_a, updated_bridge_a),
            cpu_reference_output(&after_a, updated_bridge_a)
        );

        select_version_one(
            &mut studio,
            &generator_b_id,
            "Version 1 · Generator B · version 1",
        );
        let after_b = studio.session.snapshot().document;
        let bridges_b = wf::timeline_bridges(&after_b).unwrap().bridges;
        let final_a = bridges_b
            .iter()
            .find(|bridge| bridge.source_node == generator_a_id)
            .unwrap();
        let final_b = bridges_b
            .iter()
            .find(|bridge| bridge.source_node == generator_b_id)
            .unwrap();
        assert_eq!(final_a, updated_bridge_a);
        assert_eq!(final_b.connection_id, bridge_b.connection_id);
        assert_eq!(final_b.layer_id, bridge_b.layer_id);
        assert_ne!(
            cpu_reference_output(&after_a, unchanged_bridge_b),
            cpu_reference_output(&after_b, final_b),
            "selecting Generator B changes only Generator B pixels"
        );
        assert_eq!(
            cpu_reference_output(&after_a, updated_bridge_a),
            cpu_reference_output(&after_b, final_a)
        );
        let reopened = Document::parse(&after_b.serialize().unwrap()).unwrap();
        reopened.validate().unwrap();
        let reopened_bridges = wf::timeline_bridges(&reopened).unwrap().bridges;
        assert_eq!(reopened_bridges, bridges_b);
        let reopened_book = wf::read(&reopened).unwrap();
        for (node_id, version_index) in [(&generator_a_id, 0), (&generator_b_id, 0)] {
            let node = reopened_book.workflows[0]
                .nodes
                .iter()
                .find(|node| &node.id == node_id)
                .unwrap();
            let selected = node.generation.as_ref().unwrap().versions[version_index]
                .asset
                .as_str();
            assert_eq!(node.item.as_deref(), Some(selected));
            let asset = reopened
                .assets
                .iter()
                .find(|asset| asset.id == selected)
                .unwrap();
            assert_eq!(node.item_name, asset.name);
            assert_eq!(node.item_kind, asset.kind);
        }
        assert!(!studio.authoring.nodes.workflows.generation.is_running());
        std::fs::remove_dir_all(scratch).unwrap();
    }
    #[test]
    fn inspector_converts_legacy_image_overlay_to_timeline_layer_with_one_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("legacy-convert", "Legacy conversion");
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        target.inputs = vec![None];
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        let mut source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);
        wf::connect(
            &mut workflow,
            &target_id,
            0,
            Some(wf::Link {
                node: source_id,
                port: "Image".into(),
            }),
        )
        .unwrap();
        ensure_viewer(&mut workflow);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        let legacy_doc = doc.clone();
        studio.replace_project(doc);

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let run = |studio: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| studio.node_editor(ui),
            );
            output.textures_delta.clear();
            output
        };
        run(&mut studio, vec![]);
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.context = workflow.id.clone();
        studio.authoring.nodes.workflows.selected = Some(target_id.clone());
        let output = run(&mut studio, vec![]);
        let button = output
            .shapes
            .iter()
            .find_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    text.galley
                        .text()
                        .contains("Convert Overlay 1 → Layers 1")
                        .then_some(text.pos + text.galley.size() * 0.5)
                } else {
                    None
                }
            })
            .expect("selected legacy Composition Input should offer overlay conversion");
        let pointer = |pressed| egui::Event::PointerButton {
            pos: button,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(button), pointer(true)],
        );
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(button), pointer(false)],
        );
        let converted = studio.session.snapshot().document;
        let converted_node = wf::read(&converted)
            .unwrap()
            .workflows
            .remove(0)
            .nodes
            .remove(0);
        assert!(converted_node.inputs[0].is_none());
        assert!(converted_node.timeline_inputs[0].is_some());
        let bridge = wf::timeline_bridges(&converted).unwrap().bridges.remove(0);
        assert!(converted
            .compositions
            .iter()
            .find(|composition| composition.id == target_composition)
            .unwrap()
            .layers
            .iter()
            .any(|layer| layer.id == bridge.layer_id));
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, legacy_doc);
    }
    #[test]
    fn wheel_zooms_workflow_and_panels_can_be_minimized() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 650.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| s.node_editor(ui),
            );
            out.textures_delta.clear();
            out
        };
        let initial = run(&mut s, vec![]);
        let label = |out: &egui::FullOutput, text: &str| {
            out.shapes.iter().rev().find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    (t.galley.text() == text).then_some(t.pos + t.galley.size() * 0.5)
                } else {
                    None
                }
            })
        };
        let library = label(&initial, "‹").unwrap();
        let before = s.authoring.nodes.workflows.views.values().next().unwrap().1;
        run(
            &mut s,
            vec![
                egui::Event::PointerMoved(egui::pos2(500., 300.)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    phase: egui::TouchPhase::Move,
                    delta: egui::vec2(0., 40.),
                    modifiers: Default::default(),
                },
            ],
        );
        assert!(s.authoring.nodes.workflows.views.values().next().unwrap().1 > before);
        for pressed in [true, false] {
            run(
                &mut s,
                vec![
                    egui::Event::PointerMoved(library),
                    egui::Event::PointerButton {
                        pos: library,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert!(s.authoring.nodes.workflows.library_hidden);
        let minimized = run(&mut s, vec![]);
        assert!(label(&minimized, "Node Library").is_none());
        let inspector = label(&minimized, "›").unwrap();
        for pressed in [true, false] {
            run(
                &mut s,
                vec![
                    egui::Event::PointerMoved(inspector),
                    egui::Event::PointerButton {
                        pos: inspector,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert!(s.authoring.nodes.workflows.inspector_hidden);
    }
    #[test]
    fn library_drag_creates_node_and_focused_delete_preserves_layers() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let before = s.session.snapshot().document.composition().clone();
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 650.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| s.node_editor(ui),
            );
            let point = out.shapes.iter().rev().find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    if t.galley.text() == "Object" && t.pos.x < 160. {
                        Some(t.pos + t.galley.size() * 0.5)
                    } else {
                        None
                    }
                } else {
                    None
                }
            });
            out.textures_delta.clear();
            point
        };
        run(&mut s, vec![]);
        let p = run(&mut s, vec![]).unwrap();
        let target = egui::pos2(450., 240.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(&mut s, vec![egui::Event::PointerMoved(p)]);
        run(&mut s, vec![button(p, true)]);
        run(&mut s, vec![egui::Event::PointerMoved(target)]);
        run(&mut s, vec![]);
        run(&mut s, vec![button(target, false)]);
        let d = s.session.snapshot().document;
        let book = wf::read(&d).unwrap();
        assert_eq!(book.workflows[0].nodes.len(), 2, "{}", s.status);
        assert_eq!(
            book.workflows[0]
                .nodes
                .iter()
                .filter(|n| n.kind == "image_output")
                .count(),
            1
        );
        assert_eq!(d.composition(), &before);
        s.authoring.nodes.workflows.selected = Some(
            book.workflows[0]
                .nodes
                .iter()
                .find(|n| n.kind == "object")
                .unwrap()
                .id
                .clone(),
        );
        s.delete_workflow_node();
        let d = s.session.snapshot().document;
        assert_eq!(wf::read(&d).unwrap().workflows[0].nodes.len(), 1);
        assert_eq!(
            wf::read(&d).unwrap().workflows[0].nodes[0].kind,
            "image_output"
        );
        assert_eq!(d.composition(), &before);
    }

    #[test]
    fn dropping_text_input_creates_a_bound_editable_source_in_one_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        let draw = |studio: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 650.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| studio.node_editor(ui),
            );
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .find_map(|shape| match shape.shape {
                    egui::Shape::Text(text)
                        if text.galley.text() == "Text Input" && text.pos.x < 160. =>
                    {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    _ => None,
                })
        };
        draw(&mut studio, vec![]);
        let start = draw(&mut studio, vec![]).expect("Text Input library entry");
        let before = studio.session.snapshot().document;
        let end = egui::pos2(450., 240.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        draw(&mut studio, vec![egui::Event::PointerMoved(start)]);
        draw(&mut studio, vec![button(start, true)]);
        draw(&mut studio, vec![egui::Event::PointerMoved(end)]);
        draw(&mut studio, vec![]);
        draw(&mut studio, vec![button(end, false)]);
        let doc = studio.session.snapshot().document;
        let book = wf::read(&doc).unwrap();
        let node = book.workflows[0]
            .nodes
            .iter()
            .find(|node| node.kind == "text_input")
            .unwrap_or_else(|| panic!("{}", studio.status));
        let item = node.item.as_deref().expect("new text source binding");
        assert_eq!(
            aetherflow_headless::text::source(&doc, item)
                .unwrap()
                .content,
            "Your text"
        );
        assert_eq!(doc.composition(), before.composition());
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before);
    }

    #[test]
    fn deleting_connected_composition_input_uses_atomic_bridge_cleanup() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.snapshot().document;
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("delete-bridge-ui", "Delete bridge UI");
        let mut source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        let connected =
            wf::connect_timeline_input(&doc, &workflow.id, &target_id, 0, &source_id, "Layer")
                .unwrap();
        let bridge = wf::timeline_bridges(&connected).unwrap().bridges[0].clone();
        studio.replace_project(connected.clone());
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.selected = Some(target_id.clone());
        studio.authoring.nodes.workflows.session = studio.session.snapshot().session_id;
        studio.ux.hover_panel = "Node Editor".into();

        studio.delete_workflow_node();

        let after = studio.session.snapshot().document;
        assert!(wf::timeline_bridges(&after).unwrap().bridges.is_empty());
        assert!(!after
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == bridge.layer_id));
        assert!(wf::read(&after).unwrap().workflows[0]
            .nodes
            .iter()
            .all(|node| node.id != target_id));
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, connected);

        studio.authoring.nodes.workflows.selected = Some(source_id.clone());
        studio.delete_workflow_node();
        let after_source_delete = studio.session.snapshot().document;
        assert!(wf::timeline_bridges(&after_source_delete)
            .unwrap()
            .bridges
            .is_empty());
        assert!(!after_source_delete
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == bridge.layer_id));
        assert!(wf::read(&after_source_delete).unwrap().workflows[0]
            .nodes
            .iter()
            .all(|node| node.id != source_id));
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, connected);
    }

    #[test]
    fn selecting_non_bridge_bound_composition_row_edits_layer_and_undoes() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let layer = doc.composition_mut().layers.first_mut().unwrap();
        layer.name = "Moving violet".into();
        let layer_id = layer.id.clone();
        let mut workflow = wf::new_workflow("authored-bound-row", "Authored Bound Row");
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        assert!(wf::timeline_bridges(&doc).unwrap().bridges.is_empty());
        studio.replace_project(doc.clone());
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.context = workflow.id;
        // Start with no selected node. Clicking the existing layer row should
        // select its Composition Input owner on the first click.
        studio.authoring.nodes.workflows.selected = None;
        studio.authoring.nodes.workflows.selected_nodes.clear();
        studio.authoring.nodes.workflows.session = studio.session.snapshot().session_id;
        studio.ux.hover_panel = "Node Editor".into();

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let run = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| studio.node_editor(ui),
            );
            output.textures_delta.clear();
            output
        };
        let frame = run(&mut studio, vec![]);
        let row = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Moving violet" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .max_by(|left, right| left.x.total_cmp(&right.x))
            .expect("bound composition row is visible");
        let button = |pressed| egui::Event::PointerButton {
            pos: row,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(row), button(true)],
        );
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(row), button(false)],
        );
        assert_eq!(studio.selected, layer_id);
        assert_eq!(
            studio.authoring.nodes.workflows.selected.as_deref(),
            Some(target_id.as_str()),
            "the first layer-row click must also select its Composition Input owner"
        );
        let frame = run(&mut studio, vec![]);
        assert!(
            frame.shapes.iter().any(|shape| {
                matches!(
                    &shape.shape,
                    egui::Shape::Rect(rect)
                        if rect.fill == Color32::from_rgb(59, 82, 91)
                )
            }),
            "selected authored composition row should use the selected-row fill"
        );
        let labels: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        for expected in [
            "Selected composition layer",
            "Position",
            "Scale",
            "Start frame",
        ] {
            assert!(
                labels.iter().any(|label| label == expected),
                "missing {expected:?}: {labels:?}"
            );
        }
        let row_header_y = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Selected composition layer" => {
                    Some(text.pos.y)
                }
                _ => None,
            })
            .expect("selected row context is shown first in the Inspector");
        let input_placement_y = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Composition Input Placement" => {
                    Some(text.pos.y)
                }
                _ => None,
            })
            .expect("the input node's separate transform remains available");
        assert!(
            row_header_y < input_placement_y,
            "selected layer controls should precede input placement in the Inspector"
        );
        let undo_baseline = studio.session.snapshot().document;
        let selected_header_y = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Selected composition layer" => {
                    Some(text.pos.y)
                }
                _ => None,
            })
            .next()
            .unwrap();
        let position_label_y = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == "Position" && text.pos.y > selected_header_y =>
                {
                    Some(text.pos.y)
                }
                _ => None,
            })
            .min_by(f32::total_cmp)
            .unwrap();
        let x_field = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.pos.y >= position_label_y - 1.0
                        && text.pos.y < input_placement_y
                        && text.galley.text() == "X 0" =>
                {
                    Some(text.pos)
                }
                _ => None,
            })
            .min_by(|left, right| left.x.total_cmp(&right.x))
            .unwrap_or_else(|| {
                let coords: Vec<_> = frame
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) => Some((text.galley.text().to_string(), text.pos)),
                        _ => None,
                    })
                    .collect();
                panic!("compact Position X control is shown for the authored row: {coords:?}")
            });
        assert!(x_field.y < input_placement_y);
        let position_x_rects = ctx
            .data(|data| {
                data.get_temp::<Vec<Rect>>(egui::Id::new("workflow_transform_position_x_rects"))
            })
            .expect("workflow transform instrumentation records the Position X field");
        let position_x_rect = position_x_rects
            .first()
            .copied()
            .expect("selected layer Position X field rectangle should be first");
        let point = position_x_rect.center();
        let click = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(point), click(true)],
        );
        run(&mut studio, vec![click(false)]);
        run(&mut studio, vec![]);
        run(&mut studio, vec![egui::Event::Text("42".into())]);
        run(
            &mut studio,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let changed = studio.session.snapshot().document;
        assert_eq!(
            changed
                .compositions
                .iter()
                .find(|composition| composition.id == target_composition)
                .unwrap()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .unwrap()
                .position[0],
            42.0
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, undo_baseline);
    }

    #[test]
    fn inspector_exposes_clickable_disconnect_for_connected_layer_socket() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.snapshot().document;
        editor::materialize_sources(&mut doc).unwrap();
        doc.assets[0].name = "Bridge Source".into();
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("visible-unlink-ui", "Visible unlink UI");
        let mut source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        let connected =
            wf::connect_timeline_input(&doc, &workflow.id, &target_id, 0, &source_id, "Layer")
                .unwrap();
        studio.replace_project(connected.clone());
        let connected_in_session = studio.session.snapshot().document;
        let owned_layer = wf::timeline_bridges(&connected_in_session).unwrap().bridges[0]
            .layer_id
            .clone();
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.context = "visible-unlink-ui".into();
        // Start with no selected node. Clicking the connected row should select
        // its Composition Input owner on the first click.
        studio.authoring.nodes.workflows.selected = None;
        studio.authoring.nodes.workflows.selected_nodes.clear();
        studio.authoring.nodes.workflows.session = studio.session.snapshot().session_id;

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let run = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 1400.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| studio.node_editor(ui),
            );
            output.textures_delta.clear();
            output
        };
        let mut frame = run(&mut studio, vec![]);
        let owned_layer_name = connected_in_session
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == owned_layer)
            .unwrap()
            .name
            .clone();
        let layer_row = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == owned_layer_name => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .max_by(|left, right| left.x.total_cmp(&right.x))
            .expect("bound composition rows should be visible in the Composition Input inspector");
        let row_event = |pressed| egui::Event::PointerButton {
            pos: layer_row,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(layer_row), row_event(true)],
        );
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(layer_row), row_event(false)],
        );
        assert_eq!(
            studio.selected, owned_layer,
            "clicking row {owned_layer_name:?} at {layer_row:?} selected {:?}",
            studio.selected
        );
        assert_eq!(
            studio.authoring.nodes.workflows.selected.as_deref(),
            Some(target_id.as_str())
        );
        frame = run(&mut studio, vec![]);
        let inspector_labels: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        for expected in [
            "Selected composition layer",
            "Position",
            "Scale",
            "Anchor Point",
            "Start frame",
        ] {
            assert!(
                inspector_labels.iter().any(|label| label == expected),
                "missing {expected:?} after selecting a comp row; labels: {inspector_labels:?}"
            );
        }
        let unlink = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Disconnect" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .next_back()
            .unwrap_or_else(|| {
                let labels: Vec<_> = frame
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                        _ => None,
                    })
                    .collect();
                frame.textures_delta.clear();
                panic!(
                    "connected Composition Input must show visible Disconnect; labels: {labels:?}"
                )
            });
        frame.textures_delta.clear();
        let event = |pressed| egui::Event::PointerButton {
            pos: unlink,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(unlink), event(true)],
        );
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(unlink), event(false)],
        );
        assert!(
            wf::timeline_bridges(&studio.session.snapshot().document)
                .unwrap()
                .bridges
                .is_empty(),
            "status: {}",
            studio.status
        );
        studio.session.undo(studio.session.revision()).unwrap();
        let undone = studio.session.snapshot().document;
        assert_eq!(wf::timeline_bridges(&undone).unwrap().bridges.len(), 1);
        assert!(undone
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == owned_layer));
        assert!(wf::read(&undone).unwrap().workflows[0]
            .nodes
            .iter()
            .any(|node| node.id == "node-2" && node.timeline_inputs.iter().any(Option::is_some)));
    }

    #[test]
    fn editing_connected_comp_row_transform_updates_source_node_and_bridge_render() {
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("bridge-transform", "Bridge Transform");
        let mut source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        let connected = wf::connect_timeline_input(
            &doc,
            "bridge-transform",
            &target_id,
            0,
            &source_id,
            "Layer",
        )
        .unwrap();
        let bridge_before = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);

        // This is the same authored value the selected comp-row Inspector edits.
        let mut book = wf::read(&connected).unwrap();
        let source = book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == source_id)
            .unwrap();
        source.instance.offset = [37., -12.];
        source.instance.transform.scale = [1.5, 0.75];
        source.instance.transform.rotation = 23.;
        source.instance.opacity = 0.65;
        let mut updated = connected.clone();
        wf::store(&mut updated, &book).unwrap();

        let stored_source = wf::read(&updated).unwrap();
        let stored_source = stored_source.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == source_id)
            .unwrap();
        assert_eq!(stored_source.instance.offset, [37., -12.]);
        assert_eq!(stored_source.instance.transform.scale, [1.5, 0.75]);
        assert_eq!(stored_source.instance.transform.rotation, 23.);
        assert_eq!(stored_source.instance.opacity, 0.65);

        let bridge_after = wf::timeline_bridges(&updated).unwrap().bridges.remove(0);
        assert_eq!(bridge_after.layer_id, bridge_before.layer_id);
        assert_eq!(
            bridge_after.generated_composition,
            bridge_before.generated_composition
        );
        assert_ne!(
            bridge_after.source_fingerprint,
            bridge_before.source_fingerprint
        );
        let generated = updated
            .compositions
            .iter()
            .find(|composition| composition.id == bridge_after.generated_composition)
            .unwrap();
        assert!(generated.layers.iter().any(|layer| {
            layer.position == [37., -12.]
                && layer.transform.scale == [1.5, 0.75]
                && layer.transform.rotation == 23.
                && layer.opacity == 0.65
        }));
    }

    #[test]
    fn connected_comp_row_inspector_edits_source_through_numeric_field() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.snapshot().document;
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("bridge-inspector-event", "Bridge Inspector Event");
        let mut source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        let connected =
            wf::connect_timeline_input(&doc, &workflow.id, &target_id, 0, &source_id, "Layer")
                .unwrap();
        let bridge = wf::timeline_bridges(&connected).unwrap().bridges[0].clone();
        let bridge_layer_name = connected
            .compositions
            .iter()
            .find(|composition| composition.id == target_composition)
            .and_then(|composition| {
                composition
                    .layers
                    .iter()
                    .find(|layer| layer.id == bridge.layer_id)
            })
            .expect("bridge points to an existing composition layer")
            .name
            .clone();
        studio.replace_project(connected);
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.context = workflow.id;
        studio.authoring.nodes.workflows.selected = Some(target_id);
        studio.authoring.nodes.workflows.session = studio.session.snapshot().session_id;
        studio.ux.hover_panel = "Node Editor".into();

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let run = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| studio.node_editor(ui),
            );
            output.textures_delta.clear();
            output
        };

        let unselected_frame = run(&mut studio, vec![]);
        let bound_order_y = unselected_frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == "Bound composition layer order" =>
                {
                    Some(text.pos.y)
                }
                _ => None,
            })
            .expect("selected Composition Input shows its bound row list");
        let row_point = unselected_frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == bridge_layer_name.as_str()
                        && text.pos.y > bound_order_y =>
                {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("the connected layer row is visible in the bound-order list");
        let row_button = |pressed| egui::Event::PointerButton {
            pos: row_point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(row_point), row_button(true)],
        );
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(row_point), row_button(false)],
        );
        let frame = run(&mut studio, vec![]);
        assert_eq!(studio.selected, bridge.layer_id);
        let header_y = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Selected composition layer" => {
                    Some(text.pos.y)
                }
                _ => None,
            })
            .next()
            .expect("connected row selection should expose its Inspector section");
        let position_y = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == "Position" && text.pos.y > header_y =>
                {
                    Some(text.pos.y)
                }
                _ => None,
            })
            .min_by(f32::total_cmp)
            .expect("connected row should expose Position controls");
        let x_field = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == "X 0" && text.pos.y > position_y =>
                {
                    Some(text.pos)
                }
                _ => None,
            })
            .next()
            .expect("compact Position X field should be visible");
        let y_field = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == "Y 0" && text.pos.y > position_y =>
                {
                    Some(text.pos)
                }
                _ => None,
            })
            .next()
            .expect("compact Position Y field should be visible");
        assert!(
            (y_field.y - x_field.y).abs() < 2.0,
            "paired XY controls should share a row: X={x_field:?}, Y={y_field:?}"
        );
        assert!(
            y_field.x > x_field.x,
            "X should precede Y in the compact row"
        );
        let position_x_rect = ctx
            .data(|data| {
                data.get_temp::<Vec<Rect>>(egui::Id::new("workflow_transform_position_x_rects"))
                    .and_then(|rects| rects.first().copied())
            })
            .expect("workflow transform instrumentation records the Position X field");
        let point = position_x_rect.center();
        let click = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(point), click(true)],
        );
        run(&mut studio, vec![click(false)]);
        run(&mut studio, vec![]);
        run(&mut studio, vec![egui::Event::Text("37".into())]);
        run(
            &mut studio,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );

        let updated = studio.session.snapshot().document;
        let source = wf::read(&updated).unwrap().workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == source_id)
            .unwrap()
            .clone();
        assert_eq!(source.instance.offset[0], 37.);
        let refreshed = wf::timeline_bridges(&updated).unwrap().bridges[0].clone();
        assert_eq!(refreshed.connection_id, bridge.connection_id);
        assert_eq!(refreshed.layer_id, bridge.layer_id);
        assert_ne!(refreshed.source_fingerprint, bridge.source_fingerprint);
    }

    #[test]
    fn precomp_layer_modules_drag_reorders_inputs_on_the_node() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let mut workflow = wf::new_workflow("precomp-row-order", "Pre-comp Row Order");
        let mut first = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut first, &doc.assets[0].id).unwrap();
        let first_id = first.id.clone();
        workflow.nodes.push(first);
        let mut second = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut second, &doc.assets[0].id).unwrap();
        let second_id = second.id.clone();
        workflow.nodes.push(second);
        let mut precomp = wf::new_node(&workflow, "precomp");
        precomp.position = [400., 70.];
        precomp.inputs = vec![
            Some(wf::Link {
                node: first_id.clone(),
                port: "Layer".into(),
            }),
            Some(wf::Link {
                node: second_id.clone(),
                port: "Layer".into(),
            }),
        ];
        let precomp_id = precomp.id.clone();
        workflow.nodes.push(precomp);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        studio.replace_project(doc);
        let baseline = studio.session.snapshot().document;

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let canvas = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 500.));
        let button = |position, pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let run = |studio: &mut Studio, workflow: &mut wf::Workflow, events| {
            let mut action = None;
            let mut add = None;
            let mut selected_layer = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ui| {
                    studio.workflow_canvas(
                        ui,
                        workflow,
                        canvas,
                        &mut add,
                        &mut action,
                        &mut selected_layer,
                    )
                },
            );
            output.textures_delta.clear();
            action
        };
        let start = egui::pos2(490., 110.);
        let end = egui::pos2(490., 132.);
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(start), button(start, false)],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(end)],
        );
        let action = run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(end), button(end, false)],
        )
        .expect("dragging a Pre-comp module should produce a reorder action");
        assert!(matches!(
            action,
            TimelineCanvasAction::ReorderPrecomp { ref target, from: 0, to: 1 }
                if target == &precomp_id
        ));
        studio.commit_timeline_action(&workflow.id, action).unwrap();
        let updated = studio.session.snapshot().document;
        let stored = wf::read(&updated).unwrap();
        let precomp = stored.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == precomp_id)
            .unwrap();
        assert_eq!(precomp.inputs[0].as_ref().unwrap().node, second_id);
        assert_eq!(precomp.inputs[1].as_ref().unwrap().node, first_id);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, baseline);
    }

    #[test]
    fn selecting_and_dragging_connected_layer_modules_syncs_timeline_rows() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.snapshot().document;
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("reorder-layers-ui", "Reorder Layers UI");
        let mut first_source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut first_source, &doc.assets[0].id).unwrap();
        let first_source_id = first_source.id.clone();
        workflow.nodes.push(first_source);
        let mut second_source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut second_source, &doc.assets[1].id).unwrap();
        let second_source_id = second_source.id.clone();
        workflow.nodes.push(second_source);
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        target.position = [400., 70.];
        target.timeline_inputs = vec![None, None];
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        let first = wf::connect_timeline_input(
            &doc,
            &workflow.id,
            &target_id,
            0,
            &first_source_id,
            "Layer",
        )
        .unwrap();
        let connected = wf::connect_timeline_input(
            &first,
            &workflow.id,
            &target_id,
            1,
            &second_source_id,
            "Layer",
        )
        .unwrap();
        studio.replace_project(connected.clone());
        workflow = wf::read(&connected).unwrap().workflows.remove(0);

        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let canvas = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 500.));
        let button = |position, pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let run = |studio: &mut Studio, workflow: &mut wf::Workflow, events| {
            let mut action = None;
            let mut add = None;
            let mut selected_layer = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ui| {
                    studio.workflow_canvas(
                        ui,
                        workflow,
                        canvas,
                        &mut add,
                        &mut action,
                        &mut selected_layer,
                    )
                },
            );
            output.textures_delta.clear();
            (action, output.shapes, selected_layer)
        };
        // Composition Input renders the same top-to-bottom order as Timeline.
        let bridges = wf::timeline_bridges(&connected).unwrap().bridges;
        let target_node = workflow
            .nodes
            .iter()
            .find(|node| node.id == target_id)
            .unwrap();
        let rows = composition_node_rows(&connected, &workflow, target_node, &bridges);
        let bound = connected
            .compositions
            .iter()
            .find(|composition| composition.id == target_composition)
            .unwrap();
        let bridge_layer_ids: std::collections::BTreeSet<_> = bridges
            .iter()
            .map(|bridge| bridge.layer_id.as_str())
            .collect();
        let expected_reference_ids: Vec<_> = bound
            .layer_order
            .iter()
            .rev()
            .filter(|id| !bridge_layer_ids.contains(id.as_str()))
            .map(String::as_str)
            .collect();
        let actual_reference_ids: Vec<_> = rows
            .iter()
            .filter(|row| row.socket_slot.is_none())
            .filter_map(|row| row.layer_id.as_deref())
            .collect();
        assert_eq!(actual_reference_ids, expected_reference_ids);
        let actual_display_order: Vec<_> = rows
            .iter()
            .filter_map(|row| row.layer_id.as_deref())
            .collect();
        let timeline_display_order: Vec<_> =
            bound.layer_order.iter().rev().map(String::as_str).collect();
        assert_eq!(actual_display_order, timeline_display_order);
        let row_y = |slot| {
            110. + rows
                .iter()
                .position(|row| row.socket_slot == Some(slot))
                .unwrap() as f32
                * 22.
        };
        let stack_index_for_slot = |slot| {
            rows.iter()
                .find(|row| row.socket_slot == Some(slot))
                .and_then(|row| row.stack_index)
                .unwrap()
        };
        // Cancel a genuine row drag by releasing on blank canvas. A later
        // ordinary row click must not reuse the abandoned drag's source row.
        let cancelled_start = egui::pos2(490., row_y(0));
        let cancelled_drag = egui::pos2(490., row_y(0) + 8.);
        let cancelled_target = egui::pos2(490., row_y(1));
        let outside = egui::pos2(100., 450.);
        run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(cancelled_start),
                button(cancelled_start, true),
            ],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(cancelled_start),
                button(cancelled_start, false),
            ],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(cancelled_start),
                button(cancelled_start, true),
            ],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(cancelled_drag)],
        );
        assert!(studio
            .authoring
            .nodes
            .workflows
            .composition_row_drag
            .is_some());
        studio.authoring.nodes.workflows.sequencer_reorder_drag = Some((target_id.clone(), 0));
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(outside)],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(outside), button(outside, false)],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(cancelled_target),
                button(cancelled_target, true),
            ],
        );
        let (followup_action, _, _) = run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(cancelled_target),
                button(cancelled_target, false),
            ],
        );
        assert!(
            followup_action.is_none(),
            "an ordinary click after releasing a row drag outside the rows must not reorder"
        );
        assert!(studio
            .authoring
            .nodes
            .workflows
            .composition_row_drag
            .is_none());
        assert!(studio
            .authoring
            .nodes
            .workflows
            .sequencer_reorder_drag
            .is_none());

        run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(cancelled_start),
                button(cancelled_start, true),
            ],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(cancelled_drag)],
        );
        assert!(studio
            .authoring
            .nodes
            .workflows
            .composition_row_drag
            .is_some());
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(studio
            .authoring
            .nodes
            .workflows
            .composition_row_drag
            .is_none());
        let (escape_release_action, _, _) = run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(cancelled_target),
                button(cancelled_target, false),
            ],
        );
        assert!(escape_release_action.is_none());

        studio.authoring.nodes.workflows.composition_row_drag =
            Some((target_id.clone(), bridges[0].layer_id.clone()));
        studio.authoring.nodes.workflows.timeline_reorder_drag = Some((target_id.clone(), 0));
        studio.authoring.nodes.workflows.sequencer_reorder_drag = Some((target_id.clone(), 0));
        let mut action = None;
        let mut add = None;
        let mut selected_layer = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(canvas),
                focused: false,
                ..Default::default()
            },
            |ui| {
                studio.workflow_canvas(
                    ui,
                    &mut workflow,
                    canvas,
                    &mut add,
                    &mut action,
                    &mut selected_layer,
                )
            },
        );
        output.textures_delta.clear();
        assert!(studio
            .authoring
            .nodes
            .workflows
            .composition_row_drag
            .is_none());
        assert!(studio
            .authoring
            .nodes
            .workflows
            .timeline_reorder_drag
            .is_none());
        assert!(studio
            .authoring
            .nodes
            .workflows
            .sequencer_reorder_drag
            .is_none());

        // Drag the complete layer modules, away from their connection sockets.
        let start = egui::pos2(490., row_y(0));
        let end = egui::pos2(490., row_y(1));
        let first_layer = bridges[0].layer_id.clone();
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        let selected = run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(start), button(start, false)],
        )
        .2;
        assert_eq!(selected.as_deref(), Some(first_layer.as_str()));
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(end)],
        );
        let action = run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(end), button(end, false)],
        )
        .0
        .unwrap_or_else(|| {
            panic!(
                "drag did not create a reorder action; status={}",
                studio.status
            )
        });
        assert!(matches!(
            action,
            TimelineCanvasAction::Reorder { from, to, .. }
                if from == stack_index_for_slot(0) && to == stack_index_for_slot(1)
        ));
        studio.commit_timeline_action(&workflow.id, action).unwrap();
        let reordered = studio.session.snapshot().document;
        let bridges = wf::timeline_bridges(&reordered).unwrap();
        let first_layer = bridges
            .bridges
            .iter()
            .find(|bridge| bridge.source_node == first_source_id)
            .unwrap()
            .layer_id
            .clone();
        let second_layer = bridges
            .bridges
            .iter()
            .find(|bridge| bridge.source_node == second_source_id)
            .unwrap()
            .layer_id
            .clone();
        let order = &reordered.composition().layer_order;
        assert!(
            order.iter().position(|id| id == &second_layer).unwrap()
                < order.iter().position(|id| id == &first_layer).unwrap()
        );
        let target = wf::read(&reordered).unwrap();
        let target = target.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == target_id)
            .unwrap();
        assert_eq!(
            target.timeline_inputs[0].as_ref().unwrap().node,
            second_source_id
        );
        assert_eq!(
            target.timeline_inputs[1].as_ref().unwrap().node,
            first_source_id
        );

        // Existing, non-bridge layers can also be dragged across connected
        // rows, updating the same canonical composition stack.
        let reference_layer = expected_reference_ids
            .first()
            .expect("fixture should include a pre-existing composition layer");
        workflow = wf::read(&reordered).unwrap().workflows.remove(0);
        let current_bridges = wf::timeline_bridges(&reordered).unwrap().bridges;
        let current_target = workflow
            .nodes
            .iter()
            .find(|node| node.id == target_id)
            .unwrap();
        let current_rows =
            composition_node_rows(&reordered, &workflow, current_target, &current_bridges);
        let reference_row = current_rows
            .iter()
            .position(|row| row.layer_id.as_deref() == Some(reference_layer))
            .unwrap();
        let connected_row = current_rows
            .iter()
            .position(|row| row.socket_slot == Some(1))
            .unwrap();
        let reference_point = egui::pos2(490., 110. + reference_row as f32 * 22.);
        let connected_point = egui::pos2(490., 110. + connected_row as f32 * 22.);
        let before_mixed_reorder = studio.session.snapshot().document;
        run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(reference_point),
                button(reference_point, true),
            ],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(reference_point),
                button(reference_point, false),
            ],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(reference_point),
                button(reference_point, true),
            ],
        );
        run(
            &mut studio,
            &mut workflow,
            vec![egui::Event::PointerMoved(connected_point)],
        );
        let action = run(
            &mut studio,
            &mut workflow,
            vec![
                egui::Event::PointerMoved(connected_point),
                button(connected_point, false),
            ],
        )
        .0
        .expect("dragging a reference row should reorder the composition stack");
        assert!(matches!(
            action,
            TimelineCanvasAction::Reorder { from, to, .. }
                if from == current_rows[reference_row].stack_index.unwrap()
                    && to == current_rows[connected_row].stack_index.unwrap()
        ));
        studio.commit_timeline_action(&workflow.id, action).unwrap();
        let mixed_reordered = studio.session.snapshot().document;
        let order = &mixed_reordered
            .compositions
            .iter()
            .find(|composition| composition.id == target_composition)
            .unwrap()
            .layer_order;
        assert!(
            order.iter().position(|id| id == &first_layer).unwrap()
                < order.iter().position(|id| id == reference_layer).unwrap()
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before_mixed_reorder);
    }

    #[test]
    fn dragging_sequencer_inspector_rows_reorders_source_and_offset_together() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.snapshot().document;
        editor::materialize_sources(&mut doc).unwrap();
        let composition_id = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("sequencer-ui", "Sequencer UI");
        workflow.width = 8;
        workflow.height = 8;
        workflow.fps = 30;
        let mut inputs = Vec::new();
        for _ in 0..3 {
            let mut source = wf::new_node(&workflow, "composition");
            wf::bind(&doc, &mut source, &composition_id).unwrap();
            inputs.push(source.id.clone());
            workflow.nodes.push(source);
        }
        let mut sequencer = wf::new_node(&workflow, "sequencer");
        sequencer.inputs = inputs
            .iter()
            .map(|node| {
                Some(wf::Link {
                    node: node.clone(),
                    port: "Image".into(),
                })
            })
            .collect();
        sequencer.sequencer_slots[0].frame_offset = -30;
        sequencer.sequencer_slots[1].frame_offset = 15;
        let sequencer_id = sequencer.id.clone();
        workflow.nodes.push(sequencer);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        studio.replace_project(doc);
        studio.authoring.nodes.workflows.session = studio.session.snapshot().session_id;
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.context = workflow.id.clone();
        studio.authoring.nodes.workflows.selected = Some(sequencer_id.clone());
        studio.authoring.nodes.workflows.inspector_hidden = false;

        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.);
        let canvas = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100., 650.));
        let button = |position, pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let run = |studio: &mut Studio, events| {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ui| studio.node_editor(ui),
            );
            output.textures_delta.clear();
            output
        };
        let initial = run(&mut studio, vec![]);
        let row_point = |output: &egui::FullOutput, slot: usize| {
            let label = format!("↕  Slot {} ·", slot + 1);
            output.shapes.iter().find_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    text.galley
                        .text()
                        .starts_with(&label)
                        .then_some(text.pos + text.galley.size() * 0.5)
                } else {
                    None
                }
            })
        };
        let labels: Vec<_> = initial
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        let first = row_point(&initial, 0).unwrap_or_else(|| {
            panic!("first Sequencer slot should be visible; labels: {labels:?}")
        });
        let last = row_point(&initial, 2).unwrap_or_else(|| {
            panic!("third Sequencer slot should be visible; labels: {labels:?}")
        });
        let outside = egui::pos2(24., 620.);
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(first), button(first, true)],
        );
        run(&mut studio, vec![egui::Event::PointerMoved(last)]);
        assert!(studio
            .authoring
            .nodes
            .workflows
            .sequencer_reorder_drag
            .is_some());
        run(&mut studio, vec![egui::Event::PointerMoved(outside)]);
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(outside), button(outside, false)],
        );
        assert!(studio
            .authoring
            .nodes
            .workflows
            .sequencer_reorder_drag
            .is_none());
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(last), button(last, true)],
        );
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(last), button(last, false)],
        );
        let after_cancelled_drag = studio.session.snapshot().document;
        let sequencer_after_cancel = wf::read(&after_cancelled_drag).unwrap();
        let sequencer_after_cancel = sequencer_after_cancel.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == sequencer_id)
            .unwrap();
        assert_eq!(
            sequencer_after_cancel.inputs[0].as_ref().unwrap().node,
            inputs[0]
        );
        assert_eq!(
            sequencer_after_cancel.inputs[2].as_ref().unwrap().node,
            inputs[2]
        );
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(first), button(first, true)],
        );
        run(&mut studio, vec![egui::Event::PointerMoved(last)]);
        run(
            &mut studio,
            vec![egui::Event::PointerMoved(last), button(last, false)],
        );

        let stored = studio.session.snapshot().document;
        let workflow = wf::read(&stored).unwrap().workflows.remove(0);
        let sequencer = workflow
            .nodes
            .iter()
            .find(|node| node.id == sequencer_id)
            .unwrap();
        assert_eq!(sequencer.inputs[2].as_ref().unwrap().node, inputs[0]);
        assert_eq!(sequencer.sequencer_slots[2].frame_offset, -30);
        assert_eq!(sequencer.sequencer_slots[0].frame_offset, 15);
    }

    #[test]
    fn narrow_viewer_output_fields_follow_their_labels_on_one_row() {
        let ctx = egui::Context::default();
        let mut value = 640;
        let mut field = Rect::NOTHING;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(140., 80.))),
                ..Default::default()
            },
            |ui| {
                field = inspector_number_row(ui, "Width", icons::Number::new(&mut value)).rect;
            },
        );
        output.textures_delta.clear();
        let label = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Width" => {
                    Some(Rect::from_min_size(text.pos, text.galley.size()))
                }
                _ => None,
            })
            .expect("output property label");
        assert!(label.right() < field.left());
        assert!(field.y_range().contains(label.center().y));
        assert!(field.right() <= 140.);
    }

    #[test]
    fn narrow_node_inspector_keeps_transform_controls_inside_panel() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.snapshot().document;
        editor::materialize_sources(&mut doc).unwrap();
        let mut workflow = wf::new_workflow("narrow-inspector", "Narrow Inspector");
        let mut object = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut object, &doc.assets[0].id).unwrap();
        object.name = "Transform test node".into();
        let object_id = object.id.clone();
        workflow.nodes.push(object);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        studio.replace_project(doc);
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.context = workflow.id;
        studio.authoring.nodes.workflows.selected = Some(object_id);
        studio.authoring.nodes.workflows.session = studio.session.snapshot().session_id;

        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.);
        let size = egui::vec2(460., 760.);
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            },
            |ui| studio.node_editor(ui),
        );

        let inspector_left = size.x - (230_f32.min(size.x * 0.32));
        let content_left = inspector_left + 18.;
        let content_right = size.x - 6.;
        let mut labels = std::collections::BTreeMap::new();
        let mut overflow = None;
        for clipped in &output.shapes {
            if let egui::Shape::Text(text) = &clipped.shape {
                let bounds = Rect::from_min_size(text.pos, text.galley.size());
                if clipped.clip_rect.left() >= inspector_left - 1.
                    && text.pos.x >= content_left - 2.
                {
                    if bounds.right() > content_right + 0.5 {
                        overflow = Some((text.galley.text().to_owned(), bounds));
                    }
                    labels.insert(text.galley.text().to_owned(), bounds);
                }
            }
        }
        output.textures_delta.clear();
        assert!(
            overflow.is_none(),
            "Inspector text {:?} exceeded its right edge: {:?} > {content_right}",
            overflow.as_ref().map(|(label, _)| label),
            overflow.as_ref().map(|(_, bounds)| bounds)
        );
        for label in ["Inspector", "Transform", "Scale"] {
            assert!(
                labels.contains_key(label),
                "expected visible Inspector label {label:?}; got {labels:?}"
            );
        }
        let pos_x = labels["X 0"];
        let pos_y = labels["Y 0"];
        assert_eq!(pos_x.center().y, pos_y.center().y);
        assert!(pos_x.right() < pos_y.left());
    }
}

include!("node_canvas.rs");

fn wire_points(p: [egui::Pos2; 4]) -> Vec<egui::Pos2> {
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
fn wire_distance(points: &[egui::Pos2], p: egui::Pos2) -> f32 {
    points
        .windows(2)
        .map(|s| {
            let d = s[1] - s[0];
            let t = ((p - s[0]).dot(d) / d.length_sq().max(0.0001)).clamp(0., 1.);
            p.distance(s[0] + d * t)
        })
        .fold(f32::INFINITY, f32::min)
}
