use super::*;
use aetherflow_headless::document::Time;
#[cfg(test)]
use aetherflow_headless::render::Image;
use std::{
    collections::{hash_map::DefaultHasher, HashMap, VecDeque},
    hash::{Hash, Hasher},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::Duration,
};

const HISTOGRAM_BINS: usize = 256;
const CACHED_HISTOGRAMS: usize = 24;

struct HistogramRequestContext {
    session: u64,
    revision: u64,
    time: Time,
    depth: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct HistogramKey {
    session: u64,
    revision: u64,
    owner: String,
    time_num: i64,
    time_den: i64,
    width: u32,
    height: u32,
    depth: u32,
    input_hash: u64,
    selected_channel: usize,
}

#[derive(Clone, Debug)]
pub(super) enum InputSource<'a> {
    Layer {
        document: &'a Document,
        layer: &'a Layer,
        effect_index: usize,
    },
    CompositionGraph {
        document: &'a Document,
        graph: &'a aetherflow_headless::node_graph::Graph,
        node_id: &'a str,
    },
    Workflow {
        document: &'a Document,
        workflow: &'a aetherflow_headless::workflows::Workflow,
        target_node: &'a str,
        source_node: &'a str,
        source_port: &'a str,
    },
}

#[derive(Clone)]
enum OwnedInputSource {
    Layer {
        document: Document,
        layer: Box<Layer>,
    },
    CompositionGraph {
        document: Document,
        graph: aetherflow_headless::node_graph::Graph,
        node_id: String,
    },
    Workflow {
        document: Document,
        workflow: aetherflow_headless::workflows::Workflow,
        source_node: String,
        source_port: String,
    },
}

impl InputSource<'_> {
    fn owner(&self) -> String {
        match self {
            Self::Layer {
                layer,
                effect_index,
                ..
            } => format!("layer:{}:effect:{}", layer.id, effect_index),
            Self::CompositionGraph { node_id, .. } => format!("graph:{node_id}"),
            Self::Workflow {
                workflow,
                target_node,
                source_node,
                source_port,
                ..
            } => {
                format!(
                    "workflow:{}:{}:{}:{}",
                    workflow.id, target_node, source_node, source_port
                )
            }
        }
    }

    fn document(&self) -> &Document {
        match self {
            Self::Layer { document, .. }
            | Self::CompositionGraph { document, .. }
            | Self::Workflow { document, .. } => document,
        }
    }

    fn input_hash(&self) -> u64 {
        match self {
            Self::Layer {
                document,
                layer,
                effect_index,
            } => {
                let mut prefix = (*layer).clone();
                prefix.effects.truncate(*effect_index);
                let mut scoped_doc = (*document).clone();
                for candidate in &mut scoped_doc.composition_mut().layers {
                    if candidate.id == layer.id {
                        candidate.effects = prefix.effects.clone();
                    } else {
                        candidate.effects.clear();
                    }
                }
                hash_serialized(&(&scoped_doc, &prefix))
            }
            Self::CompositionGraph {
                document,
                graph,
                node_id,
            } => {
                let input_graph = graph_input_prefix(graph, node_id);
                let mut scoped_doc = (*document).clone();
                remove_active_graph(&mut scoped_doc);
                hash_serialized(&(&scoped_doc, input_graph.as_ref()))
            }
            Self::Workflow {
                document,
                workflow,
                source_node,
                source_port,
                ..
            } => {
                let mut scoped_doc = (*document).clone();
                scoped_doc
                    .extensions
                    .remove(aetherflow_headless::workflows::EXT);
                let prefix = workflow_input_prefix(workflow, source_node);
                hash_serialized(&(&scoped_doc, &prefix, source_port))
            }
        }
    }

    fn own(&self) -> OwnedInputSource {
        match self {
            Self::Layer {
                document,
                layer,
                effect_index,
            } => {
                let mut prefix = (*layer).clone();
                prefix.effects.truncate(*effect_index);
                OwnedInputSource::Layer {
                    document: (*document).clone(),
                    layer: Box::new(prefix),
                }
            }
            Self::CompositionGraph {
                document,
                graph,
                node_id,
            } => OwnedInputSource::CompositionGraph {
                document: (*document).clone(),
                graph: (*graph).clone(),
                node_id: (*node_id).to_owned(),
            },
            Self::Workflow {
                document,
                workflow,
                source_node,
                source_port,
                ..
            } => OwnedInputSource::Workflow {
                document: (*document).clone(),
                workflow: (*workflow).clone(),
                source_node: (*source_node).to_owned(),
                source_port: (*source_port).to_owned(),
            },
        }
    }
}

fn remove_active_graph(document: &mut Document) {
    let composition = document.composition().id.clone();
    let mut empty = false;
    if let Some(graphs) = document
        .extensions
        .get_mut(aetherflow_headless::node_graph::EXT)
        .and_then(serde_json::Value::as_object_mut)
    {
        graphs.remove(&composition);
        empty = graphs.is_empty();
    }
    if empty {
        document
            .extensions
            .remove(aetherflow_headless::node_graph::EXT);
    }
}

fn graph_input_prefix(
    graph: &aetherflow_headless::node_graph::Graph,
    effect_node: &str,
) -> Option<aetherflow_headless::node_graph::Graph> {
    let effect = graph
        .nodes
        .iter()
        .find(|node| node.id == effect_node && node.kind == "effect")?;
    let source = effect.source.as_deref()?;
    let mut keep = std::collections::BTreeSet::new();
    let mut pending = vec![source.to_owned()];
    while let Some(id) = pending.pop() {
        if !keep.insert(id.clone()) {
            continue;
        }
        if let Some(node) = graph.nodes.iter().find(|node| node.id == id) {
            if let Some(source) = node.source.as_deref() {
                pending.push(source.to_owned());
            }
            if let Some(source) = node.secondary.as_deref() {
                pending.push(source.to_owned());
            }
            pending.extend(
                node.layer_inputs
                    .iter()
                    .map(|binding| binding.node_id.clone()),
            );
        }
    }
    Some(aetherflow_headless::node_graph::Graph {
        enabled: graph.enabled,
        nodes: graph
            .nodes
            .iter()
            .filter(|node| keep.contains(&node.id))
            .cloned()
            .collect(),
    })
}

fn workflow_input_prefix(
    workflow: &aetherflow_headless::workflows::Workflow,
    source_node: &str,
) -> aetherflow_headless::workflows::Workflow {
    let mut keep = std::collections::BTreeSet::new();
    let mut pending = vec![source_node.to_owned()];
    while let Some(id) = pending.pop() {
        if !keep.insert(id.clone()) {
            continue;
        }
        if let Some(node) = workflow.nodes.iter().find(|node| node.id == id) {
            pending.extend(node.inputs.iter().flatten().map(|link| link.node.clone()));
            pending.extend(
                node.timeline_inputs
                    .iter()
                    .flatten()
                    .map(|link| link.node.clone()),
            );
        }
    }
    aetherflow_headless::workflows::Workflow {
        id: workflow.id.clone(),
        name: workflow.name.clone(),
        width: workflow.width,
        height: workflow.height,
        texture_resolution: workflow.texture_resolution,
        fps: workflow.fps,
        frames: workflow.frames,
        nodes: workflow
            .nodes
            .iter()
            .filter(|node| keep.contains(&node.id))
            .cloned()
            .collect(),
    }
}

fn hash_serialized(value: &impl serde::Serialize) -> u64 {
    let mut hasher = DefaultHasher::new();
    match serde_json::to_vec(value) {
        Ok(bytes) => bytes.hash(&mut hasher),
        Err(error) => error.to_string().hash(&mut hasher),
    }
    hasher.finish()
}

