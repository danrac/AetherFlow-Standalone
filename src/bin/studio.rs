#[path = "studio_support/alpha.rs"]
mod alpha;
#[path = "studio_support/artwork_ui.rs"]
mod artwork_ui;
#[path = "studio_support/authoring.rs"]
mod authoring;
#[path = "studio_support/captions_ui.rs"]
mod captions_ui;
#[path = "studio_support/chroma_ui.rs"]
mod chroma_ui;
#[path = "studio_support/color_adjustments_ui.rs"]
mod color_adjustments_ui;
#[path = "studio_support/comp_gizmo.rs"]
mod comp_gizmo;
#[path = "studio_support/composition_nodes.rs"]
mod composition_nodes;
#[path = "studio_support/crash_report_ui.rs"]
mod crash_report_ui;
#[path = "studio_support/detail_preview.rs"]
mod detail_preview;
#[path = "studio_support/docking.rs"]
mod docking;
#[path = "studio_support/editor_camera_ui.rs"]
mod editor_camera_ui;
#[path = "studio_support/expressions_ui.rs"]
mod expressions_ui;
#[path = "studio_support/font_panel.rs"]
mod font_panel;
#[path = "studio_support/four_views.rs"]
mod four_views;
#[path = "studio_support/generation_ui.rs"]
mod generation_ui;
#[path = "studio_support/graph_speed.rs"]
mod graph_speed;
#[path = "studio_support/graph_tangents.rs"]
mod graph_tangents;
#[path = "studio_support/history_panel.rs"]
mod history_panel;
#[path = "studio_support/icons.rs"]
mod icons;
#[cfg(test)]
#[path = "studio_support/interaction_regressions.rs"]
mod interaction_regressions;
#[path = "studio_support/key_selection.rs"]
mod key_selection;
#[path = "studio_support/markers_ui.rs"]
mod markers_ui;
#[cfg(target_os = "macos")]
#[path = "studio_support/menus.rs"]
mod menus;
#[path = "studio_support/modifiers_ui.rs"]
mod modifiers_ui;
#[path = "studio_support/node_editor.rs"]
mod node_editor;
#[cfg(target_os = "macos")]
#[path = "studio_support/open_documents.rs"]
mod open_documents;
#[cfg(test)]
#[path = "studio_support/panel_stack.rs"]
mod panel_stack;
#[path = "studio_support/pen.rs"]
mod pen;
#[path = "studio_support/playback_metrics.rs"]
mod playback_metrics;
#[path = "studio_support/point_editor.rs"]
mod point_editor;
#[path = "studio_support/preview.rs"]
mod preview;
#[path = "studio_support/project_preview.rs"]
mod project_preview;
#[path = "studio_support/project_properties.rs"]
mod project_properties;
#[cfg(test)]
#[path = "studio_support/property_ui_capture.rs"]
mod property_ui_capture;
#[path = "studio_support/recovery_ui.rs"]
mod recovery_ui;
#[path = "studio_support/release_updates.rs"]
mod release_updates;
#[path = "studio_support/render_control.rs"]
mod render_control;
#[path = "studio_support/roto_ui.rs"]
mod roto_ui;
#[path = "studio_support/rulers.rs"]
mod rulers;
#[path = "studio_support/runtime_catalog.rs"]
mod runtime_catalog;
#[path = "studio_support/scripts_ui.rs"]
mod scripts_ui;
#[path = "studio_support/shots.rs"]
mod shots;
#[cfg(target_os = "macos")]
#[path = "studio_support/storyboard_ui.rs"]
mod storyboard_ui;
#[path = "studio_support/text_geometry_ui.rs"]
mod text_geometry_ui;
#[path = "studio_support/theme.rs"]
mod theme;
#[path = "studio_support/timeline_columns.rs"]
mod timeline_columns;
#[path = "studio_support/timeline_commands.rs"]
mod timeline_commands;
#[path = "studio_support/timeline_layout.rs"]
mod timeline_layout;
#[path = "studio_support/timeline_zoom.rs"]
mod timeline_zoom;
#[path = "studio_support/tracking_ui.rs"]
mod tracking_ui;
#[path = "studio_support/transport.rs"]
mod transport;
#[path = "studio_support/ux.rs"]
mod ux;
#[path = "studio_support/view_navigation.rs"]
mod view_navigation;
#[path = "studio_support/workflows_ui.rs"]
mod workflows_ui;
#[path = "studio_support/workspace.rs"]
mod workspace;
#[path = "studio_support/workspace_presets.rs"]
mod workspace_presets;
use aetherflow_headless::{
    document::{Document, Layer, Time},
    editor, evaluate, export, movie, parenting, render,
    session::{Command, Session},
    storage,
};
use eframe::egui::{self, Color32, Rect, Vec2};
use render_control::{Epochs as RenderEpochs, Priority as RenderPriority, Ticket as RenderTicket};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering},
        mpsc, Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};

/// User-facing release line shown in the startup card. Keep this in sync with
/// the bundle's `CFBundleShortVersionString` when packaging a release.
const APP_VERSION: &str = include_str!("../../APP_VERSION");

