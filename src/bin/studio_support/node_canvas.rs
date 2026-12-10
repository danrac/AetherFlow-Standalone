// Dedicated workflow viewer. Only gesture drafts and display caches live here.
/// The same frame routine used by the live NodeCanvas request path. Timestamp
/// readback is opt-in because it synchronizes the queue.
pub(super) fn render_node_canvas_preview_frame(
    doc: &aetherflow_headless::document::Document,
    time: aetherflow_headless::document::Time,
    divisor: u32,
    display_extent: [u32; 2],
    cancelled: &dyn Fn() -> bool,
) -> Result<
    (
        Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
        super::PreviewWorkerReport,
    ),
    String,
> {
    use std::time::Instant;

    let divisor = divisor.max(1);
    let total_started = Instant::now();
    let resource_context = aetherflow_headless::gpu_context::shared().ok();
    let resource_baseline = resource_context
        .as_ref()
        .and_then(|context| context.reset_gpu_resource_high_water().ok());
    let (timestamp_scope, pass_timestamp_scope, timestamp_capability, pass_timestamp_capability) =
        if std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_some() {
            let context =
                aetherflow_headless::gpu_context::shared().map_err(|error| error.to_string())?;
            let queue_status = context.queue_timestamp_status();
            let pass_status = context.pass_timestamp_status();
            (
                context
                    .begin_gpu_queue_timestamp_scope()
                    .map_err(|error| error.to_string())?,
                context
                    .begin_gpu_pass_timestamp_scope()
                    .map_err(|error| error.to_string())?,
                queue_status,
                pass_status,
            )
        } else {
            (None, None, "disabled", "disabled")
        };
    aetherflow_headless::gpu_effects::clear_reports();
    aetherflow_headless::gpu_particles::clear_reports();
    aetherflow_headless::gpu_graph_ops::clear_dispatch_reports();
    aetherflow_headless::gpu_compositor::clear_canvas_extent_reports();
    aetherflow_headless::media::reset_gpu_media_source_counters();
    aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(
        std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_some(),
    );
    aetherflow_headless::render::reset_gpu_vector_frame_cache_stats();
    let source_counters_before = aetherflow_headless::media::gpu_media_source_counters();
    let render_started = Instant::now();
    let frame =
        aetherflow_headless::render::at_time_gpu_preview_cancelable(doc, time, divisor, cancelled)
            .map_err(|error| error.to_string())?;
    let render_wall_ms = render_started.elapsed().as_secs_f64() * 1000.0;
    let mask_rasterization =
        aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();
    let source_counters = aetherflow_headless::media::gpu_media_source_counters();
    let target = [
        doc.composition().width.div_ceil(divisor),
        doc.composition().height.div_ceil(divisor),
    ];
    let display_started = Instant::now();
    let display_extent = [
        display_extent[0].clamp(1, frame.width()),
        display_extent[1].clamp(1, frame.height()),
    ];
    let display = aetherflow_headless::gpu_display::prepare_canvas_sized(
        &frame,
        display_extent[0],
        display_extent[1],
        cancelled,
    )
    .map_err(|error| error.to_string())?;
    let display_wall_ms = display_started.elapsed().as_secs_f64() * 1000.0;
    let pass_timestamp_report = match pass_timestamp_scope {
        Some(scope) => scope.finish().map_err(|error| error.to_string())?,
        None => aetherflow_headless::gpu_context::GpuPassTimestampReport::default(),
    };
    let gpu_queue_ms = match timestamp_scope {
        Some(scope) => Some(scope.finish().map_err(|error| error.to_string())?),
        None => None,
    };
    let frame_bytes = u64::from(frame.width()) * u64::from(frame.height()) * 16;
    let display_bytes = u64::from(display.width()) * u64::from(display.height()) * 4;
    let effect_reports = aetherflow_headless::gpu_effects::take_reports();
    let particle_reports = aetherflow_headless::gpu_particles::take_reports();
    let graph_reports = aetherflow_headless::gpu_graph_ops::take_dispatch_reports();
    let canvas_extents = aetherflow_headless::gpu_compositor::take_canvas_extent_reports();
    let effect_stage_wall_ms = effect_reports
        .iter()
        .map(|report| report.elapsed_ms)
        .sum::<f64>();
    let gpu_timing = match (std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS"), gpu_queue_ms) {
        (None, _) => "disabled".to_owned(),
        (Some(_), Some(milliseconds)) => format!("{milliseconds:.3}ms queue interval"),
        (Some(_), None) => format!("unavailable ({timestamp_capability})"),
    };
    let pass_gpu_timing = if std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_none() {
        "disabled".to_owned()
    } else if pass_timestamp_capability == "enabled" {
        format!(
            "{} pass samples, {} dropped",
            pass_timestamp_report.samples.len(),
            pass_timestamp_report.dropped
        )
    } else {
        format!("unavailable ({pass_timestamp_capability})")
    };
    let resource_usage = resource_context
        .as_ref()
        .and_then(|context| context.gpu_resource_usage().ok());
    let resource_fields = match (resource_baseline, resource_usage) {
        (Some(baseline), Some(current)) => (
            "shared-device interval of live wrapper-owned texture descriptor bytes (format+mips); concurrent requests contribute; excludes unwrapped textures, queue-retained resources after wrapper drop, and driver residency; transient admission reservations reported separately and may overlap".to_owned(),
            baseline.tracked_textures.current_bytes,
            current.tracked_textures.current_bytes,
            current.tracked_textures.peak_bytes,
            current.tracked_textures
                .peak_bytes
                .saturating_sub(baseline.tracked_textures.current_bytes),
            current.tracked_textures.tracked_texture_count,
            baseline.transient_reservations.current_bytes,
            current.transient_reservations.current_bytes,
            current.transient_reservations.peak_bytes,
            current.transient_reservations
                .peak_bytes
                .saturating_sub(baseline.transient_reservations.current_bytes),
            current.transient_reservations.reservation_count,
        ),
        _ => (
            "unavailable".to_owned(),
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ),
    };
    let status = format!(
        "node-canvas target {}×{} · render {:.2}ms · display {:.2}ms · total {:.2}ms · queue GPU {} · per-pass GPU {} · logical frame lower bound {}B + display {}B",
        target[0],
        target[1],
        render_wall_ms,
        display_wall_ms,
        total_started.elapsed().as_secs_f64() * 1000.0,
        gpu_timing,
        pass_gpu_timing,
        frame_bytes,
        display_bytes,
    );
    let telemetry = super::PreviewWorkerTelemetry {
        target_extent: target,
        display_extent: [display.width(), display.height()],
        source_frame_reused: false,
        graph_dispatches: graph_reports
            .iter()
            .map(|report| super::PreviewGraphDispatchTelemetry {
                width: report.width,
                height: report.height,
                mode: report.mode,
            })
            .collect(),
        canvas_extents: canvas_extents
            .iter()
            .map(|&(width, height)| [width, height])
            .collect(),
        effect_dispatches: effect_reports
            .iter()
            .map(|report| super::PreviewEffectDispatchTelemetry {
                extent: [report.width, report.height],
                effects: report.effects.clone(),
                effect_passes: report.effect_passes,
                precision_passes: report.precision_passes,
                upload_bytes: report.upload_bytes,
                readback_bytes: report.readback_bytes,
                completion_waited: report.completion_waited,
                elapsed_ms: report.elapsed_ms,
            })
            .collect(),
        particle_dispatches: particle_reports
            .iter()
            .map(|report| super::PreviewParticleDispatchTelemetry {
                effect_id: report.effect_id.clone(),
                particle_count: report.particle_count,
                effect_passes: report.effect_passes,
                precision_passes: report.precision_passes,
                upload_bytes: report.upload_bytes,
                readback_bytes: report.readback_bytes,
                elapsed_ms: report.elapsed_ms,
            })
            .collect(),
        render_wall_ms,
        display_wall_ms,
        effect_stage_wall_ms,
        total_wall_ms: total_started.elapsed().as_secs_f64() * 1000.0,
        gpu_queue_interval_ms: gpu_queue_ms,
        gpu_timestamp_status: gpu_timing,
        gpu_pass_timings: pass_timestamp_report
            .samples
            .into_iter()
            .map(|sample| super::PreviewGpuPassTiming {
                label: sample.label,
                elapsed_ms: sample.elapsed_ms,
            })
            .collect(),
        gpu_pass_timestamps_dropped: pass_timestamp_report.dropped,
        gpu_pass_timestamp_status: if std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_none() {
            "disabled".to_owned()
        } else if pass_timestamp_capability == "enabled" {
            "enabled".to_owned()
        } else {
            format!("unavailable ({pass_timestamp_capability})")
        },
        mask_rasterization,
        source: super::PreviewSourceTelemetry {
            image_decode_cache_hits: source_counters.image_decode_cache_hits,
            image_decode_cache_misses: source_counters.image_decode_cache_misses,
            decoded_image_bytes: source_counters.decoded_image_bytes,
            image_decode_time_us: source_counters.image_decode_time_us,
            video_decode_calls: source_counters.video_decode_calls,
            video_decode_cache_hits: source_counters
                .video_decode_cache_hits
                .saturating_sub(source_counters_before.video_decode_cache_hits),
            video_decode_cache_misses: source_counters
                .video_decode_cache_misses
                .saturating_sub(source_counters_before.video_decode_cache_misses),
            decoded_video_bytes: source_counters.decoded_video_bytes,
            video_frame_decode_time_us: source_counters.video_frame_decode_time_us,
            native_artwork_renders: source_counters.native_artwork_renders,
            helper_transfer_bytes: source_counters.helper_transfer_bytes,
            imported_vector_frame_cache_hits: aetherflow_headless::render::gpu_vector_frame_cache_stats().hits,
            imported_vector_frame_cache_misses: aetherflow_headless::render::gpu_vector_frame_cache_stats().misses,
            gpu_upload_cache_and_queue_bytes: "unavailable: gpu_media does not expose upload-cache hit/miss or queue-byte counters".to_owned(),
        },
        logical_frame_bytes: frame_bytes,
        display_bytes,
        resource_accounting_scope: resource_fields.0,
        tracked_texture_baseline_bytes: resource_fields.1,
        tracked_texture_current_bytes: resource_fields.2,
        tracked_texture_peak_bytes: resource_fields.3,
        tracked_texture_peak_delta_bytes: resource_fields.4,
        tracked_texture_count: resource_fields.5,
        transient_reservation_baseline_bytes: resource_fields.6,
        transient_reservation_current_bytes: resource_fields.7,
        transient_reservation_peak_bytes: resource_fields.8,
        transient_reservation_peak_delta_bytes: resource_fields.9,
        transient_reservation_count: resource_fields.10,
    };
    Ok((
        Arc::new(display),
        super::PreviewWorkerReport { status, telemetry },
    ))
}

type PendingCanvasPreview = mpsc::Receiver<(
    String,
    Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>,
)>;

#[derive(Default)]
struct CanvasState {
    cache: preview::Cache,
    cache_scene: String,
    pending_frame: i64,
    zoom: f32,
    display_extent: [u32; 2],
    workflow: String,
    playback: Option<(std::time::Instant, i64)>,
    pan: egui::Vec2,
    texture: Option<egui::TextureId>,
    requested: String,
    pending_scene: String,
    pending_work_scope: String,
    pending: Option<PendingCanvasPreview>,
    pending_cancel: Option<Arc<AtomicBool>>,
    displayed_frame: Option<i64>,
    drag: Option<CanvasDrag>,
    selected: std::collections::BTreeSet<String>,
    primary_seen: Option<String>,
    marquee: Option<CanvasMarquee>,
    workflow_book_cache: WorkflowBookCache,
    preview_build_cache: PreviewBuildCache,
}
impl CanvasState {
    fn cache_scope(&mut self, scene: &str) {
        if self.cache_scene != scene {
            if let Some(cancel) = self.pending_cancel.take() {
                cancel.store(true, Ordering::Release);
            }
            self.pending = None;
            self.pending_work_scope.clear();
            self.cache.purge();
            self.cache.set_budget(256);
            self.cache_scene = scene.into();
            self.requested.clear();
            self.displayed_frame = None;
        }
    }

    fn cancel_pending(&mut self) {
        if let Some(cancel) = self.pending_cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        self.pending = None;
        self.pending_work_scope.clear();
    }

    fn cancel_for_route_exit(&mut self) {
        self.cancel_pending();
        self.requested.clear();
    }
}