struct PendingHistogram {
    key: HistogramKey,
    result: Receiver<Result<Histogram, String>>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Histogram {
    pub channels: [[u64; HISTOGRAM_BINS]; 4],
    pub samples: [u64; 4],
}

impl Default for Histogram {
    fn default() -> Self {
        Self {
            channels: [[0; HISTOGRAM_BINS]; 4],
            samples: [0; 4],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum HistogramStatus {
    #[default]
    Waiting,
    Ready(Box<Histogram>),
    Failed(String),
}

#[derive(Default)]
pub(super) struct State {
    session: Option<u64>,
    selected_channel: HashMap<String, usize>,
    active_handles: std::collections::HashMap<egui::Id, HandleEdit>,
    rgb_overlay: std::collections::HashSet<egui::Id>,
    fingerprint_context: Option<(u64, u64)>,
    fingerprint_cache: HashMap<String, u64>,
    cached: VecDeque<(HistogramKey, Result<Histogram, String>)>,
    pending: Option<PendingHistogram>,
    queued: Option<(HistogramKey, OwnedInputSource, Time)>,
    gpu_disabled: bool,
}

struct HandleEdit {
    owner: egui::Id,
    session: u64,
    revision: u64,
    time: Option<Time>,
    handle: String,
    draft: aetherflow_headless::document::Effect,
}

impl State {
    pub(super) fn cancel_gpu_work(&mut self) {
        self.gpu_disabled = true;
        if let Some(pending) = self.pending.take() {
            pending
                .cancel
                .store(true, std::sync::atomic::Ordering::Release);
        }
        self.queued = None;
    }

    pub(super) fn cancel_idle_handles(&mut self, pointer_down: bool) {
        if !pointer_down {
            self.active_handles.clear();
        }
    }

    fn selected_channel(&mut self, key: &str, count: usize) -> usize {
        let selected = self.selected_channel.entry(key.to_owned()).or_default();
        *selected = (*selected).min(count.saturating_sub(1));
        *selected
    }

    fn set_selected_channel(&mut self, ui: &egui::Ui, key: &str, channel: usize) {
        self.selected_channel.insert(key.to_owned(), channel);
        ui.ctx().request_repaint();
    }

    fn apply_draft(
        &mut self,
        owner: egui::Id,
        effect: &mut aetherflow_headless::document::Effect,
        session: u64,
        revision: u64,
        time: Option<Time>,
    ) {
        let mut stale = Vec::new();
        for (id, edit) in &self.active_handles {
            if edit.owner == owner {
                if edit.session == session && edit.revision == revision && edit.time == time {
                    *effect = edit.draft.clone();
                } else {
                    stale.push(*id);
                }
            }
        }
        for id in stale {
            self.active_handles.remove(&id);
        }
    }

    #[allow(clippy::too_many_arguments)] // Captures the complete owner and edit context for a local handle draft.
    fn begin_handle(
        &mut self,
        id: egui::Id,
        owner: egui::Id,
        effect: &aetherflow_headless::document::Effect,
        session: u64,
        revision: u64,
        time: Option<Time>,
        handle: &str,
    ) {
        self.active_handles.entry(id).or_insert_with(|| HandleEdit {
            owner,
            session,
            revision,
            time,
            handle: handle.to_owned(),
            draft: effect.clone(),
        });
    }

    fn histogram(
        &mut self,
        ctx: &egui::Context,
        request: HistogramRequestContext,
        source: &InputSource<'_>,
        selected_channel: usize,
    ) -> HistogramStatus {
        if self.gpu_disabled {
            return HistogramStatus::Failed("GPU device unavailable".into());
        }
        let HistogramRequestContext {
            session,
            revision,
            time,
            depth,
        } = request;
        let owner = source.owner();
        if self.fingerprint_context != Some((session, revision)) {
            self.fingerprint_context = Some((session, revision));
            self.fingerprint_cache.clear();
            self.cached.retain(|(key, _)| key.session == session);
        }
        let input_hash = *self
            .fingerprint_cache
            .entry(owner.clone())
            .or_insert_with(|| source.input_hash());
        let document = source.document();
        let key = HistogramKey {
            session,
            revision,
            owner,
            time_num: time.num,
            time_den: time.den,
            width: document.composition().width,
            height: document.composition().height,
            depth,
            input_hash,
            selected_channel,
        };
        if let Some(index) = self.cached.iter().position(|(cached, _)| cached == &key) {
            let cached = self.cached.remove(index).unwrap();
            let status = status_from_result(cached.1.clone());
            self.cached.push_back(cached);
            return status;
        }
        if let Some(pending) = self.pending.as_ref() {
            match pending.result.try_recv() {
                Ok(result) => {
                    let completed_key = pending.key.clone();
                    let cancelled = pending.cancel.load(std::sync::atomic::Ordering::Acquire);
                    self.pending = None;
                    if cacheable_histogram_request(cancelled, completed_key.session, session) {
                        cache_histogram(&mut self.cached, completed_key, result);
                    }
                }
                Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(index) = self.cached.iter().position(|(cached, _)| cached == &key) {
            let cached = self.cached.remove(index).unwrap();
            let status = status_from_result(cached.1.clone());
            self.cached.push_back(cached);
            return status;
        }
        if let Some(pending) = &self.pending {
            if pending.key != key {
                pending
                    .cancel
                    .store(true, std::sync::atomic::Ordering::Release);
                let queue_matches = self
                    .queued
                    .as_ref()
                    .is_some_and(|(queued_key, _, _)| queued_key == &key);
                if !queue_matches {
                    self.queued = Some((key, source.own(), time));
                }
            }
            ctx.request_repaint_after(Duration::from_millis(50));
            return HistogramStatus::Waiting;
        }
        let (key, owned, render_time) = self
            .queued
            .take()
            .filter(|(queued_key, _, _)| queued_key == &key)
            .unwrap_or_else(|| (key, source.own(), time));
        let request_key = key.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let repaint = ctx.clone();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        thread::spawn(move || {
            let result = render_input_gpu(&owned, render_time, &request_key, &worker_cancel);
            let _ = tx.send(result);
            repaint.request_repaint();
        });
        self.pending = Some(PendingHistogram {
            key,
            result: rx,
            cancel,
        });
        ctx.request_repaint_after(Duration::from_millis(50));
        HistogramStatus::Waiting
    }

    pub(super) fn reset_for_session(&mut self, session: u64) {
        if self.session != Some(session) {
            self.session = Some(session);
            self.fingerprint_context = None;
            self.fingerprint_cache.clear();
            self.cached.clear();
            self.selected_channel.clear();
            self.rgb_overlay.clear();
            self.active_handles.clear();
            self.queued = None;
            if let Some(pending) = &self.pending {
                pending
                    .cancel
                    .store(true, std::sync::atomic::Ordering::Release);
            }
        }
        // Do not drop a receiver while its worker is still rendering: that would
        // allow rapid session switches to start an unbounded number of workers.
        // The next histogram() call replaces the single queued request instead.
        if self.pending.is_none() {
            self.queued = None;
        }
    }
}

fn cache_histogram(
    cache: &mut VecDeque<(HistogramKey, Result<Histogram, String>)>,
    key: HistogramKey,
    result: Result<Histogram, String>,
) {
    if let Some(index) = cache.iter().position(|(cached, _)| cached == &key) {
        cache.remove(index);
    }
    cache.push_back((key, result));
    while cache.len() > CACHED_HISTOGRAMS {
        cache.pop_front();
    }
}

fn cacheable_histogram_request(
    cancelled: bool,
    request_session: u64,
    current_session: u64,
) -> bool {
    !cancelled && request_session == current_session
}

fn status_from_result(result: Result<Histogram, String>) -> HistogramStatus {
    match result {
        Ok(histogram) => HistogramStatus::Ready(Box::new(histogram)),
        Err(error) => HistogramStatus::Failed(error),
    }
}

fn render_input_gpu(
    source: &OwnedInputSource,
    time: Time,
    key: &HistogramKey,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<Histogram, String> {
    if cancelled.load(std::sync::atomic::Ordering::Acquire) {
        return Err("Histogram request cancelled".into());
    }
    let check_cancelled = || cancelled.load(std::sync::atomic::Ordering::Acquire);
    let frame = match source {
        OwnedInputSource::Layer { document, layer } => {
            aetherflow_headless::render::effect_input_gpu_cancelable(
                document,
                layer,
                time,
                0,
                &check_cancelled,
            )
        }
        OwnedInputSource::CompositionGraph {
            document,
            graph,
            node_id,
        } => aetherflow_headless::node_graph::effect_input_gpu_cancelable(
            document,
            graph,
            node_id,
            time,
            &check_cancelled,
        ),
        OwnedInputSource::Workflow {
            document,
            workflow,
            source_node,
            source_port,
        } => aetherflow_headless::workflows::evaluate_image_branch_gpu_cancelable(
            document,
            workflow,
            source_node,
            source_port,
            time,
            &check_cancelled,
        )
        .map_err(|message| {
            aetherflow_headless::error("GPU_UNSUPPORTED", "histogram input", &message)
        }),
    }
    .map_err(|error| format!("Input histogram unavailable: {error}"))?;
    if check_cancelled() {
        return Err("Histogram request cancelled".into());
    }
    let channel = match key.selected_channel {
        1 => aetherflow_headless::gpu_histogram::HistogramChannel::Red,
        2 => aetherflow_headless::gpu_histogram::HistogramChannel::Green,
        3 => aetherflow_headless::gpu_histogram::HistogramChannel::Blue,
        4 => aetherflow_headless::gpu_histogram::HistogramChannel::Alpha,
        _ => aetherflow_headless::gpu_histogram::HistogramChannel::Master,
    };
    let gpu_key = aetherflow_headless::gpu_histogram::HistogramKey {
        session_id: key.session,
        revision: key.revision,
        owner: key.owner.clone(),
        time: frame.time(),
        width: frame.width(),
        height: frame.height(),
        depth: frame.depth(),
        effect_identity: key.input_hash,
        channel,
    };
    let result = aetherflow_headless::gpu_histogram::compute(
        &frame,
        gpu_key,
        aetherflow_headless::gpu_histogram::TransparentRgbPolicy::Ignore,
        cancelled,
    )
    .map_err(|error| format!("Input histogram unavailable: {error}"))?;
    Ok(Histogram {
        channels: result.channels,
        samples: result.samples,
    })
}

#[cfg(test)]
pub(super) fn histogram_reference(image: &Image) -> Result<Histogram, String> {
    let expected = (image.width as usize)
        .checked_mul(image.height as usize)
        .ok_or_else(|| "Image dimensions overflow the histogram limit".to_owned())?;
    if image.width == 0 || image.height == 0 || image.pixels.len() != expected {
        return Err("Input image is empty or malformed".into());
    }
    let mut result = Histogram::default();
    for pixel in &image.pixels {
        let alpha = pixel[3];
        if !alpha.is_finite() || !(0.0..=1.0).contains(&alpha) {
            continue;
        }
        let alpha_bin = histogram_bin(alpha as f64);
        result.channels[3][alpha_bin] += 1;
        result.samples[3] += 1;
        if alpha <= f32::EPSILON {
            continue;
        }
        for (channel, component) in pixel.iter().take(3).enumerate() {
            let straight = component / alpha;
            if !straight.is_finite() {
                continue;
            }
            let bin = histogram_bin(straight as f64);
            result.channels[channel][bin] += 1;
            result.samples[channel] += 1;
        }
    }
    Ok(result)
}

#[cfg(test)]
fn histogram_bin(value: f64) -> usize {
    (value.clamp(0.0, 1.0) * (HISTOGRAM_BINS - 1) as f64).round() as usize
}

pub(super) fn channel_selector(
    ui: &mut egui::Ui,
    state: &mut State,
    key: &str,
    labels: &[&str],
) -> usize {
    let mut selected = state.selected_channel(key, labels.len());
    ui.horizontal_wrapped(|ui| {
        for (index, label) in labels.iter().enumerate() {
            if ui.selectable_label(selected == index, *label).clicked() {
                selected = index;
                state.set_selected_channel(ui, key, index);
            }
        }
    });
    selected
}

#[allow(clippy::too_many_arguments)] // Shared inspector entry point carries source, time, and animation-lane context.
pub(super) fn show(
    ui: &mut egui::Ui,
    state: &mut State,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
    time: Option<Time>,
    timeline_width: Option<f32>,
    lane: &mut Option<super::workspace::EffectLaneDraw<'_>>,
    source: Option<InputSource<'_>>,
    session: u64,
    revision: u64,
    depth: u32,
) {
    state.reset_for_session(session);
    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        state
            .active_handles
            .retain(|_, edit| edit.owner != identity);
    }
    state.apply_draft(identity, effect, session, revision, time);
    let selection_key = source.as_ref().map_or_else(
        || format!("{session}:{}:{identity:?}", effect.kind),
        |source| format!("{session}:{}:{}", effect.kind, source.owner()),
    );
    match effect.kind.as_str() {
        "studio.aetherflow.levels" => draw_levels(
            ui,
            state,
            effect,
            changed,
            identity,
            time,
            timeline_width,
            lane,
            source,
            session,
            revision,
            depth,
            &selection_key,
        ),
        "studio.aetherflow.hue-saturation" => draw_hue_saturation(
            ui,
            state,
            effect,
            changed,
            identity,
            time,
            timeline_width,
            lane,
            source,
            session,
            revision,
            depth,
            &selection_key,
        ),
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)] // Keeps Levels fields and histogram context on one shared parameter path.
fn draw_levels(
    ui: &mut egui::Ui,
    state: &mut State,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
    time: Option<Time>,
    timeline_width: Option<f32>,
    lane: &mut Option<super::workspace::EffectLaneDraw<'_>>,
    source: Option<InputSource<'_>>,
    session: u64,
    revision: u64,
    depth: u32,
    selection_key: &str,
) {
    let channels = ["RGB", "R", "G", "B", "A"];
    let selected = channel_selector(ui, state, selection_key, &channels);
    let prefix = ["rgb", "red", "green", "blue", "alpha"][selected];
    let overlay_key = egui::Id::new(("levels-rgb-overlay", selection_key));
    let mut overlay = state.rgb_overlay.contains(&overlay_key);
    if ui.checkbox(&mut overlay, "RGB overlay").changed() {
        if overlay {
            state.rgb_overlay.insert(overlay_key);
        } else {
            state.rgb_overlay.remove(&overlay_key);
        }
    }
    draw_histogram(
        ui,
        state,
        identity.with((prefix, "levels-hist")),
        source.clone(),
        session,
        revision,
        time,
        depth,
        selected,
        overlay,
    );
    let display_scale = if depth <= 16 { 255.0 } else { 1.0 };
    let endpoint_range = if prefix == "alpha" {
        (0.0, 1.0)
    } else {
        (-16.0, 16.0)
    };
    let endpoint_default = (0.0, 1.0);
    let specs = [
        (
            "Input Black",
            "InputBlack",
            endpoint_default.0,
            endpoint_range.0,
            endpoint_range.1,
            false,
            display_scale,
        ),
        (
            "Input White",
            "InputWhite",
            endpoint_default.1,
            endpoint_range.0,
            endpoint_range.1,
            false,
            display_scale,
        ),
        ("Gamma", "Gamma", 1.0, 0.01, 10.0, false, 1.0),
        (
            "Output Black",
            "OutputBlack",
            endpoint_default.0,
            endpoint_range.0,
            endpoint_range.1,
            false,
            display_scale,
        ),
        (
            "Output White",
            "OutputWhite",
            endpoint_default.1,
            endpoint_range.0,
            endpoint_range.1,
            false,
            display_scale,
        ),
    ];
    for (label, suffix, default, min, max, integer, scale) in specs {
        let property = format!("{prefix}{suffix}");
        draw_field(
            ui,
            effect,
            changed,
            identity.with(&property),
            &property,
            label,
            default,
            min,
            max,
            integer,
            scale,
            time,
            timeline_width,
            lane,
        );
    }
    for (label, suffix) in [("Clip Black", "ClipBlack"), ("Clip White", "ClipWhite")] {
        let property = format!("{prefix}{suffix}");
        draw_field(
            ui,
            effect,
            changed,
            identity.with(&property),
            &property,
            label,
            1.0,
            0.0,
            1.0,
            true,
            1.0,
            time,
            timeline_width,
            lane,
        );
    }
    if ui
        .small_button("Reset channel")
        .on_hover_text("Restore this channel's Levels defaults and remove its animation keys")
        .clicked()
    {
        for (_, suffix, default, _, _, _, _) in specs {
            let property = format!("{prefix}{suffix}");
            effect.animation.remove(&property);
            effect.params.insert(property, default);
        }
        for suffix in ["ClipBlack", "ClipWhite"] {
            let property = format!("{prefix}{suffix}");
            effect.animation.remove(&property);
            effect.params.insert(property, 1.0);
        }
        *changed = true;
    }
    draw_levels_handles(
        ui,
        state,
        effect,
        changed,
        identity.with(prefix),
        identity,
        prefix,
        time,
        endpoint_range,
        session,
        revision,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_field(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    _identity: egui::Id,
    property: &str,
    label: &str,
    default: f64,
    minimum: f64,
    maximum: f64,
    integer: bool,
    display_scale: f64,
    time: Option<Time>,
    timeline_width: Option<f32>,
    lane: &mut Option<super::workspace::EffectLaneDraw<'_>>,
) {
    super::workspace::effect_parameter_field_at_time_with_lane_scale(
        ui,
        effect,
        changed,
        property,
        label,
        default,
        minimum,
        maximum,
        integer,
        time,
        timeline_width,
        lane,
        display_scale,
    );
}

#[allow(clippy::too_many_arguments)] // Keeps Hue/Saturation fields and lane context on one shared parameter path.
fn draw_hue_saturation(
    ui: &mut egui::Ui,
    state: &mut State,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
    time: Option<Time>,
    timeline_width: Option<f32>,
    lane: &mut Option<super::workspace::EffectLaneDraw<'_>>,
    source: Option<InputSource<'_>>,
    session: u64,
    revision: u64,
    depth: u32,
    selection_key: &str,
) {
    let _ = (source, session, depth);
    let amount = time.map_or_else(
        || effect.amount,
        |time| aetherflow_headless::effects::animated(effect, time).amount,
    );
    draw_hue_spectrum(ui, "Source", 0.0);
    draw_hue_spectrum(ui, "Adjusted", amount / 360.0);
    let colorized = time.map_or_else(
        || effect.params.get("colorize").copied().unwrap_or(0.0),
        |time| {
            aetherflow_headless::effects::animated(effect, time)
                .params
                .get("colorize")
                .copied()
                .unwrap_or(0.0)
        },
    ) >= 0.5;
    ui.add_enabled_ui(!colorized, |ui| {
        let groups = [
            "Master", "Reds", "Yellows", "Greens", "Cyans", "Blues", "Magentas",
        ];
        let selected = channel_selector(ui, state, selection_key, &groups);
        if selected == 0 {
            for (property, label, default, min, max) in [
                ("amount", "Hue", 0.0, -180.0, 180.0),
                ("saturation", "Saturation", 0.0, -100.0, 100.0),
                ("lightness", "Lightness", 0.0, -100.0, 100.0),
            ] {
                if property == "amount" {
                    draw_amount_field(ui, effect, changed, label, time, timeline_width, lane);
                } else {
                    draw_field(
                        ui,
                        effect,
                        changed,
                        identity.with(property),
                        property,
                        label,
                        default,
                        min,
                        max,
                        false,
                        1.0,
                        time,
                        timeline_width,
                        lane,
                    );
                }
            }
        } else {
            let prefix = ["", "red", "yellow", "green", "cyan", "blue", "magenta"][selected];
            draw_hue_range_bar(
                ui,
                state,
                effect,
                changed,
                identity,
                identity.with(prefix),
                prefix,
                time,
                session,
                revision,
            );
            for (suffix, label, default, min, max) in [
                ("Hue", "Hue", 0.0, -180.0, 180.0),
                ("Saturation", "Saturation", 0.0, -100.0, 100.0),
                ("Lightness", "Lightness", 0.0, -100.0, 100.0),
                (
                    "Center",
                    "Center",
                    [0.0, 0.0, 60.0, 120.0, 180.0, 240.0, 300.0][selected],
                    0.0,
                    360.0,
                ),
                ("Width", "Width", 30.0, 0.0, 360.0),
                ("FeatherLeft", "Feather left", 30.0, 0.0, 180.0),
                ("FeatherRight", "Feather right", 30.0, 0.0, 180.0),
            ] {
                let property = format!("{prefix}{suffix}");
                draw_field(
                    ui,
                    effect,
                    changed,
                    identity.with(&property),
                    &property,
                    label,
                    default,
                    min,
                    max,
                    false,
                    1.0,
                    time,
                    timeline_width,
                    lane,
                );
            }
        }
    });
    egui::CollapsingHeader::new("Colorize")
        .id_salt(identity.with("colorize"))
        .default_open(false)
        .show(ui, |ui| {
            draw_field(
                ui,
                effect,
                changed,
                identity.with("colorize"),
                "colorize",
                "Enable",
                0.0,
                0.0,
                1.0,
                true,
                1.0,
                time,
                timeline_width,
                lane,
            );
            for (property, label, default, min, max) in [
                ("colorizeHue", "Hue", 0.0, 0.0, 360.0),
                ("colorizeSaturation", "Saturation", 25.0, 0.0, 100.0),
                ("colorizeLightness", "Lightness", 0.0, -100.0, 100.0),
            ] {
                draw_field(
                    ui,
                    effect,
                    changed,
                    identity.with(property),
                    property,
                    label,
                    default,
                    min,
                    max,
                    false,
                    1.0,
                    time,
                    timeline_width,
                    lane,
                );
            }
        });
}

fn draw_amount_field(
    ui: &mut egui::Ui,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    label: &str,
    time: Option<Time>,
    timeline_width: Option<f32>,
    lane: &mut Option<super::workspace::EffectLaneDraw<'_>>,
) {
    let sampled = time.map_or(effect.amount, |time| {
        aetherflow_headless::effects::animated(effect, time).amount
    });
    let has_track = effect.animation.contains_key("amount");
    let key_exists = time.is_some_and(|time| {
        effect
            .animation
            .get("amount")
            .is_some_and(|track| track.keys.iter().any(|key| key.time == time))
    });
    let changed_cell = std::cell::Cell::new(*changed);
    super::workspace::effect_number_row_with_lane_leading(
        ui,
        (label, "amount"),
        effect,
        timeline_width,
        lane,
        |ui, effect| {
            if let Some(time) = time {
                if super::workspace::effect_numeric_key_button(
                    ui, effect, "amount", label, time, key_exists, sampled,
                ) {
                    changed_cell.set(true);
                }
            }
        },
        |ui, effect| {
            let mut value = sampled;
            let number = super::icons::Number::new(&mut value)
                .range(aetherflow_headless::effects::range(&effect.kind))
                .speed(0.1);
            let response = if timeline_width.is_some() {
                ui.add_sized(
                    [ui.available_width().max(1.0), ui.spacing().interact_size.y],
                    number,
                )
            } else {
                ui.add(number)
            };
            if response.changed() {
                if let (true, Some(time)) = (has_track, time) {
                    super::workspace::set_effect_numeric_key(
                        effect,
                        "amount",
                        time,
                        serde_json::json!(value),
                    );
                } else {
                    effect.amount = value;
                }
                changed_cell.set(true);
            }
        },
    );
    *changed = changed_cell.get();
}

fn draw_hue_spectrum(ui: &mut egui::Ui, label: &str, shift: f64) {
    let available = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(available, 15.0), egui::Sense::hover());
    ui.painter().text(
        rect.left_top(),
        egui::Align2::LEFT_TOP,
        label,
        egui::FontId::proportional(8.0),
        egui::Color32::WHITE,
    );
    let spectrum = egui::Rect::from_min_max(
        egui::pos2(rect.left(), rect.top() + 9.0),
        rect.right_bottom(),
    );
    for index in 0..96 {
        let left = spectrum.left() + spectrum.width() * index as f32 / 96.0;
        let right = spectrum.left() + spectrum.width() * (index + 1) as f32 / 96.0;
        let hue = ((index as f64 / 96.0 + shift).rem_euclid(1.0)) as f32;
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(left, spectrum.top()),
                egui::pos2(right, spectrum.bottom()),
            ),
            0.0,
            egui::Color32::from(egui::ecolor::Hsva::new(hue, 1.0, 0.85, 1.0)),
        );
    }
}

fn histogram_series(
    histogram: &Histogram,
    selected_channel: usize,
    overlay_rgb: bool,
) -> Vec<([u64; HISTOGRAM_BINS], egui::Color32)> {
    let rgb = [
        egui::Color32::LIGHT_RED,
        egui::Color32::LIGHT_GREEN,
        egui::Color32::LIGHT_BLUE,
    ];
    if selected_channel == 4 {
        return vec![(histogram.channels[3], egui::Color32::GRAY)];
    }
    if selected_channel == 0 && overlay_rgb {
        return (0..3)
            .map(|channel| (histogram.channels[channel], rgb[channel]))
            .collect();
    }
    if selected_channel == 0 {
        let mut combined = [0u64; HISTOGRAM_BINS];
        for channel in 0..3 {
            for (bin, count) in combined.iter_mut().zip(histogram.channels[channel]) {
                *bin = (*bin).saturating_add(count);
            }
        }
        return vec![(combined, egui::Color32::GRAY)];
    }
    let channel = (selected_channel - 1).min(2);
    vec![(histogram.channels[channel], rgb[channel])]
}

#[allow(clippy::too_many_arguments)] // All values define one revision-scoped input histogram request.
fn draw_histogram(
    ui: &mut egui::Ui,
    state: &mut State,
    _identity: egui::Id,
    source: Option<InputSource<'_>>,
    session: u64,
    revision: u64,
    time: Option<Time>,
    depth: u32,
    selected_channel: usize,
    overlay_rgb: bool,
) {
    let status = source.map_or(
        HistogramStatus::Failed("Input unavailable".into()),
        |source| {
            state.histogram(
                ui.ctx(),
                HistogramRequestContext {
                    session,
                    revision,
                    time: time.unwrap_or(Time { num: 0, den: 1 }),
                    depth,
                },
                &source,
                selected_channel,
            )
        },
    );
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 62.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, egui::Color32::from_gray(30));
    match status {
        HistogramStatus::Waiting => {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Waiting for input",
                egui::FontId::proportional(11.0),
                egui::Color32::GRAY,
            );
        }
        HistogramStatus::Failed(_) => {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Input histogram unavailable",
                egui::FontId::proportional(11.0),
                egui::Color32::GRAY,
            );
        }
        HistogramStatus::Ready(histogram) => {
            for (counts, color) in histogram_series(&histogram, selected_channel, overlay_rgb) {
                let maximum = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
                for (index, count) in counts.iter().enumerate() {
                    let x = rect.left() + index as f32 / HISTOGRAM_BINS as f32 * rect.width();
                    let h = (*count as f32 / maximum) * (rect.height() - 4.0);
                    painter.line_segment(
                        [
                            egui::pos2(x, rect.bottom() - 2.0),
                            egui::pos2(x, rect.bottom() - 2.0 - h),
                        ],
                        egui::Stroke::new(1.0, color),
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_levels_handles(
    ui: &mut egui::Ui,
    state: &mut State,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
    owner: egui::Id,
    prefix: &str,
    time: Option<Time>,
    endpoint_range: (f64, f64),
    session: u64,
    revision: u64,
) {
    let (input_black, gamma, input_white, output_black, output_white) =
        sampled_levels_handle_values(effect, prefix, time);
    ui.small("Input");
    let (input_rect, input_response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 30.0),
        egui::Sense::click_and_drag(),
    );
    draw_levels_handle_row(
        ui,
        state,
        effect,
        changed,
        identity.with("input"),
        owner,
        prefix,
        time,
        input_rect,
        input_response,
        endpoint_range,
        &[
            ("InputBlack", input_black),
            ("Gamma", gamma),
            ("InputWhite", input_white),
        ],
        session,
        revision,
    );
    ui.small("Output");
    let (output_rect, output_response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 26.0),
        egui::Sense::click_and_drag(),
    );
    draw_levels_handle_row(
        ui,
        state,
        effect,
        changed,
        identity.with("output"),
        owner,
        prefix,
        time,
        output_rect,
        output_response,
        endpoint_range,
        &[("OutputBlack", output_black), ("OutputWhite", output_white)],
        session,
        revision,
    );
}

fn sampled_levels_handle_values(
    effect: &aetherflow_headless::document::Effect,
    prefix: &str,
    time: Option<Time>,
) -> (f64, f64, f64, f64, f64) {
    let sampled = time.map(|time| aetherflow_headless::effects::animated(effect, time));
    let effect = sampled.as_ref().unwrap_or(effect);
    let read = |suffix: &str| {
        aetherflow_headless::effects::parameter(effect, &format!("{prefix}{suffix}"))
    };
    (
        read("InputBlack"),
        read("Gamma"),
        read("InputWhite"),
        read("OutputBlack"),
        read("OutputWhite"),
    )
}

fn levels_gamma_handle_value(black: f64, white: f64, gamma: f64) -> f64 {
    if (white - black).abs() > f64::EPSILON {
        black + (white - black) * 0.5_f64.powf(gamma)
    } else {
        black
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_levels_handle_row(
    ui: &mut egui::Ui,
    state: &mut State,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    identity: egui::Id,
    owner: egui::Id,
    prefix: &str,
    time: Option<Time>,
    rect: egui::Rect,
    response: egui::Response,
    range: (f64, f64),
    specs: &[(&str, f64)],
    session: u64,
    revision: u64,
) {
    let painter = ui.painter_at(rect);
    let input_bar = specs.iter().any(|(name, _)| *name == "Gamma");
    #[cfg(test)]
    if input_bar{ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("r62-levels-input-handle-proof"),rect));}
    let black_name = if input_bar {
        "InputBlack"
    } else {
        "OutputBlack"
    };
    let white_name = if input_bar {
        "InputWhite"
    } else {
        "OutputWhite"
    };
    let black = specs
        .iter()
        .find(|(name, _)| *name == black_name)
        .map_or(0.0, |(_, value)| *value);
    let white = specs
        .iter()
        .find(|(name, _)| *name == white_name)
        .map_or(1.0, |(_, value)| *value);
    let gamma = specs
        .iter()
        .find(|(name, _)| *name == "Gamma")
        .map_or(1.0, |(_, value)| *value);
    if input_bar {
        painter.rect_filled(rect, 2.0, egui::Color32::from_gray(36));
    } else {
        const STRIPS: usize = 64;
        for index in 0..STRIPS {
            let t = index as f64 / (STRIPS - 1) as f64;
            let value = (black + (white - black) * t).clamp(0.0, 1.0);
            let shade = (value * 255.0).round() as u8;
            let left = rect.left() + rect.width() * index as f32 / STRIPS as f32;
            let right = rect.left() + rect.width() * (index + 1) as f32 / STRIPS as f32;
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(left, rect.top()),
                    egui::pos2(right, rect.bottom()),
                ),
                0.0,
                egui::Color32::from_gray(shade),
            );
        }
    }
    let display_x = |value: f64| rect.left() + rect.width() * value.clamp(0.0, 1.0) as f32;
    let gamma_x = levels_gamma_handle_value(black, white, gamma);
    let positions: Vec<(&str, egui::Pos2)> = specs
        .iter()
        .map(|(name, value)| {
            let x = match *name {
                "InputBlack" | "OutputBlack" | "InputWhite" | "OutputWhite" => *value,
                "Gamma" => gamma_x,
                _ => *value,
            };
            (*name, egui::pos2(display_x(x), rect.center().y))
        })
        .collect();
    let mut active = state
        .active_handles
        .get(&identity)
        .map(|edit| edit.handle.clone());
    if response.drag_started() {
        let pointer = ui
            .input(|input| input.pointer.press_origin())
            .or_else(|| response.interact_pointer_pos());
        if let Some(pointer) = pointer {
            let pos = egui::pos2(pointer.x, pointer.y);
            if let Some((name, _)) = positions
                .iter()
                .min_by(|a, b| a.1.distance(pos).total_cmp(&b.1.distance(pos)))
            {
                state.begin_handle(identity, owner, effect, session, revision, time, name);
                active = Some((*name).to_owned());
            }
        }
    }
    if response.dragged() {
        if let (Some(pointer), Some(name)) = (response.interact_pointer_pos(), active) {
            let x = ((pointer.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) as f64;
            let value = if name == "Gamma" {
                let normalized = if (white - black).abs() > f64::EPSILON {
                    ((x - black) / (white - black)).clamp(0.001, 0.999)
                } else {
                    0.5_f64.powf(gamma)
                };
                (normalized.ln() / 0.5_f64.ln()).clamp(0.01, 10.0)
            } else {
                x
            };
            let property = format!("{prefix}{name}");
            set_value(effect, &property, time, value);
            // The Node Editor can reuse its exact source-free numeric draft
            // for this real Levels handle; other effect/owner routes retain
            // their existing draft/commit behavior.
            if ui.input(|i|i.pointer.primary_down()){
                ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("native-graph-numeric-drag-parameter"),property.clone()));
            }
            if let Some(edit) = state.active_handles.get_mut(&identity) {
                edit.draft = effect.clone();
            }
        }
    }
    if response.drag_stopped() && state.active_handles.remove(&identity).is_some() {
        *changed = true;
    }
    for (name, position) in positions {
        let color = match name {
            "InputBlack" | "OutputBlack" => egui::Color32::BLACK,
            "Gamma" => egui::Color32::from_gray(160),
            _ => egui::Color32::WHITE,
        };
        let size = 6.0;
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(position.x, rect.top() + 2.0),
                egui::pos2(position.x - size, rect.top() + 12.0),
                egui::pos2(position.x + size, rect.top() + 12.0),
            ],
            color,
            egui::Stroke::new(1.0, egui::Color32::from_gray(20)),
        ));
    }
    let _ = range;
}