struct RenderRequest {
    divisor: u32,
    display_extent: [u32; 2],
    resident_frame: Option<Arc<aetherflow_headless::gpu_frame::GpuFrame>>,
    view: Option<aetherflow_headless::editor_camera::Navigation>,
    priority: RenderPriority,
    ticket: RenderTicket,
    generation: u64,
    doc: Document,
    revision: u64,
    frame: i64,
    session: u64,
    started: Instant,
}
struct RenderResult {
    divisor: u32,
    view: Option<aetherflow_headless::editor_camera::Navigation>,
    generation: u64,
    revision: u64,
    frame: i64,
    session: u64,
    started: Instant,
    priority: RenderPriority,
    ticket: RenderTicket,
    result: RenderOutcome,
}
#[derive(Clone)]
struct FailedPreview {
    scope: RenderScopeKey,
    frame: i64,
    generation: u64,
    message: String,
}
enum RenderOutcome {
    #[cfg(test)]
    Ready(egui::ColorImage, String),
    ReadyGpu(
        Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
        String,
        Arc<aetherflow_headless::gpu_frame::GpuFrame>,
    ),
    Failed(String),
    Superseded,
}
struct NativePreviewTexture {
    id: egui::TextureId,
    output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
}
fn free_native_texture(renderer: &mut eframe::egui_wgpu::Renderer, id: egui::TextureId) {
    renderer.free_texture(&id);
}
fn release_native_previews(
    renderer: &mut eframe::egui_wgpu::Renderer,
    previews: impl IntoIterator<Item = Option<NativePreviewTexture>>,
) {
    for preview in previews.into_iter().flatten() {
        free_native_texture(renderer, preview.id);
    }
}
enum RenderSenders {
    Priority(Arc<RenderQueueState>),
    Legacy(mpsc::SyncSender<RenderRequest>),
}
struct RenderQueueState {
    pending: Mutex<PendingRenders>,
    ready: Condvar,
    epochs: RenderEpochs,
    senders: AtomicUsize,
}
#[derive(Default)]
struct PendingRenders {
    foreground: Option<RenderRequest>,
    background: Option<RenderRequest>,
    closed: bool,
}
struct RenderReceiver(Arc<RenderQueueState>);
impl RenderReceiver {
    fn recv(&self) -> Option<RenderRequest> {
        let mut pending = self.0.pending.lock().ok()?;
        loop {
            if let Some(request) = pending.foreground.take() {
                return Some(request);
            }
            if let Some(request) = pending.background.take() {
                return Some(request);
            }
            if pending.closed {
                return None;
            }
            pending = self.0.ready.wait(pending).ok()?;
        }
    }
}
enum RenderResultReceiver {
    Priority(Arc<Mutex<PendingRenderResults>>),
    Legacy(mpsc::Receiver<RenderResult>),
}
struct RenderResultSender(Arc<Mutex<PendingRenderResults>>);
#[derive(Default)]
struct PendingRenderResults {
    foreground: Option<RenderResult>,
    background: Option<RenderResult>,
    closed: bool,
}
impl RenderResultSender {
    fn send(&self, result: RenderResult) -> bool {
        let Ok(mut pending) = self.0.lock() else {
            return false;
        };
        if pending.closed {
            return false;
        }
        match result.priority {
            RenderPriority::Foreground => pending.foreground = Some(result),
            RenderPriority::Background => pending.background = Some(result),
        }
        true
    }
}
impl Drop for RenderResultSender {
    fn drop(&mut self) {
        if let Ok(mut pending) = self.0.lock() {
            pending.closed = true;
        }
    }
}
impl RenderResultReceiver {
    fn try_recv(&self) -> Result<RenderResult, mpsc::TryRecvError> {
        match self {
            Self::Legacy(receiver) => receiver.try_recv(),
            Self::Priority(pending) => {
                let Ok(mut pending) = pending.lock() else {
                    return Err(mpsc::TryRecvError::Disconnected);
                };
                if let Some(result) = pending.foreground.take() {
                    Ok(result)
                } else if let Some(result) = pending.background.take() {
                    Ok(result)
                } else if pending.closed {
                    Err(mpsc::TryRecvError::Disconnected)
                } else {
                    Err(mpsc::TryRecvError::Empty)
                }
            }
        }
    }
}
impl From<mpsc::Receiver<RenderResult>> for RenderResultReceiver {
    fn from(receiver: mpsc::Receiver<RenderResult>) -> Self {
        Self::Legacy(receiver)
    }
}
fn render_result_queue() -> (RenderResultSender, RenderResultReceiver) {
    let pending = Arc::new(Mutex::new(PendingRenderResults::default()));
    (
        RenderResultSender(pending.clone()),
        RenderResultReceiver::Priority(pending),
    )
}
fn render_queue(epochs: RenderEpochs) -> (RenderSenders, RenderReceiver) {
    let state = Arc::new(RenderQueueState {
        pending: Mutex::new(PendingRenders::default()),
        ready: Condvar::new(),
        epochs,
        senders: AtomicUsize::new(1),
    });
    (
        RenderSenders::Priority(state.clone()),
        RenderReceiver(state),
    )
}
impl Clone for RenderSenders {
    fn clone(&self) -> Self {
        match self {
            Self::Priority(state) => {
                state.senders.fetch_add(1, Ordering::Relaxed);
                Self::Priority(state.clone())
            }
            Self::Legacy(sender) => Self::Legacy(sender.clone()),
        }
    }
}
impl From<mpsc::SyncSender<RenderRequest>> for RenderSenders {
    fn from(sender: mpsc::SyncSender<RenderRequest>) -> Self {
        Self::Legacy(sender)
    }
}
impl RenderSenders {
    fn try_send(&self, request: RenderRequest) -> bool {
        match self {
            Self::Legacy(sender) => sender.try_send(request).is_ok(),
            Self::Priority(state) => {
                let Ok(mut pending) = state.pending.lock() else {
                    return false;
                };
                if pending.closed {
                    return false;
                }
                match request.priority {
                    RenderPriority::Foreground => pending.foreground = Some(request),
                    RenderPriority::Background => pending.background = Some(request),
                }
                state.ready.notify_one();
                true
            }
        }
    }
}
impl Drop for RenderSenders {
    fn drop(&mut self) {
        if let Self::Priority(state) = self {
            if state.senders.fetch_sub(1, Ordering::AcqRel) == 1 {
                state.epochs.new_scope();
                if let Ok(mut pending) = state.pending.lock() {
                    pending.closed = true;
                    pending.foreground = None;
                    pending.background = None;
                    state.ready.notify_all();
                }
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
struct RenderScopeKey {
    session: u64,
    revision: u64,
    divisor: u32,
    display_extent: [u32; 2],
    view: Option<aetherflow_headless::editor_camera::Navigation>,
}
#[derive(Clone, Debug, PartialEq)]
struct ResidentPreviewFrameKey {
    session: u64,
    revision: u64,
    frame: i64,
    divisor: u32,
    view: Option<aetherflow_headless::editor_camera::Navigation>,
}
struct ResidentPreviewFrame {
    key: ResidentPreviewFrameKey,
    frame: Arc<aetherflow_headless::gpu_frame::GpuFrame>,
}
#[derive(Clone)]
enum Action {
    New,
    Example(Box<Document>),
    Recovered(Box<Document>),
    Open(PathBuf),
    Close,
}
struct KeyDrag {
    layer: String,
    target: key_selection::TrackTarget,
    revision: u64,
    track: aetherflow_headless::document::Track,
    key_time: Time,
    original: f64,
    origin_x: f32,
    frame: i64,
}
struct CompositionDraft {
    creating: bool,
    advanced: bool,
    lock_aspect: bool,
    scene_samples: u32,
    motion_blur: aetherflow_headless::document::MotionBlur,
    name: String,
    width: u32,
    height: u32,
    fps: Time,
    seconds: f64,
    error: String,
}
struct SolidDraft {
    session: u64,
    composition: String,
    name: String,
    size: [f64; 2],
    lock_aspect: bool,
    color: [f32; 4],
    error: String,
}
fn edit_dialog_dimensions(ui: &mut egui::Ui, size: &mut [f64; 2], lock: &mut bool, max: f64) {
    let [width, height] = *size;
    let edited_width = icons::property_row(ui, "Width", |ui| {
        let changed = ui
            .add(
                icons::Number::new(&mut size[0])
                    .range(1.0..=max)
                    .suffix(" px"),
            )
            .changed();
        ui.checkbox(lock, "Lock Aspect Ratio");
        changed
    });
    let edited_height = icons::property_row(ui, "Height", |ui| {
        ui.add(
            icons::Number::new(&mut size[1])
                .range(1.0..=max)
                .suffix(" px"),
        )
        .changed()
    });
    if *lock && width > 0. && height > 0. {
        if edited_width {
            size[1] = (size[0] * height / width).round().clamp(1., max);
        } else if edited_height {
            size[0] = (size[1] * width / height).round().clamp(1., max);
        }
    }
}

fn solid_settings_fields(
    ui: &mut egui::Ui,
    name: &mut String,
    size: &mut [f64; 2],
    color: &mut [f32; 4],
    lock_aspect: &mut bool,
    comp_size: [f64; 2],
) {
    ui.set_width(460.);
    ui.heading("Solid Settings");
    icons::property_row(ui, "Name", |ui| {
        ui.add_sized(
            [ui.available_width(), 22.],
            egui::TextEdit::singleline(name),
        );
    });
    ui.separator();
    ui.strong("Size");
    edit_dialog_dimensions(ui, size, lock_aspect, 8192.);
    icons::property_row(ui, "", |ui| {
        if ui.button("Make Comp Size").clicked() {
            *size = comp_size;
        }
    });
    ui.separator();
    icons::property_row(ui, "Color", |ui| {
        ui.color_edit_button_rgba_unmultiplied(color);
    });
}

fn solid_color_to_linear([r, g, b, a]: [f32; 4]) -> [f64; 4] {
    let [r, g, b] = [r, g, b].map(|channel| {
        let v = f64::from(channel);
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    [r, g, b, f64::from(a)]
}

fn solid_color_to_srgb([r, g, b, a]: [f64; 4]) -> [f32; 4] {
    let [r, g, b] = [r, g, b].map(|v| {
        if v <= 0.0031308 {
            (12.92 * v) as f32
        } else {
            (1.055 * v.powf(1. / 2.4) - 0.055) as f32
        }
    });
    [r, g, b, a as f32]
}

fn settings_dialog_actions(ui: &mut egui::Ui) -> (bool, bool) {
    ui.separator();
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let ok = ui
            .add(
                egui::Button::new("OK")
                    .min_size(egui::vec2(66., 22.))
                    .fill(ui.visuals().selection.bg_fill),
            )
            .clicked();
        (ok, ui.button("Cancel").clicked())
    })
    .inner
}

struct KeyDraft {
    layer: String,
    target: key_selection::TrackTarget,
    property: String,
    original_time: Time,
    original_frame: f64,
    frame: f64,
    position: [f64; 2],
    opacity: f64,
    session_id: u64,
    revision: u64,
    error: String,
}

fn mask_key_title(doc: &Document, layer_id: &str, property: &str) -> Option<String> {
    let (mask_id, leaf) = aetherflow_headless::mask_animation::address(property)?;
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)?;
    let (index, mask) = layer
        .masks
        .iter()
        .enumerate()
        .find(|(_, mask)| mask.id.as_deref() == Some(mask_id))?;
    let name = aetherflow_headless::mask_animation::display_name(mask, index);
    let property_name = match leaf {
        "opacity" => "Opacity",
        "feather" => "Feather",
        "expansion" => "Expansion",
        "path" => "Path",
        _ => return None,
    };
    Some(format!("{name} · {property_name}"))
}

fn mask_key_bounds(property: &str) -> Option<(f64, f64, &'static str)> {
    let (_, leaf) = aetherflow_headless::mask_animation::address(property)?;
    match leaf {
        "opacity" => Some((0.0, 100.0, "%")),
        "feather" => Some((0.0, 500.0, " px")),
        "expansion" => Some((-500.0, 500.0, " px")),
        _ => None,
    }
}

fn mask_key_display_value(property: &str, value: f64) -> Option<f64> {
    let (_, leaf) = aetherflow_headless::mask_animation::address(property)?;
    Some(if leaf == "opacity" {
        value * 100.0
    } else {
        value
    })
}

fn mask_key_value_from_display(property: &str, value: f64) -> Option<f64> {
    let (_, leaf) = aetherflow_headless::mask_animation::address(property)?;
    Some(if leaf == "opacity" {
        value / 100.0
    } else {
        value
    })
}
struct ExportJob {
    composition_name: String,
    started: std::time::Instant,
    encoding_movie: Arc<AtomicBool>,
    completed: Arc<AtomicI64>,
    cancel: Arc<AtomicBool>,
    total: i64,
    result: mpsc::Receiver<Result<export::Report, String>>,
    path: PathBuf,
}
impl Drop for ExportJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
struct Studio {
    crash_reports: crash_report_ui::State,
    particle_bake_job: Option<workspace::ParticleBakeJob>,
    recovery: recovery_ui::State,
    scripts: scripts_ui::State,
    #[cfg(target_os = "macos")]
    storyboard: storyboard_ui::State,
    captions: captions_ui::State,
    project_selection: String,
    item_editor: Option<workspace::ItemDraft>,
    expanded_layers: std::collections::BTreeSet<String>,
    layer_drag: Option<workspace::LayerDrag>,
    timeline_scrub: bool,
    last_timeline_scrub: Option<Instant>,
    clip_drag: Option<workspace::ClipDrag>,
    layer_marquee: Option<workspace::LayerMarquee>,
    project_drag: Option<workspace::ProjectDrag>,
    timeline_drop: Rect,
    rotation: f64,
    anchor: [f64; 2],
    authoring: authoring::State,
    scale: [f64; 2],
    audio: Option<workspace::AudioPlayback>,
    audio_key: Option<(u64, u64, Instant, i64)>,
    #[cfg(target_os = "macos")]
    menus: Option<menus::Menus>,
    show_inspector: bool,
    show_layers: bool,
    show_help: bool,
    show_splash: bool,
    update_check: Option<release_updates::State>,
    app_version: String,
    splash_texture: Option<NativePreviewTexture>,
    splash_logo: Option<NativePreviewTexture>,
    splash_texture_attempts: u8,
    splash_logo_attempts: u8,
    show_diagnostics: bool,
    workspace_generation: u64,
    history_gesture: Option<u64>,
    history_user_phase: bool,
    session: Session,
    settings: Option<CompositionDraft>,
    solid_draft: Option<SolidDraft>,
    key_editor: Option<KeyDraft>,
    export_dialog: bool,
    export_first: i64,
    export_last: i64,
    export_job: Option<ExportJob>,
    alpha: alpha::Alpha,
    ux: ux::State,
    last_export: Option<PathBuf>,
    selected: String,
    frame: i64,
    playing: bool,
    play_start: Instant,
    play_frame: i64,
    cache_intent: preview::CacheIntent,
    cache_cursor: i64,
    path: String,
    target: Option<(String, storage::SaveTarget)>,
    status: String,
    pending: Option<Action>,
    allow_close: bool,
    tx: RenderSenders,
    rx: RenderResultReceiver,
    requested: Option<(u64, u64, i64)>,
    background_requested: Option<(u64, u64, i64)>,
    foreground_demand: Option<(u64, u64, i64)>,
    render_scope: Option<RenderScopeKey>,
    render_epochs: RenderEpochs,
    timeline_route_gate: render_control::TimelineRouteGate,
    playback_metrics: playback_metrics::PlaybackMetrics,
    shown: Option<(u64, u64, i64)>,
    failed_preview: Option<FailedPreview>,
    texture: Option<egui::TextureHandle>,
    gpu_render_state: Option<eframe::egui_wgpu::RenderState>,
    gpu_device_lost: Option<String>,
    device_loss_staged_uncommitted: bool,
    native_preview: Option<NativePreviewTexture>,
    native_node_preview: Option<NativePreviewTexture>,
    native_workflow_preview: Option<NativePreviewTexture>,
    native_project_preview: Option<NativePreviewTexture>,
    native_detail_preview: Option<NativePreviewTexture>,
    native_item_preview: Option<NativePreviewTexture>,
    native_roto_preview: Option<NativePreviewTexture>,
    native_tracking_preview: Option<NativePreviewTexture>,
    native_chroma_preview: Option<NativePreviewTexture>,
    native_preview_key: Option<(u64, u64, i64)>,
    preview_composition: Option<String>,
    preview_divisor: u32,
    preview_display_extent: [u32; 2],
    preview_editor: Option<aetherflow_headless::editor_camera::Navigation>,
    shown_editor: Option<aetherflow_headless::editor_camera::Navigation>,
    pen: pen::State,
    detail: detail_preview::State,
    project_preview: project_preview::State,
    time_view: timeline_zoom::State,
    marker_state: markers_ui::State,
    tracking: tracking_ui::State,
    roto: roto_ui::State,
    shots: shots::State,
    artwork: artwork_ui::State,
    chroma: chroma_ui::State,
    color_adjustments: color_adjustments_ui::State,
    ramp_pick_viewer: Option<bool>,
    ramp_preview: workspace::RampPreview,
    preview_cache: preview::Cache,
    preview_cache_document: Option<Arc<Document>>,
    resident_preview_frame: Option<ResidentPreviewFrame>,
    backend: String,
    name: String,
    position: [f64; 2],
    opacity: f64,
    size: [f64; 2],
    color: [u8; 4],
    fields_for: Option<(u64, u64, i64, String)>,
    inspector_field_dirty: bool,
    drag: Option<[f64; 2]>,
    drag_delta: Vec2,
    drag_origin: Option<egui::Pos2>,
    pointer_frame: Option<u64>,
    edit_started: Option<Instant>,
    latencies: Vec<f64>,
    stale_count: u64,
    zoom: f32,
    key_drag: Option<KeyDrag>,
    key_pointer_frame: Option<u64>,
    pointer_trace: Vec<serde_json::Value>,
}

impl Drop for Studio {
    fn drop(&mut self) {
        self.playback_metrics.finish("application_exit");
        self.release_all_native_previews();
    }
}

impl Studio {
    fn timeline_playback_trace_spec(
        &self,
        doc: &Document,
        session: u64,
        revision: u64,
        divisor: u32,
    ) -> Option<playback_metrics::PlaybackSpec> {
        if !self.playback_metrics.enabled()
            || !self.playing
            || self.alpha.item_view
            || self.smart_viewer_is_node()
        {
            return None;
        }
        let (range_first, range_last) = match self.cache_intent {
            preview::CacheIntent::SpaceFillAndPlay { first, last }
            | preview::CacheIntent::RamFillAndPlay { first, last }
            | preview::CacheIntent::RamPlayCached { first, last } => (first, last),
            preview::CacheIntent::Idle => timeline_layout::work_area(doc),
        };
        let fps = doc.composition().fps;
        Some(playback_metrics::PlaybackSpec {
            route: playback_metrics::ViewerRoute::Timeline,
            viewer_target: doc.composition().id.clone(),
            session,
            revision,
            width: doc.composition().width,
            height: doc.composition().height,
            fps_num: fps.num as u32,
            fps_den: fps.den as u32,
            divisor,
            range_first,
            range_last,
            initial_frame: playback_metrics::timeline_initial_frame(
                self.play_frame,
                range_first,
                range_last,
            ),
            cached_frames_at_start: self.preview_cache.frame_count(),
            started: self.play_start,
        })
    }

    fn enter_gpu_device_loss(&mut self, reason: String) {
        if self.gpu_device_lost.is_some() {
            return;
        }
        self.gpu_device_lost = Some(reason.clone());
        self.render_epochs.new_scope();
        self.render_scope = None;
        self.requested = None;
        self.background_requested = None;
        self.foreground_demand = None;
        self.failed_preview = None;
        self.shown = None;
        self.shown_editor = None;
        self.preview_composition = None;
        self.native_preview_key = None;
        self.resident_preview_frame = None;
        self.preview_cache.purge();
        self.detail.cancel_pending();
        self.project_preview.cancel_pending();
        self.authoring.nodes.workflows.cancel_gpu_preview();
        self.chroma.clear_gpu_preview();
        self.color_adjustments.cancel_gpu_work();
        self.cancel_tracking_gpu_preview();
        self.cancel_roto_gpu_preview();
        if let Some(cancel) = &self.alpha.item_cancel {
            cancel.store(true, Ordering::Release);
        }
        self.alpha.item_pending = None;
        self.alpha.item_pending_key = None;
        self.alpha.item_cancel = None;
        self.alpha.item_texture = None;
        self.alpha.item_key = None;
        self.alpha.item_error = None;
        self.texture = None;
        self.release_all_native_previews();
        self.alpha.queue_running = false;
        if let Some(job) = self.export_job.as_ref() {
            job.cancel.store(true, Ordering::Release);
        }
        while let Ok(result) = self.rx.try_recv() {
            drop(result);
        }
        // Block new preview submissions and retire in-flight GPU work before
        // committing any staged editor fields. Valid values still commit; an
        // invalid draft remains visible and is reported below.
        self.device_loss_staged_uncommitted = !self.flush_fields();
        let snapshot = self.session.snapshot();
        self.recovery.request_device_loss_checkpoint(
            &snapshot,
            self.ux.prefs.automatic_recovery,
            self.session.dirty(),
        );
        self.status = format!("GPU device unavailable: {reason}");
    }

    fn release_native_preview(&self, preview: Option<NativePreviewTexture>) {
        let (Some(preview), Some(state)) = (preview, self.gpu_render_state.as_ref()) else {
            return;
        };
        release_native_previews(&mut state.renderer.write(), [Some(preview)]);
    }

    fn release_all_native_previews(&mut self) {
        let previews = self.take_native_previews();
        if let Some(state) = self.gpu_render_state.as_ref() {
            release_native_previews(&mut state.renderer.write(), previews);
        }
    }

    fn take_native_previews(&mut self) -> [Option<NativePreviewTexture>; 13] {
        [
            self.native_preview.take(),
            self.native_node_preview.take(),
            self.native_workflow_preview.take(),
            self.native_project_preview.take(),
            self.native_detail_preview.take(),
            self.native_item_preview.take(),
            self.native_roto_preview.take(),
            self.native_tracking_preview.take(),
            self.native_chroma_preview.take(),
            self.authoring.comp_gizmo.take_preview(),
            self.ramp_preview.take_texture(),
            self.splash_texture.take(),
            self.splash_logo.take(),
        ]
    }
}

fn preview_matches(completed: (u64, u64, i64), wanted: (u64, u64, i64)) -> bool {
    completed == wanted
}

fn linear(x: f64) -> f64 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// Pack the inspector's authored scalar color without invoking the CPU frame packer.
fn inspector_color_rgba8(color: [f64; 4]) -> [u8; 4] {
    let rgb = color[..3].iter().map(|component| {
        let value = (*component as f32) as f64;
        let encoded = if value <= 0.0031308 {
            12.92 * value
        } else {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        };
        (encoded.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8
    });
    let mut packed = [0_u8; 4];
    for (index, value) in rgb.enumerate() {
        packed[index] = value;
    }
    packed[3] = (color[3] * 255.0).round() as u8;
    packed
}

#[derive(Clone, Debug, serde::Serialize)]
struct PreviewGraphDispatchTelemetry {
    width: u32,
    height: u32,
    mode: u32,
}

#[derive(Clone, Debug, serde::Serialize)]
struct PreviewEffectDispatchTelemetry {
    extent: [u32; 2],
    effects: Vec<String>,
    effect_passes: u32,
    precision_passes: u32,
    upload_bytes: u64,
    readback_bytes: u64,
    completion_waited: bool,
    elapsed_ms: f64,
}

#[derive(Clone, Debug, serde::Serialize)]
struct PreviewParticleDispatchTelemetry {
    effect_id: String,
    particle_count: usize,
    effect_passes: u32,
    precision_passes: u32,
    upload_bytes: u64,
    readback_bytes: u64,
    elapsed_ms: f64,
}

#[derive(Clone, Debug, serde::Serialize)]
struct PreviewGpuPassTiming {
    label: String,
    elapsed_ms: f64,
}

#[derive(Clone, Debug, serde::Serialize)]
struct PreviewSourceTelemetry {
    image_decode_cache_hits: u64,
    image_decode_cache_misses: u64,
    decoded_image_bytes: u64,
    image_decode_time_us: u64,
    video_decode_calls: u64,
    video_decode_cache_hits: u64,
    video_decode_cache_misses: u64,
    decoded_video_bytes: u64,
    video_frame_decode_time_us: u64,
    native_artwork_renders: u64,
    helper_transfer_bytes: u64,
    imported_vector_frame_cache_hits: u64,
    imported_vector_frame_cache_misses: u64,
    gpu_upload_cache_and_queue_bytes: String,
}

#[derive(Clone, Debug, serde::Serialize)]
struct PreviewWorkerTelemetry {
    target_extent: [u32; 2],
    display_extent: [u32; 2],
    source_frame_reused: bool,
    graph_dispatches: Vec<PreviewGraphDispatchTelemetry>,
    canvas_extents: Vec<[u32; 2]>,
    effect_dispatches: Vec<PreviewEffectDispatchTelemetry>,
    particle_dispatches: Vec<PreviewParticleDispatchTelemetry>,
    render_wall_ms: f64,
    display_wall_ms: f64,
    effect_stage_wall_ms: f64,
    total_wall_ms: f64,
    gpu_queue_interval_ms: Option<f64>,
    gpu_timestamp_status: String,
    gpu_pass_timings: Vec<PreviewGpuPassTiming>,
    gpu_pass_timestamps_dropped: u32,
    gpu_pass_timestamp_status: String,
    mask_rasterization: aetherflow_headless::gpu_mask_pages::MaskRasterizationTelemetry,
    source: PreviewSourceTelemetry,
    logical_frame_bytes: u64,
    display_bytes: u64,
    resource_accounting_scope: String,
    tracked_texture_baseline_bytes: u64,
    tracked_texture_current_bytes: u64,
    tracked_texture_peak_bytes: u64,
    tracked_texture_peak_delta_bytes: u64,
    tracked_texture_count: usize,
    transient_reservation_baseline_bytes: u64,
    transient_reservation_current_bytes: u64,
    transient_reservation_peak_bytes: u64,
    transient_reservation_peak_delta_bytes: u64,
    transient_reservation_count: usize,
}

#[derive(Clone, Debug)]
struct PreviewWorkerReport {
    status: String,
    telemetry: PreviewWorkerTelemetry,
}

#[cfg(test)]
fn render_preview_worker_frame(
    doc: &Document,
    time: Time,
    divisor: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<
    (
        Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
        PreviewWorkerReport,
    ),
    String,
> {
    render_preview_worker_frame_with_display_extent(
        doc,
        time,
        divisor,
        [
            doc.composition().width.div_ceil(divisor.max(1)),
            doc.composition().height.div_ceil(divisor.max(1)),
        ],
        cancelled,
    )
}

#[cfg(test)]
fn render_preview_worker_frame_with_display_extent(
    doc: &Document,
    time: Time,
    divisor: u32,
    display_extent: [u32; 2],
    cancelled: &dyn Fn() -> bool,
) -> Result<
    (
        Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
        PreviewWorkerReport,
    ),
    String,
> {
    render_preview_worker_frame_with_resident_source(
        doc,
        time,
        divisor,
        display_extent,
        None,
        cancelled,
    )
    .map(|(display, report, _)| (display, report))
}

fn render_preview_worker_frame_with_resident_source(
    doc: &Document,
    time: Time,
    divisor: u32,
    display_extent: [u32; 2],
    resident_frame: Option<Arc<aetherflow_headless::gpu_frame::GpuFrame>>,
    cancelled: &dyn Fn() -> bool,
) -> Result<
    (
        Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
        PreviewWorkerReport,
        Arc<aetherflow_headless::gpu_frame::GpuFrame>,
    ),
    String,
> {
    use std::time::Instant;

    let profile_started = Instant::now();
    let resource_context = aetherflow_headless::gpu_context::shared().ok();
    let resource_baseline = resource_context
        .as_ref()
        .and_then(|context| context.reset_gpu_resource_high_water().ok());
    let capture_gpu_timestamps = std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_some();
    let (timestamp_scope, pass_timestamp_scope, timestamp_capability, pass_timestamp_capability) =
        if capture_gpu_timestamps {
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
    aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(capture_gpu_timestamps);
    render::reset_gpu_vector_frame_cache_stats();

    let source_counters_before = aetherflow_headless::media::gpu_media_source_counters();
    let source_frame_reused = resident_frame.is_some();
    let render_started = Instant::now();
    let frame = match resident_frame {
        Some(frame) => frame,
        None => Arc::new(
            render::at_time_gpu_preview_cancelable(doc, time, divisor, cancelled)
                .map_err(|error| error.to_string())?,
        ),
    };
    let render_wall_ms = if source_frame_reused {
        0.0
    } else {
        render_started.elapsed().as_secs_f64() * 1000.0
    };
    let mask_rasterization =
        aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();
    let source_counters = aetherflow_headless::media::gpu_media_source_counters();
    let background = project_properties::background(doc)
        .map(|rgb| rgb.map(|value| linear(value as f64 / 255.0) as f32));
    let display_started = Instant::now();
    let display_extent = [
        display_extent[0].clamp(1, frame.width()),
        display_extent[1].clamp(1, frame.height()),
    ];
    let display = aetherflow_headless::gpu_display::prepare_sized(
        &frame,
        display_extent[0],
        display_extent[1],
        background,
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

    let effect_reports = aetherflow_headless::gpu_effects::take_reports();
    let particle_reports = aetherflow_headless::gpu_particles::take_reports();
    let graph_reports = aetherflow_headless::gpu_graph_ops::take_dispatch_reports();
    let canvas_extents = aetherflow_headless::gpu_compositor::take_canvas_extent_reports();
    let passes = effect_reports
        .iter()
        .map(|report| report.effect_passes + report.precision_passes)
        .chain(
            particle_reports
                .iter()
                .map(|report| report.effect_passes + report.precision_passes),
        )
        .sum::<u32>();
    let uploads = effect_reports
        .iter()
        .map(|report| report.upload_bytes)
        .chain(particle_reports.iter().map(|report| report.upload_bytes))
        .sum::<u64>();
    let effects = effect_reports
        .iter()
        .flat_map(|report| report.effects.iter().cloned())
        .chain(
            particle_reports
                .iter()
                .map(|report| report.effect_id.clone()),
        )
        .collect::<Vec<_>>();
    let effect_stage_wall_ms = effect_reports
        .iter()
        .map(|report| report.elapsed_ms)
        .sum::<f64>();
    let (target_width, target_height) = (frame.width(), frame.height());
    let quality = if divisor.max(1) == 1 {
        format!("full resolution · {target_width}×{target_height} target")
    } else {
        let effect_extent = effect_reports
            .first()
            .map(|report| format!(" · effects {}×{}", report.width, report.height))
            .unwrap_or_default();
        let graph_extent = graph_reports
            .first()
            .map(|report| format!(" · graph ops {}×{}", report.width, report.height))
            .unwrap_or_default();
        let canvas_extent = canvas_extents
            .first()
            .map(|(width, height)| format!(" · canvas {width}×{height}"))
            .unwrap_or_default();
        format!(
            "1/{} target · {}×{}{}{}{}",
            divisor.max(1),
            target_width,
            target_height,
            effect_extent,
            graph_extent,
            canvas_extent,
        )
    };
    let backend = if effects.is_empty() {
        format!("GPU resident preview · {quality}")
    } else {
        format!(
            "GPU resident preview · {quality} · {} · {passes} passes · {uploads} upload bytes",
            effects.join(", "),
        )
    };
    let target_frame_bytes = (target_width as u64)
        .saturating_mul(target_height as u64)
        .saturating_mul(16);
    let display_bytes = (display.width() as u64)
        .saturating_mul(display.height() as u64)
        .saturating_mul(4);
    let timestamp_status = if std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_none() {
        "disabled".to_owned()
    } else if let Some(milliseconds) = gpu_queue_ms {
        format!("{milliseconds:.3}ms queue interval")
    } else {
        format!("unavailable ({timestamp_capability})")
    };
    let pass_timestamp_status = if std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_none() {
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
    let backend = if capture_gpu_timestamps {
        format!(
            "{backend} · worker render {render_wall_ms:.2}ms · display {display_wall_ms:.2}ms · total {:.2}ms · effect-stage CPU wall {effect_stage_wall_ms:.2}ms · queue GPU {timestamp_status} · per-pass GPU {pass_timestamp_status} · resident frame logical lower bound {target_frame_bytes}B + display {display_bytes}B",
            profile_started.elapsed().as_secs_f64() * 1000.0
        )
    } else {
        backend
    };
    let telemetry = PreviewWorkerTelemetry {
        target_extent: [target_width, target_height],
        display_extent: [display.width(), display.height()],
        source_frame_reused,
        graph_dispatches: graph_reports
            .iter()
            .map(|report| PreviewGraphDispatchTelemetry {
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
            .map(|report| PreviewEffectDispatchTelemetry {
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
            .map(|report| PreviewParticleDispatchTelemetry {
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
        total_wall_ms: profile_started.elapsed().as_secs_f64() * 1000.0,
        gpu_queue_interval_ms: gpu_queue_ms,
        gpu_timestamp_status: timestamp_status,
        gpu_pass_timings: pass_timestamp_report
            .samples
            .into_iter()
            .map(|sample| PreviewGpuPassTiming {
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
        source: PreviewSourceTelemetry {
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
            imported_vector_frame_cache_hits: render::gpu_vector_frame_cache_stats().hits,
            imported_vector_frame_cache_misses: render::gpu_vector_frame_cache_stats().misses,
            gpu_upload_cache_and_queue_bytes: "unavailable: gpu_media does not expose upload-cache hit/miss or queue-byte counters".to_owned(),
        },
        logical_frame_bytes: target_frame_bytes,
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
        PreviewWorkerReport {
            status: backend,
            telemetry,
        },
        frame,
    ))
}

fn worker(ctx: egui::Context) -> (RenderSenders, RenderResultReceiver, RenderEpochs) {
    let epochs = RenderEpochs::default();
    let (senders, requests) = render_queue(epochs.clone());
    let (results, rx) = render_result_queue();
    let worker_epochs = epochs.clone();
    std::thread::spawn(move || {
        while let Some(r) = requests.recv() {
            let result = if !worker_epochs.is_work_current(r.ticket) {
                RenderOutcome::Superseded
            } else {
                let rendered = (|| {
                    let cancelled = || !worker_epochs.is_work_current(r.ticket);
                    let _preview_permit = worker_epochs
                        .acquire_preview_job(&cancelled)
                        .ok_or_else(|| "preview render superseded".to_owned())?;
                    if cancelled() {
                        return Err("preview render superseded".into());
                    }
                    let time = evaluate::frame_time(r.doc.composition(), r.frame)
                        .map_err(|e| e.to_string())?;
                    let worker_stats_before =
                        aetherflow_headless::plugin_api::cpu_effect_worker_stats();
                    let (display, mut backend, resident_frame) =
                        render_preview_worker_frame_with_resident_source(
                            &r.doc,
                            time,
                            r.divisor,
                            r.display_extent,
                            r.resident_frame.clone(),
                            &cancelled,
                        )?;
                    if backend.telemetry.display_extent != [display.width(), display.height()] {
                        return Err("preview telemetry display extent mismatch".into());
                    }
                    let worker_stats_after =
                        aetherflow_headless::plugin_api::cpu_effect_worker_stats();
                    let worker_starts = worker_stats_after
                        .successful_starts
                        .saturating_sub(worker_stats_before.successful_starts);
                    let worker_requests = worker_stats_after
                        .successful_requests
                        .saturating_sub(worker_stats_before.successful_requests);
                    if worker_starts > 0 || worker_requests > 0 {
                        return Err(format!(
                            "GPU_IMPLEMENTATION_REQUIRED: preview started {worker_starts} CPU workers and received {worker_requests} worker frames"
                        ));
                    }
                    backend.status.push_str(&format!(
                        " · {worker_starts} worker starts / {worker_requests} requests"
                    ));
                    if backend.telemetry.source_frame_reused {
                        backend.status.push_str(" · resident source frame reused");
                    }
                    Ok((display, backend.status, resident_frame))
                })();
                if !worker_epochs.is_scope_current(r.ticket) {
                    RenderOutcome::Superseded
                } else {
                    match rendered {
                        Ok((image, backend, frame)) => {
                            RenderOutcome::ReadyGpu(image, backend, frame)
                        }
                        Err(error) if !worker_epochs.is_work_current(r.ticket) => {
                            let _ = error;
                            RenderOutcome::Superseded
                        }
                        Err(error) => RenderOutcome::Failed(error),
                    }
                }
            };
            if matches!(&result, RenderOutcome::Superseded) {
                continue;
            }
            let pending = RenderResult {
                divisor: r.divisor,
                view: r.view,
                generation: r.generation,
                revision: r.revision,
                frame: r.frame,
                session: r.session,
                started: r.started,
                result,
                priority: r.priority,
                ticket: r.ticket,
            };
            if !results.send(pending) {
                return;
            }
            ctx.request_repaint();
        }
    });
    (senders, rx, epochs)
}
impl Studio {
    fn new(cc: &eframe::CreationContext<'_>, previous_crash_report: Option<PathBuf>) -> Self {
        // Install eframe's device before starting the render worker or any
        // process-wide GPU runtime. UI textures and render frames must share
        // one wgpu device for native texture presentation.
        let gpu_startup_error = cc.wgpu_render_state.as_ref().and_then(|state| {
            aetherflow_headless::gpu_context::GpuContext::install_eframe_render_state(
                state,
                &cc.egui_ctx,
            )
            .err()
        });
        #[cfg(target_os = "macos")]
        open_documents::install(cc.egui_ctx.clone());
        #[cfg(target_os = "macos")]
        install_macos_application_icon();
        cc.egui_ctx.set_theme(egui::ThemePreference::Dark);
        let (tx, rx, render_epochs) = worker(cc.egui_ctx.clone());
        let base = std::env::args()
            .skip(1)
            .find(|argument| !argument.starts_with("--plugin-sandbox="))
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|p| {
                        p.ancestors()
                            .find(|p| p.extension().is_some_and(|s| s == "app"))
                            .and_then(|p| p.parent())
                            .map(PathBuf::from)
                    })
                    .unwrap_or_else(|| std::env::current_dir().unwrap())
            });
        cc.egui_ctx.style_mut_of(egui::Theme::Dark, theme::apply);
        let startup = base.is_file().then(|| base.clone());
        let directory = if startup.is_some() {
            base.parent()
                .unwrap_or(std::path::Path::new("."))
                .to_path_buf()
        } else {
            base
        };
        let mut studio = Self::from_parts(tx, rx, directory);
        studio.gpu_render_state = cc.wgpu_render_state.clone();
        if let Some(error) = gpu_startup_error {
            studio.status = format!("GPU preview unavailable: {error}");
        }
        studio.crash_reports.previous_report = previous_crash_report;
        studio.render_epochs = render_epochs;
        // The untouched startup example must not block a Finder open as unsaved work.
        studio.session.saved(&studio.session.snapshot());
        studio.load_preferences();
        studio.authoring.nodes.open = !studio.ux.prefs.hidden_panels.contains("Node Editor");
        studio.alpha.queue_open = !studio.ux.prefs.hidden_panels.contains("Render Queue");
        let native_updater_started = release_updates::start_native_updater();
        if release_updates::should_start_manual_checker(native_updater_started) {
            studio.update_check = Some(release_updates::State::start(
                cc.egui_ctx.clone(),
                studio.app_version.clone(),
                studio.ux.prefs.skipped_update_version.clone(),
            ));
        }
        studio.recovery.enabled = true;
        cc.egui_ctx
            .set_zoom_factor(studio.ux.prefs.ui_scale.clamp(0.8, 1.5));
        #[cfg(target_os = "macos")]
        match menus::Menus::new(cc.egui_ctx.clone()) {
            Ok(menus) => studio.menus = Some(menus),
            Err(e) => studio.status = format!("Menus unavailable: {e}"),
        }
        if let Some(path) = startup {
            studio.perform(Action::Open(path), &cc.egui_ctx);
        }
        // Show the startup card after any Finder-opened project has been
        // loaded, so opening a project at launch cannot consume the splash.
        studio.show_splash = true;
        studio
    }
    fn from_parts(
        tx: impl Into<RenderSenders>,
        rx: impl Into<RenderResultReceiver>,
        base: PathBuf,
    ) -> Self {
        Self {
            crash_reports: Default::default(),
            particle_bake_job: None,
            recovery: Default::default(),
            scripts: Default::default(),
            #[cfg(target_os = "macos")]
            storyboard: Default::default(),
            captions: Default::default(),
            project_selection: String::new(),
            item_editor: None,
            expanded_layers: Default::default(),
            layer_drag: None,
            timeline_scrub: false,
            last_timeline_scrub: None,
            clip_drag: None,
            layer_marquee: None,
            project_drag: None,
            timeline_drop: Rect::NOTHING,
            rotation: 0.,
            anchor: [0., 0.],
            authoring: Default::default(),
            scale: [1., 1.],
            audio: None,
            audio_key: None,
            #[cfg(target_os = "macos")]
            menus: None,
            show_inspector: true,
            show_layers: true,
            show_help: false,
            show_splash: false,
            update_check: None,
            app_version: APP_VERSION.trim().to_owned(),
            splash_texture: None,
            splash_logo: None,
            splash_texture_attempts: 0,
            splash_logo_attempts: 0,
            show_diagnostics: false,
            workspace_generation: 0,
            history_gesture: None,
            history_user_phase: false,
            session: {
                let mut d = editor::demo();
                editor::materialize_sources(&mut d).unwrap();
                Session::new(d).unwrap()
            },
            settings: None,
            solid_draft: None,
            key_editor: None,
            export_dialog: false,
            export_first: 0,
            export_last: 95,
            export_job: None,
            alpha: Default::default(),
            ux: Default::default(),
            last_export: None,
            selected: "solid-red".into(),
            frame: 0,
            playing: false,
            play_start: Instant::now(),
            play_frame: 0,
            cache_intent: preview::CacheIntent::Idle,
            cache_cursor: 0,
            path: base.join("My Composition.afp").display().to_string(),
            target: None,
            status: "Drag the violet solid, change a value, or press Space to play.".into(),
            pending: None,
            allow_close: false,
            tx: tx.into(),
            rx: rx.into(),
            requested: None,
            background_requested: None,
            foreground_demand: None,
            render_scope: None,
            render_epochs: RenderEpochs::default(),
            timeline_route_gate: render_control::TimelineRouteGate::default(),
            playback_metrics: playback_metrics::PlaybackMetrics::from_env(),
            shown: None,
            failed_preview: None,
            texture: None,
            gpu_render_state: None,
            gpu_device_lost: None,
            device_loss_staged_uncommitted: false,
            native_preview: None,
            native_node_preview: None,
            native_workflow_preview: None,
            native_project_preview: None,
            native_detail_preview: None,
            native_item_preview: None,
            native_roto_preview: None,
            native_tracking_preview: None,
            native_chroma_preview: None,
            native_preview_key: None,
            preview_composition: None,
            preview_divisor: 1,
            preview_display_extent: [0, 0],
            preview_editor: None,
            shown_editor: None,
            pen: Default::default(),
            detail: Default::default(),
            project_preview: Default::default(),
            time_view: Default::default(),
            marker_state: Default::default(),
            tracking: Default::default(),
            roto: Default::default(),
            shots: Default::default(),
            artwork: Default::default(),
            chroma: Default::default(),
            color_adjustments: Default::default(),
            ramp_pick_viewer: None,
            ramp_preview: Default::default(),
            preview_cache: Default::default(),
            preview_cache_document: None,
            resident_preview_frame: None,
            backend: "Starting renderer…".into(),
            name: String::new(),
            position: [0.; 2],
            opacity: 1.,
            size: [1.; 2],
            color: [255; 4],
            fields_for: None,
            inspector_field_dirty: false,
            drag: None,
            drag_delta: Vec2::ZERO,
            drag_origin: None,
            pointer_frame: None,
            edit_started: None,
            latencies: vec![],
            stale_count: 0,
            zoom: 1.,
            key_drag: None,
            key_pointer_frame: None,
            pointer_trace: vec![],
        }
    }

    fn native_menus(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.menus.is_some()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }
    fn dispatch(&mut self, id: &str, ctx: &egui::Context) {
        self.update_hover_panel(ctx);
        let text = ctx.egui_wants_keyboard_input();
        if text && matches!(id, "delete" | "duplicate") {
            return;
        }
        if !text
            && !self.dialog_open()
            && matches!(
                id,
                "copy" | "cut" | "paste" | "delete" | "select_all" | "duplicate"
            )
            && self.workflow_effect_key_action(ctx, id)
        {
            return;
        }
        if !text && self.roto_viewer_focused() {
            if id == "delete" {
                self.delete_roto_stroke();
                return;
            }
            if matches!(
                id,
                "copy" | "cut" | "paste" | "duplicate" | "select_all" | "deselect_all"
            ) {
                return;
            }
        }
        if !text && !self.dialog_open() {
            if id == "delete" && self.point_editor_has_composition_target() {
                self.delete_selected_path_points();
                ctx.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Delete);
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace);
                });
                return;
            }
            match id {
                "copy" => {
                    self.copy_authoring_selection();
                    return;
                }
                "cut"
                    if self.ux.hover_panel == "Timeline"
                        && !self.effect_keyboard_focus()
                        && !self.authoring.selected_keys.is_empty() =>
                {
                    self.cut_selected_keyframes();
                    return;
                }
                "paste" => {
                    self.paste_authoring_selection();
                    return;
                }
                "delete"
                    if self.ux.hover_panel == "Timeline"
                        && !self.authoring.selected_keys.is_empty() =>
                {
                    self.delete_selected_keys();
                    return;
                }
                "delete" if self.ux.hover_panel == "Node Editor" => {
                    self.delete_workflow_node();
                    return;
                }
                "delete" if self.effect_keyboard_focus() => {
                    self.delete_selected_effects();
                    return;
                }
                "delete" if self.ux.project_focus => {
                    self.remove_project_selection();
                    return;
                }
                "duplicate" => {
                    self.duplicate_focused_selection();
                    return;
                }
                _ => (),
            }
        }
        if id == "deselect_all" && !text && !self.dialog_open() {
            self.deselect_layers();
            return;
        }
        if id == "select_all" && !text && !self.dialog_open() {
            if self.ux.project_focus {
                self.ux.project_selected = self.ux.project_visible.iter().cloned().collect();
                return;
            }
            self.ux.selected = self
                .session
                .snapshot()
                .document
                .composition()
                .layer_order
                .iter()
                .cloned()
                .collect();
            return;
        }
        if matches!(id, "copy" | "cut" | "paste" | "select_all")
            || (text && matches!(id, "undo" | "redo"))
        {
            if !text {
                return;
            }
            let event = match id {
                "copy" => Some(egui::Event::Copy),
                "cut" => Some(egui::Event::Cut),
                "paste" => {
                    #[cfg(target_os = "macos")]
                    {
                        arboard::Clipboard::new()
                            .ok()
                            .and_then(|mut c| c.get_text().ok())
                            .map(egui::Event::Paste)
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        None
                    }
                }
                _ => Some(egui::Event::Key {
                    key: if id == "select_all" {
                        egui::Key::A
                    } else {
                        egui::Key::Z
                    },
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        command: true,
                        mac_cmd: cfg!(target_os = "macos"),
                        shift: id == "redo",
                        ..Default::default()
                    },
                }),
            };
            if let Some(event) = event {
                ctx.input_mut(|i| i.events.push(event));
            }
            return;
        }
        if let Some(panel) = id.strip_prefix("panel_") {
            self.toggle_authoring_panel(panel);
            return;
        }
        if self.dialog_open() && !matches!(id, "help" | "diagnostics") {
            return;
        }
        if id == "effect_picker" {
            self.open_effect_picker();
            return;
        }
        if let Some(kind) = id.strip_prefix("effect_") {
            self.apply_effect_to_selection(kind);
            return;
        }
        match id {
            "new_cube" | "new_sphere" | "new_cylinder" => {
                let before = self.session.revision();
                self.apply(vec![Command::AddPrimitive {
                    kind: id.trim_start_matches("new_").into(),
                }]);
                if self.session.revision() != before {
                    let doc = self.session.snapshot().document;
                    if let Some(layer) = doc.composition().layer_order.last() {
                        self.select_layer(layer);
                    }
                }
            }
            "new_directional_light" | "new_point_light" => {
                let before = self.session.revision();
                self.apply(vec![Command::AddSceneLight {
                    kind: if id == "new_point_light" {
                        aetherflow_headless::scene_lights::Kind::Point
                    } else {
                        aetherflow_headless::scene_lights::Kind::Directional
                    },
                }]);
                if before != self.session.revision() {
                    let doc = self.session.snapshot().document;
                    if let Some(id) = doc.composition().layer_order.last() {
                        self.select_layer(id);
                    }
                }
            }
            "new_light_controller" => {
                self.apply(vec![Command::AddLightController {}]);
                if let Some(id) =
                    aetherflow_headless::lighting::light(&self.session.snapshot().document)
                        .controller
                {
                    self.selected = id;
                    self.sync_fields();
                }
            }
            "new_camera" => self.new_camera(),
            "toggle_3d" => {
                let enabled = self.layer().is_none_or(|l| !l.scene_3d);
                self.set_layers_3d(enabled);
            }
            "effects_system" => self.ux.effects_browser = true,
            "captions" => self.captions.open = true,
            "runtime_manager" => self.roto.manager_open = true,
            "plugin_manager" => self.ux.plugin_manager_open = true,
            "scripts" => self.scripts.open = true,
            #[cfg(target_os = "macos")]
            "storyboard" => self.storyboard.open = true,
            "crash_reports" => self.open_crash_reports(),
            "recover" => self.recover_project(ctx),
            "workspaces" => self.ux.workspace_dialog = true,
            "preferences" => self.ux.preferences_open = true,
            "project_settings" => self.ux.project_settings = true,
            "effects" => self.ux.effects_open = true,
            "split_item" => self.toggle_split_view(),
            "import" => self.import_items(),
            "import_layered_psd" => self.import_layered_psd(ctx),
            "import_vector" => self.import_artwork(ctx, true),
            "render_queue" => {
                self.show_render_queue();
            }
            "item_viewer" => self.open_source_view(),
            "collect" => self.collect_project(),
            "new_item" => self.new_item(),
            "new_folder" => self.add_project_folder(),
            "make_source" => self.make_source(),
            "edit_item" => self.edit_item(),
            "new_comp" => self.open_composition_dialog(true),
            "new_null" => match editor::new_null(&self.session.snapshot().document) {
                Ok((id, command)) => {
                    self.apply(vec![command]);
                    self.selected = id;
                    self.sync_fields();
                }
                Err(e) => self.status = e.to_string(),
            },
            "new_text" => self.open_text_editor(false),
            "edit_text" => self.open_text_editor(true),
            "fit_layer_comp" => self.fit_selected_layers("comp"),
            "fit_layer_width" => self.fit_selected_layers("width"),
            "fit_layer_height" => self.fit_selected_layers("height"),
            "precompose" => self.precompose_selection(),
            "split_layer" => self.split_selected(),
            "detect_shots" => self.shots.open = true,
            "purge_cache" => {
                self.render_epochs.new_scope();
                self.preview_cache.purge();
                self.detail.cancel_pending();
                self.detail = Default::default();
                self.project_preview.cancel_pending();
                self.project_preview = Default::default();
                self.texture = None;
                self.shown = None;
                self.requested = None;
                self.native_preview_key = None;
                self.failed_preview = None;
                self.alpha.item_texture = None;
                self.alpha.item_key = None;
                if let Some(cancel) = &self.alpha.item_cancel {
                    cancel.store(true, Ordering::Release);
                }
                self.alpha.item_cancel = None;
                self.alpha.item_pending = None;
                self.alpha.item_pending_key = None;
                self.release_all_native_previews();
                self.splash_texture_attempts = 0;
                self.splash_logo_attempts = 0;
                aetherflow_headless::media::purge_caches();
                self.status =
                    "All preview and source caches purged; rebuilding automatically".into();
            }
            "graph_editor" => self.authoring.graph = !self.authoring.graph,
            "add_instance" => self.add_instance(),
            "new" => self.action(Action::New, ctx),
            "open_render_project" => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Open Project from Render")
                    .add_filter("AetherFlow render", &["png", "exr", "mov", "mp4"])
                    .pick_file()
                {
                    match aetherflow_headless::provenance::from_render(&path) {
                        Ok(origin) if std::path::Path::new(&origin.project_path).is_file() => {
                            self.action(Action::Open(PathBuf::from(origin.project_path)), ctx)
                        }
                        Ok(origin) => {
                            self.status = format!(
                                "The linked project is not available at {}. Metadata stores its path, not the project itself.",
                                origin.project_path
                            )
                        }
                        Err(e) => self.status = e.to_string(),
                    }
                }
            }
            "open" => self.choose_open(ctx),
            "save" => {
                self.save(false);
            }
            "save_as" => {
                self.save(true);
            }
            "close" | "close_window" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            "undo" => self.history(false),
            "redo" => self.history(true),
            "add" => self.open_solid_dialog(),
            "adjustment" => self.add_adjustment_layer(),
            "duplicate" => self.duplicate_selected_layers(),
            "forward" => self.move_selected_layers(true),
            "backward" => self.move_selected_layers(false),
            "delete" => {
                self.delete_selected_layers();
            }
            "comp_marker" => self.add_timeline_marker(false),
            "layer_marker" => self.add_timeline_marker(true),
            "settings" => self.open_settings(),
            "demo" => self.action(Action::Example(Box::new(editor::demo())), ctx),
            "rhythms" => self.action(Action::Example(Box::new(editor::rhythms())), ctx),
            "export" if self.flush_fields() => {
                self.playing = false;
                let (first, last) = timeline_layout::work_area(&self.session.snapshot().document);
                self.export_first = first;
                self.export_last = last.min(first + export::MAX_EXPORT_FRAMES - 1);
                self.enqueue_composition();
            }
            "png" if self.flush_fields() => {
                self.playing = false;
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Export current frame")
                    .add_filter("PNG image", &["png"])
                    .set_file_name(format!("Frame {:04}.png", self.frame))
                    .save_file()
                {
                    let mut doc = self.session.snapshot().document;
                    aetherflow_headless::provenance::attach(
                        &mut doc,
                        std::path::Path::new(&self.path),
                        self.ux.prefs.embed_project_path,
                    );
                    let cancelled = AtomicBool::new(false);
                    self.status =
                        match aetherflow_headless::roto::preflight(&doc, self.frame, self.frame)
                            .and_then(|_| evaluate::frame_time(doc.composition(), self.frame))
                            .and_then(|time| render::at_time_gpu_cancelable(&doc, time, &|| false))
                            .and_then(|frame| {
                                export::gpu_image_bytes(
                                    &frame,
                                    export::ImageFormat::Png8,
                                    aetherflow_headless::provenance::get(&doc).as_ref(),
                                    &cancelled,
                                )
                            })
                            .and_then(|b| storage::atomic_write(&path, &b, storage::Fault::None))
                        {
                            Ok(()) => format!("Frame exported · {}", path.display()),
                            Err(e) => e.to_string(),
                        };
                    self.last_export = path.parent().map(PathBuf::from);
                }
            }
            "fit" => {
                self.zoom = 1.;
                self.alpha.pan = Vec2::ZERO;
            }
            "zoom_in" => self.zoom = (self.zoom * 1.25).min(2.),
            "zoom_out" => self.zoom = (self.zoom / 1.25).max(0.25),
            "inspector" => self.show_inspector = !self.show_inspector,
            "layers" => self.show_layers = !self.show_layers,
            "reset" => {
                self.ux.prefs.hidden_panels.clear();
                self.ux.prefs.dock_tree = None;
                self.ux.prefs.collapsed_panels.clear();
                self.ux.prefs.docks.clear();
                self.ux.prefs.floating.clear();
                self.ux.split_item = false;
                self.ux.effects_open = false;
                self.show_layers = true;
                self.show_inspector = true;
                self.zoom = 1.;
                self.workspace_generation += 1;
            }
            "help" => self.show_help = true,
            "diagnostics" => self.show_diagnostics = true,
            _ => (),
        }
    }
    fn auxiliary_windows(&mut self, ctx: &egui::Context) {
        egui::Window::new("Quick guide")
            .open(&mut self.show_help)
            .default_width(430.)
            .show(ctx, |ui| {
                ui.heading("Make your first motion study");
                for line in [
                    "1. Composition → Example: Color Rhythms opens a motion study.",
                    "2. Drag layers in the stack to reorder; drag in the viewer to position.",
                    "3. Double-click a number in Properties to type an exact value.",
                    "4. Expand a layer: arrows seek keys, the circle adds or removes a key.",
                    "5. Drag timeline diamonds to retime; use Keyframe list for precision.",
                    "6. File → Export Animation saves PNGs and an optional MP4.",
                ] {
                    ui.label(line);
                }
                ui.separator();
                ui.label("Space  Play / pause     Arrow keys  Move selected layer");
                ui.label("Shift + arrows  Move 10 px     ⌘Z / ⇧⌘Z  Undo / redo");
                ui.label("⌘S  Save     ⌘D  Duplicate     ⌘K  Composition settings");
                ui.label("⌘0  Fit viewer     ⌘I  Show / hide Properties");
                ui.small("Drag panel edges to resize. View → Reset Workspace restores the layout.");
            });
        egui::Window::new("Preview diagnostics").open(&mut self.show_diagnostics).default_width(440.).show(ctx,|ui|{
            ui.label(&self.backend);
            ui.label(format!("Revision {} · {} stale previews discarded",self.session.revision(),self.stale_count));
            if let Some(ms)=self.latencies.last(){ui.label(format!("Last preview ready: {ms:.1} ms"));}
            ui.small("Input-to-texture-ready measurement; not physical screen presentation.");
            if ui.button("Save diagnostics and screenshot").clicked(){
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                let path=PathBuf::from(&self.path).with_extension("diagnostics.json");
                let report=serde_json::json!({"preview_ready_ms":self.latencies,"stale_results_discarded":self.stale_count,"pixels_per_point":ctx.pixels_per_point(),"backend":self.backend,"pointer_events":self.pointer_trace,"revision":self.session.revision()});
                self.status=match serde_json::to_vec_pretty(&report).map_err(|e|e.to_string()).and_then(|b|std::fs::write(&path,b).map_err(|e|e.to_string())){Ok(())=>format!("Diagnostics saved: {}",path.display()),Err(e)=>e};
            }
        });
    }

    fn composition_viewer_controls(
        &mut self,
        ui: &mut egui::Ui,
        mut graph_view: Option<(&mut f32, &mut Vec2)>,
        guide_scope: Option<&str>,
    ) {
        egui::Panel::bottom(ui.id().with("composition-viewer-controls"))
            .exact_size(25.)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if icons::button(ui, icons::Icon::Fit, false, "Fit composition").clicked() {
                        if let Some((zoom, pan)) = graph_view.as_mut() {
                            **zoom = 1.;
                            **pan = Vec2::ZERO;
                        } else if self.authoring.views.enabled {
                            self.authoring.views.navigation[self.authoring.views.focus] =
                                Default::default();
                        } else {
                            self.zoom = 1.;
                            self.alpha.pan = Vec2::ZERO;
                        }
                    }
                    let zoom = if let Some((zoom, _)) = graph_view.as_mut() {
                        &mut **zoom
                    } else if self.authoring.views.enabled {
                        &mut self.authoring.views.navigation[self.authoring.views.focus].zoom
                    } else {
                        &mut self.zoom
                    };
                    ui.add(
                        icons::Number::new(zoom)
                            .range(0.1..=8.)
                            .speed(0.05)
                            .suffix("×"),
                    )
                    .on_hover_text("Composition zoom");
                    if icons::button(
                        ui,
                        icons::Icon::Thirds,
                        self.authoring.views.enabled,
                        "Toggle four-view 3D workspace",
                    )
                    .clicked()
                    {
                        self.authoring.views.enabled = !self.authoring.views.enabled;
                    }
                    if self.authoring.views.enabled {
                        self.four_view_tools(ui);
                    }
                    let old_quality = self.ux.prefs.preview_divisor;
                    egui::ComboBox::from_id_salt("composition-quality")
                        .width(62.)
                        .selected_text(preview::quality_name(old_quality))
                        .show_ui(ui, |ui| {
                            for divisor in [1, 2, 4] {
                                ui.selectable_value(
                                    &mut self.ux.prefs.preview_divisor,
                                    divisor,
                                    preview::quality_name(divisor),
                                );
                            }
                        })
                        .response
                        .on_hover_text(
                            "Preview resolution · exports retain full composition resolution",
                        );
                    if old_quality != self.ux.prefs.preview_divisor {
                        self.save_preferences();
                    }
                    ui.separator();
                    ui.add_enabled_ui(!self.authoring.views.enabled, |ui| {
                        if let Some(scope) = guide_scope {
                            self.guide_toolbar_scoped(ui, scope)
                        } else {
                            self.guide_toolbar(ui)
                        }
                    });

                    if graph_view.is_none()
                        && icons::button(
                            ui,
                            icons::Icon::LayerBounds,
                            self.ux.prefs.show_layer_bounds,
                            "Show layer bounds",
                        )
                        .clicked()
                    {
                        self.ux.prefs.show_layer_bounds = !self.ux.prefs.show_layer_bounds;
                        self.save_preferences();
                    }
                    if icons::button(
                        ui,
                        icons::Icon::Safe,
                        self.pen.safe,
                        "Action safe 90% / Title safe 80%",
                    )
                    .clicked()
                    {
                        self.pen.safe = !self.pen.safe;
                    }
                    if icons::button(
                        ui,
                        icons::Icon::Thirds,
                        self.pen.thirds,
                        "Rule of thirds grid",
                    )
                    .clicked()
                    {
                        self.pen.thirds = !self.pen.thirds;
                    }
                });
            });
    }

    fn composition_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, d: &Document) {
        let c = d.composition();
        let studio = self;

        let item_drop = studio.alpha.item_canvas_drop.take();
        let from_item_viewer = item_drop.is_some();
        let project_drop = item_drop.or_else(|| studio.alpha.project_canvas_drop.take());
        ui.horizontal(|ui| {
            ui.selectable_value(&mut studio.alpha.item_view, false, "Composition");
            ui.selectable_value(&mut studio.alpha.item_view, true, "Item viewer");
            ui.separator();
            let mode = &mut studio.ux.prefs.smart_viewer_mode;
            let old_mode = *mode;
            egui::ComboBox::from_id_salt("smart-viewer-source")
                .width(112.)
                .selected_text(match mode {
                    ux::SmartViewerMode::Auto => "Follow focus",
                    ux::SmartViewerMode::Timeline => "Timeline",
                    ux::SmartViewerMode::NodeEditor => "Node graph",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(mode, ux::SmartViewerMode::Auto, "Follow focus");
                    ui.selectable_value(mode, ux::SmartViewerMode::Timeline, "Timeline");
                    ui.selectable_value(mode, ux::SmartViewerMode::NodeEditor, "Node graph");
                });
            if *mode != old_mode {
                studio.save_preferences();
            }
            if tracking_ui::has_saved_camera_solve(d) && ui.button("Camera Tracker").clicked() {
                studio.open_saved_camera_tracker(d, ctx);
            }
        });
        studio.cancel_stale_ramp_pick(ctx, &c.id);
        let ramp_on_timeline = studio.ramp_pick_viewer == Some(false);
        if studio.ramp_pick_viewer.is_some() {
            studio.alpha.item_view = false;
        }
        studio.sync_preview_routes();
        if studio.alpha.item_view {
            studio.ux.viewer_rect = None;
            studio.item_viewer(ui, ctx);
            studio.project_drag_feedback(ui, d, Rect::NOTHING, 1.);
            return;
        }
        if studio.smart_viewer_is_node() {
            studio.node_canvas_viewer(ui);
            return;
        }
        studio.composition_viewer_controls(ui, None, None);
        if studio.authoring.views.enabled && !ramp_on_timeline {
            studio.four_views(ui, ctx, d);
            return;
        }
        let outer = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let viewport = rulers::content(outer, studio.authoring.guides.rulers);
        let guide_scale = (viewport.width() / c.width as f32)
            .min(viewport.height() / c.height as f32)
            .min(1.5)
            * studio.zoom;
        let ruler_pan = if studio.alpha.tool == alpha::Tool::Hand {
            studio.alpha.gesture.map_or(Vec2::ZERO, |(a, b)| b - a)
        } else {
            Vec2::ZERO
        };
        let guide_origin = viewport.center() + ruler_pan
            - egui::vec2(c.width as f32, c.height as f32) * guide_scale * 0.5
            + studio.alpha.pan;
        let guide_busy = !ramp_on_timeline
            && studio.ruler_input(ui, d, outer, viewport, guide_origin, guide_scale);
        studio.paint_rulers(ui, outer, viewport, guide_origin, guide_scale);
        let mut canvas_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("composition_canvas")
                .max_rect(viewport)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        canvas_ui.set_clip_rect(viewport);
        let ui = &mut canvas_ui;
        let avail = ui.available_size();
        let scale = (avail.x / c.width as f32)
            .min(avail.y / c.height as f32)
            .min(1.5)
            * studio.zoom;
        let size = Vec2::new(c.width as f32 * scale, c.height as f32 * scale);
        let origin = ui.available_rect_before_wrap().center() - size * 0.5 + studio.alpha.pan;
        let canvas = Rect::from_min_size(origin, size).intersect(ui.clip_rect());
        studio.ux.viewer_rect = Some(ui.available_rect_before_wrap());
        studio.ux.viewer_layer = Some(ui.layer_id());
        if let Some((source, point)) = project_drop {
            if !ramp_on_timeline
                && canvas.contains(point)
                && ctx.layer_id_at(point) == Some(ui.layer_id())
                && !studio.dialog_open()
                && scale > 0.
            {
                let location = [
                    ((point.x - origin.x) / scale) as f64,
                    ((point.y - origin.y) / scale) as f64,
                ];
                if from_item_viewer {
                    studio.insert_source_clip(&source, studio.frame, Some(location));
                } else {
                    studio.drop_instance_on_canvas(&source, location);
                }
                ctx.request_repaint();
                return;
            }
        }
        let native_preview = studio
            .native_preview
            .as_ref()
            .filter(|_| studio.can_show_preview(d) && studio.native_preview_key == studio.shown)
            .map(|preview| {
                debug_assert!(preview.output.width() > 0 && preview.output.height() > 0);
                preview.id
            });
        let preview_texture = native_preview.or_else(|| {
            studio
                .texture
                .as_ref()
                .filter(|_| studio.can_show_preview(d))
                .map(egui::TextureHandle::id)
        });
        if studio.detail_preview_is_suppressed(d) {
            studio.suppress_detail_preview();
        }
        let mut ramp_canvas = None;
        if let Some(texture_id) = preview_texture {
            let hand_delta = if studio.alpha.tool == alpha::Tool::Hand {
                studio.alpha.gesture.map_or(Vec2::ZERO, |(a, b)| b - a)
            } else {
                Vec2::ZERO
            };
            let origin = ui.available_rect_before_wrap().center() - size * 0.5
                + studio.alpha.pan
                + hand_delta;
            let response = ui.put(
                Rect::from_min_size(origin, size),
                egui::Image::new((texture_id, size)).sense(egui::Sense::click_and_drag()),
            );
            let rect = response.rect;
            studio.detail_preview(ui, d, origin, scale, canvas);
            ramp_canvas = Some(rect);
            studio.paint_layer_bounds(ui.painter(), d, rect.min, scale);
            let guide_busy = guide_busy
                || ramp_on_timeline
                || studio.composition_gizmo(ui, ctx, d, origin, scale, canvas);
            studio.paint_camera_feature_overlay(ui, d, origin, scale, rect);
            if !guide_busy && response.clicked() && studio.alpha.tool == alpha::Tool::RotoBrush {
                let point = ctx.pointer_hover_pos().unwrap_or(rect.center());
                let local = [
                    ((point.x - rect.left()) / scale) as f64,
                    ((point.y - rect.top()) / scale) as f64,
                ];
                if let Some(layer) = c
                    .layer_order
                    .iter()
                    .rev()
                    .filter_map(|id| c.layers.iter().find(|l| &l.id == id))
                    .find(|l| studio.hit_layer(d, l, local))
                {
                    studio.select_layer(&layer.id);
                }
            }
            if !guide_busy
                && response.double_clicked()
                && matches!(
                    studio.alpha.tool,
                    alpha::Tool::Select | alpha::Tool::RotoBrush
                )
                && studio.authoring.live_layer.is_none()
            {
                let point = ctx.pointer_hover_pos().unwrap_or(rect.center());
                let local = [
                    ((point.x - rect.left()) / scale) as f64,
                    ((point.y - rect.top()) / scale) as f64,
                ];
                if let Some(layer) = c
                    .layer_order
                    .iter()
                    .rev()
                    .filter_map(|id| c.layers.iter().find(|l| &l.id == id))
                    .find(|l| studio.hit_layer(d, l, local))
                {
                    studio.select_layer(&layer.id);
                    if studio.alpha.tool != alpha::Tool::RotoBrush
                        && layer
                            .source
                            .as_ref()
                            .and_then(|id| aetherflow_headless::text::source(d, id))
                            .is_some()
                    {
                        studio.begin_live_text_at(Some(point));
                    } else {
                        studio.open_layer_source(&layer.id);
                    }
                }
            }
            if ctx.input(|i| !i.events.is_empty()) {
                studio.pointer_trace.push(serde_json::json!({"pointer":ctx.input(|i|i.pointer.interact_pos().map(|p|[p.x,p.y])),"down":ctx.input(|i|i.pointer.primary_down()),"pointer_buttons":ctx.input(|i|i.events.iter().filter(|e|matches!(e,egui::Event::PointerButton{..})).map(|e|format!("{e:?}")).collect::<Vec<_>>()),"rect":[rect.min.x,rect.min.y,rect.max.x,rect.max.y],"drag_started":response.drag_started(),"dragged":response.dragged(),"drag_stopped":response.drag_stopped(),"total_delta":response.total_drag_delta().map(|v|[v.x,v.y])}));
                if studio.pointer_trace.len() > 100 {
                    studio.pointer_trace.remove(0);
                }
            }

            let selecting_before_events = studio.alpha.tool == alpha::Tool::Select;
            let tool_rect = if studio.alpha.tool == alpha::Tool::Hand {
                studio.ux.viewer_rect.unwrap_or(rect)
            } else {
                rect
            };
            if !guide_busy && studio.authoring.live_layer.is_none() {
                studio.viewer_tool_events(ui, ctx, tool_rect, scale);
            }
            // Handle press/release positions directly as well as motion events:
            // a fast native drag can deliver its final motion with the release.
            let frame_nr = ctx.cumulative_frame_nr();
            if !guide_busy
                && studio.authoring.live_layer.is_none()
                && selecting_before_events
                && studio.alpha.tool == alpha::Tool::Select
                && !studio.dialog_open()
                && studio.pointer_frame != Some(frame_nr)
            {
                studio.pointer_frame = Some(frame_nr);
                for event in ctx.input(|i| i.events.clone()) {
                    match event {
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            ..
                        } if viewport.contains(pos)
                            && ui.clip_rect().contains(pos)
                            && ctx.layer_id_at(pos) == Some(ui.layer_id()) =>
                        {
                            if rect.contains(pos)
                                && studio.pick_camera_feature(
                                    d,
                                    rect,
                                    scale,
                                    pos,
                                    ctx.input(|i| i.modifiers.shift),
                                )
                            {
                                continue;
                            }
                            studio.playing = false;
                            let picked_anchor = c
                                .layers
                                .iter()
                                .filter(|l| studio.selected_ids().contains(&l.id) && !l.scene_3d)
                                .find(|l| {
                                    let (p, _) = evaluate::layer_values(l, studio.time()).unwrap();
                                    let p = parenting::point(
                                        parenting::correction(d, l, studio.time()).unwrap(),
                                        p,
                                    );
                                    (rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale)
                                        .distance(pos)
                                        < 9.
                                })
                                .cloned();
                            if let Some(layer) = picked_anchor {
                                studio.ux.anchor_drag = Some((layer, pos));
                                continue;
                            }
                            let mut handle = None;
                            for layer in c
                                .layers
                                .iter()
                                .filter(|l| studio.selected_ids().contains(&l.id) && !l.scene_3d)
                            {
                                let (p, _) = evaluate::layer_values(layer, studio.time()).unwrap();
                                let tr = evaluate::transform(layer, studio.time()).unwrap();
                                let (size, _) = evaluate::material(d, layer);
                                for corner in [[0., 0.], [size[0], 0.], size, [0., size[1]]] {
                                    let world = parenting::point(
                                        parenting::correction(d, layer, studio.time()).unwrap(),
                                        evaluate::world(corner, p, &tr),
                                    );
                                    if (rect.min
                                        + egui::vec2(world[0] as f32, world[1] as f32) * scale)
                                        .distance(pos)
                                        < 9.
                                    {
                                        handle = Some((layer.clone(), corner, pos));
                                        break;
                                    }
                                }
                            }
                            if handle.is_some() {
                                studio.authoring.scale_drag = handle;
                                continue;
                            }
                            let mask_hit = c.layer_order.iter().rev().find_map(|id| {
                                let layer = c.layers.iter().find(|layer| &layer.id == id)?;
                                if layer.scene_3d || layer.masks.is_empty() {
                                    return None;
                                }
                                let (position, _) =
                                    evaluate::layer_values(layer, studio.time()).ok()?;
                                let transform = evaluate::transform(layer, studio.time()).ok()?;
                                let correction =
                                    parenting::correction(d, layer, studio.time()).ok()?;
                                let mask_shapes =
                                    alpha::evaluated_mask_shapes_at_time(layer, studio.time())
                                        .ok()?;
                                layer.masks.iter().enumerate().rev().find_map(
                                    |(mask_index, mask)| {
                                        let shape = match mask_shapes.as_ref() {
                                            Some(shapes) => shapes.get(mask_index)?,
                                            None => &mask.shape,
                                        };
                                        let path: Vec<_> = alpha::mask_outline_points(shape)
                                            .into_iter()
                                            .map(|point| {
                                                let world = parenting::point(
                                                    correction,
                                                    evaluate::world(point, position, &transform),
                                                );
                                                rect.min
                                                    + egui::vec2(world[0] as f32, world[1] as f32)
                                                        * scale
                                            })
                                            .collect();
                                        let near = (0..path.len()).any(|segment| {
                                            let a = path[segment];
                                            let b = path[(segment + 1) % path.len()];
                                            let edge = b - a;
                                            let t = if edge.length_sq() > 0. {
                                                ((pos - a).dot(edge) / edge.length_sq())
                                                    .clamp(0., 1.)
                                            } else {
                                                0.
                                            };
                                            pos.distance(a + edge * t) <= 8.
                                        });
                                        near.then_some((layer.clone(), mask_index))
                                    },
                                )
                            });
                            if let Some((layer, mask_index)) = mask_hit {
                                studio.select_layer(&layer.id);
                                studio.edit_pen_path(&layer, Some(mask_index));
                                studio.pen.event_frame = Some(frame_nr);
                                continue;
                            }
                            let local = [
                                ((pos.x - rect.left()) / scale) as f64,
                                ((pos.y - rect.top()) / scale) as f64,
                            ];
                            let mut hit = false;
                            for id in c.layer_order.iter().rev() {
                                let l = c.layers.iter().find(|l| &l.id == id).unwrap();
                                if evaluate::layer_active(l, studio.time())
                                    && studio.hit_layer(d, l, local)
                                {
                                    hit = true;
                                    let mods = ctx.input(|i| i.modifiers);
                                    if mods.shift
                                        || mods.command
                                        || !studio.selected_ids().contains(id)
                                    {
                                        studio.select_with_modifiers(id, mods);
                                    }
                                    break;
                                }
                            }
                            if !hit {
                                studio.deselect_layers();
                            }
                            studio.drag = studio
                                .layer()
                                .filter(|l| !l.scene_3d)
                                .map(|l| evaluate::layer_values(&l, studio.time()).unwrap().0);
                            studio.drag_origin = Some(pos);
                            studio.drag_delta = Vec2::ZERO;
                        }
                        egui::Event::PointerMoved(pos) => {
                            if let Some((_, _, point)) = &mut studio.authoring.scale_drag {
                                *point = pos;
                            }
                            if let Some((_, point)) = &mut studio.ux.anchor_drag {
                                *point = pos;
                            }
                            if let Some(origin) = studio.drag_origin {
                                studio.drag_delta = (pos - origin) / scale;
                            }
                        }
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            ..
                        } => {
                            if let Some((layer, corner, _)) = studio.authoring.scale_drag.take() {
                                let (size, _) = evaluate::material(d, &layer);
                                let (point, value) = preview::scale_corner(
                                    &layer,
                                    studio.time(),
                                    corner,
                                    size,
                                    parenting::point(
                                        parenting::inverse(
                                            parenting::correction(d, &layer, studio.time())
                                                .unwrap(),
                                        )
                                        .unwrap(),
                                        [
                                            ((pos.x - rect.left()) / scale) as f64,
                                            ((pos.y - rect.top()) / scale) as f64,
                                        ],
                                    ),
                                    ctx.input(|i| i.modifiers.shift),
                                );
                                if studio.flush_fields() {
                                    studio.apply(vec![
                                        editor::property(
                                            &layer,
                                            "position",
                                            serde_json::json!(point),
                                            studio.time(),
                                            false,
                                        ),
                                        editor::property(
                                            &layer,
                                            "scale",
                                            serde_json::json!(value),
                                            studio.time(),
                                            false,
                                        ),
                                    ]);
                                }
                            }
                            if let Some((layer, _)) = studio.ux.anchor_drag.take() {
                                studio.move_anchor_world(
                                    &layer,
                                    parenting::point(
                                        parenting::inverse(
                                            parenting::correction(d, &layer, studio.time())
                                                .unwrap(),
                                        )
                                        .unwrap(),
                                        [
                                            ((pos.x - rect.left()) / scale) as f64,
                                            ((pos.y - rect.top()) / scale) as f64,
                                        ],
                                    ),
                                );
                            }
                            if let (Some(origin), Some(p)) =
                                (studio.drag_origin.take(), studio.drag.take())
                            {
                                let delta = (pos - origin) / scale;
                                if delta.length() > 0.5 {
                                    studio.set_position([
                                        p[0] + delta.x as f64,
                                        p[1] + delta.y as f64,
                                    ]);
                                }
                            }
                            studio.drag_delta = Vec2::ZERO;
                        }
                        _ => {}
                    }
                }
            }
            for l in c
                .layers
                .iter()
                .filter(|l| l.scene_3d && studio.selected_ids().contains(&l.id))
            {
                if let Ok((vertices, edges, _)) =
                    aetherflow_headless::scene3d::selection_geometry(d, l, studio.time())
                {
                    for edge in edges {
                        let points: Vec<_> = edge
                            .iter()
                            .filter_map(|i| {
                                aetherflow_headless::scene3d::project_point(
                                    d,
                                    vertices[*i],
                                    studio.time(),
                                )
                                .ok()
                                .flatten()
                            })
                            .map(|p| origin + egui::vec2(p[0] as f32, p[1] as f32) * scale)
                            .collect();
                        if points.len() == 2 {
                            ui.painter().with_clip_rect(canvas).line_segment(
                                [points[0], points[1]],
                                egui::Stroke::new(1.5, Color32::LIGHT_BLUE),
                            );
                        }
                    }
                }
            }
            let selected = studio.selected_ids();
            for l in c
                .layers
                .iter()
                .filter(|l| selected.contains(&l.id) && !l.scene_3d && !workspace::is_audio(d, l))
            {
                let (mut p, _) = evaluate::layer_values(l, studio.time()).unwrap();
                let delta = if studio.drag.is_some() {
                    studio.drag_delta
                } else {
                    Vec2::ZERO
                };
                let mut tr = evaluate::transform(l, studio.time()).unwrap();
                let (size, _) = evaluate::material(d, l);
                if let Some((layer, corner, pos)) = studio
                    .authoring
                    .scale_drag
                    .as_ref()
                    .filter(|(layer, _, _)| layer.id == l.id)
                {
                    let (point, value) = preview::scale_corner(
                        layer,
                        studio.time(),
                        *corner,
                        size,
                        parenting::point(
                            parenting::inverse(
                                parenting::correction(d, layer, studio.time()).unwrap(),
                            )
                            .unwrap(),
                            [
                                ((pos.x - rect.left()) / scale) as f64,
                                ((pos.y - rect.top()) / scale) as f64,
                            ],
                        ),
                        ctx.input(|i| i.modifiers.shift),
                    );
                    p = point;
                    tr.scale = value;
                }
                let points: Vec<_> = [[0., 0.], [size[0], 0.], size, [0., size[1]], [0., 0.]]
                    .iter()
                    .map(|corner| {
                        let world = parenting::point(
                            parenting::correction(d, l, studio.time()).unwrap(),
                            evaluate::world(*corner, p, &tr),
                        );
                        rect.min
                            + egui::vec2(world[0] as f32 + delta.x, world[1] as f32 + delta.y)
                                * scale
                    })
                    .collect();
                if !l.scene_3d {
                    for point in points.iter().take(4) {
                        ui.painter().rect_filled(
                            Rect::from_center_size(*point, Vec2::splat(7.)),
                            1.,
                            Color32::WHITE,
                        );
                    }
                }
                ui.painter().add(egui::Shape::line(
                    points,
                    egui::Stroke::new(1.5, Color32::from_rgb(215, 196, 255)),
                ));
                let mask_shapes = alpha::evaluated_mask_shapes_at_time(l, studio.time());
                for (mask_index, mask) in l.masks.iter().enumerate() {
                    let shape = match mask_shapes.as_ref() {
                        Ok(Some(shapes)) => {
                            let Some(shape) = shapes.get(mask_index) else {
                                continue;
                            };
                            shape
                        }
                        Ok(None) => &mask.shape,
                        Err(_) => continue,
                    };
                    let path: Vec<_> = alpha::mask_outline_points(shape)
                        .into_iter()
                        .map(|local| {
                            let world = parenting::point(
                                parenting::correction(d, l, studio.time()).unwrap(),
                                evaluate::world(local, p, &tr),
                            );
                            rect.min + egui::vec2(world[0] as f32, world[1] as f32) * scale
                        })
                        .collect();
                    if path.len() > 1 {
                        let selected_mask =
                            studio.pen.target.as_ref().is_some_and(|(id, index)| {
                                id == &l.id && *index == Some(mask_index)
                            });
                        ui.painter()
                            .with_clip_rect(canvas)
                            .add(egui::Shape::closed_line(
                                path,
                                egui::Stroke::new(
                                    if selected_mask { 2.0 } else { 1.25 },
                                    if selected_mask {
                                        Color32::WHITE
                                    } else {
                                        Color32::from_rgb(80, 220, 220)
                                    },
                                ),
                            ));
                    }
                }
                let p = parenting::point(parenting::correction(d, l, studio.time()).unwrap(), p);
                let anchor = studio
                    .ux
                    .anchor_drag
                    .as_ref()
                    .filter(|(layer, _)| layer.id == l.id)
                    .map_or(
                        rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale,
                        |(_, point)| *point,
                    );
                ui.painter()
                    .circle_stroke(anchor, 5., egui::Stroke::new(1., Color32::WHITE));
                for delta in [egui::vec2(9., 0.), egui::vec2(0., 9.)] {
                    ui.painter().line_segment(
                        [anchor - delta, anchor + delta],
                        egui::Stroke::new(1., Color32::WHITE),
                    );
                }
            }
        } else {
            if let Some(message) = studio.current_preview_failure().map(str::to_owned) {
                ui.vertical_centered(|ui| {
                    ui.colored_label(Color32::LIGHT_RED, "Preview failed");
                    ui.label(message);
                    if ui.button("Retry preview").clicked() {
                        studio.retry_failed_preview();
                        ctx.request_repaint();
                    }
                });
            } else {
                ui.label("Preparing preview…");
            }
            studio.paint_layer_bounds(ui.painter(), d, origin, scale);
        }
        studio.comp_guides(ui, Rect::from_min_size(origin, size));
        if !guide_busy && !ramp_on_timeline {
            studio.canvas_authoring(ui, d, Rect::from_min_size(origin, size), scale);
            studio.live_text_overlay(ui, d, Rect::from_min_size(origin, size), scale);
        }
        let guide_pan = if studio.alpha.tool == alpha::Tool::Hand {
            studio.alpha.gesture.map_or(Vec2::ZERO, |(a, b)| b - a)
        } else {
            Vec2::ZERO
        };
        studio.paint_user_guides(ui, origin + guide_pan, scale);
        if ramp_on_timeline {
            studio.place_ramp_point(
                ui,
                d,
                None,
                studio.time(),
                ramp_canvas.unwrap_or_else(|| Rect::from_min_size(origin, size)),
                viewport,
            );
        }
        studio.project_drag_feedback(ui, d, canvas, scale);
    }
    fn paint_layer_bounds(
        &self,
        painter: &egui::Painter,
        doc: &Document,
        origin: egui::Pos2,
        scale: f32,
    ) {
        if !self.ux.prefs.show_layer_bounds {
            return;
        }
        let time = self.time();
        let stroke = egui::Stroke::new(1., Color32::from_white_alpha(100));
        let to_screen = |p: [f64; 2]| origin + egui::vec2(p[0] as f32, p[1] as f32) * scale;
        for layer in &doc.composition().layers {
            if workspace::is_audio(doc, layer) || layer.camera.is_some() || layer.light.is_some() {
                continue;
            }
            if layer.scene_3d {
                if let Ok((vertices, edges, _)) =
                    aetherflow_headless::scene3d::selection_geometry(doc, layer, time)
                {
                    let points: Vec<_> = vertices
                        .iter()
                        .map(|p| {
                            aetherflow_headless::scene3d::project_point(doc, *p, time)
                                .ok()
                                .flatten()
                                .map(to_screen)
                        })
                        .collect();
                    for [a, b] in edges {
                        if let (Some(a), Some(b)) = (points[a], points[b]) {
                            painter.line_segment([a, b], stroke);
                        }
                    }
                }
            } else if let Ok(transform) = parenting::world(doc, layer, time) {
                let ([width, height], _) = evaluate::source_material(doc, layer);
                let points = [[0., 0.], [width, 0.], [width, height], [0., height]];
                painter.add(egui::Shape::closed_line(
                    points
                        .map(|p| to_screen(parenting::point(transform, p)))
                        .to_vec(),
                    stroke,
                ));
            }
        }
    }

    fn present_gpu_preview(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self
            .gpu_render_state
            .as_ref()
            .ok_or_else(|| "GPU preview unavailable: eframe has no wgpu render state".to_owned())?;
        let mut renderer = state.renderer.write();
        let id = if let Some(current) = &self.native_preview {
            renderer.update_egui_texture_from_wgpu_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
                current.id,
            );
            current.id
        } else {
            renderer.register_native_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            )
        };
        drop(renderer);
        self.native_preview = Some(NativePreviewTexture { id, output });
        Ok(id)
    }
    fn present_node_canvas_gpu_preview(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self.gpu_render_state.as_ref().ok_or_else(|| {
            "GPU node preview unavailable: eframe has no wgpu render state".to_owned()
        })?;
        let mut renderer = state.renderer.write();
        let id = if let Some(current) = &self.native_node_preview {
            renderer.update_egui_texture_from_wgpu_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
                current.id,
            );
            current.id
        } else {
            renderer.register_native_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            )
        };
        drop(renderer);
        self.native_node_preview = Some(NativePreviewTexture { id, output });
        Ok(id)
    }
    fn present_workflow_gpu_preview(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self.gpu_render_state.as_ref().ok_or_else(|| {
            "GPU workflow preview unavailable: eframe has no wgpu render state".to_owned()
        })?;
        let mut renderer = state.renderer.write();
        let id = if let Some(current) = &self.native_workflow_preview {
            renderer.update_egui_texture_from_wgpu_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
                current.id,
            );
            current.id
        } else {
            renderer.register_native_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            )
        };
        drop(renderer);
        self.native_workflow_preview = Some(NativePreviewTexture { id, output });
        Ok(id)
    }
    fn present_project_preview_gpu(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self.gpu_render_state.as_ref().ok_or_else(|| {
            "GPU project preview unavailable: eframe has no wgpu render state".to_owned()
        })?;
        let mut renderer = state.renderer.write();
        let id = if let Some(current) = &self.native_project_preview {
            renderer.update_egui_texture_from_wgpu_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
                current.id,
            );
            current.id
        } else {
            renderer.register_native_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            )
        };
        drop(renderer);
        self.native_project_preview = Some(NativePreviewTexture { id, output });
        Ok(id)
    }
    fn present_item_gpu_preview(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self.gpu_render_state.as_ref().ok_or_else(|| {
            "GPU item preview unavailable: eframe has no wgpu render state".to_owned()
        })?;
        let mut renderer = state.renderer.write();
        let id = if let Some(current) = &self.native_item_preview {
            renderer.update_egui_texture_from_wgpu_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
                current.id,
            );
            current.id
        } else {
            renderer.register_native_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            )
        };
        drop(renderer);
        self.native_item_preview = Some(NativePreviewTexture { id, output });
        Ok(id)
    }
    fn present_detail_preview_gpu(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self.gpu_render_state.as_ref().ok_or_else(|| {
            "GPU detail preview unavailable: eframe has no wgpu render state".to_owned()
        })?;
        let mut renderer = state.renderer.write();
        let id = if let Some(current) = &self.native_detail_preview {
            renderer.update_egui_texture_from_wgpu_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
                current.id,
            );
            current.id
        } else {
            renderer.register_native_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            )
        };
        drop(renderer);
        self.native_detail_preview = Some(NativePreviewTexture { id, output });
        Ok(id)
    }
    fn present_roto_preview_gpu(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self.gpu_render_state.as_ref().ok_or_else(|| {
            "GPU Roto preview unavailable: eframe has no wgpu render state".to_owned()
        })?;
        let mut renderer = state.renderer.write();
        let id = if let Some(current) = &self.native_roto_preview {
            renderer.update_egui_texture_from_wgpu_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
                current.id,
            );
            current.id
        } else {
            renderer.register_native_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            )
        };
        drop(renderer);
        self.native_roto_preview = Some(NativePreviewTexture { id, output });
        Ok(id)
    }
    fn present_chroma_preview_gpu(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self.gpu_render_state.as_ref().ok_or_else(|| {
            "GPU Chroma preview unavailable: eframe has no wgpu render state".to_owned()
        })?;
        let mut renderer = state.renderer.write();
        let id = if let Some(current) = &self.native_chroma_preview {
            renderer.update_egui_texture_from_wgpu_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
                current.id,
            );
            current.id
        } else {
            renderer.register_native_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            )
        };
        drop(renderer);
        self.native_chroma_preview = Some(NativePreviewTexture { id, output });
        Ok(id)
    }
    fn present_tracking_preview_gpu(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self.gpu_render_state.as_ref().ok_or_else(|| {
            "GPU Tracking preview unavailable: eframe has no wgpu render state".to_owned()
        })?;
        let mut renderer = state.renderer.write();
        let id = if let Some(current) = &self.native_tracking_preview {
            renderer.update_egui_texture_from_wgpu_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
                current.id,
            );
            current.id
        } else {
            renderer.register_native_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            )
        };
        drop(renderer);
        self.native_tracking_preview = Some(NativePreviewTexture { id, output });
        Ok(id)
    }
    fn clear_tracking_preview_gpu(&mut self) {
        let Some(preview) = self.native_tracking_preview.take() else {
            return;
        };
        self.release_native_preview(Some(preview));
    }
    fn clear_chroma_preview_gpu(&mut self) {
        let Some(preview) = self.native_chroma_preview.take() else {
            return;
        };
        self.release_native_preview(Some(preview));
    }
    fn can_show_preview(&self, doc: &Document) -> bool {
        self.shown.is_some_and(|(sid, _, _)| {
            sid == self.session.session_id()
                && self.preview_composition.as_ref() == Some(&doc.composition().id)
                && (self.authoring.views.enabled || self.shown_editor.is_none())
        })
    }
    fn ensure_selection(&mut self) {
        if !self.selected.is_empty() && self.layer().is_none() {
            self.selected = self
                .session
                .snapshot()
                .document
                .composition()
                .layer_order
                .last()
                .cloned()
                .unwrap_or_default();
        }
    }
    fn dialog_open(&self) -> bool {
        self.show_splash
            || self.ux.effect_picker.is_some()
            || self.ux.preferences_open
            || self.ux.plugin_manager_open
            || self.ux.workspace_dialog
            || self.ux.project_settings
            || self.item_editor.is_some()
            || self.settings.is_some()
            || self.solid_draft.is_some()
            || self.key_editor.is_some()
            || self.export_dialog
            || self.pending.is_some()
    }
    fn validate_splash_layout(
        color: image::ColorType,
        width: u32,
        height: u32,
    ) -> Result<u32, String> {
        const MAX_SPLASH_PIXELS: u64 = 2_000_000;
        let channels = match color {
            image::ColorType::Rgb8 => 3,
            image::ColorType::Rgba8 => 4,
            other => {
                return Err(format!(
                    "embedded splash PNG has unsupported decoded layout {other:?}"
                ));
            }
        };
        let pixels = u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or_else(|| "embedded splash PNG dimensions overflow".to_owned())?;
        if width == 0 || height == 0 || pixels > MAX_SPLASH_PIXELS {
            return Err("embedded splash PNG dimensions exceed the GPU display limit".into());
        }
        Ok(channels)
    }

    fn prepare_splash_display(
        bytes: &[u8],
    ) -> Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String> {
        const MAX_SPLASH_BYTES: usize = 8 * 1024 * 1024;
        if bytes.is_empty() || bytes.len() > MAX_SPLASH_BYTES {
            return Err("embedded splash PNG exceeds its byte limit".into());
        }
        let image = image::load_from_memory(bytes)
            .map_err(|error| format!("could not decode embedded splash PNG: {error}"))?;
        let width = image.width();
        let height = image.height();
        let channels = Self::validate_splash_layout(image.color(), width, height)?;
        let raw_pixels: &[u8] = match &image {
            image::DynamicImage::ImageRgb8(image) if channels == 3 => image.as_raw(),
            image::DynamicImage::ImageRgba8(image) if channels == 4 => image.as_raw(),
            _ => return Err("embedded splash decoded layout changed unexpectedly".into()),
        };
        let display = aetherflow_headless::gpu_display::prepare_static_ui_rgba8(
            raw_pixels,
            width,
            height,
            channels,
            &|| false,
        )
        .map_err(|error| format!("could not prepare embedded splash display: {error}"))?;
        Ok(Arc::new(display))
    }

    fn load_splash_texture(&self, bytes: &[u8]) -> Result<NativePreviewTexture, String> {
        let output = Self::prepare_splash_display(bytes)?;
        let state = self
            .gpu_render_state
            .as_ref()
            .ok_or_else(|| "GPU splash display unavailable: eframe has no wgpu state".to_owned())?;
        let mut renderer = state.renderer.write();
        let id = renderer.register_native_texture(
            &state.device,
            output.view(),
            eframe::wgpu::FilterMode::Linear,
        );
        Ok(NativePreviewTexture { id, output })
    }

    fn ensure_splash_textures(&mut self) {
        const MAX_ATTEMPTS: u8 = 2;
        if self.splash_texture.is_none() && self.splash_texture_attempts < MAX_ATTEMPTS {
            self.splash_texture_attempts += 1;
            match self.load_splash_texture(include_bytes!("../../assets/aetherflow-splash.png")) {
                Ok(texture) => self.splash_texture = Some(texture),
                Err(error) => self.status = format!("Splash GPU display unavailable: {error}"),
            }
        }
        if self.splash_logo.is_none() && self.splash_logo_attempts < MAX_ATTEMPTS {
            self.splash_logo_attempts += 1;
            match self.load_splash_texture(include_bytes!("../../assets/aetherflow-logo.png")) {
                Ok(texture) => self.splash_logo = Some(texture),
                Err(error) => self.status = format!("Splash logo GPU display unavailable: {error}"),
            }
        }
    }
    fn splash_ui(&mut self, ctx: &egui::Context) {
        if !self.show_splash {
            return;
        }
        self.ensure_splash_textures();
        let screen = ctx.content_rect();
        // Keep the dimming layer below the splash card. Both using Foreground
        // allowed the layer-id ordering to put the backdrop over the card.
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("aetherflow-startup-splash-backdrop"),
        ));
        // Keep the workspace visible beneath the startup card.  A translucent
        // veil preserves the familiar editor context while still giving the
        // splash enough contrast to read as a modal surface.
        painter.rect_filled(screen, 0., Color32::from_rgba_unmultiplied(7, 11, 17, 168));
        if ctx.input(|i| i.pointer.any_click()) {
            self.show_splash = false;
            return;
        }
        let splash = self.splash_texture.as_ref().map(|texture| texture.id);
        let logo = self.splash_logo.as_ref().map(|texture| texture.id);
        egui::Area::new(egui::Id::new("aetherflow-startup-splash"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                // Keep the card compact on large displays; the artwork and
                // notices are intentionally arranged as a small startup
                // surface rather than a second workspace.
                let width = ((screen.width() - 48.) / 3.).clamp(420., 560.);
                let max_height = ((screen.height() - 190.) / 3.).max(180.);
                egui::Frame::new()
                    .fill(Color32::from_rgb(18, 24, 32))
                    .stroke(egui::Stroke::new(1., Color32::from_rgb(82, 102, 118)))
                    .corner_radius(12)
                    .inner_margin(18)
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            if let Some(logo) = logo {
                                ui.add(
                                    egui::Image::new(egui::load::SizedTexture::new(
                                        logo,
                                        egui::vec2(48., 48.),
                                    )),
                                );
                            }
                            ui.vertical(|ui| {
                                ui.heading("AetherFlow Studio");
                                if self.status.starts_with("Splash") {
                                    ui.label(
                                        egui::RichText::new(&self.status)
                                            .small()
                                            .color(Color32::from_rgb(255, 150, 132)),
                                    );
                                }
                                ui.label(
                                    egui::RichText::new("Creative tools for motion work")
                                        .color(Color32::from_rgb(185, 205, 218)),
                                );
                                ui.label(
                                    egui::RichText::new(format!("Version {}", self.app_version))
                                        .small()
                                        .weak(),
                                );
                            });
                        });
                        ui.add_space(12.);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                if let Some(splash) = splash {
                                    // BlogBG is the branded splash artwork (1330×1182).
                                    let aspect = 1330. / 1182.;
                                    let image_width = (width * 0.56).min(max_height * aspect);
                                    ui.add(egui::Image::new(egui::load::SizedTexture::new(
                                        splash,
                                        egui::vec2(image_width, image_width / aspect),
                                    )));
                                }
                            });
                            ui.separator();
                            let copy_width = width * 0.38;
                            ui.allocate_ui_with_layout(
                                egui::vec2(copy_width, max_height),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("aetherflow-startup-copy")
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            ui.set_width(copy_width);
                                            ui.heading("About");
                                            ui.label(
                                                "AetherFlow Studio is a creative workspace for motion design, animation, and compositing. Build and refine visual work with an integrated set of tools designed to support your process from first idea to final render.",
                                            );
                                            ui.add_space(10.);
                                            ui.heading("License");
                                            ui.label("AetherFlow Studio is proprietary software. All rights reserved.");
                                            ui.label(
                                                egui::RichText::new(
                                                    "Third-party software notices and license information are included in the application bundle.",
                                                )
                                                .small()
                                                .weak(),
                                            );
                                            ui.add_space(10.);
                                            ui.heading("Credits");
                                            ui.label("Designed and developed by the AetherFlow Studio team.");
                                        });
                                },
                            );
                        });
                        ui.add_space(10.);
                        ui.label(
                            egui::RichText::new("Click anywhere to continue")
                                .small()
                                .weak(),
                        );
                    });
            });
    }
    fn inspector_ui(&mut self, ui: &mut egui::Ui) {
        if self.project_comp_properties(ui) {
            return;
        }
        if self.layer().and_then(|l| l.source).is_some_and(|id| {
            self.session
                .document()
                .extensions
                .get("org.aetherflow.text")
                .and_then(|v| v.get(&id))
                .is_some()
        }) && ui.button("Edit text…").clicked()
        {
            self.open_text_editor(true);
        }
        if self
            .layer()
            .and_then(|l| l.source)
            .and_then(|id| aetherflow_headless::text::source(self.session.document(), &id))
            .is_some()
        {
            egui::CollapsingHeader::new("Font")
                .default_open(true)
                .show(ui, |ui| self.font_panel(ui));
        }
        ui.separator();
        self.pen_properties(ui);
        if self.layer().is_none() {
            ui.label("Select a layer to edit.");
            return;
        }
        ui.label("Name");
        let name_response = ui.text_edit_singleline(&mut self.name);
        let mut field_focused = name_response.has_focus();
        let mut field_dragging = false;
        let mut field_finished = name_response.lost_focus();
        if name_response.changed() {
            self.playing = false;
            self.inspector_field_dirty = true;
        }
        if self
            .layer()
            .is_some_and(|l| workspace::is_audio(&self.session.snapshot().document, &l))
        {
            ui.add_space(8.);
            ui.strong("Audio");
            let response = ui.add(egui::Slider::new(&mut self.opacity, 0.0..=1.0).text("Volume"));
            if response.changed() {
                self.playing = false;
                self.inspector_field_dirty = true;
            }
            field_focused |= response.has_focus();
            field_dragging |= response.dragged();
            field_finished |= response.lost_focus() || response.drag_stopped();
            self.auto_commit_inspector_fields(field_focused, field_dragging, field_finished);
            ui.small("The layer checkbox mutes or enables audio.");
            self.layer_effects_inspector(ui);
            return;
        }
        if let Some(layer) = self.layer().filter(|l| l.camera.is_some()) {
            self.object_controls(ui);
            self.graph_controls(ui, &layer);
            self.layer_effects_inspector(ui);
            return;
        }
        if let Some(layer) = self.layer() {
            if let Some(id) = &layer.source {
                self.visual_item_controls(ui, id);
            }
            self.modifier_controls(ui, &layer);
        }
        egui::CollapsingHeader::new("Transform")
            .id_salt((self.selected.clone(), "inspector-transform"))
            .default_open(true)
            .show_unindented(ui, |ui| {
                self.object_controls(ui);
                if self.layer().is_some_and(|l| l.scene_3d) {
                    return;
                }
                let (focused, dragging, finished) = self.transform_controls(ui);
                field_focused |= focused;
                field_dragging |= dragging;
                field_finished |= finished;
            });
        let inline_source = self.layer().is_some_and(|l| l.source.is_none());
        egui::CollapsingHeader::new("Geometry / Appearance")
            .id_salt((self.selected.clone(), "inspector-geometry-appearance"))
            .default_open(false)
            .show_unindented(ui, |ui| {
                ui.add_enabled_ui(inline_source, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Size");
                        for (value, label) in self.size.iter_mut().zip(["W ", "H "]) {
                            let response = ui.add_sized(
                                [54., 20.],
                                icons::Number::new(value).prefix(label).range(1.0..=10000.),
                            );
                            if response.changed() {
                                self.playing = false;
                                self.inspector_field_dirty = true;
                            }
                            field_focused |= response.has_focus();
                            field_dragging |= response.dragged();
                            field_finished |= response.lost_focus() || response.drag_stopped();
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Color");
                        let response = ui.color_edit_button_srgba_unmultiplied(&mut self.color);
                        if response.changed() {
                            self.playing = false;
                            self.inspector_field_dirty = true;
                        }
                        field_focused |= response.has_focus();
                        field_dragging |= response.dragged();
                        field_finished |= response.lost_focus() || response.drag_stopped();
                    });
                });
            });
        self.auto_commit_inspector_fields(field_focused, field_dragging, field_finished);
        self.transform_action_buttons(ui);
        self.mask_controls(ui);
        self.layer_effects_inspector(ui);
    }
    fn key_editor_ui(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.key_editor.take() else {
            return;
        };
        let layer_target = matches!(&draft.target, key_selection::TrackTarget::Layer);
        let mask_address = layer_target
            .then(|| aetherflow_headless::mask_animation::address(&draft.property))
            .flatten();
        if mask_address.is_some_and(|(_, leaf)| leaf == "path") {
            self.status = "Mask path keys are edited from their Timeline lane".into();
            return;
        }
        let key_title = if layer_target {
            mask_key_title(
                &self.session.snapshot().document,
                &draft.layer,
                &draft.property,
            )
            .unwrap_or_else(|| draft.property.clone())
        } else {
            draft.property.clone()
        };
        let mut keep = true;
        egui::Modal::new(egui::Id::new("key_editor")).show(ctx, |ui| {
            ui.heading(format!("Edit {key_title} key"));
            ui.add(
                icons::Number::new(&mut draft.frame)
                    .prefix("Frame ")
                    .speed(0.1),
            );
            ui.small("Fractional frames are supported to 0.001 frame when retimed.");
            if ["position", "anchor", "scale"].contains(&draft.property.as_str()) {
                ui.horizontal(|ui| {
                    ui.add(icons::Number::new(&mut draft.position[0]).prefix("X "));
                    ui.add(icons::Number::new(&mut draft.position[1]).prefix("Y "));
                });
            } else if let Some((minimum, maximum, suffix)) = mask_key_bounds(&draft.property) {
                let mut display =
                    mask_key_display_value(&draft.property, draft.opacity).unwrap_or(draft.opacity);
                if mask_address.is_some_and(|(_, leaf)| leaf == "opacity") {
                    if ui
                        .add(
                            egui::Slider::new(&mut display, minimum..=maximum)
                                .text(format!("{key_title} (%)")),
                        )
                        .changed()
                    {
                        draft.opacity = mask_key_value_from_display(&draft.property, display)
                            .unwrap_or(display);
                    }
                } else if ui
                    .add(
                        icons::Number::new(&mut display)
                            .range(minimum..=maximum)
                            .prefix(format!("{key_title} "))
                            .suffix(suffix),
                    )
                    .changed()
                {
                    draft.opacity =
                        mask_key_value_from_display(&draft.property, display).unwrap_or(display);
                }
            } else {
                if draft.property == "opacity" {
                    let mut percent = draft.opacity * 100.0;
                    if ui
                        .add(egui::Slider::new(&mut percent, 0.0..=100.).text("Opacity / volume"))
                        .changed()
                    {
                        draft.opacity = percent / 100.0;
                    }
                } else {
                    ui.add(icons::Number::new(&mut draft.opacity).prefix(
                        if draft.property == "rotation"
                            || draft.property.starts_with("objectRotation")
                        {
                            "Degrees "
                        } else {
                            "Value "
                        },
                    ));
                }
            }
            if !draft.error.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, &draft.error);
            }
            ui.horizontal(|ui| {
                let apply = ui.button("Apply key").clicked();
                let remove = ui.button("Delete key").clicked();
                if apply || remove {
                    let snap = self.session.snapshot();
                    let result = (|| -> aetherflow_headless::Result<Vec<Command>> {
                        if snap.session_id != draft.session_id || snap.revision != draft.revision {
                            return Err(aetherflow_headless::error(
                                "REVISION_CONFLICT",
                                "key",
                                "document changed; reopen the key editor",
                            ));
                        }
                        let c = snap.document.composition();
                        let l = c.layers.iter().find(|l| l.id == draft.layer).unwrap();
                        if let key_selection::TrackTarget::Effect(effect_index) = &draft.target {
                            let mut document = snap.document.clone();
                            let fps = document.composition().fps;
                            if !draft.frame.is_finite()
                                || draft.frame.abs() > 86400. * fps.seconds()
                                || draft.frame < 0.
                            {
                                return Err(aetherflow_headless::error(
                                    "INVALID_TIME",
                                    "key",
                                    "frame is outside the timeline",
                                ));
                            }
                            let layer = document
                                .composition_mut()
                                .layers
                                .iter_mut()
                                .find(|layer| layer.id == draft.layer)
                                .unwrap();
                            let effect = layer.effects.get_mut(*effect_index).ok_or_else(|| {
                                aetherflow_headless::error(
                                    "REVISION_CONFLICT",
                                    "key",
                                    "effect was removed; reopen the key editor",
                                )
                            })?;
                            let sampled =
                                aetherflow_headless::effects::animated(effect, self.time());
                            let track =
                                effect.animation.get_mut(&draft.property).ok_or_else(|| {
                                    aetherflow_headless::error(
                                        "REVISION_CONFLICT",
                                        "key",
                                        "effect track was removed; reopen the key editor",
                                    )
                                })?;
                            let index = track
                                .keys
                                .iter()
                                .position(|key| key.time.compare(draft.original_time).is_eq())
                                .ok_or_else(|| {
                                    aetherflow_headless::error(
                                        "REVISION_CONFLICT",
                                        "key",
                                        "key was removed; reopen the key editor",
                                    )
                                })?;
                            if remove {
                                track.keys.remove(index);
                                if track.keys.is_empty() {
                                    effect.animation.remove(&draft.property);
                                    if draft.property == "amount" {
                                        effect.amount = sampled.amount;
                                    } else if let Some(value) = sampled.params.get(&draft.property)
                                    {
                                        effect.params.insert(draft.property.clone(), *value);
                                    }
                                }
                            } else {
                                if draft.frame != draft.original_frame {
                                    track.keys[index].time = Time::wide(
                                        (draft.frame * 1000.).round() as i128 * fps.den as i128,
                                        1000 * fps.num as i128,
                                    )?;
                                }
                                track.keys[index].value = serde_json::json!(draft.opacity);
                                track.keys.sort_by(|a, b| a.time.compare(b.time));
                            }
                            document.validate()?;
                            return Ok(vec![Command::ReplaceDocument { document }]);
                        }
                        let view = aetherflow_headless::modifiers::edit_layer(l);
                        let l = &view;
                        let mut track = l
                            .tracks
                            .iter()
                            .find(|t| t.property == draft.property)
                            .unwrap()
                            .clone();
                        let index = track
                            .keys
                            .iter()
                            .position(|k| k.time.compare(draft.original_time).is_eq())
                            .unwrap();
                        if remove {
                            let removed = track.keys.remove(index);
                            if track.keys.is_empty() {
                                return Ok(vec![
                                    Command::RemoveTrack {
                                        layer: l.id.clone(),
                                        property: draft.property.clone(),
                                    },
                                    Command::Property {
                                        layer: l.id.clone(),
                                        property: draft.property.clone(),
                                        value: removed.value,
                                    },
                                ]);
                            }
                        } else {
                            if !draft.frame.is_finite()
                                || draft.frame.abs() > 86400. * c.fps.seconds()
                                || (l.timing.is_none() && draft.frame < 0.)
                            {
                                return Err(aetherflow_headless::error(
                                    "INVALID_TIME",
                                    "key",
                                    "frame is outside the timeline",
                                ));
                            }
                            if draft.frame != draft.original_frame {
                                track.keys[index].time = Time::wide(
                                    (draft.frame * 1000.).round() as i128 * c.fps.den as i128,
                                    1000 * c.fps.num as i128,
                                )?;
                            }
                            track.keys[index].value = if ["position", "anchor", "scale"]
                                .contains(&draft.property.as_str())
                            {
                                serde_json::json!(draft.position)
                            } else {
                                serde_json::json!(draft.opacity)
                            };
                            track.keys.sort_by(|a, b| a.time.compare(b.time));
                        }
                        Ok(vec![Command::Track {
                            layer: l.id.clone(),
                            value: track,
                        }])
                    })();
                    match result.and_then(|commands| self.session.apply(draft.revision, &commands))
                    {
                        Ok(_) => {
                            if let key_selection::TrackTarget::Effect(index) = &draft.target {
                                self.authoring
                                    .selected_keys
                                    .remove(&key_selection::effect_key_id(
                                        &draft.layer,
                                        *index,
                                        &draft.property,
                                        draft.original_time,
                                    ));
                                if !remove {
                                    let fps = self.session.snapshot().document.composition().fps;
                                    let time = if draft.frame == draft.original_frame {
                                        Some(draft.original_time)
                                    } else {
                                        Time::wide(
                                            (draft.frame * 1000.).round() as i128 * fps.den as i128,
                                            1000 * fps.num as i128,
                                        )
                                        .ok()
                                    };
                                    if let Some(time) = time {
                                        self.authoring.selected_keys.insert(
                                            key_selection::effect_key_id(
                                                &draft.layer,
                                                *index,
                                                &draft.property,
                                                time,
                                            ),
                                        );
                                    }
                                    self.authoring.graph_target =
                                        key_selection::TrackTarget::Effect(*index);
                                }
                            }
                            let snapshot = self.session.snapshot();
                            self.authoring.effect_key_revision =
                                Some((snapshot.session_id, snapshot.revision));
                            self.fields_for = None;
                            self.edit_started = Some(Instant::now());
                            self.status = "Key updated · Cmd+Z to undo".into();
                            keep = false;
                        }
                        Err(e) => draft.error = e.to_string(),
                    }
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        });
        if keep {
            self.key_editor = Some(draft);
        }
    }
    fn duplicate(&mut self) {
        self.duplicate_focused_selection();
    }
    fn open_settings(&mut self) {
        self.open_composition_dialog(false);
    }

    fn open_composition_dialog(&mut self, creating: bool) {
        if !self.flush_fields() {
            return;
        }
        self.playing = false;
        let doc = self.session.snapshot().document;
        let c = doc.composition();
        let name = if creating {
            (1..)
                .map(|index| format!("Comp {index}"))
                .find(|name| !doc.compositions.iter().any(|comp| comp.name == *name))
                .expect("composition count is bounded")
        } else {
            c.name.clone()
        };
        self.settings = Some(CompositionDraft {
            creating,
            advanced: false,
            lock_aspect: false,
            scene_samples: c.scene_samples,
            motion_blur: c.motion_blur.clone(),
            name,
            width: c.width,
            height: c.height,
            fps: c.fps,
            seconds: c.duration.seconds(),
            error: String::new(),
        });
    }
    fn settings_ui(&mut self, ctx: &egui::Context) {
        let Some(mut settings) = self.settings.take() else {
            return;
        };
        let mut keep = true;
        let modal = egui::Modal::new(egui::Id::new("composition_settings")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.heading("Composition Settings");
            icons::property_row(ui, "Composition Name", |ui| {
                ui.add_sized(
                    [ui.available_width(), 22.],
                    egui::TextEdit::singleline(&mut settings.name),
                );
            });
            ui.horizontal(|ui| {
                ui.selectable_value(&mut settings.advanced, false, "Basic");
                ui.selectable_value(&mut settings.advanced, true, "Advanced");
            });
            ui.separator();
            if settings.advanced {
                alpha::scene_quality(ui, &mut settings.scene_samples);
                alpha::motion_settings(ui, &mut settings.motion_blur);
            } else {
                icons::property_row(ui, "Preset", |ui| {
                    let presets = [
                        ("HD 720 · 24 fps", 1280, 720, 24),
                        ("HD 1080 · 24 fps", 1920, 1080, 24),
                        ("UHD 4K · 25 fps", 3840, 2160, 25),
                        ("Square · 30 fps", 1080, 1080, 30),
                        ("Portrait · 30 fps", 1080, 1920, 30),
                    ];
                    let current = presets
                        .iter()
                        .find(|(_, w, h, f)| {
                            *w == settings.width
                                && *h == settings.height
                                && settings.fps == Time::new(*f, 1).unwrap()
                        })
                        .map_or("Custom", |p| p.0);
                    egui::ComboBox::from_id_salt("new-comp-preset")
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            for (label, w, h, f) in presets {
                                if ui.selectable_label(label == current, label).clicked() {
                                    settings.width = w;
                                    settings.height = h;
                                    settings.fps = Time::new(f, 1).unwrap();
                                }
                            }
                        });
                });
                let mut size = [f64::from(settings.width), f64::from(settings.height)];
                edit_dialog_dimensions(ui, &mut size, &mut settings.lock_aspect, 4096.);
                [settings.width, settings.height] = size.map(|dimension| dimension as u32);
                icons::property_row(ui, "Frame Rate", |ui| {
                    egui::ComboBox::from_id_salt("composition-fps")
                        .selected_text(format!("{:.3} fps", settings.fps.seconds()))
                        .show_ui(ui, |ui| {
                            for (num, den, label) in [
                                (24, 1, "24"),
                                (25, 1, "25"),
                                (30, 1, "30"),
                                (50, 1, "50"),
                                (60, 1, "60"),
                                (24000, 1001, "23.976"),
                                (30000, 1001, "29.97"),
                                (60000, 1001, "59.94"),
                            ] {
                                ui.selectable_value(
                                    &mut settings.fps,
                                    Time::new(num, den).unwrap(),
                                    label,
                                );
                            }
                        });
                });
                icons::property_row(ui, "Duration", |ui| {
                    ui.add(
                        icons::Number::new(&mut settings.seconds)
                            .suffix(" s")
                            .range(0.001..=3600.)
                            .speed(0.1),
                    );
                });
            }
            if !settings.error.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, &settings.error);
            }
            let (confirm, cancel) = settings_dialog_actions(ui);
            if confirm {
                match self.commit_composition_dialog(&settings) {
                    Ok(()) => keep = false,
                    Err(error) => settings.error = error.to_string(),
                }
            }
            keep &= !cancel;
        });
        keep &= !modal.should_close();
        if keep {
            self.settings = Some(settings);
        }
    }
    fn commit_composition_dialog(
        &mut self,
        settings: &CompositionDraft,
    ) -> aetherflow_headless::Result<()> {
        let name = settings.name.trim();
        if name.is_empty() {
            return Err(aetherflow_headless::error(
                "INVALID_VALUE",
                "composition name",
                "Enter a composition name",
            ));
        }
        let duration = Time::new((settings.seconds * 1000.).round() as i64, 1000)?;
        let mut doc = self.session.snapshot().document;
        let new_comp = if settings.creating {
            let mut c = editor::blank().compositions.remove(0);
            c.id = editor::unique_layer_id(&doc);
            c.layers.clear();
            c.layer_order.clear();
            let id = c.id.clone();
            doc.compositions.push(c);
            doc.active_composition = Some(id.clone());
            editor::feature(&mut doc, "composition-instances.v1");
            Some(id)
        } else {
            None
        };
        let mut scratch = Session::new(doc)?;
        scratch.apply(
            0,
            &[
                Command::CompositionSettings {
                    name: name.into(),
                    width: settings.width,
                    height: settings.height,
                    fps: settings.fps,
                    duration,
                },
                Command::SceneSamples {
                    samples: settings.scene_samples,
                },
            ],
        )?;
        let mut next = scratch.snapshot().document;
        if new_comp.is_none() {
            next.composition_mut().motion_blur = settings.motion_blur.clone();
            editor::feature(&mut next, "motion-blur.v1");
        }
        editor::timeline_frames(&next)?;
        next.validate()?;
        if new_comp.is_some() {
            self.sync_comp_tabs();
            self.ux.comp_frames.insert(
                self.session.snapshot().document.composition().id.clone(),
                self.frame,
            );
        }
        let revision = self.session.revision();
        self.replace_project(next);
        if self.session.revision() == revision {
            return Err(aetherflow_headless::error(
                "EDIT_FAILED",
                "composition",
                &self.status,
            ));
        }
        if let Some(id) = new_comp {
            self.frame = 0;
            self.project_selection = id;
            self.alpha.item_view = false;
            self.requested = None;
            self.shown = None;
        } else {
            self.frame = self
                .frame
                .min(editor::timeline_frames(&self.session.snapshot().document)? - 1);
        }
        self.sync_comp_tabs();
        Ok(())
    }

    fn open_solid_dialog(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let snap = self.session.snapshot();
        let comp = snap.document.composition();
        let name = (1..)
            .map(|index| format!("Solid {index}"))
            .find(|name| !comp.layers.iter().any(|layer| layer.name == *name))
            .expect("layer count is bounded");
        self.playing = false;
        self.solid_draft = Some(SolidDraft {
            session: snap.session_id,
            composition: comp.id.clone(),
            name,
            size: [f64::from(comp.width), f64::from(comp.height)],
            lock_aspect: true,
            color: [0.22, 0.36, 0.57, 1.],
            error: String::new(),
        });
    }

    fn solid_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.solid_draft.take() else {
            return;
        };
        let snap = self.session.snapshot();
        let comp = snap.document.composition();
        if snap.session_id != draft.session || comp.id != draft.composition {
            return;
        }
        let mut keep = true;
        let modal = egui::Modal::new(egui::Id::new("new-solid")).show(ctx, |ui| {
            solid_settings_fields(
                ui,
                &mut draft.name,
                &mut draft.size,
                &mut draft.color,
                &mut draft.lock_aspect,
                [f64::from(comp.width), f64::from(comp.height)],
            );
            if !draft.error.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, &draft.error);
            }
            let (confirm, cancel) = settings_dialog_actions(ui);
            if confirm {
                match self.insert_plane_layer(
                    "solid",
                    draft.name.trim(),
                    draft.size,
                    solid_color_to_linear(draft.color),
                ) {
                    Ok(()) => keep = false,
                    Err(error) => draft.error = error.to_string(),
                }
            }
            keep &= !cancel;
        });
        if keep && !modal.should_close() {
            self.solid_draft = Some(draft);
        }
    }

    fn add_adjustment_layer(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let snap = self.session.snapshot();
        let comp = snap.document.composition();
        let name = (1..)
            .map(|index| format!("Adjustment Layer {index}"))
            .find(|name| !comp.layers.iter().any(|layer| layer.name == *name))
            .expect("layer count is bounded");
        if let Err(error) = self.insert_plane_layer(
            "adjustment",
            &name,
            [comp.width as f64, comp.height as f64],
            [0.; 4],
        ) {
            self.status = error.to_string();
        }
    }

    fn poll_export(&mut self, ctx: &egui::Context) {
        if let Some(job) = &self.export_job {
            match job.result.try_recv() {
                Ok(result) => {
                    self.status = match result {
                        Ok(report) => format!(
                            "Export {} · {} frames · {}",
                            report.status,
                            report.completed_frames,
                            job.path.display()
                        ),
                        Err(e) => format!("Export failed: {e}"),
                    };
                    self.alpha
                        .render_history
                        .push((job.path.clone(), self.status.clone()));
                    self.last_export = Some(job.path.clone());
                    self.export_job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.status = "Export worker stopped; output may be incomplete".into();
                    self.export_job = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
    }
    fn time(&self) -> Time {
        evaluate::frame_time(self.session.document().composition(), self.frame).unwrap()
    }
    fn apply(&mut self, commands: Vec<Command>) {
        if !self.flush_fields() {
            return;
        }
        self.playing = false;
        let revision = self.session.revision();
        match aetherflow_headless::capabilities::apply(
            &mut self.session,
            revision,
            &commands,
            if self.history_user_phase {
                self.history_gesture
            } else {
                None
            },
        ) {
            Ok(_) => {
                self.ensure_selection();
                self.fields_for = None;
                self.edit_started = Some(Instant::now());
                self.status = "Edit applied · Cmd+Z to undo".into();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn history(&mut self, redo: bool) {
        if self.pen_history(redo) {
            return;
        }
        if !self.flush_fields() {
            return;
        }
        let r = if redo {
            self.session.redo(self.session.revision())
        } else {
            self.session.undo(self.session.revision())
        };
        match r {
            Ok(_) => {
                self.ensure_selection();
                self.sync_pen();
                self.playing = false;
                self.frame = self
                    .frame
                    .min(editor::timeline_frames(&self.session.snapshot().document).unwrap() - 1);
                self.fields_for = None;
                self.edit_started = Some(Instant::now());
                self.status = if redo { "Redone" } else { "Undone" }.into();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn action(&mut self, a: Action, ctx: &egui::Context) {
        if !self.flush_fields() {
            return;
        }
        self.playing = false;
        if self.session.dirty() {
            self.pending = Some(a);
        } else {
            self.perform(a, ctx);
        }
    }
    fn perform(&mut self, a: Action, ctx: &egui::Context) {
        match a {
            Action::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Action::New => {
                let mut d = editor::blank();
                editor::materialize_sources(&mut d).unwrap();
                self.session = Session::new(d).unwrap();
                self.alpha.item_layer = None;
                self.selected = self
                    .session
                    .snapshot()
                    .document
                    .composition()
                    .layer_order
                    .last()
                    .unwrap()
                    .clone();
                self.target = None;
                self.frame = 0;
                self.playing = false;
                self.fields_for = None;
                self.requested = None;
                self.shown = None;
                self.texture = None;
                self.edit_started = None;
                self.status = "New unsaved composition".into();
            }
            Action::Recovered(doc) => {
                let previous = self.session.snapshot().session_id;
                let mut recovered = *doc;
                if let Err(error) = editor::materialize_sources(&mut recovered)
                    .and_then(|()| editor::timeline_frames(&recovered))
                {
                    self.status = error.to_string();
                    return;
                }
                let migration =
                    match aetherflow_headless::workflows::reconcile_graph_output_instances_for_open(
                        &recovered,
                    ) {
                        Ok(migration) => migration,
                        Err(message) => {
                            self.status = aetherflow_headless::error(
                                "INVALID_WORKFLOW_BRIDGE",
                                "recovery",
                                &message,
                            )
                            .to_string();
                            return;
                        }
                    };
                let migrated = migration.is_some();
                let mut session = match Session::new(recovered) {
                    Ok(session) => session,
                    Err(error) => {
                        self.status = error.to_string();
                        return;
                    }
                };
                if let Some(document) = migration {
                    if let Err(error) =
                        session.apply(session.revision(), &[Command::ReplaceDocument { document }])
                    {
                        self.status = error.to_string();
                        return;
                    }
                }
                let opened = session.snapshot();
                self.selected = opened
                    .document
                    .composition()
                    .layer_order
                    .last()
                    .cloned()
                    .unwrap_or_default();
                self.session = session;
                self.alpha.item_layer = None;
                self.target = None;
                self.frame = 0;
                self.playing = false;
                self.fields_for = None;
                self.requested = None;
                self.shown = None;
                self.texture = None;
                self.edit_started = None;
                if self.session.snapshot().session_id != previous {
                    let parent = PathBuf::from(&self.path)
                        .parent()
                        .map(|p| p.to_path_buf())
                        .unwrap_or_else(std::env::temp_dir);
                    self.path = parent.join("Recovered Project.afp").display().to_string();
                    self.status = if migrated {
                        "Recovered as an unsaved copy · connected graph-output transforms updated in memory; Save As to keep it".into()
                    } else {
                        "Recovered as an unsaved copy · Save As to keep it".into()
                    };
                }
            }
            Action::Example(mut doc) => {
                if let Err(e) = editor::materialize_sources(&mut doc) {
                    self.status = e.to_string();
                    return;
                }
                self.selected = doc
                    .composition()
                    .layer_order
                    .last()
                    .cloned()
                    .unwrap_or_default();
                self.session = Session::new(*doc).unwrap();
                self.alpha.item_layer = None;
                self.target = None;
                self.frame = 0;
                self.playing = false;
                self.fields_for = None;
                self.requested = None;
                self.shown = None;
                self.texture = None;
                self.edit_started = None;
                self.status = "Example opened as an unsaved composition".into();
            }
            Action::Open(path) => match storage::open(&path).and_then(|mut d| {
                editor::materialize_sources(&mut d)?;
                editor::timeline_frames(&d)?;
                let migration =
                    aetherflow_headless::workflows::reconcile_graph_output_instances_for_open(&d)
                        .map_err(|message| {
                        aetherflow_headless::error("INVALID_WORKFLOW_BRIDGE", "project", &message)
                    })?;
                Ok((d, migration))
            }) {
                Ok((d, migration)) => match storage::SaveTarget::new(path.clone()) {
                    Ok(t) => {
                        let mut session = match Session::new(d) {
                            Ok(session) => session,
                            Err(error) => {
                                self.status = error.to_string();
                                return;
                            }
                        };
                        let original = session.snapshot();
                        session.saved(&original);
                        let migrated = if let Some(document) = migration {
                            match session
                                .apply(original.revision, &[Command::ReplaceDocument { document }])
                            {
                                Ok(_) => true,
                                Err(error) => {
                                    self.status = error.to_string();
                                    return;
                                }
                            }
                        } else {
                            false
                        };
                        let snap = session.snapshot();
                        self.selected = snap
                            .document
                            .composition()
                            .layer_order
                            .last()
                            .cloned()
                            .unwrap_or_default();
                        self.session = session;
                        self.alpha.item_layer = None;
                        self.path = path.display().to_string();
                        self.target = Some((self.path.clone(), t));
                        self.frame = 0;
                        self.playing = false;
                        self.fields_for = None;
                        self.requested = None;
                        self.shown = None;
                        self.texture = None;
                        self.edit_started = None;
                        self.status = if migrated {
                            "Project opened · connected graph-output transforms updated in memory; save to keep changes".into()
                        } else {
                            "Project opened".into()
                        };
                    }
                    Err(e) => self.status = e.to_string(),
                },
                Err(e) => self.status = e.to_string(),
            },
        }
    }
    fn file_dialog(&self) -> rfd::FileDialog {
        let path = PathBuf::from(&self.path);
        rfd::FileDialog::new()
            .add_filter("AetherFlow project", &["afp", "aetherflow", "json"])
            .set_directory(path.parent().unwrap_or(std::path::Path::new(".")))
            .set_file_name(path.file_name().unwrap_or_default().to_string_lossy())
    }
    fn choose_open(&mut self, ctx: &egui::Context) {
        self.playing = false;
        if let Some(path) = self.file_dialog().pick_file() {
            self.action(Action::Open(path), ctx);
        }
    }
    fn save(&mut self, save_as: bool) -> bool {
        self.playing = false;
        if !self.flush_fields() {
            return false;
        }
        if save_as || self.target.is_none() {
            let Some(path) = self.file_dialog().save_file() else {
                self.status = "Save cancelled".into();
                return false;
            };
            // Keep the existing path and conflict baseline until the new write succeeds.
            // Re-selecting the current path must not bypass external-change protection.
            if path != std::path::Path::new(&self.path) || self.target.is_none() {
                let snap = self.session.snapshot();
                let result = storage::SaveTarget::new(path.clone()).and_then(|mut target| {
                    let relocations = target.save_with_particle_bake_relocations(
                        &snap.document,
                        storage::Fault::None,
                    )?;
                    Ok((target, relocations))
                });
                return match result {
                    Ok((target, relocations)) => {
                        self.path = path.display().to_string();
                        self.target = Some((self.path.clone(), target));
                        self.adopt_saved_snapshot(&snap, &relocations);
                        true
                    }
                    Err(e) => {
                        self.status = e.to_string();
                        false
                    }
                };
            }
        }
        let snap = self.session.snapshot();
        match self
            .target
            .as_mut()
            .unwrap()
            .1
            .save_with_particle_bake_relocations(&snap.document, storage::Fault::None)
        {
            Ok(relocations) => {
                self.adopt_saved_snapshot(&snap, &relocations);
                true
            }
            Err(e) => {
                self.status = e.to_string();
                false
            }
        }
    }
    fn adopt_saved_snapshot(
        &mut self,
        snapshot: &aetherflow_headless::session::Snapshot,
        relocations: &[storage::ParticleBakeRelocation],
    ) {
        let before = self.session.revision();
        if self
            .session
            .saved_with_particle_bake_relocations(snapshot, relocations)
        {
            if self.session.revision() != before {
                self.render_epochs.new_scope();
                self.preview_cache.purge();
                self.cache_intent = preview::CacheIntent::Idle;
                self.playing = false;
                self.requested = None;
                self.background_requested = None;
                self.foreground_demand = None;
            }
            self.status = "Saved".into();
        } else {
            self.status = "Saved snapshot; newer project edits remain unsaved.".into();
        }
    }
    fn flush_fields(&mut self) -> bool {
        if self.inspector_field_dirty && !self.apply_fields() {
            return false;
        }
        let snap = self.session.snapshot();
        if let Some((sid, rev, frame, layer)) = self.fields_for.clone() {
            if sid == snap.session_id && rev == snap.revision {
                let next_frame = self.frame;
                let next_layer = self.selected.clone();
                self.frame = frame;
                self.selected = layer;
                if !self.apply_fields() {
                    return false;
                }
                self.frame = next_frame;
                self.selected = next_layer;
            }
        }
        true
    }
    fn auto_commit_inspector_fields(&mut self, focused: bool, dragging: bool, finished: bool) {
        if self.inspector_field_dirty && (dragging || finished || !focused) {
            self.apply_fields();
        }
    }
    fn select_layer(&mut self, id: &str) {
        self.authoring.inline_effect_focus = false;
        self.ux.inspector_project = false;
        if self.selected != id {
            self.authoring.live_layer = None;
            self.authoring.text = None;
            self.authoring.effect_selection.clear();
            self.authoring.effect_context = None;
        }
        if self.flush_fields() {
            self.selected = id.to_owned();
            self.ux.selected.clear();
            self.ux.selected.insert(id.into());
            self.fields_for = None;
            let snapshot = self.session.snapshot();
            if let Ok(bridges) =
                aetherflow_headless::workflows::timeline_bridges(&snapshot.document)
            {
                if let Some(bridge) = bridges.bridges.iter().find(|bridge| {
                    bridge.target_composition == snapshot.document.composition().id
                        && bridge.layer_id == id
                }) {
                    self.authoring
                        .nodes
                        .workflows
                        .select_bridge_owner(&bridge.workflow_id, &bridge.target_node);
                }
            }
        }
    }
    fn layer(&self) -> Option<Layer> {
        self.session
            .document()
            .composition()
            .layers
            .iter()
            .find(|l| l.id == self.selected)
            .cloned()
    }
    fn set_position(&mut self, p: [f64; 2]) {
        let Some(primary) = self.layer() else {
            return;
        };
        let current = evaluate::layer_values(&primary, self.time()).unwrap().0;
        let delta = [p[0] - current[0], p[1] - current[1]];
        let ids = self.selected_ids();
        let doc = self.session.snapshot().document;
        let commands = doc
            .composition()
            .layers
            .iter()
            .filter(|l| {
                if !ids.contains(&l.id) {
                    return false;
                }
                let mut next = parenting::link(&doc, &l.id).and_then(|p| p.parent);
                while let Some(id) = next {
                    if ids.contains(&id) {
                        return false;
                    }
                    next = parenting::link(&doc, &id).and_then(|p| p.parent);
                }
                true
            })
            .map(|l| {
                let value = evaluate::layer_values(l, self.time()).unwrap().0;
                let inv = parenting::inverse(parenting::correction(&doc, l, self.time()).unwrap())
                    .unwrap();
                let zero = parenting::point(inv, [0., 0.]);
                let moved = parenting::point(inv, delta);
                let delta = [moved[0] - zero[0], moved[1] - zero[1]];
                editor::property(
                    l,
                    "position",
                    serde_json::json!([value[0] + delta[0], value[1] + delta[1]]),
                    self.time(),
                    false,
                )
            })
            .collect();
        self.apply(commands);
    }
    fn sync_fields(&mut self) {
        // Commit drafts in their original layer/time context before navigation.
        // Invalid drafts keep that context visible so the user can correct them.
        if let Some((sid, rev, old_frame, old_layer)) = self.fields_for.clone() {
            if sid == self.session.session_id()
                && rev == self.session.revision()
                && (old_frame != self.frame || old_layer != self.selected)
            {
                let next_frame = self.frame;
                let next_layer = self.selected.clone();
                self.frame = old_frame;
                self.selected = old_layer;
                if !self.apply_fields() {
                    self.playing = false;
                    return;
                }
                self.frame = next_frame;
                self.selected = next_layer;
            }
        }
        let key = (
            self.session.session_id(),
            self.session.revision(),
            self.frame,
            self.selected.clone(),
        );
        if self.fields_for.as_ref() == Some(&key) {
            return;
        }
        if let Some(l) = self.layer() {
            let (p, o) = evaluate::layer_values(&l, self.time()).unwrap();
            self.name = l.name.clone();
            self.position = p;
            self.opacity = o;
            self.size = l.size;
            let tr = evaluate::transform(&l, self.time()).unwrap();
            self.rotation = tr.rotation;
            self.scale = tr.scale;
            self.anchor = tr.anchor;
            self.color = inspector_color_rgba8(l.color_linear);
        }
        self.fields_for = Some(key);
    }
    fn apply_fields(&mut self) -> bool {
        if let Some(l) = self.layer() {
            let t = self.time();
            let (position, opacity) = evaluate::layer_values(&l, t).unwrap();
            let mut commands = Vec::new();
            if l.name != self.name {
                commands.push(Command::Name {
                    layer: l.id.clone(),
                    value: self.name.clone(),
                });
            }
            if l.size != self.size {
                commands.push(Command::Size {
                    layer: l.id.clone(),
                    value: self.size,
                });
            }
            let original = inspector_color_rgba8(l.color_linear);
            if original != self.color {
                commands.push(Command::Color {
                    layer: l.id.clone(),
                    value: [
                        linear(self.color[0] as f64 / 255.),
                        linear(self.color[1] as f64 / 255.),
                        linear(self.color[2] as f64 / 255.),
                        self.color[3] as f64 / 255.,
                    ],
                });
            }
            if self.position != position {
                commands.push(editor::property(
                    &l,
                    "position",
                    serde_json::json!(self.position),
                    t,
                    false,
                ));
            }
            if self.opacity != opacity {
                commands.push(editor::property(
                    &l,
                    "opacity",
                    serde_json::json!(self.opacity),
                    t,
                    false,
                ));
            }
            let tr = evaluate::transform(&l, t).unwrap();
            for (property, value, original) in [
                (
                    "rotation",
                    serde_json::json!(self.rotation),
                    serde_json::json!(tr.rotation),
                ),
                (
                    "scale",
                    serde_json::json!(self.scale),
                    serde_json::json!(tr.scale),
                ),
                (
                    "anchor",
                    serde_json::json!(self.anchor),
                    serde_json::json!(tr.anchor),
                ),
            ] {
                if value != original {
                    commands.push(editor::property(&l, property, value, t, false));
                }
            }
            if commands.is_empty()
                && !self.inspector_field_dirty
                && !self.device_loss_staged_uncommitted
            {
                self.fields_for = None;
                return true;
            }
            let before = self.session.revision();
            let result = if let Some(group) = self.history_gesture {
                self.session.apply_grouped(before, &commands, Some(group))
            } else {
                self.session.apply(before, &commands)
            };
            match result {
                Ok(_) => {
                    self.inspector_field_dirty = false;
                    if self.gpu_device_lost.is_some() {
                        self.device_loss_staged_uncommitted = false;
                    }
                    if self.session.revision() != before {
                        self.playing = false;
                        self.edit_started = Some(Instant::now());
                        self.status = "Inspector changes applied · Cmd+Z to undo".into();
                    }
                    self.fields_for = None;
                }
                Err(e) => {
                    self.status = e.to_string();
                    return false;
                }
            }
        }
        true
    }
    #[cfg(test)]
    fn add(&mut self) {
        self.insert_plane_layer("solid", "New solid", [120., 90.], [0.95, 0.35, 0.12, 1.])
            .unwrap();
    }

    fn insert_plane_layer(
        &mut self,
        kind: &str,
        name: &str,
        size: [f64; 2],
        color: [f64; 4],
    ) -> aetherflow_headless::Result<()> {
        if name.is_empty() {
            return Err(aetherflow_headless::error(
                "INVALID_VALUE",
                "layer name",
                "Enter a layer name",
            ));
        }
        let snap = self.session.snapshot();
        let id = editor::unique_layer_id(&snap.document);
        let c = snap.document.composition();
        let mut l = Layer {
            solo: false,
            scale_unlinked: false,
            modifiers: vec![],
            path_style: None,
            light: None,
            extrusion: None,
            render_time: None,
            spatial_coordinates: false,
            spatial_anchor: [0.; 2],
            motion_blur: false,
            camera: None,
            matte: None,
            timing: None,
            object_transform: None,
            shape: None,
            masks: vec![],
            scene_3d: false,
            source: None,
            transform: Default::default(),
            effects: vec![],
            id: id.clone(),
            kind: kind.into(),
            name: name.into(),
            size,
            color_linear: color,
            position: [
                (c.width as f64 - size[0]) / 2.,
                (c.height as f64 - size[1]) / 2.,
            ],
            opacity: 1.,
            visible: true,
            blend: "normal".into(),
            tracks: vec![],
            expressions: Default::default(),
        };
        let before = self.session.revision();
        let mut doc = snap.document;
        editor::center_new_layer_anchor(&mut l);
        editor::feature(&mut doc, "transform-2d.v1");
        doc.composition_mut().layer_order.push(id.clone());
        doc.composition_mut().layers.push(l);
        if kind == "adjustment" {
            editor::feature(&mut doc, "adjustment-layers.v1");
        }
        doc.validate()?;
        self.replace_project(doc);
        if self.session.revision() == before {
            return Err(aetherflow_headless::error(
                "EDIT_FAILED",
                "layer",
                &self.status,
            ));
        }
        self.select_layer(&id);
        Ok(())
    }
    fn request_render(&mut self, ctx: &egui::Context) {
        let snapshot = self.session.snapshot();
        let identity = (snapshot.session_id, snapshot.revision);
        self.request_render_with_snapshot(ctx, &snapshot.document, identity);
    }

    fn current_preview_failure(&self) -> Option<&str> {
        let scope = RenderScopeKey {
            session: self.session.session_id(),
            revision: self.session.revision(),
            divisor: preview::divisor(self.ux.prefs.preview_divisor),
            display_extent: self.preview_display_extent,
            view: self.editor_view(),
        };
        self.failed_preview.as_ref().and_then(|failure| {
            (failure.scope == scope
                && failure.frame == self.frame
                && failure.generation == self.preview_cache.generation)
                .then_some(failure.message.as_str())
        })
    }

    fn retry_failed_preview(&mut self) {
        self.failed_preview = None;
        self.requested = None;
        self.foreground_demand = None;
    }

    fn sync_preview_routes(&mut self) -> bool {
        let node_graph_view = !self.alpha.item_view && self.smart_viewer_is_node();
        if self
            .timeline_route_gate
            .update_node_graph_route(node_graph_view)
        {
            self.cancel_node_canvas_pending_for_route_exit();
        }
        let explicit_timeline_intent =
            self.playing || !matches!(self.cache_intent, preview::CacheIntent::Idle);
        let entered_suppression = self.timeline_route_gate.update(
            node_graph_view,
            explicit_timeline_intent,
            &self.render_epochs,
        );
        let suppressed = self.timeline_route_gate.is_suppressed();
        if entered_suppression {
            self.requested = None;
            self.background_requested = None;
            self.foreground_demand = None;
            self.failed_preview = None;
        }
        suppressed
    }

    fn request_render_with_snapshot(
        &mut self,
        ctx: &egui::Context,
        ui_document: &Document,
        ui_identity: (u64, u64),
    ) {
        let timeline_render_suppressed = self.sync_preview_routes();
        if self.gpu_device_lost.is_some() {
            self.requested = None;
            self.background_requested = None;
            return;
        }
        // UI widgets can commit edits after the frame's initial snapshot.
        // Reuse that document only while its identity is current; otherwise
        // refresh once so the render input and cache key stay paired.
        let refreshed = ((self.session.session_id(), self.session.revision()) != ui_identity)
            .then(|| self.session.snapshot());
        let (doc, session_id, revision) = refreshed
            .as_ref()
            .map_or((ui_document, ui_identity.0, ui_identity.1), |snapshot| {
                (&snapshot.document, snapshot.session_id, snapshot.revision)
            });
        let editor = self.editor_view();
        let divisor = preview::divisor(self.ux.prefs.preview_divisor);
        let trace_route = if self.alpha.item_view {
            None
        } else if self.smart_viewer_is_node() {
            Some(playback_metrics::ViewerRoute::NodeCanvas)
        } else {
            Some(playback_metrics::ViewerRoute::Timeline)
        };
        self.playback_metrics.end_if_route_changed(trace_route);
        if trace_route == Some(playback_metrics::ViewerRoute::Timeline) {
            let spec = self.timeline_playback_trace_spec(doc, session_id, revision, divisor);
            self.playback_metrics.sync(spec);
        }
        let composition_extent = [doc.composition().width, doc.composition().height];
        let frame_extent = [
            composition_extent[0].div_ceil(divisor.max(1)),
            composition_extent[1].div_ceil(divisor.max(1)),
        ];
        let viewer_points = self.ux.viewer_rect.map_or(
            [composition_extent[0] as f32, composition_extent[1] as f32],
            |rect| [rect.width(), rect.height()],
        );
        let display_extent = preview::display_extent(
            frame_extent,
            composition_extent,
            viewer_points,
            self.zoom,
            ctx.pixels_per_point(),
            divisor,
        );
        let previous_display_extent = self.preview_display_extent;
        self.preview_display_extent = display_extent;
        if previous_display_extent != [0, 0] && previous_display_extent != display_extent {
            self.preview_cache.clear_frames();
            self.shown = None;
            self.native_preview_key = None;
        }
        if self.preview_divisor != divisor {
            self.preview_divisor = divisor;
            self.preview_cache.purge();
            self.requested = None;
            self.detail = Default::default();
        }
        if self.preview_editor != editor {
            if self.preview_editor.is_some() && editor.is_some() {
                self.preview_cache.clear_frames();
            } else {
                self.preview_cache.purge();
            }
            self.preview_editor = editor.clone();
            self.requested = None;
        }
        let resident_frame_key = ResidentPreviewFrameKey {
            session: session_id,
            revision,
            frame: self.frame,
            divisor,
            view: editor.clone(),
        };
        if self
            .resident_preview_frame
            .as_ref()
            .is_some_and(|resident| resident.key != resident_frame_key)
        {
            self.resident_preview_frame = None;
        }
        let scope = RenderScopeKey {
            session: session_id,
            revision,
            divisor,
            display_extent,
            view: editor.clone(),
        };
        if self.failed_preview.as_ref().is_some_and(|failure| {
            failure.scope != scope
                || failure.frame != self.frame
                || failure.generation != self.preview_cache.generation
        }) {
            self.failed_preview = None;
        }
        if self.render_scope.as_ref() != Some(&scope) {
            self.render_epochs.new_scope();
            self.render_scope = Some(scope.clone());
            self.requested = None;
            self.background_requested = None;
            self.foreground_demand = None;
        }
        let key = (session_id, revision, self.frame);
        self.preview_cache
            .set_budget(self.ux.prefs.preview_cache_mib);
        let previous_scope = self.preview_cache.scope;
        if previous_scope.is_some_and(|scope| scope != (key.0, key.1))
            && !matches!(self.cache_intent, preview::CacheIntent::Idle)
        {
            self.cache_intent = preview::CacheIntent::Idle;
            self.playing = false;
            self.status = "Preview stopped because the project changed".into();
        }
        if previous_scope != Some((session_id, revision)) {
            let current = self.session.shared_document();
            if previous_scope.is_some_and(|(session, _)| session == session_id)
                && self
                    .preview_cache_document
                    .as_ref()
                    .is_some_and(|before| timeline_layout::same_preview_content(before, &current))
            {
                // In-flight requests still use revision/epoch checks. Completed frames
                // retain their original display size and quality.
                self.preview_cache.scope = Some((session_id, revision));
                self.preview_cache.warming = true;
            } else {
                self.preview_cache.reset_scope((session_id, revision));
            }
            self.preview_cache_document = Some(current);
        }
        while let Ok(r) = self.rx.try_recv() {
            // Cache completed renders from the current project. Never display a
            // cache-warming frame over the playhead's valid frame; doing so makes
            // cached playback visibly stutter while background frames finish.
            if !self.render_epochs.is_scope_current(r.ticket)
                || r.generation != self.preview_cache.generation
                || r.divisor != divisor
                || (r.session, r.revision) != (key.0, key.1)
            {
                self.stale_count += 1;
                continue;
            }
            if r.view == editor {
                let request_key = (r.session, r.revision, r.frame);
                match r.priority {
                    RenderPriority::Foreground if self.requested == Some(request_key) => {
                        self.requested = None;
                    }
                    RenderPriority::Background
                        if self.background_requested == Some(request_key) =>
                    {
                        self.background_requested = None;
                    }
                    _ => {}
                }
            }
            match r.result {
                #[cfg(test)]
                RenderOutcome::Ready(image, backend) => {
                    let texture = ctx.load_texture(
                        format!("preview-{}", r.frame),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    if r.view == editor && editor.is_none() {
                        self.preview_cache.insert(r.frame, texture.clone());
                        if matches!(
                            self.cache_intent,
                            preview::CacheIntent::SpaceFillAndPlay { .. }
                                | preview::CacheIntent::RamFillAndPlay { .. }
                        ) {
                            self.cache_cursor = r.frame.saturating_add(1);
                        }
                    }
                    if !timeline_render_suppressed
                        && preview_matches((r.session, r.revision, r.frame), key)
                    {
                        self.native_preview_key = None;
                        self.texture = Some(texture);
                        self.preview_composition = Some(doc.composition().id.clone());
                        self.shown_editor = r.view;
                        self.shown = Some((r.session, r.revision, r.frame));
                        self.backend = backend;
                        self.playback_metrics.select_texture(
                            r.frame,
                            Some(r.frame),
                            playback_metrics::TextureSource::TimelineFreshGpu,
                            Instant::now(),
                        );
                    }
                    if !timeline_render_suppressed {
                        self.latencies.push(
                            self.edit_started
                                .take()
                                .unwrap_or(r.started)
                                .elapsed()
                                .as_secs_f64()
                                * 1000.,
                        );
                        if self.latencies.len() > 1000 {
                            self.latencies.remove(0);
                        }
                    }
                }
                RenderOutcome::ReadyGpu(output, backend, source_frame) => {
                    let result_key = (r.session, r.revision, r.frame);
                    if r.view == editor
                        && r.priority == RenderPriority::Foreground
                        && !timeline_render_suppressed
                    {
                        self.resident_preview_frame = Some(ResidentPreviewFrame {
                            key: ResidentPreviewFrameKey {
                                session: r.session,
                                revision: r.revision,
                                frame: r.frame,
                                divisor: r.divisor,
                                view: r.view.clone(),
                            },
                            frame: source_frame,
                        });
                    }
                    if r.view == editor && editor.is_none() {
                        self.preview_cache.insert_gpu(r.frame, output.clone());
                        if matches!(
                            self.cache_intent,
                            preview::CacheIntent::SpaceFillAndPlay { .. }
                                | preview::CacheIntent::RamFillAndPlay { .. }
                        ) {
                            self.cache_cursor = r.frame.saturating_add(1);
                        }
                    }
                    if !timeline_render_suppressed && preview_matches(result_key, key) {
                        match self.present_gpu_preview(output) {
                            Ok(_) => {
                                self.texture = None;
                                self.native_preview_key = Some(result_key);
                                self.preview_composition = Some(doc.composition().id.clone());
                                self.shown_editor = r.view;
                                self.shown = Some(result_key);
                                self.backend = backend;
                                self.playback_metrics.select_texture(
                                    r.frame,
                                    Some(r.frame),
                                    playback_metrics::TextureSource::TimelineFreshGpu,
                                    Instant::now(),
                                );
                            }
                            Err(error) => self.status = error,
                        }
                    }
                    if !timeline_render_suppressed {
                        self.latencies.push(
                            self.edit_started
                                .take()
                                .unwrap_or(r.started)
                                .elapsed()
                                .as_secs_f64()
                                * 1000.,
                        );
                        if self.latencies.len() > 1000 {
                            self.latencies.remove(0);
                        }
                    }
                }
                RenderOutcome::Failed(e) => {
                    if trace_route == Some(playback_metrics::ViewerRoute::Timeline) {
                        self.playback_metrics.record_error(
                            playback_metrics::trace_error_code(&e, "render_error"),
                            &e,
                            Instant::now(),
                        );
                    }
                    let result_scope = RenderScopeKey {
                        session: r.session,
                        revision: r.revision,
                        divisor: r.divisor,
                        display_extent: self.preview_display_extent,
                        view: r.view.clone(),
                    };
                    if !timeline_render_suppressed
                        && self.render_epochs.is_work_current(r.ticket)
                        && result_scope == scope
                        && r.frame == self.frame
                    {
                        self.failed_preview = Some(FailedPreview {
                            scope: result_scope,
                            frame: r.frame,
                            generation: r.generation,
                            message: e.clone(),
                        });
                        self.shown = None;
                        self.shown_editor = None;
                        self.preview_composition = None;
                        self.native_preview_key = None;
                        let old_preview = self.native_preview.take();
                        self.release_native_preview(old_preview);
                        self.texture = None;
                        self.status = e;
                        self.preview_cache.warming = false;
                        self.cache_intent = preview::CacheIntent::Idle;
                        self.playing = false;
                    }
                }
                RenderOutcome::Superseded => {
                    self.stale_count += 1;
                }
            }
        }
        self.finish_preview_cache_fill(Instant::now());
        if !timeline_render_suppressed {
            if let Some(texture) = self.preview_cache.get(self.frame) {
                self.texture = Some(texture);
                self.native_preview_key = None;
                self.preview_composition = Some(doc.composition().id.clone());
                self.shown_editor = editor.clone();
                self.shown = Some(key);
                self.playback_metrics.select_texture(
                    self.frame,
                    None,
                    playback_metrics::TextureSource::TimelineCacheCpu,
                    Instant::now(),
                );
            } else if let Some(output) = self.preview_cache.get_gpu(self.frame) {
                match self.present_gpu_preview(output) {
                    Ok(_) => {
                        self.texture = None;
                        self.native_preview_key = Some(key);
                        self.preview_composition = Some(doc.composition().id.clone());
                        self.shown_editor = editor.clone();
                        self.shown = Some(key);
                        self.playback_metrics.select_texture(
                            self.frame,
                            None,
                            playback_metrics::TextureSource::TimelineCacheGpu,
                            Instant::now(),
                        );
                    }
                    Err(error) => {
                        self.playback_metrics.record_error(
                            "texture_selection_error",
                            &error,
                            Instant::now(),
                        );
                        self.status = error;
                    }
                }
            }
        }
        if !timeline_render_suppressed
            && !self.preview_cache.contains(self.frame)
            && self.foreground_demand != Some(key)
        {
            self.render_epochs.new_foreground_demand();
            self.foreground_demand = Some(key);
            // Any queued warm frame from the prior urgent demand is obsolete;
            // its completed output may still be retained if it reached the UI.
            self.background_requested = None;
            self.requested = None;
        }
        let mut target = if !timeline_render_suppressed && !self.preview_cache.contains(self.frame)
        {
            Some(self.frame)
        } else {
            None
        };
        if self.current_preview_failure().is_some() {
            target = None;
        }
        let may_warm = preview::background_warming_allowed(
            self.timeline_scrub,
            self.playing,
            self.last_timeline_scrub,
            Instant::now(),
        );
        let explicit_fill = matches!(
            self.cache_intent,
            preview::CacheIntent::SpaceFillAndPlay { .. }
                | preview::CacheIntent::RamFillAndPlay { .. }
        );
        if target.is_none() {
            match self.cache_intent {
                preview::CacheIntent::SpaceFillAndPlay { first, last } => {
                    target = self
                        .preview_cache
                        .first_missing(first, last, self.cache_cursor);
                }
                preview::CacheIntent::RamFillAndPlay { first, last } => {
                    target = self
                        .preview_cache
                        .first_missing(first, last, self.cache_cursor);
                }
                _ => {}
            }
        }
        if !timeline_render_suppressed
            && target.is_none()
            && editor.is_none()
            && may_warm
            && (self.preview_cache.warming || self.playing)
        {
            let bytes =
                preview::frame_bytes(display_extent[0], display_extent[1], 1).unwrap_or(usize::MAX);
            let room = self.preview_cache.bytes.saturating_add(bytes) <= self.preview_cache.budget
                && self.preview_cache.frame_count() < preview::MAX_FRAMES;
            if room {
                let (first, last) = timeline_layout::work_area(doc);
                target = self.preview_cache.first_missing(first, last, self.frame);
            }
            if target.is_none() {
                self.preview_cache.warming = false;
            }
        }
        if explicit_fill && target.is_some() {
            let bytes =
                preview::frame_bytes(display_extent[0], display_extent[1], 1).unwrap_or(usize::MAX);
            let has_room = self.preview_cache.bytes.saturating_add(bytes)
                <= self.preview_cache.budget
                && self.preview_cache.frame_count() < preview::MAX_FRAMES;
            if !has_room {
                let range = match self.cache_intent {
                    preview::CacheIntent::SpaceFillAndPlay { first, last }
                    | preview::CacheIntent::RamFillAndPlay { first, last } => Some((first, last)),
                    _ => None,
                };
                if let Some((first, last)) = range {
                    let span = self.preview_cache.contiguous_span(first, last, self.frame);
                    if let Some((cached_first, cached_last)) = span {
                        self.cache_intent = preview::CacheIntent::RamPlayCached {
                            first: cached_first,
                            last: cached_last,
                        };
                        self.frame = self.frame.clamp(cached_first, cached_last);
                        self.play_frame = self.frame;
                        self.play_start = Instant::now();
                        self.status = format!(
                            "Cache limit reached; playing cached range {cached_first}–{cached_last}"
                        );
                    } else {
                        self.cache_intent = preview::CacheIntent::Idle;
                        self.playing = false;
                        self.status =
                            "Cache limit reached before a playable RAM range was ready".into();
                    }
                    self.preview_cache.warming = false;
                    target = None;
                }
            }
        }
        if let Some(frame) = target {
            let view_doc = match self.preview_camera_document(doc) {
                Ok(doc) => doc,
                Err(e) => {
                    self.status = e.to_string();
                    return;
                }
            };
            let wanted = (key.0, key.1, frame);
            let priority = if frame == self.frame && !self.preview_cache.contains(self.frame) {
                RenderPriority::Foreground
            } else {
                RenderPriority::Background
            };
            let already_requested = match priority {
                RenderPriority::Foreground => self.requested == Some(wanted),
                RenderPriority::Background => self.background_requested == Some(wanted),
            };
            if !already_requested {
                let request = RenderRequest {
                    divisor,
                    display_extent,
                    resident_frame: self
                        .resident_preview_frame
                        .as_ref()
                        .filter(|resident| {
                            frame == self.frame && resident.key == resident_frame_key
                        })
                        .map(|resident| resident.frame.clone()),
                    view: editor.clone(),
                    priority,
                    ticket: self.render_epochs.ticket(),
                    generation: self.preview_cache.generation,
                    doc: view_doc,
                    revision,
                    frame,
                    session: session_id,
                    started: Instant::now(),
                };
                if self.tx.try_send(request) {
                    match priority {
                        RenderPriority::Foreground => self.requested = Some(wanted),
                        RenderPriority::Background => self.background_requested = Some(wanted),
                    }
                }
            }
        }
        if trace_route == Some(playback_metrics::ViewerRoute::Timeline) {
            let displayed_frame = self
                .shown
                .filter(|(session, revision, _)| (*session, *revision) == (key.0, key.1))
                .map(|(_, _, frame)| frame);
            let requested_frame = self
                .requested
                .or(self.background_requested)
                .filter(|(session, revision, _)| (*session, *revision) == (key.0, key.1))
                .map(|(_, _, frame)| frame);
            self.playback_metrics.observe(
                displayed_frame,
                requested_frame,
                self.preview_cache.frame_count(),
                Instant::now(),
            );
        }
        if !timeline_render_suppressed
            && (self.shown != Some(key)
                || self.shown_editor != editor
                || (editor.is_none() && self.preview_cache.warming))
            && self.requested.is_none()
            && self.current_preview_failure().is_none()
        {
            // The worker requests an immediate repaint when it finishes. Avoid
            // polling at 125 Hz (and cloning the document each poll) while a
            // slow frame is rendering; keep a modest retry only if no worker
            // request is outstanding.
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}
impl eframe::App for Studio {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.gpu_device_lost.is_none() {
            if let Ok(context) = aetherflow_headless::gpu_context::shared() {
                if let Some(reason) = context.device_lost_reason() {
                    self.enter_gpu_device_loss(reason);
                    ctx.request_repaint();
                }
            }
        }
        if self.gpu_device_lost.is_some() {
            while let Ok(result) = self.rx.try_recv() {
                drop(result);
            }
            let snapshot = self.session.snapshot();
            let identity = (snapshot.session_id, snapshot.revision);
            if self.ux.prefs.automatic_recovery
                && self.session.dirty()
                && self.recovery.device_loss_target != Some(identity)
                && self.recovery.device_loss_acknowledged != Some(identity)
            {
                self.recovery
                    .request_device_loss_checkpoint(&snapshot, true, true);
            }
        }
        self.poll_recovery(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(reason) = self.gpu_device_lost.clone() {
            ui.group(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong("GPU device unavailable");
                    ui.label(reason);
                    if self.recovery.device_loss_target.is_some()
                        && self.recovery.device_loss_attempted.is_some()
                        && ui.button("Retry recovery checkpoint").clicked()
                    {
                        self.recovery.retry_device_loss_checkpoint();
                    }
                    if ui.button("Save Project…").clicked() {
                        self.save(false);
                    }
                });
                let snapshot = self.session.snapshot();
                if let Some(message) = self.recovery.device_loss_notice(
                    (snapshot.session_id, snapshot.revision),
                    self.session.dirty(),
                    self.ux.prefs.automatic_recovery,
                ) {
                    ui.label(message);
                }
                if self.device_loss_staged_uncommitted {
                    ui.label("An Inspector value could not be committed. The checkpoint protects the last committed document; correct or commit the staged value in the editor.");
                }
                ui.small("Preview and GPU processing are paused. The editor remains available; no renderer replacement has been attempted.");
            });
        }
        self.history_user_phase = false;
        #[cfg(target_os = "macos")]
        if let Some(menus) = &self.menus {
            let events = menus.drain();
            for id in events {
                self.dispatch(&id, &ctx);
            }
        }
        let dropped: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty()
            && !self.dialog_open()
            && self.ux.imported_drop_frame != Some(ctx.cumulative_frame_nr())
        {
            self.ux.imported_drop_frame = Some(ctx.cumulative_frame_nr());
            if dropped.len() == 1
                && dropped[0].extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("aetherflow") || e.eq_ignore_ascii_case("afp")
                })
            {
                self.action(Action::Open(dropped[0].clone()), &ctx);
            } else {
                self.import_paths(dropped);
            }
        }
        #[cfg(target_os = "macos")]
        if self.pending.is_none() && !self.dialog_open() {
            if let Some(result) = open_documents::next() {
                match result {
                    Ok(path) => {
                        self.action(Action::Open(path), &ctx);
                        // Explicit local test opt-in; never enabled by projects or preferences.
                        if let Some(receipt) = std::env::var_os("AFS_TEST_OPEN_RECEIPT") {
                            let state = serde_json::json!({"status":self.status,"pending":self.pending.is_some(),"path":self.path,"project":self.session.snapshot().document.composition().name});
                            let _ = std::fs::write(receipt, state.to_string());
                        }
                    }
                    Err(message) => self.status = message,
                }
            }
        }
        self.poll_generation(&ctx);
        self.poll_export(&ctx);
        self.run_queue(&ctx);
        self.poll_tracking(&ctx);
        self.poll_roto(&ctx);
        self.poll_artwork(&ctx);
        self.poll_script(&ctx);
        #[cfg(target_os = "macos")]
        self.poll_storyboard(&ctx);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            self.history_gesture = Some(ctx.cumulative_frame_nr());
        } else if !ctx.input(|i| i.pointer.primary_down() || i.pointer.primary_released()) {
            self.history_gesture = None;
        }
        self.history_user_phase = true;
        self.shot_window(&ctx);
        if self.dialog_open() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.status = "Finish or cancel the open dialog before closing.".into();
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.alpha.queue_running = false;
            if !self.alpha.queue.is_empty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.show_render_queue();
                self.status = "Save or clear pending render jobs before closing.".into();
                return;
            }
        }
        if let Some(job) = self
            .export_job
            .as_ref()
            .filter(|_| ctx.input(|i| i.viewport().close_requested()))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            job.cancel.store(true, Ordering::Release);
            self.status = "Cancelling export. Close again after it finishes.".into();
            return;
        }
        for event in ctx.input(|i| i.events.clone()) {
            if let egui::Event::Screenshot { image, .. } = event {
                let path = PathBuf::from(&self.path).with_extension("framebuffer.png");
                let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                    let file = std::fs::File::create(&path)?;
                    let mut encoder =
                        png::Encoder::new(file, image.size[0] as u32, image.size[1] as u32);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
                    let mut writer = encoder.write_header()?;
                    let bytes: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    writer.write_image_data(&bytes)?;
                    Ok(())
                })();
                self.status = match result {
                    Ok(()) => format!("Diagnostics and viewer capture saved: {}", path.display()),
                    Err(e) => e.to_string(),
                };
            }
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && !self.flush_fields()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.session.dirty()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Action::Close);
        }
        let ui_identity = (self.session.session_id(), self.session.revision());
        let d = self.session.shared_document();
        let c = d.composition();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "{}{} — AetherFlow Studio",
            c.name,
            if self.session.dirty() { " •" } else { "" }
        )));
        let frames = editor::timeline_frames(&d).unwrap();
        self.frame = self.frame.clamp(0, frames - 1);
        if self.playing {
            let (first, last) = match self.cache_intent {
                preview::CacheIntent::RamPlayCached { first, last } => (first, last),
                _ => timeline_layout::work_area(&d),
            };
            let desired = first
                + (self.play_frame.clamp(first, last) - first
                    + (self.play_start.elapsed().as_secs_f64() * c.fps.seconds()) as i64)
                    .rem_euclid(last - first + 1);
            let ram_fill = matches!(
                self.cache_intent,
                preview::CacheIntent::SpaceFillAndPlay { .. }
                    | preview::CacheIntent::RamFillAndPlay { .. }
            );
            let cache_active = preview::playback_cache_active(
                self.alpha.item_view,
                ram_fill,
                self.preview_cache.frame_count(),
            );
            let (frame, reset_clock) = if cache_active && ram_fill {
                preview::ram_preview_step(self.frame, desired, self.preview_cache.contains(desired))
            } else if cache_active {
                preview::playback_cache_step(
                    self.frame,
                    desired,
                    self.preview_cache.contains(self.frame),
                    self.preview_cache.contains(desired),
                )
            } else {
                (desired, false)
            };
            self.frame = frame;
            if reset_clock {
                self.play_frame = frame;
                self.play_start = Instant::now();
            }
            let fps = c.fps.seconds().max(1.);
            let elapsed_frames = self.play_start.elapsed().as_secs_f64() * fps;
            let until_next = (elapsed_frames.floor() + 1. - elapsed_frames) / fps;
            ctx.request_repaint_after(Duration::from_secs_f64(until_next.clamp(0.001, 0.1)));
        }
        if !self.dialog_open() && !self.native_menus() {
            let mods = ctx.input(|i| i.modifiers);
            if mods.command && ctx.input(|i| i.key_pressed(egui::Key::S)) {
                self.save(mods.shift);
            }
            if mods.command && ctx.input(|i| i.key_pressed(egui::Key::O)) {
                self.choose_open(&ctx);
            }
        }
        self.app_shortcuts(&ctx);
        self.route_item_playback_space(&ctx);
        if !ctx.egui_wants_keyboard_input() && !self.dialog_open() {
            let source_focus = matches!(self.ux.hover_panel.as_str(), "Tracking" | "Chroma Key")
                || self.smart_viewer_canvas_focused()
                || self.roto_viewer_focused();
            self.timeline_playback_shortcut(&ctx);
            let mods = ctx.input(|i| i.modifiers);
            if !self.native_menus() && mods.command && ctx.input(|i| i.key_pressed(egui::Key::Z)) {
                self.history(mods.shift);
            }
            if !source_focus
                && !self.native_menus()
                && mods.command
                && ctx.input(|i| i.key_pressed(egui::Key::D))
            {
                self.duplicate();
            }
        }
        self.auxiliary_windows(&ctx);
        self.application_windows(&ctx);
        self.effect_picker_ui(&ctx);
        #[cfg(target_os = "macos")]
        if let Some(menus) = &self.menus {
            menus.update(menus::State {
                blocked: self.dialog_open(),
                text: ctx.egui_wants_keyboard_input(),
                workflow_key_cut: !self.dialog_open()
                    && !ctx.egui_wants_keyboard_input()
                    && self.workflow_effect_key_cut_enabled(ui_identity.0, ui_identity.1),
                workflow_key_lane_focused: !self.dialog_open()
                    && !ctx.egui_wants_keyboard_input()
                    && self
                        .workflow_effect_key_duplicate_state(ui_identity.0, ui_identity.1)
                        .0,
                workflow_key_duplicate: !self.dialog_open()
                    && !ctx.egui_wants_keyboard_input()
                    && self
                        .workflow_effect_key_duplicate_state(ui_identity.0, ui_identity.1)
                        .1,
                workflow_node_editor_focused: !self.dialog_open()
                    && !ctx.egui_wants_keyboard_input()
                    && self.ux.hover_panel == "Node Editor",
                undo: self.session.can_undo(),
                redo: self.session.can_redo(),
                layers: c.layers.len(),
                inspector: self.show_inspector,
                show_layers: self.show_layers,
                panels: self.panel_visibility(),
            });
        }
        if !self.native_menus() {
            egui::Panel::top("document_header").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.menu_button("Layer", |ui| {
                        for (id, label) in [
                            ("new_cube", "New 3D Cube"),
                            ("new_sphere", "New 3D Sphere"),
                            ("new_cylinder", "New 3D Cylinder"),
                        ] {
                            if ui.button(label).clicked() {
                                ui.close();
                                self.dispatch(id, &ctx);
                            }
                        }
                        ui.menu_button("Transform", |ui| {
                            for (id, label) in [
                                ("fit_layer_comp", "Fit to Comp"),
                                ("fit_layer_width", "Fit to Comp Width"),
                                ("fit_layer_height", "Fit to Comp Height"),
                            ] {
                                if ui.button(label).clicked() {
                                    ui.close();
                                    self.dispatch(id, &ctx);
                                }
                            }
                        });
                        if ui.button("New Null").clicked() {
                            ui.close();
                            self.dispatch("new_null", &ctx);
                        }
                    });
                    ui.menu_button("File", |ui| {
                        for (id, label) in [
                            ("new", "New"),
                            ("new_folder", "New Folder"),
                            ("new_item", "New Solid Source"),
                            ("import", "Import Assets…"),
                            ("open", "Open Project…"),
                            ("recover", "Recover Project…"),
                            ("crash_reports", "Crash Reports…"),
                            ("scripts", "Scripts…"),
                            ("captions", "Captions…"),
                            ("runtime_manager", "Runtime Manager…"),
                            ("open_render_project", "Open Project from Render…"),
                            ("preferences", "AetherFlow Preferences…"),
                            ("save", "Save"),
                            ("save_as", "Save As…"),
                            ("png", "Export current frame…"),
                            ("rhythms", "Color rhythms example"),
                        ] {
                            if ui.button(label).clicked() {
                                ui.close();
                                self.dispatch(id, &ctx);
                            }
                        }
                    });
                    ui.menu_button("Composition", |ui| {
                        for (id, label) in [
                            ("new_comp", "New Composition"),
                            ("settings", "Composition Settings…"),
                            ("add_instance", "Add Selected Project Item"),
                            ("make_source", "Make Selected Layer a Project Item"),
                        ] {
                            if ui.button(label).clicked() {
                                ui.close();
                                self.dispatch(id, &ctx);
                            }
                        }
                    });
                    ui.menu_button("Window", |ui| {
                        for (id, label) in [
                            ("plugin_manager", "Plugin Manager…"),
                            ("runtime_manager", "Runtime Manager…"),
                        ] {
                            if ui.button(label).clicked() {
                                ui.close();
                                self.dispatch(id, &ctx);
                            }
                        }
                    });
                    ui.menu_button("Help", |ui| {
                        if ui.button("AetherFlow Quick Guide").clicked() {
                            ui.close();
                            self.show_help = true;
                        }
                    });
                });
            });
        }
        self.toolbar(ui, &ctx);
        egui::Panel::bottom("status").show(ui, |ui| {
            if let Some(job) = &self.export_job {
                let done = job.completed.load(Ordering::Acquire);
                ui.horizontal(|ui| {
                    ui.add(egui::ProgressBar::new(done as f32 / job.total as f32).text(
                        if job.encoding_movie.load(Ordering::Acquire) {
                            "Encoding MP4 preview…".into()
                        } else {
                            format!("Exporting {done} / {} frames", job.total)
                        },
                    ));
                    if ui.button("Cancel export").clicked() {
                        job.cancel.store(true, Ordering::Release);
                    }
                });
            }
            ui.horizontal(|ui| {
                // Reserve the reveal action before placing potentially long status text.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    #[cfg(target_os = "macos")]
                    if let Some(path) = &self.last_export {
                        if ui.button("Show export folder").clicked() {
                            if let Err(e) = std::process::Command::new("/usr/bin/open")
                                .arg(path)
                                .spawn()
                            {
                                self.status = e.to_string();
                            }
                        }
                    }
                    ui.allocate_ui_with_layout(
                        ui.available_size(),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(egui::Label::new(&self.status).truncate())
                                .on_hover_text(&self.status);
                        },
                    );
                });
            });
        });
        self.sync_fields();
        self.request_render_with_snapshot(&ctx, &d, ui_identity);
        self.docked_workspace(ui, &ctx, &d, frames);
        self.item_editor_ui(&ctx);
        self.sync_audio();
        self.settings_ui(&ctx);
        self.solid_dialog(&ctx);
        self.key_editor_ui(&ctx);

        self.alpha_windows(&ctx);
        self.workspace_presets_ui(&ctx);
        self.scripts_ui(&ctx);
        #[cfg(target_os = "macos")]
        self.storyboard_ui(&ctx);
        self.captions_ui(&ctx);
        self.runtime_manager_window(&ctx);
        if let Some(a) = self.pending.clone() {
            egui::Modal::new(egui::Id::new("Unsaved changes")).show(&ctx, |ui| {
                ui.heading("Unsaved changes");
                ui.label("Save this composition before continuing?");
                ui.horizontal(|ui| {
                    if ui.button("Save and continue").clicked() && self.save(false) {
                        self.pending = None;
                        self.perform(a.clone(), &ctx);
                    }
                    if ui.button("Discard changes").clicked() {
                        self.pending = None;
                        self.perform(a.clone(), &ctx);
                    }
                    if ui.button("Cancel").clicked() {
                        self.pending = None;
                    }
                });
            });
        }
        self.crash_report_notice(&ctx);
        self.splash_ui(&ctx);
        let (packaged_version, skipped_version) =
            self.update_check.as_mut().map_or((None, None), |state| {
                (
                    state.take_packaged_version(),
                    release_updates::notice(&ctx, state),
                )
            });
        if let Some(version) = packaged_version {
            self.app_version = version;
        }
        if release_updates::persist_skip_choice(&mut self.ux.prefs, skipped_version) {
            self.save_preferences();
        }
        self.color_adjustments
            .cancel_idle_handles(ctx.input(|input| input.pointer.primary_down()));
    }
}