#[derive(Default)]
struct WorkflowBookCache {
    key: Option<(u64, u64)>,
    value: Option<Result<Arc<wf::Book>, String>>,
}
impl WorkflowBookCache {
    fn get_or_load(
        &mut self,
        key: (u64, u64),
        load: impl FnOnce() -> Result<wf::Book, String>,
    ) -> Result<Arc<wf::Book>, String> {
        if self.key != Some(key) || self.value.is_none() {
            let book = load().map(Arc::new);
            self.key = Some(key);
            self.value = Some(book);
        }
        self.value.as_ref().unwrap().clone()
    }
}

#[derive(Default)]
struct PreviewBuildCache {
    key: String,
    value: Option<Result<Arc<PreviewBuild>, String>>,
}
struct PreviewBuild {
    workflow: wf::Workflow,
    document: aetherflow_headless::document::Document,
}
impl PreviewBuildCache {
    fn get_or_build(
        &mut self,
        key: String,
        build: impl FnOnce() -> Result<PreviewBuild, String>,
    ) -> Result<Arc<PreviewBuild>, String> {
        if self.key != key || self.value.is_none() {
            self.key = key;
            self.value = Some(build().map(Arc::new));
        }
        self.value.as_ref().unwrap().clone()
    }
}
struct CanvasMarquee {
    revision: u64,
    origin: egui::Pos2,
    initial: std::collections::BTreeSet<String>,
    primary: Option<String>,
    additive: bool,
    subtract: bool,
}
struct CanvasDrag {
    revision: u64,
    book: wf::Book,
    node: String,
    origin: egui::Pos2,
    initial: wf::Instance,
    pivot: egui::Pos2,
    mode: u8,
    members: Vec<(String, wf::Instance)>,
}
fn smart_viewer_uses_node(mode: ux::SmartViewerMode, focus: &str) -> bool {
    match mode {
        ux::SmartViewerMode::Auto => focus == "Node Editor",
        ux::SmartViewerMode::Timeline => false,
        ux::SmartViewerMode::NodeEditor => true,
    }
}

fn paint_transparency_background(
    painter: &egui::Painter,
    image_rect: Rect,
    scale: f32,
    solid: Option<[u8; 3]>,
) {
    let clip = image_rect.intersect(painter.clip_rect());
    if !clip.is_positive() {
        return;
    }
    if let Some([r, g, b]) = solid {
        painter.rect_filled(clip, 0., Color32::from_rgb(r, g, b));
    } else {
        let tile = (16. * scale).max(1.);
        let first_x = ((clip.left() - image_rect.left()) / tile).floor() as i32;
        let first_y = ((clip.top() - image_rect.top()) / tile).floor() as i32;
        let last_x = ((clip.right() - image_rect.left()) / tile).ceil() as i32;
        let last_y = ((clip.bottom() - image_rect.top()) / tile).ceil() as i32;
        for y in first_y..last_y {
            for x in first_x..last_x {
                let value = if (x + y).rem_euclid(2) == 0 { 97 } else { 118 };
                let cell = Rect::from_min_size(
                    image_rect.min + egui::vec2(x as f32, y as f32) * tile,
                    egui::vec2(tile, tile),
                )
                .intersect(clip);
                painter.rect_filled(cell, 0., Color32::from_gray(value));
            }
        }
    }
    painter.rect_stroke(
        clip,
        0.,
        egui::Stroke::new(1., Color32::from_gray(150)),
        egui::StrokeKind::Inside,
    );
}
fn preview_output(
    workflow: &wf::Workflow,
    selected_comp: Option<&str>,
) -> Option<(wf::Workflow, String)> {
    let mut preview = workflow.clone();
    if let Some(source) = selected_comp.filter(|id| {
        workflow
            .nodes
            .iter()
            .any(|node| node.id == *id && node.kind == "composition")
    }) {
        let id = if let Some(viewer) = preview
            .nodes
            .iter_mut()
            .find(|node| node.kind == "image_output")
        {
            viewer.inputs[0] = Some(wf::Link {
                node: source.into(),
                port: "Layer".into(),
            });
            viewer.id.clone()
        } else {
            if preview.nodes.len() >= 64 {
                return None;
            }
            let mut viewer = wf::new_node(&preview, "image_output");
            viewer.name = "Viewer".into();
            viewer.inputs[0] = Some(wf::Link {
                node: source.into(),
                port: "Layer".into(),
            });
            let id = viewer.id.clone();
            preview.nodes.push(viewer);
            id
        };
        Some((preview, id))
    } else {
        let id = workflow
            .nodes
            .iter()
            .find(|node| node.kind == "image_output")?
            .id
            .clone();
        Some((preview, id))
    }
}
fn preview_output_id(workflow: &wf::Workflow, selected_comp: Option<&str>) -> Option<String> {
    if selected_comp.is_some_and(|id| {
        workflow
            .nodes
            .iter()
            .any(|node| node.id == id && node.kind == "composition")
    }) {
        return workflow
            .nodes
            .iter()
            .find(|node| node.kind == "image_output")
            .map(|node| node.id.clone())
            .or_else(|| {
                (workflow.nodes.len() < 64).then(|| wf::new_node(workflow, "image_output").id)
            });
    }
    workflow
        .nodes
        .iter()
        .find(|node| node.kind == "image_output")
        .map(|node| node.id.clone())
}
fn ensure_viewer(w: &mut wf::Workflow) {
    if !w.nodes.iter().any(|n| n.kind == "image_output") && w.nodes.len() < 64 {
        let mut viewer = wf::new_node(w, "image_output");
        viewer.name = "Viewer".into();
        w.nodes.push(viewer);
    }
}
fn canvas_source_order(
    w: &wf::Workflow,
    id: &str,
    out: &mut Vec<String>,
    depth: usize,
    frame: i64,
    seen: &mut std::collections::BTreeSet<String>,
) {
    if depth > 64 || !seen.insert(id.into()) {
        return;
    }
    let Some(n) = w.nodes.iter().find(|n| n.id == id) else {
        return;
    };
    if n.kind == "object" || n.kind == "composition" {
        out.push(n.id.clone());
    }
    if n.kind == "sequence" {
        let mut cursor = 0i64;
        for (i, (segment, link)) in n.segments.iter().zip(&n.inputs).enumerate() {
            if i > 0 {
                cursor -= n.overlap_frames as i64;
            }
            let end = cursor + segment.frames as i64;
            if frame >= cursor && frame < end {
                if let Some(link) = link {
                    canvas_source_order(w, &link.node, out, depth + 1, frame, seen);
                }
            }
            cursor = end;
        }
    } else {
        for link in n.inputs.iter().flatten() {
            canvas_source_order(w, &link.node, out, depth + 1, frame, seen);
        }
    }
}
impl Studio {
    pub(super) fn smart_viewer_is_node(&self) -> bool {
        self.ramp_pick_viewer.unwrap_or_else(|| {
            self.authoring.live_layer.is_none()
                && smart_viewer_uses_node(self.ux.prefs.smart_viewer_mode, &self.ux.viewer_focus)
        })
    }

    pub(super) fn cancel_node_canvas_pending_for_route_exit(&mut self) {
        self.authoring
            .nodes
            .workflows
            .canvas_state
            .cancel_for_route_exit();
    }

    #[cfg(test)]
    pub(super) fn node_viewer_playing(&self) -> bool {
        self.authoring.nodes.workflows.canvas_state.playback.is_some()
    }

    pub(super) fn toggle_node_viewer_playback(&mut self) {
        let workflow = &mut self.authoring.nodes.workflows;
        let state = &mut workflow.canvas_state;
        if state.playback.take().is_none() {
            state.playback = Some((std::time::Instant::now(), workflow.preview_frame));
        }
    }

    pub(super) fn smart_viewer_canvas_focused(&self) -> bool {
        self.smart_viewer_is_node() && self.ux.hover_panel == "Composition"
    }

    fn selected_workflow_node_ids(
        &self,
        workflow: &wf::Workflow,
    ) -> std::collections::BTreeSet<String> {
        let state = &self.authoring.nodes.workflows;
        let mut selected: std::collections::BTreeSet<String> = state
            .selected_nodes
            .iter()
            .filter(|id| workflow.nodes.iter().any(|node| &node.id == *id))
            .cloned()
            .collect();
        if selected.is_empty() {
            if let Some(id) = &state.selected {
                if workflow.nodes.iter().any(|node| &node.id == id) {
                    selected.insert(id.clone());
                }
            }
        }
        if self.smart_viewer_canvas_focused()
            && self.authoring.nodes.workflows.canvas_state.workflow == workflow.id
        {
            let canvas = &self.authoring.nodes.workflows.canvas_state.selected;
            if !canvas.is_empty() {
                selected = canvas
                    .iter()
                    .filter(|id| workflow.nodes.iter().any(|node| &node.id == *id))
                    .cloned()
                    .collect();
            }
        }
        selected
    }

    pub(super) fn copy_workflow_nodes(&mut self) {
        if self.authoring.nodes.workflows.legacy {
            return;
        }
        let snapshot = self.session.snapshot();
        let Ok(book) = wf::read(&snapshot.document) else {
            return;
        };
        let Some(workflow) = book
            .workflows
            .iter()
            .find(|workflow| workflow.id == self.authoring.nodes.workflows.active)
        else {
            return;
        };
        let selected = self.selected_workflow_node_ids(workflow);
        if selected.is_empty() {
            self.status = "Select one or more nodes to copy".into();
            return;
        }
        let nodes = workflow
            .nodes
            .iter()
            .filter(|node| selected.contains(&node.id))
            .cloned()
            .collect::<Vec<_>>();
        self.authoring.nodes.workflow_clipboard =
            Some((snapshot.session_id, workflow.id.clone(), nodes, 0));
        self.status = format!(
            "{} node{} copied",
            selected.len(),
            if selected.len() == 1 { "" } else { "s" }
        );
    }

    pub(super) fn paste_workflow_nodes(&mut self) {
        let Some((session, workflow_id, nodes, paste_count)) =
            self.authoring.nodes.workflow_clipboard.clone()
        else {
            self.status = "Copy nodes from this workflow before pasting".into();
            return;
        };
        let snapshot = self.session.snapshot();
        if session != snapshot.session_id {
            self.status = "Copy nodes from the current project before pasting".into();
            return;
        }
        let Ok(mut book) = wf::read(&snapshot.document) else {
            return;
        };
        let Some(workflow) = book
            .workflows
            .iter_mut()
            .find(|workflow| workflow.id == self.authoring.nodes.workflows.active)
        else {
            return;
        };
        if workflow.id != workflow_id {
            self.status = "Paste nodes into the workflow they were copied from".into();
            return;
        }
        if workflow.nodes.len() + nodes.len() > 64 {
            self.status = "Workflow node limit: 64".into();
            return;
        }
        let copies = clone_workflow_nodes(workflow, &nodes, (paste_count as f32 + 1.) * 36.);
        let ids = copies
            .iter()
            .map(|node| node.id.clone())
            .collect::<std::collections::BTreeSet<_>>();
        workflow.nodes.extend(copies);
        self.authoring.nodes.workflows.selected = ids.iter().next_back().cloned();
        self.authoring.nodes.workflows.selected_nodes = ids;
        self.authoring.nodes.workflow_clipboard.as_mut().unwrap().3 += 1;
        self.save_workflows(&book);
        self.status = "Nodes pasted · Cmd+Z to undo".into();
    }

    pub(super) fn duplicate_workflow_nodes(&mut self) {
        if self.authoring.nodes.workflows.legacy {
            return;
        }
        let snapshot = self.session.snapshot();
        let Ok(mut book) = wf::read(&snapshot.document) else {
            return;
        };
        let Some(workflow) = book
            .workflows
            .iter_mut()
            .find(|workflow| workflow.id == self.authoring.nodes.workflows.active)
        else {
            return;
        };
        let selected = self.selected_workflow_node_ids(workflow);
        if selected.is_empty() {
            self.status = "Select one or more nodes to duplicate".into();
            return;
        }
        if workflow.nodes.len() + selected.len() > 64 {
            self.status = "Workflow node limit: 64".into();
            return;
        }
        let originals = workflow
            .nodes
            .iter()
            .filter(|node| selected.contains(&node.id))
            .cloned()
            .collect::<Vec<_>>();
        let copies = clone_workflow_nodes(workflow, &originals, 36.);
        let ids = copies
            .iter()
            .map(|node| node.id.clone())
            .collect::<std::collections::BTreeSet<_>>();
        workflow.nodes.extend(copies);
        self.authoring.nodes.workflows.selected = ids.iter().next_back().cloned();
        self.authoring.nodes.workflows.selected_nodes = ids;
        self.save_workflows(&book);
        self.status = "Nodes duplicated · Cmd+Z to undo".into();
    }