#[allow(clippy::too_many_arguments)] // Carries sampled values and draft identity for this range-bar gesture.
fn draw_hue_range_bar(
    ui: &mut egui::Ui,
    state: &mut State,
    effect: &mut aetherflow_headless::document::Effect,
    changed: &mut bool,
    owner: egui::Id,
    identity: egui::Id,
    prefix: &str,
    time: Option<Time>,
    session: u64,
    revision: u64,
) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 22.0),
        egui::Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    for i in 0..64 {
        let x0 = rect.left() + rect.width() * i as f32 / 64.0;
        let x1 = rect.left() + rect.width() * (i + 1) as f32 / 64.0;
        painter.rect_filled(
            egui::Rect::from_min_max(egui::pos2(x0, rect.top()), egui::pos2(x1, rect.bottom())),
            0.0,
            egui::Color32::from(egui::ecolor::Hsva::new(i as f32 / 64.0, 1.0, 0.8, 1.0)),
        );
    }
    let center_key = format!("{prefix}Center");
    let width_key = format!("{prefix}Width");
    let left_key = format!("{prefix}FeatherLeft");
    let right_key = format!("{prefix}FeatherRight");
    let value = |key: &str, fallback| {
        time.map_or_else(
            || effect.params.get(key).copied().unwrap_or(fallback),
            |time| {
                aetherflow_headless::effects::animated(effect, time)
                    .params
                    .get(key)
                    .copied()
                    .unwrap_or(fallback)
            },
        )
    };
    let center = value(&center_key, 0.0) / 360.0;
    let width = value(&width_key, 30.0) / 360.0;
    let left = value(&left_key, 30.0) / 360.0;
    let right = value(&right_key, 30.0) / 360.0;
    let handle_positions = [
        ("Center", center.rem_euclid(1.0)),
        ("Width", (center + width / 2.0).rem_euclid(1.0)),
        ("FeatherLeft", (center - width / 2.0 - left).rem_euclid(1.0)),
        (
            "FeatherRight",
            (center + width / 2.0 + right).rem_euclid(1.0),
        ),
    ];
    let mut active = state
        .active_handles
        .get(&identity)
        .map(|edit| edit.handle.clone());
    if response.drag_started() {
        let pointer = ui
            .input(|input| input.pointer.press_origin())
            .or_else(|| response.interact_pointer_pos());
        if let Some(pointer) = pointer {
            let x = (pointer.x - rect.left()) / rect.width().max(1.0);
            if let Some((name, _)) = handle_positions
                .iter()
                .min_by(|a, b| (a.1 - x as f64).abs().total_cmp(&(b.1 - x as f64).abs()))
            {
                state.begin_handle(identity, owner, effect, session, revision, time, name);
                active = Some((*name).to_owned());
            }
        }
    }
    if response.dragged() {
        if let (Some(pointer), Some(active)) = (response.interact_pointer_pos(), active) {
            let x = ((pointer.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) as f64;
            let (key, value) = match active.as_str() {
                "Center" => (&center_key, x * 360.0),
                "Width" => (&width_key, hue_width_from_pointer(center, x)),
                "FeatherLeft" => (
                    &left_key,
                    ((center - x).rem_euclid(1.0) * 360.0 - width * 180.0).clamp(0.0, 180.0),
                ),
                _ => (
                    &right_key,
                    ((x - center).rem_euclid(1.0) * 360.0 - width * 180.0).clamp(0.0, 180.0),
                ),
            };
            set_value(effect, key, time, value);
            if let Some(edit) = state.active_handles.get_mut(&identity) {
                edit.draft = effect.clone();
            }
        }
    }
    if response.drag_stopped() && state.active_handles.remove(&identity).is_some() {
        *changed = true;
    }
    for (_, position) in handle_positions {
        let x = rect.left() + rect.width() * position as f32;
        painter.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            egui::Stroke::new(2.0, egui::Color32::WHITE),
        );
    }
}