#[cfg(target_os = "macos")]
fn install_macos_application_icon() {
    // AppKit can retain a generic icon for a process launched directly from a
    // bundle during development. Set the icon on the live NSApplication as
    // well as declaring it in Info.plist so the Dock always uses the branded
    // AetherFlow artwork.
    let Ok(executable) = std::env::current_exe() else {
        return;
    };
    let Some(contents) = executable.parent().and_then(|p| p.parent()) else {
        return;
    };
    let path = contents.join("Resources/AetherFlowIcon.png");
    if !path.exists() {
        return;
    }
    use objc2::{
        msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject},
    };
    use objc2_foundation::NSString;
    let path = NSString::from_str(&path.to_string_lossy());
    unsafe {
        let Some(app_class) = AnyClass::get(c"NSApplication") else {
            return;
        };
        let app: Retained<AnyObject> = msg_send![app_class, sharedApplication];
        let Some(image_class) = AnyClass::get(c"NSImage") else {
            return;
        };
        let image: *mut AnyObject = msg_send![image_class, alloc];
        if image.is_null() {
            return;
        }
        let image: *mut AnyObject = msg_send![image, initWithContentsOfFile: &*path];
        if image.is_null() {
            return;
        }
        let _: () = msg_send![&*app, setApplicationIconImage: image];
    }
}