    pub(super) fn drop_workflow_items(&mut self, ids: &[String], point: egui::Pos2) {
        let d = self.session.snapshot().document;
        let Ok(mut book) = wf::read(&d) else { return };
        let active = self.authoring.nodes.workflows.active.clone();
        let Some(w) = book.workflows.iter_mut().find(|w| w.id == active) else {
            return;
        };
        if w.nodes.len() + ids.len() > 64 {
            self.status = "Workflow node limit: 64".into();
            return;
        }
        let (pan, zoom) = self
            .authoring
            .nodes
            .workflows
            .views
            .get(&active)
            .copied()
            .unwrap_or(([0.; 2], 1.));
        let origin = self
            .authoring
            .nodes
            .workflows
            .canvas_drop
            .map(|(r, _)| r.min)
            .unwrap_or_default();
        for (i, id) in ids.iter().enumerate() {
            let mut n = wf::new_node(w, "object");
            if let Err(e) = wf::bind(&d, &mut n, id) {
                self.status = e;
                return;
            }
            n.position = [
                (point.x - origin.x - pan[0]) / zoom,
                (point.y - origin.y - pan[1]) / zoom + i as f32 * 100.,
            ];
            w.nodes.push(n);
        }
        self.save_workflows(&book);
    }
    pub(super) fn node_canvas_viewer(&mut self, ui: &mut egui::Ui) {
        let snap = self.session.snapshot();
        if self.authoring.nodes.workflows.session != snap.session_id {
            self.authoring.nodes.workflows.canvas_state.cancel_pending();
            self.authoring.nodes.workflows = State {
                session: snap.session_id,
                ..Default::default()
            };
        }
        let mut state = std::mem::take(&mut self.authoring.nodes.workflows.canvas_state);
        let book = match state
            .workflow_book_cache
            .get_or_load((snap.session_id, snap.revision), || {
                wf::read(&snap.document).map_err(|error| error.to_string())
            }) {
            Ok(book) => book,
            Err(_) => {
                ui.label("Cannot read workflows");
                self.authoring.nodes.workflows.canvas_state = state;
                return;
            }
        };
        let mut book = std::borrow::Cow::Borrowed(book.as_ref());
        let active = self.authoring.nodes.workflows.active.clone();
        let wi = book
            .workflows
            .iter()
            .position(|w| w.id == active)
            .unwrap_or(0);
        self.authoring.nodes.workflows.active = book.workflows[wi].id.clone();
        if !book.workflows[wi]
            .nodes
            .iter()
            .any(|node| node.kind == "image_output")
            && book.workflows[wi].nodes.len() < 64
        {
            let mut normalized = book.as_ref().clone();
            ensure_viewer(&mut normalized.workflows[wi]);
            self.save_workflows(&normalized);
            self.authoring.nodes.workflows.canvas_state = state;
            return;
        }
        if state.workflow != book.workflows[wi].id {
            state.cancel_pending();
            let workflow_book_cache = std::mem::take(&mut state.workflow_book_cache);
            state = CanvasState {
                workflow: book.workflows[wi].id.clone(),
                playback: state.workflow.is_empty().then_some(state.playback).flatten(),
                workflow_book_cache,
                ..Default::default()
            };
        }
        let primary = self.authoring.nodes.workflows.selected.clone();
        if state.primary_seen != primary {
            state.selected.clear();
            if let Some(id) = &primary {
                state.selected.insert(id.clone());
            }
            state.primary_seen = primary;
        }
        state.selected.retain(|id| {
            book.workflows[wi]
                .nodes
                .iter()
                .any(|n| &n.id == id && (n.kind == "object" || n.kind == "composition"))
        });
        if state.zoom <= 0. {
            state.zoom = 1.;
        }
        if state
            .drag
            .as_ref()
            .is_some_and(|d| d.revision != snap.revision)
        {
            state.drag = None;
        }
        if state
            .marquee
            .as_ref()
            .is_some_and(|d| d.revision != snap.revision)
        {
            state.marquee = None;
        }
        if let Some((start, first)) = state.playback {
            self.authoring.nodes.workflows.preview_frame = (first
                + (start.elapsed().as_secs_f64() * book.workflows[wi].fps as f64) as i64)
                % book.workflows[wi].frames as i64;
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
        if let Some(d) = &state.drag {
            book = std::borrow::Cow::Owned(d.book.clone());
        }
        let w = &book.workflows[wi];
        let workflow_scope = format!(
            "node-viewer:{}:{}",
            w.id,
            self.authoring
                .nodes
                .workflows
                .selected
                .as_deref()
                .unwrap_or("output")
        );
        let selected_comp = self
            .authoring
            .nodes
            .workflows
            .selected
            .as_deref()
            .and_then(|id| w.nodes.iter().find(|node| node.id == id))
            .filter(|node| node.kind == "composition")
            .map(|node| node.id.clone());
        let node_trace_spec = if self.playback_metrics.enabled() && !self.authoring.views.enabled {
            state
                .playback
                .map(|(started, initial_frame)| playback_metrics::PlaybackSpec {
                    route: playback_metrics::ViewerRoute::NodeCanvas,
                    viewer_target: format!(
                        "{}:{}",
                        book.workflows[wi].id,
                        selected_comp.as_deref().unwrap_or("graph-output")
                    ),
                    session: snap.session_id,
                    revision: snap.revision,
                    width: book.workflows[wi].width,
                    height: book.workflows[wi].height,
                    fps_num: book.workflows[wi].fps,
                    fps_den: 1,
                    divisor: preview::divisor(self.ux.prefs.preview_divisor),
                    range_first: 0,
                    range_last: book.workflows[wi].frames.saturating_sub(1) as i64,
                    initial_frame,
                    cached_frames_at_start: state.cache.frame_count(),
                    started,
                })
        } else {
            None
        };
        let node_trace_active = node_trace_spec.is_some();
        self.playback_metrics.sync(node_trace_spec);
        let scene = format!(
            "{}:{}:{}:{}:{}:{}",
            snap.session_id,
            snap.revision,
            self.preview_cache.generation,
            self.ux.prefs.preview_divisor,
            selected_comp.as_deref().unwrap_or("graph-output"),
            w.id
        );
        state.cache_scope(&scene);
        ui.horizontal(|ui| {
            let preview_name = selected_comp
                .as_deref()
                .and_then(|id| w.nodes.iter().find(|node| node.id == id))
                .map(|node| format!("{} · Composition", node.name))
                .unwrap_or_else(|| book.workflows[wi].name.clone());
            ui.label(preview_name);
            ui.small(format!("{} cached", state.cache.frame_count()))
                .on_hover_text(
                    "Visited-frame cache · 256 MiB limit · cleared by Purge Entire Cache",
                );
        });
        egui::Panel::bottom(ui.id().with("node-canvas-time"))
            .exact_size(60.)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let playing = state.playback.is_some();
                    if let Some(action) = super::transport::playback_buttons(
                        ui, playing, if playing { "Pause graph preview" } else { "Play graph preview (Space)" },
                    ) {
                        let frame = &mut self.authoring.nodes.workflows.preview_frame;
                        let last = w.frames.saturating_sub(1) as i64;
                        if action == 2 && !playing {
                            if *frame >= last { *frame = 0; }
                            state.playback = Some((std::time::Instant::now(), *frame));
                        } else {
                            state.playback = None;
                            *frame = match action {
                                0 => 0,
                                1 => (*frame - 1).max(0),
                                3 => (*frame + 1).min(last),
                                4 => last,
                                _ => *frame,
                            };
                        }
                    }
                });
                if alpha::scrub_strip_cached(
                    ui,
                    &mut self.authoring.nodes.workflows.preview_frame,
                    w.frames.saturating_sub(1) as i64,
                    w.fps as f64,
                    project_properties::timecode(&snap.document),
                    &state.cache.cached_frames(),
                ) {
                    state.playback = None;
                }
            });
        self.composition_viewer_controls(
            ui,
            Some((&mut state.zoom, &mut state.pan)),
            Some(&workflow_scope),
        );
        // Preview a selected Composition Input directly, without adding a persistent
        // output node or modifying the saved workflow. Other selections show the graph's
        // normal Viewer output as before.
        let Some(output_id) = preview_output_id(w, selected_comp.as_deref()) else {
            ui.label("Viewer output is missing");
            state.texture = None;
            state.requested.clear();
            self.playback_metrics.sync(None);
            self.authoring.nodes.workflows.canvas_state = state;
            return;
        };
        let drag_state = state
            .drag
            .as_ref()
            .map(|_| serde_json::to_string(w).unwrap_or_default())
            .unwrap_or_default();
        let build_key = format!(
            "{}:{}:{}:{}:{}:{}",
            snap.session_id,
            snap.revision,
            w.id,
            selected_comp.as_deref().unwrap_or("graph-output"),
            output_id,
            drag_state
        );
        let built = state.preview_build_cache.get_or_build(build_key, || {
            let (preview_workflow, built_output) = preview_output(w, selected_comp.as_deref())
                .ok_or_else(|| "Viewer output is missing".to_owned())?;
            if built_output != output_id {
                return Err("Viewer output changed while preparing the preview".into());
            }
            let (document, _) = wf::build(&snap.document, &preview_workflow, &output_id)
                .map_err(|error| error.to_string())?;
            Ok(PreviewBuild {
                workflow: preview_workflow,
                document,
            })
        });
        let built = match built {
            Ok(built) => built,
            Err(error) => {
                ui.label(error);
                state.texture = None;
                state.requested.clear();
                self.playback_metrics.sync(None);
                self.authoring.nodes.workflows.canvas_state = state;
                return;
            }
        };
        if self.authoring.views.enabled && self.ramp_pick_viewer.is_none() {
            let ctx = ui.ctx().clone();
            self.four_views(ui, &ctx, &built.document);
            self.playback_metrics.sync(None);
            self.authoring.nodes.workflows.canvas_state = state;
            return;
        }
        let frame = self
            .authoring
            .nodes
            .workflows
            .preview_frame
            .clamp(0, w.frames as i64 - 1);
        let available = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let viewport = rulers::content(available, self.authoring.guides.rulers);
        let divisor = preview::divisor(self.ux.prefs.preview_divisor).max(1);
        let frame_extent = [w.width.div_ceil(divisor), w.height.div_ceil(divisor)];
        let display_extent = preview::display_extent(
            frame_extent,
            [w.width, w.height],
            [viewport.width(), viewport.height()],
            state.zoom,
            ui.ctx().pixels_per_point(),
            divisor,
        );
        if state.display_extent != display_extent {
            state.cache.clear_frames();
            state.displayed_frame = None;
            state.requested.clear();
            state.display_extent = display_extent;
        }
        let key = format!(
            "{}:{}:{}:{}:{}:{}:{}x{}",
            snap.session_id,
            snap.revision,
            frame,
            self.ux.prefs.preview_divisor,
            selected_comp.as_deref().unwrap_or("graph-output"),
            drag_state,
            display_extent[0],
            display_extent[1],
        );
        let work_scope = format!(
            "{}:{}:{}:{}:{}:{}:{}x{}",
            snap.session_id,
            snap.revision,
            self.ux.prefs.preview_divisor,
            selected_comp.as_deref().unwrap_or("graph-output"),
            drag_state,
            w.id,
            display_extent[0],
            display_extent[1],
        );

        if let Some(texture) = state.cache.get_gpu(frame) {
            if state.displayed_frame != Some(frame) {
                match self.present_node_canvas_gpu_preview(texture) {
                    Ok(id) => {
                        state.texture = Some(id);
                        state.displayed_frame = Some(frame);
                    }
                    Err(error) => self.status = error,
                }
            }
            if state.displayed_frame == Some(frame) {
                self.playback_metrics.select_texture(
                    frame,
                    Some(frame),
                    playback_metrics::TextureSource::NodeCacheGpu,
                    std::time::Instant::now(),
                );
            }
            state.requested = key.clone();
        }
        if let Some(rx) = &state.pending {
            if let Ok((done, result)) = rx.try_recv() {
                state.pending = None;
                state.pending_cancel = None;
                if state.pending_scene == scene && state.pending_work_scope == work_scope {
                    match result {
                        Ok(output) => {
                            state.cache.insert_gpu(state.pending_frame, output.clone());
                            ui.ctx().request_repaint();
                            if done == key
                                || (state.playback.is_some()
                                    && state.cache.get_gpu(frame).is_none())
                            {
                                match self.present_node_canvas_gpu_preview(output) {
                                    Ok(id) => {
                                        state.texture = Some(id);
                                        state.displayed_frame = Some(state.pending_frame);
                                        self.playback_metrics.select_texture(
                                            state.pending_frame,
                                            Some(frame),
                                            playback_metrics::TextureSource::NodeFreshGpu,
                                            std::time::Instant::now(),
                                        );
                                    }
                                    Err(error) => {
                                        self.playback_metrics.record_error(
                                            "texture_selection_error",
                                            &error,
                                            std::time::Instant::now(),
                                        );
                                        self.status = error;
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            self.playback_metrics.record_error(
                                playback_metrics::trace_error_code(&e, "node_render_error"),
                                &e,
                                std::time::Instant::now(),
                            );
                            self.status = e;
                        }
                    }
                }
            }
        }
        // During playback, finish and cache a valid same-scene render for its
        // requested frame. Canceling it every display tick repeatedly starts
        // fresh GPU work while the previous renderer is still unwinding.
        let keep_playback_job = state.playback.is_some()
            && state.pending_scene == scene
            && state.pending_work_scope == work_scope;
        if state.pending.is_some() && state.requested != key && !keep_playback_job {
            state.cancel_pending();
        }
        if state.pending.is_none() && state.requested != key {
            state.requested = key.clone();
            state.pending_scene = scene;
            state.pending_work_scope = work_scope;
            state.pending_frame = frame;
            let (tx, rx) = mpsc::sync_channel(1);
            state.pending = Some(rx);
            let cancel = Arc::new(AtomicBool::new(false));
            state.pending_cancel = Some(cancel.clone());
            let render_doc = Arc::new(built.document.clone());
            let ctx = ui.ctx().clone();
            let preview_jobs = self.render_epochs.clone();
            let quality = preview::divisor(self.ux.prefs.preview_divisor);
            std::thread::spawn(move || {
                let is_cancelled = || cancel.load(Ordering::Acquire);
                let Some(_preview_permit) = preview_jobs.acquire_preview_job(&is_cancelled) else {
                    let _ = tx.send((key, Err("preview render superseded".into())));
                    ctx.request_repaint();
                    return;
                };
                let result = if is_cancelled() {
                    Err("preview render superseded".into())
                } else {
                    evaluate::frame_time(render_doc.composition(), frame)
                        .map_err(|e| e.to_string())
                        .and_then(|time| {
                            render_node_canvas_preview_frame(
                                &render_doc,
                                time,
                                quality.max(1),
                                display_extent,
                                &is_cancelled,
                            )
                        })
                        .map(|(output, report)| {
                            if std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_some() {
                                eprintln!("preview profile: {}", report.status);
                            }
                            output
                        })
                        .map_err(|e| e.to_string())
                };
                let _ = tx.send((key, result));
                ctx.request_repaint();
            });
        }
        if state.pending.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
        let (area, response) = ui.allocate_exact_size(
            ui.available_size().max(egui::vec2(1., 1.)),
            egui::Sense::click_and_drag(),
        );
        let painter = ui.painter().with_clip_rect(area);
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            state.zoom = (state.zoom * (scroll * 0.002).exp()).clamp(0.1, 8.);
        }
        let hand = ui.input(|i| i.pointer.middle_down() || (i.modifiers.alt && i.key_down(egui::Key::Space)));
        if response.dragged_by(egui::PointerButton::Middle) || (response.dragged() && hand) {
            state.pan += ui.input(|i| i.pointer.delta());
        }
        let viewport = rulers::content(area, self.authoring.guides.rulers);
        let scale = (viewport.width() / w.width as f32)
            .min(viewport.height() / w.height as f32)
            .min(1.5)
            * state.zoom;
        let rect = Rect::from_center_size(
            viewport.center() + state.pan,
            egui::vec2(w.width as f32, w.height as f32) * scale,
        );
        painter.rect_filled(area, 0., Color32::from_gray(18));
        let display_background = selected_comp
            .as_deref()
            .and_then(|id| w.nodes.iter().find(|node| node.id == id))
            .and_then(|node| node.item.as_deref())
            .and_then(|id| {
                let mut display_doc = snap.document.clone();
                if display_doc.compositions.iter().any(|comp| comp.id == id) {
                    display_doc.active_composition = Some(id.to_owned());
                    project_properties::background(&display_doc)
                } else {
                    None
                }
            })
            .or_else(|| project_properties::background(&snap.document));
        paint_transparency_background(&painter, rect, scale, display_background);
        if let Some(t) = &state.texture {
            painter.image(
                *t,
                rect,
                Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        self.comp_guides(ui, rect);
        self.paint_user_guides_scoped(ui, &built.document, &workflow_scope, rect.min, scale);
        let point_time = Time::new(frame, i64::from(w.fps));
        if point_time.is_ok_and(|time| self.place_ramp_point(ui, &snap.document, Some((&w.id, &output_id)), time, rect, viewport)) {
            state.playback = None;
            self.paint_rulers(ui, area, viewport, rect.min, scale);
            self.authoring.nodes.workflows.canvas_state = state;
            return;
        }
        let guide_busy = self.ruler_input_scoped(
            ui,
            &built.document,
            rulers::RulerInput {
                scope: &workflow_scope,
                outer: area,
                viewport,
                origin: rect.min,
                scale,
            },
        );
        self.paint_rulers(ui, area, viewport, rect.min, scale);
        if guide_busy {
            self.authoring.nodes.workflows.canvas_state = state;
            return;
        }
        let preview_workflow = &built.workflow;
        let built_document = &built.document;
        let map = built_document
            .extensions
            .get("org.aetherflow.node-instances.v1")
            .and_then(|v| v.as_object());
        let mut hit = None;
        let mut visible_bounds = vec![];
        let picking = response.interact_pointer_pos().map(|p| {
            if response.drag_started_by(egui::PointerButton::Primary) {
                p - response.drag_delta()
            } else {
                p
            }
        });
        let mut order = vec![];
        if let Some(viewer) = preview_workflow
            .nodes
            .iter()
            .find(|node| node.id == output_id)
        {
            canvas_source_order(
                preview_workflow,
                &viewer.id,
                &mut order,
                0,
                frame,
                &mut Default::default(),
            );
        }
        for n in order
            .iter()
            .rev()
            .filter_map(|id| preview_workflow.nodes.iter().find(|n| &n.id == id))
        {
            let layer = map
                .and_then(|m| m.get(&n.id))
                .and_then(|v| v.as_str())
                .and_then(|id| {
                    built_document
                        .composition()
                        .layers
                        .iter()
                        .find(|l| l.id == id)
                });
            let Some(l) = layer else { continue };
            let world = |p| {
                let p = evaluate::world(p, l.position, &l.transform);
                rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale
            };
            let corners = [[0., 0.], [l.size[0], 0.], l.size, [0., l.size[1]]].map(world);
            let bounds = Rect::from_points(&corners);
            visible_bounds.push((n.id.clone(), bounds.intersect(viewport)));
            let pivot = world(l.transform.anchor);
            let selected = state.selected.contains(&n.id);
            let handles = selected && state.selected.len() == 1;
            let rotate = (corners[0] + (corners[1] - corners[0]) * 0.5) - egui::vec2(0., 18.);
            if selected {
                for i in 0..4 {
                    painter.line_segment(
                        [corners[i], corners[(i + 1) % 4]],
                        egui::Stroke::new(1., Color32::LIGHT_BLUE),
                    );
                }
                if handles {
                    painter.circle_stroke(pivot, 5., egui::Stroke::new(1., Color32::YELLOW));
                    painter.circle_filled(corners[2], 4., Color32::LIGHT_BLUE);
                    painter.circle_stroke(rotate, 4., egui::Stroke::new(1., Color32::LIGHT_BLUE));
                }
            }
            if hit.is_none() {
                if let Some(p) = picking {
                    if handles && p.distance(pivot) < 9. {
                        hit = Some((n, 3, pivot));
                    } else if handles && p.distance(corners[2]) < 9. {
                        hit = Some((n, 1, pivot));
                    } else if handles && p.distance(rotate) < 9. {
                        hit = Some((n, 2, pivot));
                    } else if bounds.contains(p) {
                        hit = Some((n, 0, pivot));
                    }
                }
            }
        }
        if response.hovered()
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::A))
        {
            state.selected = visible_bounds
                .iter()
                .filter(|(_, r)| r.is_positive())
                .map(|(id, _)| id.clone())
                .collect();
            self.authoring.nodes.workflows.selected = order
                .iter()
                .rev()
                .find(|id| state.selected.contains(*id))
                .cloned();
        }
        if !hand && response.clicked() {
            let additive = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            if let Some((n, _, _)) = &hit {
                if additive {
                    if !state.selected.insert(n.id.clone()) {
                        state.selected.remove(&n.id);
                    }
                } else {
                    state.selected.clear();
                    state.selected.insert(n.id.clone());
                }
                self.authoring.nodes.workflows.selected = if state.selected.contains(&n.id) {
                    Some(n.id.clone())
                } else {
                    state.selected.iter().next_back().cloned()
                };
            } else if !additive {
                state.selected.clear();
                self.authoring.nodes.workflows.selected = None;
            }
        }
        if !hand && response.drag_started_by(egui::PointerButton::Primary) {
            if let Some((n, mode, pivot)) = hit {
                if !state.selected.contains(&n.id) {
                    state.selected.clear();
                    state.selected.insert(n.id.clone());
                }
                self.authoring.nodes.workflows.selected = Some(n.id.clone());
                let members = w
                    .nodes
                    .iter()
                    .filter(|n| state.selected.contains(&n.id))
                    .map(|n| (n.id.clone(), n.instance.clone()))
                    .collect();
                state.drag = Some(CanvasDrag {
                    revision: snap.revision,
                    book: book.as_ref().clone(),
                    node: n.id.clone(),
                    origin: response.interact_pointer_pos().unwrap() - response.drag_delta(),
                    initial: n.instance.clone(),
                    pivot,
                    mode,
                    members,
                });
            } else {
                let modifiers = ui.input(|i| i.modifiers);
                state.marquee = Some(CanvasMarquee {
                    revision: snap.revision,
                    origin: response.interact_pointer_pos().unwrap() - response.drag_delta(),
                    initial: state.selected.clone(),
                    primary: self.authoring.nodes.workflows.selected.clone(),
                    additive: modifiers.shift || modifiers.command,
                    subtract: modifiers.alt,
                });
            }
        }
        if let Some(m) = &state.marquee {
            if let Some(p) = response.interact_pointer_pos() {
                let bounds = Rect::from_two_pos(m.origin, p).intersect(area);
                state.selected = if m.additive || m.subtract {
                    m.initial.clone()
                } else {
                    Default::default()
                };
                for (id, r) in &visible_bounds {
                    if r.is_positive() && bounds.intersects(*r) {
                        if m.subtract {
                            state.selected.remove(id);
                        } else {
                            state.selected.insert(id.clone());
                        }
                    }
                }
                self.authoring.nodes.workflows.selected = order
                    .iter()
                    .rev()
                    .find(|id| state.selected.contains(*id))
                    .cloned();
                painter.rect_filled(
                    bounds,
                    0.,
                    Color32::from_rgba_unmultiplied(100, 180, 240, 25),
                );
                painter.rect_stroke(
                    bounds,
                    0.,
                    egui::Stroke::new(1., Color32::LIGHT_BLUE),
                    egui::StrokeKind::Inside,
                );
                ui.ctx().request_repaint();
            }
        }
        if let Some(d) = &mut state.drag {
            if let Some(p) = response.interact_pointer_pos() {
                let delta = (p - d.origin) / scale;
                let n = d.book.workflows[wi]
                    .nodes
                    .iter_mut()
                    .find(|n| n.id == d.node)
                    .unwrap();
                n.instance = d.initial.clone();
                match d.mode {
                    1 => {
                        let ratio = (p.distance(d.pivot) / d.origin.distance(d.pivot).max(1.))
                            .clamp(0.01, 100.);
                        for a in 0..2 {
                            n.instance.transform.scale[a] =
                                (d.initial.transform.scale[a] * ratio as f64).clamp(0.001, 1000.);
                        }
                    }
                    2 => {
                        let a = p - d.pivot;
                        let b = d.origin - d.pivot;
                        n.instance.transform.rotation +=
                            ((a.y.atan2(a.x) - b.y.atan2(b.x)).to_degrees()) as f64;
                    }
                    3 => {
                        let angle = d.initial.transform.rotation.to_radians();
                        let (sin, cos) = angle.sin_cos();
                        let x = delta.x as f64;
                        let y = delta.y as f64;
                        n.instance.transform.anchor[0] +=
                            (cos * x + sin * y) / d.initial.transform.scale[0];
                        n.instance.transform.anchor[1] +=
                            (-sin * x + cos * y) / d.initial.transform.scale[1];
                        n.instance.offset[0] += x;
                        n.instance.offset[1] += y;
                    }
                    _ => {
                        n.instance.offset[0] += delta.x as f64;
                        n.instance.offset[1] += delta.y as f64;
                    }
                }
                if d.mode == 0 {
                    for (id, initial) in &d.members {
                        if let Some(n) = d.book.workflows[wi].nodes.iter_mut().find(|n| &n.id == id)
                        {
                            n.instance = initial.clone();
                            n.instance.offset[0] += delta.x as f64;
                            n.instance.offset[1] += delta.y as f64;
                        }
                    }
                }
            }
            ui.ctx().request_repaint();
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            state.drag = None;
            if let Some(m) = state.marquee.take() {
                state.selected = m.initial;
                self.authoring.nodes.workflows.selected = m.primary;
            }
        } else if response.drag_stopped() {
            state.marquee = None;
            if let Some(d) = state.drag.take() {
                if d.revision == self.session.revision() {
                    self.save_workflows(&d.book);
                }
            }
        }
        if node_trace_active {
            self.playback_metrics.observe(
                state.displayed_frame,
                Some(frame),
                state.cache.frame_count(),
                std::time::Instant::now(),
            );
        }
        state.primary_seen = self.authoring.nodes.workflows.selected.clone();
        self.authoring.nodes.workflows.canvas_state = state;
    }
}