fn set_value(
    effect: &mut aetherflow_headless::document::Effect,
    property: &str,
    time: Option<Time>,
    value: f64,
) {
    if let Some(time) = time.filter(|_| effect.animation.contains_key(property)) {
        super::workspace::set_effect_numeric_key(effect, property, time, serde_json::json!(value));
    } else {
        effect.params.insert(property.to_owned(), value);
    }
}

fn hue_width_from_pointer(center: f64, pointer: f64) -> f64 {
    ((pointer - center).rem_euclid(1.0) * 720.0).clamp(0.0, 360.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_loss_cancels_pending_histogram_and_disables_new_gpu_requests() {
        let mut state = State::default();
        let key = HistogramKey {
            session: 1,
            revision: 2,
            owner: "test input".into(),
            time_num: 0,
            time_den: 1,
            width: 16,
            height: 9,
            depth: 8,
            input_hash: 0,
            selected_channel: 0,
        };
        let (tx, result) = mpsc::sync_channel(1);
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        state.pending = Some(PendingHistogram {
            key,
            result,
            cancel: cancel.clone(),
        });
        state.queued = None;
        drop(tx);

        state.cancel_gpu_work();

        assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
        assert!(state.pending.is_none());
        assert!(state.queued.is_none());
        assert!(state.gpu_disabled);
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn histogram_counts_alpha_including_transparent_and_unpremultiplies_rgb() {
        let image = Image {
            role: Default::default(),
            width: 2,
            height: 1,
            time: Time { num: 0, den: 1 },
            pixels: vec![[0.5, 0.0, 0.0, 0.5], [0.0, 1.0, 0.0, 0.0]],
        };
        let bins = histogram_reference(&image).unwrap();
        assert_eq!(bins.samples[0], 1);
        assert_eq!(bins.channels[0][255], 1);
        assert_eq!(bins.samples[1], 1);
        assert_eq!(bins.channels[1][0], 1);
        assert_eq!(bins.samples[3], 2);
        assert_eq!(bins.channels[3][0], 1);
        assert_eq!(bins.channels[3][128], 1);
    }

    #[test]
    fn histogram_selectors_map_rgb_alpha_and_composite_bins_exactly() {
        let mut histogram = Histogram::default();
        histogram.channels[0][10] = 2;
        histogram.channels[1][20] = 3;
        histogram.channels[2][30] = 5;
        histogram.channels[3][40] = 7;

        assert_eq!(histogram_series(&histogram, 1, false)[0].0[10], 2);
        assert_eq!(histogram_series(&histogram, 2, false)[0].0[20], 3);
        assert_eq!(histogram_series(&histogram, 3, false)[0].0[30], 5);
        let master = histogram_series(&histogram, 0, false);
        assert_eq!(master.len(), 1);
        assert_eq!(master[0].0[10], 2);
        assert_eq!(master[0].0[20], 3);
        assert_eq!(master[0].0[30], 5);
        let overlay = histogram_series(&histogram, 0, true);
        assert_eq!(overlay.len(), 3);
        assert_eq!(overlay[1].0[20], 3);
        for selected in 0..=3 {
            let alpha = histogram_series(&histogram, selected, true);
            assert!(alpha.iter().all(|(bins, _)| bins[40] == 0));
        }
        assert_eq!(histogram_series(&histogram, 4, true)[0].0[40], 7);
    }

    #[test]
    fn sparse_levels_handles_use_effect_defaults_not_display_bounds() {
        let mut effect = aetherflow_headless::effects::default_effect("studio.aetherflow.levels");
        effect.params.clear();

        let (input_black, gamma, input_white, output_black, output_white) =
            sampled_levels_handle_values(&effect, "rgb", None);

        assert_eq!(input_black, 0.0);
        assert_eq!(gamma, 1.0);
        assert_eq!(input_white, 1.0);
        assert_eq!(output_black, 0.0);
        assert_eq!(output_white, 1.0);
        assert_eq!(
            levels_gamma_handle_value(input_black, input_white, gamma),
            0.5
        );
    }

    #[test]
    fn cancelled_histogram_results_are_never_cached_as_failures() {
        assert!(!cacheable_histogram_request(true, 4, 4));
        assert!(!cacheable_histogram_request(false, 4, 5));
        assert!(cacheable_histogram_request(false, 4, 4));
    }

    #[test]
    fn levels_and_hue_saturation_controls_fit_narrow_and_wide_panels() {
        fn draw(
            ctx: &egui::Context,
            effect: &mut aetherflow_headless::document::Effect,
            state: &mut State,
            identity: egui::Id,
            width: f32,
            events: Vec<egui::Event>,
        ) -> egui::FullOutput {
            let mut changed = false;
            let mut lane = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 520.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(width);
                    show(
                        ui,
                        state,
                        effect,
                        &mut changed,
                        identity,
                        None,
                        None,
                        &mut lane,
                        None,
                        7,
                        3,
                        32,
                    );
                },
            );
            output.textures_delta.clear();
            output
        }

        fn texts(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_string(),
                        egui::Rect::from_min_size(text.pos, text.galley.size()),
                    )),
                    _ => None,
                })
                .collect()
        }

        for (width_index, width) in [180.0, 260.0, 400.0].into_iter().enumerate() {
            let mut levels =
                aetherflow_headless::effects::default_effect("studio.aetherflow.levels");
            let mut levels_state = State::default();
            levels_state.reset_for_session(7);
            let levels_id = egui::Id::new(("levels-width", width_index));
            levels_state
                .selected_channel
                .insert(format!("7:{}:{levels_id:?}", levels.kind), 1);
            let level_output = draw(
                &egui::Context::default(),
                &mut levels,
                &mut levels_state,
                levels_id,
                width,
                Vec::new(),
            );
            let level_text = texts(&level_output);
            assert!(level_text.iter().any(|(text, _)| text == "Input Black"));
            assert!(level_text.iter().any(|(text, _)| text == "Gamma"));
            assert!(level_text.iter().any(|(text, _)| text == "Clip Black"));
            assert!(level_text
                .iter()
                .all(|(_, rect)| { rect.left() >= -1.0 && rect.right() <= width + 1.0 }));

            let mut hue =
                aetherflow_headless::effects::default_effect("studio.aetherflow.hue-saturation");
            let mut hue_state = State::default();
            hue_state.reset_for_session(7);
            let hue_id = egui::Id::new(("hue-width", width_index));
            hue_state
                .selected_channel
                .insert(format!("7:{}:{hue_id:?}", hue.kind), 1);
            let ctx = egui::Context::default();
            let initial = draw(&ctx, &mut hue, &mut hue_state, hue_id, width, Vec::new());
            let colorize = texts(&initial)
                .into_iter()
                .find_map(|(text, rect)| (text == "Colorize").then_some(rect.center()))
                .expect("Colorize group is visible");
            for pressed in [true, false] {
                let _ = draw(
                    &ctx,
                    &mut hue,
                    &mut hue_state,
                    hue_id,
                    width,
                    vec![
                        egui::Event::PointerMoved(colorize),
                        button(colorize, pressed),
                    ],
                );
            }
            let hue_output = draw(&ctx, &mut hue, &mut hue_state, hue_id, width, Vec::new());
            let hue_text = texts(&hue_output);
            assert!(hue_text.iter().any(|(text, _)| text == "Center"));
            assert!(hue_text.iter().any(|(text, _)| text == "Feather left"));
            assert!(hue_text.iter().any(|(text, _)| text == "Enable"));
            assert!(hue_text
                .iter()
                .all(|(_, rect)| { rect.left() >= -1.0 && rect.right() <= width + 1.0 }));
        }
    }

    #[test]
    fn handle_draft_is_discarded_when_sample_time_changes() {
        let mut state = State::default();
        let mut effect = aetherflow_headless::effects::default_effect("studio.aetherflow.levels");
        let original = effect.clone();
        let owner = egui::Id::new("time-change-owner");
        let handle = egui::Id::new("time-change-handle");
        let start = Time::new(1, 24).unwrap();
        let next = Time::new(2, 24).unwrap();
        state.begin_handle(handle, owner, &effect, 4, 9, Some(start), "Gamma");
        effect.params.insert("rgbGamma".into(), 2.0);
        state.active_handles.get_mut(&handle).unwrap().draft = effect.clone();

        effect = original.clone();
        state.apply_draft(owner, &mut effect, 4, 9, Some(next));
        assert_eq!(effect, original);
        assert!(state.active_handles.is_empty());
    }

    #[test]
    fn gamma_triangle_drag_uses_midpoint_log_mapping_and_commits_on_release() {
        let ctx = egui::Context::default();
        let mut effect = aetherflow_headless::effects::default_effect("studio.aetherflow.levels");
        effect.params.insert("rgbInputBlack".into(), 0.0);
        effect.params.insert("rgbInputWhite".into(), 1.0);
        effect.params.insert("rgbGamma".into(), 1.0);
        let mut state = State::default();
        let identity = egui::Id::new("levels-gamma-drag");
        let time = Time::new(0, 1).unwrap();
        let size = egui::vec2(260.0, 30.0);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 80.0));

        let frame = |events: Vec<egui::Event>,
                     state: &mut State,
                     effect: &mut aetherflow_headless::document::Effect| {
            let mut changed = false;
            let mut row = egui::Rect::NOTHING;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    state.apply_draft(identity, effect, 1, 1, Some(time));
                    let (rect, response) =
                        ui.allocate_exact_size(size, egui::Sense::click_and_drag());
                    row = rect;
                    draw_levels_handle_row(
                        ui,
                        state,
                        effect,
                        &mut changed,
                        identity,
                        identity,
                        "rgb",
                        Some(time),
                        rect,
                        response,
                        (0.0, 1.0),
                        &[("InputBlack", 0.0), ("Gamma", 1.0), ("InputWhite", 1.0)],
                        1,
                        1,
                    );
                },
            );
            output.textures_delta.clear();
            (row, changed)
        };

        let (row, _) = frame(vec![], &mut state, &mut effect);
        let origin = egui::pos2(row.left() + row.width() * 0.5, row.center().y);
        let target = egui::pos2(row.left() + row.width() * 0.25, row.center().y);
        let (_, changed) = frame(
            vec![egui::Event::PointerMoved(origin), button(origin, true)],
            &mut state,
            &mut effect,
        );
        assert!(!changed);
        let (_, changed) = frame(
            vec![egui::Event::PointerMoved(target)],
            &mut state,
            &mut effect,
        );
        assert!(!changed, "a handle drag stays a local draft until release");
        assert!((effect.params["rgbGamma"] - 2.0).abs() < 1e-9);
        let (_, changed) = frame(vec![button(target, false)], &mut state, &mut effect);
        assert!(changed, "release commits one edit");
        assert!((effect.params["rgbGamma"] - 2.0).abs() < 1e-9);
        assert!(state.active_handles.is_empty());
    }

    #[test]
    fn levels_clip_key_button_creates_a_valid_hold_track() {
        let ctx = egui::Context::default();
        let mut effect = aetherflow_headless::effects::default_effect("studio.aetherflow.levels");
        let time = Time::new(3, 24).unwrap();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 80.0));
        let mut lane = None;
        let mut changed = false;
        let draw = |ui: &mut egui::Ui,
                    effect: &mut aetherflow_headless::document::Effect,
                    changed: &mut bool,
                    lane: &mut Option<super::workspace::EffectLaneDraw<'_>>| {
            draw_field(
                ui,
                effect,
                changed,
                egui::Id::new("levels-clip-key").with("rgbClipBlack"),
                "rgbClipBlack",
                "Clip black",
                1.0,
                0.0,
                1.0,
                true,
                1.0,
                Some(time),
                None,
                lane,
            );
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| draw(ui, &mut effect, &mut changed, &mut lane),
        );
        let key_rects = ctx.data(|data| {
            data.get_temp::<Vec<egui::Rect>>(egui::Id::new("compact_transform_key_rects"))
                .unwrap_or_default()
        });
        output.textures_delta.clear();
        let diamond = key_rects
            .last()
            .expect("the key toggle response is recorded")
            .center();
        for pressed in [true, false] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![egui::Event::PointerMoved(diamond), button(diamond, pressed)],
                    ..Default::default()
                },
                |ui| draw(ui, &mut effect, &mut changed, &mut lane),
            );
            output.textures_delta.clear();
        }
        assert!(changed);
        let track = effect
            .animation
            .get("rgbClipBlack")
            .expect("key track created");
        assert_eq!(track.interpolation, "hold");
        assert_eq!(track.keys[0].time, time);
        assert_eq!(track.keys[0].value.as_f64(), Some(1.0));
        assert!(aetherflow_headless::effects::valid_animation(&effect));
    }

    #[test]
    fn hue_width_handle_keeps_the_long_arc_and_amount_key_targets_effect_amount() {
        assert!((hue_width_from_pointer(0.1, 0.475) - 270.0).abs() < 1e-9);

        let ctx = egui::Context::default();
        let mut effect =
            aetherflow_headless::effects::default_effect("studio.aetherflow.hue-saturation");
        let time = Time::new(2, 24).unwrap();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 80.0));
        let mut lane = None;
        let mut changed = false;
        let draw = |ui: &mut egui::Ui,
                    effect: &mut aetherflow_headless::document::Effect,
                    changed: &mut bool,
                    lane: &mut Option<super::workspace::EffectLaneDraw<'_>>| {
            draw_amount_field(ui, effect, changed, "Hue", Some(time), None, lane);
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| draw(ui, &mut effect, &mut changed, &mut lane),
        );
        let key_rects = ctx.data(|data| {
            data.get_temp::<Vec<egui::Rect>>(egui::Id::new("compact_transform_key_rects"))
                .unwrap_or_default()
        });
        output.textures_delta.clear();
        let diamond = key_rects
            .last()
            .map(egui::Rect::center)
            .or_else(|| {
                output
                    .shapes
                    .iter()
                    .find_map(|clipped| match &clipped.shape {
                        egui::Shape::Text(text) if text.galley.text() == "◇" => {
                            Some(text.pos + text.galley.size() * 0.5)
                        }
                        _ => None,
                    })
            })
            .expect("the Hue key toggle is visible");
        for pressed in [true, false] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![egui::Event::PointerMoved(diamond), button(diamond, pressed)],
                    ..Default::default()
                },
                |ui| draw(ui, &mut effect, &mut changed, &mut lane),
            );
            output.textures_delta.clear();
        }
        assert!(changed);
        assert_eq!(
            effect.animation["amount"].keys[0].value,
            serde_json::json!(0.0)
        );
        assert!(!effect.params.contains_key("amount"));
        assert_eq!(effect.amount, 0.0);
    }
}