#[cfg(test)]
static EXTERNAL_EFFECT_CONFIGURATION_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
struct ExampleGpuEffectsTestGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    previous_directory: Option<std::path::PathBuf>,
    previous_enabled: std::collections::BTreeSet<String>,
    empty_directory: std::path::PathBuf,
    package_directory: std::path::PathBuf,
}

#[cfg(test)]
impl Drop for ExampleGpuEffectsTestGuard {
    fn drop(&mut self) {
        let directory = self
            .previous_directory
            .as_deref()
            .unwrap_or(&self.empty_directory);
        aetherflow_headless::plugin_api::configure_external_effects(
            directory,
            self.previous_enabled.clone(),
        )
        .expect("restore the Studio test's prior external effect registry");
        let _ = std::fs::remove_dir_all(&self.package_directory);
        if self.previous_directory.is_none() {
            let _ = std::fs::remove_dir(&self.empty_directory);
        }
    }
}

#[cfg(test)]
fn enable_example_gpu_effects_for_tests() -> ExampleGpuEffectsTestGuard {
    let lock = EXTERNAL_EFFECT_CONFIGURATION_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let previous = aetherflow_headless::plugin_api::external_effect_plugins();
    let previous_directory = previous
        .first()
        .and_then(|(plugin, _)| plugin.manifest_path.parent()?.parent())
        .map(std::path::Path::to_path_buf);
    assert!(
        previous.iter().all(|(plugin, _)| {
            plugin
                .manifest_path
                .parent()
                .and_then(std::path::Path::parent)
                == previous_directory.as_deref()
        }),
        "Studio test registry entries must share one package root"
    );
    let previous_enabled = previous
        .iter()
        .filter(|(_, enabled)| *enabled)
        .map(|(plugin, _)| plugin.manifest.id.clone())
        .collect();

    static NEXT_DIRECTORY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let test_directory = |kind: &str| {
        std::env::temp_dir().join(format!(
            "aetherflow-studio-{kind}-effects-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ))
    };
    let empty_directory = test_directory("empty");
    let package_directory = test_directory("gpu");
    if previous_directory.is_none() {
        std::fs::create_dir(&empty_directory)
            .expect("create isolated empty effect registry for Studio test restore");
    }

    let source_directory =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
    let wanted = [
        "studio.aetherflow.exposure",
        "studio.aetherflow.invert",
        "studio.aetherflow.grayscale",
        "studio.aetherflow.contrast",
        "studio.aetherflow.saturation",
        "studio.aetherflow.hue",
        "studio.aetherflow.tint",
        "studio.aetherflow.curves",
        "com.aetherflow.builtin.gradient",
        "com.aetherflow.builtin.directional-blur",
        "com.aetherflow.builtin.drop-shadow",
    ]
    .into_iter()
    .collect::<std::collections::BTreeSet<_>>();
    std::fs::create_dir(&package_directory)
        .expect("create isolated GPU package directory for Studio tests");
    for line in include_str!("../../native/gpu/effects.tsv").lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields = line.split('|').collect::<Vec<_>>();
        assert_eq!(fields.len(), 3, "invalid embedded GPU package enrollment");
        let (id, folder) = (fields[0], fields[1]);
        if !wanted.contains(id) {
            continue;
        }
        let source = source_directory.join(folder);
        let discovered =
            aetherflow_headless::plugin_api::EffectPluginRegistry::load_overlay_packages(
                std::slice::from_ref(&source),
            )
            .expect("inspect enrolled source GPU package");
        let mut discovered = discovered.iter();
        let plugin = discovered.next().expect("enrolled package {id} is present");
        assert!(
            discovered.next().is_none(),
            "package root contains one package"
        );
        assert_eq!(plugin.manifest.id, id, "enrolled package ID is exact");
        assert!(
            plugin.manifest.gpu.is_some(),
            "enrolled package has GPU shader"
        );
        let destination = package_directory.join(folder);
        copy_studio_test_package(&source, &destination)
            .expect("copy exact enrolled source GPU package fixture");
    }
    let registry =
        aetherflow_headless::plugin_api::EffectPluginRegistry::load_directory(&package_directory)
            .expect("load isolated source-backed GPU effect packages for Studio tests");
    let registered = registry
        .iter()
        .map(|plugin| plugin.manifest.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        registered, wanted,
        "all exact enrolled test packages are present"
    );
    let enabled = registry
        .iter()
        .filter(|plugin| plugin.manifest.gpu.is_some())
        .map(|plugin| plugin.manifest.id.clone())
        .collect::<std::collections::BTreeSet<_>>();
    assert!(!enabled.is_empty(), "Studio tests need source GPU packages");
    aetherflow_headless::plugin_api::configure_external_effects(&package_directory, enabled)
        .expect("configure isolated source-backed GPU packages for Studio tests");

    ExampleGpuEffectsTestGuard {
        _lock: lock,
        previous_directory,
        previous_enabled,
        empty_directory,
        package_directory,
    }
}

/// Serialize an explicit CPU-render oracle with tests that install GPU packages.
#[cfg(test)]
fn isolate_external_effects_for_cpu_reference_tests() -> ExampleGpuEffectsTestGuard {
    let lock = EXTERNAL_EFFECT_CONFIGURATION_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let previous = aetherflow_headless::plugin_api::external_effect_plugins();
    let previous_directory = previous
        .first()
        .and_then(|(plugin, _)| plugin.manifest_path.parent()?.parent())
        .map(std::path::Path::to_path_buf);
    assert!(
        previous.iter().all(|(plugin, _)| {
            plugin
                .manifest_path
                .parent()
                .and_then(std::path::Path::parent)
                == previous_directory.as_deref()
        }),
        "Studio test registry entries must share one package root"
    );
    let previous_enabled = previous
        .iter()
        .filter(|(_, enabled)| *enabled)
        .map(|(plugin, _)| plugin.manifest.id.clone())
        .collect();

    static NEXT_DIRECTORY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let suffix = NEXT_DIRECTORY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = std::env::temp_dir();
    let empty_directory = temp.join(format!(
        "aetherflow-studio-empty-restore-{}-{suffix}",
        std::process::id()
    ));
    let package_directory = temp.join(format!(
        "aetherflow-studio-cpu-reference-{}-{suffix}",
        std::process::id()
    ));
    if previous_directory.is_none() {
        std::fs::create_dir(&empty_directory)
            .expect("create empty registry for restoring Studio test state");
    }
    std::fs::create_dir(&package_directory).expect("create empty registry for CPU reference test");
    aetherflow_headless::plugin_api::configure_external_effects(
        &package_directory,
        std::collections::BTreeSet::new(),
    )
    .expect("disable external GPU effects for CPU-reference Studio test");

    ExampleGpuEffectsTestGuard {
        _lock: lock,
        previous_directory,
        previous_enabled,
        empty_directory,
        package_directory,
    }
}

#[cfg(test)]
fn copy_studio_test_package(
    source: &std::path::Path,
    destination: &std::path::Path,
) -> std::io::Result<()> {
    std::fs::create_dir(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let metadata = std::fs::symlink_metadata(&source_path)?;
        let destination_path = destination.join(entry.file_name());
        if metadata.file_type().is_dir() {
            copy_studio_test_package(&source_path, &destination_path)?;
        } else if metadata.file_type().is_file() {
            std::fs::copy(source_path, destination_path)?;
        } else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Studio test GPU package contains a symlink or special file",
            ));
        }
    }
    Ok(())
}