fn clone_workflow_nodes(
    workflow: &wf::Workflow,
    originals: &[wf::Node],
    offset: f32,
) -> Vec<wf::Node> {
    let selected: std::collections::BTreeSet<_> =
        originals.iter().map(|node| node.id.clone()).collect();
    let mut reserved: std::collections::BTreeSet<String> =
        workflow.nodes.iter().map(|node| node.id.clone()).collect();
    let mut remap = std::collections::BTreeMap::new();
    for original in originals {
        let mut suffix = 1usize;
        let id = loop {
            let candidate = format!("node-copy-{suffix}");
            if reserved.insert(candidate.clone()) {
                break candidate;
            }
            suffix += 1;
        };
        remap.insert(original.id.clone(), id);
    }
    originals
        .iter()
        .map(|original| {
            let mut copy = original.clone();
            copy.id = remap[&original.id].clone();
            copy.name = format!("{} copy", original.name);
            copy.position[0] += offset;
            copy.position[1] += offset;
            for link in copy.inputs.iter_mut().flatten() {
                if selected.contains(&link.node) {
                    link.node = remap[&link.node].clone();
                }
            }
            for link in copy.timeline_inputs.iter_mut().flatten() {
                if selected.contains(&link.node) {
                    link.node = remap[&link.node].clone();
                }
            }
            copy
        })
        .collect()
}

#[cfg(test)]
mod canvas_tests {
    use super::{wf, PreviewBuildCache, WorkflowBookCache};

    #[test]
    fn smart_viewer_follows_editor_focus_or_respects_pinned_source() {
        assert!(!super::smart_viewer_uses_node(
            ux::SmartViewerMode::Auto,
            "Timeline"
        ));
        assert!(super::smart_viewer_uses_node(
            ux::SmartViewerMode::Auto,
            "Node Editor"
        ));
        assert!(!super::smart_viewer_uses_node(
            ux::SmartViewerMode::Timeline,
            "Node Editor"
        ));
        assert!(super::smart_viewer_uses_node(
            ux::SmartViewerMode::NodeEditor,
            "Timeline"
        ));
    }

    #[test]
    fn selected_composition_preview_uses_a_temporary_layer_sink_without_mutating_workflow() {
        let mut workflow = wf::new_workflow("viewer-route", "Viewer route");
        let comp = wf::new_node(&workflow, "composition");
        let comp_id = comp.id.clone();
        workflow.nodes.push(comp);
        let viewer = wf::new_node(&workflow, "image_output");
        let viewer_id = viewer.id.clone();
        workflow.nodes.push(viewer);
        let original = workflow.clone();

        let (preview, sink_id) = super::preview_output(&workflow, Some(&comp_id)).unwrap();
        let sink = preview
            .nodes
            .iter()
            .find(|node| node.id == sink_id)
            .unwrap();
        assert_eq!(sink.kind, "image_output");
        assert_eq!(sink.inputs[0].as_ref().unwrap().node, comp_id);
        assert_eq!(sink.inputs[0].as_ref().unwrap().port, "Layer");
        assert_eq!(workflow.nodes.len(), original.nodes.len());
        assert_eq!(workflow.nodes, original.nodes);
        assert_eq!(
            super::preview_output_id(&workflow, Some(&comp_id)),
            Some(sink_id)
        );

        let (_, graph_sink) = super::preview_output(&workflow, None).unwrap();
        assert_eq!(graph_sink, viewer_id);
        assert_eq!(super::preview_output_id(&workflow, None), Some(viewer_id));
    }

    #[test]
    fn selected_composition_route_builds_mask_document_and_reuses_only_matching_scope() {
        use aetherflow_headless::{
            document::{Key, Mask, Shape, Time, Track},
            editor,
        };

        let mut document = editor::blank();
        document.composition_mut().width = 32;
        document.composition_mut().height = 24;
        document.composition_mut().fps = aetherflow_headless::document::Time::new(24, 1).unwrap();
        document.composition_mut().duration =
            aetherflow_headless::document::Time::new(3, 2).unwrap();
        for feature in [
            "shape-masks.v1",
            "bezier-paths.v1",
            "mask-identities.v1",
            "animated-masks.v1",
        ] {
            editor::feature(&mut document, feature);
        }
        let comp_id = document.composition().id.clone();
        let layer = &mut document.composition_mut().layers[0];
        let mask_id = "stable-canvas-route-mask";
        layer.masks.push(Mask {
            id: Some(mask_id.into()),
            name: Some("Canvas route contour".into()),
            shape: Shape {
                kind: "bezier".into(),
                points: vec![
                    [2., 2.],
                    [2., 2.],
                    [2., 2.],
                    [14., 2.],
                    [14., 2.],
                    [14., 2.],
                    [14., 10.],
                    [14., 10.],
                    [14., 10.],
                    [2., 10.],
                    [2., 10.],
                    [2., 10.],
                ],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            expansion: 0.0,
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/opacity"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.25),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(0.75),
                    tangents: None,
                },
            ],
        });
        document.validate().unwrap();