fn main() -> eframe::Result {
    if let Err(error) = aetherflow_headless::app_profile::validate_startup() {
        eprintln!("Could not validate local test profile: {error}");
        std::process::exit(2);
    }
    // Refuse invalid debug configuration before starting a crash-report session
    // or touching native window/GPU state.
    let gpu_backends = match aetherflow_headless::gpu_backend::selected_backends() {
        Ok(backends) => backends,
        Err(error) => {
            eprintln!("GPU backend configuration: {error}");
            std::process::exit(2);
        }
    };
    let args: Vec<_> = std::env::args_os().collect();
    if let Err(error) =
        aetherflow_headless::plugin_api::initialize_plugin_execution_policy_for_process(&args)
    {
        eprintln!("Could not initialize plug-in execution policy: {error}");
        std::process::exit(2);
    }
    let mut crash_session = None;
    let mut previous_crash_report = None;
    if let Some(root) = aetherflow_headless::crash_report::directory() {
        let app_version = APP_VERSION.trim();
        aetherflow_headless::crash_report::install_panic_hook(&root, app_version);
        match aetherflow_headless::crash_report::Session::start(&root, app_version) {
            Ok(session) => {
                previous_crash_report = session.previous_report.clone();
                crash_session = Some(session);
            }
            Err(error) => eprintln!("Could not initialize crash reporting: {error}"),
        }
    }
    #[cfg(target_os = "macos")]
    open_documents::before_run();
    let mut native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200., 820.])
            .with_min_inner_size([960., 680.])
            .with_maximized(true),
        ..Default::default()
    };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) =
        &mut native_options.wgpu_options.wgpu_setup
    {
        setup.instance_descriptor.backends = gpu_backends;
        let previous_descriptor = setup.device_descriptor.clone();
        setup.device_descriptor = std::sync::Arc::new(move |adapter| {
            let mut descriptor = previous_descriptor(adapter);
            descriptor.required_features |=
                aetherflow_headless::gpu_context::bounded_requested_features(adapter.features());
            let storage_limits =
                aetherflow_headless::gpu_context::bounded_requested_limits(&adapter.limits());
            descriptor.required_limits.max_storage_buffer_binding_size =
                storage_limits.max_storage_buffer_binding_size;
            descriptor.required_limits.max_buffer_size = storage_limits.max_buffer_size;
            descriptor
        });
    }
    let result = eframe::run_native(
        "AetherFlow Studio",
        native_options,
        Box::new(move |cc| Ok(Box::new(Studio::new(cc, previous_crash_report)))),
    );
    drop(crash_session);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use aetherflow_headless::workflows as wf;

    #[test]
    fn inspector_scalar_color_packing_matches_cpu_reference() {
        let threshold = 0.0031308_f64;
        let cases = [
            [0.0, 0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0, 1.0],
            [threshold.next_down(), threshold, threshold.next_up(), 0.1],
            [0.04045_f64.next_down(), 0.04045, 0.04045_f64.next_up(), 0.5],
            [-0.25, 2.0, 4.0, 0.25],
            [0.125, 0.375, 0.875, 1.5],
            [0.2, 0.4, 0.8, -0.25],
        ];
        for color in cases {
            let reference = render::Image {
                role: Default::default(),
                width: 1,
                height: 1,
                time: Time::new(0, 1).unwrap(),
                pixels: vec![[color[0] as f32, color[1] as f32, color[2] as f32, 1.0]],
            };
            let mut expected: [u8; 4] = render::rgba8(&reference).try_into().unwrap();
            expected[3] = (color[3] * 255.0).round() as u8;
            assert_eq!(inspector_color_rgba8(color), expected, "color={color:?}");
        }
    }

    #[test]
    fn compact_transform_rows_stay_inside_narrow_inspector_and_keep_order() {
        for is_3d in [false, true] {
            for width in [260.0, 360.0, 720.0] {
                let mut studio = studio();
                if is_3d {
                    studio.set_layers_3d(true);
                }
                let ctx = egui::Context::default();
                let mut content_clip = Rect::NOTHING;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 260.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ui.set_width(width);
                            content_clip = ui.clip_rect();
                            if is_3d {
                                studio.object_controls(ui);
                            } else {
                                studio.transform_controls(ui);
                            }
                        });
                    },
                );
                let labels: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) => Some((
                            text.galley.text().to_string(),
                            text.pos.y,
                            Rect::from_min_size(text.pos, text.galley.size()),
                        )),
                        _ => None,
                    })
                    .collect();
                output.textures_delta.clear();
                let row_y =
                    ["Anchor Point", "Position", "Scale", "Rotation", "Opacity"].map(|label| {
                        labels
                            .iter()
                            .find(|(text, _, _)| text == label)
                            .unwrap_or_else(|| {
                                panic!("missing {label} at width {width}, 3D={is_3d}: {labels:?}")
                            })
                            .1
                    });
                assert!(row_y.windows(2).all(|pair| pair[0] < pair[1]), "{row_y:?}");
                let field_rects = ctx
                    .data(|data| {
                        data.get_temp::<Vec<Rect>>(egui::Id::new("compact_transform_field_rects"))
                    })
                    .unwrap_or_default();
                let field_ids = ctx
                    .data(|data| {
                        data.get_temp::<Vec<egui::Id>>(egui::Id::new("compact_transform_field_ids"))
                    })
                    .unwrap_or_default();
                assert_eq!(field_rects.len(), if is_3d { 13 } else { 8 });
                assert_eq!(field_ids.len(), field_rects.len());
                for rect in &field_rects {
                    assert!(
                        rect.left() >= content_clip.left() - 1.0
                            && rect.right() <= content_clip.right() + 1.0,
                        "input {rect:?} exceeds {content_clip:?} (width {width}, 3D={is_3d})"
                    );
                }
                for (text, _, rect) in &labels {
                    assert!(
                        rect.left() >= content_clip.left() - 1.0
                            && rect.right() <= content_clip.right() + 1.0,
                        "{text:?} at {rect:?} exceeds {content_clip:?} (width {width}, 3D={is_3d})"
                    );
                }
            }
        }
    }

    #[test]
    fn reordered_inspector_numbers_keep_forward_and_reverse_tab_focus() {
        fn frame(ctx: &egui::Context, studio: &mut Studio, events: Vec<egui::Event>) {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(720., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(720.);
                        studio.inspector_ui(ui);
                    });
                },
            );
            output.textures_delta.clear();
        }
        fn tab_event(shift: bool) -> egui::Event {
            egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: Some(egui::Key::Tab),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    shift,
                    ..Default::default()
                },
            }
        }

        let mut studio = studio();
        let ctx = egui::Context::default();
        frame(&ctx, &mut studio, vec![]);
        let fields = ctx
            .data(|data| data.get_temp::<Vec<Rect>>(egui::Id::new("compact_transform_field_rects")))
            .unwrap();
        let field_ids = ctx
            .data(|data| {
                data.get_temp::<Vec<egui::Id>>(egui::Id::new("compact_transform_field_ids"))
            })
            .unwrap();
        let position_x = fields[2].center();
        let position_x_id = field_ids[2];
        let position_y_id = field_ids[3];
        frame(
            &ctx,
            &mut studio,
            vec![
                egui::Event::PointerMoved(position_x),
                egui::Event::PointerButton {
                    pos: position_x,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        frame(
            &ctx,
            &mut studio,
            vec![egui::Event::PointerButton {
                pos: position_x,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        );
        frame(&ctx, &mut studio, vec![]);
        let first_edit = ctx
            .memory(|memory| memory.focused())
            .expect("Position X editor should focus");
        assert_eq!(first_edit, position_x_id.with("edit"));

        frame(&ctx, &mut studio, vec![tab_event(false)]);
        frame(&ctx, &mut studio, vec![]);
        let second = ctx
            .memory(|memory| memory.focused())
            .expect("Tab should focus Position Y");
        assert_eq!(second, position_y_id.with("edit"));
        assert_ne!(
            first_edit, second,
            "Tab should advance to the next inspector field"
        );

        frame(&ctx, &mut studio, vec![tab_event(true)]);
        frame(&ctx, &mut studio, vec![]);
        let returned = ctx
            .memory(|memory| memory.focused())
            .expect("Shift-Tab should restore focus");
        assert_ne!(returned, second, "Shift-Tab should move focus backward");
    }

    fn legacy_graph_output_project(workflow_id: &str) -> Document {
        use aetherflow_headless::workflows as wf;

        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow(workflow_id, "Legacy Graph Output");
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        let mut source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);
        let mut effect = wf::new_node(&workflow, "effect:invert");
        effect.inputs = vec![Some(wf::Link {
            node: source_id,
            port: "Image".into(),
        })];
        let effect_id = effect.id.clone();
        workflow.nodes.push(effect);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        doc = wf::connect_timeline_input(&doc, workflow_id, &target_id, 0, &effect_id, "Image")
            .unwrap();

        // Preserve an old bridge while editing only the canonical workflow node.
        let mut saved_book = wf::read(&doc).unwrap();
        saved_book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_id)
            .unwrap()
            .instance
            .offset = [30.0, 0.0];
        doc.extensions
            .insert(wf::EXT.into(), serde_json::to_value(saved_book).unwrap());
        doc
    }
    fn queued_render(frame: i64, priority: RenderPriority, ticket: RenderTicket) -> RenderRequest {
        RenderRequest {
            divisor: 1,
            display_extent: [1, 1],
            resident_frame: None,
            view: None,
            priority,
            ticket,
            generation: 0,
            doc: editor::demo(),
            revision: 1,
            frame,
            session: 1,
            started: Instant::now(),
        }
    }
    fn completed_render(
        frame: i64,
        priority: RenderPriority,
        ticket: RenderTicket,
    ) -> RenderResult {
        RenderResult {
            divisor: 1,
            view: None,
            generation: 0,
            revision: 1,
            frame,
            session: 1,
            started: Instant::now(),
            priority,
            ticket,
            result: RenderOutcome::Ready(
                egui::ColorImage::new([1, 1], vec![Color32::WHITE]),
                "test".into(),
            ),
        }
    }

    fn failed_render(request: &RenderRequest, message: &str) -> RenderResult {
        RenderResult {
            divisor: request.divisor,
            view: request.view.clone(),
            generation: request.generation,
            revision: request.revision,
            frame: request.frame,
            session: request.session,
            started: request.started,
            priority: request.priority,
            ticket: request.ticket,
            result: RenderOutcome::Failed(message.into()),
        }
    }

    #[test]
    fn reduced_preview_dimensions_round_up_odd_compositions() {
        let mut doc = editor::blank();
        doc.composition_mut().width = 5;
        doc.composition_mut().height = 3;
        assert_eq!(
            aetherflow_headless::render::RenderTarget::for_composition(doc.composition(), 1)
                .unwrap()
                .extent,
            [5, 3]
        );
        assert_eq!(
            aetherflow_headless::render::RenderTarget::for_composition(doc.composition(), 2)
                .unwrap()
                .extent,
            [3, 2]
        );
        assert_eq!(
            aetherflow_headless::render::RenderTarget::for_composition(doc.composition(), 4)
                .unwrap()
                .extent,
            [2, 1]
        );
        assert!(
            aetherflow_headless::render::RenderTarget::for_composition(doc.composition(), 0)
                .is_err()
        );
    }

    fn preview_graph_document(width: u32, height: u32) -> Document {
        use aetherflow_headless::node_graph::{self as graph, Graph};

        let mut doc = editor::blank();
        {
            let composition = doc.composition_mut();
            composition.width = width;
            composition.height = height;
            let layer = &mut composition.layers[0];
            layer.source = None;
            layer.size = [width as f64, height as f64];
            layer.position = [0.0, 0.0];
            layer.tracks.clear();
        }
        let layer_id = doc.composition().layers[0].id.clone();
        let mut graph = Graph::default();
        let mut source = graph::new_node(&graph, "source");
        source.layer = Some(layer_id.clone());
        let source_id = source.id.clone();
        graph.nodes.push(source);
        let mut layer_input = graph::new_node(&graph, "layer_input");
        layer_input.layer = Some(layer_id.clone());
        let layer_input_id = layer_input.id.clone();
        graph.nodes.push(layer_input);
        let mut stack = graph::new_node(&graph, "composition_stack");
        stack.layer_inputs.push(graph::LayerInputBinding {
            layer_id,
            node_id: layer_input_id,
        });
        let stack_id = stack.id.clone();
        graph.nodes.push(stack);
        let mut composite = graph::new_node(&graph, "composite");
        composite.source = Some(stack_id);
        composite.secondary = Some(source_id);
        composite.mode = "screen".into();
        let composite_id = composite.id.clone();
        graph.nodes.push(composite);
        let mut output = graph::new_node(&graph, "output");
        output.source = Some(composite_id);
        graph.nodes.push(output);
        graph.enabled = true;
        graph::store(&mut doc, &graph);
        doc.validate().unwrap();
        doc
    }

    fn scaled_recovery_preview_document(source: &Document, width: u32, height: u32) -> Document {
        let mut doc = source.clone();
        let old = source
            .compositions
            .iter()
            .find(|composition| composition.id == "comp-001")
            .expect("recovery project composition");
        let scale_x = width as f64 / old.width as f64;
        let scale_y = height as f64 / old.height as f64;
        for composition in &mut doc.compositions {
            composition.width = (composition.width as f64 * scale_x).round() as u32;
            composition.height = (composition.height as f64 * scale_y).round() as u32;
            for layer in &mut composition.layers {
                layer.position[0] *= scale_x;
                layer.position[1] *= scale_y;
                layer.size[0] *= scale_x;
                layer.size[1] *= scale_y;
                for track in &mut layer.tracks {
                    let scale = match track.property.as_str() {
                        "positionX" => Some(scale_x),
                        "positionY" => Some(scale_y),
                        _ => None,
                    };
                    if let Some(scale) = scale {
                        for key in &mut track.keys {
                            if let Some(value) = key.value.as_f64() {
                                key.value = serde_json::json!(value * scale);
                            }
                        }
                    }
                }
            }
        }
        if u64::from(width).saturating_mul(u64::from(height)) > 2_073_600
            && !doc
                .required_features
                .iter()
                .any(|feature| feature == "gpu-large-canvas.v1")
        {
            // The immutable project predates the large-canvas feature. The
            // benchmark's in-memory UHD copy opts into the existing dimension
            // contract without changing the original asset or project file.
            doc.required_features.push("gpu-large-canvas.v1".to_owned());
        }
        doc.validate().expect("scaled recovery preview document");
        doc
    }

    fn enable_recovery_preview_gpu_plugins() -> (ExampleGpuEffectsTestGuard, Vec<String>) {
        use std::collections::BTreeSet;
        use std::time::{SystemTime, UNIX_EPOCH};

        let lock = EXTERNAL_EFFECT_CONFIGURATION_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let previous = aetherflow_headless::plugin_api::external_effect_plugins();
        let previous_directory = previous
            .first()
            .and_then(|(plugin, _)| plugin.manifest_path.parent()?.parent())
            .map(std::path::Path::to_path_buf);
        assert!(
            previous.iter().all(|(plugin, _)| {
                plugin
                    .manifest_path
                    .parent()
                    .and_then(std::path::Path::parent)
                    == previous_directory.as_deref()
            }),
            "Studio test registry entries must share one package root"
        );
        let previous_enabled = previous
            .iter()
            .filter(|(_, enabled)| *enabled)
            .map(|(plugin, _)| plugin.manifest.id.clone())
            .collect();

        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let package_root = std::env::temp_dir().join(format!(
            "aetherflow-recovery-preview-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        let empty_directory = std::env::temp_dir().join(format!(
            "aetherflow-studio-empty-restore-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        if previous_directory.is_none() {
            std::fs::create_dir(&empty_directory)
                .expect("create empty registry for restoring Studio test state");
        }
        std::fs::create_dir(&package_root).expect("temporary GPU package directory");
        let registry_guard = ExampleGpuEffectsTestGuard {
            _lock: lock,
            previous_directory,
            previous_enabled,
            empty_directory,
            package_directory: package_root.clone(),
        };
        let shipped = root.join("examples/plugins");
        let ids = [
            "com.aetherflow.builtin.turbulence-noise",
            "com.aetherflow.builtin.wave-distort",
            "studio.aetherflow.hue",
        ];
        let mut enabled = BTreeSet::new();
        for id in ids {
            let mut copied = false;
            for entry in std::fs::read_dir(&shipped).expect("shipped GPU packages") {
                let package = entry.expect("GPU package entry").path();
                let manifest = package.join(aetherflow_headless::plugin_api::MANIFEST_FILE);
                if !manifest.is_file() {
                    continue;
                }
                let value: serde_json::Value = serde_json::from_slice(
                    &std::fs::read(&manifest).expect("GPU package manifest"),
                )
                .expect("valid GPU package manifest");
                if value["id"].as_str() != Some(id) || value["gpu"]["shaderPath"].as_str().is_none()
                {
                    continue;
                }
                let shader_rel = value["gpu"]["shaderPath"].as_str().unwrap();
                let target = package_root.join(package.file_name().expect("package name"));
                std::fs::create_dir(&target).expect("temporary package");
                std::fs::copy(
                    &manifest,
                    target.join(aetherflow_headless::plugin_api::MANIFEST_FILE),
                )
                .expect("copy package manifest");
                let shader_target = target.join(shader_rel);
                std::fs::create_dir_all(shader_target.parent().expect("shader parent"))
                    .expect("shader directory");
                std::fs::copy(package.join(shader_rel), shader_target).expect("copy GPU shader");
                enabled.insert(id.to_owned());
                copied = true;
                break;
            }
            assert!(copied, "missing canonical GPU package {id}");
        }
        let registry =
            aetherflow_headless::plugin_api::configure_external_effects(&package_root, enabled)
                .expect("register recovery project GPU effects");
        assert_eq!(
            registry.len(),
            3,
            "recovery project GPU packages registered"
        );
        let packages = registry
            .iter()
            .map(|package| package.manifest.id.clone())
            .collect();
        (registry_guard, packages)
    }

    fn recovery_media_preview_document(source: &Document) -> Document {
        use aetherflow_headless::document::{Mask, ProjectItem, Shape};

        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let image_path = root.join("examples/media/Gradient.png");
        let video_path = root.join("examples/media/Motion.mp4");
        let mut doc = source.clone();
        doc.active_composition = Some("comp-001".into());
        for feature in ["shape-masks.v1", "media-sources.v1", "blend-mattes.v1"] {
            if !doc
                .required_features
                .iter()
                .any(|current| current == feature)
            {
                doc.required_features.push(feature.to_owned());
            }
        }
        doc.assets.extend([
            ProjectItem {
                id: "preview-raster-gradient".into(),
                name: "Preview raster gradient".into(),
                kind: "image".into(),
                size: [320.0, 160.0],
                color_linear: [1.0; 4],
                path: Some(image_path.to_string_lossy().into_owned()),
                duration: None,
                shape: None,
                path_geometry: None,
                primitive: None,
            },
            ProjectItem {
                id: "preview-motion-video".into(),
                name: "Preview motion video".into(),
                kind: "video".into(),
                size: [960.0, 540.0],
                color_linear: [1.0; 4],
                path: Some(video_path.to_string_lossy().into_owned()),
                duration: Some(4.0),
                shape: None,
                path_geometry: None,
                primitive: None,
            },
        ]);

        let template = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == "solid-red")
            .expect("animated effect layer in recovery project")
            .clone();
        let mut raster_layer = template.clone();
        raster_layer.id = "preview-raster-layer".into();
        raster_layer.name = "Raster source with mask and effects".into();
        // Media identity comes from the linked ProjectItem; project layers
        // remain the schema's ordinary solid-source kind.
        raster_layer.source = Some("preview-raster-gradient".into());
        raster_layer.size = [320.0, 160.0];
        raster_layer.position = [165.0, 42.0];
        raster_layer.opacity = 0.82;
        raster_layer.blend = "screen".into();
        raster_layer.tracks.clear();
        raster_layer.masks = vec![Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "ellipse".into(),
                points: vec![[8.0, 4.0], [312.0, 156.0]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.9,
            feather: 0.0,
            expansion: 0.0,
        }];
        for (index, effect) in raster_layer.effects.iter_mut().enumerate() {
            effect.id = Some(format!("preview-raster-effect-{index}"));
        }

        let mut video_layer = template;
        video_layer.id = "preview-video-layer".into();
        video_layer.name = "Video source with mask and effects".into();
        video_layer.source = Some("preview-motion-video".into());
        video_layer.size = [420.0, 236.25];
        video_layer.position = [112.0, 79.0];
        video_layer.opacity = 0.76;
        video_layer.blend = "multiply".into();
        video_layer.tracks.clear();
        video_layer.masks = vec![Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "rectangle".into(),
                points: vec![[10.0, 0.0], [410.0, 236.25]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.85,
            feather: 0.0,
            expansion: 0.0,
        }];
        for (index, effect) in video_layer.effects.iter_mut().enumerate() {
            effect.id = Some(format!("preview-video-effect-{index}"));
        }

        let composition = doc.composition_mut();
        composition
            .layer_order
            .extend([raster_layer.id.clone(), video_layer.id.clone()]);
        composition.layers.extend([raster_layer, video_layer]);
        doc.validate()
            .expect("media-augmented recovery preview document");
        doc
    }

    #[test]
    fn recovery_media_preview_fixture_passes_feature_admission() {
        let project_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("out/perf-audit-2026-10-06/Firstmotionstudy-recovery.afp");
        let source = storage::open(&project_path).expect("parse immutable recovery project");
        let doc = recovery_media_preview_document(&source);
        doc.validate()
            .expect("media preview fixture declares all authored features");
        for feature in ["media-sources.v1", "shape-masks.v1", "blend-mattes.v1"] {
            assert!(doc.required_features.iter().any(|item| item == feature));
        }
    }

    #[test]
    #[ignore = "native raster/video recovery-project Timeline and NodeCanvas profile"]
    fn native_recovery_media_preview_workers_hd_uhd_full_half_quarter_profile() {
        use std::{sync::Mutex, time::Instant};

        static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());
        let _lock = GPU_TEST_LOCK.lock().unwrap();
        let context = aetherflow_headless::gpu_context::shared().expect("native GPU");
        unsafe { std::env::set_var("AFS_PREVIEW_GPU_TIMESTAMPS", "1") };
        let (_plugins, enabled_gpu_packages) = enable_recovery_preview_gpu_plugins();
        let project_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("out/perf-audit-2026-10-06/Firstmotionstudy-recovery.afp");
        let project_bytes = std::fs::read(&project_path).expect("immutable recovery project");
        let source = storage::open(&project_path).expect("parse recovery project");
        let source_serialized = source.serialize().expect("serialize original project");
        let source_hash = fnv64(&source_serialized);
        let doc = recovery_media_preview_document(&source);
        let media_serialized = doc.serialize().expect("serialize media profile variant");
        let media_hash = fnv64(&media_serialized);
        let time = Time::new(
            38 * doc.composition().fps.den as i64,
            doc.composition().fps.num as i64,
        )
        .expect("frame 38 time");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let raster_path = root.join("examples/media/Gradient.png");
        let video_path = root.join("examples/media/Motion.mp4");
        let raster_dimensions = image::image_dimensions(&raster_path).expect("raster header");
        assert_eq!(
            raster_dimensions,
            (320, 160),
            "profile PNG identity/dimensions"
        );
        let (video_probe, video_probe_key) =
            aetherflow_headless::media::decode_gpu_video_source_with_key_cancelable(
                &video_path,
                time,
                &|| false,
            )
            .expect("decode profiled video at the actual worker sample time");
        let (
            pixel_layout,
            decoded_extent,
            channels,
            sample_bits,
            video_bytes,
            distinct_video_samples,
        ) = match &video_probe.pixels {
            aetherflow_headless::media::DecodedVideoPixels::Packed(raster) => {
                let channels = raster.channels as usize;
                let bytes_per_sample = (raster.sample_bits as usize).div_ceil(8);
                let bytes_per_pixel = channels * bytes_per_sample;
                let distinct = (0..256usize)
                    .map(|sample| {
                        let x = (sample % 16) * raster.width as usize / 16;
                        let y = (sample / 16) * raster.height as usize / 16;
                        let pixel = y * raster.width as usize + x;
                        let start = pixel * bytes_per_pixel;
                        raster.bytes[start..start + bytes_per_pixel].to_vec()
                    })
                    .collect::<std::collections::BTreeSet<_>>()
                    .len();
                (
                    "packed",
                    [raster.width, raster.height],
                    Some(raster.channels),
                    raster.sample_bits,
                    raster.bytes.as_ref(),
                    distinct,
                )
            }
            aetherflow_headless::media::DecodedVideoPixels::Planar(planes) => {
                let bytes_per_sample = (planes.sample_bits as usize).div_ceil(8);
                let y_plane_bytes = planes.y_stride as usize * planes.height as usize;
                let chroma_plane_bytes =
                    planes.chroma_stride as usize * planes.chroma_height as usize;
                let distinct = (0..256usize)
                    .map(|sample| {
                        let x = (sample % 16) * planes.width as usize / 16;
                        let y = (sample / 16) * planes.height as usize / 16;
                        let luma_start = y * planes.y_stride as usize + x * bytes_per_sample;
                        let mut signature =
                            planes.bytes[luma_start..luma_start + bytes_per_sample].to_vec();
                        let chroma_x = x / usize::from(planes.subsample_x);
                        let chroma_y = y / usize::from(planes.subsample_y);
                        let chroma_offset = chroma_y * planes.chroma_stride as usize
                            + chroma_x
                                * bytes_per_sample
                                * if planes.interleaved_chroma { 2 } else { 1 };
                        let chroma_start = y_plane_bytes + chroma_offset;
                        if planes.interleaved_chroma {
                            signature.extend_from_slice(
                                &planes.bytes[chroma_start..chroma_start + 2 * bytes_per_sample],
                            );
                        } else {
                            signature.extend_from_slice(
                                &planes.bytes[chroma_start..chroma_start + bytes_per_sample],
                            );
                            let v_start = y_plane_bytes + chroma_plane_bytes + chroma_offset;
                            signature.extend_from_slice(
                                &planes.bytes[v_start..v_start + bytes_per_sample],
                            );
                        }
                        if planes.has_alpha {
                            let alpha_plane_start = y_plane_bytes
                                + chroma_plane_bytes
                                    * if planes.interleaved_chroma { 1 } else { 2 };
                            let alpha_start = alpha_plane_start
                                + y * planes.alpha_stride as usize
                                + x * bytes_per_sample;
                            signature.extend_from_slice(
                                &planes.bytes[alpha_start..alpha_start + bytes_per_sample],
                            );
                        }
                        signature
                    })
                    .collect::<std::collections::BTreeSet<_>>()
                    .len();
                (
                    "planar-yuv",
                    [planes.width, planes.height],
                    None,
                    u32::from(planes.sample_bits),
                    planes.bytes.as_ref(),
                    distinct,
                )
            }
        };
        let video_byte_count = video_bytes.len();
        let video_bytes_hash = fnv64(video_bytes);
        assert_eq!(video_probe.full_size, [960, 540]);
        assert_eq!(video_probe.display_size, [960, 540]);
        assert!(decoded_extent[0] > 0 && decoded_extent[1] > 0);
        assert!(!video_bytes.is_empty() && video_bytes.iter().any(|byte| *byte != 0));
        assert!(
            distinct_video_samples >= 8,
            "video sample must contain varied raw pixel/luma samples"
        );
        let requested_video_seconds = time.num as f64 / time.den as f64;
        let decoded_video_seconds = video_probe.pts.num as f64 / video_probe.pts.den as f64;
        assert!(
            (requested_video_seconds - decoded_video_seconds).abs() <= 1.0 / 24.0,
            "decoded PTS {} differs from requested {}",
            decoded_video_seconds,
            requested_video_seconds
        );
        let video_probe = serde_json::json!({
            "cache_key": video_probe_key,
            "requested_pts": time,
            "decoded_pts": video_probe.pts,
            "decoder": video_probe.decoder,
            "full_extent": video_probe.full_size,
            "display_extent": video_probe.display_size,
            "decoded_extent": decoded_extent,
            "pixel_layout": pixel_layout,
            "channels": channels,
            "sample_bits": sample_bits,
            "decoded_bytes": video_byte_count,
            "decoded_bytes_fnv64": video_bytes_hash,
            "distinct_sample_values": distinct_video_samples,
            "distinct_sample_method": "16x16 spatial grid; complete packed pixel or planar Y+UV(+alpha) sample",
            "nonzero_content": true,
            "probe_scope": "separate identity/content preflight before timed worker requests; not included in worker medians"
        });
        let mut cases = Vec::new();
        for (width, height) in [(1920u32, 1080u32), (3840u32, 2160u32)] {
            let scaled = scaled_recovery_preview_document(&doc, width, height);
            let scaled_serialized = scaled.serialize().expect("serialize scaled variant");
            let scaled_hash = fnv64(&scaled_serialized);
            // Mirrors the default 1200x820 app window's central viewer on a
            // Retina display; the production request path uses its live egui
            // rectangle and pixels-per-point value.
            let viewer_points = [700.0, 550.0];
            let pixels_per_point = 2.0;
            for (worker_name, worker) in [("timeline", 0u8), ("node_canvas", 1u8)] {
                for divisor in [1u32, 2, 4] {
                    let expected = [width.div_ceil(divisor), height.div_ceil(divisor)];
                    let display_expected = preview::display_extent(
                        expected,
                        [width, height],
                        viewer_points,
                        1.0,
                        pixels_per_point,
                        divisor,
                    );
                    let mut samples = Vec::new();
                    let mut measured_ms = Vec::with_capacity(10);
                    for phase in ["first_request", "warmup", "measured"] {
                        let count = match phase {
                            "first_request" => 1,
                            "warmup" => 3,
                            _ => 10,
                        };
                        for sample_index in 0..count {
                            render::reset_cpu_pixel_path_counters();
                            aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
                            let started = Instant::now();
                            let (display, report) = if worker == 0 {
                                render_preview_worker_frame_with_display_extent(
                                    &scaled,
                                    time,
                                    divisor,
                                    display_expected,
                                    &|| false,
                                )
                                .unwrap_or_else(|error| {
                                    panic!("media Timeline {width}x{height}/q{divisor}: {error}")
                                })
                            } else {
                                workflows_ui::render_node_canvas_preview_frame(
                                    &scaled,
                                    time,
                                    divisor,
                                    display_expected,
                                    &|| false,
                                )
                                .unwrap_or_else(|error| {
                                    panic!("media NodeCanvas {width}x{height}/q{divisor}: {error}")
                                })
                            };
                            let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
                            if phase == "measured" {
                                measured_ms.push(wall_ms);
                            }
                            assert_eq!([display.width(), display.height()], display_expected);
                            assert_eq!(report.telemetry.target_extent, expected);
                            assert_eq!(report.telemetry.display_extent, display_expected);
                            assert!(
                                report.telemetry.source.image_decode_cache_hits
                                    + report.telemetry.source.image_decode_cache_misses
                                    > 0,
                                "profile raster was not decoded or found in the bounded decode cache"
                            );
                            let video_cache_activity = report
                                .telemetry
                                .source
                                .video_decode_cache_hits
                                .saturating_add(report.telemetry.source.video_decode_cache_misses);
                            assert!(
                                video_cache_activity > 0
                                    || report.telemetry.source.video_decode_calls > 0,
                                "profile request neither decoded nor reused a video frame"
                            );
                            if report.telemetry.source.video_decode_cache_misses > 0 {
                                assert!(
                                    report.telemetry.source.decoded_video_bytes > 0
                                        && report.telemetry.source.video_frame_decode_time_us > 0,
                                    "video cache miss must report decoded bytes and decode time"
                                );
                            }
                            assert!(
                                report.telemetry.effect_dispatches.iter().any(|dispatch| {
                                    dispatch.extent == expected
                                        && dispatch.effects.iter().any(|kind| {
                                            kind == "turbulence_noise"
                                                || kind == "studio.aetherflow.hue"
                                        })
                                }),
                                "no raster/video effect dispatch at {expected:?}: {:?}",
                                report.telemetry.effect_dispatches
                            );
                            assert_eq!(
                                report.telemetry.gpu_pass_timestamp_status, "enabled",
                                "pass timestamp support must be explicit"
                            );
                            assert!(
                                !report.telemetry.gpu_pass_timings.is_empty(),
                                "timestamp-capable media frame produced no pass samples"
                            );
                            let mask = &report.telemetry.mask_rasterization;
                            assert!(
                                mask.coverage_cache_hits + mask.coverage_cache_misses > 0,
                                "both profile mask applications must report a cache hit or miss"
                            );
                            assert_eq!(
                                mask.candidate_tile_count,
                                mask.tile_count + mask.skipped_tile_count,
                                "mask ROI accounting must partition candidate tiles"
                            );
                            assert_eq!(mask.batched_shape_submit_count, mask.shape_count);
                            assert_eq!(mask.empty_submit_count, 0);
                            let coverage_apply_samples = report
                                .telemetry
                                .gpu_pass_timings
                                .iter()
                                .filter(|sample| sample.label == "mask/coverage-apply")
                                .count()
                                as u64;
                            let raster_samples = report
                                .telemetry
                                .gpu_pass_timings
                                .iter()
                                .filter(|sample| sample.label == "mask/rasterize-pack-all-tiles")
                                .count() as u64;
                            assert_eq!(
                                coverage_apply_samples,
                                mask.coverage_cache_hits + mask.coverage_cache_misses,
                                "each masked source either builds or reuses cached coverage before applying it"
                            );
                            assert_eq!(raster_samples, mask.shape_count);
                            if mask.coverage_cache_hits == 2 {
                                assert_eq!(
                                    mask.shape_count, 0,
                                    "warm cache skips mask rasterization"
                                );
                                assert_eq!(mask.tile_count, 0);
                                assert_eq!(mask.page_clear_submit_count, 0);
                                assert_eq!(mask.cpu_geometry_prepare_us, 0);
                                assert_eq!(mask.cpu_geometry_upload_us, 0);
                                assert_eq!(mask.cpu_tile_encode_us, 0);
                            } else {
                                assert!(mask.shape_count > 0 && mask.tile_count > 0);
                                assert!(mask.page_clear_submit_count > 0);
                            }
                            let cpu_pixels = render::cpu_pixel_path_counters();
                            let cpu_workers =
                                aetherflow_headless::plugin_api::cpu_effect_worker_stats();
                            assert_eq!(cpu_pixels, render::CpuPixelPathCounters::default());
                            assert_eq!(
                                (
                                    cpu_workers.successful_starts,
                                    cpu_workers.successful_requests
                                ),
                                (0, 0)
                            );
                            samples.push(serde_json::json!({
                                "phase": phase,
                                "sample": sample_index,
                                "wall_ms": wall_ms,
                                "worker_status": report.status,
                                "telemetry": report.telemetry,
                                "cpu_pixel_paths": {
                                    "reference_render_calls": cpu_pixels.reference_render_calls,
                                    "precision_image_calls": cpu_pixels.precision_image_calls,
                                    "rgba8_pack_calls": cpu_pixels.rgba8_pack_calls,
                                    "image_export_calls": cpu_pixels.image_export_calls,
                                },
                                "cpu_effect_workers": {
                                    "successful_starts": cpu_workers.successful_starts,
                                    "successful_requests": cpu_workers.successful_requests,
                                },
                            }));
                            drop(display);
                        }
                    }
                    measured_ms.sort_by(f64::total_cmp);
                    let median_ms = (measured_ms[4] + measured_ms[5]) * 0.5;
                    cases.push(serde_json::json!({
                        "worker": worker_name,
                        "source_project_hash_fnv64": source_hash,
                        "profile_document_hash_fnv64": scaled_hash,
                        "profile_base_document_hash_fnv64": media_hash,
                        "authored_extent": [width, height],
                        "target_extent": expected,
                        "display_extent": display_expected,
                        "viewer_points": viewer_points,
                        "pixels_per_point": pixels_per_point,
                        "divisor": divisor,
                        "source_composition_id": "comp-001",
                        "requested_source_time": time,
                        "media_sources": [
                            {"id":"preview-raster-gradient","kind":"image","path":doc.assets.iter().find(|item|item.id=="preview-raster-gradient").and_then(|item|item.path.clone()),"expected_extent":raster_dimensions},
                            {"id":"preview-motion-video","kind":"video","path":doc.assets.iter().find(|item|item.id=="preview-motion-video").and_then(|item|item.path.clone()),"expected_extent":[960,540],"requested_pts":time}
                        ],
                        "profile_plan": {"first_request":1,"warmups":3,"measured":10},
                        "measured_wall_ms": {"median":median_ms,"samples":measured_ms},
                        "samples": samples,
                        "logical_resource_scope": "worker telemetry reports live wrapper-owned texture descriptor bytes and transient reservations separately; unwrapped resources, submitted-command retention after owner drop, and driver residency remain outside this measurement"
                    }));
                    assert_eq!(scaled.serialize().unwrap(), scaled_serialized);
                    assert_eq!(doc.serialize().unwrap(), media_serialized);
                    assert_eq!(source.serialize().unwrap(), source_serialized);
                }
            }
        }
        let report = serde_json::json!({
            "schema": 1,
            "benchmark": "recovery project plus real raster and video source items; Timeline and NodeCanvas Full/Half/Quarter",
            "input_project_path": project_path,
            "input_project_hash_fnv64": fnv64(&project_bytes),
            "input_project_bytes": project_bytes.len(),
            "input_project_serialized_hash_fnv64": source_hash,
            "profile_base_document_hash_fnv64": media_hash,
            "authored_asset_scope": "original nested recovery project with raster and H.264 source layers, animated turbulence/hue effects, elliptic/rectangular masks, screen/multiply blends; profile source asset items are appended in memory and original file/document bytes are asserted unchanged",
            "source_files": {
                "raster": {"path":"examples/media/Gradient.png","fnv64":fnv64(&std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Gradient.png")).unwrap())},
                "video": {"path":"examples/media/Motion.mp4","fnv64":fnv64(&std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4")).unwrap())},
            },
            "raster_expected_extent": raster_dimensions,
            "video_sample_probe": video_probe,
            "adapter": format!("{:?}", context.adapter_info),
            "device_features": format!("{:?}", context.device_features),
            "enabled_gpu_packages": enabled_gpu_packages,
            "timestamp_scope": "queue interval plus bounded compute-pass timestamp samples; queue interval includes CPU submission gaps; labels and dropped counts are retained per worker sample",
            "sample_plan": {"first_request":1,"warmups":3,"measured":10},
            "cases": cases,
        });
        let output = std::env::var_os("AFS_PREVIEW_MEDIA_BENCH_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("out/perf-audit-2026-10-08/preview-workers/recovery-media-hd-uhd-full-half-quarter.json"));
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&output, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
        println!("recovery media preview profile: {}", output.display());
    }

    #[test]
    #[ignore = "native varying-PTS raster/video playback sequence through Timeline and NodeCanvas"]
    fn native_recovery_media_playback_workers_decode_varying_video_pts() {
        use std::sync::Mutex;

        static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());
        let _lock = GPU_TEST_LOCK.lock().unwrap();
        let _gpu = aetherflow_headless::gpu_context::shared().expect("native GPU");
        unsafe { std::env::set_var("AFS_PREVIEW_GPU_TIMESTAMPS", "1") };
        let (_plugins, enabled_gpu_packages) = enable_recovery_preview_gpu_plugins();
        let project_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("out/perf-audit-2026-10-06/Firstmotionstudy-recovery.afp");
        let project_bytes = std::fs::read(&project_path).expect("immutable recovery project");
        let source = storage::open(&project_path).expect("parse recovery project");
        let source_serialized = source
            .serialize()
            .expect("serialize original recovery project");
        let source_hash = fnv64(&source_serialized);
        let doc = recovery_media_preview_document(&source);
        let original_bytes = doc.serialize().expect("serialize media sequence document");
        let fps = doc.composition().fps;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let video_path = root.join("examples/media/Motion.mp4");
        let source_frame_indices = [0i64, 6, 12, 24, 36, 48, 60, 72, 84, 95];
        let mut requests = Vec::new();
        for (sequence_index, source_frame_index) in source_frame_indices.into_iter().enumerate() {
            let requested = Time::new(source_frame_index * fps.den as i64, fps.num as i64)
                .expect("source frame time");
            let (decoded, source_key) =
                aetherflow_headless::media::decode_gpu_video_source_with_key_cancelable(
                    &video_path,
                    requested,
                    &|| false,
                )
                .expect("preflight actual source frame");
            let raw_bytes = match &decoded.pixels {
                aetherflow_headless::media::DecodedVideoPixels::Packed(raster) => {
                    raster.bytes.as_ref()
                }
                aetherflow_headless::media::DecodedVideoPixels::Planar(planes) => {
                    planes.bytes.as_ref()
                }
            };
            let raw_hash = fnv64(raw_bytes);
            assert!(!raw_bytes.is_empty() && raw_bytes.iter().any(|byte| *byte != 0));
            let decoded_seconds = decoded.pts.num as f64 / decoded.pts.den as f64;
            let requested_seconds = requested.num as f64 / requested.den as f64;
            assert!(
                (decoded_seconds - requested_seconds).abs() <= 1.0 / 24.0,
                "decoded PTS {:?} does not match request {:?}",
                decoded.pts,
                requested
            );
            requests.push(serde_json::json!({
                "sequence_index": sequence_index,
                "source_frame_index": source_frame_index,
                "requested_pts": requested,
                "decoded_pts": decoded.pts,
                "source_key": source_key,
                "raw_source_bytes": raw_bytes.len(),
                "raw_source_fnv64": raw_hash,
                "display_extent": decoded.display_size,
                "pixel_layout": match decoded.pixels {
                    aetherflow_headless::media::DecodedVideoPixels::Packed(_) => "packed",
                    aetherflow_headless::media::DecodedVideoPixels::Planar(_) => "planar",
                },
            }));
        }
        let distinct_pts = requests
            .iter()
            .map(|request| request["decoded_pts"].to_string())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let distinct_content = requests
            .iter()
            .map(|request| request["raw_source_fnv64"].to_string())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        assert_eq!(
            distinct_pts, 10,
            "all requested source PTS must be distinct"
        );
        assert!(
            distinct_content >= 8,
            "video source content must vary across PTS"
        );

        let mut worker_runs = Vec::new();
        for (worker_name, worker) in [("timeline", 0u8), ("node_canvas", 1u8)] {
            aetherflow_headless::media::purge_caches();
            for (frame_index, request) in requests.iter().enumerate() {
                let source_frame_index = request["source_frame_index"]
                    .as_i64()
                    .expect("source frame index");
                let requested =
                    Time::new(source_frame_index * fps.den as i64, fps.num as i64).unwrap();
                aetherflow_headless::media::reset_gpu_media_source_counters();
                render::reset_cpu_pixel_path_counters();
                aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
                let started = std::time::Instant::now();
                let (display, report) = if worker == 0 {
                    render_preview_worker_frame(&doc, requested, 4, &|| false).unwrap_or_else(
                        |error| panic!("varying-PTS Timeline frame {frame_index}: {error}"),
                    )
                } else {
                    workflows_ui::render_node_canvas_preview_frame(
                        &doc,
                        requested,
                        4,
                        [
                            doc.composition().width.div_ceil(4),
                            doc.composition().height.div_ceil(4),
                        ],
                        &|| false,
                    )
                    .unwrap_or_else(|error| {
                        panic!("varying-PTS NodeCanvas frame {frame_index}: {error}")
                    })
                };
                let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
                assert_eq!((display.width(), display.height()), (160, 90));
                assert_eq!(report.telemetry.display_extent, [160, 90]);
                assert!(report.telemetry.source.video_decode_calls > 0);
                assert!(report.telemetry.source.decoded_video_bytes > 0);
                assert_eq!(report.telemetry.gpu_pass_timestamp_status, "enabled");
                assert!(!report.telemetry.gpu_pass_timings.is_empty());
                let cpu_pixels = render::cpu_pixel_path_counters();
                assert_eq!(cpu_pixels, render::CpuPixelPathCounters::default());
                let cpu_workers = aetherflow_headless::plugin_api::cpu_effect_worker_stats();
                assert_eq!(
                    (
                        cpu_workers.successful_starts,
                        cpu_workers.successful_requests
                    ),
                    (0, 0)
                );
                worker_runs.push(serde_json::json!({
                    "worker": worker_name,
                    "sequence_index": frame_index,
                    "source_frame_index": source_frame_index,
                    "requested_pts": requested,
                    "source_raw_fnv64": request["raw_source_fnv64"],
                    "wall_ms": wall_ms,
                    "telemetry": report.telemetry,
                    "cpu_pixels": {
                        "reference_render_calls": cpu_pixels.reference_render_calls,
                        "precision_image_calls": cpu_pixels.precision_image_calls,
                        "rgba8_pack_calls": cpu_pixels.rgba8_pack_calls,
                        "image_export_calls": cpu_pixels.image_export_calls,
                    },
                    "cpu_effect_workers": {
                        "successful_starts": cpu_workers.successful_starts,
                        "successful_requests": cpu_workers.successful_requests,
                    },
                }));
            }
        }
        assert_eq!(doc.serialize().unwrap(), original_bytes);
        assert_eq!(source.serialize().unwrap(), source_serialized);
        let output = std::env::var_os("AFS_PREVIEW_VIDEO_SEQUENCE_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(
                    "out/perf-audit-2026-10-08/preview-workers/varying-pts-playback.json",
                )
            });
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let profile = serde_json::json!({
            "schema": 1,
            "scope": "10 distinct source PTS and changing Motion.mp4 content through production Timeline and NodeCanvas at Quarter quality; preflight identities are outside worker measurements",
            "project_path": project_path,
            "project_bytes": project_bytes.len(),
            "project_bytes_fnv64": fnv64(&project_bytes),
            "project_serialized_fnv64": source_hash,
            "video_path": video_path,
            "video_file_fnv64": fnv64(&std::fs::read(&video_path).unwrap()),
            "target_extent": [160, 90],
            "requested_frames": requests,
            "distinct_source_pts": distinct_pts,
            "distinct_content_hashes": distinct_content,
            "worker_runs": worker_runs,
            "enabled_gpu_packages": enabled_gpu_packages,
            "timing_scope": "worker telemetry queue interval plus pass timestamps; queue interval includes CPU submission gaps; no process-cold claim",
        });
        std::fs::write(&output, serde_json::to_vec_pretty(&profile).unwrap()).unwrap();
        println!("varying PTS playback profile: {}", output.display());
    }

    #[test]
    #[ignore = "native Timeline and NodeCanvas profile of the immutable recovery project"]
    fn native_recovery_project_preview_workers_hd_uhd_full_half_quarter_profile() {
        use std::{sync::Mutex, time::Instant};

        static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());
        let _lock = GPU_TEST_LOCK.lock().unwrap();
        let _gpu = aetherflow_headless::gpu_context::shared().expect("native GPU");
        unsafe { std::env::set_var("AFS_PREVIEW_GPU_TIMESTAMPS", "1") };
        let (_plugins, enabled_gpu_packages) = enable_recovery_preview_gpu_plugins();
        let project_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("out/perf-audit-2026-10-06/Firstmotionstudy-recovery.afp");
        let project_bytes = std::fs::read(&project_path).expect("immutable recovery project");
        let mut source = storage::open(&project_path).expect("parse recovery project");
        source.active_composition = Some("comp-001".into());
        let source_bytes = source.serialize().expect("serialize source project");
        let source_hash = fnv64(&source_bytes);
        let source_assets = source
            .assets
            .iter()
            .map(|asset| {
                serde_json::json!({
                    "id": asset.id.clone(),
                    "kind": asset.kind.clone(),
                    "size": asset.size,
                    "has_file_path": asset.path.is_some(),
                })
            })
            .collect::<Vec<_>>();
        let fps = source.composition().fps;
        let time = Time::new(38 * fps.den as i64, fps.num as i64).expect("frame 38 time");
        let mut cases = Vec::new();
        for (width, height) in [(1920, 1080), (3840, 2160)] {
            let doc = scaled_recovery_preview_document(&source, width, height);
            let serialized = doc.serialize().expect("serialize scaled project copy");
            let document_hash = fnv64(&serialized);
            for (worker_name, worker) in [("timeline", 0u8), ("node_canvas", 1u8)] {
                for divisor in [1u32, 2, 4] {
                    let expected = [width.div_ceil(divisor), height.div_ceil(divisor)];
                    let mut samples = Vec::new();
                    let mut measured_wall_ms = Vec::with_capacity(10);
                    for phase in ["first_request", "warmup", "measured"] {
                        let count = match phase {
                            "first_request" => 1,
                            "warmup" => 3,
                            _ => 10,
                        };
                        for sample in 0..count {
                            render::reset_cpu_pixel_path_counters();
                            aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
                            let started = Instant::now();
                            let (display, report) = if worker == 0 {
                                render_preview_worker_frame(&doc, time, divisor, &|| false)
                                    .unwrap_or_else(|error| {
                                        panic!(
                                            "recovery Timeline worker at {width}x{height}/{divisor}: {error}"
                                        )
                                    })
                            } else {
                                workflows_ui::render_node_canvas_preview_frame(
                                    &doc,
                                    time,
                                    divisor,
                                    [
                                        doc.composition().width.div_ceil(divisor.max(1)),
                                        doc.composition().height.div_ceil(divisor.max(1)),
                                    ],
                                    &|| false,
                                )
                                .unwrap_or_else(|error| {
                                    panic!(
                                        "recovery NodeCanvas worker at {width}x{height}/{divisor}: {error}"
                                    )
                                })
                            };
                            let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
                            if phase == "measured" {
                                measured_wall_ms.push(wall_ms);
                            }
                            assert_eq!([display.width(), display.height()], expected);
                            assert_eq!(report.telemetry.target_extent, expected);
                            assert_eq!(report.telemetry.display_extent, expected);
                            assert!(
                                !report.telemetry.effect_dispatches.is_empty(),
                                "recovery source effects should dispatch on {worker_name}: {:?}",
                                report.telemetry
                            );
                            assert!(
                                report
                                    .telemetry
                                    .effect_dispatches
                                    .iter()
                                    .any(|dispatch| { dispatch.extent == expected }),
                                "no effect dispatch at {expected:?}: {:?}",
                                report.telemetry.effect_dispatches
                            );
                            let cpu_pixels = render::cpu_pixel_path_counters();
                            let cpu_workers =
                                aetherflow_headless::plugin_api::cpu_effect_worker_stats();
                            assert_eq!(cpu_pixels, render::CpuPixelPathCounters::default());
                            assert_eq!(
                                (
                                    cpu_workers.successful_starts,
                                    cpu_workers.successful_requests
                                ),
                                (0, 0)
                            );
                            samples.push(serde_json::json!({
                                "phase": phase,
                                "sample": sample,
                                "wall_ms": wall_ms,
                                "worker_status": report.status,
                                "telemetry": report.telemetry,
                                "cpu_pixels": {
                                    "reference_render_calls": cpu_pixels.reference_render_calls,
                                    "precision_image_calls": cpu_pixels.precision_image_calls,
                                    "rgba8_pack_calls": cpu_pixels.rgba8_pack_calls,
                                    "image_export_calls": cpu_pixels.image_export_calls,
                                },
                                "cpu_effect_workers": {
                                    "successful_starts": cpu_workers.successful_starts,
                                    "successful_requests": cpu_workers.successful_requests,
                                },
                            }));
                        }
                    }
                    measured_wall_ms.sort_by(f64::total_cmp);
                    let mean_ms = measured_wall_ms.iter().sum::<f64>() / 10.0;
                    let median_ms = (measured_wall_ms[4] + measured_wall_ms[5]) * 0.5;
                    let source_ids = doc
                        .composition()
                        .layers
                        .iter()
                        .map(|layer| layer.id.clone())
                        .collect::<Vec<_>>();
                    cases.push(serde_json::json!({
                        "worker": worker_name,
                        "authored_project_composition": "comp-001",
                        "source_composition_extent": [640, 360],
                        "scaled_variant_extent": [width, height],
                        "target_extent": expected,
                        "divisor": divisor,
                        "source_document_hash_fnv64": document_hash,
                        "original_document_hash_fnv64": source_hash,
                        "project_file_hash_fnv64": fnv64(&project_bytes),
                        "project_input_bytes": project_bytes.len(),
                        "layer_ids_preserved": source_ids,
                        "first_request_scope": "first request for this case after GPU context and package registration; not process-cold",
                        "warmups": 3,
                        "measured_samples": 10,
                        "measured_wall_ms": {"mean":mean_ms,"median":median_ms,"max":measured_wall_ms[9],"samples":measured_wall_ms},
                        "samples": samples,
                        "resident_accounting": "per-frame RGBA32F and display-byte logical lower bounds only; source assets, intermediate buffers, driver allocations, and whole-process peak residency are not measured",
                    }));
                    assert_eq!(source.serialize().unwrap(), source_bytes);
                    assert_eq!(doc.serialize().unwrap(), serialized);
                }
            }
        }
        let context = aetherflow_headless::gpu_context::shared().unwrap();
        let report = serde_json::json!({
            "schema": 1,
            "benchmark": "actual immutable recovery project through production Timeline and NodeCanvas workers; HD/UHD are dimension-scaled in-memory copies",
            "project_path": project_path,
            "source_project_hash_fnv64": fnv64(&project_bytes),
            "source_assets": source_assets,
            "asset_scope": "this recovery project contains solid assets only; no raster decode, source resizing, or video upload work is represented",
            "adapter": format!("{:?}", context.adapter_info),
            "adapter_features": format!("{:?}", context.adapter_features),
            "device_features": format!("{:?}", context.device_features),
            "enabled_gpu_packages": enabled_gpu_packages,
            "timestamp_scope": "opt-in pair of queue timestamps brackets the full worker interval including possible CPU submission gaps; not per-kernel timing",
            "sample_plan": {"first_request":1,"warmups":3,"measured":10},
            "cases": cases,
        });
        let path = std::env::var_os("AFS_PREVIEW_RECOVERY_BENCH_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(
                "out/perf-audit-2026-10-08/preview-workers/recovery-hd-uhd-full-half-quarter.json"
            )
            });
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
        println!("recovery preview worker profile: {}", path.display());
    }

    #[test]
    #[ignore = "native HD/UHD Timeline and NodeCanvas performance profile"]
    fn native_preview_workers_hd_uhd_full_half_quarter_profile() {
        use std::{sync::Mutex, time::Instant};

        static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());
        let _lock = GPU_TEST_LOCK.lock().unwrap();
        let _gpu = aetherflow_headless::gpu_context::shared().expect("native GPU");
        unsafe { std::env::set_var("AFS_PREVIEW_GPU_TIMESTAMPS", "1") };
        let time = Time::new(1, 2).unwrap();
        let mut case_reports = Vec::new();
        for (width, height) in [(1920, 1080), (3840, 2160)] {
            let doc = preview_graph_document(width, height);
            let serialized = doc.serialize().unwrap();
            let doc_hash = fnv64(&serialized);
            for (worker_name, worker) in [("timeline", 0u8), ("node_canvas", 1u8)] {
                for divisor in [1u32, 2, 4] {
                    let expected = [width.div_ceil(divisor), height.div_ceil(divisor)];
                    let mut samples = Vec::<serde_json::Value>::new();
                    let mut measured_wall_ms = Vec::with_capacity(10);
                    for phase in ["cold", "warmup", "measured"] {
                        let count = match phase {
                            "cold" => 1,
                            "warmup" => 3,
                            _ => 10,
                        };
                        for sample in 0..count {
                            render::reset_cpu_pixel_path_counters();
                            aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
                            aetherflow_headless::gpu_graph_ops::clear_dispatch_reports();
                            aetherflow_headless::gpu_compositor::clear_canvas_extent_reports();
                            let started = Instant::now();
                            let (display, report) = if worker == 0 {
                                render_preview_worker_frame(&doc, time, divisor, &|| false).unwrap()
                            } else {
                                workflows_ui::render_node_canvas_preview_frame(
                                    &doc,
                                    time,
                                    divisor,
                                    [
                                        doc.composition().width.div_ceil(divisor.max(1)),
                                        doc.composition().height.div_ceil(divisor.max(1)),
                                    ],
                                    &|| false,
                                )
                                .unwrap()
                            };
                            let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
                            if phase == "measured" {
                                measured_wall_ms.push(wall_ms);
                            }
                            assert_eq!([display.width(), display.height()], expected);
                            let graph = &report.telemetry.graph_dispatches;
                            let canvases = &report.telemetry.canvas_extents;
                            let cpu_pixels = render::cpu_pixel_path_counters();
                            let cpu_workers =
                                aetherflow_headless::plugin_api::cpu_effect_worker_stats();
                            assert_eq!(
                                cpu_pixels,
                                render::CpuPixelPathCounters::default(),
                                "preview worker entered a CPU pixel path: {cpu_pixels:?}"
                            );
                            assert_eq!(
                                (
                                    cpu_workers.successful_starts,
                                    cpu_workers.successful_requests
                                ),
                                (0, 0),
                                "preview worker started CPU effect workers: {cpu_workers:?}"
                            );
                            assert!(
                                graph
                                    .iter()
                                    .any(|item| [item.width, item.height] == expected),
                                "{worker_name} {width}x{height} q{divisor} graph target missing: {graph:?}; {}",
                                report.status
                            );
                            samples.push(serde_json::json!({
                                "phase": phase,
                                "sample": sample,
                                "wall_ms": wall_ms,
                                "worker_report": report.status,
                                "worker_telemetry": report.telemetry,
                                "cpu_pixel_counters": {
                                    "reference_render_calls": cpu_pixels.reference_render_calls,
                                    "precision_image_calls": cpu_pixels.precision_image_calls,
                                    "rgba8_pack_calls": cpu_pixels.rgba8_pack_calls,
                                    "image_export_calls": cpu_pixels.image_export_calls,
                                },
                                "cpu_effect_workers": {
                                    "starts": cpu_workers.successful_starts,
                                    "requests": cpu_workers.successful_requests,
                                },
                                "graph_dispatches": graph,
                                "canvas_extents": canvases,
                                "display_extent": expected,
                            }));
                        }
                    }
                    measured_wall_ms.sort_by(f64::total_cmp);
                    let mean_ms =
                        measured_wall_ms.iter().sum::<f64>() / measured_wall_ms.len() as f64;
                    let median_ms = (measured_wall_ms[4] + measured_wall_ms[5]) * 0.5;
                    let p95_ms = measured_wall_ms[9];
                    case_reports.push(serde_json::json!({
                        "worker": worker_name,
                        "authored_extent": [width,height],
                        "target_extent": expected,
                        "divisor": divisor,
                        "source_document_hash_fnv64": doc_hash,
                        "serialized_document_bytes": serialized.len(),
                        "first_request_scope": "first worker request for this case; device initialization is excluded and process-wide pipeline/cache state may already be warm",
                        "measured_wall_ms": {"mean":mean_ms,"median":median_ms,"p95_max_of_10":p95_ms,"samples":measured_wall_ms},
                        "samples": samples,
                        "resident_accounting": "logical RGBA32F frame + display-byte lower bounds only; decoded caches, source textures, driver allocations, and whole-process residency are not measured",
                    }));
                    assert_eq!(doc.serialize().unwrap(), serialized);
                }
            }
        }
        let context = aetherflow_headless::gpu_context::shared().unwrap();
        let report = serde_json::json!({
            "schema": 1,
            "adapter": format!("{:?}", context.adapter_info),
            "adapter_features": format!("{:?}", context.adapter_features),
            "device_features": format!("{:?}", context.device_features),
            "queue_timestamp_status": context.queue_timestamp_status(),
            "timestamp_scope": "two encoder timestamps bracket the full worker queue interval, including possible CPU submission gaps; this is not per-kernel timing",
            "sample_plan": {"cold":1,"warmups":3,"measured":10},
            "cases": case_reports,
        });
        let path = std::env::var_os("AFS_PREVIEW_BENCH_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(
                    "out/perf-audit-2026-10-08/preview-workers/hd-uhd-full-half-quarter.json",
                )
            });
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
        println!("preview worker profile: {}", path.display());
    }

    fn fnv64(bytes: &[u8]) -> String {
        let hash = bytes.iter().fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        });
        format!("{hash:016x}")
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn native_main_preview_worker_keeps_graph_dispatch_at_target_extent() {
        use std::sync::Mutex;

        static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());
        let _lock = GPU_TEST_LOCK.lock().unwrap();
        let doc = preview_graph_document(17, 11);
        let serialized = doc.serialize().unwrap();
        let time = Time::new(1, 2).unwrap();

        for (divisor, expected) in [(2, [9, 6]), (4, [5, 3])] {
            aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
            render::reset_cpu_pixel_path_counters();
            let (display, backend) =
                render_preview_worker_frame(&doc, time, divisor, &|| false).unwrap();
            assert_eq!([display.width(), display.height()], expected);
            assert!(
                backend
                    .telemetry
                    .graph_dispatches
                    .iter()
                    .any(|item| { [item.width, item.height] == expected }),
                "worker telemetry should expose graph dispatch extent: {:?}; {}",
                backend.telemetry.graph_dispatches,
                backend.status
            );
            let worker = aetherflow_headless::plugin_api::cpu_effect_worker_stats();
            assert_eq!(
                (worker.successful_starts, worker.successful_requests),
                (0, 0)
            );
            assert_eq!(
                render::cpu_pixel_path_counters(),
                render::CpuPixelPathCounters::default()
            );

            aetherflow_headless::gpu_graph_ops::clear_dispatch_reports();
            aetherflow_headless::gpu_compositor::clear_canvas_extent_reports();
            aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
            render::reset_cpu_pixel_path_counters();
            let (node_display, node_report) = workflows_ui::render_node_canvas_preview_frame(
                &doc,
                time,
                divisor,
                [
                    doc.composition().width.div_ceil(divisor.max(1)),
                    doc.composition().height.div_ceil(divisor.max(1)),
                ],
                &|| false,
            )
            .unwrap();
            assert_eq!([node_display.width(), node_display.height()], expected);
            let node_graph = &node_report.telemetry.graph_dispatches;
            assert!(
                node_graph
                    .iter()
                    .any(|item| [item.width, item.height] == expected),
                "NodeCanvas worker should dispatch the target extent: {node_graph:?}; {}",
                node_report.status
            );
            assert_eq!(
                aetherflow_headless::plugin_api::cpu_effect_worker_stats().successful_starts,
                0
            );
            assert_eq!(
                render::cpu_pixel_path_counters(),
                render::CpuPixelPathCounters::default()
            );
            assert_eq!(doc.serialize().unwrap(), serialized);
        }
    }

    #[test]
    #[ignore = "requires a native wgpu device"]
    fn native_preview_registration_is_reused_and_freed_at_last_release() {
        let gpu = aetherflow_headless::gpu_context::shared().expect("native GPU context");
        let baseline = gpu.reset_gpu_resource_high_water().unwrap();
        let mut renderer = eframe::egui_wgpu::Renderer::new(
            &gpu.device,
            eframe::wgpu::TextureFormat::Rgba8Unorm,
            eframe::egui_wgpu::RendererOptions::default(),
        );
        let source = aetherflow_headless::render::Image {
            role: aetherflow_headless::render::ImageRole::Color,
            width: 1,
            height: 1,
            time: aetherflow_headless::document::Time::new(0, 24).unwrap(),
            pixels: vec![[0.25, 0.5, 0.75, 1.0]],
        };
        let frame =
            aetherflow_headless::gpu_frame::GpuFrame::upload_image(&source, 8, false).unwrap();
        let output =
            Arc::new(aetherflow_headless::gpu_display::prepare(&frame, None, &|| false).unwrap());
        let tracked_with_frame_and_display = gpu.logical_texture_usage().unwrap();
        assert_eq!(
            tracked_with_frame_and_display.current_bytes,
            baseline.tracked_textures.current_bytes + 20
        );
        let (senders, _receiver) = mpsc::sync_channel(1);
        let (_, result_receiver) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(senders, result_receiver, std::env::temp_dir());
        for _ in 0..32 {
            let mut ids = Vec::new();
            let mut make_owner = || {
                let id = renderer.register_native_texture(
                    &gpu.device,
                    output.view(),
                    eframe::wgpu::FilterMode::Linear,
                );
                renderer.update_egui_texture_from_wgpu_texture(
                    &gpu.device,
                    output.view(),
                    eframe::wgpu::FilterMode::Linear,
                    id,
                );
                assert!(renderer.texture(&id).is_some());
                ids.push(id);
                Some(NativePreviewTexture {
                    id,
                    output: output.clone(),
                })
            };
            studio.native_preview = make_owner();
            studio.native_node_preview = make_owner();
            studio.native_workflow_preview = make_owner();
            studio.native_project_preview = make_owner();
            studio.native_detail_preview = make_owner();
            studio.native_item_preview = make_owner();
            studio.native_roto_preview = make_owner();
            studio.native_tracking_preview = make_owner();
            studio.native_chroma_preview = make_owner();
            studio
                .authoring
                .comp_gizmo
                .set_preview_for_test(make_owner());

            release_native_previews(&mut renderer, studio.take_native_previews());
            for id in ids {
                assert!(
                    renderer.texture(&id).is_none(),
                    "Studio owner release must drop renderer bind group"
                );
            }
            assert_eq!(
                gpu.logical_texture_usage().unwrap().current_bytes,
                tracked_with_frame_and_display.current_bytes,
                "native renderer registrations share the retained output wrapper"
            );
        }
        drop(output);
        assert_eq!(
            gpu.logical_texture_usage().unwrap().current_bytes,
            baseline.tracked_textures.current_bytes + 16,
            "dropping the final displayed output releases only its tracked texture"
        );
        drop(frame);
        assert_eq!(
            gpu.logical_texture_usage().unwrap().current_bytes,
            baseline.tracked_textures.current_bytes,
            "dropping the final frame owner restores the logical allocation baseline"
        );
    }

    #[test]
    fn splash_input_limits_reject_before_gpu_submission() {
        const MAX_SPLASH_BYTES: usize = 8 * 1024 * 1024;

        assert!(Studio::prepare_splash_display(&[]).is_err());
        let oversized = vec![0; MAX_SPLASH_BYTES + 1];
        assert!(Studio::prepare_splash_display(&oversized).is_err());

        assert_eq!(
            Studio::validate_splash_layout(image::ColorType::Rgb8, 1330, 1182).unwrap(),
            3
        );
        assert_eq!(
            Studio::validate_splash_layout(image::ColorType::Rgba8, 1, 1).unwrap(),
            4
        );
        assert!(
            Studio::validate_splash_layout(image::ColorType::Rgba16, 1, 1)
                .unwrap_err()
                .contains("unsupported decoded layout")
        );
        assert!(
            Studio::validate_splash_layout(image::ColorType::Rgb8, 2_000_001, 1)
                .unwrap_err()
                .contains("GPU display limit")
        );
        assert!(Studio::validate_splash_layout(image::ColorType::Rgb8, 0, 1).is_err());

        assert!(
            aetherflow_headless::gpu_display::prepare_static_ui_rgba8(&[], 1, 1, 2, &|| false)
                .is_err()
        );
        assert!(aetherflow_headless::gpu_display::prepare_static_ui_rgba8(
            &[1, 2, 3],
            1,
            1,
            4,
            &|| false
        )
        .is_err());
        assert!(aetherflow_headless::gpu_display::prepare_static_ui_rgba8(
            &[1, 2, 3],
            1,
            1,
            3,
            &|| true
        )
        .is_err());
        assert!(aetherflow_headless::gpu_display::prepare_static_ui_rgba8(
            &[1, 2, 3],
            0,
            1,
            3,
            &|| false
        )
        .is_err());
        assert!(aetherflow_headless::gpu_display::prepare_static_ui_rgba8(
            &[1, 2, 3],
            2_000_001,
            1,
            3,
            &|| false
        )
        .is_err());
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn native_static_ui_premultiply_matches_egui_for_every_byte_pair() {
        let width = 256u32;
        let height = 256u32;
        let mut source = Vec::with_capacity((width * height * 4) as usize);
        for alpha in 0..=255u8 {
            for channel in 0..=255u8 {
                source.extend_from_slice(&[channel, channel, channel, alpha]);
            }
        }
        let expected_image =
            egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &source);
        let expected = expected_image
            .pixels
            .iter()
            .flat_map(|pixel| pixel.to_array())
            .collect::<Vec<_>>();
        let display = aetherflow_headless::gpu_display::prepare_static_ui_rgba8(
            &source,
            width,
            height,
            4,
            &|| false,
        )
        .unwrap();
        let context = aetherflow_headless::gpu_context::shared().unwrap();
        let bytes_per_row = width * 4;
        let padded_bytes_per_row = bytes_per_row.div_ceil(256) * 256;
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("static UI exhaustive alpha readback"),
            size: u64::from(padded_bytes_per_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: display.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let submission = context.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(10)),
            })
            .unwrap();
        rx.recv().unwrap().unwrap();
        let mapped = buffer.slice(..).get_mapped_range().unwrap();
        let mut actual = Vec::with_capacity(expected.len());
        for row in mapped
            .chunks(padded_bytes_per_row as usize)
            .take(height as usize)
        {
            actual.extend_from_slice(&row[..bytes_per_row as usize]);
        }
        let mut mismatch_count = 0usize;
        let mut first_mismatch = None;
        let mut max_delta = 0u8;
        for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
            let delta = actual.abs_diff(*expected);
            if delta != 0 {
                mismatch_count += 1;
                first_mismatch.get_or_insert((
                    index % 4,
                    index / 4 % width as usize,
                    index / (4 * width as usize),
                    *actual,
                    *expected,
                ));
                max_delta = max_delta.max(delta);
            }
        }
        assert_eq!(
            mismatch_count, 0,
            "static UI exact egui parity: max_delta={max_delta}, first={first_mismatch:?}"
        );
        drop(mapped);
        buffer.unmap();
        drop(display);
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn native_splash_assets_match_egui_alpha_and_release_both_texture_owners() {
        let context = aetherflow_headless::gpu_context::shared().expect("native GPU context");
        let baseline = context.reset_gpu_resource_high_water().unwrap();
        let assets: [(&[u8], image::ColorType); 2] = [
            (
                include_bytes!("../../assets/aetherflow-splash.png"),
                image::ColorType::Rgb8,
            ),
            (
                include_bytes!("../../assets/aetherflow-logo.png"),
                image::ColorType::Rgba8,
            ),
        ];
        let mut outputs = Vec::new();
        let mut oracle_bytes = Vec::new();
        let mut first_prepare_ms = Vec::new();
        let mut warm_prepare_ms = Vec::new();
        for (encoded, expected_layout) in assets {
            let encoded_before = encoded.to_vec();
            let decoded = image::load_from_memory(encoded).unwrap();
            assert_eq!(decoded.color(), expected_layout);
            let rgba = decoded.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let oracle = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            oracle_bytes.push(
                oracle
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_array())
                    .collect::<Vec<_>>(),
            );
            let first_started = Instant::now();
            let display = Studio::prepare_splash_display(encoded).unwrap();
            first_prepare_ms.push(first_started.elapsed().as_secs_f64() * 1_000.);
            assert_eq!(display.width(), rgba.width());
            assert_eq!(display.height(), rgba.height());
            assert_eq!(
                encoded,
                encoded_before.as_slice(),
                "PNG source bytes stay unchanged"
            );
            let mut warm = Vec::new();
            for _ in 0..3 {
                let started = Instant::now();
                let repeated = Studio::prepare_splash_display(encoded).unwrap();
                warm.push(started.elapsed().as_secs_f64() * 1_000.);
                assert_eq!(repeated.width(), display.width());
                assert_eq!(repeated.height(), display.height());
            }
            warm.sort_by(f64::total_cmp);
            warm_prepare_ms.push(warm[1]);
            outputs.push(display);
        }
        eprintln!(
            "splash GPU display preparation ms: first per asset={first_prepare_ms:?}; warm median of 3 per asset={warm_prepare_ms:?}"
        );
        let logo_source = image::load_from_memory(assets[1].0).unwrap().to_rgba8();
        let distinct_alpha = logo_source
            .pixels()
            .map(|pixel| pixel.0[3])
            .collect::<std::collections::BTreeSet<_>>();
        assert!(distinct_alpha.contains(&0));
        assert!(distinct_alpha.contains(&255));
        assert!(distinct_alpha.len() > 2);

        let mut renderer = eframe::egui_wgpu::Renderer::new(
            &context.device,
            eframe::wgpu::TextureFormat::Rgba8Unorm,
            eframe::egui_wgpu::RendererOptions::default(),
        );
        let ids = outputs
            .iter()
            .map(|output| {
                renderer.register_native_texture(
                    &context.device,
                    output.view(),
                    eframe::wgpu::FilterMode::Linear,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 2);
        assert!(ids.iter().all(|id| renderer.texture(id).is_some()));
        let (senders, _receiver) = mpsc::sync_channel(1);
        let (_, result_receiver) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(senders, result_receiver, std::env::temp_dir());
        studio.splash_texture = Some(NativePreviewTexture {
            id: ids[0],
            output: outputs.remove(0),
        });
        studio.splash_logo = Some(NativePreviewTexture {
            id: ids[1],
            output: outputs.remove(0),
        });
        let tracked_with_splash = context.logical_texture_usage().unwrap();
        assert!(tracked_with_splash.current_bytes > baseline.tracked_textures.current_bytes);

        for (owner, expected) in [studio.splash_texture.as_ref(), studio.splash_logo.as_ref()]
            .into_iter()
            .zip(oracle_bytes)
        {
            let display = &owner.unwrap().output;
            let bytes_per_row = display.width() * 4;
            let padded_bytes_per_row = bytes_per_row.div_ceil(256) * 256;
            let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("splash display oracle readback"),
                size: u64::from(padded_bytes_per_row) * u64::from(display.height()),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder = context.device.create_command_encoder(&Default::default());
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: display.texture(),
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_bytes_per_row),
                        rows_per_image: Some(display.height()),
                    },
                },
                wgpu::Extent3d {
                    width: display.width(),
                    height: display.height(),
                    depth_or_array_layers: 1,
                },
            );
            let submission = context.queue.submit([encoder.finish()]);
            let (tx, rx) = mpsc::channel();
            buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = tx.send(result);
                });
            context
                .device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: Some(Duration::from_secs(10)),
                })
                .unwrap();
            rx.recv().unwrap().unwrap();
            let mapped = buffer.slice(..).get_mapped_range().unwrap();
            let mut actual = Vec::with_capacity(expected.len());
            for row in mapped
                .chunks(padded_bytes_per_row as usize)
                .take(display.height() as usize)
            {
                actual.extend_from_slice(&row[..bytes_per_row as usize]);
            }
            let mut mismatch_count = 0usize;
            let mut first_mismatch = None;
            let mut max_delta = 0u8;
            for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
                let delta = actual.abs_diff(*expected);
                if delta != 0 {
                    mismatch_count += 1;
                    first_mismatch.get_or_insert((
                        index % 4,
                        index / 4 % display.width() as usize,
                        index / (4 * display.width() as usize),
                        *actual,
                        *expected,
                    ));
                    max_delta = max_delta.max(delta);
                }
            }
            assert_eq!(mismatch_count, 0, "native GPU splash exact egui parity: max_delta={max_delta}, first={first_mismatch:?}");
            drop(mapped);
            buffer.unmap();
        }

        let texture_ids = studio
            .take_native_previews()
            .into_iter()
            .flatten()
            .map(|preview| preview.id)
            .collect::<Vec<_>>();
        assert_eq!(texture_ids.len(), 2);
        for id in &texture_ids {
            renderer.free_texture(id);
            assert!(renderer.texture(id).is_none());
        }
        assert_eq!(
            context.logical_texture_usage().unwrap().current_bytes,
            baseline.tracked_textures.current_bytes,
            "both splash display textures release their GPU leases"
        );

        // Recreate both resident displays and register them again, matching
        // the explicit preview-cache reset and subsequent lazy startup path.
        let mut reused_ids = Vec::new();
        for encoded in assets.map(|(bytes, _)| bytes) {
            let output = Studio::prepare_splash_display(encoded).unwrap();
            let id = renderer.register_native_texture(
                &context.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            );
            reused_ids.push(id);
            if reused_ids.len() == 1 {
                studio.splash_texture = Some(NativePreviewTexture { id, output });
            } else {
                studio.splash_logo = Some(NativePreviewTexture { id, output });
            }
        }
        assert!(reused_ids.iter().all(|id| renderer.texture(id).is_some()));
        let owners = studio
            .take_native_previews()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        assert_eq!(owners.len(), 2);
        for owner in owners {
            renderer.free_texture(&owner.id);
        }
        assert!(reused_ids.iter().all(|id| renderer.texture(id).is_none()));
        assert_eq!(
            context.logical_texture_usage().unwrap().current_bytes,
            baseline.tracked_textures.current_bytes,
            "reset and reuse cycle releases both reloaded splash leases"
        );
    }

    #[test]
    fn render_queue_replaces_pending_slots_and_prioritizes_foreground() {
        let epochs = RenderEpochs::default();
        let (senders, receiver) = render_queue(epochs.clone());
        let ticket = epochs.ticket();
        assert!(senders.try_send(queued_render(3, RenderPriority::Background, ticket)));
        assert!(senders.try_send(queued_render(4, RenderPriority::Foreground, ticket)));
        assert!(senders.try_send(queued_render(5, RenderPriority::Foreground, ticket)));

        assert_eq!(receiver.recv().unwrap().frame, 5);
        assert_eq!(receiver.recv().unwrap().frame, 3);
    }

    #[test]
    fn dropping_last_render_sender_closes_idle_worker_queue() {
        let epochs = RenderEpochs::default();
        let (senders, receiver) = render_queue(epochs.clone());
        let ticket = epochs.ticket();
        assert!(senders.try_send(queued_render(7, RenderPriority::Background, ticket)));
        drop(senders);
        assert!(receiver.recv().is_none());
    }

    #[test]
    fn concurrent_last_sender_drops_close_the_worker_queue() {
        let (senders, receiver) = render_queue(RenderEpochs::default());
        let other = senders.clone();
        let final_sender = senders.clone();
        drop(senders);
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let first_barrier = barrier.clone();
        let first = std::thread::spawn(move || {
            first_barrier.wait();
            drop(other);
        });
        let second_barrier = barrier.clone();
        let second = std::thread::spawn(move || {
            second_barrier.wait();
            // This races the other final drop, exercising the explicit sender
            // count rather than inferring liveness from Arc references.
            drop(final_sender);
        });
        first.join().unwrap();
        second.join().unwrap();
        assert!(receiver.recv().is_none());
    }

    #[test]
    fn completed_foreground_result_is_delivered_before_retained_warm_frame() {
        let (sender, receiver) = render_result_queue();
        let ticket = RenderTicket {
            scope_epoch: 1,
            foreground_epoch: 2,
        };
        assert!(sender.send(completed_render(8, RenderPriority::Background, ticket)));
        assert!(sender.send(completed_render(12, RenderPriority::Foreground, ticket)));
        assert_eq!(receiver.try_recv().unwrap().frame, 12);
        assert_eq!(receiver.try_recv().unwrap().frame, 8);
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }

    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.sync_fields();
        studio
    }

    #[test]
    fn creation_dialogs_draft_before_mutating_the_document() {
        let mut studio = studio();
        let ctx = egui::Context::default();
        let original = studio.session.snapshot();

        studio.dispatch("add", &ctx);
        let draft = studio.solid_draft.take().expect("solid draft");
        assert_eq!(
            draft.size[0],
            f64::from(original.document.composition().width)
        );
        assert_eq!(
            draft.size[1],
            f64::from(original.document.composition().height)
        );
        assert_eq!(studio.session.revision(), original.revision);

        studio.dispatch("new_comp", &ctx);
        let mut draft = studio.settings.take().expect("composition draft");
        assert_eq!(studio.session.revision(), original.revision);
        draft.name = "Portrait Test".into();
        draft.width = 1080;
        draft.height = 1920;
        draft.fps = Time::new(30000, 1001).unwrap();
        draft.seconds = 2.;
        studio.commit_composition_dialog(&draft).unwrap();
        let created = studio.session.snapshot();
        let comp = created.document.composition();
        assert_eq!(
            created.document.compositions.len(),
            original.document.compositions.len() + 1
        );
        assert_eq!(comp.name, "Portrait Test");
        assert_eq!((comp.width, comp.height), (1080, 1920));
        assert_eq!(comp.fps, draft.fps);
        assert_eq!(comp.duration, Time::new(2, 1).unwrap());
        assert!(comp.layers.is_empty());
        assert_eq!(studio.project_selection, comp.id);

        studio.dispatch("adjustment", &ctx);
        let project = studio.session.snapshot().document;
        assert_eq!(project.composition().layers[0].kind, "adjustment");
        assert_eq!(
            project.composition().layer_order[0],
            project.composition().layers[0].id
        );
    }

    #[test]
    fn named_mask_opacity_key_dialog_displays_percent_and_roundtrips_undo() {
        let mut studio = studio();
        let mut document = editor::blank();
        for feature in [
            "shape-masks.v1",
            aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
            aetherflow_headless::mask_animation::FEATURE_ANIMATED,
        ] {
            editor::feature(&mut document, feature);
        }
        let layer = &mut document.composition_mut().layers[0];
        let layer_id = layer.id.clone();
        layer.masks.push(aetherflow_headless::document::Mask {
            id: Some("mask-dialog-test".into()),
            name: Some("Subject Matte".into()),
            shape: aetherflow_headless::document::Shape {
                kind: "rectangle".into(),
                points: vec![[0., 0.], [20., 20.]],
            },
            inverted: false,
            enabled: true,
            mode: "add".into(),
            opacity: 0.42,
            feather: 0.,
            expansion: 0.,
        });
        let property = aetherflow_headless::mask_animation::property("mask-dialog-test", "opacity");
        let key_time = Time::new(0, 1).unwrap();
        layer.tracks.push(aetherflow_headless::document::Track {
            property: property.clone(),
            interpolation: "linear".into(),
            keys: vec![aetherflow_headless::document::Key {
                time: key_time,
                value: serde_json::json!(0.42),
                tangents: None,
            }],
        });
        document.validate().unwrap();
        studio.replace_project(document);
        let snapshot = studio.session.snapshot();
        assert_eq!(
            mask_key_title(&snapshot.document, &layer_id, &property).as_deref(),
            Some("Subject Matte · Opacity")
        );
        assert_eq!(mask_key_bounds(&property), Some((0.0, 100.0, "%")));
        assert_eq!(mask_key_display_value(&property, 0.42), Some(42.0));
        assert_eq!(mask_key_value_from_display(&property, 55.0), Some(0.55));
        assert_eq!(
            mask_key_bounds(&aetherflow_headless::mask_animation::property(
                "mask-dialog-test",
                "feather"
            )),
            Some((0.0, 500.0, " px"))
        );
        assert_eq!(
            mask_key_bounds(&aetherflow_headless::mask_animation::property(
                "mask-dialog-test",
                "expansion"
            )),
            Some((-500.0, 500.0, " px"))
        );

        studio.key_editor = Some(KeyDraft {
            layer: layer_id,
            target: key_selection::TrackTarget::Layer,
            property: property.clone(),
            original_time: key_time,
            original_frame: 0.0,
            frame: 0.0,
            position: [0.0; 2],
            opacity: mask_key_value_from_display(&property, 55.0).unwrap(),
            session_id: snapshot.session_id,
            revision: snapshot.revision,
            error: String::new(),
        });
        let ctx = egui::Context::default();
        let screen_rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(520., 280.));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            |ctx| studio.key_editor_ui(ctx),
        );
        output.textures_delta.clear();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            |ctx| studio.key_editor_ui(ctx),
        );
        let texts: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        let apply_center = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Apply key" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap();
        output.textures_delta.clear();
        assert!(
            texts
                .iter()
                .any(|text| text == "Edit Subject Matte · Opacity key"),
            "{texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|text| text.contains("Subject Matte · Opacity (%)")),
            "{texts:?}"
        );
        let mut pressed = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    egui::Event::PointerMoved(apply_center),
                    egui::Event::PointerButton {
                        pos: apply_center,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::default(),
                    },
                ],
                ..Default::default()
            },
            |ctx| studio.key_editor_ui(ctx),
        );
        pressed.textures_delta.clear();
        let mut released = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![egui::Event::PointerButton {
                    pos: apply_center,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }],
                ..Default::default()
            },
            |ctx| studio.key_editor_ui(ctx),
        );
        released.textures_delta.clear();
        let keyed = studio.session.snapshot();
        let track = keyed.document.composition().layers[0]
            .tracks
            .iter()
            .find(|track| track.property == property)
            .unwrap();
        assert_eq!(track.keys[0].value, serde_json::json!(0.55));
        studio.session.undo(studio.session.revision()).unwrap();
        let undone = studio.session.snapshot();
        assert_eq!(
            undone.document.composition().layers[0]
                .tracks
                .iter()
                .find(|track| track.property == property)
                .unwrap()
                .keys[0]
                .value,
            serde_json::json!(0.42)
        );
    }

    #[test]
    fn work_area_extension_reuses_frames_and_requests_only_missing_ones() {
        let (tx, requests) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let ctx = egui::Context::default();
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let doc = studio.session.shared_document();
        studio.set_work_area(&doc, 0, 1);
        studio.request_render(&ctx);
        let old = requests.try_recv().unwrap();
        for frame in 0..=1 {
            studio.preview_cache.insert(
                frame,
                ctx.load_texture(
                    "cached work area",
                    egui::ColorImage::filled([1, 1], Color32::WHITE),
                    Default::default(),
                ),
            );
        }
        let doc = studio.session.shared_document();
        studio.set_work_area(&doc, 0, 4);
        studio.request_render(&ctx);
        assert_eq!(studio.preview_cache.cached_frames(), vec![0, 1]);
        assert!(!studio.render_epochs.is_work_current(old.ticket));
        assert_eq!(requests.try_recv().unwrap().frame, 2);

        let mut edited = studio.session.document().clone();
        edited.composition_mut().layers[0].visible = false;
        studio.apply(vec![Command::ReplaceDocument { document: edited }]);
        studio.request_render(&ctx);
        assert!(studio.preview_cache.cached_frames().is_empty());
        assert_eq!(requests.try_recv().unwrap().frame, 0);
    }

    #[test]
    fn cached_preview_hit_does_not_queue_a_duplicate_render() {
        let (tx, requests) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let context = egui::Context::default();
        let snapshot = studio.session.snapshot();
        studio.preview_editor = studio.editor_view();
        studio.frame = 0;
        let mib = studio.ux.prefs.preview_cache_mib.clamp(256, 8192);
        studio.preview_cache.set_budget(mib);
        studio
            .preview_cache
            .reset_scope((snapshot.session_id, snapshot.revision));
        studio.preview_cache.warming = false;
        let image = egui::ColorImage::new([1, 1], vec![Color32::WHITE]);
        studio.preview_cache.insert(
            0,
            context.load_texture("cached-hit", image, egui::TextureOptions::LINEAR),
        );
        assert!(studio.preview_cache.get(0).is_some());
        assert_eq!(
            studio.preview_cache.scope,
            Some((snapshot.session_id, snapshot.revision))
        );
        assert_eq!(
            studio.preview_divisor,
            preview::divisor(studio.ux.prefs.preview_divisor)
        );
        assert_eq!(studio.preview_editor, studio.editor_view());
        assert!(!studio.preview_cache.warming);
        assert!(matches!(
            requests.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));

        studio.request_render_with_snapshot(
            &context,
            &snapshot.document,
            (snapshot.session_id, snapshot.revision),
        );
        assert!(matches!(
            requests.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }

    #[test]
    fn node_view_cancels_implicit_timeline_work_and_keeps_stale_output_cache_only() {
        let (tx, requests) = mpsc::sync_channel(1);
        let (results, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let context = egui::Context::default();
        let snapshot = studio.session.snapshot();
        studio.frame = 1;
        studio
            .preview_cache
            .set_budget(studio.ux.prefs.preview_cache_mib);
        studio
            .preview_cache
            .reset_scope((snapshot.session_id, snapshot.revision));
        studio.preview_cache.warming = true;
        studio.preview_cache.insert(
            0,
            context.load_texture(
                "timeline-cache-before-node-view",
                egui::ColorImage::new([1, 1], vec![Color32::WHITE]),
                egui::TextureOptions::LINEAR,
            ),
        );

        studio.request_render_with_snapshot(
            &context,
            &snapshot.document,
            (snapshot.session_id, snapshot.revision),
        );
        let old_request = requests.try_recv().unwrap();
        assert_eq!(old_request.priority, RenderPriority::Foreground);
        assert!(studio.render_epochs.is_work_current(old_request.ticket));

        studio.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::NodeEditor;
        studio.status = "Keep current status".into();
        studio.backend = "Keep current backend".into();
        let mut stale_ready =
            completed_render(old_request.frame, old_request.priority, old_request.ticket);
        stale_ready.session = old_request.session;
        stale_ready.revision = old_request.revision;
        stale_ready.generation = old_request.generation;
        stale_ready.divisor = old_request.divisor;
        stale_ready.view = old_request.view.clone();
        stale_ready.started = old_request.started;
        results.send(stale_ready).unwrap();

        studio.request_render_with_snapshot(
            &context,
            &snapshot.document,
            (snapshot.session_id, snapshot.revision),
        );
        assert!(studio.timeline_route_gate.is_suppressed());
        assert!(!studio.render_epochs.is_work_current(old_request.ticket));
        assert!(studio.preview_cache.contains(0));
        assert!(studio.preview_cache.contains(1));
        assert!(studio.shown.is_none());
        assert!(studio.texture.is_none());
        assert!(studio.latencies.is_empty());
        assert_eq!(studio.backend, "Keep current backend");
        assert_eq!(studio.status, "Keep current status");
        assert_eq!(
            studio.preview_cache.scope,
            Some((snapshot.session_id, snapshot.revision))
        );
        assert!(matches!(
            requests.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));

        results
            .send(failed_render(&old_request, "stale hidden Timeline error"))
            .unwrap();
        studio.request_render_with_snapshot(
            &context,
            &snapshot.document,
            (snapshot.session_id, snapshot.revision),
        );
        assert_eq!(studio.status, "Keep current status");
        assert!(studio.failed_preview.is_none());
        assert!(matches!(
            requests.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));

        studio.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::Timeline;
        studio.frame = 2;
        studio.request_render_with_snapshot(
            &context,
            &snapshot.document,
            (snapshot.session_id, snapshot.revision),
        );
        assert!(!studio.timeline_route_gate.is_suppressed());
        assert_eq!(requests.try_recv().unwrap().frame, 2);
    }

    #[test]
    fn node_view_preserves_explicit_timeline_play_and_ram_fill_requests() {
        let context = egui::Context::default();

        let (tx, requests) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut playing = Studio::from_parts(tx, rx, std::env::temp_dir());
        let snapshot = playing.session.snapshot();
        playing.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::NodeEditor;
        playing.playing = true;
        playing.request_render_with_snapshot(
            &context,
            &snapshot.document,
            (snapshot.session_id, snapshot.revision),
        );
        assert!(!playing.timeline_route_gate.is_suppressed());
        assert_eq!(
            requests.try_recv().unwrap().priority,
            RenderPriority::Foreground
        );

        let (tx, requests) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut filling = Studio::from_parts(tx, rx, std::env::temp_dir());
        let snapshot = filling.session.snapshot();
        filling.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::NodeEditor;
        filling
            .preview_cache
            .set_budget(filling.ux.prefs.preview_cache_mib);
        filling
            .preview_cache
            .reset_scope((snapshot.session_id, snapshot.revision));
        filling.preview_cache.insert(
            0,
            context.load_texture(
                "node-view-explicit-fill-current-frame",
                egui::ColorImage::new([1, 1], vec![Color32::WHITE]),
                egui::TextureOptions::LINEAR,
            ),
        );
        filling.cache_intent = preview::CacheIntent::RamFillAndPlay { first: 0, last: 3 };
        filling.cache_cursor = 1;
        filling.request_render_with_snapshot(
            &context,
            &snapshot.document,
            (snapshot.session_id, snapshot.revision),
        );
        assert!(!filling.timeline_route_gate.is_suppressed());
        let fill_request = requests.try_recv().unwrap();
        assert_eq!(fill_request.frame, 1);
        assert_eq!(fill_request.priority, RenderPriority::Background);
    }

    #[test]
    fn failed_preview_is_terminal_for_its_ticket_until_explicit_retry() {
        let (tx, requests) = mpsc::sync_channel(1);
        let (results, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let context = egui::Context::default();
        let snapshot = studio.session.snapshot();

        studio.request_render_with_snapshot(
            &context,
            &snapshot.document,
            (snapshot.session_id, snapshot.revision),
        );
        let request = requests.try_recv().unwrap();
        studio.shown = Some((request.session, request.revision, request.frame));
        results
            .send(failed_render(&request, "GPU shader unavailable"))
            .unwrap();

        studio.request_render_with_snapshot(
            &context,
            &snapshot.document,
            (snapshot.session_id, snapshot.revision),
        );
        assert_eq!(
            studio.current_preview_failure(),
            Some("GPU shader unavailable")
        );
        assert_eq!(studio.shown, None);
        assert!(matches!(
            requests.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));

        studio.retry_failed_preview();
        assert_eq!(studio.current_preview_failure(), None);
        studio.request_render_with_snapshot(
            &context,
            &snapshot.document,
            (snapshot.session_id, snapshot.revision),
        );
        let retried = requests.try_recv().unwrap();
        assert_eq!(retried.frame, request.frame);
        assert_ne!(retried.ticket, request.ticket);
    }

    #[test]
    fn failed_preview_expires_when_frame_scope_or_cache_generation_changes() {
        let mut studio = studio();
        let snapshot = studio.session.snapshot();
        let scope = RenderScopeKey {
            session: snapshot.session_id,
            revision: snapshot.revision,
            divisor: preview::divisor(studio.ux.prefs.preview_divisor),
            display_extent: studio.preview_display_extent,
            view: studio.editor_view(),
        };
        studio.failed_preview = Some(FailedPreview {
            scope: scope.clone(),
            frame: studio.frame,
            generation: studio.preview_cache.generation,
            message: "failed".into(),
        });
        assert_eq!(studio.current_preview_failure(), Some("failed"));

        studio.authoring.views.enabled = true;
        studio.authoring.views.editor.enabled = true;
        assert_eq!(studio.current_preview_failure(), None);
        studio.authoring.views.enabled = false;
        studio.authoring.views.editor.enabled = false;

        studio.frame += 1;
        assert_eq!(studio.current_preview_failure(), None);
        studio.frame -= 1;
        studio.preview_cache.generation = studio.preview_cache.generation.wrapping_add(1);
        assert_eq!(studio.current_preview_failure(), None);

        studio.failed_preview = Some(FailedPreview {
            scope,
            frame: studio.frame,
            generation: studio.preview_cache.generation,
            message: "failed".into(),
        });
        studio.ux.prefs.preview_divisor = match studio.ux.prefs.preview_divisor {
            1 => 2,
            _ => 1,
        };
        assert_eq!(studio.current_preview_failure(), None);
    }

    #[test]
    fn request_render_refreshes_when_ui_snapshot_stales_after_edit_or_session_replacement() {
        let (tx, requests) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let context = egui::Context::default();
        let original = studio.session.snapshot();
        let layer_id = original.document.composition().layers[0].id.clone();
        let mut edited = original.document.clone();
        edited
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .color_linear = [0.17, 0.28, 0.39, 1.];
        studio
            .session
            .apply(
                original.revision,
                &[Command::ReplaceDocument { document: edited }],
            )
            .unwrap();
        let edited_revision = studio.session.revision();
        studio.request_render_with_snapshot(
            &context,
            &original.document,
            (original.session_id, original.revision),
        );
        let edited_request = requests.try_recv().unwrap();
        assert_eq!(edited_request.session, original.session_id);
        assert_eq!(edited_request.revision, edited_revision);
        assert_eq!(
            edited_request
                .doc
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .unwrap()
                .color_linear,
            [0.17, 0.28, 0.39, 1.]
        );

        let replacement = editor::demo();
        let replacement_name = replacement.composition().name.clone();
        let old_session_id = studio.session.session_id();
        studio.session = Session::new(replacement).unwrap();
        assert_ne!(studio.session.session_id(), old_session_id);
        studio.requested = None;
        studio.request_render_with_snapshot(
            &context,
            &original.document,
            (original.session_id, original.revision),
        );
        let replacement_request = requests.try_recv().unwrap();
        assert_eq!(replacement_request.session, studio.session.session_id());
        assert_eq!(replacement_request.revision, studio.session.revision());
        assert_eq!(replacement_request.doc.composition().name, replacement_name);
    }
    #[test]
    fn composition_selects_and_drags_an_off_frame_layer() {
        let mut s = studio();
        let mut doc = s.session.document().clone();
        let comp = doc.composition_mut();
        let width = f64::from(comp.width);
        let layer = comp.layers.last_mut().unwrap();
        layer.position = [width + 20., 60.];
        layer.size = [50., 50.];
        layer.tracks.clear();
        let id = layer.id.clone();
        s.session = Session::new(doc.clone()).unwrap();
        s.deselect_layers();
        s.zoom = 0.5;
        let ctx = egui::Context::default();
        s.texture = Some(ctx.load_texture(
            "off-frame selection",
            egui::ColorImage::filled([4, 4], Color32::WHITE),
            Default::default(),
        ));
        s.shown = Some((s.session.session_id(), s.session.revision(), 0));
        s.preview_composition = Some(doc.composition().id.clone());
        let draw = |s: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(650., 450.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| s.composition_contents(ui, &ctx, &doc),
            );
            output.textures_delta.clear();
        };
        draw(&mut s, vec![]);
        let view = s.ux.viewer_rect.unwrap();
        let comp = doc.composition();
        let scale = (view.width() / comp.width as f32)
            .min(view.height() / comp.height as f32)
            .min(1.5)
            * s.zoom;
        let origin =
            view.center() - egui::vec2(comp.width as f32, comp.height as f32) * scale * 0.5;
        let pressed = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let hit = origin + egui::vec2(comp.width as f32 + 45., 85.) * scale;
        assert!(view.contains(hit));
        draw(
            &mut s,
            vec![egui::Event::PointerMoved(hit), pressed(hit, true)],
        );
        draw(&mut s, vec![pressed(hit, false)]);
        assert_eq!(s.selected, id);

        let destination = hit + egui::vec2(24., -16.) * scale;
        assert!(view.contains(destination));
        draw(&mut s, vec![pressed(hit, true)]);
        draw(&mut s, vec![egui::Event::PointerMoved(destination)]);
        draw(&mut s, vec![pressed(destination, false)]);
        let position = s.layer().unwrap().position;
        assert!((position[0] - (width + 44.)).abs() < 0.001);
        assert!((position[1] - 44.).abs() < 0.001);

        let empty = origin + egui::vec2(-40., 85.) * scale;
        draw(
            &mut s,
            vec![egui::Event::PointerMoved(empty), pressed(empty, true)],
        );
        draw(&mut s, vec![pressed(empty, false)]);
        assert!(s.selected.is_empty());
    }

    #[test]
    fn composition_layer_bounds_toggle_draws_deselected_off_frame_outline() {
        let mut studio = studio();
        let mut doc = studio.session.document().clone();
        let comp = doc.composition_mut();
        let off_frame = comp.width as f64 + 16.;
        let layer = comp.layers.last_mut().unwrap();
        layer.position = [off_frame, 12.];
        layer.size = [24., 24.];
        layer.transform = Default::default();
        layer.tracks.clear();
        studio.deselect_layers();

        let ctx = egui::Context::default();
        let origin = egui::pos2(10., 25.);
        let draw = |studio: &Studio| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                studio.paint_layer_bounds(ui.painter(), &doc, origin, 1.);
            });
            output.textures_delta.clear();
            output
        };
        let has_off_frame_outline = |output: egui::FullOutput| {
            output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Path(path)
                    if path.closed
                        && path.points.len() == 4
                        && path.points.contains(&(origin + egui::vec2(off_frame as f32, 12.))))
            })
        };
        assert!(!has_off_frame_outline(draw(&studio)));
        studio.ux.prefs.show_layer_bounds = true;
        assert!(has_off_frame_outline(draw(&studio)));
    }

    #[test]
    fn composition_new_solid_anchor_is_centered_without_shifting_the_layer() {
        let mut studio = studio();
        let size = [100., 60.];
        studio
            .insert_plane_layer("solid", "Centered", size, [1.; 4])
            .unwrap();
        let doc = studio.session.document();
        let comp = doc.composition();
        let layer = comp.layers.last().unwrap();
        assert_eq!(layer.transform.anchor, [50., 30.]);
        assert_eq!(
            evaluate::world([0.; 2], layer.position, &layer.transform),
            [
                (comp.width as f64 - size[0]) / 2.,
                (comp.height as f64 - size[1]) / 2.
            ]
        );
    }

    #[test]
    fn composition_image_is_clipped_below_tabs_and_above_bottom_toolbar() {
        let mut s = studio();
        let ctx = egui::Context::default();
        s.zoom = 4.;
        s.alpha.pan = egui::vec2(0., 90.);
        let texture = ctx.load_texture(
            "clip-test",
            egui::ColorImage::new([4, 4], vec![Color32::WHITE; 16]),
            Default::default(),
        );
        let id = texture.id();
        let snapshot = s.session.snapshot();
        s.shown = Some((snapshot.session_id, snapshot.revision, 0));
        s.preview_composition = Some(snapshot.document.composition().id.clone());
        s.texture = Some(texture);
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(650., 450.),
                )),
                ..Default::default()
            },
            |ui| {
                let d = s.session.snapshot().document;
                s.composition_contents(ui, &ctx, &d);
            },
        );
        out.textures_delta.clear();
        let viewport = s.ux.viewer_rect.unwrap();
        assert!(viewport.top() > 20.);
        assert!(viewport.bottom() < 435.);
        let mut found = false;
        for clipped in ctx.tessellate(out.shapes.clone(), out.pixels_per_point) {
            if let egui::epaint::Primitive::Mesh(mesh) = &clipped.primitive {
                if mesh.texture_id == id {
                    found = true;
                    assert!(clipped.clip_rect.top() >= viewport.top());
                    assert!(clipped.clip_rect.bottom() <= viewport.bottom());
                }
            }
        }
        assert!(found);
        out.textures_delta.clear();
    }
    #[test]
    fn native_action_dispatch_preserves_dialog_and_history_boundaries() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let before = s.session.snapshot().document;
        assert!(!s.session.can_undo());
        s.dispatch("duplicate", &ctx);
        assert_eq!(s.session.snapshot().document.composition().layers.len(), 3);
        assert!(s.session.can_undo());
        s.dispatch("undo", &ctx);
        assert_eq!(s.session.snapshot().document, before);
        assert!(s.session.can_redo());
        s.dispatch("redo", &ctx);
        assert_eq!(s.session.snapshot().document.composition().layers.len(), 3);
        s.open_settings();
        let revision = s.session.revision();
        for action in ["duplicate", "delete", "new", "undo", "add"] {
            s.dispatch(action, &ctx);
        }
        assert_eq!(s.session.revision(), revision);
        assert!(s.settings.is_some());
    }
    #[test]
    fn workspace_controls_never_modify_document_or_discard_drafts() {
        let mut s = studio();
        let ctx = egui::Context::default();
        s.name = "Pending name".into();
        let before = s.session.snapshot().document;
        for action in ["inspector", "layers", "zoom_in", "fit", "reset"] {
            s.dispatch(action, &ctx);
        }
        assert_eq!(s.session.snapshot().document, before);
        assert_eq!(s.name, "Pending name");
        assert!(s.show_inspector && s.show_layers);
        assert_eq!(s.zoom, 1.);
        assert!(s.flush_fields());
        assert_eq!(s.layer().unwrap().name, "Pending name");
    }
    #[test]
    fn unchanged_inspector_follows_playback_without_editing_document() {
        let mut studio = studio();
        let before = studio.session.snapshot();
        studio.playing = true;
        for frame in 1..=10 {
            studio.frame = frame;
            studio.sync_fields();
            assert_eq!(studio.fields_for.as_ref().unwrap().2, frame);
        }
        assert!(studio.playing);
        assert!(studio.session.current(&before));
        assert!(!studio.session.can_undo());
    }

    #[test]
    fn draft_navigation_keys_original_frame_and_undo_is_one_edit() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        s.position = [100., 125.];
        s.frame = 1;
        s.sync_fields();
        let l = s.layer().unwrap();
        assert_eq!(
            evaluate::layer_values(&l, Time::new(0, 1).unwrap())
                .unwrap()
                .0,
            [100., 125.]
        );
        assert_eq!(
            l.tracks
                .iter()
                .find(|t| t.property == "position")
                .unwrap()
                .keys
                .len(),
            2
        );
        assert_eq!(s.session.revision(), 1);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn timeline_click_commits_draft_before_changing_time_and_selection() {
        let mut s = studio();
        s.position = [120., 110.];
        s.frame = 72;
        s.select_layer("solid-red");
        s.sync_fields();
        assert_eq!(s.position, [400., 110.]);
        let l = s.layer().unwrap();
        assert_eq!(
            evaluate::layer_values(&l, Time::new(0, 1).unwrap())
                .unwrap()
                .0,
            [120., 110.]
        );
    }
    #[test]
    fn draft_layer_selection_preserves_name_and_color_precision() {
        let mut s = studio();
        let original = s.layer().unwrap().color_linear;
        s.name = "Café 日本語".into();
        let other = s
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id != s.selected)
            .unwrap()
            .id
            .clone();
        s.select_layer(&other);
        s.sync_fields();
        let doc = s.session.snapshot().document;
        let edited = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == "solid-red")
            .unwrap();
        assert_eq!(edited.name, "Café 日本語");
        assert_eq!(edited.color_linear, original);
        assert_eq!(s.name, s.layer().unwrap().name);
    }
    #[test]
    fn inspector_parameter_edits_commit_automatically_and_undo_as_one_group() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        s.position = [177., 233.];
        s.inspector_field_dirty = true;
        s.auto_commit_inspector_fields(true, false, false);
        assert_eq!(
            s.session.revision(),
            0,
            "focused text entry waits until commit"
        );
        s.auto_commit_inspector_fields(false, false, true);
        let edited = s.session.snapshot().document;
        let layer = edited
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == s.selected)
            .unwrap();
        assert_eq!(
            evaluate::layer_values(layer, s.time()).unwrap().0,
            [177., 233.]
        );
        assert_eq!(s.session.revision(), 1);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn invalid_draft_keeps_original_navigation_context() {
        let mut s = studio();
        s.size = [-1., 140.];
        s.frame = 12;
        s.sync_fields();
        assert_eq!(s.frame, 0);
        assert_eq!(s.size, [-1., 140.]);
        assert_eq!(s.session.revision(), 0);
        assert!(!s.flush_fields());
    }
    #[test]
    fn recovered_legacy_graph_output_instance_migrates_as_undoable_unsaved_copy() {
        let doc = legacy_graph_output_project("recovered-instance");

        let mut studio = studio();
        let initial = studio.session.snapshot();
        studio.session.saved(&initial);
        let checkpoint = std::env::temp_dir().join(format!(
            "afs-recovered-instance-{}-{}.afp",
            std::process::id(),
            studio.session.snapshot().session_id
        ));
        let checkpoint_bytes = storage::project_bytes(&doc, &checkpoint).unwrap();
        std::fs::write(&checkpoint, &checkpoint_bytes).unwrap();
        let recovered = storage::open(&checkpoint).unwrap();

        studio.action(
            Action::Recovered(Box::new(recovered)),
            &egui::Context::default(),
        );

        assert!(studio.session.dirty());
        assert!(studio.target.is_none());
        assert!(studio.path.ends_with("Recovered Project.afp"));
        assert!(
            studio.status.contains("updated in memory"),
            "{}",
            studio.status
        );
        let migrated = studio.session.snapshot();
        let bridges = wf::timeline_bridges(&migrated.document).unwrap();
        let bridge = &bridges.bridges[0];
        let wrapper = migrated
            .document
            .compositions
            .iter()
            .find(|composition| {
                Some(composition.id.as_str()) == bridge.instance_composition.as_deref()
            })
            .unwrap();
        let inner = wrapper
            .layers
            .iter()
            .find(|layer| Some(layer.id.as_str()) == bridge.instance_layer.as_deref())
            .unwrap();
        assert_eq!(inner.position[0], 30.0);
        assert_eq!(std::fs::read(&checkpoint).unwrap(), checkpoint_bytes);

        studio.session.undo(studio.session.revision()).unwrap();
        assert!(
            studio.session.dirty(),
            "recovered projects remain unsaved after undo"
        );
        let restored = studio.session.snapshot();
        let bridge = &wf::timeline_bridges(&restored.document).unwrap().bridges[0];
        assert!(bridge.instance_composition.is_none());
        assert!(bridge.instance_layer.is_none());
        assert_eq!(std::fs::read(&checkpoint).unwrap(), checkpoint_bytes);
        std::fs::remove_file(checkpoint).unwrap();
    }

    #[test]
    fn opening_legacy_graph_output_instance_migrates_in_memory_and_undo_restores_it() {
        let doc = legacy_graph_output_project("open-migration");

        let mut studio = studio();
        let initial = studio.session.snapshot();
        studio.session.saved(&initial);
        let project_path = std::env::temp_dir().join(format!(
            "afs-open-instance-migration-{}-{}.afp",
            std::process::id(),
            studio.session.snapshot().session_id
        ));
        let original_bytes = storage::project_bytes(&doc, &project_path).unwrap();
        std::fs::write(&project_path, &original_bytes).unwrap();

        studio.action(
            Action::Open(project_path.clone()),
            &egui::Context::default(),
        );

        let migrated = studio.session.snapshot();
        assert!(studio.session.dirty());
        assert!(
            studio.status.contains("updated in memory"),
            "{}",
            studio.status
        );
        let bridge_book = wf::timeline_bridges(&migrated.document).unwrap();
        let bridge = bridge_book.bridges.first().unwrap();
        let wrapper_id = bridge
            .instance_composition
            .as_deref()
            .expect("migration creates wrapper");
        let wrapper = migrated
            .document
            .compositions
            .iter()
            .find(|c| c.id == wrapper_id)
            .unwrap();
        let inner = wrapper
            .layers
            .iter()
            .find(|layer| Some(layer.id.as_str()) == bridge.instance_layer.as_deref())
            .unwrap();
        assert_eq!(inner.position[0], 30.0);
        assert_eq!(std::fs::read(&project_path).unwrap(), original_bytes);

        studio.session.undo(studio.session.revision()).unwrap();
        assert!(!studio.session.dirty());
        let restored = studio.session.snapshot();
        let bridge_book = wf::timeline_bridges(&restored.document).unwrap();
        assert!(bridge_book.bridges[0].instance_composition.is_none());
        assert!(bridge_book.bridges[0].instance_layer.is_none());
        assert_eq!(std::fs::read(&project_path).unwrap(), original_bytes);
        std::fs::remove_file(project_path).unwrap();
    }

    #[test]
    fn pending_open_saves_current_document_to_original_path() {
        let mut s = studio();
        let dir = std::env::temp_dir().join(format!(
            "afs-file-test-{}-{}",
            std::process::id(),
            s.session.snapshot().session_id
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("original.json");
        let next = dir.join("next.json");
        let next_bytes = editor::demo().serialize().unwrap();
        std::fs::write(&next, &next_bytes).unwrap();
        s.path = old.display().to_string();
        s.target = Some((
            s.path.clone(),
            storage::SaveTarget::new(old.clone()).unwrap(),
        ));
        s.name = "Save before open".into();
        s.action(Action::Open(next.clone()), &egui::Context::default());
        assert_eq!(s.path, old.display().to_string());
        assert!(s.save(false));
        let saved = storage::open(&old).unwrap();
        assert!(saved
            .composition()
            .layers
            .iter()
            .any(|l| l.name == "Save before open"));
        assert_eq!(std::fs::read(&next).unwrap(), next_bytes);
        let action = s.pending.take().unwrap();
        s.perform(action, &egui::Context::default());
        assert_eq!(s.path, next.display().to_string());
        assert!(!s.session.dirty());
        let external = b"external edit";
        std::fs::write(&next, external).unwrap();
        assert!(!s.save(false));
        assert_eq!(std::fs::read(&next).unwrap(), external);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod playback_regressions {
    use super::preview_matches;
    #[test]
    fn playback_displays_only_the_exact_frame_from_current_document() {
        assert!(!preview_matches((1, 4, 10), (1, 4, 12)));
        assert!(!preview_matches((1, 4, 13), (1, 4, 12)));
        assert!(!preview_matches((1, 3, 12), (1, 4, 12)));
        assert!(!preview_matches((0, 4, 12), (1, 4, 12)));
        assert!(preview_matches((1, 4, 12), (1, 4, 12)));
    }

    #[test]
    #[ignore = "requires native GPU for real GPU-only preview-cache entries"]
    fn gpu_only_cached_playback_holds_until_missing_frame_is_actually_cached() {
        let _gpu = aetherflow_headless::gpu_context::shared().expect("native GPU context");
        let texture10 = aetherflow_headless::gpu_display::prepare_static_ui_rgba8(
            &[255, 64, 32, 255],
            1,
            1,
            4,
            &|| false,
        )
        .expect("create real frame 10 GPU display texture");
        let (tx, _requests) = std::sync::mpsc::sync_channel(1);
        let (_, rx) = std::sync::mpsc::sync_channel::<super::RenderResult>(1);
        let mut studio = super::Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.frame = 10;
        studio
            .preview_cache
            .insert_gpu(10, std::sync::Arc::new(texture10));

        assert!(
            studio.preview_cache.frames.is_empty(),
            "cache entry must be GPU-only"
        );
        assert_eq!(studio.preview_cache.frame_count(), 1);
        assert!(studio.preview_cache.contains(10));
        assert!(super::preview::playback_cache_active(
            studio.alpha.item_view,
            false,
            studio.preview_cache.frame_count(),
        ));
        assert!(super::preview::playback_cache_active(false, true, 0));
        assert!(!super::preview::playback_cache_active(true, false, 1));

        // The cached frame 10 permits the playback clock to demand missing 11.
        let (frame11, reset_clock) = super::preview::playback_cache_step(
            studio.frame,
            11,
            studio.preview_cache.contains(studio.frame),
            studio.preview_cache.contains(11),
        );
        assert_eq!((frame11, reset_clock), (11, true));
        studio.frame = frame11;

        // While later times 12 and 13 are due, the uncached frame 11 remains
        // the displayed/requested frame until its GPU cache entry really exists.
        for desired in [12, 13] {
            let (waiting_frame, waiting_reset) = super::preview::playback_cache_step(
                studio.frame,
                desired,
                studio.preview_cache.contains(studio.frame),
                studio.preview_cache.contains(desired),
            );
            assert_eq!((waiting_frame, waiting_reset), (11, true));
            assert!(!studio.preview_cache.contains(11));
        }

        let texture11 = aetherflow_headless::gpu_display::prepare_static_ui_rgba8(
            &[32, 220, 96, 255],
            1,
            1,
            4,
            &|| false,
        )
        .expect("create real frame 11 GPU display texture");
        studio
            .preview_cache
            .insert_gpu(11, std::sync::Arc::new(texture11));
        assert!(
            studio.preview_cache.frames.is_empty(),
            "both entries remain GPU-only"
        );
        assert_eq!(studio.preview_cache.frame_count(), 2);
        assert!(
            studio.preview_cache.contains(11),
            "readiness comes from actual cache membership"
        );

        let (resumed_frame, resume_clock) = super::preview::playback_cache_step(
            studio.frame,
            11,
            studio.preview_cache.contains(studio.frame),
            studio.preview_cache.contains(11),
        );
        assert_eq!((resumed_frame, resume_clock), (11, false));
        let (next_frame, next_reset) = super::preview::playback_cache_step(
            resumed_frame,
            12,
            studio.preview_cache.contains(resumed_frame),
            studio.preview_cache.contains(12),
        );
        assert_eq!((next_frame, next_reset), (12, true));
    }
}

#[cfg(test)]
mod gpu_device_loss_tests {
    use super::*;

    #[test]
    fn synthetic_device_loss_invalidates_preview_scope_and_obeys_recovery_opt_in() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let (item_tx, item_rx) = mpsc::sync_channel(1);
        let item_cancel = Arc::new(AtomicBool::new(false));
        studio.alpha.item_pending = Some(item_rx);
        studio.alpha.item_cancel = Some(item_cancel.clone());
        studio.alpha.item_texture = Some(egui::TextureId::User(7));
        let old_ticket = studio.render_epochs.ticket();
        studio.ux.prefs.automatic_recovery = false;
        studio.enter_gpu_device_loss("synthetic test loss".into());
        assert!(!studio.render_epochs.is_scope_current(old_ticket));
        assert_eq!(
            studio.gpu_device_lost.as_deref(),
            Some("synthetic test loss")
        );
        assert_eq!(studio.recovery.device_loss_target, None);
        assert!(studio
            .recovery
            .device_loss_message
            .as_deref()
            .unwrap()
            .contains("disabled"));
        let snapshot = studio.session.snapshot();
        studio.request_render_with_snapshot(
            &egui::Context::default(),
            &snapshot.document,
            (snapshot.session_id, snapshot.revision),
        );
        assert_eq!(studio.requested, None);
        assert_eq!(studio.background_requested, None);
        assert!(item_cancel.load(Ordering::Acquire));
        assert!(studio.alpha.item_pending.is_none());
        assert!(studio.alpha.item_cancel.is_none());
        assert!(studio.alpha.item_texture.is_none());
        assert!(item_tx
            .send((
                ("item".into(), 0, 0, 0, "source".into()),
                Err("late preview result".into()),
            ))
            .is_err());
    }

    #[test]
    fn failed_inspector_flush_stays_staged_and_is_not_called_checkpointed() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.size[0] = f64::NAN;
        studio.inspector_field_dirty = true;
        studio.ux.prefs.automatic_recovery = false;

        studio.enter_gpu_device_loss("synthetic test loss".into());

        assert!(studio.device_loss_staged_uncommitted);
        assert!(studio.inspector_field_dirty);
        assert!(studio.size[0].is_nan());
        assert_eq!(studio.recovery.device_loss_target, None);
    }
}