        let mut workflow = wf::new_workflow("selected-mask-route", "Selected mask route");
        workflow.width = 32;
        workflow.height = 24;
        workflow.fps = 24;
        workflow.frames = 36;
        let mut composition = wf::new_node(&workflow, "composition");
        wf::bind(&document, &mut composition, &comp_id).unwrap();
        let composition_id = composition.id.clone();
        workflow.nodes.push(composition);
        let original_nodes = workflow.nodes.clone();
        let (mut state, builds) = (PreviewBuildCache::default(), std::cell::Cell::new(0));
        let build_selected = |state: &mut PreviewBuildCache, revision: u64| {
            state
                .get_or_build(format!("session-19:{revision}:{composition_id}"), || {
                    builds.set(builds.get() + 1);
                    let (preview_workflow, output) =
                        super::preview_output(&workflow, Some(&composition_id)).ok_or_else(
                            || "selected Composition Input was not routable".to_owned(),
                        )?;
                    let (built, _) = wf::build(&document, &preview_workflow, &output)
                        .map_err(|error| error.to_string())?;
                    Ok(super::PreviewBuild {
                        workflow: preview_workflow,
                        document: built,
                    })
                })
                .unwrap()
        };
        let first = build_selected(&mut state, 7);
        let warm = build_selected(&mut state, 7);
        assert!(std::sync::Arc::ptr_eq(&first, &warm));
        assert_eq!(
            builds.get(),
            1,
            "same viewer scope reuses the built Composition Input route"
        );
        assert_eq!(
            workflow.nodes, original_nodes,
            "temporary Viewer routing must not edit the saved graph"
        );
        let mask_layer = first
            .document
            .compositions
            .iter()
            .flat_map(|composition| &composition.layers)
            .find(|layer| {
                layer
                    .masks
                    .iter()
                    .any(|mask| mask.id.as_deref() == Some(mask_id))
            })
            .expect("built Composition Input retains its source mask");
        let mask = &mask_layer.masks[0];
        assert_eq!(mask.id.as_deref(), Some(mask_id));
        assert_eq!(mask.name.as_deref(), Some("Canvas route contour"));
        assert!(mask_layer.tracks.iter().any(|track| {
            track.property == format!("mask/{mask_id}/opacity") && track.keys.len() == 2
        }));
        let edited_revision = build_selected(&mut state, 8);
        assert!(!std::sync::Arc::ptr_eq(&first, &edited_revision));
        assert_eq!(
            builds.get(),
            2,
            "document revision invalidates selected preview build"
        );
    }

    #[test]
    #[ignore = "requires a native GPU; compares Studio Timeline and selected Composition Input workers"]
    fn native_timeline_and_selected_composition_preview_workers_match_scope_and_cache() {
        use aetherflow_headless::{
            document::{Key, Mask, Shape, Time, Track},
            editor,
        };

        let mut document = editor::blank();
        document.composition_mut().width = 32;
        document.composition_mut().height = 24;
        document.composition_mut().fps = aetherflow_headless::document::Time::new(24, 1).unwrap();
        document.composition_mut().duration =
            aetherflow_headless::document::Time::new(3, 2).unwrap();
        for feature in [
            "shape-masks.v1",
            "bezier-paths.v1",
            "mask-identities.v1",
            "animated-masks.v1",
        ] {
            editor::feature(&mut document, feature);
        }
        let comp_id = document.composition().id.clone();
        let layer = &mut document.composition_mut().layers[0];
        layer.size = [32.0, 24.0];
        layer.position = [0.0, 0.0];
        let mask_id = "native-route-mask";
        layer.masks.push(Mask {
            id: Some(mask_id.into()),
            name: Some("Native route contour".into()),
            shape: Shape {
                kind: "bezier".into(),
                points: vec![
                    [2., 2.],
                    [2., 2.],
                    [2., 2.],
                    [14., 2.],
                    [14., 2.],
                    [14., 2.],
                    [14., 10.],
                    [14., 10.],
                    [14., 10.],
                    [2., 10.],
                    [2., 10.],
                    [2., 10.],
                ],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            expansion: 0.0,
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/opacity"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.2),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(0.8),
                    tangents: None,
                },
            ],
        });
        document.validate().unwrap();

        let mut workflow = wf::new_workflow("native-mask-route", "Native mask route");
        workflow.width = 32;
        workflow.height = 24;
        workflow.fps = 24;
        workflow.frames = 36;
        let mut composition = wf::new_node(&workflow, "composition");
        wf::bind(&document, &mut composition, &comp_id).unwrap();
        let composition_id = composition.id.clone();
        workflow.nodes.push(composition);
        let (preview_workflow, output) =
            super::preview_output(&workflow, Some(&composition_id)).unwrap();
        let (built, _) = wf::build(&document, &preview_workflow, &output).unwrap();
        assert!(
            built
                .compositions
                .iter()
                .flat_map(|composition| &composition.layers)
                .any(|layer| {
                    layer
                        .masks
                        .iter()
                        .any(|mask| mask.id.as_deref() == Some(mask_id))
                        && layer
                            .tracks
                            .iter()
                            .any(|track| track.property == format!("mask/{mask_id}/opacity"))
                }),
            "selected Composition Input build must retain the authored mask identity and track"
        );

        let time = Time::new(1, 2).unwrap();
        let (timeline_display, timeline_report) =
            crate::render_preview_worker_frame_with_display_extent(
                &document,
                time,
                1,
                [32, 24],
                &|| false,
            )
            .unwrap();
        let (canvas_display, canvas_report) =
            super::render_node_canvas_preview_frame(&built, time, 1, [32, 24], &|| false).unwrap();
        assert_eq!(
            [timeline_display.width(), timeline_display.height()],
            [canvas_display.width(), canvas_display.height()]
        );
        assert_eq!(timeline_report.telemetry.target_extent, [32, 24]);
        assert_eq!(canvas_report.telemetry.target_extent, [32, 24]);

        let mut state = super::CanvasState::default();
        state.cache_scope("native-session:revision-7:composition-input");
        state.cache.insert_gpu(12, canvas_display.clone());
        let warm = state.cache.get_gpu(12).unwrap();
        assert!(std::sync::Arc::ptr_eq(&canvas_display, &warm));
        state.cache_scope("native-session:revision-8:composition-input");
        assert!(
            state.cache.get_gpu(12).is_none(),
            "revision change drops cached Node frames"
        );
        state.cache_scope("new-session:revision-8:composition-input");
        assert!(
            state.cache.cached_frames().is_empty(),
            "session change starts a fresh Node scope"
        );
    }

    #[test]
    #[ignore = "requires a native GPU; exercises active Timeline/Node preview worker handoff"]
    fn native_selected_node_route_cancels_active_timeline_work_and_resumes_on_return() {
        use aetherflow_headless::{
            document::{Key, Mask, Shape, Time, Track},
            editor,
        };
        use std::time::{Duration, Instant};

        let _effect_registry = enable_example_gpu_effects_for_tests();

        struct CancelNodeOnDrop(Option<Arc<std::sync::atomic::AtomicBool>>);
        impl Drop for CancelNodeOnDrop {
            fn drop(&mut self) {
                if let Some(cancel) = self.0.take() {
                    cancel.store(true, std::sync::atomic::Ordering::Release);
                }
            }
        }

        let mut document = editor::blank();
        for feature in [
            "shape-masks.v1",
            "bezier-paths.v1",
            "mask-identities.v1",
            "animated-masks.v1",
            "image-effects.v1",
            "color-effects.v1",
            "gpu-large-canvas.v1",
        ] {
            editor::feature(&mut document, feature);
        }
        let composition = document.composition_mut();
        composition.name = "Native dual-view cancellation fixture".into();
        composition.width = 3840;
        composition.height = 2160;
        composition.fps = Time::new(24, 1).unwrap();
        composition.duration = Time::new(3, 2).unwrap();
        let layer = composition.layers.first_mut().unwrap();
        layer.name = "Animated mask source".into();
        layer.size = [3840.0, 2160.0];
        layer.position = [0.0, 0.0];
        let mask_id = "dual-route-mask";
        let points: Vec<_> = [
            [768.0, 475.0],
            [2458.0, 475.0],
            [2458.0, 1642.0],
            [768.0, 1642.0],
        ]
        .into_iter()
        .flat_map(|point| [point, point, point])
        .collect();
        let shape = Shape {
            kind: "bezier".into(),
            points,
        };
        let start_path = aetherflow_headless::mask_animation::path_value(&shape).unwrap();
        let mut end_shape = shape.clone();
        for point in &mut end_shape.points {
            point[0] += 384.0;
        }
        let end_path = aetherflow_headless::mask_animation::path_value(&end_shape).unwrap();
        layer.masks.push(Mask {
            id: Some(mask_id.into()),
            name: Some("Route stress contour".into()),
            shape,
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            expansion: -2.0,
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/path"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: start_path,
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: end_path,
                    tangents: None,
                },
            ],
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/opacity"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.35),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(0.9),
                    tangents: None,
                },
            ],
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/feather"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.0),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(6.0),
                    tangents: None,
                },
            ],
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/expansion"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(-2.0),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(4.0),
                    tangents: None,
                },
            ],
        });
        let mut blur = aetherflow_headless::effects::default_effect(
            aetherflow_headless::plugin_api::BUILTIN_DIRECTIONAL_BLUR_ID,
        );
        blur.amount = 12.0;
        blur.params.insert("direction".into(), 0.0);
        let mut shadow = aetherflow_headless::effects::default_effect(
            aetherflow_headless::plugin_api::BUILTIN_DROP_SHADOW_ID,
        );
        shadow.amount = 60.0;
        shadow.params.insert("direction".into(), 130.0);
        shadow.params.insert("distance".into(), 18.0);
        shadow.params.insert("softness".into(), 7.0);
        layer.effects = vec![blur, shadow];
        let composition_id = composition.id.clone();

        let mut workflow = wf::new_workflow("dual-route", "Dual Route");
        workflow.width = 3840;
        workflow.height = 2160;
        workflow.fps = 24;
        workflow.frames = 36;
        let mut input = wf::new_node(&workflow, "composition");
        wf::bind(&document, &mut input, &composition_id).unwrap();
        let input_id = input.id.clone();
        workflow.nodes.push(input);
        let mut output = wf::new_node(&workflow, "image_output");
        output.inputs[0] = Some(wf::Link {
            node: input_id.clone(),
            port: "Layer".into(),
        });
        workflow.nodes.push(output);
        wf::store(
            &mut document,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        document.validate().unwrap();
        let (preview_workflow, preview_output) =
            super::preview_output(&workflow, Some(&input_id)).unwrap();
        let (built_preview, _) = wf::build(&document, &preview_workflow, &preview_output).unwrap();
        assert!(
            built_preview
                .compositions
                .iter()
                .flat_map(|composition| &composition.layers)
                .any(|layer| {
                    layer.masks.iter().any(|mask| mask.id.as_deref() == Some(mask_id))
                        && layer.tracks.iter().any(|track| {
                            track.property == format!("mask/{mask_id}/path")
                        })
                        && layer.tracks.iter().any(|track| {
                            track.property == format!("mask/{mask_id}/feather")
                        })
                        && layer.tracks.iter().any(|track| {
                            track.property == format!("mask/{mask_id}/expansion")
                        })
                        && layer.effects.iter().any(|effect| {
                            effect.kind == aetherflow_headless::plugin_api::BUILTIN_DIRECTIONAL_BLUR_ID
                        })
                        && layer.effects.iter().any(|effect| {
                            effect.kind == aetherflow_headless::plugin_api::BUILTIN_DROP_SHADOW_ID
                        })
                }),
            "the selected Composition Input build retains animated mask fields and both native GPU effects"
        );
        aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
        aetherflow_headless::render::reset_cpu_pixel_path_counters();

        let context = egui::Context::default();
        let (senders, receiver, epochs) = crate::worker(context.clone());
        let mut studio = Studio::from_parts(senders, receiver, std::env::temp_dir());
        studio.render_epochs = epochs.clone();
        studio.replace_project(document);
        studio.ux.prefs.preview_divisor = 2;
        studio.preview_divisor = 2;
        studio.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::Timeline;
        studio.frame = 12;
        studio
            .preview_cache
            .reset_scope((studio.session.session_id(), studio.session.revision()));
        studio.preview_cache.warming = false;
        let preserved_texture = context.load_texture(
            "dual-route-preserved-timeline-frame",
            egui::ColorImage::new([1, 1], vec![egui::Color32::WHITE]),
            Default::default(),
        );
        studio.preview_cache.insert(5, preserved_texture);
        let preserved_generation = studio.preview_cache.generation;
        let snapshot = studio.session.snapshot();
        let ui_identity = (snapshot.session_id, snapshot.revision);
        let input_size = egui::vec2(1280.0, 760.0);
        let raw_input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, input_size)),
            ..Default::default()
        };
        let gpu = aetherflow_headless::gpu_context::shared().unwrap();
        let baseline = gpu.gpu_resource_usage().unwrap().transient_reservations;

        // First prove this real Studio state would request the uncached Timeline
        // playhead frame before changing viewer routes.
        let mut frame = context.run_ui(raw_input(), |ui| {
            studio.request_render_with_snapshot(ui.ctx(), &snapshot.document, ui_identity);
        });
        frame.textures_delta.clear();
        let active_ticket = epochs.ticket();
        assert_eq!(studio.requested, Some((ui_identity.0, ui_identity.1, 12)));
        assert!(!studio.timeline_route_gate.is_suppressed());

        // Wait for the real 4K-Half Timeline worker to acquire its shared GPU
        // reservation. At frame 12, animated feather/expansion sample 3px/1px.
        // This is a worker-start witness, not a timing sleep.
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut active_reservation = None;
        while Instant::now() < deadline {
            let usage = gpu.gpu_resource_usage().unwrap().transient_reservations;
            if usage.current_bytes > baseline.current_bytes
                || usage.reservation_count > baseline.reservation_count
            {
                active_reservation = Some(usage);
                break;
            }
            assert!(
                epochs.is_work_current(active_ticket),
                "Timeline work became stale before its GPU reservation was observed"
            );
            std::thread::yield_now();
        }
        assert!(
            active_reservation.is_some(),
            "expected active Timeline GPU work before switching viewers; baseline={baseline:?}, final={:?}",
            gpu.gpu_resource_usage().unwrap().transient_reservations
        );

        // Match the production update order: Timeline scheduling runs before
        // the docked Composition panel starts/updates its selected Node preview.
        studio.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::NodeEditor;
        studio.ux.hover_panel = "Composition".into();
        studio.authoring.nodes.workflows.session = ui_identity.0;
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.selected = Some(input_id);
        studio.authoring.nodes.workflows.preview_frame = 12;
        let ticket_before_route = epochs.ticket();
        assert!(studio.sync_preview_routes());
        let mut frame = context.run_ui(raw_input(), |ui| {
            let current = studio.session.snapshot();
            studio.request_render_with_snapshot(
                ui.ctx(),
                &current.document,
                (current.session_id, current.revision),
            );
            studio.node_canvas_viewer(ui);
        });
        frame.textures_delta.clear();
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 12);
        let mut node_cleanup = CancelNodeOnDrop(
            studio
                .authoring
                .nodes
                .workflows
                .canvas_state
                .pending_cancel
                .clone(),
        );
        assert!(studio.timeline_route_gate.is_suppressed());
        assert!(!epochs.is_work_current(ticket_before_route));
        assert_eq!(studio.requested, None);
        assert_eq!(studio.background_requested, None);
        assert_eq!(studio.preview_cache.generation, preserved_generation);
        assert!(studio.preview_cache.contains(5));

        // The first Node paint publishes its viewer rectangle. Let the shared
        // Timeline scheduler observe that final display extent once before
        // checking that subsequent suppressed ticks keep a stable ticket.
        let current = studio.session.snapshot();
        studio.request_render_with_snapshot(
            &context,
            &current.document,
            (current.session_id, current.revision),
        );
        let suppressed_ticket = epochs.ticket();
        let node_deadline = Instant::now() + Duration::from_secs(60);
        while studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .get_gpu(12)
            .is_none()
            && Instant::now() < node_deadline
        {
            let mut frame = context.run_ui(raw_input(), |ui| {
                let current = studio.session.snapshot();
                studio.request_render_with_snapshot(
                    ui.ctx(),
                    &current.document,
                    (current.session_id, current.revision),
                );
                studio.node_canvas_viewer(ui);
            });
            frame.textures_delta.clear();
            if node_cleanup.0.is_none() {
                node_cleanup.0 = studio
                    .authoring
                    .nodes
                    .workflows
                    .canvas_state
                    .pending_cancel
                    .clone();
            }
            assert_eq!(
                epochs.ticket(),
                suppressed_ticket,
                "suppressed ticks must not churn Timeline epochs"
            );
            assert_eq!(studio.requested, None);
            assert_eq!(studio.background_requested, None);
            std::thread::yield_now();
        }
        let node_state = &studio.authoring.nodes.workflows.canvas_state;
        assert!(
            node_state.cache.get_gpu(12).is_some(),
            "the selected Composition Input worker must finish and cache frame 12; status={}",
            studio.status
        );
        assert!(node_state.pending.is_none());
        assert!(
            studio.status.find("GPU_RESOURCE_BUDGET").is_none(),
            "{}",
            studio.status
        );
        assert!(
            studio.preview_cache.contains(5),
            "viewer handoff preserves completed in-scope Timeline cache"
        );
        assert!(
            studio.shown.is_none(),
            "a late Timeline completion must not become the current shown frame"
        );
        assert!(studio.native_preview_key.is_none());

        // The in-scope Timeline cache above was preserved at Half quality.
        // Now reproduce the reported Node Full/frame-24 route; quality change
        // invalidates the prior cache scope, and the endpoint samples feather
        // 6px / expansion 4px while both native GPU effects remain attached.
        let half_timeline_generation = studio.preview_cache.generation;
        let half_node_generation = studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .generation;
        studio.ux.prefs.preview_divisor = 1;
        studio.authoring.nodes.workflows.preview_frame = 24;
        let full_node_deadline = Instant::now() + Duration::from_secs(60);
        let mut full_quality_ticket = None;
        while studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .get_gpu(24)
            .is_none()
            && Instant::now() < full_node_deadline
        {
            let mut frame = context.run_ui(raw_input(), |ui| {
                let current = studio.session.snapshot();
                studio.request_render_with_snapshot(
                    ui.ctx(),
                    &current.document,
                    (current.session_id, current.revision),
                );
                studio.node_canvas_viewer(ui);
            });
            frame.textures_delta.clear();
            if node_cleanup.0.is_none() {
                node_cleanup.0 = studio
                    .authoring
                    .nodes
                    .workflows
                    .canvas_state
                    .pending_cancel
                    .clone();
            }
            let current_ticket = epochs.ticket();
            if let Some(settled) = full_quality_ticket {
                assert_eq!(current_ticket, settled);
            } else {
                full_quality_ticket = Some(current_ticket);
            }
            assert_eq!(studio.requested, None);
            assert_eq!(studio.background_requested, None);
            std::thread::yield_now();
        }
        let full_node_state = &studio.authoring.nodes.workflows.canvas_state;
        assert!(
            full_node_state.cache.get_gpu(24).is_some(),
            "the selected Composition Input Full preview must finish frame 24; status={}",
            studio.status
        );
        assert!(
            full_node_state.cache.generation > half_node_generation,
            "Node quality change should invalidate its prior Half cache"
        );
        assert!(
            studio.preview_cache.generation > half_timeline_generation,
            "Timeline quality change should invalidate its old Half cache scope"
        );
        assert!(studio.timeline_route_gate.is_suppressed());
        assert_eq!(studio.requested, None);
        assert_eq!(studio.background_requested, None);
        assert!(
            studio.status.find("GPU_RESOURCE_BUDGET").is_none(),
            "{}",
            studio.status
        );
        assert_eq!(
            aetherflow_headless::plugin_api::cpu_effect_worker_stats(),
            Default::default()
        );
        assert_eq!(
            aetherflow_headless::render::cpu_pixel_path_counters(),
            Default::default()
        );

        // Exercise a full Node playback cache at Full quality while advancing
        // the playhead faster than the GPU can finish each requested frame.
        // Frame-only changes must keep a valid same-scene worker alive; the
        // shared admission permit must prevent canceled route workers from
        // overlapping any replacement render.
        studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .clear_frames();
        studio.authoring.nodes.workflows.canvas_state.playback = Some((Instant::now(), 0));
        for frame_id in 0..8 {
            studio.authoring.nodes.workflows.preview_frame = frame_id;
            studio.authoring.nodes.workflows.canvas_state.playback =
                Some((Instant::now(), frame_id));
            let mut frame = context.run_ui(raw_input(), |ui| {
                let current = studio.session.snapshot();
                studio.request_render_with_snapshot(
                    ui.ctx(),
                    &current.document,
                    (current.session_id, current.revision),
                );
                studio.node_canvas_viewer(ui);
            });
            frame.textures_delta.clear();
        }
        for frame_id in 0..36 {
            let deadline = Instant::now() + Duration::from_secs(90);
            while studio
                .authoring
                .nodes
                .workflows
                .canvas_state
                .cache
                .get_gpu(frame_id)
                .is_none()
                && Instant::now() < deadline
            {
                studio.authoring.nodes.workflows.preview_frame = frame_id;
                studio.authoring.nodes.workflows.canvas_state.playback =
                    Some((Instant::now(), frame_id));
                let mut frame = context.run_ui(raw_input(), |ui| {
                    let current = studio.session.snapshot();
                    studio.request_render_with_snapshot(
                        ui.ctx(),
                        &current.document,
                        (current.session_id, current.revision),
                    );
                    studio.node_canvas_viewer(ui);
                });
                frame.textures_delta.clear();
                assert!(
                    studio.status.find("GPU_RESOURCE_BUDGET").is_none(),
                    "Node Full playback frame {frame_id}: {}",
                    studio.status
                );
                std::thread::yield_now();
            }
            assert!(
                studio
                    .authoring
                    .nodes
                    .workflows
                    .canvas_state
                    .cache
                    .get_gpu(frame_id)
                    .is_some(),
                "Node Full playback must cache frame {frame_id}; status={}",
                studio.status
            );
        }
        studio.authoring.nodes.workflows.canvas_state.playback = None;
        assert_eq!(epochs.preview_job_counts(), (0, 1));
        assert!(
            studio
                .authoring
                .nodes
                .workflows
                .canvas_state
                .cache
                .cached_frames()
                .iter()
                .all(|frame_id| (0..36).contains(frame_id)),
            "playback cache must contain only the expected 36-frame range"
        );
        for frame_id in 0..36 {
            assert!(studio
                .authoring
                .nodes
                .workflows
                .canvas_state
                .cache
                .get_gpu(frame_id)
                .is_some());
        }

        // Start a second Node render, then leave while its receiver is still
        // pending. The route exit cancels it and clears its key without losing
        // the completed frame-24 cache entry.
        let frame_24 = studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .get_gpu(24)
            .expect("Full frame 24 remains cached")
            .clone();
        studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .clear_frames();
        studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .insert_gpu(24, frame_24);
        studio.authoring.nodes.workflows.preview_frame = 25;
        let mut frame = context.run_ui(raw_input(), |ui| {
            studio.node_canvas_viewer(ui);
        });
        frame.textures_delta.clear();
        let node_cancel = studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .pending_cancel
            .clone()
            .expect("frame 25 should start a pending Node render");
        node_cleanup.0 = Some(node_cancel.clone());

        // Returning to Timeline re-enables foreground work; use an uncached
        // frame so this proves scheduling resumes instead of hitting the seed.
        studio.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::Timeline;
        studio.frame = 6;
        let current = studio.session.snapshot();
        studio.request_render_with_snapshot(
            &context,
            &current.document,
            (current.session_id, current.revision),
        );
        assert!(node_cancel.load(std::sync::atomic::Ordering::Acquire));
        assert!(studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .pending
            .is_none());
        assert!(studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .requested
            .is_empty());
        assert!(studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .get_gpu(24)
            .is_some());
        assert_eq!(studio.requested, Some((ui_identity.0, ui_identity.1, 6)));
        let resume_deadline = Instant::now() + Duration::from_secs(60);
        while !studio.preview_cache.contains(6) && Instant::now() < resume_deadline {
            let current = studio.session.snapshot();
            studio.request_render_with_snapshot(
                &context,
                &current.document,
                (current.session_id, current.revision),
            );
            assert!(!studio.timeline_route_gate.is_suppressed());
            if studio.preview_cache.contains(6) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(
            studio.preview_cache.contains(6),
            "Timeline foreground rendering must resume after leaving Node preview; status={}",
            studio.status
        );
        assert!(
            studio.status.find("GPU_RESOURCE_BUDGET").is_none(),
            "{}",
            studio.status
        );
        assert_eq!(
            aetherflow_headless::plugin_api::cpu_effect_worker_stats(),
            Default::default()
        );
        assert_eq!(
            aetherflow_headless::render::cpu_pixel_path_counters(),
            Default::default()
        );
    }

    #[test]
    fn idle_viewer_inputs_reuse_workflow_parse_and_built_preview() {
        let document = aetherflow_headless::editor::blank();
        let expected_book = wf::read(&document).unwrap();
        let mut book_cache = WorkflowBookCache::default();
        let mut book_reads = 0;
        let first = book_cache
            .get_or_load((17, 4), || {
                book_reads += 1;
                Ok(expected_book.clone())
            })
            .unwrap();
        let second = book_cache
            .get_or_load((17, 4), || {
                book_reads += 1;
                Ok(expected_book.clone())
            })
            .unwrap();
        assert_eq!(book_reads, 1);
        assert_eq!(first, second);
        book_cache
            .get_or_load((17, 5), || {
                book_reads += 1;
                Ok(expected_book.clone())
            })
            .unwrap();
        assert_eq!(book_reads, 2, "a changed revision reloads the book");
        let mut failed_reads = 0;
        let mut failed_cache = WorkflowBookCache::default();
        assert!(failed_cache
            .get_or_load((17, 6), || {
                failed_reads += 1;
                Err("invalid workflow book".into())
            })
            .is_err());
        assert!(failed_cache
            .get_or_load((17, 6), || {
                failed_reads += 1;
                Err("invalid workflow book".into())
            })
            .is_err());
        assert_eq!(failed_reads, 1, "a stable parse failure is cached");

        let mut preview_cache = PreviewBuildCache::default();
        let mut builds = 0;
        let workflow = expected_book.workflows[0].clone();
        let first = preview_cache
            .get_or_build("17:5:workflow:output:drag-a".into(), || {
                builds += 1;
                Ok(super::PreviewBuild {
                    workflow: workflow.clone(),
                    document: document.clone(),
                })
            })
            .unwrap();
        let second = preview_cache
            .get_or_build("17:5:workflow:output:drag-a".into(), || {
                builds += 1;
                Ok(super::PreviewBuild {
                    workflow: workflow.clone(),
                    document: document.clone(),
                })
            })
            .unwrap();
        assert_eq!(builds, 1);
        assert!(std::sync::Arc::ptr_eq(&first, &second));
        preview_cache
            .get_or_build("17:5:workflow:output:drag-b".into(), || {
                builds += 1;
                Ok(super::PreviewBuild {
                    workflow: workflow.clone(),
                    document: document.clone(),
                })
            })
            .unwrap();
        assert_eq!(builds, 2, "a changed drag fingerprint rebuilds preview");
        preview_cache
            .get_or_build("17:6:workflow:output:drag-b".into(), || {
                builds += 1;
                Ok(super::PreviewBuild {
                    workflow: workflow.clone(),
                    document: document.clone(),
                })
            })
            .unwrap();
        assert_eq!(builds, 3, "a changed document revision rebuilds preview");
    }

    #[test]
    fn node_cache_scope_reuses_frames_and_rejects_old_revisions_and_purges() {
        let mut state = super::CanvasState::default();
        let ctx = egui::Context::default();
        state.cache_scope("session1:revision1:purge0:workflow");
        let texture = ctx.load_texture(
            "fixture",
            egui::ColorImage::new([2, 2], vec![egui::Color32::RED; 4]),
            Default::default(),
        );
        state.cache.insert(4, texture);
        state.requested = "frame4".into();
        state.cache_scope("session1:revision1:purge0:workflow");
        assert!(state.cache.get(4).is_some());
        assert_eq!(state.requested, "frame4");
        assert_eq!(state.cache.bytes, 16);
        let cancel = Arc::new(AtomicBool::new(false));
        state.pending_cancel = Some(cancel.clone());
        let (sender, receiver) = mpsc::sync_channel(1);
        drop(sender);
        state.pending = Some(receiver);
        state.cache_scope("session1:revision2:purge0:workflow");
        assert!(cancel.load(Ordering::Acquire));
        assert!(state.pending.is_none());
        assert!(state.cache.get(4).is_none());
        assert!(state.requested.is_empty());
        let texture = ctx.load_texture(
            "session-change-fixture",
            egui::ColorImage::new([1, 1], vec![egui::Color32::WHITE]),
            Default::default(),
        );
        state.cache.insert(9, texture);
        state.cache_scope("session2:revision2:purge0:workflow");
        assert!(
            state.cache.get(9).is_none(),
            "a new session invalidates old viewer frames"
        );
        let generation = state.cache.generation;
        state.cache_scope("session2:revision2:purge1:workflow");
        assert!(state.cache.generation > generation);
        assert_eq!(state.cache.budget, 256 * 1024 * 1024);
    }

    #[test]
    fn leaving_node_view_cancels_pending_request_preserves_cache_and_allows_return_frame() {
        let mut state = super::CanvasState::default();
        let context = egui::Context::default();
        state.cache_scope("session:revision:node-view");
        state.cache.insert(
            4,
            context.load_texture(
                "node-route-exit-cache",
                egui::ColorImage::new([1, 1], vec![egui::Color32::WHITE]),
                Default::default(),
            ),
        );
        state.selected.insert("selected-composition".into());
        state.displayed_frame = Some(4);
        state.requested = "frame-5-request".into();

        let cancel = Arc::new(AtomicBool::new(false));
        let (_sender, receiver) = mpsc::sync_channel(1);
        state.pending = Some(receiver);
        state.pending_cancel = Some(cancel.clone());

        state.cancel_for_route_exit();

        assert!(cancel.load(Ordering::Acquire));
        assert!(state.pending.is_none());
        assert!(state.pending_cancel.is_none());
        assert!(state.requested.is_empty());
        assert!(state.cache.get(4).is_some());
        assert_eq!(state.displayed_frame, Some(4));
        assert!(state.selected.contains("selected-composition"));
        assert_ne!(state.requested, "frame-5-request");
    }

    use super::*;
    #[test]
    fn workflow_nodes_copy_paste_and_duplicate_remap_only_internal_links_and_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut document = editor::blank();
        let mut workflow = wf::new_workflow("copy", "Copy Test");
        let source = wf::new_node(&workflow, "object");
        workflow.nodes.push(source.clone());
        let mut effect = wf::new_node(&workflow, "effect:blur");
        effect.inputs[0] = Some(wf::Link {
            node: source.id.clone(),
            port: "Image".into(),
        });
        workflow.nodes.push(effect.clone());
        let mut viewer = wf::new_node(&workflow, "image_output");
        viewer.inputs[0] = Some(wf::Link {
            node: effect.id.clone(),
            port: "Image".into(),
        });
        workflow.nodes.push(viewer.clone());
        wf::store(
            &mut document,
            &wf::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        studio.replace_project(document.clone());
        let baseline = studio.session.snapshot().document;
        studio.authoring.nodes.workflows.active = "copy".into();
        studio.authoring.nodes.workflows.selected_nodes =
            [source.id.clone(), effect.id.clone()].into_iter().collect();
        studio.authoring.nodes.workflows.selected = Some(effect.id.clone());
        studio.ux.hover_panel = "Node Editor".into();
        let ctx = egui::Context::default();

        studio.dispatch("copy", &ctx);
        studio.dispatch("paste", &ctx);
        let pasted = studio.session.snapshot().document;
        let pasted_workflow = &wf::read(&pasted).unwrap().workflows[0];
        assert_eq!(pasted_workflow.nodes.len(), 5);
        let selected = &studio.authoring.nodes.workflows.selected_nodes;
        assert_eq!(selected.len(), 2);
        let new_source = pasted_workflow
            .nodes
            .iter()
            .find(|node| selected.contains(&node.id) && node.kind == "object")
            .unwrap();
        let new_effect = pasted_workflow
            .nodes
            .iter()
            .find(|node| selected.contains(&node.id) && node.kind == "effect")
            .unwrap();
        assert_ne!(new_source.id, source.id);
        assert_ne!(new_effect.id, effect.id);
        assert_eq!(new_effect.inputs[0].as_ref().unwrap().node, new_source.id);
        assert_eq!(
            pasted_workflow
                .nodes
                .iter()
                .find(|node| node.id == viewer.id)
                .unwrap()
                .inputs[0]
                .as_ref()
                .unwrap()
                .node,
            effect.id,
            "pasting does not rewire existing downstream nodes"
        );
        assert_eq!(
            new_source.position,
            [source.position[0] + 36., source.position[1] + 36.]
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, baseline);

        studio.authoring.nodes.workflows.selected_nodes =
            [source.id.clone(), effect.id.clone()].into_iter().collect();
        studio.authoring.nodes.workflows.selected = Some(effect.id.clone());
        studio.dispatch("duplicate", &ctx);
        let duplicated = studio.session.snapshot().document;
        assert_eq!(wf::read(&duplicated).unwrap().workflows[0].nodes.len(), 5);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, baseline);

        studio.ux.hover_panel = "Timeline".into();
        studio.ux.selected = ["solid-blue".to_owned()].into_iter().collect();
        studio.dispatch("duplicate", &ctx);
        let timeline_duplicate = studio.session.snapshot().document;
        assert_eq!(timeline_duplicate.composition().layers.len(), 2);
        assert_eq!(
            wf::read(&timeline_duplicate).unwrap().workflows[0]
                .nodes
                .len(),
            3
        );
    }

    #[test]
    fn viewer_multi_selection_moves_local_instances_and_cancels_atomically() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        doc.assets[0].size = [80., 80.];
        let mut w = wf::new_workflow("group", "Group");
        w.width = 400;
        w.height = 300;
        for x in [-80., 80.] {
            let mut n = wf::new_node(&w, "object");
            wf::bind(&doc, &mut n, &doc.assets[0].id).unwrap();
            n.instance.offset = [x, 0.];
            w.nodes.push(n);
        }
        let mut stack = wf::new_node(&w, "layer_stack");
        stack.inputs.truncate(2);
        for (i, id) in ["node-1", "node-2"].iter().enumerate() {
            stack.inputs[i] = Some(wf::Link {
                node: (*id).into(),
                port: "Image".into(),
            });
        }
        w.nodes.push(stack);
        let mut viewer = wf::new_node(&w, "image_output");
        viewer.inputs[0] = Some(wf::Link {
            node: "node-3".into(),
            port: "Image".into(),
        });
        w.nodes.push(viewer);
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
        let run = |s: &mut Studio, mut events: Vec<egui::Event>, modifiers| {
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400., 340.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| s.node_canvas_viewer(ui),
            );
            out.textures_delta.clear();
        };
        let button = |pos, pressed, modifiers| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let left = egui::pos2(130., 168.);
        let right = egui::pos2(270., 168.);
        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        run(&mut s, vec![], Default::default());
        let revision = s.session.revision();
        let from = egui::pos2(65., 120.);
        let to = egui::pos2(330., 235.);
        for events in [
            vec![
                egui::Event::PointerMoved(from),
                button(from, true, Default::default()),
            ],
            vec![egui::Event::PointerMoved(to)],
            vec![button(to, false, Default::default())],
        ] {
            run(&mut s, events, Default::default());
        }
        assert_eq!(
            s.authoring.nodes.workflows.canvas_state.selected.len(),
            2,
            "marquee selects both"
        );
        assert_eq!(
            s.session.revision(),
            revision,
            "selection is not a document edit"
        );
        let alt = egui::Modifiers {
            alt: true,
            ..Default::default()
        };
        let end = egui::pos2(155., 235.);
        run(
            &mut s,
            vec![egui::Event::PointerMoved(from), button(from, true, alt)],
            alt,
        );
        run(&mut s, vec![egui::Event::PointerMoved(end)], alt);
        assert_eq!(
            s.authoring.nodes.workflows.canvas_state.selected.len(),
            1,
            "Alt marquee subtracts"
        );
        run(
            &mut s,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: alt,
            }],
            alt,
        );
        run(&mut s, vec![button(end, false, alt)], alt);
        assert_eq!(
            s.authoring.nodes.workflows.canvas_state.selected.len(),
            2,
            "Escape restores selection"
        );
        let background = egui::pos2(30., 300.);
        for pressed in [true, false] {
            run(
                &mut s,
                vec![
                    egui::Event::PointerMoved(background),
                    button(background, pressed, Default::default()),
                ],
                Default::default(),
            );
        }
        let command = egui::Modifiers {
            command: true,
            ..Default::default()
        };
        run(
            &mut s,
            vec![egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: command,
            }],
            command,
        );
        assert_eq!(
            s.authoring.nodes.workflows.canvas_state.selected.len(),
            2,
            "select all visible instances"
        );
        for pressed in [true, false] {
            run(
                &mut s,
                vec![
                    egui::Event::PointerMoved(background),
                    button(background, pressed, Default::default()),
                ],
                Default::default(),
            );
        }
        for (point, mods) in [(left, egui::Modifiers::default()), (right, shift)] {
            for pressed in [true, false] {
                run(
                    &mut s,
                    vec![
                        egui::Event::PointerMoved(point),
                        button(point, pressed, mods),
                    ],
                    mods,
                );
            }
        }
        assert_eq!(s.authoring.nodes.workflows.canvas_state.selected.len(), 2);
        let revision = s.session.revision();
        let end = left + egui::vec2(25., 12.);
        run(
            &mut s,
            vec![
                egui::Event::PointerMoved(left),
                button(left, true, Default::default()),
            ],
            Default::default(),
        );
        run(
            &mut s,
            vec![egui::Event::PointerMoved(end)],
            Default::default(),
        );
        run(
            &mut s,
            vec![button(end, false, Default::default())],
            Default::default(),
        );
        assert_eq!(s.session.revision(), revision + 1);
        let after = s.session.snapshot().document;
        assert_eq!(after.assets, doc.assets);
        assert_eq!(after.compositions, doc.compositions);
        let w = wf::read(&after).unwrap().workflows.remove(0);
        let a = w.nodes[0].instance.offset;
        let b = w.nodes[1].instance.offset;
        assert!((b[0] - a[0] - 160.).abs() < 1e-6);
        assert!((b[1] - a[1]).abs() < 1e-6);
        assert!(a[0] > -60. && a[1] > 10.);
        let reopened =
            aetherflow_headless::document::Document::parse(&serde_json::to_vec(&after).unwrap())
                .unwrap();
        let build = |d: &aetherflow_headless::document::Document| {
            let w = wf::read(d).unwrap().workflows.remove(0);
            wf::build(d, &w, "node-4").unwrap().0
        };
        let rendered = render::at_frame(&build(&after), 0).unwrap();
        assert_eq!(
            rendered.pixels,
            render::at_frame(&build(&reopened), 0).unwrap().pixels
        );
        assert_ne!(
            rendered.pixels,
            render::at_frame(&build(&doc), 0).unwrap().pixels
        );
        // A second group drag is disposable until release; Escape cancels all members.
        run(
            &mut s,
            vec![
                egui::Event::PointerMoved(end),
                button(end, true, Default::default()),
            ],
            Default::default(),
        );
        run(
            &mut s,
            vec![egui::Event::PointerMoved(end + egui::vec2(20., 10.))],
            Default::default(),
        );
        run(
            &mut s,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            Default::default(),
        );
        run(
            &mut s,
            vec![button(end, false, Default::default())],
            Default::default(),
        );
        assert_eq!(s.session.snapshot().document, after);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, doc);
        s.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::NodeEditor;
        // This regression calls the unified graph-preview body directly, so give it
        // the same composition-panel focus that the docked smart viewer normally has.
        s.ux.hover_panel = "Composition".into();
        s.delete_workflow_node();
        let deleted = s.session.snapshot().document;
        assert_eq!(deleted.assets, doc.assets);
        assert_eq!(deleted.compositions, doc.compositions);
        let nodes = wf::read(&deleted).unwrap().workflows.remove(0).nodes;
        assert_eq!(nodes.len(), 2);
        assert!(nodes.iter().any(|n| n.kind == "image_output"));
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, doc);
        // Background click clears both selected instances without authoring an edit.
        for pressed in [true, false] {
            let p = egui::pos2(30., 300.);
            run(
                &mut s,
                vec![
                    egui::Event::PointerMoved(p),
                    button(p, pressed, Default::default()),
                ],
                Default::default(),
            );
        }
        assert!(s.authoring.nodes.workflows.canvas_state.selected.is_empty());
    }
    #[test]
    fn viewer_drag_edits_local_instance_in_one_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        doc.assets[0].size = [100., 100.];
        let mut w = wf::new_workflow("viewer", "Viewer Test");
        w.width = 400;
        w.height = 300;
        let mut object = wf::new_node(&w, "object");
        wf::bind(&doc, &mut object, &doc.assets[0].id).unwrap();
        w.nodes.push(object);
        let mut viewer = wf::new_node(&w, "image_output");
        viewer.inputs[0] = Some(wf::Link {
            node: "node-1".into(),
            port: "Image".into(),
        });
        w.nodes.push(viewer);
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
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400., 340.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| s.node_canvas_viewer(ui),
            );
            out.textures_delta.clear();
        };
        run(&mut s, vec![]);
        let revision = s.session.revision();
        let start = egui::pos2(205., 168.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut s,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        run(
            &mut s,
            vec![egui::Event::PointerMoved(start + egui::vec2(30., 15.))],
        );
        run(&mut s, vec![button(start + egui::vec2(30., 15.), false)]);
        let after = s.session.snapshot().document;
        assert_eq!(after.assets, doc.assets);
        assert_eq!(after.compositions, doc.compositions);
        assert_eq!(s.session.revision(), revision + 1);
        assert!(
            wf::read(&after).unwrap().workflows[0].nodes[0]
                .instance
                .offset[0]
                > 20.
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, doc);
        s.authoring.nodes.workflows.selected = Some("node-2".into());
        s.delete_workflow_node();
        assert_eq!(s.session.snapshot().document, doc);
        let revision = s.session.revision();
        s.drop_workflow_items(
            &[doc.assets[0].id.clone(), doc.assets[0].id.clone()],
            egui::pos2(20., 30.),
        );
        assert_eq!(s.session.revision(), revision + 1);
        let inserted = s.session.snapshot().document;
        assert_eq!(inserted.assets, doc.assets);
        assert_eq!(inserted.compositions, doc.compositions);
        assert_eq!(wf::read(&inserted).unwrap().workflows[0].nodes.len(), 4);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, doc);
    }
}
